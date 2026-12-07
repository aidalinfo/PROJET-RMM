//! Demandes d'action des agents IA (serveur MCP v2, ADR 0022).
//!
//! Un agent IA **propose** une exécution (texte du script et machines figés à la proposition) ; la
//! personne pour qui il agit la **valide** ou la **refuse** dans la console ; seulement alors le RMM
//! l'exécute par le chemin existant des commandes. Ce qui est validé est exactement ce qui est stocké.
//!
//! Cycle de vie : `pending` → `approving` (réservation atomique par la validation) → `approved` ou
//! `refused` ; `pending` → `refused` (refus), `cancelled` (retrait par l'agent), `expired` (15 min).
//! Une demande `pending` dont l'échéance est passée se lit déjà `expired` (expiration paresseuse) ;
//! le planificateur l'écrit ensuite ([`Database::expire_ai_action_requests`]).
//!
//! Cloisonnement : chaque fonction exige une [`OrgScope`] et filtre par son organisation (C3) ; une
//! demande d'une autre organisation est introuvable.
//!
//! Rattachement au client OAuth (issue #66) : une demande appartient au couple personne
//! (`requested_by`) et client OAuth (`client_id`) qui l'a proposée. Les fonctions de l'agent IA
//! ([`Database::get_agent_ai_action_request`], [`AiActionFilter::client_id`],
//! [`Database::cancel_ai_action_request`]) filtrent sur ce couple dans la requête même : la demande
//! d'un autre client de la même personne est introuvable. La console (validation, refus, arrêt)
//! n'est pas concernée : la personne y garde tous ses gestes, quel que soit le client.

use rmm_protocol::command::{
    ExecContext, ParameterValue, ScriptParameter, Shell, check_parameters,
};
use rmm_protocol::handshake::OsFamily;
use serde_json::json;
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::audit::AuditEvent;
use crate::authz::Capability;
use crate::db::Database;
use crate::error::{Error, Result, rejected, unexpected};
use crate::ids::{GroupId, MachineId, ScriptId};
use crate::page::{Page, PageRequest};
use crate::repo::commands::{JobParameter, MAX_TIMEOUT_SECS};
use crate::repo::scripts::{body_digest, check_script_body};
use crate::repo::{context_str, parse_context, parse_os_family, parse_shell, shell_str};
use crate::scope::{OrgId, OrgScope};

/// Durée de validité d'une demande avant expiration.
pub const REQUEST_TTL: time::Duration = time::Duration::minutes(15);
/// Machines visées par une demande, au plus.
pub const MAX_MACHINES_PER_REQUEST: usize = 50;
/// Demandes `pending` par personne et par organisation, au plus.
pub const MAX_PENDING_PER_USER: i64 = 10;
/// Propositions par personne et par organisation sur une heure glissante, **tous états
/// confondus** (issue #89) : une boucle proposition / retrait ne fait pas grossir la base sans fin.
pub const MAX_PROPOSALS_PER_HOUR: i64 = 30;
/// Justification de l'agent, en caractères.
pub const MAX_REASON_CHARS: usize = 2_000;
/// Motif d'un refus, en caractères.
pub const MAX_NOTE_CHARS: usize = 500;
/// Texte d'un script proposé par un agent, en octets (plus bas que la bibliothèque : 256 Kio).
pub const MAX_PROPOSED_SCRIPT_BYTES: usize = 64 * 1024;
/// Durée d'une session de dépannage visuel, en minutes : bornes et valeur par défaut.
pub const MIN_SESSION_MINUTES: u32 = 5;
pub const MAX_SESSION_MINUTES: u32 = 30;
pub const DEFAULT_SESSION_MINUTES: u32 = 15;
/// Une validation restée `approving` plus longtemps a été interrompue (arrêt brutal du serveur) :
/// le planificateur la passe `refused` (`interrupted`).
pub const APPROVING_TIMEOUT: time::Duration = time::Duration::minutes(2);

/// Nature de la demande.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiActionKind {
    /// Exécution d'un script (v2).
    Execution,
    /// Session de dépannage visuel (lot B).
    DesktopSession,
}

impl AiActionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Execution => "execution",
            Self::DesktopSession => "desktop_session",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        match value {
            "execution" => Ok(Self::Execution),
            "desktop_session" => Ok(Self::DesktopSession),
            other => Err(unexpected("ai_action_request.kind", other)),
        }
    }
}

/// État d'une demande.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiActionStatus {
    Pending,
    /// Réservée par une validation en cours (transitoire).
    Approving,
    Approved,
    Refused,
    Expired,
    Cancelled,
}

impl AiActionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approving => "approving",
            Self::Approved => "approved",
            Self::Refused => "refused",
            Self::Expired => "expired",
            Self::Cancelled => "cancelled",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        match value {
            "pending" => Ok(Self::Pending),
            "approving" => Ok(Self::Approving),
            "approved" => Ok(Self::Approved),
            "refused" => Ok(Self::Refused),
            "expired" => Ok(Self::Expired),
            "cancelled" => Ok(Self::Cancelled),
            other => Err(unexpected("ai_action_request.status", other)),
        }
    }
}

/// Machines visées : une liste, ou un groupe déplié à la proposition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiActionTargets {
    Machines(Vec<MachineId>),
    Group(GroupId),
}

/// Proposition d'exécution par un agent IA. Le script de la bibliothèque, s'il y en a un, est déjà
/// résolu par l'appelant : `script_body` est le texte qui sera exécuté, `script_id` sa provenance.
#[derive(Debug, Clone)]
pub struct NewAiActionRequest {
    /// Client OAuth du jeton (`azp`).
    pub client_id: String,
    pub reason: String,
    pub shell: Shell,
    pub context: ExecContext,
    pub timeout_secs: u32,
    pub script_id: Option<ScriptId>,
    pub script_body: String,
    /// Paramètres figés à la proposition, jamais secrets (ce que la personne valide est ce qui
    /// s'exécute).
    pub parameters: Vec<JobParameter>,
    pub targets: AiActionTargets,
}

/// Proposition d'une session de dépannage visuel (spec MCP v2 §10) : une machine, une durée.
#[derive(Debug, Clone)]
pub struct NewAiDesktopRequest {
    /// Client OAuth du jeton (`azp`).
    pub client_id: String,
    pub reason: String,
    pub machine: MachineId,
    /// De [`MIN_SESSION_MINUTES`] à [`MAX_SESSION_MINUTES`].
    pub duration_minutes: u32,
}

/// Demande d'action, telle que stockée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiActionRequest {
    pub id: Uuid,
    /// Utilisateur pour qui l'agent agit : lui seul valide ou refuse.
    pub requested_by: String,
    pub client_id: String,
    pub kind: AiActionKind,
    pub reason: String,
    pub shell: Option<Shell>,
    pub context: Option<ExecContext>,
    pub timeout_secs: Option<u32>,
    pub script_id: Option<ScriptId>,
    pub script_body: Option<String>,
    pub script_sha256: Option<String>,
    /// Paramètres de l'exécution proposée (jamais secrets).
    pub parameters: Vec<JobParameter>,
    pub machine_ids: Vec<MachineId>,
    pub duration_minutes: Option<u32>,
    /// Fin de la session de dépannage visuel ouverte à la validation.
    pub session_closed_at: Option<OffsetDateTime>,
    /// État **effectif** : une demande `pending` échue se lit `expired`.
    pub status: AiActionStatus,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    pub decided_by: Option<String>,
    pub decided_at: Option<OffsetDateTime>,
    pub decision_note: Option<String>,
    pub execution_id: Option<Uuid>,
}

/// Filtre de la liste des demandes.
#[derive(Debug, Clone, Default)]
pub struct AiActionFilter {
    /// Demandes de cette personne seulement.
    pub requested_by: Option<String>,
    /// Demandes de ce client OAuth seulement (liste de l'agent IA : avec `requested_by`).
    pub client_id: Option<String>,
    /// État effectif.
    pub status: Option<AiActionStatus>,
}

/// Machine visée par une demande, telle qu'elle est **maintenant** dans l'organisation (affichage
/// de l'écran de validation et de la proposition).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiActionMachine {
    pub id: MachineId,
    pub hostname: String,
    pub os_family: Option<OsFamily>,
    /// En ligne et non désactivée : recevra l'ordre.
    pub online: bool,
}

/// Issue d'une validation réservée ([`Database::reserve_ai_action_request`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiActionOutcome {
    /// Exécution créée.
    Approved { execution_id: Uuid },
    /// Session de dépannage visuel ouverte (relais `session_id`).
    SessionOpened { session_id: Uuid },
    /// Validation impossible (réglage coupé, machines changées…) : jamais de retour à `pending`.
    Refused { code: &'static str, note: String },
}

#[derive(sqlx::FromRow)]
struct RequestRow {
    id: Uuid,
    requested_by: String,
    client_id: String,
    kind: String,
    reason: String,
    shell: Option<String>,
    context: Option<String>,
    timeout_secs: Option<i32>,
    script_id: Option<Uuid>,
    script_body: Option<String>,
    script_sha256: Option<String>,
    parameters: sqlx::types::Json<Vec<JobParameter>>,
    machine_ids: Vec<Uuid>,
    duration_minutes: Option<i32>,
    session_closed_at: Option<OffsetDateTime>,
    status: String,
    created_at: OffsetDateTime,
    expires_at: OffsetDateTime,
    decided_by: Option<String>,
    decided_at: Option<OffsetDateTime>,
    decision_note: Option<String>,
    execution_id: Option<Uuid>,
}

impl TryFrom<RequestRow> for AiActionRequest {
    type Error = Error;

    fn try_from(row: RequestRow) -> Result<Self> {
        Ok(Self {
            id: row.id,
            requested_by: row.requested_by,
            client_id: row.client_id,
            kind: AiActionKind::parse(&row.kind)?,
            reason: row.reason,
            shell: row.shell.as_deref().map(parse_shell).transpose()?,
            context: row.context.as_deref().map(parse_context).transpose()?,
            timeout_secs: row.timeout_secs.and_then(|t| u32::try_from(t).ok()),
            script_id: row.script_id.map(ScriptId),
            script_body: row.script_body,
            script_sha256: row.script_sha256,
            parameters: row.parameters.0,
            machine_ids: row.machine_ids.into_iter().map(MachineId).collect(),
            duration_minutes: row.duration_minutes.and_then(|d| u32::try_from(d).ok()),
            session_closed_at: row.session_closed_at,
            status: AiActionStatus::parse(&row.status)?,
            created_at: row.created_at,
            expires_at: row.expires_at,
            decided_by: row.decided_by,
            decided_at: row.decided_at,
            decision_note: row.decision_note,
            execution_id: row.execution_id,
        })
    }
}

/// Qui change l'état d'une demande `pending`, et ce qu'il voit d'une demande qui n'est pas la sienne.
#[derive(Debug, Clone, Copy)]
enum Closer<'a> {
    /// La personne dans la console : la demande d'une autre personne est interdite (`Forbidden`).
    Person,
    /// L'agent IA du client OAuth donné : la demande d'une autre personne ou d'un autre client est
    /// introuvable.
    Agent { client_id: &'a str },
}

impl<'a> Closer<'a> {
    /// Client OAuth auquel la demande doit être rattachée (agent IA seulement).
    fn client_id(self) -> Option<&'a str> {
        match self {
            Self::Person => None,
            Self::Agent { client_id } => Some(client_id),
        }
    }
}

/// Session close : machines, durée prévue, ouverture (validation), fermeture.
type ClosedSessionRow = (
    Vec<Uuid>,
    Option<i32>,
    Option<OffsetDateTime>,
    OffsetDateTime,
);

/// Demandes que le planificateur doit reprendre (`$1` : maintenant, `$2` : délai d'une validation
/// en secondes) : en attente échues, validations interrompues, sessions visuelles orphelines.
const SWEPT: &str = "(status = 'pending' AND expires_at <= $1) \
     OR (status = 'approving' AND decided_at <= $1 - make_interval(secs => $2)) \
     OR (kind = 'desktop_session' AND status = 'approved' AND session_closed_at IS NULL \
         AND decided_at + make_interval(mins => duration_minutes + 1) <= $1)";

/// État effectif : une demande `pending` échue se lit `expired`.
const EFFECTIVE_STATUS: &str =
    "CASE WHEN status = 'pending' AND expires_at <= now() THEN 'expired' ELSE status END";

fn columns() -> String {
    format!(
        "id, requested_by, client_id, kind, reason, shell, context, timeout_secs, script_id, \
         script_body, script_sha256, parameters, machine_ids, duration_minutes, session_closed_at, \
         {EFFECTIVE_STATUS} AS status, \
         created_at, expires_at, decided_by, decided_at, decision_note, execution_id"
    )
}

/// Texte libre écrit par un agent ou une personne : bornes de bord retirées, 1 à `max` caractères,
/// sans caractère de contrôle autre que saut de ligne et tabulation.
fn clean_text(kind: &str, value: &str, max: usize) -> Result<String> {
    let value = value.trim();
    if value.is_empty()
        || value.chars().count() > max
        || value
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t' && c != '\r')
    {
        return Err(Error::Invalid(format!(
            "{kind} : 1 à {max} caractères imprimables attendus"
        )));
    }
    Ok(value.to_owned())
}

/// Machines de l'organisation (non retirées) parmi `ids` ; `NotFound` s'il en manque une.
async fn resolve_machines(
    conn: &mut PgConnection,
    org: &OrgId,
    targets: &AiActionTargets,
) -> Result<Vec<Uuid>> {
    let mut machines: Vec<Uuid> = match targets {
        AiActionTargets::Machines(ids) => {
            let mut wanted: Vec<Uuid> = ids.iter().map(|m| m.0).collect();
            wanted.sort_unstable();
            wanted.dedup();
            if wanted.is_empty() || wanted.len() > MAX_MACHINES_PER_REQUEST {
                return Err(Error::Invalid(format!(
                    "de 1 à {MAX_MACHINES_PER_REQUEST} machines par demande"
                )));
            }
            let found: Vec<Uuid> = sqlx::query_scalar(
                "SELECT id FROM rmm.machines WHERE organization_id = $1 AND id = ANY($2) \
                 AND deleted_at IS NULL",
            )
            .bind(org.as_str())
            .bind(&wanted)
            .fetch_all(&mut *conn)
            .await?;
            if found.len() != wanted.len() {
                return Err(Error::NotFound);
            }
            found
        }
        AiActionTargets::Group(group) => {
            let known: Option<i32> = sqlx::query_scalar(
                "SELECT 1 FROM rmm.machine_groups WHERE organization_id = $1 AND id = $2",
            )
            .bind(org.as_str())
            .bind(group.0)
            .fetch_optional(&mut *conn)
            .await?;
            if known.is_none() {
                return Err(Error::NotFound);
            }
            let found: Vec<Uuid> = sqlx::query_scalar(
                "SELECT id FROM rmm.machines WHERE organization_id = $1 AND group_id = $2 \
                 AND deleted_at IS NULL",
            )
            .bind(org.as_str())
            .bind(group.0)
            .fetch_all(&mut *conn)
            .await?;
            if found.is_empty() || found.len() > MAX_MACHINES_PER_REQUEST {
                return Err(Error::Invalid(format!(
                    "le groupe doit compter de 1 à {MAX_MACHINES_PER_REQUEST} machines"
                )));
            }
            found
        }
    };
    machines.sort_unstable();
    Ok(machines)
}

/// Sérialise les propositions d'une même personne dans l'organisation (verrou consultatif de la
/// transaction) et vérifie les bornes des demandes en attente et des propositions de la dernière
/// heure : elles tiennent sous la concurrence.
async fn check_pending_bound(
    conn: &mut PgConnection,
    scope: &OrgScope,
    requested_by: &str,
) -> Result<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!(
            "ai_action_request:{}:{requested_by}",
            scope.org_id().as_str()
        ))
        .execute(&mut *conn)
        .await?;
    let pending: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM rmm.ai_action_request WHERE organization_id = $1 \
         AND requested_by = $2 AND status = 'pending' AND expires_at > now()",
    )
    .bind(scope.org_id().as_str())
    .bind(requested_by)
    .fetch_one(&mut *conn)
    .await?;
    // Retirées, expirées ou tranchées comptent aussi : la borne des demandes en attente seule
    // laisse une boucle proposition / retrait insérer sans fin (issue #89).
    let last_hour: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM rmm.ai_action_request WHERE organization_id = $1 \
         AND requested_by = $2 AND created_at > now() - interval '1 hour'",
    )
    .bind(scope.org_id().as_str())
    .bind(requested_by)
    .fetch_one(&mut *conn)
    .await?;
    if last_hour >= MAX_PROPOSALS_PER_HOUR {
        return Err(rejected(
            "too_many_requests",
            format!(
                "{MAX_PROPOSALS_PER_HOUR} demandes proposées dans la dernière heure : attendez \
                 avant d'en proposer d'autres"
            ),
        ));
    }
    if pending >= MAX_PENDING_PER_USER {
        return Err(rejected(
            "too_many_pending",
            format!(
                "{MAX_PENDING_PER_USER} demandes déjà en attente de validation : attendez \
                 qu'elles soient validées, refusées ou expirées, ou retirez-en (action_cancel)"
            ),
        ));
    }
    Ok(())
}

/// Paramètres d'une proposition d'agent IA : jamais secrets (leur valeur ne serait pas conservée
/// jusqu'à la validation), chacun avec sa valeur, noms et valeurs valides.
fn check_ai_parameters(parameters: &[JobParameter]) -> Result<()> {
    let mut wire = Vec::with_capacity(parameters.len());
    for parameter in parameters {
        let Some(value) = parameter.value.as_ref().filter(|_| !parameter.secret) else {
            return Err(Error::Invalid(format!(
                "paramètre « {} » : un agent IA ne passe pas de valeur secrète, lancez ce script \
                 depuis la console",
                parameter.name
            )));
        };
        wire.push(ScriptParameter {
            name: parameter.name.clone(),
            value: ParameterValue::new(value.as_str()),
        });
    }
    check_parameters(&wire).map_err(|error| Error::Invalid(error.to_string()))
}

impl Database {
    /// Enregistre la proposition d'un agent IA, au nom de la personne de la portée (audit
    /// `ai_action.proposed`, script intégral compris). Machines de l'organisation et non retirées
    /// (sinon [`Error::NotFound`]), 50 au plus ; script de 64 Kio au plus ; 10 demandes `pending`
    /// par personne et par organisation (`too_many_pending`), 30 propositions par heure
    /// (`too_many_requests`).
    pub async fn create_ai_action_request(
        &self,
        scope: &OrgScope,
        request: NewAiActionRequest,
    ) -> Result<AiActionRequest> {
        let reason = clean_text("justification", &request.reason, MAX_REASON_CHARS)?;
        check_script_body(&request.script_body)?;
        if request.script_body.len() > MAX_PROPOSED_SCRIPT_BYTES {
            return Err(Error::Invalid(format!(
                "script proposé par un agent : au plus {MAX_PROPOSED_SCRIPT_BYTES} octets"
            )));
        }
        if request.timeout_secs == 0 || request.timeout_secs > MAX_TIMEOUT_SECS {
            return Err(Error::Invalid(format!(
                "délai : de 1 à {MAX_TIMEOUT_SECS} secondes"
            )));
        }
        check_ai_parameters(&request.parameters)?;
        let requested_by = scope.actor().id();
        let mut tx = self.begin_write(scope).await?;
        check_pending_bound(tx.conn(), scope, &requested_by).await?;
        if let Some(script) = request.script_id {
            let known: Option<i32> = sqlx::query_scalar(
                "SELECT 1 FROM rmm.scripts WHERE organization_id = $1 AND id = $2",
            )
            .bind(scope.org_id().as_str())
            .bind(script.0)
            .fetch_optional(tx.conn())
            .await?;
            if known.is_none() {
                return Err(Error::NotFound);
            }
        }
        let machines = resolve_machines(tx.conn(), scope.org_id(), &request.targets).await?;
        let digest = body_digest(&request.script_body);
        let row: RequestRow = sqlx::query_as(&format!(
            "INSERT INTO rmm.ai_action_request (id, organization_id, requested_by, client_id, \
             kind, reason, shell, context, timeout_secs, script_id, script_body, script_sha256, \
             machine_ids, expires_at, parameters) \
             VALUES ($1, $2, $3, $4, 'execution', $5, $6, $7, $8, $9, $10, $11, $12, \
             now() + make_interval(secs => $13), $14) RETURNING {}",
            columns()
        ))
        .bind(Uuid::new_v4())
        .bind(scope.org_id().as_str())
        .bind(&requested_by)
        .bind(&request.client_id)
        .bind(&reason)
        .bind(shell_str(request.shell))
        .bind(context_str(request.context))
        .bind(i32::try_from(request.timeout_secs).unwrap_or(i32::MAX))
        .bind(request.script_id.map(|s| s.0))
        .bind(&request.script_body)
        .bind(&digest)
        .bind(&machines)
        .bind(REQUEST_TTL.as_seconds_f64())
        .bind(sqlx::types::Json(&request.parameters))
        .fetch_one(tx.conn())
        .await?;
        let created = AiActionRequest::try_from(row)?;
        tx.commit(
            AuditEvent::new("ai_action.proposed")
                .target("ai_action_request", created.id)
                .details(json!({
                    "request_id": created.id,
                    "kind": created.kind.as_str(),
                    "shell": shell_str(request.shell),
                    "context": context_str(request.context),
                    "timeout_secs": request.timeout_secs,
                    "script_sha256": digest,
                    "script": request.script_body,
                    "script_id": request.script_id,
                    "parameters": request.parameters,
                    "machine_ids": machines,
                    "reason": reason,
                })),
        )
        .await?;
        Ok(created)
    }

    /// Enregistre la proposition d'une **session de dépannage visuel** (spec MCP v2 §10), au nom
    /// de la personne de la portée : une machine de l'organisation, non retirée (sinon
    /// [`Error::NotFound`]), une durée de 5 à 30 minutes. Même borne des demandes en attente que les
    /// exécutions ; audit `ai_action.proposed`.
    pub async fn create_ai_desktop_request(
        &self,
        scope: &OrgScope,
        request: NewAiDesktopRequest,
    ) -> Result<AiActionRequest> {
        let reason = clean_text("justification", &request.reason, MAX_REASON_CHARS)?;
        if !(MIN_SESSION_MINUTES..=MAX_SESSION_MINUTES).contains(&request.duration_minutes) {
            return Err(Error::Invalid(format!(
                "durée de la session : de {MIN_SESSION_MINUTES} à {MAX_SESSION_MINUTES} minutes"
            )));
        }
        let requested_by = scope.actor().id();
        let mut tx = self.begin_write(scope).await?;
        check_pending_bound(tx.conn(), scope, &requested_by).await?;
        let machines = resolve_machines(
            tx.conn(),
            scope.org_id(),
            &AiActionTargets::Machines(vec![request.machine]),
        )
        .await?;
        let row: RequestRow = sqlx::query_as(&format!(
            "INSERT INTO rmm.ai_action_request (id, organization_id, requested_by, client_id, \
             kind, reason, machine_ids, duration_minutes, expires_at) \
             VALUES ($1, $2, $3, $4, 'desktop_session', $5, $6, $7, \
             now() + make_interval(secs => $8)) RETURNING {}",
            columns()
        ))
        .bind(Uuid::new_v4())
        .bind(scope.org_id().as_str())
        .bind(&requested_by)
        .bind(&request.client_id)
        .bind(&reason)
        .bind(&machines)
        .bind(i32::try_from(request.duration_minutes).unwrap_or(i32::MAX))
        .bind(REQUEST_TTL.as_seconds_f64())
        .fetch_one(tx.conn())
        .await?;
        let created = AiActionRequest::try_from(row)?;
        tx.commit(
            AuditEvent::new("ai_action.proposed")
                .target("ai_action_request", created.id)
                .details(json!({
                    "request_id": created.id,
                    "kind": created.kind.as_str(),
                    "machine_ids": machines,
                    "duration_minutes": request.duration_minutes,
                    "reason": reason,
                })),
        )
        .await?;
        Ok(created)
    }

    /// Fin d'une session de dépannage visuel ouverte à la validation (`session_closed_at`), audit
    /// `desktop.ai_session.close` au nom de la portée : motif, durée réelle, nombre d'actions de
    /// l'agent. Rend `false` si elle était déjà close (rien n'est écrit).
    pub async fn close_ai_desktop_session(
        &self,
        scope: &OrgScope,
        id: Uuid,
        reason: &str,
        actions: u32,
    ) -> Result<bool> {
        let mut tx = self.begin_write(scope).await?;
        let row: Option<ClosedSessionRow> = sqlx::query_as(
            "UPDATE rmm.ai_action_request SET session_closed_at = now() \
                 WHERE organization_id = $1 AND id = $2 AND kind = 'desktop_session' \
                 AND status = 'approved' AND session_closed_at IS NULL \
                 RETURNING machine_ids, duration_minutes, decided_at, session_closed_at",
        )
        .bind(scope.org_id().as_str())
        .bind(id)
        .fetch_optional(tx.conn())
        .await?;
        let Some((machines, duration, opened_at, closed_at)) = row else {
            return Ok(false);
        };
        let lasted = opened_at
            .map(|opened| (closed_at - opened).whole_seconds().max(0))
            .unwrap_or(0);
        tx.commit(
            AuditEvent::new("desktop.ai_session.close")
                .target("ai_action_request", id)
                .details(json!({
                    "request_id": id,
                    "machine_id": machines.first(),
                    "duration_minutes": duration,
                    "duration_secs": lasted,
                    "reason": reason,
                    "actions": actions,
                })),
        )
        .await?;
        Ok(true)
    }

    /// Une demande de la personne de la portée **proposée par le client OAuth `client_id`** : ce
    /// que l'agent IA peut lire. Celle d'une autre personne, d'un autre client ou d'une autre
    /// organisation est introuvable ([`Error::NotFound`]).
    pub async fn get_agent_ai_action_request(
        &self,
        scope: &OrgScope,
        id: Uuid,
        client_id: &str,
    ) -> Result<AiActionRequest> {
        let row: RequestRow = sqlx::query_as(&format!(
            "SELECT {} FROM rmm.ai_action_request WHERE organization_id = $1 AND id = $2 \
             AND requested_by = $3 AND client_id = $4",
            columns()
        ))
        .bind(scope.org_id().as_str())
        .bind(id)
        .bind(scope.actor().id())
        .bind(client_id)
        .fetch_optional(self.pool())
        .await?
        .ok_or(Error::NotFound)?;
        row.try_into()
    }

    /// Une demande de l'organisation de la portée.
    pub async fn get_ai_action_request(
        &self,
        scope: &OrgScope,
        id: Uuid,
    ) -> Result<AiActionRequest> {
        let row: RequestRow = sqlx::query_as(&format!(
            "SELECT {} FROM rmm.ai_action_request WHERE organization_id = $1 AND id = $2",
            columns()
        ))
        .bind(scope.org_id().as_str())
        .bind(id)
        .fetch_optional(self.pool())
        .await?
        .ok_or(Error::NotFound)?;
        row.try_into()
    }

    /// Demandes de l'organisation de la portée, des plus récentes aux plus anciennes.
    pub async fn list_ai_action_requests(
        &self,
        scope: &OrgScope,
        filter: &AiActionFilter,
        page: PageRequest,
    ) -> Result<Page<AiActionRequest>> {
        let rows: Vec<RequestRow> = sqlx::query_as(&format!(
            "SELECT {} FROM rmm.ai_action_request WHERE organization_id = $1 \
             AND ($2::text IS NULL OR requested_by = $2) \
             AND ($3::text IS NULL OR {EFFECTIVE_STATUS} = $3) \
             AND ($6::text IS NULL OR client_id = $6) \
             ORDER BY created_at DESC, id LIMIT $4 OFFSET $5",
            columns()
        ))
        .bind(scope.org_id().as_str())
        .bind(filter.requested_by.as_deref())
        .bind(filter.status.map(AiActionStatus::as_str))
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .bind(filter.client_id.as_deref())
        .fetch_all(self.pool())
        .await?;
        let items = rows
            .into_iter()
            .map(AiActionRequest::try_from)
            .collect::<Result<Vec<_>>>()?;
        Ok(page.into_page(items))
    }

    /// Pourquoi une demande `pending` de la personne de la portée n'a pas pu changer d'état :
    /// introuvable, pas la sienne (`Forbidden` pour la personne dans la console ; introuvable pour
    /// l'agent IA, comme celle d'un autre client OAuth), déjà décidée, ou expirée.
    async fn explain_not_pending(&self, scope: &OrgScope, id: Uuid, closer: Closer<'_>) -> Error {
        let current = match self.get_ai_action_request(scope, id).await {
            Ok(current) => current,
            Err(error) => return error,
        };
        let not_theirs = current.requested_by != scope.actor().id()
            || closer
                .client_id()
                .is_some_and(|client| client != current.client_id);
        if not_theirs {
            return match closer {
                Closer::Person => Error::Forbidden(Capability::RunCommands),
                Closer::Agent { .. } => Error::NotFound,
            };
        }
        match current.status {
            AiActionStatus::Expired => rejected("expired", "la demande a expiré"),
            _ => rejected(
                "already_decided",
                format!("la demande est déjà {}", current.status.as_str()),
            ),
        }
    }

    /// Réserve une demande `pending` non échue de la personne de la portée pour la valider
    /// (`pending` → `approving`, mise à jour conditionnelle : deux validations concurrentes, une
    /// seule gagne). Sinon : [`Error::NotFound`], [`Error::Forbidden`] (demande d'une autre
    /// personne, laissée `pending`), `already_decided` ou `expired`.
    pub async fn reserve_ai_action_request(
        &self,
        scope: &OrgScope,
        id: Uuid,
    ) -> Result<AiActionRequest> {
        let row: Option<RequestRow> = sqlx::query_as(&format!(
            "UPDATE rmm.ai_action_request SET status = 'approving', decided_by = $3, \
             decided_at = now() \
             WHERE organization_id = $1 AND id = $2 AND requested_by = $3 \
             AND status = 'pending' AND expires_at > now() RETURNING {}",
            columns()
        ))
        .bind(scope.org_id().as_str())
        .bind(id)
        .bind(scope.actor().id())
        .fetch_optional(self.pool())
        .await?;
        match row {
            Some(row) => row.try_into(),
            None => Err(self.explain_not_pending(scope, id, Closer::Person).await),
        }
    }

    /// Termine une validation réservée : `approved` avec l'exécution créée (audit
    /// `ai_action.approved`), ou `refused` avec le motif (audit `ai_action.refused`).
    pub async fn finish_ai_action_request(
        &self,
        scope: &OrgScope,
        id: Uuid,
        outcome: AiActionOutcome,
    ) -> Result<AiActionRequest> {
        let mut tx = self.begin_write(scope).await?;
        let (status, execution_id, note, code, session_id) = match &outcome {
            AiActionOutcome::Approved { execution_id } => {
                ("approved", Some(*execution_id), None, None, None)
            }
            AiActionOutcome::SessionOpened { session_id } => {
                ("approved", None, None, None, Some(*session_id))
            }
            AiActionOutcome::Refused { code, note } => {
                ("refused", None, Some(note.as_str()), Some(*code), None)
            }
        };
        let row: RequestRow = sqlx::query_as(&format!(
            "UPDATE rmm.ai_action_request SET status = $3, execution_id = $4, \
             decision_note = coalesce($5, decision_note) \
             WHERE organization_id = $1 AND id = $2 AND status = 'approving' RETURNING {}",
            columns()
        ))
        .bind(scope.org_id().as_str())
        .bind(id)
        .bind(status)
        .bind(execution_id)
        .bind(note)
        .fetch_optional(tx.conn())
        .await?
        .ok_or(Error::NotFound)?;
        let finished = AiActionRequest::try_from(row)?;
        let action = match outcome {
            AiActionOutcome::Approved { .. } | AiActionOutcome::SessionOpened { .. } => {
                "ai_action.approved"
            }
            AiActionOutcome::Refused { .. } => "ai_action.refused",
        };
        let mut details = json!({
            "request_id": id,
            "kind": finished.kind.as_str(),
            "decided_by": finished.decided_by,
            "decision_note": finished.decision_note,
            "refusal_code": code,
            "execution_id": finished.execution_id,
        });
        if let Some(session_id) = session_id {
            details["session_id"] = json!(session_id);
            details["duration_minutes"] = json!(finished.duration_minutes);
        }
        tx.commit(
            AuditEvent::new(action)
                .target("ai_action_request", id)
                .details(details),
        )
        .await?;
        Ok(finished)
    }

    /// Refus d'une demande `pending` par la personne pour qui l'agent agit (audit
    /// `ai_action.refused`, motif facultatif rendu à l'agent).
    pub async fn refuse_ai_action_request(
        &self,
        scope: &OrgScope,
        id: Uuid,
        note: Option<&str>,
    ) -> Result<AiActionRequest> {
        let note = note
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(|n| clean_text("motif", n, MAX_NOTE_CHARS))
            .transpose()?;
        self.close_pending(
            scope,
            id,
            "refused",
            note,
            "ai_action.refused",
            Closer::Person,
        )
        .await
    }

    /// Retrait d'une demande `pending` par l'agent IA qui l'a proposée (outil `action_cancel` ;
    /// audit `ai_action.cancelled`) : la personne de la portée et le client OAuth `client_id`. Ne
    /// touche à aucune exécution. La demande d'une autre personne ou d'un autre client est
    /// introuvable.
    pub async fn cancel_ai_action_request(
        &self,
        scope: &OrgScope,
        id: Uuid,
        client_id: &str,
    ) -> Result<AiActionRequest> {
        self.close_pending(
            scope,
            id,
            "cancelled",
            None,
            "ai_action.cancelled",
            Closer::Agent { client_id },
        )
        .await
    }

    async fn close_pending(
        &self,
        scope: &OrgScope,
        id: Uuid,
        status: &'static str,
        note: Option<String>,
        action: &'static str,
        closer: Closer<'_>,
    ) -> Result<AiActionRequest> {
        let mut tx = self.begin_write(scope).await?;
        let row: Option<RequestRow> = sqlx::query_as(&format!(
            "UPDATE rmm.ai_action_request SET status = $4, decided_by = $3, decided_at = now(), \
             decision_note = $5 \
             WHERE organization_id = $1 AND id = $2 AND requested_by = $3 \
             AND ($6::text IS NULL OR client_id = $6) \
             AND status = 'pending' AND expires_at > now() RETURNING {}",
            columns()
        ))
        .bind(scope.org_id().as_str())
        .bind(id)
        .bind(scope.actor().id())
        .bind(status)
        .bind(note.as_deref())
        .bind(closer.client_id())
        .fetch_optional(tx.conn())
        .await?;
        let Some(row) = row else {
            drop(tx);
            return Err(self.explain_not_pending(scope, id, closer).await);
        };
        let closed = AiActionRequest::try_from(row)?;
        tx.commit(
            AuditEvent::new(action)
                .target("ai_action_request", id)
                .details(json!({
                    "request_id": id,
                    "decided_by": closed.decided_by,
                    "decision_note": closed.decision_note,
                    "execution_id": closed.execution_id,
                })),
        )
        .await?;
        Ok(closed)
    }

    /// Machines de l'organisation, non retirées, parmi `ids` (les autres n'y sont pas : retirées,
    /// ou passées dans une autre organisation).
    pub async fn ai_action_machines(
        &self,
        scope: &OrgScope,
        ids: &[MachineId],
    ) -> Result<Vec<AiActionMachine>> {
        let ids: Vec<Uuid> = ids.iter().map(|m| m.0).collect();
        let rows: Vec<(Uuid, String, Option<String>, bool)> = sqlx::query_as(
            "SELECT id, hostname, os_family, (status = 'online' AND disabled_at IS NULL) \
             FROM rmm.machines WHERE organization_id = $1 AND id = ANY($2) \
             AND deleted_at IS NULL ORDER BY lower(hostname), id",
        )
        .bind(scope.org_id().as_str())
        .bind(&ids)
        .fetch_all(self.pool())
        .await?;
        rows.into_iter()
            .map(|(id, hostname, os_family, online)| {
                Ok(AiActionMachine {
                    id: MachineId(id),
                    hostname,
                    os_family: os_family.as_deref().map(parse_os_family).transpose()?,
                    online,
                })
            })
            .collect()
    }

    /// Supprime, toutes organisations confondues, les demandes **closes** (validées, refusées,
    /// expirées ou retirées) proposées avant la rétention (`RMM_AUDIT_RETENTION_DAYS`, la même que
    /// le journal d'audit, qui garde la trace de chaque proposition) : la table reste bornée dans le
    /// temps (issue #89). Une demande en attente ou en cours de validation n'est jamais supprimée.
    /// Maintenance système : elle ne rend aucune donnée. Rend le nombre de demandes supprimées.
    pub async fn purge_ai_action_requests_older_than(&self, retention_days: u32) -> Result<u64> {
        let days = i32::try_from(retention_days).unwrap_or(i32::MAX);
        let done = sqlx::query(
            "DELETE FROM rmm.ai_action_request \
             WHERE status IN ('approved', 'refused', 'expired', 'cancelled') \
             AND created_at < now() - make_interval(days => $1)",
        )
        .bind(days)
        .execute(self.pool())
        .await?;
        let deleted = done.rows_affected();
        tracing::info!(
            retention_days,
            deleted,
            "purge des demandes d'action des agents IA"
        );
        Ok(deleted)
    }

    /// Système (planificateur) : organisations qui ont des demandes `pending` échues à `now`.
    pub async fn scheduler_expired_ai_action_orgs(
        &self,
        now: OffsetDateTime,
    ) -> Result<Vec<OrgId>> {
        let orgs: Vec<String> = sqlx::query_scalar(&format!(
            "SELECT DISTINCT organization_id FROM rmm.ai_action_request WHERE {SWEPT} \
             ORDER BY organization_id"
        ))
        .bind(now)
        .bind(APPROVING_TIMEOUT.as_seconds_f64())
        .fetch_all(self.pool())
        .await?;
        orgs.into_iter().map(OrgId::new).collect()
    }

    /// Balayage du planificateur dans l'organisation de la portée, à `now` :
    /// - demandes `pending` échues → `expired` (audit `ai_action.expired`) ;
    /// - validations restées `approving` plus de [`APPROVING_TIMEOUT`] (arrêt brutal du serveur
    ///   entre la réservation et la fin de la validation) → `refused`, motif `interrupted` (audit
    ///   `ai_action.refused`) : elles ne restent jamais bloquées ; l'exécution a pu partir, l'audit
    ///   `command.run` le dirait ;
    /// - sessions de dépannage visuel validées dont l'échéance est passée d'une minute sans fin
    ///   enregistrée (serveur redémarré pendant la session) → closes (audit
    ///   `desktop.ai_session.close`, motif `interrupted`).
    ///
    /// Rend le nombre de demandes expirées.
    pub async fn expire_ai_action_requests(
        &self,
        scope: &OrgScope,
        now: OffsetDateTime,
    ) -> Result<u32> {
        let mut tx = self.begin_write(scope).await?;
        let expired: Vec<Uuid> = sqlx::query_scalar(
            "UPDATE rmm.ai_action_request SET status = 'expired' \
             WHERE organization_id = $1 AND status = 'pending' AND expires_at <= $2 \
             RETURNING id",
        )
        .bind(scope.org_id().as_str())
        .bind(now)
        .fetch_all(tx.conn())
        .await?;
        let interrupted: Vec<Uuid> = sqlx::query_scalar(
            "UPDATE rmm.ai_action_request SET status = 'refused', \
             decision_note = 'validation interrompue (arrêt du serveur) : reproposez l''action' \
             WHERE organization_id = $1 AND status = 'approving' \
             AND decided_at <= $2 - make_interval(secs => $3) RETURNING id",
        )
        .bind(scope.org_id().as_str())
        .bind(now)
        .bind(APPROVING_TIMEOUT.as_seconds_f64())
        .fetch_all(tx.conn())
        .await?;
        let orphans: Vec<(Uuid, Vec<Uuid>)> = sqlx::query_as(
            "UPDATE rmm.ai_action_request SET session_closed_at = $2 \
             WHERE organization_id = $1 AND kind = 'desktop_session' AND status = 'approved' \
             AND session_closed_at IS NULL \
             AND decided_at + make_interval(mins => duration_minutes + 1) <= $2 \
             RETURNING id, machine_ids",
        )
        .bind(scope.org_id().as_str())
        .bind(now)
        .fetch_all(tx.conn())
        .await?;
        let mut events: Vec<AuditEvent> = expired
            .iter()
            .map(|id| {
                AuditEvent::new("ai_action.expired")
                    .target("ai_action_request", id)
                    .details(json!({ "request_id": id }))
            })
            .collect();
        events.extend(interrupted.iter().map(|id| {
            AuditEvent::new("ai_action.refused")
                .target("ai_action_request", id)
                .details(json!({
                    "request_id": id,
                    "refusal_code": "interrupted",
                    "decision_note": "validation interrompue (arrêt du serveur)",
                }))
        }));
        events.extend(orphans.iter().map(|(id, machines)| {
            AuditEvent::new("desktop.ai_session.close")
                .target("ai_action_request", id)
                .details(json!({
                    "request_id": id,
                    "machine_id": machines.first(),
                    "reason": "interrupted",
                }))
        }));
        let Some(last) = events.pop() else {
            // Rien à écrire : la transaction est annulée sans écrire.
            return Ok(0);
        };
        for event in &events {
            tx.audit_also(scope, event).await?;
        }
        tx.commit(last).await?;
        Ok(u32::try_from(expired.len()).unwrap_or(u32::MAX))
    }
}
