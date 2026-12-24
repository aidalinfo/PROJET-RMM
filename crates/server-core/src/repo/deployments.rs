//! Déploiements de paquets et de correctifs Windows (lot 5), paquets Linux (lot 9), état par
//! machine, journal d'exécution.
//!
//! **Cohérence du système** ([`incompatibility`]) : un paquet Windows (MSI, EXE, winget) ou des
//! correctifs Windows ne vont qu'à Windows, un `.deb` ou un `.rpm` qu'à Linux, et un `.rpm` ne va
//! pas sur une distribution connue de la famille Debian (ni l'inverse). À la création, une machine
//! **désignée une à une** qui ne convient pas fait refuser le déploiement
//! ([`Error::IncompatibleTargets`], rien n'est créé) : l'opérateur l'a choisie, il doit corriger sa
//! sélection. Dans un **groupe**, souvent mixte, elle est figée « non applicable »
//! ([`TargetStatus::NotApplicable`]) : jamais envoyée, jamais relancée, pas comptée en échec.
//!
//! Tout l'état du planificateur (`rmm-server-tasks`) est ici, en base : un redémarrage du serveur
//! reprend là où il en était. Une cible passe `pending` → `running` par une **réservation** en base
//! ([`Database::claim_targets`]) **avant** l'envoi de l'ordre : une cible `running` n'est jamais
//! renvoyée ; si son résultat ne vient pas (agent coupé, message perdu), l'échéance
//! ([`Database::expire_overdue_targets`]) la clôt en échec explicite, relançable.
//!
//! **Annulation** ([`Database::cancel_deployment`]) : les machines en attente sont closes, et l'arrêt
//! des installations de paquet en cours est demandé aux agents qui savent le faire
//! ([`Database::stoppable_targets`]). La cible ne se clôt que sur leur réponse, ou à l'échéance.
//!
//! Les fonctions marquées « système » servent le planificateur : elles parcourent toutes les
//! organisations et ne rendent que des identifiants avec leur organisation ; toute écriture se fait
//! ensuite avec une portée de cette organisation (C1, C2).

use std::collections::{HashMap, HashSet};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rmm_protocol::handshake::{AgentCapability, OsFamily};
use rmm_protocol::ids::{AgentId, DeploymentId};
use rmm_protocol::messages::{AgentMessage, Correlation, PackageStage};
use rmm_protocol::package::{
    InstallStatus, InstallUpdatesResult, PackageResult, REBOOT_REQUIRED_EXIT_CODE,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::audit::AuditEvent;
use crate::db::Database;
use crate::error::{Error, Result, unexpected};
use crate::ids::{GroupId, MachineId, MaintenanceWindowId, PackageVersionId};
use crate::metrics;
use crate::page::{Page, PageRequest};
use crate::repo::machines::capability_name;
use crate::repo::maintenance::WINDOW_DELETED_EVENT;
use crate::repo::packages::{PackageKind, sha256_from_db};
use crate::repo::{agent_key, clean_name, parse_os_family};
use crate::scope::{OrgId, OrgScope};
use crate::store::sha256_hex;

/// Nombre maximal de machines visées par un déploiement.
pub const MAX_MACHINES_PER_DEPLOYMENT: usize = 1_000;
/// Simultanéité par défaut (installations en cours à la fois, par déploiement).
pub const DEFAULT_MAX_CONCURRENCY: u32 = 10;
/// Durée de validité par défaut d'un déploiement après son début programmé.
pub const DEFAULT_VALIDITY: time::Duration = time::Duration::days(7);
/// Durée de validité maximale.
pub const MAX_VALIDITY: time::Duration = time::Duration::days(90);
/// Début programmé au plus tard, après la création (issue #280) : une date venue du client n'entre
/// dans aucun calcul avant d'être bornée.
pub const MAX_START_DELAY: time::Duration = time::Duration::days(365);
/// Déploiements actifs (programmés ou en cours) au plus par organisation (issue #282) : le travail
/// d'un passage du planificateur imputable à une organisation reste borné.
pub const MAX_ACTIVE_DEPLOYMENTS_PER_ORG: i64 = 200;
/// Délai d'installation par défaut des correctifs Windows.
pub const DEFAULT_UPDATES_TIMEOUT_SECS: u32 = 4 * 3600;
/// Motif d'une machine dont les correctifs en attente n'ont jamais été relevés : rien ne dit qu'elle
/// est à jour, le déploiement ne peut donc pas y réussir. Traduit par la console
/// (`utils/deployment-events.ts`).
pub const UPDATES_NEVER_SCANNED_REASON: &str = "correctifs jamais relevés sur cette machine : rien n'a été installé, rafraîchissez ses correctifs puis relancez";
/// Nombre maximal de correctifs nommés dans un déploiement.
pub const MAX_UPDATE_IDS: usize = 500;
/// Journal d'une annulation, par machine en cours d'installation (traduit par la console).
const STOP_REQUESTED: &str = "arrêt de l'installation demandé à l'agent";
const STOP_UNSUPPORTED_AGENT: &str =
    "agent trop ancien pour arrêter une installation en cours : elle se poursuit";
const STOP_UNSUPPORTED_UPDATES: &str =
    "une installation de correctifs Windows en cours ne s'interrompt pas : elle se poursuit";
const STOP_TOO_LATE: &str =
    "trop tard pour arrêter : l'installation se termine, son résultat sera enregistré";
/// Dernière réponse à la demande d'arrêt par machine (`stop_requested`, `stop_unsupported`,
/// `stop_too_late`) : le journal du déploiement `$2` de l'organisation `$1`, lu une seule fois.
const STOP_JOIN: &str = "LEFT JOIN (SELECT DISTINCT ON (e.machine_id) e.machine_id, e.kind \
     FROM rmm.deployment_events e WHERE e.organization_id = $1 AND e.deployment_id = $2 \
     AND e.kind IN ('stop_requested', 'stop_unsupported', 'stop_too_late') \
     ORDER BY e.machine_id, e.id DESC) s ON s.machine_id = t.machine_id AND t.status = 'running'";
/// Fin de journal d'installeur conservée par machine.
pub const MAX_LOG_TAIL_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeploymentKind {
    Package,
    WindowsUpdates,
}

impl DeploymentKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Package => "package",
            Self::WindowsUpdates => "windows_updates",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        match value {
            "package" => Ok(Self::Package),
            "windows_updates" => Ok(Self::WindowsUpdates),
            other => Err(unexpected("deployments.kind", other)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeploymentStatus {
    /// Aucune machine encore servie (début programmé, fenêtre fermée, machines hors ligne).
    Scheduled,
    Running,
    /// Plus aucune machine en attente ni en cours.
    Completed,
    Cancelled,
}

impl DeploymentStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Scheduled => "scheduled",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        match value {
            "scheduled" => Ok(Self::Scheduled),
            "running" => Ok(Self::Running),
            "completed" => Ok(Self::Completed),
            "cancelled" => Ok(Self::Cancelled),
            other => Err(unexpected("deployments.status", other)),
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Scheduled | Self::Running)
    }
}

/// État d'installation sur une machine (lot 5 critère 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetStatus {
    Pending,
    Running,
    Succeeded,
    /// Réussi, redémarrage requis (code 3010 ou indication de l'agent).
    SucceededRebootRequired,
    Failed,
    /// La machine n'a pas été jointe avant l'échéance du déploiement.
    Offline,
    Cancelled,
    /// Machine d'un groupe dont le système ne convient pas au contenu déployé : rien ne lui est
    /// envoyé (motif dans `failure_reason`).
    NotApplicable,
}

impl TargetStatus {
    pub const ALL: [TargetStatus; 8] = [
        Self::Pending,
        Self::Running,
        Self::Succeeded,
        Self::SucceededRebootRequired,
        Self::Failed,
        Self::Offline,
        Self::Cancelled,
        Self::NotApplicable,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::SucceededRebootRequired => "succeeded_reboot_required",
            Self::Failed => "failed",
            Self::Offline => "offline",
            Self::Cancelled => "cancelled",
            Self::NotApplicable => "not_applicable",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|s| s.as_str() == value)
            .ok_or_else(|| unexpected("deployment_targets.status", value))
    }

    pub fn is_success(self) -> bool {
        matches!(self, Self::Succeeded | Self::SucceededRebootRequired)
    }
}

/// Machines visées : une sélection, ou les machines actives d'un groupe à la création.
#[derive(Debug, Clone)]
pub enum DeploymentTargets {
    Machines(Vec<MachineId>),
    Group(GroupId),
}

/// Ce qui est déployé.
#[derive(Debug, Clone)]
pub enum DeploymentPayload {
    Package(PackageVersionId),
    /// Correctifs nommés (`UpdateID`) ; vide : tous les correctifs en attente relevés sur chaque
    /// machine au moment de l'envoi.
    WindowsUpdates(Vec<String>),
}

#[derive(Debug, Clone)]
pub struct NewDeployment {
    pub name: String,
    pub payload: DeploymentPayload,
    pub targets: DeploymentTargets,
    /// Début programmé ; `None` : tout de suite.
    pub start_at: Option<OffsetDateTime>,
    /// Échéance ; `None` : début + 7 jours.
    pub expires_at: Option<OffsetDateTime>,
    pub maintenance_window: Option<MaintenanceWindowId>,
    pub max_concurrency: Option<u32>,
    /// Tentatives automatiques par machine (1 : pas de relance automatique).
    pub max_attempts: Option<u32>,
    pub timeout_secs: Option<u32>,
}

/// Copie du paquet déployé, gardée par l'historique (critère 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageSnapshot {
    pub name: String,
    pub version: String,
    pub kind: PackageKind,
    pub sha256: Option<[u8; 32]>,
}

/// Décompte des machines par état.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TargetCounts {
    pub pending: u32,
    pub running: u32,
    pub succeeded: u32,
    pub succeeded_reboot_required: u32,
    pub failed: u32,
    pub offline: u32,
    pub cancelled: u32,
    pub not_applicable: u32,
}

impl TargetCounts {
    pub fn total(&self) -> u32 {
        self.pending
            + self.running
            + self.succeeded
            + self.succeeded_reboot_required
            + self.failed
            + self.offline
            + self.cancelled
            + self.not_applicable
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deployment {
    pub id: DeploymentId,
    pub name: String,
    pub kind: DeploymentKind,
    pub package_version_id: Option<PackageVersionId>,
    pub package: Option<PackageSnapshot>,
    pub update_ids: Vec<String>,
    pub target_group_id: Option<GroupId>,
    pub maintenance_window_id: Option<MaintenanceWindowId>,
    pub start_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    pub max_concurrency: u32,
    pub max_attempts: u32,
    pub timeout_secs: u32,
    pub status: DeploymentStatus,
    pub created_by: String,
    pub created_at: OffsetDateTime,
    pub finished_at: Option<OffsetDateTime>,
    pub cancelled_at: Option<OffsetDateTime>,
    pub counts: TargetCounts,
}

/// État d'une machine dans un déploiement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeploymentTarget {
    pub deployment_id: DeploymentId,
    pub machine_id: MachineId,
    pub hostname: String,
    /// La machine a été retirée du parc (ADR 0012) : son état reste l'historique du déploiement.
    pub machine_deleted: bool,
    pub status: TargetStatus,
    pub attempts: u32,
    /// Étape en cours rapportée par l'agent (`downloading`, `verifying`, `installing`).
    pub stage: Option<String>,
    /// Déploiement annulé pendant l'installation : `stop_requested`, `stop_unsupported` ou
    /// `stop_too_late`. Vide dès que la cible n'est plus en cours.
    pub stop: Option<String>,
    pub exit_code: Option<i32>,
    pub failure_reason: Option<String>,
    pub log_tail: String,
    /// Résultat par correctif (déploiement de correctifs Windows).
    pub update_results: Option<Value>,
    pub dispatched_at: Option<OffsetDateTime>,
    pub started_at: Option<OffsetDateTime>,
    pub finished_at: Option<OffsetDateTime>,
}

/// Entrée du journal d'exécution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeploymentEvent {
    pub id: i64,
    pub machine_id: Option<MachineId>,
    pub occurred_at: OffsetDateTime,
    pub kind: String,
    pub message: String,
}

/// Machine en attente, candidate à un envoi (planificateur).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetCandidate {
    pub machine_id: MachineId,
    pub agent_id: AgentId,
    pub disabled: bool,
    pub os_family: Option<OsFamily>,
}

/// Réservation d'une machine pour un envoi : jeton de téléchargement haché, s'il y a un fichier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetClaim {
    pub machine_id: MachineId,
    pub download_token_hash: Option<[u8; 32]>,
}

/// Numéro d'envoi d'une cible `t` : seconde de l'envoi (modulo 2^27, plus de 4 ans) et rang de la
/// tentative (10 au plus) sur les 4 bits de poids faible ; il tient dans un `integer`. Le rang seul
/// ne suffit pas : « Relancer » le remet à zéro, et un ancien résultat renvoyé par l'agent à sa
/// reconnexion clorait la nouvelle tentative de même rang.
const DISPATCH_NUMBER: &str = "((floor(extract(epoch FROM t.dispatched_at))::bigint % 134217728) \
     * 16 + t.attempts)::integer";

/// Machine réservée pour un envoi, avec le numéro de cet envoi (`DISPATCH_NUMBER`) : le
/// planificateur le met dans l'ordre, l'agent le recopie dans son résultat
/// ([`TargetOutcome::attempt`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClaimedTarget {
    pub machine_id: MachineId,
    pub attempt: u32,
}

/// Issue d'une installation, rapportée par l'agent ou constatée par le planificateur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetOutcome {
    pub success: bool,
    /// L'agent a arrêté l'installation à la demande du serveur ; `failure_reason` dit ce qui a été
    /// arrêté. Clôt la cible `cancelled` si le déploiement est bien annulé, en échec sinon.
    pub cancelled: bool,
    pub reboot_required: bool,
    pub exit_code: Option<i32>,
    pub failure_reason: Option<String>,
    pub log_tail: String,
    pub started_at: Option<OffsetDateTime>,
    pub update_results: Option<Value>,
    /// Numéro de l'envoi auquel se rapporte l'issue, s'il est connu : une issue d'un autre envoi que
    /// celui en cours (résultat tardif d'une tentative déjà close, même avant une relance manuelle)
    /// est ignorée. `None` : pas de vérification (constat du serveur, agent qui ne la renvoie pas).
    pub attempt: Option<u32>,
}

impl TargetOutcome {
    /// Échec constaté par le serveur (pas de résultat de l'agent).
    pub fn failure(reason: impl Into<String>) -> Self {
        Self {
            success: false,
            cancelled: false,
            reboot_required: false,
            exit_code: None,
            failure_reason: Some(reason.into()),
            log_tail: String::new(),
            started_at: None,
            update_results: None,
            attempt: None,
        }
    }
}

/// Issue d'une installation de paquet rapportée par l'agent.
pub fn package_outcome(result: &PackageResult) -> TargetOutcome {
    let (success, reboot_required, reason) = match &result.status {
        InstallStatus::Succeeded { reboot_required } => (
            true,
            *reboot_required || result.exit_code == Some(REBOOT_REQUIRED_EXIT_CODE),
            None,
        ),
        InstallStatus::Failed { reason } => (false, false, Some(reason.clone())),
        InstallStatus::TimedOut => (
            false,
            false,
            Some("délai d'installation dépassé sur le poste".to_owned()),
        ),
        InstallStatus::IntegrityError => (
            false,
            false,
            Some(
                "fichier téléchargé altéré (taille ou empreinte) : rien n'a été exécuté".to_owned(),
            ),
        ),
        InstallStatus::Cancelled { detail } => (false, false, Some(detail.clone())),
    };
    TargetOutcome {
        success,
        cancelled: matches!(result.status, InstallStatus::Cancelled { .. }),
        reboot_required,
        exit_code: result.exit_code,
        failure_reason: reason,
        log_tail: result.log_tail.clone(),
        started_at: Some(result.started_at),
        update_results: None,
        attempt: result.attempt,
    }
}

fn install_status_str(status: &InstallStatus) -> String {
    match status {
        InstallStatus::Succeeded {
            reboot_required: true,
        } => "réussi, redémarrage requis".to_owned(),
        InstallStatus::Succeeded { .. } => "réussi".to_owned(),
        InstallStatus::Failed { reason } => format!("échec : {reason}"),
        InstallStatus::TimedOut => "délai dépassé".to_owned(),
        InstallStatus::IntegrityError => "intégrité".to_owned(),
        InstallStatus::Cancelled { detail } => format!("annulé : {detail}"),
    }
}

/// Issue d'une installation de correctifs : réussie si chaque correctif l'est.
pub fn updates_outcome(result: &InstallUpdatesResult) -> TargetOutcome {
    let failed: Vec<&str> = result
        .results
        .iter()
        .filter(|r| !matches!(r.status, InstallStatus::Succeeded { .. }))
        .map(|r| r.update_id.as_str())
        .collect();
    let reboot_required = result.reboot_required
        || result.results.iter().any(|r| {
            matches!(
                r.status,
                InstallStatus::Succeeded {
                    reboot_required: true
                }
            )
        });
    let log_tail = result
        .results
        .iter()
        .map(|r| {
            let hresult = r
                .hresult
                .map(|h| format!(" (HRESULT 0x{h:08x})"))
                .unwrap_or_default();
            format!(
                "{} : {}{hresult}",
                r.update_id,
                install_status_str(&r.status)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let failure_reason = (!failed.is_empty()).then(|| {
        format!(
            "{} correctif(s) en échec : {}",
            failed.len(),
            failed.join(", ")
        )
    });
    TargetOutcome {
        success: failed.is_empty(),
        cancelled: false,
        reboot_required,
        exit_code: None,
        failure_reason,
        log_tail,
        started_at: Some(result.started_at),
        update_results: serde_json::to_value(&result.results).ok(),
        attempt: result.attempt,
    }
}

/// Étape enregistrée sur la cible ; `None` : réponse à une annulation, tenue par le journal.
fn stage_str(stage: PackageStage) -> Option<&'static str> {
    Some(match stage {
        PackageStage::Downloading => "downloading",
        PackageStage::Verifying => "verifying",
        PackageStage::Installing => "installing",
        PackageStage::StopTooLate => return None,
    })
}

/// Étiquette `result` de `rmm_deploy_installs_finished_total`.
fn finished_label(success: bool) -> &'static str {
    if success { "success" } else { "failure" }
}

/// Le message d'agent clôt-il une installation (résultat de paquet ou de correctifs, refus) ?
pub fn is_deployment_result(message: &AgentMessage) -> bool {
    matches!(
        message,
        AgentMessage::PackageResult(_)
            | AgentMessage::WindowsUpdatesInstalled(_)
            | AgentMessage::Error {
                correlation: Correlation::Deployment(_),
                ..
            }
    )
}

/// Déploiement que le planificateur parcourt : `active` (planifié ou en cours) ou annulé avec des
/// installations encore en cours (seulement pour clore celles-ci à leur échéance).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchedulerDeployment {
    pub org: OrgId,
    pub id: DeploymentId,
    pub active: bool,
}

/// Cible `running` verrouillée (`FOR UPDATE`) dont on enregistre l'issue.
struct LockedTarget {
    org: String,
    machine: Uuid,
    attempts: i32,
    max_attempts: i32,
    deployment_status: String,
    expires_at: OffsetDateTime,
}

type LockedTargetRow = (String, Uuid, i32, i32, String, OffsetDateTime);

impl From<LockedTargetRow> for LockedTarget {
    fn from(row: LockedTargetRow) -> Self {
        let (org, machine, attempts, max_attempts, deployment_status, expires_at) = row;
        Self {
            org,
            machine,
            attempts,
            max_attempts,
            deployment_status,
            expires_at,
        }
    }
}

/// Ce que donne un jeton de téléchargement valable : le fichier de la cible, et rien d'autre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactGrant {
    pub org: OrgId,
    pub deployment_id: DeploymentId,
    pub machine_id: MachineId,
    pub sha256: [u8; 32],
    pub size: u64,
    pub file_name: String,
}

#[derive(sqlx::FromRow)]
struct DeploymentRow {
    id: Uuid,
    name: String,
    kind: String,
    package_version_id: Option<Uuid>,
    package_name: Option<String>,
    package_version: Option<String>,
    package_kind: Option<String>,
    package_sha256: Option<Vec<u8>>,
    update_ids: Vec<String>,
    target_group_id: Option<Uuid>,
    maintenance_window_id: Option<Uuid>,
    start_at: OffsetDateTime,
    expires_at: OffsetDateTime,
    max_concurrency: i32,
    max_attempts: i32,
    timeout_secs: i32,
    status: String,
    created_by: String,
    created_at: OffsetDateTime,
    finished_at: Option<OffsetDateTime>,
    cancelled_at: Option<OffsetDateTime>,
    n_pending: i64,
    n_running: i64,
    n_succeeded: i64,
    n_succeeded_reboot: i64,
    n_failed: i64,
    n_offline: i64,
    n_cancelled: i64,
    n_not_applicable: i64,
}

/// Version lue pour un déploiement : version, type, empreinte, délai, retrait, nom du paquet.
type VersionLookup = (
    String,
    String,
    Option<Vec<u8>>,
    i32,
    Option<OffsetDateTime>,
    String,
);

/// Machine en attente : identifiant, clé publique, désactivation, système.
type CandidateRow = (Uuid, Vec<u8>, Option<OffsetDateTime>, Option<String>);

fn count(value: i64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

impl TryFrom<DeploymentRow> for Deployment {
    type Error = Error;

    fn try_from(row: DeploymentRow) -> Result<Self> {
        let package = match (row.package_name, row.package_version, row.package_kind) {
            (Some(name), Some(version), Some(kind)) => Some(PackageSnapshot {
                name,
                version,
                kind: PackageKind::parse(&kind)?,
                sha256: row
                    .package_sha256
                    .as_deref()
                    .map(|s| sha256_from_db("deployments.package_sha256", s))
                    .transpose()?,
            }),
            _ => None,
        };
        Ok(Self {
            id: DeploymentId(row.id),
            name: row.name,
            kind: DeploymentKind::parse(&row.kind)?,
            package_version_id: row.package_version_id.map(PackageVersionId),
            package,
            update_ids: row.update_ids,
            target_group_id: row.target_group_id.map(GroupId),
            maintenance_window_id: row.maintenance_window_id.map(MaintenanceWindowId),
            start_at: row.start_at,
            expires_at: row.expires_at,
            max_concurrency: count(i64::from(row.max_concurrency)),
            max_attempts: count(i64::from(row.max_attempts)),
            timeout_secs: count(i64::from(row.timeout_secs)),
            status: DeploymentStatus::parse(&row.status)?,
            created_by: row.created_by,
            created_at: row.created_at,
            finished_at: row.finished_at,
            cancelled_at: row.cancelled_at,
            counts: TargetCounts {
                pending: count(row.n_pending),
                running: count(row.n_running),
                succeeded: count(row.n_succeeded),
                succeeded_reboot_required: count(row.n_succeeded_reboot),
                failed: count(row.n_failed),
                offline: count(row.n_offline),
                cancelled: count(row.n_cancelled),
                not_applicable: count(row.n_not_applicable),
            },
        })
    }
}

const DEPLOYMENT_SELECT: &str = "SELECT d.id, d.name, d.kind, d.package_version_id, \
     d.package_name, d.package_version, d.package_kind, d.package_sha256, d.update_ids, \
     d.target_group_id, d.maintenance_window_id, d.start_at, d.expires_at, d.max_concurrency, \
     d.max_attempts, d.timeout_secs, d.status, d.created_by, d.created_at, d.finished_at, \
     d.cancelled_at, \
     COUNT(t.machine_id) FILTER (WHERE t.status = 'pending') AS n_pending, \
     COUNT(t.machine_id) FILTER (WHERE t.status = 'running') AS n_running, \
     COUNT(t.machine_id) FILTER (WHERE t.status = 'succeeded') AS n_succeeded, \
     COUNT(t.machine_id) FILTER (WHERE t.status = 'succeeded_reboot_required') \
       AS n_succeeded_reboot, \
     COUNT(t.machine_id) FILTER (WHERE t.status = 'failed') AS n_failed, \
     COUNT(t.machine_id) FILTER (WHERE t.status = 'offline') AS n_offline, \
     COUNT(t.machine_id) FILTER (WHERE t.status = 'cancelled') AS n_cancelled, \
     COUNT(t.machine_id) FILTER (WHERE t.status = 'not_applicable') AS n_not_applicable \
     FROM rmm.deployments d \
     LEFT JOIN rmm.deployment_targets t ON t.deployment_id = d.id";

#[derive(sqlx::FromRow)]
struct TargetRow {
    deployment_id: Uuid,
    machine_id: Uuid,
    hostname: Option<String>,
    machine_deleted: bool,
    status: String,
    attempts: i32,
    stage: Option<String>,
    stop: Option<String>,
    exit_code: Option<i32>,
    failure_reason: Option<String>,
    log_tail: String,
    update_results: Option<Value>,
    dispatched_at: Option<OffsetDateTime>,
    started_at: Option<OffsetDateTime>,
    finished_at: Option<OffsetDateTime>,
}

impl TryFrom<TargetRow> for DeploymentTarget {
    type Error = Error;

    fn try_from(row: TargetRow) -> Result<Self> {
        Ok(Self {
            deployment_id: DeploymentId(row.deployment_id),
            machine_id: MachineId(row.machine_id),
            hostname: row.hostname.unwrap_or_default(),
            machine_deleted: row.machine_deleted,
            status: TargetStatus::parse(&row.status)?,
            attempts: count(i64::from(row.attempts)),
            stage: row.stage,
            stop: row.stop,
            exit_code: row.exit_code,
            failure_reason: row.failure_reason,
            log_tail: row.log_tail,
            update_results: row.update_results,
            dispatched_at: row.dispatched_at,
            started_at: row.started_at,
            finished_at: row.finished_at,
        })
    }
}

/// Plus long suffixe de `text` d'au plus `max` octets, coupé sur une frontière de caractère.
fn suffix_within(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut start = text.len() - max;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

fn bounded_reason(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(1000)
        .collect()
}

async fn log_event(
    conn: &mut PgConnection,
    org: &OrgId,
    deployment: DeploymentId,
    machine: Option<MachineId>,
    at: OffsetDateTime,
    kind: &str,
    message: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO rmm.deployment_events \
         (organization_id, deployment_id, machine_id, occurred_at, kind, message) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(org.as_str())
    .bind(deployment.0)
    .bind(machine.map(|m| m.0))
    .bind(at)
    .bind(kind)
    .bind(message)
    .execute(conn)
    .await?;
    Ok(())
}

/// Motif écrit sur les cibles closes parce que leur machine a été retirée du parc (ADR 0012).
pub(crate) const MACHINE_DELETED_REASON: &str = "machine retirée du parc";

/// Motif de clôture des cibles d'une machine transférée vers une autre organisation (C4) : la
/// cible reste à l'organisation d'origine, comme son historique (ADR 0004), mais rien ne part plus.
pub(crate) const MACHINE_TRANSFERRED_REASON: &str =
    "machine transférée vers une autre organisation";

/// Verrouille le déploiement avant d'écrire ses cibles : ordre des verrous du module
/// [`crate::repo`]. Rend `false` s'il n'existe pas dans l'organisation.
async fn lock_deployment(conn: &mut PgConnection, org: &OrgId, id: DeploymentId) -> Result<bool> {
    let found: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM rmm.deployments WHERE organization_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(org.as_str())
    .bind(id.0)
    .fetch_optional(conn)
    .await?;
    Ok(found.is_some())
}

/// Verrouille (par `id` croissant) les déploiements où la machine a encore une cible en attente
/// ou en cours, avant toute écriture sur ces cibles : ordre des verrous du module
/// [`crate::repo`]. Rend leurs identifiants.
pub(crate) async fn lock_deployments_of_machine(
    conn: &mut PgConnection,
    org: &OrgId,
    machine: MachineId,
) -> Result<Vec<Uuid>> {
    Ok(sqlx::query_scalar(
        "SELECT d.id FROM rmm.deployments d \
         WHERE d.organization_id = $1 AND d.id IN (SELECT t.deployment_id \
           FROM rmm.deployment_targets t WHERE t.organization_id = $1 AND t.machine_id = $2 \
           AND t.status IN ('pending', 'running')) \
         ORDER BY d.id FOR UPDATE",
    )
    .bind(org.as_str())
    .bind(machine.0)
    .fetch_all(conn)
    .await?)
}

/// Clôt `cancelled` les cibles en attente ou en cours d'une machine qui quitte l'organisation
/// (retrait du parc ou transfert), dans la transaction de l'appelant, pour les seuls déploiements
/// `locked` que l'appelant a verrouillés ([`lock_deployments_of_machine`]) : chaque déploiement
/// concerné le consigne à son journal avec `reason` et recalcule son état (il peut s'achever). Rend
/// le nombre de cibles closes.
pub(crate) async fn cancel_targets_of_removed_machine(
    conn: &mut PgConnection,
    org: &OrgId,
    machine: MachineId,
    locked: &[Uuid],
    now: OffsetDateTime,
    reason: &str,
) -> Result<u64> {
    let closed: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE rmm.deployment_targets SET status = 'cancelled', stage = NULL, \
         failure_reason = $3, finished_at = $4, \
         download_token_hash = NULL, download_token_expires_at = NULL \
         WHERE organization_id = $1 AND machine_id = $2 AND deployment_id = ANY($5) \
         AND status IN ('pending', 'running') \
         RETURNING deployment_id",
    )
    .bind(org.as_str())
    .bind(machine.0)
    .bind(reason)
    .bind(now)
    .bind(locked)
    .fetch_all(&mut *conn)
    .await?;
    for deployment in &closed {
        let deployment = DeploymentId(*deployment);
        log_event(
            conn,
            org,
            deployment,
            Some(machine),
            now,
            "cancelled",
            reason,
        )
        .await?;
        refresh_status(conn, org, deployment, now).await?;
    }
    Ok(u64::try_from(closed.len()).unwrap_or(u64::MAX))
}

/// Recalcule l'état d'ensemble d'un déploiement à partir de ses cibles.
async fn refresh_status(
    conn: &mut PgConnection,
    org: &OrgId,
    deployment: DeploymentId,
    now: OffsetDateTime,
) -> Result<()> {
    let row: Option<(String, i64, i64, i64)> = sqlx::query_as(
        "SELECT d.status, \
         COUNT(t.machine_id) FILTER (WHERE t.status = 'pending'), \
         COUNT(t.machine_id) FILTER (WHERE t.status = 'running'), \
         COUNT(t.machine_id) FILTER (WHERE t.attempts > 0 \
           OR t.status NOT IN ('pending', 'not_applicable')) \
         FROM rmm.deployments d LEFT JOIN rmm.deployment_targets t ON t.deployment_id = d.id \
         WHERE d.organization_id = $1 AND d.id = $2 GROUP BY d.id",
    )
    .bind(org.as_str())
    .bind(deployment.0)
    .fetch_optional(&mut *conn)
    .await?;
    let (status, pending, running, touched) = row.ok_or(Error::NotFound)?;
    let status = DeploymentStatus::parse(&status)?;
    if !status.is_active() {
        return Ok(());
    }
    let next = if pending == 0 && running == 0 {
        DeploymentStatus::Completed
    } else if touched > 0 {
        DeploymentStatus::Running
    } else {
        DeploymentStatus::Scheduled
    };
    if next == status {
        return Ok(());
    }
    sqlx::query(
        "UPDATE rmm.deployments SET status = $3, \
         finished_at = CASE WHEN $3 = 'completed' THEN $4 ELSE NULL END \
         WHERE organization_id = $1 AND id = $2",
    )
    .bind(org.as_str())
    .bind(deployment.0)
    .bind(next.as_str())
    .bind(now)
    .execute(&mut *conn)
    .await?;
    if next == DeploymentStatus::Completed {
        log_event(
            conn,
            org,
            deployment,
            None,
            now,
            "completed",
            "déploiement terminé",
        )
        .await?;
    }
    Ok(())
}

/// Écrit l'issue d'une cible `running` déjà verrouillée par l'appelant (sélection filtrée par
/// organisation), et la consigne au journal. L'appelant recalcule ensuite l'état du déploiement.
async fn apply_outcome(
    conn: &mut PgConnection,
    deployment: DeploymentId,
    target: &LockedTarget,
    outcome: &TargetOutcome,
    now: OffsetDateTime,
) -> Result<TargetStatus> {
    let deployment_status = DeploymentStatus::parse(&target.deployment_status)?;
    let active = deployment_status.is_active();
    let (attempts, max_attempts) = (target.attempts, target.max_attempts);
    let status = if outcome.success {
        if outcome.reboot_required {
            TargetStatus::SucceededRebootRequired
        } else {
            TargetStatus::Succeeded
        }
    } else if outcome.cancelled && deployment_status == DeploymentStatus::Cancelled {
        TargetStatus::Cancelled
    } else if attempts < max_attempts && active && now < target.expires_at {
        TargetStatus::Pending
    } else {
        TargetStatus::Failed
    };
    let reason = outcome.failure_reason.as_deref().map(bounded_reason);
    let log_tail = suffix_within(&outcome.log_tail, MAX_LOG_TAIL_BYTES);
    let finished_at = (status != TargetStatus::Pending).then_some(now);
    sqlx::query(
        "UPDATE rmm.deployment_targets SET status = $4, exit_code = $5, failure_reason = $6, \
         log_tail = $7, started_at = COALESCE($8, started_at), update_results = $9, \
         finished_at = $10, stage = NULL, deadline_at = NULL, \
         dispatched_at = CASE WHEN $4 = 'pending' THEN NULL ELSE dispatched_at END, \
         download_token_hash = NULL, download_token_expires_at = NULL \
         WHERE organization_id = $1 AND deployment_id = $2 AND machine_id = $3",
    )
    .bind(&target.org)
    .bind(deployment.0)
    .bind(target.machine)
    .bind(status.as_str())
    .bind(outcome.exit_code)
    .bind(reason.as_deref())
    .bind(log_tail)
    .bind(outcome.started_at)
    .bind(outcome.update_results.as_ref())
    .bind(finished_at)
    .execute(&mut *conn)
    .await?;
    let exit = outcome
        .exit_code
        .map(|code| format!(" (code {code})"))
        .unwrap_or_default();
    let (kind, message) = match status {
        TargetStatus::Succeeded => ("succeeded", format!("installation réussie{exit}")),
        TargetStatus::SucceededRebootRequired => (
            "succeeded",
            format!("installation réussie, redémarrage requis{exit}"),
        ),
        TargetStatus::Pending => (
            "failed_retry",
            format!(
                "échec{exit} : {} — nouvelle tentative ({attempts}/{max_attempts})",
                reason.as_deref().unwrap_or("sans motif")
            ),
        ),
        TargetStatus::Cancelled => (
            "cancelled",
            reason.as_deref().unwrap_or("sans motif").to_owned(),
        ),
        _ => (
            "failed",
            format!(
                "échec{exit} : {}",
                reason.as_deref().unwrap_or("sans motif")
            ),
        ),
    };
    log_event(
        conn,
        &OrgId::new(target.org.clone())?,
        deployment,
        Some(MachineId(target.machine)),
        now,
        kind,
        &message,
    )
    .await?;
    Ok(status)
}

/// Nouveau jeton de téléchargement : 256 bits aléatoires en base64url, et son empreinte SHA-256
/// (seule l'empreinte est enregistrée).
pub fn new_download_token() -> Result<(String, [u8; 32])> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|_| Error::Invalid("générateur aléatoire du système indisponible".into()))?;
    let token = URL_SAFE_NO_PAD.encode(bytes);
    let hash = download_token_hash(&token);
    Ok((token, hash))
}

/// Empreinte d'un jeton de téléchargement présenté.
pub fn download_token_hash(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

/// Famille de paquets d'une distribution Linux, d'après le nom remonté par l'inventaire (`NAME` de
/// `os-release`). Seules les distributions supportées par l'agent Linux sont reconnues (Debian,
/// Ubuntu ; Rocky Linux, AlmaLinux, Fedora) ; toute autre est inconnue et n'est refusée sur ce critère.
pub fn linux_package_family(os_name: &str) -> Option<PackageKind> {
    let name = os_name.to_lowercase();
    if name.contains("debian") || name.contains("ubuntu") {
        Some(PackageKind::Deb)
    } else if name.contains("rocky") || name.contains("almalinux") || name.contains("fedora") {
        Some(PackageKind::Rpm)
    } else {
        None
    }
}

/// Pourquoi une machine ne peut pas recevoir ce contenu (`package` : `None` pour des correctifs
/// Windows) ; `None` : applicable. Un système inconnu (inventaire pas encore reçu) n'est pas
/// refusé : l'agent refusera lui-même un ordre qu'il ne sait pas exécuter.
pub fn incompatibility(
    package: Option<PackageKind>,
    os_family: Option<&str>,
    os_name: Option<&str>,
) -> Option<&'static str> {
    let os_family = os_family?;
    let Some(kind) = package else {
        return (os_family != "windows")
            .then_some("correctifs Windows : la machine n'est pas sous Windows");
    };
    match kind.os_family() {
        OsFamily::Windows if os_family != "windows" => {
            Some("paquet Windows : la machine n'est pas sous Windows")
        }
        OsFamily::Linux if os_family != "linux" => {
            Some("paquet Linux : la machine n'est pas sous Linux")
        }
        OsFamily::Linux => match (kind, os_name.and_then(linux_package_family)) {
            (PackageKind::Deb, Some(PackageKind::Rpm)) => Some(
                "paquet .deb : distribution de la famille RPM (Rocky Linux, AlmaLinux, Fedora)",
            ),
            (PackageKind::Rpm, Some(PackageKind::Deb)) => {
                Some("paquet .rpm : distribution de la famille Debian (Debian, Ubuntu)")
            }
            _ => None,
        },
        _ => None,
    }
}

/// Machine visée lue à la création : identifiant, nom, système, nom de la distribution.
type TargetMachineRow = (Uuid, String, Option<String>, Option<String>);

/// Machines désignées citées dans le refus : au plus ce nombre, puis « et N autre(s) ».
const MAX_NAMED_INCOMPATIBLE: usize = 10;

/// Début et échéance d'un déploiement, vérifiés avant tout calcul (issue #280). Le début est
/// borné autour de `now` (au plus [`MAX_VALIDITY`] dans le passé, [`MAX_START_DELAY`] dans le
/// futur) ; l'échéance, au plus [`MAX_VALIDITY`] après lui. Les deux sont rendus en UTC : aucune
/// date reçue, quel que soit son décalage, ne peut faire déborder un calcul ou un encodage.
fn deployment_dates(
    start_at: Option<OffsetDateTime>,
    expires_at: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> Result<(OffsetDateTime, OffsetDateTime)> {
    let start_at = start_at.unwrap_or(now);
    if start_at < now - MAX_VALIDITY || start_at - now > MAX_START_DELAY {
        return Err(Error::Invalid(
            "début programmé : au plus 365 jours après maintenant, et pas plus de 90 jours avant"
                .into(),
        ));
    }
    let start_at = start_at.to_offset(time::UtcOffset::UTC);
    let expires_at = match expires_at {
        Some(expires_at) => expires_at,
        None => start_at
            .checked_add(DEFAULT_VALIDITY)
            .ok_or_else(|| Error::Invalid("échéance hors des dates admises".into()))?,
    };
    if expires_at <= start_at || expires_at - start_at > MAX_VALIDITY {
        return Err(Error::Invalid(
            "échéance : après le début, et au plus 90 jours après".into(),
        ));
    }
    Ok((start_at, expires_at.to_offset(time::UtcOffset::UTC)))
}

/// Sérialise, jusqu'à la fin de la transaction, ce qui rend un déploiement actif dans
/// l'organisation (création, relance) : le plafond tient sous la concurrence. À prendre **avant**
/// tout verrou de ligne : même ordre partout, donc pas d'interblocage.
async fn lock_active_deployments(conn: &mut PgConnection, org: &OrgId) -> Result<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("rmm.deployments.active:{}", org.as_str()))
        .execute(conn)
        .await?;
    Ok(())
}

/// Place pour un déploiement actif de plus ([`MAX_ACTIVE_DEPLOYMENTS_PER_ORG`]) ; l'appelant tient
/// [`lock_active_deployments`].
async fn check_active_deployments(conn: &mut PgConnection, org: &OrgId) -> Result<()> {
    let active: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM rmm.deployments \
         WHERE organization_id = $1 AND status IN ('scheduled', 'running')",
    )
    .bind(org.as_str())
    .fetch_one(conn)
    .await?;
    if active >= MAX_ACTIVE_DEPLOYMENTS_PER_ORG {
        return Err(Error::Rejected {
            code: "deployment_limit",
            message: "trop de déploiements programmés ou en cours dans l'organisation : en \
                      terminer ou en annuler avant d'en créer ou d'en relancer un autre"
                .into(),
        });
    }
    Ok(())
}

impl Database {
    /// Crée un déploiement et fige ses machines. Toutes doivent appartenir à l'organisation
    /// (sinon [`Error::NotFound`], rien n'est créé). Système qui ne convient pas
    /// ([`incompatibility`]) : machine désignée, refus ([`Error::IncompatibleTargets`]) ; machine
    /// d'un groupe, figée `not_applicable` (refus si aucune machine du groupe ne convient).
    pub async fn create_deployment(
        &self,
        scope: &OrgScope,
        request: NewDeployment,
        now: OffsetDateTime,
    ) -> Result<Deployment> {
        let name = clean_name("nom du déploiement", &request.name)?;
        let max_concurrency = request.max_concurrency.unwrap_or(DEFAULT_MAX_CONCURRENCY);
        if max_concurrency == 0 || max_concurrency > 1000 {
            return Err(Error::Invalid(
                "simultanéité : de 1 à 1000 installations".into(),
            ));
        }
        let max_attempts = request.max_attempts.unwrap_or(1);
        if max_attempts == 0 || max_attempts > 10 {
            return Err(Error::Invalid("tentatives : de 1 à 10".into()));
        }
        let (start_at, expires_at) = deployment_dates(request.start_at, request.expires_at, now)?;
        let mut tx = self.begin_write(scope).await?;
        let org = scope.org_id().as_str();
        lock_active_deployments(tx.conn(), scope.org_id()).await?;
        check_active_deployments(tx.conn(), scope.org_id()).await?;

        let (kind, version, update_ids, default_timeout) = match &request.payload {
            DeploymentPayload::Package(id) => {
                let row: Option<VersionLookup> = sqlx::query_as(
                    "SELECT v.version, v.kind, v.sha256, v.timeout_secs, v.retired_at, p.name \
                         FROM rmm.package_versions v JOIN rmm.packages p \
                           ON p.organization_id = v.organization_id AND p.id = v.package_id \
                         WHERE v.organization_id = $1 AND v.id = $2",
                )
                .bind(org)
                .bind(id.0)
                .fetch_optional(tx.conn())
                .await?;
                let (version, kind, sha256, timeout, retired_at, package_name) =
                    row.ok_or(Error::NotFound)?;
                let kind = PackageKind::parse(&kind)?;
                if retired_at.is_some() || (kind.needs_file() && sha256.is_none()) {
                    return Err(Error::Invalid(
                        "version non installable : retirée, ou fichier pas encore déposé".into(),
                    ));
                }
                let sha256 = sha256
                    .as_deref()
                    .map(|s| sha256_from_db("package_versions.sha256", s))
                    .transpose()?;
                let snapshot = PackageSnapshot {
                    name: package_name,
                    version,
                    kind,
                    sha256,
                };
                (
                    DeploymentKind::Package,
                    Some((*id, snapshot)),
                    Vec::new(),
                    count(i64::from(timeout)),
                )
            }
            DeploymentPayload::WindowsUpdates(ids) => {
                if ids.len() > MAX_UPDATE_IDS {
                    return Err(Error::Invalid(format!(
                        "{MAX_UPDATE_IDS} correctifs au plus par déploiement"
                    )));
                }
                let mut seen = HashSet::new();
                let mut cleaned = Vec::new();
                for id in ids {
                    let id = id.trim();
                    if id.is_empty() || id.len() > 200 || id.chars().any(char::is_control) {
                        return Err(Error::Invalid("identifiant de correctif invalide".into()));
                    }
                    if seen.insert(id.to_owned()) {
                        cleaned.push(id.to_owned());
                    }
                }
                (
                    DeploymentKind::WindowsUpdates,
                    None,
                    cleaned,
                    DEFAULT_UPDATES_TIMEOUT_SECS,
                )
            }
        };
        let timeout_secs = request.timeout_secs.unwrap_or(default_timeout);
        if timeout_secs == 0 || timeout_secs > 24 * 3600 {
            return Err(Error::Invalid(
                "délai d'installation : de 1 à 86400 secondes".into(),
            ));
        }
        if let Some(window) = request.maintenance_window {
            let known: Option<i32> = sqlx::query_scalar(
                "SELECT 1 FROM rmm.maintenance_windows WHERE organization_id = $1 AND id = $2",
            )
            .bind(org)
            .bind(window.0)
            .fetch_optional(tx.conn())
            .await?;
            if known.is_none() {
                return Err(Error::NotFound);
            }
        }

        // Machines visées, lues dans l'organisation de la portée (C2).
        let (group_id, machines): (Option<GroupId>, Vec<TargetMachineRow>) = match &request.targets
        {
            DeploymentTargets::Machines(ids) => {
                let mut ids: Vec<Uuid> = ids.iter().map(|m| m.0).collect();
                ids.sort_unstable();
                ids.dedup();
                if ids.is_empty() || ids.len() > MAX_MACHINES_PER_DEPLOYMENT {
                    return Err(Error::Invalid(format!(
                        "de 1 à {MAX_MACHINES_PER_DEPLOYMENT} machines par déploiement"
                    )));
                }
                let found: Vec<TargetMachineRow> = sqlx::query_as(
                    "SELECT id, hostname, os_family, os_name FROM rmm.machines \
                         WHERE organization_id = $1 AND id = ANY($2) AND deleted_at IS NULL \
                         ORDER BY id",
                )
                .bind(org)
                .bind(&ids)
                .fetch_all(tx.conn())
                .await?;
                if found.len() != ids.len() {
                    return Err(Error::NotFound);
                }
                (None, found)
            }
            DeploymentTargets::Group(group) => {
                let known: Option<i32> = sqlx::query_scalar(
                    "SELECT 1 FROM rmm.machine_groups WHERE organization_id = $1 AND id = $2",
                )
                .bind(org)
                .bind(group.0)
                .fetch_optional(tx.conn())
                .await?;
                if known.is_none() {
                    return Err(Error::NotFound);
                }
                let found: Vec<TargetMachineRow> = sqlx::query_as(
                    "SELECT id, hostname, os_family, os_name FROM rmm.machines \
                         WHERE organization_id = $1 \
                         AND group_id = $2 AND disabled_at IS NULL AND deleted_at IS NULL \
                         ORDER BY id LIMIT $3",
                )
                .bind(org)
                .bind(group.0)
                .bind(i64::try_from(MAX_MACHINES_PER_DEPLOYMENT + 1).unwrap_or(i64::MAX))
                .fetch_all(tx.conn())
                .await?;
                if found.is_empty() {
                    return Err(Error::Invalid(
                        "le groupe ne contient aucune machine active".into(),
                    ));
                }
                if found.len() > MAX_MACHINES_PER_DEPLOYMENT {
                    return Err(Error::Invalid(format!(
                        "{MAX_MACHINES_PER_DEPLOYMENT} machines au plus par déploiement"
                    )));
                }
                (Some(*group), found)
            }
        };

        let snapshot = version.as_ref().map(|(_, s)| s);
        let package_kind = snapshot.map(|s| s.kind);
        let verdicts: Vec<Option<&'static str>> = machines
            .iter()
            .map(|(_, _, os, name)| incompatibility(package_kind, os.as_deref(), name.as_deref()))
            .collect();
        let incompatible = verdicts.iter().filter(|v| v.is_some()).count();
        if group_id.is_none() && incompatible > 0 {
            let mut named: Vec<String> = machines
                .iter()
                .zip(&verdicts)
                .filter_map(|((_, hostname, _, _), verdict)| {
                    verdict.map(|reason| format!("{hostname} ({reason})"))
                })
                .take(MAX_NAMED_INCOMPATIBLE)
                .collect();
            if incompatible > MAX_NAMED_INCOMPATIBLE {
                named.push(format!(
                    "et {} autre(s)",
                    incompatible - MAX_NAMED_INCOMPATIBLE
                ));
            }
            return Err(Error::IncompatibleTargets(format!(
                "{incompatible} machine(s) ne peuvent pas recevoir ce contenu : {}",
                named.join(", ")
            )));
        }
        if incompatible == machines.len() {
            return Err(Error::IncompatibleTargets(
                "aucune machine active du groupe ne peut recevoir ce contenu (système ou \
                 distribution incompatible)"
                    .into(),
            ));
        }

        let id = DeploymentId::new_random();
        sqlx::query(
            "INSERT INTO rmm.deployments (id, organization_id, name, kind, package_version_id, \
             package_name, package_version, package_kind, package_sha256, update_ids, \
             target_group_id, maintenance_window_id, start_at, expires_at, max_concurrency, \
             max_attempts, timeout_secs, created_by, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, \
             $18, $19)",
        )
        .bind(id.0)
        .bind(org)
        .bind(&name)
        .bind(kind.as_str())
        .bind(version.as_ref().map(|(v, _)| v.0))
        .bind(snapshot.map(|s| s.name.as_str()))
        .bind(snapshot.map(|s| s.version.as_str()))
        .bind(snapshot.map(|s| s.kind.as_str()))
        .bind(snapshot.and_then(|s| s.sha256).map(|s| s.to_vec()))
        .bind(&update_ids)
        .bind(group_id.map(|g| g.0))
        .bind(request.maintenance_window.map(|w| w.0))
        .bind(start_at)
        .bind(expires_at)
        .bind(i32::try_from(max_concurrency).unwrap_or(1))
        .bind(i32::try_from(max_attempts).unwrap_or(1))
        .bind(i32::try_from(timeout_secs).unwrap_or(1))
        .bind(scope.actor().id())
        .bind(now)
        .execute(tx.conn())
        .await?;

        let mut not_applicable = Vec::new();
        for ((machine, _, _, _), verdict) in machines.iter().zip(&verdicts) {
            let status = if verdict.is_some() {
                TargetStatus::NotApplicable
            } else {
                TargetStatus::Pending
            };
            sqlx::query(
                "INSERT INTO rmm.deployment_targets (deployment_id, machine_id, organization_id, \
                 status, failure_reason, finished_at) VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(id.0)
            .bind(machine)
            .bind(org)
            .bind(status.as_str())
            .bind(*verdict)
            .bind(verdict.is_some().then_some(now))
            .execute(tx.conn())
            .await?;
            if verdict.is_some() {
                not_applicable.push(MachineId(*machine));
            }
        }
        log_event(
            tx.conn(),
            scope.org_id(),
            id,
            None,
            now,
            "created",
            &if not_applicable.is_empty() {
                format!("{} machine(s) visée(s)", machines.len())
            } else {
                format!(
                    "{} machine(s) visée(s), dont {} non applicable(s) (système incompatible)",
                    machines.len(),
                    not_applicable.len()
                )
            },
        )
        .await?;
        refresh_status(tx.conn(), scope.org_id(), id, now).await?;
        let action = match kind {
            DeploymentKind::Package => "deployment.create",
            DeploymentKind::WindowsUpdates => "windows_updates.install",
        };
        tx.commit(
            AuditEvent::new(action)
                .target("deployment", id)
                .details(json!({
                    "name": name,
                    "kind": kind.as_str(),
                    "package": snapshot.map(|s| json!({
                        "name": s.name,
                        "version": s.version,
                        "kind": s.kind.as_str(),
                        "sha256": s.sha256.as_ref().map(sha256_hex),
                    })),
                    "update_ids": update_ids,
                    "group_id": group_id,
                    "machines": machines.len(),
                    "not_applicable": not_applicable,
                    "start_at": start_at.unix_timestamp(),
                    "maintenance_window_id": request.maintenance_window,
                    "max_concurrency": max_concurrency,
                })),
        )
        .await?;
        self.get_deployment(scope, id).await
    }

    pub async fn get_deployment(&self, scope: &OrgScope, id: DeploymentId) -> Result<Deployment> {
        let row: DeploymentRow = sqlx::query_as(&format!(
            "{DEPLOYMENT_SELECT} WHERE d.organization_id = $1 AND d.id = $2 GROUP BY d.id"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(self.pool())
        .await?
        .ok_or(Error::NotFound)?;
        row.try_into()
    }

    /// Déploiements de l'organisation, du plus récent au plus ancien.
    pub async fn list_deployments(
        &self,
        scope: &OrgScope,
        page: PageRequest,
    ) -> Result<Page<Deployment>> {
        let rows: Vec<DeploymentRow> = sqlx::query_as(&format!(
            "{DEPLOYMENT_SELECT} WHERE d.organization_id = $1 GROUP BY d.id \
             ORDER BY d.created_at DESC, d.id LIMIT $2 OFFSET $3"
        ))
        .bind(scope.org_id().as_str())
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .fetch_all(self.pool())
        .await?;
        let items = rows
            .into_iter()
            .map(Deployment::try_from)
            .collect::<Result<Vec<_>>>()?;
        Ok(page.into_page(items))
    }

    /// État par machine d'un déploiement de l'organisation.
    pub async fn list_deployment_targets(
        &self,
        scope: &OrgScope,
        id: DeploymentId,
        page: PageRequest,
    ) -> Result<Page<DeploymentTarget>> {
        self.get_deployment(scope, id).await?;
        let rows: Vec<TargetRow> = sqlx::query_as(&format!(
            "SELECT t.deployment_id, t.machine_id, m.hostname, \
             coalesce(m.deleted_at IS NOT NULL, false) AS machine_deleted, t.status, t.attempts, \
             t.stage, s.kind AS stop, \
             t.exit_code, t.failure_reason, t.log_tail, t.update_results, t.dispatched_at, \
             t.started_at, t.finished_at \
             FROM rmm.deployment_targets t \
             LEFT JOIN rmm.machines m ON m.id = t.machine_id AND m.organization_id = t.organization_id \
             {STOP_JOIN} \
             WHERE t.organization_id = $1 AND t.deployment_id = $2 \
             ORDER BY lower(m.hostname), t.machine_id LIMIT $3 OFFSET $4",
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .fetch_all(self.pool())
        .await?;
        let items = rows
            .into_iter()
            .map(DeploymentTarget::try_from)
            .collect::<Result<Vec<_>>>()?;
        Ok(page.into_page(items))
    }

    /// État d'une machine dans un déploiement de l'organisation.
    pub async fn get_deployment_target(
        &self,
        scope: &OrgScope,
        id: DeploymentId,
        machine: MachineId,
    ) -> Result<DeploymentTarget> {
        let row: TargetRow = sqlx::query_as(&format!(
            "SELECT t.deployment_id, t.machine_id, m.hostname, \
             coalesce(m.deleted_at IS NOT NULL, false) AS machine_deleted, t.status, t.attempts, \
             t.stage, s.kind AS stop, \
             t.exit_code, t.failure_reason, t.log_tail, t.update_results, t.dispatched_at, \
             t.started_at, t.finished_at \
             FROM rmm.deployment_targets t \
             LEFT JOIN rmm.machines m ON m.id = t.machine_id AND m.organization_id = t.organization_id \
             {STOP_JOIN} \
             WHERE t.organization_id = $1 AND t.deployment_id = $2 AND t.machine_id = $3",
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(machine.0)
        .fetch_optional(self.pool())
        .await?
        .ok_or(Error::NotFound)?;
        row.try_into()
    }

    /// Journal d'exécution d'un déploiement de l'organisation, dans l'ordre.
    pub async fn list_deployment_events(
        &self,
        scope: &OrgScope,
        id: DeploymentId,
        page: PageRequest,
    ) -> Result<Page<DeploymentEvent>> {
        self.get_deployment(scope, id).await?;
        let rows: Vec<(i64, Option<Uuid>, OffsetDateTime, String, String)> = sqlx::query_as(
            "SELECT id, machine_id, occurred_at, kind, message FROM rmm.deployment_events \
             WHERE organization_id = $1 AND deployment_id = $2 ORDER BY id LIMIT $3 OFFSET $4",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .fetch_all(self.pool())
        .await?;
        let items = rows
            .into_iter()
            .map(
                |(id, machine, occurred_at, kind, message)| DeploymentEvent {
                    id,
                    machine_id: machine.map(MachineId),
                    occurred_at,
                    kind,
                    message,
                },
            )
            .collect();
        Ok(page.into_page(items))
    }

    /// Relance un déploiement (lot 5 critère 2) : seules les machines en échec ou hors ligne
    /// repartent ; celles qui ont réussi **ne sont pas réinstallées**. Rend le nombre de machines
    /// relancées. Une échéance passée est repoussée (`expires_at`, ou 24 h). Refusé
    /// ([`Error::Conflict`]) si sa fenêtre de maintenance a été supprimée depuis. Un déploiement
    /// terminé redevient actif : il lui faut une place, comme à la création
    /// ([`MAX_ACTIVE_DEPLOYMENTS_PER_ORG`]) ; un déploiement encore actif a déjà la sienne.
    pub async fn retry_deployment(
        &self,
        scope: &OrgScope,
        id: DeploymentId,
        expires_at: Option<OffsetDateTime>,
        now: OffsetDateTime,
    ) -> Result<u32> {
        let mut tx = self.begin_write(scope).await?;
        let org = scope.org_id().as_str();
        lock_active_deployments(tx.conn(), scope.org_id()).await?;
        let row: Option<(String, OffsetDateTime, OffsetDateTime, Option<Uuid>)> = sqlx::query_as(
            "SELECT status, start_at, expires_at, package_version_id FROM rmm.deployments \
             WHERE organization_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(org)
        .bind(id.0)
        .fetch_optional(tx.conn())
        .await?;
        let (status, start_at, current_expiry, package_version) = row.ok_or(Error::NotFound)?;
        let status = DeploymentStatus::parse(&status)?;
        if status == DeploymentStatus::Cancelled {
            return Err(Error::Conflict("déploiement annulé : créez-en un nouveau"));
        }
        // Sa fenêtre de maintenance a été supprimée : relancé, il partirait à toute heure.
        let window_deleted: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM rmm.deployment_events \
             WHERE organization_id = $1 AND deployment_id = $2 AND kind = $3 LIMIT 1",
        )
        .bind(org)
        .bind(id.0)
        .bind(WINDOW_DELETED_EVENT)
        .fetch_optional(tx.conn())
        .await?;
        if window_deleted.is_some() {
            return Err(Error::Conflict(
                "fenêtre de maintenance supprimée : créez un nouveau déploiement",
            ));
        }
        let new_expiry = match expires_at {
            Some(at) => at,
            None if current_expiry <= now => now + time::Duration::hours(24),
            None => current_expiry,
        };
        if new_expiry <= now || new_expiry <= start_at || new_expiry - now > MAX_VALIDITY {
            return Err(Error::Invalid(
                "échéance : dans le futur, après le début, au plus 90 jours".into(),
            ));
        }
        let retried: Vec<Uuid> = sqlx::query_scalar(
            "UPDATE rmm.deployment_targets SET status = 'pending', attempts = 0, stage = NULL, \
             exit_code = NULL, failure_reason = NULL, log_tail = '', update_results = NULL, \
             dispatched_at = NULL, deadline_at = NULL, started_at = NULL, finished_at = NULL \
             WHERE organization_id = $1 AND deployment_id = $2 AND status IN ('failed', 'offline') \
             AND EXISTS (SELECT 1 FROM rmm.machines m WHERE m.organization_id = $1 \
               AND m.id = machine_id AND m.deleted_at IS NULL) \
             RETURNING machine_id",
        )
        .bind(org)
        .bind(id.0)
        .fetch_all(tx.conn())
        .await?;
        if retried.is_empty() {
            return Err(Error::Conflict(
                "aucune machine en échec ou hors ligne à relancer",
            ));
        }
        if !status.is_active() {
            check_active_deployments(tx.conn(), scope.org_id()).await?;
        }
        sqlx::query(
            "UPDATE rmm.deployments SET expires_at = $3, finished_at = NULL, \
             status = CASE WHEN status = 'completed' THEN 'running' ELSE status END \
             WHERE organization_id = $1 AND id = $2",
        )
        .bind(org)
        .bind(id.0)
        .bind(new_expiry)
        .execute(tx.conn())
        .await?;
        log_event(
            tx.conn(),
            scope.org_id(),
            id,
            None,
            now,
            "retried",
            &format!("{} machine(s) relancée(s)", retried.len()),
        )
        .await?;
        refresh_status(tx.conn(), scope.org_id(), id, now).await?;
        let retried_count = count(i64::try_from(retried.len()).unwrap_or(i64::MAX));
        // Les arguments ont pu être corrigés depuis la création (`package_version.update`) : la
        // relance dit lesquels partiront (S8).
        let package_settings = match package_version {
            Some(version) => {
                crate::repo::packages::execution_settings_of(
                    tx.conn(),
                    scope.org_id(),
                    PackageVersionId(version),
                )
                .await?
            }
            None => None,
        };
        tx.commit(
            AuditEvent::new("deployment.retry")
                .target("deployment", id)
                .details(json!({
                    "machines": retried,
                    "expires_at": new_expiry.unix_timestamp(),
                    "package_version": package_settings,
                })),
        )
        .await?;
        Ok(retried_count)
    }

    /// Annule un déploiement actif : les machines en attente passent `cancelled`. Une installation
    /// déjà en cours reste `running` jusqu'à la réponse de l'agent : l'appelant lui demande de
    /// l'arrêter ([`Database::stoppable_targets`]). Un agent trop ancien, ou des correctifs Windows,
    /// ne s'arrêtent pas : le journal le dit et le résultat sera enregistré.
    pub async fn cancel_deployment(
        &self,
        scope: &OrgScope,
        id: DeploymentId,
        now: OffsetDateTime,
    ) -> Result<()> {
        let mut tx = self.begin_write(scope).await?;
        let org = scope.org_id().as_str();
        let status: Option<String> = sqlx::query_scalar(
            "SELECT status FROM rmm.deployments WHERE organization_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(org)
        .bind(id.0)
        .fetch_optional(tx.conn())
        .await?;
        let status = DeploymentStatus::parse(&status.ok_or(Error::NotFound)?)?;
        if !status.is_active() {
            return Err(Error::Conflict("déploiement déjà terminé ou annulé"));
        }
        let cancelled = sqlx::query(
            "UPDATE rmm.deployment_targets SET status = 'cancelled', finished_at = $3 \
             WHERE organization_id = $1 AND deployment_id = $2 AND status = 'pending'",
        )
        .bind(org)
        .bind(id.0)
        .bind(now)
        .execute(tx.conn())
        .await?
        .rows_affected();
        sqlx::query(
            "UPDATE rmm.deployments SET status = 'cancelled', cancelled_at = $3, finished_at = $3 \
             WHERE organization_id = $1 AND id = $2",
        )
        .bind(org)
        .bind(id.0)
        .bind(now)
        .execute(tx.conn())
        .await?;
        log_event(
            tx.conn(),
            scope.org_id(),
            id,
            None,
            now,
            "cancelled",
            &format!("{cancelled} machine(s) en attente annulée(s)"),
        )
        .await?;
        let running: Vec<(Uuid, bool, bool)> = sqlx::query_as(
            "SELECT t.machine_id, d.kind = 'package', \
             COALESCE($3::text = ANY(m.capabilities), false) \
             FROM rmm.deployment_targets t \
             JOIN rmm.deployments d ON d.organization_id = t.organization_id \
               AND d.id = t.deployment_id \
             JOIN rmm.machines m ON m.organization_id = t.organization_id AND m.id = t.machine_id \
             WHERE t.organization_id = $1 AND t.deployment_id = $2 AND t.status = 'running' \
             ORDER BY t.machine_id",
        )
        .bind(org)
        .bind(id.0)
        .bind(capability_name(AgentCapability::DeploymentCancel))
        .fetch_all(tx.conn())
        .await?;
        let (mut stopping, mut not_stoppable) = (Vec::new(), Vec::new());
        for (machine, is_package, capable) in running {
            let (kind, message) = match (is_package, capable) {
                (true, true) => {
                    stopping.push(machine);
                    ("stop_requested", STOP_REQUESTED)
                }
                (true, false) => {
                    not_stoppable.push(machine);
                    ("stop_unsupported", STOP_UNSUPPORTED_AGENT)
                }
                (false, _) => {
                    not_stoppable.push(machine);
                    ("stop_unsupported", STOP_UNSUPPORTED_UPDATES)
                }
            };
            log_event(
                tx.conn(),
                scope.org_id(),
                id,
                Some(MachineId(machine)),
                now,
                kind,
                message,
            )
            .await?;
        }
        tx.commit(
            AuditEvent::new("deployment.cancel")
                .target("deployment", id)
                .details(json!({
                    "pending_cancelled": cancelled,
                    "stop_requested": stopping,
                    "not_stoppable": not_stoppable,
                })),
        )
        .await
    }

    /// Agents à qui demander l'arrêt d'une installation de ce déploiement : il est annulé, il
    /// installe un paquet, la machine l'installe encore et son agent sait l'arrêter. Vide dans tout
    /// autre cas. L'ordre se renvoie sans risque tant que la cible reste en cours (agent hors ligne
    /// à l'annulation, message perdu).
    pub async fn stoppable_targets(
        &self,
        scope: &OrgScope,
        id: DeploymentId,
    ) -> Result<Vec<(MachineId, AgentId)>> {
        let rows: Vec<(Uuid, Vec<u8>)> = sqlx::query_as(
            "SELECT t.machine_id, m.public_key FROM rmm.deployment_targets t \
             JOIN rmm.deployments d ON d.organization_id = t.organization_id \
               AND d.id = t.deployment_id AND d.status = 'cancelled' AND d.kind = 'package' \
             JOIN rmm.machines m ON m.organization_id = t.organization_id AND m.id = t.machine_id \
               AND m.deleted_at IS NULL AND $3::text = ANY(m.capabilities) \
             WHERE t.organization_id = $1 AND t.deployment_id = $2 AND t.status = 'running' \
             ORDER BY t.machine_id",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(capability_name(AgentCapability::DeploymentCancel))
        .fetch_all(self.pool())
        .await?;
        rows.into_iter()
            .map(|(machine, key)| {
                let key: [u8; 32] = key
                    .as_slice()
                    .try_into()
                    .map_err(|_| unexpected("machines.public_key", "longueur ≠ 32"))?;
                Ok((MachineId(machine), AgentId::from_public_key(&key)))
            })
            .collect()
    }

    // ------------------------------------------------------------------ planificateur

    /// Système (planificateur) : déploiements à parcourir, toutes organisations, avec leur
    /// organisation : les actifs, et les annulés qui ont encore des installations en cours. Le
    /// passage redemande leur arrêt ([`Database::stoppable_targets`]) ; si aucun résultat ne revient
    /// jamais, le passage la clôt à son échéance ([`Database::expire_overdue_targets`]) et rend sa
    /// place du plafond global ([`Database::scheduler_running_targets`]), qu'elle garderait sinon
    /// pour toujours. Les annulés viennent en premier : les places qu'ils rendent servent aux
    /// actifs dès ce passage.
    pub async fn scheduler_active_deployments(&self) -> Result<Vec<SchedulerDeployment>> {
        let rows: Vec<(String, Uuid, bool)> = sqlx::query_as(
            "SELECT d.organization_id, d.id, d.status IN ('scheduled', 'running') \
             FROM rmm.deployments d \
             WHERE d.status IN ('scheduled', 'running') \
             OR (d.status = 'cancelled' AND EXISTS (SELECT 1 FROM rmm.deployment_targets t \
               WHERE t.organization_id = d.organization_id AND t.deployment_id = d.id \
               AND t.status = 'running')) \
             ORDER BY d.status = 'cancelled' DESC, d.created_at, d.id",
        )
        .fetch_all(self.pool())
        .await?;
        rows.into_iter()
            .map(|(org, id, active)| {
                Ok(SchedulerDeployment {
                    org: OrgId::new(org)?,
                    id: DeploymentId(id),
                    active,
                })
            })
            .collect()
    }

    /// Système (planificateur) : installations en cours, toutes organisations (plafond global).
    /// Le planificateur lit le détail par organisation
    /// ([`Database::scheduler_running_targets_by_org`], #161).
    pub async fn scheduler_running_targets(&self) -> Result<u64> {
        let running: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM rmm.deployment_targets WHERE status = 'running'",
        )
        .fetch_one(self.pool())
        .await?;
        Ok(u64::try_from(running).unwrap_or(0))
    }

    /// Système (planificateur) : installations en cours par organisation (quota par organisation,
    /// #161). Une organisation sans installation en cours est absente.
    pub async fn scheduler_running_targets_by_org(&self) -> Result<HashMap<OrgId, u64>> {
        let rows: Vec<(String, i64)> = sqlx::query_as(
            "SELECT organization_id, COUNT(*) FROM rmm.deployment_targets \
             WHERE status = 'running' GROUP BY organization_id",
        )
        .fetch_all(self.pool())
        .await?;
        rows.into_iter()
            .map(|(org, running)| Ok((OrgId::new(org)?, u64::try_from(running).unwrap_or(0))))
            .collect()
    }

    /// Machines en attente d'un déploiement de l'organisation, avec leur identité d'agent.
    pub async fn deployment_candidates(
        &self,
        scope: &OrgScope,
        id: DeploymentId,
    ) -> Result<Vec<TargetCandidate>> {
        let rows: Vec<CandidateRow> = sqlx::query_as(
            "SELECT t.machine_id, m.public_key, m.disabled_at, m.os_family \
             FROM rmm.deployment_targets t JOIN rmm.machines m ON m.id = t.machine_id \
             AND m.organization_id = t.organization_id AND m.deleted_at IS NULL \
             WHERE t.organization_id = $1 AND t.deployment_id = $2 AND t.status = 'pending' \
             ORDER BY t.machine_id LIMIT $3",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(i64::try_from(MAX_MACHINES_PER_DEPLOYMENT).unwrap_or(i64::MAX))
        .fetch_all(self.pool())
        .await?;
        rows.into_iter()
            .map(|(machine, key, disabled_at, os)| {
                let key: [u8; 32] = key
                    .as_slice()
                    .try_into()
                    .map_err(|_| unexpected("machines.public_key", "longueur ≠ 32"))?;
                Ok(TargetCandidate {
                    machine_id: MachineId(machine),
                    agent_id: AgentId::from_public_key(&key),
                    disabled: disabled_at.is_some(),
                    os_family: os.as_deref().map(parse_os_family).transpose()?,
                })
            })
            .collect()
    }

    /// Réserve des machines en attente pour un envoi, dans l'ordre donné, sans dépasser la
    /// simultanéité du déploiement ni `room` (place restante du plafond global). Rend les machines
    /// réservées avec le numéro de leur envoi : `running`, tentative comptée, échéance
    /// `deadline`, jeton de téléchargement (haché) valable jusqu'à l'échéance. Le déploiement est verrouillé le temps de la
    /// réservation : deux planificateurs ne réservent jamais la même machine.
    pub async fn claim_targets(
        &self,
        scope: &OrgScope,
        id: DeploymentId,
        claims: &[TargetClaim],
        room: u32,
        now: OffsetDateTime,
        deadline: OffsetDateTime,
    ) -> Result<Vec<ClaimedTarget>> {
        let mut tx = self.pool().begin().await?;
        let org = scope.org_id().as_str();
        let row: Option<(String, i32)> = sqlx::query_as(
            "SELECT status, max_concurrency FROM rmm.deployments \
             WHERE organization_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(org)
        .bind(id.0)
        .fetch_optional(&mut *tx)
        .await?;
        let (status, max_concurrency) = row.ok_or(Error::NotFound)?;
        if !DeploymentStatus::parse(&status)?.is_active() {
            return Ok(Vec::new());
        }
        let running: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM rmm.deployment_targets \
             WHERE organization_id = $1 AND deployment_id = $2 AND status = 'running'",
        )
        .bind(org)
        .bind(id.0)
        .fetch_one(&mut *tx)
        .await?;
        let free = i64::from(max_concurrency).saturating_sub(running).max(0);
        let limit = usize::try_from(free.min(i64::from(room))).unwrap_or(0);
        let mut claimed = Vec::new();
        for claim in claims {
            if claimed.len() >= limit {
                break;
            }
            let sent: Option<(i32, i32)> = sqlx::query_as(&format!(
                "UPDATE rmm.deployment_targets t SET status = 'running', attempts = attempts + 1, \
                 stage = NULL, exit_code = NULL, failure_reason = NULL, log_tail = '', \
                 update_results = NULL, started_at = NULL, finished_at = NULL, \
                 dispatched_at = $4, deadline_at = $5, download_token_hash = $6, \
                 download_token_expires_at = CASE WHEN $6::bytea IS NULL THEN NULL ELSE $5 END \
                 WHERE organization_id = $1 AND deployment_id = $2 AND machine_id = $3 \
                 AND status = 'pending' \
                 AND EXISTS (SELECT 1 FROM rmm.machines m WHERE m.organization_id = $1 \
                   AND m.id = $3 AND m.deleted_at IS NULL) \
                 RETURNING t.attempts, {DISPATCH_NUMBER}",
            ))
            .bind(org)
            .bind(id.0)
            .bind(claim.machine_id.0)
            .bind(now)
            .bind(deadline)
            .bind(claim.download_token_hash.map(|h| h.to_vec()))
            .fetch_optional(&mut *tx)
            .await?;
            if let Some((attempt, number)) = sent {
                log_event(
                    &mut tx,
                    scope.org_id(),
                    id,
                    Some(claim.machine_id),
                    now,
                    "dispatched",
                    &format!("ordre envoyé (tentative {attempt})"),
                )
                .await?;
                claimed.push(ClaimedTarget {
                    machine_id: claim.machine_id,
                    attempt: u32::try_from(number).unwrap_or(0),
                });
            }
        }
        if !claimed.is_empty() {
            refresh_status(&mut tx, scope.org_id(), id, now).await?;
        }
        tx.commit().await?;
        Ok(claimed)
    }

    /// L'ordre n'a pas pu être remis (agent déconnecté entre la réservation et l'envoi) : la
    /// machine repart en attente, sans tentative comptée. Si le déploiement a été annulé entre la
    /// réservation et l'envoi, elle est close `cancelled` : en attente, personne ne la servirait
    /// plus jamais. Rend l'état obtenu.
    pub async fn release_target(
        &self,
        scope: &OrgScope,
        id: DeploymentId,
        machine: MachineId,
        reason: &str,
        now: OffsetDateTime,
    ) -> Result<TargetStatus> {
        let mut tx = self.pool().begin().await?;
        if !lock_deployment(&mut tx, scope.org_id(), id).await? {
            return Err(Error::NotFound);
        }
        let status: Option<String> = sqlx::query_scalar(
            "UPDATE rmm.deployment_targets t SET \
             status = CASE WHEN d.status = 'cancelled' THEN 'cancelled' ELSE 'pending' END, \
             finished_at = CASE WHEN d.status = 'cancelled' THEN $4 ELSE NULL END, \
             attempts = GREATEST(t.attempts - 1, 0), dispatched_at = NULL, deadline_at = NULL, \
             download_token_hash = NULL, download_token_expires_at = NULL \
             FROM rmm.deployments d \
             WHERE d.organization_id = t.organization_id AND d.id = t.deployment_id \
             AND t.organization_id = $1 AND t.deployment_id = $2 AND t.machine_id = $3 \
             AND t.status = 'running' \
             RETURNING t.status",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(machine.0)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await?;
        let status = TargetStatus::parse(&status.ok_or(Error::NotFound)?)?;
        let message = if status == TargetStatus::Cancelled {
            format!(
                "{} ; déploiement annulé : machine close",
                bounded_reason(reason)
            )
        } else {
            bounded_reason(reason)
        };
        log_event(
            &mut tx,
            scope.org_id(),
            id,
            Some(machine),
            now,
            "send_failed",
            &message,
        )
        .await?;
        refresh_status(&mut tx, scope.org_id(), id, now).await?;
        tx.commit().await?;
        Ok(status)
    }

    /// Étape d'installation rapportée par l'agent.
    pub async fn record_target_stage(
        &self,
        scope: &OrgScope,
        id: DeploymentId,
        machine: MachineId,
        agent: AgentId,
        stage: &str,
    ) -> Result<()> {
        let done = sqlx::query(
            "UPDATE rmm.deployment_targets t SET stage = $4 \
             WHERE t.organization_id = $1 AND t.deployment_id = $2 AND t.machine_id = $3 \
             AND t.status = 'running' AND EXISTS (SELECT 1 FROM rmm.machines m \
               WHERE m.id = t.machine_id AND m.agent_id = $5 AND m.deleted_at IS NULL)",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(machine.0)
        .bind(stage)
        .bind(agent.as_bytes().as_slice())
        .execute(self.pool())
        .await?;
        if done.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// L'agent a reçu l'annulation trop tard : l'installation se termine (Linux, macOS). Noté une
    /// seule fois au journal, pour une cible en cours d'un déploiement annulé ; [`Error::NotFound`]
    /// sinon.
    pub async fn record_stop_too_late(
        &self,
        scope: &OrgScope,
        id: DeploymentId,
        machine: MachineId,
        agent: AgentId,
        now: OffsetDateTime,
    ) -> Result<()> {
        let done = sqlx::query(
            "INSERT INTO rmm.deployment_events \
             (organization_id, deployment_id, machine_id, occurred_at, kind, message) \
             SELECT t.organization_id, t.deployment_id, t.machine_id, $5, 'stop_too_late', $6 \
             FROM rmm.deployment_targets t \
             JOIN rmm.deployments d ON d.organization_id = t.organization_id \
               AND d.id = t.deployment_id AND d.status = 'cancelled' \
             JOIN rmm.machines m ON m.organization_id = t.organization_id AND m.id = t.machine_id \
               AND m.agent_id = $4 AND m.deleted_at IS NULL \
             WHERE t.organization_id = $1 AND t.deployment_id = $2 AND t.machine_id = $3 \
             AND t.status = 'running' AND NOT EXISTS (SELECT 1 FROM rmm.deployment_events e \
               WHERE e.organization_id = t.organization_id AND e.deployment_id = t.deployment_id \
               AND e.machine_id = t.machine_id AND e.kind = 'stop_too_late')",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(machine.0)
        .bind(agent.as_bytes().as_slice())
        .bind(now)
        .bind(STOP_TOO_LATE)
        .execute(self.pool())
        .await?;
        if done.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// Enregistre l'issue d'une installation en cours sur une machine. `agent` : l'agent qui la
    /// rapporte (garde : ce doit être celui de la machine) ; `None` quand le planificateur la
    /// constate lui-même (échéance). `outcome.attempt`, s'il est connu, doit être le numéro de
    /// l'envoi en cours : un résultat tardif d'une tentative précédente ne clôt pas la suivante. Le
    /// rang seul reste accepté, pour un ordre parti avant la mise à jour du serveur (un numéro
    /// d'envoi vaut au moins 16, un rang au plus 10). Un échec
    /// repart en attente tant qu'il reste des tentatives, que le déploiement est actif et non échu ;
    /// sinon l'état est définitif. Rend l'état obtenu ; [`Error::NotFound`] si aucune installation
    /// en cours ne correspond (doublon, déjà close, autre organisation, autre tentative).
    pub async fn record_target_outcome(
        &self,
        scope: &OrgScope,
        id: DeploymentId,
        machine: MachineId,
        agent: Option<AgentId>,
        outcome: TargetOutcome,
        now: OffsetDateTime,
    ) -> Result<TargetStatus> {
        let mut tx = self.pool().begin().await?;
        if !lock_deployment(&mut tx, scope.org_id(), id).await? {
            return Err(Error::NotFound);
        }
        let row: Option<LockedTargetRow> = sqlx::query_as(&format!(
            "SELECT t.organization_id, t.machine_id, t.attempts, d.max_attempts, d.status, \
             d.expires_at \
             FROM rmm.deployment_targets t \
             JOIN rmm.deployments d ON d.organization_id = t.organization_id \
               AND d.id = t.deployment_id \
             WHERE t.organization_id = $1 AND t.deployment_id = $2 AND t.machine_id = $3 \
             AND t.status = 'running' AND ($4::bytea IS NULL OR EXISTS (\
               SELECT 1 FROM rmm.machines m WHERE m.id = t.machine_id AND m.agent_id = $4 \
               AND m.deleted_at IS NULL)) \
             AND ($5::integer IS NULL OR t.attempts = $5 OR {DISPATCH_NUMBER} = $5) \
             FOR UPDATE OF t",
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(machine.0)
        .bind(agent.map(|a| a.as_bytes().to_vec()))
        .bind(
            outcome
                .attempt
                .map(|a| i32::try_from(a).unwrap_or(i32::MAX)),
        )
        .fetch_optional(&mut *tx)
        .await?;
        let target = LockedTarget::from(row.ok_or(Error::NotFound)?);
        let status = apply_outcome(&mut tx, id, &target, &outcome, now).await?;
        refresh_status(&mut tx, scope.org_id(), id, now).await?;
        tx.commit().await?;
        Ok(status)
    }

    /// Enregistre un message d'agent qui se rapporte à une installation ([`is_deployment_result`]) :
    /// étape, résultat de paquet, résultat de correctifs (et retrait des correctifs installés du
    /// relevé de la machine), refus de l'agent. Appelé par la passerelle **avant** la diffusion du
    /// message (un abonné en retard ne perd donc aucun résultat), puis par le planificateur qui le
    /// reçoit diffusé : le second appel ne trouve plus d'installation en cours et ne change rien.
    /// Rend l'état obtenu, `None` si rien n'a été enregistré (étape, doublon, déjà close, autre
    /// machine ou organisation, autre tentative, message sans rapport).
    pub async fn record_agent_deployment_message(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        agent: AgentId,
        message: &AgentMessage,
        now: OffsetDateTime,
    ) -> Result<Option<TargetStatus>> {
        let (deployment, outcome) = match message {
            AgentMessage::PackageProgress {
                deployment_id,
                stage,
            } => {
                let recorded = match stage_str(*stage) {
                    Some(stage) => {
                        self.record_target_stage(scope, *deployment_id, machine, agent, stage)
                            .await
                    }
                    None => {
                        self.record_stop_too_late(scope, *deployment_id, machine, agent, now)
                            .await
                    }
                };
                return match recorded {
                    Ok(()) | Err(Error::NotFound) => Ok(None),
                    Err(error) => Err(error),
                };
            }
            AgentMessage::PackageResult(result) => (result.deployment_id, package_outcome(result)),
            AgentMessage::WindowsUpdatesInstalled(result) => {
                (result.deployment_id, updates_outcome(result))
            }
            AgentMessage::Error {
                correlation: Correlation::Deployment(deployment_id),
                error,
            } => (
                *deployment_id,
                TargetOutcome::failure(format!(
                    "refus de l'agent ({:?}) : {}",
                    error.code, error.message
                )),
            ),
            _ => return Ok(None),
        };
        let success = outcome.success;
        let status = match self
            .record_target_outcome(scope, deployment, machine, Some(agent), outcome, now)
            .await
        {
            Ok(status) => status,
            Err(Error::NotFound) => return Ok(None),
            Err(error) => return Err(error),
        };
        metrics::DEPLOY_INSTALLS_FINISHED.inc(&[finished_label(success)]);
        if let AgentMessage::WindowsUpdatesInstalled(result) = message {
            let installed: Vec<String> = result
                .results
                .iter()
                .filter(|r| matches!(r.status, InstallStatus::Succeeded { .. }))
                .map(|r| r.update_id.clone())
                .collect();
            if !installed.is_empty() {
                self.remove_pending_updates(scope, machine, &installed)
                    .await?;
            }
        }
        Ok(Some(status))
    }

    /// Machines `running` dont l'échéance de résultat est passée : aucun résultat ne viendra plus
    /// (agent coupé pendant l'installation, message perdu, redémarrage du serveur). Elles sont
    /// closes en échec explicite (relancé automatiquement s'il reste des tentatives). Rend leur
    /// nombre. Le filtre d'organisation est celui de la sélection verrouillée : les écritures ne
    /// portent que sur les lignes qu'elle a rendues.
    pub async fn expire_overdue_targets(
        &self,
        scope: &OrgScope,
        id: DeploymentId,
        now: OffsetDateTime,
    ) -> Result<u32> {
        let mut tx = self.pool().begin().await?;
        if !lock_deployment(&mut tx, scope.org_id(), id).await? {
            return Ok(0);
        }
        let rows: Vec<LockedTargetRow> = sqlx::query_as(
            "SELECT t.organization_id, t.machine_id, t.attempts, d.max_attempts, d.status, \
             d.expires_at \
             FROM rmm.deployment_targets t \
             JOIN rmm.deployments d ON d.organization_id = t.organization_id \
               AND d.id = t.deployment_id \
             WHERE t.organization_id = $1 AND t.deployment_id = $2 AND t.status = 'running' \
             AND t.deadline_at <= $3 \
             ORDER BY t.machine_id FOR UPDATE OF t",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(now)
        .fetch_all(&mut *tx)
        .await?;
        let Some(first) = rows.first() else {
            return Ok(0);
        };
        let org = OrgId::new(first.0.clone())?;
        let outcome = TargetOutcome::failure("aucun résultat de l'agent dans le délai");
        for row in rows.iter().cloned() {
            apply_outcome(&mut tx, id, &LockedTarget::from(row), &outcome, now).await?;
        }
        refresh_status(&mut tx, &org, id, now).await?;
        tx.commit().await?;
        Ok(count(i64::try_from(rows.len()).unwrap_or(i64::MAX)))
    }

    /// Échéance du déploiement passée : les machines encore en attente sont closes, `offline` si
    /// elles n'ont pas été jointes (`offline`), `failed` sinon (pas de place à temps).
    pub async fn expire_pending_targets(
        &self,
        scope: &OrgScope,
        id: DeploymentId,
        offline: &[MachineId],
        now: OffsetDateTime,
    ) -> Result<u32> {
        let mut tx = self.pool().begin().await?;
        if !lock_deployment(&mut tx, scope.org_id(), id).await? {
            return Err(Error::NotFound);
        }
        let org = scope.org_id().as_str();
        let offline_ids: Vec<Uuid> = offline.iter().map(|m| m.0).collect();
        let closed: Vec<(Uuid, String)> = sqlx::query_as(
            "UPDATE rmm.deployment_targets SET \
             status = CASE WHEN machine_id = ANY($3) THEN 'offline' ELSE 'failed' END, \
             failure_reason = CASE WHEN machine_id = ANY($3) \
               THEN 'machine hors ligne jusqu''à l''échéance du déploiement' \
               ELSE 'échéance du déploiement dépassée avant le démarrage' END, \
             finished_at = $4 \
             WHERE organization_id = $1 AND deployment_id = $2 AND status = 'pending' \
             RETURNING machine_id, status",
        )
        .bind(org)
        .bind(id.0)
        .bind(&offline_ids)
        .bind(now)
        .fetch_all(&mut *tx)
        .await?;
        for (machine, status) in &closed {
            let message = if status == "offline" {
                "machine hors ligne jusqu'à l'échéance"
            } else {
                "échéance dépassée avant le démarrage"
            };
            log_event(
                &mut tx,
                scope.org_id(),
                id,
                Some(MachineId(*machine)),
                now,
                "expired",
                message,
            )
            .await?;
        }
        refresh_status(&mut tx, scope.org_id(), id, now).await?;
        tx.commit().await?;
        Ok(count(i64::try_from(closed.len()).unwrap_or(i64::MAX)))
    }

    /// Recalcule l'état d'ensemble d'un déploiement de l'organisation.
    pub async fn refresh_deployment_status(
        &self,
        scope: &OrgScope,
        id: DeploymentId,
        now: OffsetDateTime,
    ) -> Result<()> {
        let mut conn = self.pool().acquire().await?;
        refresh_status(&mut conn, scope.org_id(), id, now).await
    }

    /// Identifiants des correctifs en attente relevés sur une machine de l'organisation ; `None` si
    /// aucun relevé n'a jamais été enregistré (ou si la machine n'est plus là), à ne pas confondre
    /// avec un relevé vide (aucun correctif en attente).
    pub async fn pending_update_ids(
        &self,
        scope: &OrgScope,
        machine: MachineId,
    ) -> Result<Option<Vec<String>>> {
        let scanned: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM rmm.machines WHERE organization_id = $1 AND id = $2 \
             AND deleted_at IS NULL AND updates_scanned_at IS NOT NULL)",
        )
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .fetch_one(self.pool())
        .await?;
        if !scanned {
            return Ok(None);
        }
        let ids = sqlx::query_scalar(
            "SELECT update_id FROM rmm.machine_pending_updates \
             WHERE organization_id = $1 AND machine_id = $2 ORDER BY update_id",
        )
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .fetch_all(self.pool())
        .await?;
        Ok(Some(ids))
    }

    /// Retire du relevé d'une machine les correctifs installés (garde de l'agent si la portée est
    /// celle d'un agent).
    pub async fn remove_pending_updates(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        update_ids: &[String],
    ) -> Result<()> {
        sqlx::query(
            "DELETE FROM rmm.machine_pending_updates WHERE organization_id = $1 \
             AND machine_id = $2 AND update_id = ANY($3) \
             AND ($4::bytea IS NULL OR EXISTS (SELECT 1 FROM rmm.machines m \
               WHERE m.id = machine_id AND m.agent_id = $4 AND m.deleted_at IS NULL))",
        )
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .bind(update_ids)
        .bind(agent_key(scope))
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Système (plan agent) : ce qu'autorise un jeton de téléchargement présenté pour la machine
    /// `machine` du déploiement `id`. Refusé ([`Error::NotFound`]) si le jeton est inconnu, expiré,
    /// lié à une autre machine ou à un autre déploiement, si l'installation n'est plus en cours, ou si
    /// la machine est désactivée, retirée ou n'est plus dans l'organisation de la cible (#18).
    pub async fn artifact_grant(
        &self,
        id: DeploymentId,
        machine: MachineId,
        token_hash: &[u8; 32],
        now: OffsetDateTime,
    ) -> Result<ArtifactGrant> {
        let row: Option<(String, Vec<u8>, i64, String)> = sqlx::query_as(
            "SELECT t.organization_id, v.sha256, v.size_bytes, v.file_name \
             FROM rmm.deployment_targets t \
             JOIN rmm.deployments d ON d.organization_id = t.organization_id \
               AND d.id = t.deployment_id \
             JOIN rmm.package_versions v ON v.organization_id = d.organization_id \
               AND v.id = d.package_version_id \
             JOIN rmm.machines m ON m.organization_id = t.organization_id \
               AND m.id = t.machine_id AND m.disabled_at IS NULL AND m.deleted_at IS NULL \
             WHERE t.download_token_hash = $3 AND t.deployment_id = $1 AND t.machine_id = $2 \
             AND t.status = 'running' AND t.download_token_expires_at > $4 \
             AND v.sha256 IS NOT NULL AND v.sha256 = d.package_sha256",
        )
        .bind(id.0)
        .bind(machine.0)
        .bind(token_hash.as_slice())
        .bind(now)
        .fetch_optional(self.pool())
        .await?;
        let (org, sha256, size, file_name) = row.ok_or(Error::NotFound)?;
        Ok(ArtifactGrant {
            org: OrgId::new(org)?,
            deployment_id: id,
            machine_id: machine,
            sha256: sha256_from_db("package_versions.sha256", &sha256)?,
            size: u64::try_from(size).unwrap_or(0),
            file_name,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_fin_de_journal_garde_les_derniers_octets_sur_une_frontiere_de_caractere() {
        assert_eq!(suffix_within("abc", 10), "abc");
        assert_eq!(suffix_within("abcdef", 3), "def");
        assert_eq!(suffix_within("aé", 1), "");
        assert_eq!(suffix_within("éé", 3), "é");
    }

    /// Issue #280 : `start_at + 7 jours` paniquait au-delà de l'an 9999 (`panic = "abort"`).
    #[test]
    fn une_date_de_debut_hors_bornes_est_refusee_sans_panique() {
        use time::macros::datetime;
        let now = datetime!(2026-12-21 10:00 UTC);
        for start in [
            datetime!(9999-12-31 23:59:59 UTC),
            datetime!(9999-12-31 23:59:59 -23:59),
            datetime!(9999-12-25 00:00 +23:59),
            datetime!(-9999-01-01 00:00 +23:59),
            datetime!(2027-12-22 10:00 UTC),
            datetime!(2026-09-01 10:00 UTC),
        ] {
            for expires in [None, Some(datetime!(9999-12-31 23:59:59 UTC))] {
                assert!(
                    matches!(
                        deployment_dates(Some(start), expires, now),
                        Err(Error::Invalid(_))
                    ),
                    "{start} {expires:?}"
                );
            }
        }
        // Échéance aberrante avec un début admis : refusée, sans débordement.
        for expires in [
            datetime!(9999-12-31 23:59:59 -23:59),
            datetime!(-9999-01-01 00:00 +23:59),
        ] {
            assert!(matches!(
                deployment_dates(None, Some(expires), now),
                Err(Error::Invalid(_))
            ));
        }
    }

    #[test]
    fn les_dates_admises_sont_rendues_en_utc() {
        use time::macros::datetime;
        let now = datetime!(2026-12-21 10:00 UTC);
        assert_eq!(
            deployment_dates(None, None, now).expect("par défaut"),
            (now, now + DEFAULT_VALIDITY)
        );
        let (start, expires) = deployment_dates(
            Some(datetime!(2027-12-20 23:00 -02:00)),
            Some(datetime!(2028-01-10 12:00 +01:00)),
            now,
        )
        .expect("dans un an");
        assert_eq!(start, datetime!(2027-12-21 01:00 UTC));
        assert_eq!(start.offset(), time::UtcOffset::UTC);
        assert_eq!(expires, datetime!(2028-01-10 11:00 UTC));
        assert_eq!(expires.offset(), time::UtcOffset::UTC);
        // Début passé de moins de 90 jours : admis (il part au premier passage).
        deployment_dates(Some(datetime!(2026-10-01 10:00 UTC)), None, now).expect("passé proche");
    }

    #[test]
    fn chaque_etat_de_cible_se_relit() {
        for status in TargetStatus::ALL {
            assert_eq!(TargetStatus::parse(status.as_str()).ok(), Some(status));
        }
        assert!(TargetStatus::parse("inconnu").is_err());
        assert!(TargetStatus::SucceededRebootRequired.is_success());
        assert!(!TargetStatus::Offline.is_success());
    }

    #[test]
    fn un_jeton_de_telechargement_est_aleatoire_et_seule_son_empreinte_compte() {
        let (a, hash_a) = new_download_token().expect("jeton");
        let (b, _) = new_download_token().expect("jeton");
        assert_ne!(a, b);
        assert_eq!(a.len(), 43);
        assert_eq!(download_token_hash(&a), hash_a);
        assert_ne!(download_token_hash(&b), hash_a);
    }

    #[test]
    fn chaque_contenu_va_au_systeme_qui_sait_l_installer() {
        use PackageKind::*;
        let windows = Some("windows");
        let linux = Some("linux");
        // Système inconnu : rien n'est refusé.
        for kind in [Some(Msi), Some(Deb), Some(Rpm), None] {
            assert_eq!(incompatibility(kind, None, None), None);
        }
        // Correctifs et paquets Windows : Windows seulement.
        for kind in [None, Some(Msi), Some(Exe), Some(Winget)] {
            assert_eq!(incompatibility(kind, windows, Some("Windows 11 Pro")), None);
            assert!(incompatibility(kind, linux, Some("Debian GNU/Linux")).is_some());
            assert!(incompatibility(kind, Some("macos"), None).is_some());
        }
        // Paquets Linux : Linux seulement, et la famille de la distribution si elle est connue.
        for kind in [Deb, Rpm] {
            assert!(incompatibility(Some(kind), windows, Some("Windows 11 Pro")).is_some());
            assert_eq!(incompatibility(Some(kind), linux, None), None);
            assert_eq!(incompatibility(Some(kind), linux, Some("Arch Linux")), None);
        }
        for name in ["Debian GNU/Linux", "Ubuntu"] {
            assert_eq!(incompatibility(Some(Deb), linux, Some(name)), None);
            assert!(incompatibility(Some(Rpm), linux, Some(name)).is_some());
        }
        for name in ["Rocky Linux", "AlmaLinux", "Fedora Linux"] {
            assert_eq!(incompatibility(Some(Rpm), linux, Some(name)), None);
            assert!(incompatibility(Some(Deb), linux, Some(name)).is_some());
        }
        // Android (lot 13) : ni correctif Windows ni paquet ne s'y applique.
        for kind in [
            None,
            Some(Msi),
            Some(Exe),
            Some(Winget),
            Some(Deb),
            Some(Rpm),
        ] {
            assert!(
                incompatibility(kind, Some("android"), Some("Android")).is_some(),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn la_famille_d_une_distribution_se_lit_dans_son_nom() {
        assert_eq!(
            linux_package_family("Debian GNU/Linux"),
            Some(PackageKind::Deb)
        );
        assert_eq!(linux_package_family("Ubuntu"), Some(PackageKind::Deb));
        assert_eq!(linux_package_family("Rocky Linux"), Some(PackageKind::Rpm));
        assert_eq!(linux_package_family("AlmaLinux"), Some(PackageKind::Rpm));
        assert_eq!(linux_package_family("Linux"), None);
        assert_eq!(linux_package_family("Fedora Linux"), Some(PackageKind::Rpm));
        assert_eq!(linux_package_family("openSUSE Leap"), None);
    }
}
