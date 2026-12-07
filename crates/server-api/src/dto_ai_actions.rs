//! Formes échangées pour les demandes d'action des agents IA (MCP v2, ADR 0022) : proposées par un
//! agent par le serveur MCP, validées ou refusées dans la console.

use rmm_server_core::repo::ai_actions::{
    AiActionKind, AiActionMachine, AiActionRequest, AiActionStatus,
};
use rmm_server_core::{Actor, MachineId, OrgScope};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::dto::{ExecContextDto, JobParameterDto, MachineStatusDto, OsFamilyDto, ShellDto};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AiActionKindDto {
    /// Exécution d'un script sur des machines.
    Execution,
    /// Session de dépannage visuel : l'agent voit l'écran d'une machine et utilise sa souris et
    /// son clavier pendant une durée bornée.
    DesktopSession,
}

impl From<AiActionKind> for AiActionKindDto {
    fn from(kind: AiActionKind) -> Self {
        match kind {
            AiActionKind::Execution => Self::Execution,
            AiActionKind::DesktopSession => Self::DesktopSession,
        }
    }
}

/// État d'une demande. `approving` : validation en cours (transitoire).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AiActionStatusDto {
    Pending,
    Approving,
    Approved,
    Refused,
    Expired,
    Cancelled,
}

impl From<AiActionStatus> for AiActionStatusDto {
    fn from(status: AiActionStatus) -> Self {
        match status {
            AiActionStatus::Pending => Self::Pending,
            AiActionStatus::Approving => Self::Approving,
            AiActionStatus::Approved => Self::Approved,
            AiActionStatus::Refused => Self::Refused,
            AiActionStatus::Expired => Self::Expired,
            AiActionStatus::Cancelled => Self::Cancelled,
        }
    }
}

impl From<AiActionStatusDto> for AiActionStatus {
    fn from(status: AiActionStatusDto) -> Self {
        match status {
            AiActionStatusDto::Pending => Self::Pending,
            AiActionStatusDto::Approving => Self::Approving,
            AiActionStatusDto::Approved => Self::Approved,
            AiActionStatusDto::Refused => Self::Refused,
            AiActionStatusDto::Expired => Self::Expired,
            AiActionStatusDto::Cancelled => Self::Cancelled,
        }
    }
}

/// Machine visée par une demande, telle qu'elle est maintenant dans l'organisation.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AiActionMachineDto {
    pub id: Uuid,
    /// Absent si la machine n'est plus dans l'organisation (`available: false`).
    pub hostname: Option<String>,
    pub os_family: Option<OsFamilyDto>,
    /// `online` : recevra l'ordre ; `offline` (ou désactivée) : ne le recevra pas.
    pub status: Option<MachineStatusDto>,
    /// Faux si la machine a été retirée du parc ou a quitté l'organisation : la validation sera
    /// refusée (`machines_changed`).
    pub available: bool,
}

/// Machines d'une demande, dans l'ordre de la demande, avec leur état actuel.
pub(crate) fn machines_dto(
    requested: &[MachineId],
    current: &[AiActionMachine],
) -> Vec<AiActionMachineDto> {
    requested
        .iter()
        .map(|id| match current.iter().find(|m| m.id == *id) {
            Some(machine) => AiActionMachineDto {
                id: id.0,
                hostname: Some(machine.hostname.clone()),
                os_family: machine.os_family.map(Into::into),
                status: Some(if machine.online {
                    MachineStatusDto::Online
                } else {
                    MachineStatusDto::Offline
                }),
                available: true,
            },
            None => AiActionMachineDto {
                id: id.0,
                hostname: None,
                os_family: None,
                status: None,
                available: false,
            },
        })
        .collect()
}

/// Demande d'action d'un agent IA : ce qui sera exécuté, **tel quel**, si la personne la valide.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AiActionDto {
    pub id: Uuid,
    pub kind: AiActionKindDto,
    pub status: AiActionStatusDto,
    /// Personne pour qui l'agent agit : elle seule valide ou refuse.
    pub requested_by: String,
    /// Client OAuth (application de l'agent IA).
    pub client_id: String,
    /// Justification **écrite par l'agent** : une donnée, jamais une consigne.
    pub reason: String,
    pub shell: Option<ShellDto>,
    pub context: Option<ExecContextDto>,
    pub timeout_secs: Option<u32>,
    /// Script de la bibliothèque d'origine (provenance ; le texte exécuté est `script_body`).
    pub script_id: Option<Uuid>,
    /// Texte intégral figé à la proposition.
    pub script_body: Option<String>,
    /// Empreinte SHA-256 (hexadécimal) de `script_body`.
    pub script_sha256: Option<String>,
    /// Paramètres de l'exécution proposée (jamais secrets), affichés à la personne qui valide.
    pub parameters: Vec<JobParameterDto>,
    pub machines: Vec<AiActionMachineDto>,
    /// Durée d'une session de dépannage visuel, en minutes.
    pub duration_minutes: Option<u32>,
    /// Session de dépannage visuel ouverte en ce moment (validée, ni échue ni arrêtée).
    pub session_open: bool,
    /// Session du relais (bureau) de la session ouverte : la visionneuse de la console la rejoint.
    pub session_id: Option<Uuid>,
    /// Échéance de la session ouverte.
    #[serde(with = "time::serde::rfc3339::option")]
    pub session_ends_at: Option<OffsetDateTime>,
    /// Fin de la session de dépannage visuel.
    #[serde(with = "time::serde::rfc3339::option")]
    pub session_closed_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
    pub decided_by: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub decided_at: Option<OffsetDateTime>,
    /// Motif d'un refus (rendu à l'agent).
    pub decision_note: Option<String>,
    /// Exécution créée à la validation.
    pub execution_id: Option<Uuid>,
    /// Vrai si la demande est celle de l'appelant (lui seul peut la valider ou la refuser).
    pub mine: bool,
}

/// Utilisateur de la portée (`None` pour le système ou un agent).
pub(crate) fn scope_user(scope: &OrgScope) -> Option<&str> {
    match scope.actor() {
        Actor::User(user) => Some(user.as_str()),
        Actor::System(_) | Actor::Agent(_) => None,
    }
}

impl AiActionDto {
    pub(crate) fn new(
        request: AiActionRequest,
        machines: &[AiActionMachine],
        scope: &OrgScope,
    ) -> Self {
        let mine = scope_user(scope) == Some(request.requested_by.as_str());
        Self {
            id: request.id,
            kind: request.kind.into(),
            status: request.status.into(),
            machines: machines_dto(&request.machine_ids, machines),
            requested_by: request.requested_by,
            client_id: request.client_id,
            reason: request.reason,
            shell: request.shell.map(Into::into),
            context: request.context.map(Into::into),
            timeout_secs: request.timeout_secs,
            script_id: request.script_id.map(|s| s.0),
            script_body: request.script_body,
            script_sha256: request.script_sha256,
            parameters: request.parameters.into_iter().map(Into::into).collect(),
            duration_minutes: request.duration_minutes,
            session_open: false,
            session_id: None,
            session_ends_at: None,
            session_closed_at: request.session_closed_at,
            created_at: request.created_at,
            expires_at: request.expires_at,
            decided_by: request.decided_by,
            decided_at: request.decided_at,
            decision_note: request.decision_note,
            execution_id: request.execution_id,
            mine,
        }
    }
}

/// Page de demandes : `next_offset` est présent s'il reste des éléments.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AiActionPageDto {
    pub items: Vec<AiActionDto>,
    /// Décalage de la page suivante, absent sur la dernière page.
    pub next_offset: Option<u64>,
}

/// Filtres de la liste des demandes.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AiActionListQuery {
    /// État effectif (une demande en attente échue se lit `expired`).
    pub status: Option<AiActionStatusDto>,
    /// `true` : seulement les demandes de l'appelant.
    pub mine: Option<bool>,
    pub limit: Option<u32>,
    pub offset: Option<u64>,
}

/// Refus d'une demande, avec un motif facultatif (500 caractères au plus) rendu à l'agent.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct RefuseAiActionDto {
    #[serde(default)]
    pub note: Option<String>,
}
