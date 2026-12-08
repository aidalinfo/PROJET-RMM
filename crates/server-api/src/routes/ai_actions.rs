//! Demandes d'action des agents IA (MCP v2, ADR 0022) : lecture, validation et refus **dans la
//! console**.
//!
//! Deux canaux, deux pouvoirs : un agent IA ne fait que **proposer** (outil MCP
//! `execution_propose`) ; ces routes, seules à pouvoir faire exécuter une demande, n'acceptent que
//! le jeton de session de la console (audience `rmm-server` : un jeton MCP est refusé en 401 par la
//! chaîne d'authentification), soumis à la liste d'IP de l'organisation.
//!
//! Validation (spec §4.7), dans l'ordre :
//! 1. connexion de moins de 15 minutes (revendication `auth_time` : connexion, ou dernière
//!    confirmation de la session par un code TOTP), sinon 403 `reauth_required`, la demande reste en
//!    attente ;
//! 2. réservation atomique `pending` → `approving` par la personne pour qui l'agent agit (une autre
//!    personne : 403, la demande reste en attente ; déjà décidée ou expirée : 409) ;
//! 3. réglages relus (lecture **et** actions), machines revérifiées (toutes encore dans
//!    l'organisation), sinon la demande passe `refused` (`ai_actions_disabled`,
//!    `machines_changed`) et rien n'est exécuté ;
//! 4. exécution créée **et envoyée** par le chemin de `POST /executions`, avec le texte figé, la
//!    personne pour auteur et la demande pour origine ; la demande passe `approved`.
//!
//! Session de dépannage visuel (`desktop_session`, spec §10) : capacité `RemoteControl` en plus,
//! et, avant la réservation, machine en ligne, aucune session de bureau ouverte, bornes (une par
//! machine, trois par personne) — un échec laisse la demande en attente (409). Puis réglages relus
//! (lecture, actions **et** bureau), machine revérifiée, et ouverture de la session avec le
//! consentement du groupe ([`crate::ai_desktop`]). `POST /ai-actions/{id}/stop` l'arrête.

use axum::Json;
use rmm_protocol::command::ParameterValue;
use rmm_protocol::relay::ChannelKind;
use rmm_server_core::repo::ai_actions::{
    AiActionFilter, AiActionKind, AiActionOutcome, AiActionRequest, AiActionStatus,
};
use rmm_server_core::repo::commands::{MAX_STORED_OUTPUT_BYTES, NewCommandJob, ParameterInput};
use rmm_server_core::{AuditEvent, Capability, Channel, OrgScope};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use super::executions::launch_execution;
use crate::auth::{ApiJson, ApiPath, ApiQuery, Ctx, Need, need};
use crate::dto::page_request;
use crate::dto_ai_actions::{
    AiActionDto, AiActionListQuery, AiActionPageDto, RefuseAiActionDto, scope_user,
};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

/// Âge maximal de la connexion pour valider une demande : un onglet resté ouvert ne suffit pas.
pub const MAX_AUTH_AGE_SECS: i64 = 15 * 60;
/// Tolérance d'horloge sur `auth_time` (connexion annoncée dans le futur).
const AUTH_TIME_LEEWAY_SECS: i64 = 60;

/// Demande telle que la console l'affiche : machines dans leur état actuel.
pub(crate) async fn ai_action_dto(
    state: &ApiState,
    scope: &OrgScope,
    request: AiActionRequest,
) -> Result<AiActionDto, ApiError> {
    let machines = state
        .db()
        .ai_action_machines(scope, &request.machine_ids)
        .await?;
    let session = state.ai_desktop().get(scope.org_id(), request.id);
    let mut dto = AiActionDto::new(request, &machines, scope);
    if let Some(session) = session {
        dto.session_open = true;
        dto.session_id = Some(session.session_id().0);
        dto.session_ends_at = Some(session.deadline);
    }
    Ok(dto)
}

/// La connexion de la session est-elle assez récente pour valider ?
fn fresh_login(auth_time: Option<i64>, now: i64) -> bool {
    auth_time.is_some_and(|at| at <= now + AUTH_TIME_LEEWAY_SECS && now - at <= MAX_AUTH_AGE_SECS)
}

fn require_fresh_login(ctx: &Ctx) -> Result<(), ApiError> {
    if fresh_login(ctx.auth_time, OffsetDateTime::now_utc().unix_timestamp()) {
        return Ok(());
    }
    Err(ApiError::new(
        axum::http::StatusCode::FORBIDDEN,
        "reauth_required",
        "connexion de plus de 15 minutes : confirmez-la par un code TOTP ou reconnectez-vous pour valider une action d'agent IA",
    ))
}

/// Demandes de l'organisation, des plus récentes aux plus anciennes ; `mine=true` : celles de
/// l'appelant seulement.
#[utoipa::path(
    get,
    path = "/ai-actions",
    tag = "actions des agents IA",
    params(AiActionListQuery),
    responses((status = 200, body = AiActionPageDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn list_ai_actions(
    Need(ctx, _): Need<need::StopCommands>,
    state: State,
    ApiQuery(query): ApiQuery<AiActionListQuery>,
) -> Result<Json<AiActionPageDto>, ApiError> {
    let filter = AiActionFilter {
        requested_by: query
            .mine
            .unwrap_or(false)
            .then(|| scope_user(&ctx.scope).unwrap_or_default().to_owned()),
        // La console voit les demandes de tous les clients OAuth.
        client_id: None,
        status: query.status.map(Into::into),
    };
    let page = state
        .db()
        .list_ai_action_requests(&ctx.scope, &filter, page_request(query.limit, query.offset))
        .await?;
    let mut items = Vec::with_capacity(page.items.len());
    for request in page.items {
        items.push(ai_action_dto(&state, &ctx.scope, request).await?);
    }
    Ok(Json(AiActionPageDto {
        items,
        next_offset: page.next_offset,
    }))
}

/// Une demande : tout ce qui sera exécuté si elle est validée.
#[utoipa::path(
    get,
    path = "/ai-actions/{id}",
    tag = "actions des agents IA",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = AiActionDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn get_ai_action(
    Need(ctx, _): Need<need::StopCommands>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<AiActionDto>, ApiError> {
    let request = state.db().get_ai_action_request(&ctx.scope, id).await?;
    Ok(Json(ai_action_dto(&state, &ctx.scope, request).await?))
}

/// Raison pour laquelle une demande réservée ne peut pas s'exécuter.
struct Refusal {
    code: &'static str,
    message: String,
}

impl Refusal {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// Étapes 3 et 4 de la validation, sur une demande réservée : réglages relus, machines
/// revérifiées, exécution créée et envoyée.
async fn execute_reserved(
    state: &ApiState,
    scope: &OrgScope,
    request: &AiActionRequest,
) -> Result<Uuid, Refusal> {
    let internal = |error: ApiError| Refusal::new("execution_failed", error.message().to_owned());
    let settings = state
        .db()
        .ai_access_settings(scope)
        .await
        .map_err(|error| internal(error.into()))?;
    if !settings.enabled || !settings.actions_enabled {
        return Err(Refusal::new(
            "ai_actions_disabled",
            "les actions des agents IA sont désactivées pour cette organisation",
        ));
    }
    let (AiActionKind::Execution, Some(shell), Some(context), Some(timeout), Some(script)) = (
        request.kind,
        request.shell,
        request.context,
        request.timeout_secs,
        request.script_body.clone(),
    ) else {
        return Err(Refusal::new(
            "unsupported",
            "ce type de demande ne peut pas être validé par ce serveur",
        ));
    };
    let current = state
        .db()
        .ai_action_machines(scope, &request.machine_ids)
        .await
        .map_err(|error| internal(error.into()))?;
    if current.len() != request.machine_ids.len() {
        return Err(Refusal::new(
            "machines_changed",
            "une machine de la demande a été retirée du parc ou a quitté l'organisation : rien \
             n'a été exécuté",
        ));
    }
    // Le texte exécuté est toujours le texte figé ; la provenance n'est gardée que si le script
    // existe encore dans la bibliothèque (l'exécution l'exige).
    let script_id = match request.script_id {
        Some(id) => match state.db().get_script(scope, id).await {
            Ok(stored) => Some(stored.id),
            Err(rmm_server_core::Error::NotFound) => None,
            Err(error) => return Err(internal(error.into())),
        },
        None => None,
    };
    let job = NewCommandJob {
        shell,
        context,
        script,
        // Paramètres figés à la proposition, jamais secrets : la valeur est conservée.
        parameters: request
            .parameters
            .iter()
            .map(|parameter| ParameterInput {
                name: parameter.name.clone(),
                value: ParameterValue::new(parameter.value.clone().unwrap_or_default()),
                secret: false,
            })
            .collect(),
        script_id,
        timeout_secs: timeout,
        max_output_bytes: MAX_STORED_OUTPUT_BYTES,
        machines: request.machine_ids.clone(),
    };
    match launch_execution(state, scope, job, Some(request.id)).await {
        Ok(created) => Ok(created.execution.id),
        Err(error) if error.code() == "not_found" => Err(Refusal::new(
            "machines_changed",
            "une machine de la demande a changé entre-temps : rien n'a été exécuté",
        )),
        Err(error) => Err(internal(error)),
    }
}

/// Valide une demande et l'exécute (personne pour qui l'agent agit, connexion de moins de
/// 15 minutes). Ce qui est exécuté est exactement ce qui est affiché : texte figé, machines de la
/// demande.
#[utoipa::path(
    post,
    path = "/ai-actions/{id}/approve",
    tag = "actions des agents IA",
    params(("id" = Uuid, Path)),
    responses(
        (status = 200, body = AiActionDto),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn approve_ai_action(
    Need(ctx, _): Need<need::RunCommands>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<AiActionDto>, ApiError> {
    require_fresh_login(&ctx)?;
    let current = state.db().get_ai_action_request(&ctx.scope, id).await?;
    // Issue #49 : pas de validation pendant qu'un agent IA tient un poste pour la personne. Après la
    // lecture : une demande d'une autre organisation reste introuvable (C3).
    crate::ai_desktop::refuse_while_ai_session(&state, &ctx, None).await?;
    if current.kind == AiActionKind::DesktopSession {
        return approve_desktop(&state, &ctx, &current).await;
    }
    let reserved = state.db().reserve_ai_action_request(&ctx.scope, id).await?;
    // Réservée : elle ne revient jamais en attente, elle finit approuvée ou refusée.
    let outcome = match execute_reserved(&state, &ctx.scope, &reserved).await {
        Ok(execution_id) => AiActionOutcome::Approved { execution_id },
        Err(refusal) => {
            state
                .db()
                .finish_ai_action_request(
                    &ctx.scope,
                    id,
                    AiActionOutcome::Refused {
                        code: refusal.code,
                        note: refusal.message.clone(),
                    },
                )
                .await?;
            return Err(ApiError::new(
                axum::http::StatusCode::CONFLICT,
                refusal.code,
                refusal.message,
            ));
        }
    };
    let finished = state
        .db()
        .finish_ai_action_request(&ctx.scope, id, outcome)
        .await?;
    Ok(Json(ai_action_dto(&state, &ctx.scope, finished).await?))
}

fn conflict(code: &'static str, message: impl Into<String>) -> ApiError {
    ApiError::new(axum::http::StatusCode::CONFLICT, code, message)
}

/// Vérifications d'une session de dépannage **avant** la réservation : machine en ligne, aucune
/// session de bureau déjà ouverte, bornes. Un refus ici laisse la demande en attente (409) : la
/// personne peut fermer l'autre session, ou attendre que le poste revienne, puis valider.
async fn desktop_prechecks(
    state: &ApiState,
    ctx: &Ctx,
    request: &AiActionRequest,
) -> Result<(), ApiError> {
    let pending_mine = request.status == AiActionStatus::Pending
        && Some(request.requested_by.as_str()) == scope_user(&ctx.scope);
    let Some(machine_id) = request.machine_ids.first().copied() else {
        return Ok(());
    };
    if !pending_mine {
        // La réservation dira pourquoi (autre personne, déjà décidée, expirée).
        return Ok(());
    }
    let machine = match state.db().get_machine(&ctx.scope, machine_id).await {
        Ok(machine) => machine,
        // Machine retirée : la réservation puis l'ouverture refuseront la demande.
        Err(rmm_server_core::Error::NotFound) => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if !state.hub().is_online(&machine.agent_id) {
        return Err(conflict(
            "machine_offline",
            "la machine est hors ligne : la session ne peut pas s'ouvrir (la demande reste en \
             attente)",
        ));
    }
    if state
        .relay()
        .find_open_session(ctx.scope.org_id(), machine.id, ChannelKind::Desktop)
        .is_some()
    {
        return Err(conflict(
            "desktop_busy",
            "une session de bureau est déjà ouverte sur cette machine : fermez-la avant de \
             valider (la demande reste en attente)",
        ));
    }
    state
        .ai_desktop()
        .check_limits(ctx.scope.org_id(), machine.id, &request.requested_by)
        .map_err(|refusal| conflict(refusal.code, refusal.message))
}

/// Étapes 3 et 4 pour une session de dépannage visuel réservée : réglages relus (lecture, actions,
/// bureau), machine revérifiée, session ouverte (consentement du groupe).
async fn open_reserved_desktop(
    state: &ApiState,
    ctx: &Ctx,
    request: &AiActionRequest,
) -> Result<Uuid, Refusal> {
    let internal = |error: rmm_server_core::Error| {
        Refusal::new("open_failed", ApiError::from(error).message().to_owned())
    };
    let settings = state
        .db()
        .ai_access_settings(&ctx.scope)
        .await
        .map_err(internal)?;
    if !settings.enabled || !settings.actions_enabled {
        return Err(Refusal::new(
            "ai_actions_disabled",
            "les actions des agents IA sont désactivées pour cette organisation",
        ));
    }
    if !settings.desktop_enabled {
        return Err(Refusal::new(
            "ai_desktop_disabled",
            "le dépannage visuel par les agents IA est désactivé pour cette organisation",
        ));
    }
    let changed = || {
        Refusal::new(
            "machines_changed",
            "la machine a été retirée du parc, désactivée ou a quitté l'organisation",
        )
    };
    let machine_id = request.machine_ids.first().copied().ok_or_else(changed)?;
    let machine = match state.db().get_machine(&ctx.scope, machine_id).await {
        Ok(machine) => machine,
        Err(rmm_server_core::Error::NotFound) => return Err(changed()),
        Err(error) => return Err(internal(error)),
    };
    if machine.disabled_at.is_some() {
        return Err(changed());
    }
    // Entrées et captures journalisées au nom de la personne, canal du client de la demande.
    let scope = ctx.scope.clone().with_channel(Channel::Mcp {
        client_id: request.client_id.clone(),
        client_name: None,
    });
    crate::ai_desktop::open(state, scope, request, &machine, &ctx.email)
        .await
        .map(|session| session.0)
        .map_err(|refusal| Refusal::new(refusal.code, refusal.message))
}

/// Validation d'une session de dépannage visuel : capacité `RemoteControl` et vérifications
/// préalables (la demande reste en attente si elles échouent), réservation, puis ouverture.
async fn approve_desktop(
    state: &ApiState,
    ctx: &Ctx,
    current: &AiActionRequest,
) -> Result<Json<AiActionDto>, ApiError> {
    ctx.require(state, Capability::RemoteControl).await?;
    desktop_prechecks(state, ctx, current).await?;
    let id = current.id;
    let reserved = state.db().reserve_ai_action_request(&ctx.scope, id).await?;
    let outcome = match open_reserved_desktop(state, ctx, &reserved).await {
        Ok(session_id) => AiActionOutcome::SessionOpened { session_id },
        Err(refusal) => {
            state
                .db()
                .finish_ai_action_request(
                    &ctx.scope,
                    id,
                    AiActionOutcome::Refused {
                        code: refusal.code,
                        note: refusal.message.clone(),
                    },
                )
                .await?;
            return Err(conflict(refusal.code, refusal.message));
        }
    };
    let finished = match state
        .db()
        .finish_ai_action_request(&ctx.scope, id, outcome)
        .await
    {
        Ok(finished) => finished,
        Err(error) => {
            // Demande non marquée validée : la session ne reste pas ouverte.
            if let Some(session) = state.ai_desktop().get(ctx.scope.org_id(), id) {
                crate::ai_desktop::finish(state, &session, "validation non enregistrée").await;
            }
            return Err(error.into());
        }
    };
    Ok(Json(ai_action_dto(state, &ctx.scope, finished).await?))
}

/// Arrête la session de dépannage visuel ouverte d'une demande (tout membre qui peut lire les
/// demandes : arrêter réduit l'effet d'une session déjà validée). L'agent IA perd aussitôt l'écran.
#[utoipa::path(
    post,
    path = "/ai-actions/{id}/stop",
    tag = "actions des agents IA",
    params(("id" = Uuid, Path)),
    responses(
        (status = 200, body = AiActionDto),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody, description = "pas une session ouverte (`session_not_open`)")
    )
)]
pub(crate) async fn stop_ai_action(
    Need(ctx, _): Need<need::StopCommands>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<AiActionDto>, ApiError> {
    let request = state.db().get_ai_action_request(&ctx.scope, id).await?;
    let not_open = || {
        conflict(
            "session_not_open",
            "aucune session de dépannage visuel ouverte pour cette demande",
        )
    };
    if request.kind != AiActionKind::DesktopSession {
        return Err(not_open());
    }
    let reason = format!("arrêtée depuis la console par {}", ctx.email);
    match state.ai_desktop().get(ctx.scope.org_id(), id) {
        Some(session) => crate::ai_desktop::finish(&state, &session, &reason).await,
        None if request.status == AiActionStatus::Approved
            && request.session_closed_at.is_none() =>
        {
            // Session perdue (serveur redémarré) : la demande est close.
            state
                .db()
                .close_ai_desktop_session(&ctx.scope, id, &reason, 0)
                .await?;
        }
        None => return Err(not_open()),
    }
    let event = AuditEvent::new("desktop.ai_session.stop")
        .target("ai_action_request", id)
        .details(json!({ "request_id": id, "machine_id": request.machine_ids.first() }));
    state.db().record_audit(&ctx.scope, event).await?;
    let current = state.db().get_ai_action_request(&ctx.scope, id).await?;
    Ok(Json(ai_action_dto(&state, &ctx.scope, current).await?))
}

/// Refuse une demande (personne pour qui l'agent agit), avec un motif facultatif rendu à l'agent.
#[utoipa::path(
    post,
    path = "/ai-actions/{id}/refuse",
    tag = "actions des agents IA",
    params(("id" = Uuid, Path)),
    request_body = RefuseAiActionDto,
    responses(
        (status = 200, body = AiActionDto),
        (status = 400, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn refuse_ai_action(
    Need(ctx, _): Need<need::RunCommands>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<RefuseAiActionDto>,
) -> Result<Json<AiActionDto>, ApiError> {
    let refused = state
        .db()
        .refuse_ai_action_request(&ctx.scope, id, body.note.as_deref())
        .await?;
    Ok(Json(ai_action_dto(&state, &ctx.scope, refused).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_connexion_doit_dater_de_moins_de_15_minutes() {
        let now = 1_800_000_000;
        assert!(fresh_login(Some(now), now));
        assert!(fresh_login(Some(now - MAX_AUTH_AGE_SECS), now));
        assert!(!fresh_login(Some(now - MAX_AUTH_AGE_SECS - 1), now));
        assert!(!fresh_login(None, now));
        // Connexion annoncée dans le futur au-delà de la tolérance : refusée.
        assert!(fresh_login(Some(now + 30), now));
        assert!(!fresh_login(Some(now + 3_600), now));
    }
}
