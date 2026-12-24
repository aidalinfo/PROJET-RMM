//! Journaux d'événements Windows (lot 3), lus à la demande auprès de l'agent
//! ([`rmm_server_core::AgentHub::request`], `EventLogQuery`) : rien n'est stocké côté serveur.
//!
//! - La pagination est faite par l'agent (lot 3 critère 3) : une page ne dépasse jamais sa taille
//!   maximale.
//! - Le journal *Security* exige la capacité distincte `ReadSecurityLog` (lot 3 critère 5) ; chaque
//!   lecture, réussie, échouée ou refusée, est auditée (S8). Un canal libre (`log=channel`) qui
//!   nomme un journal standard, casse ignorée et blancs retirés, est ce journal : `channel=security`
//!   est soumis au même droit et au même audit.
//! - L'export (CSV ou JSON) garde les champs d'origine (lot 3 critère 4).

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use axum::Json;
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use rmm_protocol::eventlog::{
    EventCursor, EventLogFilter, EventLogName, EventLogPage, EventLogQuery, EventRecord,
    MAX_PAGE_SIZE,
};
use rmm_protocol::ids::{AgentId, RequestId};
use rmm_protocol::messages::{AgentErrorCode, AgentMessage, ServerMessage};
use rmm_server_core::hub::into_reply;
use rmm_server_core::repo::machines::Machine;
use rmm_server_core::{AuditEvent, Capability, DispatchError, MachineId, OrgId, Outcome};
use serde_json::json;
use time::format_description::well_known::Rfc3339;
use tokio::time::Instant;
use uuid::Uuid;

use crate::auth::{ApiPath, ApiQuery, Ctx, Need, audit_denial, need};
use crate::dto::{
    EventLevelDto, EventLogExportParams, EventLogNameDto, EventLogPageDto, EventLogParams,
    EventRecordDto, ExportFormatDto, parse_time,
};
use crate::error::{ApiError, ErrorBody};
use crate::routes::machines::require_enabled;
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

/// Filtres communs à la lecture et à l'export.
struct Selection<'a> {
    log: EventLogNameDto,
    channel: Option<&'a str>,
    levels: Option<&'a str>,
    providers: Option<&'a str>,
    event_ids: Option<&'a str>,
    since: Option<&'a str>,
    until: Option<&'a str>,
}

/// Longueur maximale, en octets, d'un nom de canal ou de source (comme une chaîne de requête
/// raisonnable, et bien au-delà des noms réels : 255 caractères au plus sous Windows).
const MAX_FILTER_ITEM_BYTES: usize = 255;

fn split_list(value: Option<&str>) -> impl Iterator<Item = &str> {
    value
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
}

/// Journal standard que désigne un nom de canal libre, casse ignorée et blancs retirés. L'agent
/// ramène un tel canal au journal standard : sans cette normalisation,
/// `log=channel&channel=security` lirait le journal *Security* sans le droit `ReadSecurityLog` et
/// sans audit (lot 3 critère 5). La comparaison couvre aussi les pliages Unicode (`ſ` → `S`,
/// `K` → `k`).
fn standard_log(name: &str) -> Option<EventLogName> {
    [
        EventLogName::Application,
        EventLogName::System,
        EventLogName::Security,
        EventLogName::Setup,
    ]
    .into_iter()
    .find(|log| same_channel(name, log.channel()))
}

/// Canal des événements transférés (collecte d'événements Windows) : il regroupe des événements
/// d'autres postes, *Security* compris. Décision du commanditaire du 2026-11-27 : même droit
/// (`ReadSecurityLog`) et même audit (`eventlog.security.read`) que *Security*.
const FORWARDED_EVENTS: &str = "ForwardedEvents";

/// `name` désigne-t-il le canal `channel` ? Blancs retirés, casse ignorée (pliages Unicode
/// compris), comme le fait l'agent (« Forwarded Events » = `ForwardedEvents`).
fn same_channel(name: &str, channel: &str) -> bool {
    let compact: String = name.chars().filter(|c| !c.is_whitespace()).collect();
    let (upper, lower) = (compact.to_uppercase(), compact.to_lowercase());
    upper.eq_ignore_ascii_case(channel) || lower.eq_ignore_ascii_case(channel)
}

/// Journal soumis au droit et à l'audit de *Security* : *Security* et `ForwardedEvents`.
fn security_sensitive(log: &EventLogName) -> bool {
    match log {
        EventLogName::Security => true,
        EventLogName::Channel(name) => same_channel(name, FORWARDED_EVENTS),
        _ => false,
    }
}

/// La requête vise-t-elle *Security* ou `ForwardedEvents` (nom standard ou canal libre, mêmes
/// règles que la route) ? Le serveur MCP ne lit jamais ces journaux (ADR 0018).
pub(crate) fn reads_security_log(params: &EventLogParams) -> bool {
    let selection = Selection {
        log: params.log,
        channel: params.channel.as_deref(),
        levels: None,
        providers: None,
        event_ids: None,
        since: None,
        until: None,
    };
    selection
        .log_name()
        .is_ok_and(|log| security_sensitive(&log))
}

impl Selection<'_> {
    fn log_name(&self) -> Result<EventLogName, ApiError> {
        let channel = self.channel.map(str::trim).filter(|c| !c.is_empty());
        match (self.log, channel) {
            (EventLogNameDto::Channel, Some(name)) => {
                if name.len() > MAX_FILTER_ITEM_BYTES || name.chars().any(char::is_control) {
                    return Err(ApiError::invalid("channel : nom de canal invalide"));
                }
                Ok(standard_log(name).unwrap_or_else(|| {
                    // Nom canonique transmis à l'agent pour le canal des événements transférés.
                    if same_channel(name, FORWARDED_EVENTS) {
                        EventLogName::Channel(FORWARDED_EVENTS.to_owned())
                    } else {
                        EventLogName::Channel(name.to_owned())
                    }
                }))
            }
            (EventLogNameDto::Channel, None) => {
                Err(ApiError::invalid("channel attendu avec log=channel"))
            }
            (_, Some(_)) => Err(ApiError::invalid(
                "channel n'est permis qu'avec log=channel",
            )),
            (EventLogNameDto::Application, None) => Ok(EventLogName::Application),
            (EventLogNameDto::System, None) => Ok(EventLogName::System),
            (EventLogNameDto::Security, None) => Ok(EventLogName::Security),
            (EventLogNameDto::Setup, None) => Ok(EventLogName::Setup),
        }
    }

    fn filter(&self) -> Result<EventLogFilter, ApiError> {
        let levels = split_list(self.levels)
            .map(|level| {
                serde_json::from_value::<EventLevelDto>(json!(level))
                    .map(Into::into)
                    .map_err(|_| ApiError::invalid(format!("levels : niveau inconnu {level:?}")))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let providers = split_list(self.providers)
            .map(|provider| {
                if provider.len() > MAX_FILTER_ITEM_BYTES || provider.chars().any(char::is_control)
                {
                    Err(ApiError::invalid("providers : nom de source invalide"))
                } else {
                    Ok(provider.to_owned())
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        let event_ids = split_list(self.event_ids)
            .map(|id| {
                id.parse::<u32>()
                    .map_err(|_| ApiError::invalid(format!("event_ids : entier attendu {id:?}")))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if providers.len() > 50 || event_ids.len() > 100 {
            return Err(ApiError::invalid("trop de sources ou d'identifiants"));
        }
        Ok(EventLogFilter {
            levels,
            providers,
            event_ids,
            since: parse_time("since", self.since)?,
            until: parse_time("until", self.until)?,
        })
    }
}

/// Vérifie le droit propre au journal *Security* (et à `ForwardedEvents`) ; un refus est audité.
async fn authorize_log(
    ctx: &Ctx,
    state: &ApiState,
    log: &EventLogName,
    machine: Uuid,
) -> Result<(), ApiError> {
    if !security_sensitive(log) || ctx.scope.can(Capability::ReadSecurityLog) {
        return Ok(());
    }
    audit_denial(
        state,
        &ctx.scope,
        AuditEvent::new("eventlog.security.read")
            .target("machine", machine)
            .outcome(Outcome::Denied),
    )
    .await;
    Err(ApiError::forbidden())
}

/// Demande une page à l'agent et la vérifie avant de la rendre (#114) : une page plus longue que la
/// taille demandée, ou dont le curseur suivant ne recule pas strictement, est refusée
/// (`502 agent_unexpected_reply`). La passerelle tronque déjà toute page à [`MAX_PAGE_SIZE`] ; ce
/// contrôle vaut aussi pour la taille demandée et garantit qu'un export avance.
async fn fetch_page(
    state: &ApiState,
    agent: &AgentId,
    query: EventLogQuery,
    timeout: Duration,
) -> Result<EventLogPage, ApiError> {
    let requested = query.page_size;
    let sent_cursor = query.cursor;
    let order = ServerMessage::EventLogQuery {
        request_id: RequestId::new_random(),
        query,
    };
    let reply = state
        .hub()
        .request(agent, order, timeout)
        .await
        .and_then(into_reply)
        .map_err(log_error)?;
    match reply {
        AgentMessage::EventLogPage { page, .. } => {
            check_page(&page, requested, sent_cursor)?;
            Ok(page)
        }
        _ => Err(unexpected_reply()),
    }
}

fn unexpected_reply() -> ApiError {
    ApiError::new(
        StatusCode::BAD_GATEWAY,
        "agent_unexpected_reply",
        "réponse inattendue de l'agent",
    )
}

/// Une page de l'agent respecte-t-elle la requête ? Pas plus d'enregistrements que la taille
/// demandée (ramenée à `1..=MAX_PAGE_SIZE`, comme le fait l'agent), et un curseur suivant
/// strictement antérieur au curseur envoyé : l'agent lit `EventRecordID < curseur` et rend comme
/// curseur l'identifiant du dernier enregistrement de la page.
fn check_page(
    page: &EventLogPage,
    requested: u32,
    sent_cursor: Option<EventCursor>,
) -> Result<(), ApiError> {
    let allowed = requested.clamp(1, MAX_PAGE_SIZE) as usize;
    if page.records.len() > allowed {
        tracing::warn!(
            records = page.records.len(),
            allowed,
            "page de journal plus longue que demandé : refusée"
        );
        return Err(unexpected_reply());
    }
    if let (Some(next), Some(sent)) = (page.next_cursor, sent_cursor)
        && next.before_record_id >= sent.before_record_id
    {
        tracing::warn!(
            next = next.before_record_id,
            sent = sent.before_record_id,
            "curseur de journal qui ne recule pas : page refusée"
        );
        return Err(unexpected_reply());
    }
    Ok(())
}

/// Longueur maximale, en caractères, du message de l'agent repris dans `log_unavailable`.
const MAX_AGENT_MESSAGE_CHARS: usize = 500;

/// Erreur d'une lecture de journal. Un journal absent ou désactivé sur le poste (l'agent répond
/// `not_found`) n'est pas une panne de l'agent : `409 log_unavailable`, avec le message de l'agent
/// (borné) qui dit pourquoi. Le reste suit la règle commune (`agent_error`, `machine_offline`…).
fn log_error(error: DispatchError) -> ApiError {
    match error {
        DispatchError::Agent(agent) if agent.code == AgentErrorCode::NotFound => ApiError::new(
            StatusCode::CONFLICT,
            "log_unavailable",
            agent
                .message
                .chars()
                .take(MAX_AGENT_MESSAGE_CHARS)
                .collect::<String>(),
        ),
        other => other.into(),
    }
}

/// Audit d'une lecture du journal *Security* (S8). L'échec de l'écriture fait échouer la requête :
/// pas de lecture sans trace.
async fn audit_security_read(
    ctx: &Ctx,
    state: &ApiState,
    machine: &Machine,
    outcome: Outcome,
    details: serde_json::Value,
) -> Result<(), ApiError> {
    state
        .db()
        .record_audit(
            &ctx.scope,
            AuditEvent::new("eventlog.security.read")
                .target("machine", machine.id)
                .outcome(outcome)
                .details(details),
        )
        .await?;
    Ok(())
}

fn filter_summary(log: &EventLogName, filter: &EventLogFilter) -> serde_json::Value {
    json!({
        "log": log.channel(),
        "levels": filter.levels.len(),
        "providers": filter.providers,
        "event_ids": filter.event_ids,
        "since": filter.since.and_then(|t| t.format(&Rfc3339).ok()),
        "until": filter.until.and_then(|t| t.format(&Rfc3339).ok()),
    })
}

/// Une page d'un journal d'événements de la machine, du plus récent au plus ancien.
#[utoipa::path(
    get,
    path = "/machines/{id}/event-logs",
    tag = "journaux d'événements",
    params(("id" = Uuid, Path), EventLogParams),
    responses(
        (status = 200, body = EventLogPageDto),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody),
        (status = 502, body = ErrorBody),
        (status = 504, body = ErrorBody)
    )
)]
pub(crate) async fn read_event_log(
    Need(ctx, _): Need<need::ReadEventLogs>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(params): ApiQuery<EventLogParams>,
) -> Result<Json<EventLogPageDto>, ApiError> {
    let selection = Selection {
        log: params.log,
        channel: params.channel.as_deref(),
        levels: params.levels.as_deref(),
        providers: params.providers.as_deref(),
        event_ids: params.event_ids.as_deref(),
        since: params.since.as_deref(),
        until: params.until.as_deref(),
    };
    let log = selection.log_name()?;
    authorize_log(&ctx, &state, &log, id).await?;
    let filter = selection.filter()?;
    let machine = state.db().get_machine(&ctx.scope, MachineId(id)).await?;
    require_enabled(&machine)?;
    let summary = filter_summary(&log, &filter);
    let query = EventLogQuery {
        log: log.clone(),
        filter,
        page_size: params
            .page_size
            .unwrap_or(rmm_protocol::eventlog::DEFAULT_PAGE_SIZE),
        cursor: params
            .cursor
            .map(|before_record_id| EventCursor { before_record_id }),
    };
    let timeout = state.config().agent_request_timeout;
    let result = fetch_page(&state, &machine.agent_id, query, timeout).await;
    if security_sensitive(&log) {
        let outcome = if result.is_ok() {
            Outcome::Success
        } else {
            Outcome::Failure
        };
        let records = result.as_ref().map_or(0, |page| page.records.len());
        let mut details = summary;
        details["records"] = json!(records);
        audit_security_read(&ctx, &state, &machine, outcome, details).await?;
    }
    let page = result?;
    Ok(Json(EventLogPageDto {
        records: page.records.into_iter().map(EventRecordDto::from).collect(),
        next_cursor: page.next_cursor.map(|c| c.before_record_id),
        page_size: page.page_size,
    }))
}

/// Exporte un journal (CSV ou JSON, champs d'origine), page après page jusqu'à `max_records`.
#[utoipa::path(
    get,
    path = "/machines/{id}/event-logs/export",
    tag = "journaux d'événements",
    params(("id" = Uuid, Path), EventLogExportParams),
    responses(
        (status = 200, description = "Fichier CSV ou JSON (tableau d'événements)", content(
            (String = "text/csv"),
            (Vec<EventRecordDto> = "application/json")
        )),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody),
        (status = 422, body = ErrorBody),
        (status = 502, body = ErrorBody),
        (status = 504, body = ErrorBody)
    )
)]
pub(crate) async fn export_event_log(
    Need(ctx, _): Need<need::ReadEventLogs>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(params): ApiQuery<EventLogExportParams>,
) -> Result<Response, ApiError> {
    let selection = Selection {
        log: params.log,
        channel: params.channel.as_deref(),
        levels: params.levels.as_deref(),
        providers: params.providers.as_deref(),
        event_ids: params.event_ids.as_deref(),
        since: params.since.as_deref(),
        until: params.until.as_deref(),
    };
    let log = selection.log_name()?;
    authorize_log(&ctx, &state, &log, id).await?;
    let filter = selection.filter()?;
    let machine = state.db().get_machine(&ctx.scope, MachineId(id)).await?;
    require_enabled(&machine)?;
    let max_records = params
        .max_records
        .unwrap_or(state.config().export_max_records)
        .clamp(1, state.config().export_max_records.max(1));
    let mut details = filter_summary(&log, &filter);

    // Un seul export à la fois par machine (#114), réponse construite comprise : le jeton se libère
    // à la fin de la requête, abandon du client compris. Un refus passe par l'audit comme tout autre
    // échec.
    // Plafonds par organisation et pour l'instance (#303) : `409 exports_busy`, audité de même.
    let slot = state.exports().try_acquire(ctx.scope.org_id(), machine.id);
    let (records, failure) = match &slot {
        Ok(_) => collect_records(&state, &machine, &log, &filter, max_records).await,
        Err(busy) => (Vec::new(), Some(export_busy(*busy))),
    };

    let format = match params.format {
        ExportFormatDto::Csv => "csv",
        ExportFormatDto::Json => "json",
    };
    details["records"] = json!(records.len());
    details["format"] = json!(format);
    let outcome = if failure.is_some() {
        Outcome::Failure
    } else {
        Outcome::Success
    };
    if let Some(error) = &failure {
        details["error"] = json!(error.code());
    }
    if security_sensitive(&log) {
        audit_security_read(&ctx, &state, &machine, outcome, details.clone()).await?;
    }
    state
        .db()
        .record_audit(
            &ctx.scope,
            AuditEvent::new("eventlog.export")
                .target("machine", machine.id)
                .outcome(outcome)
                .details(details),
        )
        .await?;
    if let Some(error) = failure {
        return Err(error);
    }

    let filename = format!(
        "{}-{}.{format}",
        safe_file_part(&machine.hostname),
        safe_file_part(log.channel())
    );
    let (content_type, body) = match params.format {
        ExportFormatDto::Csv => ("text/csv; charset=utf-8", to_csv(&records)),
        ExportFormatDto::Json => (
            "application/json",
            serde_json::to_string(&records).map_err(|error| {
                tracing::error!(%error, "export JSON impossible");
                ApiError::internal()
            })?,
        ),
    };
    let disposition = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
        .map_err(|_| ApiError::internal())?;
    Ok((
        [
            (CONTENT_TYPE, HeaderValue::from_static(content_type)),
            (CONTENT_DISPOSITION, disposition),
        ],
        body,
    )
        .into_response())
}

/// Lit le journal page après page pour un export, dans trois bornes (#114) : `max_records`
/// événements, [`ApiConfig::export_max_bytes`](crate::ApiConfig) octets de champs texte cumulés et
/// [`ApiConfig::export_timeout`](crate::ApiConfig) au total. Rend les événements lus et l'erreur
/// qui a arrêté la lecture : l'appelant audite l'échec avant de le renvoyer.
async fn collect_records(
    state: &ApiState,
    machine: &Machine,
    log: &EventLogName,
    filter: &EventLogFilter,
    max_records: u32,
) -> (Vec<EventRecord>, Option<ApiError>) {
    let config = state.config();
    let deadline = Instant::now() + config.export_timeout;
    let mut records: Vec<EventRecord> = Vec::new();
    let mut bytes = 0usize;
    let mut cursor = None;
    while records.len() < max_records as usize {
        // Délai d'une page : celui d'un agent, sans dépasser l'échéance de l'export. Le hub
        // retire lui-même sa requête en attente à l'expiration.
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return (records, Some(export_timeout()));
        }
        let left = max_records - u32::try_from(records.len()).unwrap_or(max_records);
        let query = EventLogQuery {
            log: log.clone(),
            filter: filter.clone(),
            page_size: left.min(MAX_PAGE_SIZE),
            cursor,
        };
        let timeout = config.agent_request_timeout.min(remaining);
        let page = match fetch_page(state, &machine.agent_id, query, timeout).await {
            Ok(page) => page,
            Err(_) if Instant::now() >= deadline => return (records, Some(export_timeout())),
            Err(error) => return (records, Some(error)),
        };
        bytes = bytes.saturating_add(page.records.iter().map(record_bytes).sum::<usize>());
        if bytes > config.export_max_bytes {
            tracing::warn!(
                machine = %machine.id,
                bytes,
                max = config.export_max_bytes,
                "export de journal arrêté : volume maximal dépassé"
            );
            return (
                records,
                Some(ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "export_too_large",
                    "export trop volumineux : réduire max_records ou restreindre les filtres",
                )),
            );
        }
        let empty = page.records.is_empty();
        records.extend(page.records);
        cursor = page.next_cursor;
        if cursor.is_none() || empty {
            break;
        }
    }
    records.truncate(max_records as usize);
    (records, None)
}

fn export_busy(busy: ExportBusy) -> ApiError {
    match busy {
        ExportBusy::Machine => ApiError::new(
            StatusCode::CONFLICT,
            "export_in_progress",
            "un export de journal est déjà en cours pour cette machine",
        ),
        ExportBusy::Organization => ApiError::new(
            StatusCode::CONFLICT,
            "exports_busy",
            "l'organisation a déjà son nombre maximal d'exports de journal en cours : réessayez \
             quand l'un d'eux sera terminé",
        ),
        ExportBusy::Instance => ApiError::new(
            StatusCode::CONFLICT,
            "exports_busy",
            "le serveur a déjà son nombre maximal d'exports de journal en cours : réessayez dans \
             quelques minutes",
        ),
    }
}

fn export_timeout() -> ApiError {
    ApiError::new(
        StatusCode::GATEWAY_TIMEOUT,
        "export_timeout",
        "l'export du journal a dépassé sa durée maximale : restreindre les filtres",
    )
}

/// Volume compté d'un événement : ses champs texte, plus un forfait pour les autres champs.
fn record_bytes(record: &EventRecord) -> usize {
    const FIXED_FIELDS_BYTES: usize = 64;
    let optional = |field: &Option<String>| field.as_ref().map_or(0, String::len);
    FIXED_FIELDS_BYTES
        + record.log.len()
        + record.provider.len()
        + record.computer.len()
        + record.raw_xml.len()
        + optional(&record.user_sid)
        + optional(&record.task)
        + optional(&record.keywords)
        + optional(&record.message)
}

/// Exports de journaux en cours (#114, #303) : un seul à la fois par machine, au plus
/// `per_org` par organisation et `total` pour l'instance. La mémoire tenue par les exports est ainsi
/// bornée par `total` × [`ApiConfig::export_max_bytes`](crate::ApiConfig), quel que soit le nombre de
/// machines d'une organisation, et une organisation n'en prend pas toutes les places.
#[derive(Debug)]
pub(crate) struct ExportSlots {
    per_org: usize,
    total: usize,
    busy: Mutex<Busy>,
}

#[derive(Debug, Default)]
struct Busy {
    machines: HashSet<MachineId>,
    orgs: HashMap<OrgId, usize>,
}

/// Raison d'un refus de réservation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExportBusy {
    /// Un export est déjà en cours pour cette machine.
    Machine,
    /// L'organisation a déjà son nombre maximal d'exports en cours.
    Organization,
    /// L'instance a déjà son nombre maximal d'exports en cours.
    Instance,
}

impl ExportSlots {
    pub(crate) fn new(per_org: usize, total: usize) -> Self {
        Self {
            per_org: per_org.max(1),
            total: total.max(1),
            busy: Mutex::default(),
        }
    }

    /// Réserve la machine pour un export, et une place de son organisation et de l'instance.
    pub(crate) fn try_acquire(
        &self,
        org: &OrgId,
        machine: MachineId,
    ) -> Result<ExportSlot<'_>, ExportBusy> {
        {
            let mut busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
            if busy.machines.contains(&machine) {
                return Err(ExportBusy::Machine);
            }
            if busy.machines.len() >= self.total {
                return Err(ExportBusy::Instance);
            }
            let org_count = busy.orgs.get(org).copied().unwrap_or(0);
            if org_count >= self.per_org {
                return Err(ExportBusy::Organization);
            }
            busy.machines.insert(machine);
            busy.orgs.insert(org.clone(), org_count + 1);
        }
        // Le jeton n'est construit qu'une fois la réservation faite et le verrou rendu : un jeton
        // détruit aussitôt libérerait la place d'un autre export (et reprendrait le verrou).
        Ok(ExportSlot {
            slots: self,
            org: org.clone(),
            machine,
        })
    }
}

/// Réservation d'une machine pour un export, rendue à sa destruction (fin de la requête ou abandon
/// du client).
pub(crate) struct ExportSlot<'a> {
    slots: &'a ExportSlots,
    org: OrgId,
    machine: MachineId,
}

impl Drop for ExportSlot<'_> {
    fn drop(&mut self) {
        let mut busy = self
            .slots
            .busy
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        busy.machines.remove(&self.machine);
        if let Some(count) = busy.orgs.get_mut(&self.org) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                busy.orgs.remove(&self.org);
            }
        }
    }
}

/// Partie de nom de fichier sûre : lettres, chiffres, `.`, `-`, `_`.
fn safe_file_part(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    if cleaned.is_empty() {
        "journal".to_owned()
    } else {
        cleaned
    }
}

/// Colonnes de l'export CSV : tous les champs d'origine d'un événement, puis le marqueur d'un
/// événement réduit (#104), ajouté en dernier pour garder l'ordre des colonnes d'origine.
pub(crate) const CSV_COLUMNS: [&str; 13] = [
    "record_id",
    "log",
    "provider",
    "event_id",
    "level",
    "time_created",
    "computer",
    "user_sid",
    "task",
    "keywords",
    "message",
    "raw_xml",
    "reduced",
];

/// Champ CSV (RFC 4180) : entre guillemets s'il contient un guillemet, un saut de ligne ou un
/// séparateur que les tableurs reconnaissent (virgule, point-virgule, tabulation). Une cellule qui
/// commence par une tabulation ou un retour chariot, ou par `=`, `+`, `-`, `@` après d'éventuels
/// espaces, est préfixée d'une apostrophe : le tableur la garde en texte. Même apostrophe devant ces
/// signes après un point-virgule, une tabulation ou un saut de ligne dans la valeur : la règle vaut
/// quel que soit le séparateur du tableur. Le JSON, lui, garde la valeur exacte. Même règle que
/// `csvCell` de la console.
fn csv_field(value: &str) -> String {
    let blank = |c: char| c.is_whitespace() || c == '\u{feff}';
    let mut guarded = String::with_capacity(value.len() + 2);
    if value.starts_with(['\t', '\r'])
        || value
            .trim_start_matches(blank)
            .starts_with(['=', '+', '-', '@'])
    {
        guarded.push('\'');
    }
    // Vrai depuis un séparateur, tant que seuls des espaces ou des guillemets le suivent.
    let mut after_separator = false;
    for c in value.chars() {
        if after_separator && matches!(c, '=' | '+' | '-' | '@') {
            guarded.push('\'');
        }
        after_separator =
            matches!(c, ';' | '\t' | '\n' | '\r') || (after_separator && (blank(c) || c == '"'));
        guarded.push(c);
    }
    if guarded.contains([',', ';', '\t', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

/// Date de création au format RFC 3339. Une date hors de ce format (année au-delà de 9999,
/// décalage en secondes) est journalisée et écrite en secondes Unix plutôt qu'en cellule vide. Une
/// date illisible sur le poste (`time_unknown`, événement réduit) donne une cellule vide : la valeur
/// transmise (l'époque Unix) ne signifie rien.
fn csv_time(record: &EventRecord) -> String {
    if record.time_unknown {
        return String::new();
    }
    match record.time_created.format(&Rfc3339) {
        Ok(text) => text,
        Err(error) => {
            tracing::warn!(
                record_id = record.record_id,
                %error,
                "date d'événement hors RFC 3339 : exportée en secondes Unix"
            );
            record.time_created.unix_timestamp().to_string()
        }
    }
}

pub(crate) fn to_csv(records: &[EventRecord]) -> String {
    let mut out = CSV_COLUMNS.join(",");
    out.push_str("\r\n");
    for r in records {
        let level = serde_json::to_value(r.level)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        let fields = [
            r.record_id.to_string(),
            r.log.clone(),
            r.provider.clone(),
            r.event_id.to_string(),
            level,
            csv_time(r),
            r.computer.clone(),
            r.user_sid.clone().unwrap_or_default(),
            r.task.clone().unwrap_or_default(),
            r.keywords.clone().unwrap_or_default(),
            r.message.clone().unwrap_or_default(),
            r.raw_xml.clone(),
            r.reduced.to_string(),
        ];
        let line: Vec<String> = fields.iter().map(|f| csv_field(f)).collect();
        out.push_str(&line.join(","));
        out.push_str("\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use rmm_protocol::eventlog::EventLevel;
    use time::macros::datetime;

    use super::*;

    /// #303 : par machine, par organisation, pour l'instance ; chaque place se rend à la fin.
    #[test]
    fn export_slots_are_capped_per_org_and_per_instance() {
        let slots = ExportSlots::new(2, 3);
        let (a, b) = (
            OrgId::new("org-a").expect("org"),
            OrgId::new("org-b").expect("org"),
        );
        let machine = || MachineId(Uuid::new_v4());
        let first = machine();
        let a1 = slots.try_acquire(&a, first).expect("premier export de A");
        assert_eq!(
            slots.try_acquire(&a, first).err(),
            Some(ExportBusy::Machine)
        );
        let a2 = slots
            .try_acquire(&a, machine())
            .expect("second export de A");
        assert_eq!(
            slots.try_acquire(&a, machine()).err(),
            Some(ExportBusy::Organization),
            "troisième export de A refusé"
        );
        let b1 = slots.try_acquire(&b, machine()).expect("B garde une place");
        assert_eq!(
            slots.try_acquire(&b, machine()).err(),
            Some(ExportBusy::Instance),
            "l'instance est pleine"
        );
        drop(a1);
        let b2 = slots.try_acquire(&b, machine()).expect("place rendue");
        drop((a2, b1, b2));
        let busy = slots.busy.lock().unwrap_or_else(PoisonError::into_inner);
        assert!(busy.machines.is_empty() && busy.orgs.is_empty(), "{busy:?}");
    }

    fn record() -> EventRecord {
        EventRecord {
            record_id: 42,
            log: "System".into(),
            provider: "Service Control Manager".into(),
            event_id: 7036,
            level: EventLevel::Error,
            time_created: datetime!(2026-11-26 10:00:00 UTC),
            computer: "PC-01".into(),
            user_sid: None,
            task: None,
            keywords: Some("0x8080000000000000".into()),
            message: Some("Le service \"X\" est entré dans l'état : arrêté,\nfin".into()),
            raw_xml: "<Event><System/></Event>".into(),
            reduced: false,
            time_unknown: false,
        }
    }

    fn page(records: usize, next: Option<u64>) -> EventLogPage {
        EventLogPage {
            records: (0..records).map(|_| record()).collect(),
            next_cursor: next.map(|before_record_id| EventCursor { before_record_id }),
            page_size: 1,
        }
    }

    fn cursor(before_record_id: u64) -> Option<EventCursor> {
        Some(EventCursor { before_record_id })
    }

    #[test]
    fn une_page_plus_longue_que_demande_est_refusee() {
        assert!(check_page(&page(50, None), 50, None).is_ok());
        let error = check_page(&page(51, None), 50, None).expect_err("51 > 50");
        assert_eq!(error.code(), "agent_unexpected_reply");
        // Taille demandée hors bornes : ramenée à 1..=MAX_PAGE_SIZE, comme chez l'agent.
        let max = MAX_PAGE_SIZE as usize;
        assert!(check_page(&page(max, None), 5_000, None).is_ok());
        assert!(check_page(&page(max + 1, None), 5_000, None).is_err());
        assert!(check_page(&page(1, None), 0, None).is_ok());
        assert!(check_page(&page(2, None), 0, None).is_err());
    }

    #[test]
    fn un_curseur_qui_ne_recule_pas_strictement_est_refuse() {
        assert!(check_page(&page(1, Some(500)), 10, None).is_ok());
        assert!(check_page(&page(1, Some(499)), 10, cursor(500)).is_ok());
        assert!(check_page(&page(1, None), 10, cursor(500)).is_ok());
        for next in [500, 501, u64::MAX] {
            let error = check_page(&page(1, Some(next)), 10, cursor(500)).expect_err("refusé");
            assert_eq!(error.code(), "agent_unexpected_reply", "{next}");
        }
    }

    #[test]
    fn le_volume_d_un_evenement_compte_tous_ses_champs_texte() {
        let base = record_bytes(&record());
        let bigger = EventRecord {
            raw_xml: "x".repeat(1024 * 1024),
            user_sid: Some("S-1-5-18".into()),
            ..record()
        };
        assert_eq!(
            record_bytes(&bigger),
            base - record().raw_xml.len() + 1024 * 1024 + "S-1-5-18".len()
        );
    }

    #[test]
    fn une_machine_n_a_qu_un_export_a_la_fois_et_le_jeton_se_rend() {
        let slots = ExportSlots::new(4, 4);
        let org = OrgId::new("org-a").expect("org");
        let a = MachineId(Uuid::new_v4());
        let b = MachineId(Uuid::new_v4());
        let first = slots.try_acquire(&org, a).expect("libre");
        assert!(slots.try_acquire(&org, a).is_err(), "déjà en cours");
        // Un refus ne libère pas la machine de l'export en cours.
        assert!(
            slots.try_acquire(&org, a).is_err(),
            "toujours en cours après un refus"
        );
        assert!(slots.try_acquire(&org, b).is_ok(), "autre machine");
        drop(first);
        assert!(slots.try_acquire(&org, a).is_ok(), "rendu à la destruction");
    }

    #[test]
    fn le_csv_garde_chaque_champ_d_origine_et_echappe_correctement() {
        let csv = to_csv(&[record()]);
        let mut lines = csv.split("\r\n");
        assert_eq!(lines.next(), Some(CSV_COLUMNS.join(",").as_str()));
        let row = lines.next().expect("ligne");
        assert!(row.starts_with(
            "42,System,Service Control Manager,7036,error,2026-11-26T10:00:00Z,PC-01,,,"
        ));
        assert!(row.contains("\"Le service \"\"X\"\" est entré dans l'état : arrêté,\nfin\""));
        assert!(row.ends_with(",<Event><System/></Event>,false"));
    }

    #[test]
    fn un_evenement_reduit_s_exporte_sans_fausse_date_et_marque() {
        // Date illisible sur le poste (#104) : cellule vide, pas 1970-01-01.
        let unknown = EventRecord {
            event_id: 0,
            level: EventLevel::Information,
            time_created: time::OffsetDateTime::UNIX_EPOCH,
            message: None,
            raw_xml: "<Event><System><EventRecordID>42</EventRecordID>".into(),
            reduced: true,
            time_unknown: true,
            ..record()
        };
        assert_eq!(csv_time(&unknown), "");
        let csv = to_csv(&[unknown]);
        let row = csv.split("\r\n").nth(1).expect("ligne");
        assert!(
            row.starts_with("42,System,Service Control Manager,0,information,,PC-01,"),
            "{row}"
        );
        assert!(row.ends_with(",true"), "{row}");
        assert!(!row.contains("1970"), "{row}");

        // Réduit, date relevée : la date est exportée.
        let dated = EventRecord {
            reduced: true,
            ..record()
        };
        assert_eq!(csv_time(&dated), "2026-11-26T10:00:00Z");
        assert!(to_csv(&[dated]).trim_end().ends_with(",true"));
    }

    #[test]
    fn une_date_hors_rfc_3339_est_exportee_en_secondes_unix_et_non_vide() {
        // Décalage à la seconde près : non représentable en RFC 3339.
        let odd = EventRecord {
            time_created: datetime!(2026-11-26 10:00:00 +01:00:30),
            ..record()
        };
        assert_eq!(
            csv_time(&odd),
            odd.time_created.unix_timestamp().to_string()
        );
        assert_eq!(csv_time(&record()), "2026-11-26T10:00:00Z");
    }

    #[test]
    fn une_cellule_qui_ressemble_a_une_formule_est_neutralisee() {
        assert_eq!(csv_field("=cmd|' /C calc'!A0"), "'=cmd|' /C calc'!A0");
        assert_eq!(csv_field("-1"), "'-1");
        assert_eq!(csv_field("simple"), "simple");
        assert_eq!(csv_field("a\"b"), "\"a\"\"b\"");
        // Les espaces de tête ne changent rien.
        assert_eq!(csv_field("  =1+1"), "'  =1+1");
        assert_eq!(csv_field("\u{a0}@x"), "'\u{a0}@x");
        assert_eq!(csv_field("\n+1"), "\"'\n'+1\"");
        assert_eq!(csv_field("  texte"), "  texte");
    }

    #[test]
    fn une_cellule_qui_contient_un_separateur_est_entre_guillemets() {
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("a;b"), "\"a;b\"");
        assert_eq!(csv_field("a\tb"), "\"a\tb\"");
        assert_eq!(csv_field("a;=1+1"), "\"a;'=1+1\"");
        assert_eq!(csv_field("\ta"), "\"'\ta\"");
    }

    #[test]
    fn la_neutralisation_vaut_aussi_apres_un_separateur_dans_la_valeur() {
        assert_eq!(csv_field("a; =1"), "\"a; '=1\"");
        assert_eq!(csv_field("a\t+1"), "\"a\t'+1\"");
        assert_eq!(csv_field("a\r\n-1"), "\"a\r\n'-1\"");
        assert_eq!(csv_field("a;\t@x;=2"), "\"a;\t'@x;'=2\"");
        assert_eq!(csv_field("a;\"=1"), "\"a;\"\"'=1\"");
        // Un signe au milieu du texte reste tel quel.
        assert_eq!(csv_field("a;b=1-2"), "\"a;b=1-2\"");
        assert_eq!(csv_field("a,=1"), "\"a,=1\"");
    }

    #[test]
    fn un_nom_de_fichier_ne_porte_que_des_caracteres_surs() {
        assert_eq!(safe_file_part("PC 01/../x\""), "PC_01_.._x_");
        assert_eq!(safe_file_part(""), "journal");
    }

    #[test]
    fn les_filtres_se_lisent_et_les_erreurs_sont_nommees() {
        let selection = Selection {
            log: EventLogNameDto::System,
            channel: None,
            levels: Some("error, warning"),
            providers: Some("Disk"),
            event_ids: Some("7036,41"),
            since: Some("2026-11-25T10:00:00Z"),
            until: None,
        };
        let filter = selection.filter().expect("filtre");
        assert_eq!(filter.levels, vec![EventLevel::Error, EventLevel::Warning]);
        assert_eq!(filter.event_ids, vec![7036, 41]);
        assert!(filter.since.is_some());
        let bad = Selection {
            levels: Some("grave"),
            ..selection
        };
        assert!(bad.filter().is_err());
        let channel = Selection {
            log: EventLogNameDto::Channel,
            channel: Some("Microsoft-Windows-PowerShell/Operational"),
            levels: None,
            providers: None,
            event_ids: None,
            since: None,
            until: None,
        };
        assert_eq!(
            channel.log_name().expect("canal").channel(),
            "Microsoft-Windows-PowerShell/Operational"
        );
    }

    #[test]
    fn une_source_trop_longue_ou_avec_un_caractere_de_controle_est_refusee() {
        fn with_providers(providers: &str) -> Selection<'_> {
            Selection {
                log: EventLogNameDto::System,
                channel: None,
                levels: None,
                providers: Some(providers),
                event_ids: None,
                since: None,
                until: None,
            }
        }
        let longest = "S".repeat(MAX_FILTER_ITEM_BYTES);
        let filter = with_providers(&longest).filter().expect("255 octets admis");
        assert_eq!(filter.providers, vec![longest.clone()]);
        let too_long = format!("Disk,{longest}S");
        let error = with_providers(&too_long)
            .filter()
            .expect_err("256 octets refusés");
        assert!(error.to_string().contains("providers"), "{error}");
        // Multi-octets : la borne est en octets, comme pour `channel`.
        assert!(with_providers(&"é".repeat(128)).filter().is_err());
        for control in ["Disk\u{0}", "Disk\nForged", "Disk\u{1b}[31m", "\u{7f}"] {
            assert!(
                with_providers(control).filter().is_err(),
                "{control:?} doit être refusé"
            );
        }
        let ok = with_providers(" Disk , Service Control Manager ")
            .filter()
            .expect("sources ordinaires");
        assert_eq!(ok.providers, vec!["Disk", "Service Control Manager"]);
    }

    #[test]
    fn un_canal_libre_qui_nomme_un_journal_standard_devient_ce_journal() {
        let named = |name: &'static str| Selection {
            log: EventLogNameDto::Channel,
            channel: Some(name),
            levels: None,
            providers: None,
            event_ids: None,
            since: None,
            until: None,
        };
        for name in [
            "Security",
            "security",
            "SECURITY",
            " Security ",
            "Sec urity",
            "\u{17f}ecurity",
        ] {
            assert_eq!(
                named(name).log_name().expect("journal"),
                EventLogName::Security,
                "{name:?}"
            );
        }
        assert_eq!(
            named("application").log_name().expect("journal"),
            EventLogName::Application
        );
        assert_eq!(
            named("SYSTEM").log_name().expect("journal"),
            EventLogName::System
        );
        assert_eq!(
            named(" setup").log_name().expect("journal"),
            EventLogName::Setup
        );
        assert_eq!(
            named("Security/Operational").log_name().expect("canal"),
            EventLogName::Channel("Security/Operational".into())
        );
    }

    #[test]
    fn forwarded_events_est_reconnu_comme_l_agent_et_suit_la_regle_de_security() {
        for name in [
            "ForwardedEvents",
            "forwardedevents",
            "Forwarded Events",
            " FORWARDED EVENTS ",
        ] {
            let log = Selection {
                log: EventLogNameDto::Channel,
                channel: Some(name),
                levels: None,
                providers: None,
                event_ids: None,
                since: None,
                until: None,
            }
            .log_name()
            .expect("canal");
            assert_eq!(
                log,
                EventLogName::Channel("ForwardedEvents".into()),
                "{name:?}"
            );
            assert!(security_sensitive(&log), "{name:?}");
        }
        assert!(security_sensitive(&EventLogName::Security));
        assert!(!security_sensitive(&EventLogName::System));
        assert!(!security_sensitive(&EventLogName::Channel(
            "Microsoft-Windows-PowerShell/Operational".into()
        )));
        assert!(!security_sensitive(&EventLogName::Channel(
            "ForwardedEvents/Debug".into()
        )));
    }
}
