//! Auto-mise à jour des agents (CDC §4.3 mécanisme 7, S6, annexe C.5 ; ADR 0007) : versions
//! publiées, campagnes de mise à jour par organisation, état par machine.
//!
//! - **Versions** ([`AgentRelease`]) : catalogue de l'**instance**, sans organisation. Publier et
//!   retirer une version est réservé à l'administrateur de l'instance (vérifié par la couche API) ;
//!   l'écriture est auditée dans l'organisation de l'acteur. Le fichier est dans le dépôt des
//!   binaires ([`crate::store::PackageStore`]), adressé par son SHA-256.
//! - **Campagnes** ([`Campaign`]) : une version cible, sur des machines figées à la création. Pour
//!   chaque machine, le binaire retenu est celui de son système et de son architecture ; une machine
//!   déjà à la version cible est `skipped`, une machine sans binaire publié `unsupported`, comme
//!   une machine dont l'agent n'annonce pas l'auto-mise à jour (`self_update`) : version Google Play
//!   de l'agent Android (mise à jour par le Play Store, ADR 0020 du 03/12/2026), agent Windows lancé
//!   hors service. Une machine qui ne s'est jamais connectée (capacités inconnues) reste visée.
//! - **Déploiement progressif** : le planificateur envoie l'ordre à au plus `batch_size` machines à
//!   la fois ; il **arrête** la campagne ([`Database::evaluate_campaign`]) quand la part d'échecs
//!   (refus, retours arrière, absences de résultat) dépasse le seuil.
//! - **Échéance** : une campagne a une date limite (`deadline_at`, 7 jours après sa création par
//!   défaut). À l'échéance, ses machines non terminées sont closes `cancelled` et la campagne passe
//!   `expired` : une machine restée hors ligne ne la garde pas ouverte indéfiniment.
//! - **Retrait d'urgence** ([`Database::retire_agent_release`]) : toujours possible ; les machines
//!   qui attendent ou reçoivent le binaire retiré sont closes dans toutes les organisations, et son
//!   téléchargement est refusé ([`Database::release_grant`]).
//!
//! Succès d'une machine : elle se reconnecte en annonçant la version cible (poignée de main), ce que
//! constate [`Database::close_campaign_targets`]. Un `RolledBack` rapporté ensuite l'emporte.

use std::collections::BTreeMap;

use rmm_protocol::handshake::{AgentCapability, Arch, OsFamily};
use rmm_protocol::ids::AgentId;
use rmm_protocol::messages::{AgentError, AgentErrorCode};
use rmm_protocol::update::{UpdateState, UpdateStatus};
use serde_json::json;
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::audit::AuditEvent;
use crate::db::Database;
use crate::error::{Error, Result, unexpected};
use crate::ids::{AgentReleaseId, GroupId, MachineId, UpdateCampaignId};
use crate::page::{Page, PageRequest};
use crate::repo::deployments::MAX_MACHINES_PER_DEPLOYMENT;
use crate::repo::machines::capability_name;
use crate::repo::packages::{clean_file_name, lock_package_file, sha256_from_db};
use crate::repo::{arch_str, clean_name, os_family_str, parse_arch, parse_os_family};
use crate::scope::{OrgId, OrgScope};
use crate::store::{StoredFile, sha256_hex};

/// Taille de lot par défaut : machines mises à jour en même temps.
pub const DEFAULT_BATCH_SIZE: u32 = 10;
/// Seuil d'échecs par défaut, en pourcentage des machines terminées.
pub const DEFAULT_FAILURE_THRESHOLD_PERCENT: u32 = 20;
/// Délai par défaut accordé au nouvel agent pour se connecter avant le retour arrière.
pub const DEFAULT_ROLLBACK_AFTER_SECS: u32 = 300;
/// Bornes du délai de retour arrière (celles de l'agent : `rmm_agent::update`).
pub const MIN_ROLLBACK_AFTER_SECS: u32 = 30;
pub const MAX_ROLLBACK_AFTER_SECS: u32 = 3600;
/// Échéance par défaut d'une campagne, en heures après sa création (7 jours).
pub const DEFAULT_DEADLINE_HOURS: u32 = 7 * 24;
/// Bornes de l'échéance d'une campagne, en heures (1 heure à 90 jours).
pub const MIN_DEADLINE_HOURS: u32 = 1;
pub const MAX_DEADLINE_HOURS: u32 = 90 * 24;
/// Campagnes en cours au plus par organisation (issue #282) : le planificateur les parcourt à
/// chaque passage, le travail imputable à une organisation reste borné.
pub const MAX_RUNNING_CAMPAIGNS_PER_ORG: i64 = 20;
/// Longueur maximale d'une version (celle de l'agent).
const MAX_VERSION_LEN: usize = 64;
/// Longueur maximale d'une cause enregistrée.
const MAX_REASON_LEN: usize = 1000;

/// Vérifie une version : celle que l'agent acceptera (`rmm_agent::update::validate_version`).
pub fn check_version(value: &str) -> Result<String> {
    let value = value.trim();
    let valid = !value.is_empty()
        && value.len() <= MAX_VERSION_LEN
        && value
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'));
    if !valid {
        return Err(Error::Invalid(format!(
            "version : 1 à {MAX_VERSION_LEN} caractères parmi lettres, chiffres, « . », « - », \
             « + », « _ », en commençant par une lettre ou un chiffre"
        )));
    }
    Ok(value.to_owned())
}

/// Forme de la signature d'une mise à jour (ADR 0044) : `v1:` et 128 chiffres hexadécimaux
/// minuscules, pour un binaire Windows, Linux ou macOS seulement. Le serveur la transporte ; c'est
/// l'agent qui la vérifie, avec ses clés publiques.
pub fn check_update_signature(
    value: Option<&str>,
    os_family: OsFamily,
    kind: ReleaseKind,
) -> Result<()> {
    let Some(value) = value else {
        return Ok(());
    };
    if kind != ReleaseKind::Binary || os_family == OsFamily::Android {
        return Err(Error::Invalid(
            "signature : réservée aux binaires Windows, Linux et macOS".into(),
        ));
    }
    let valid = value.strip_prefix("v1:").is_some_and(|hex| {
        hex.len() == 128 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    });
    if !valid {
        return Err(Error::Invalid(
            "signature : « v1: » suivi de 128 chiffres hexadécimaux minuscules attendu".into(),
        ));
    }
    Ok(())
}

/// Type de fichier d'une version publiée (ADR 0015).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReleaseKind {
    /// Binaire nu : celui de l'auto-mise à jour, et l'installeur sous Windows et macOS
    /// (`rmm-agent install` se copie lui-même).
    Binary,
    /// Paquet Debian/Ubuntu (Linux seulement). Jamais choisi par une campagne.
    Deb,
    /// Paquet Rocky/AlmaLinux (Linux seulement). Jamais choisi par une campagne.
    Rpm,
}

impl ReleaseKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Binary => "binary",
            Self::Deb => "deb",
            Self::Rpm => "rpm",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        match value {
            "binary" => Ok(Self::Binary),
            "deb" => Ok(Self::Deb),
            "rpm" => Ok(Self::Rpm),
            other => Err(unexpected("agent_releases.kind", other)),
        }
    }
}

/// Version d'agent publiée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRelease {
    pub id: AgentReleaseId,
    pub version: String,
    pub os_family: OsFamily,
    pub arch: Arch,
    pub kind: ReleaseKind,
    pub file_name: String,
    pub sha256: [u8; 32],
    pub size: u64,
    pub notes: String,
    /// Signature transmise aux agents (ADR 0044) ; absente d'une version publiée sans elle.
    pub update_signature: Option<String>,
    pub published_by: String,
    pub published_at: OffsetDateTime,
    pub retired_at: Option<OffsetDateTime>,
}

/// Demande de publication (le fichier est déjà reçu et haché).
#[derive(Debug, Clone)]
pub struct NewAgentRelease {
    pub version: String,
    pub os_family: OsFamily,
    pub arch: Arch,
    pub kind: ReleaseKind,
    pub file_name: String,
    pub notes: String,
    /// Voir [`check_update_signature`].
    pub update_signature: Option<String>,
}

/// Machines visées : une sélection, ou les machines actives d'un groupe à la création.
#[derive(Debug, Clone)]
pub enum CampaignTargets {
    Machines(Vec<MachineId>),
    Group(GroupId),
}

/// Demande de création d'une campagne.
#[derive(Debug, Clone)]
pub struct NewCampaign {
    pub name: String,
    pub version: String,
    pub targets: CampaignTargets,
    pub batch_size: Option<u32>,
    pub failure_threshold_percent: Option<u32>,
    pub rollback_after_secs: Option<u32>,
    /// Échéance en heures après la création ([`DEFAULT_DEADLINE_HOURS`] par défaut).
    pub deadline_hours: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampaignStatus {
    Running,
    /// Arrêtée automatiquement (seuil d'échecs dépassé).
    Stopped,
    Completed,
    Cancelled,
    /// Échéance atteinte : les machines non terminées ont été closes.
    Expired,
}

impl CampaignStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Stopped => "stopped",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Expired => "expired",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "running" => Ok(Self::Running),
            "stopped" => Ok(Self::Stopped),
            "completed" => Ok(Self::Completed),
            "cancelled" => Ok(Self::Cancelled),
            "expired" => Ok(Self::Expired),
            other => Err(unexpected("agent_update_campaigns.status", other)),
        }
    }
}

/// État d'une machine dans une campagne.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateTargetStatus {
    Pending,
    /// Ordre envoyé, pas encore de nouvelle.
    Sent,
    Downloading,
    Verified,
    /// Paquet vérifié, installation demandée à l'utilisateur du poste (Android : le système exige
    /// sa confirmation). En vol, comme `Verified`.
    AwaitingUser,
    /// Reconnectée avec la version cible.
    Succeeded,
    /// Binaire refusé par l'agent (taille, empreinte) : ancien agent intact.
    Rejected,
    /// Le nouvel agent ne s'est pas connecté : ancien binaire remis.
    RolledBack,
    /// Pas de binaire publié pour ce système, ou agent sans auto-mise à jour.
    Unsupported,
    /// Erreur de l'agent, ou aucun résultat dans le délai.
    Failed,
    /// Déjà à la version cible à la création.
    Skipped,
    Cancelled,
}

impl UpdateTargetStatus {
    pub const ALL: [Self; 12] = [
        Self::Pending,
        Self::Sent,
        Self::Downloading,
        Self::Verified,
        Self::AwaitingUser,
        Self::Succeeded,
        Self::Rejected,
        Self::RolledBack,
        Self::Unsupported,
        Self::Failed,
        Self::Skipped,
        Self::Cancelled,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Sent => "sent",
            Self::Downloading => "downloading",
            Self::Verified => "verified",
            Self::AwaitingUser => "awaiting_user",
            Self::Succeeded => "succeeded",
            Self::Rejected => "rejected",
            Self::RolledBack => "rolled_back",
            Self::Unsupported => "unsupported",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|status| status.as_str() == value)
            .ok_or_else(|| unexpected("agent_update_targets.status", value))
    }

    /// Ordre envoyé, issue attendue.
    pub fn is_in_flight(self) -> bool {
        matches!(
            self,
            Self::Sent | Self::Downloading | Self::Verified | Self::AwaitingUser
        )
    }
}

/// Décompte des machines d'une campagne par état.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CampaignCounts {
    pub pending: u32,
    pub in_flight: u32,
    pub succeeded: u32,
    pub rejected: u32,
    pub rolled_back: u32,
    pub unsupported: u32,
    pub failed: u32,
    pub skipped: u32,
    pub cancelled: u32,
}

impl CampaignCounts {
    /// Échecs de la nouvelle version : refus, retours arrière, absences de résultat.
    pub fn failures(&self) -> u32 {
        self.rejected + self.rolled_back + self.failed
    }

    /// Machines dont la mise à jour est allée à son terme (succès ou échec).
    pub fn finished(&self) -> u32 {
        self.succeeded + self.failures()
    }

    /// Machines où la mise à jour a été ou sera tentée.
    pub fn attempted(&self) -> u32 {
        self.pending + self.in_flight + self.finished()
    }

    pub fn total(&self) -> u32 {
        self.attempted() + self.unsupported + self.skipped + self.cancelled
    }
}

/// Règle d'arrêt automatique : la part d'échecs dépasse le seuil, mesurée sur au moins un lot.
///
/// `échecs × 100 > seuil × max(terminées, échantillon)`, avec `échantillon = min(taille de lot,
/// machines tentées)` : une campagne n'est pas arrêtée sur le premier échec d'un grand parc, mais
/// elle l'est dès que les échecs d'un premier lot dépassent le seuil (un seuil de 100 % ne
/// l'arrête jamais).
pub fn exceeds_threshold(counts: &CampaignCounts, batch_size: u32, threshold_percent: u32) -> bool {
    let sample = batch_size.min(counts.attempted()).max(1);
    let base = counts.finished().max(sample);
    u64::from(counts.failures()) * 100 > u64::from(threshold_percent) * u64::from(base)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Campaign {
    pub id: UpdateCampaignId,
    pub name: String,
    pub version: String,
    pub target_group_id: Option<GroupId>,
    pub batch_size: u32,
    pub failure_threshold_percent: u32,
    pub rollback_after_secs: u32,
    pub status: CampaignStatus,
    pub stop_reason: Option<String>,
    pub created_by: String,
    pub created_at: OffsetDateTime,
    /// Échéance : au-delà, les machines non terminées sont closes et la campagne expire.
    pub deadline_at: OffsetDateTime,
    pub finished_at: Option<OffsetDateTime>,
    pub counts: CampaignCounts,
}

/// Machine d'une campagne.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampaignTarget {
    pub machine_id: MachineId,
    pub hostname: String,
    /// La machine a été retirée du parc (ADR 0012) : son état reste l'historique de la campagne.
    pub machine_deleted: bool,
    pub os_family: Option<OsFamily>,
    pub arch: Option<Arch>,
    pub from_version: Option<String>,
    pub current_version: String,
    pub release_id: Option<AgentReleaseId>,
    pub status: UpdateTargetStatus,
    pub reason: Option<String>,
    pub dispatched_at: Option<OffsetDateTime>,
    pub updated_at: Option<OffsetDateTime>,
    pub finished_at: Option<OffsetDateTime>,
}

/// Machine en attente, candidate à un envoi (planificateur).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateCandidate {
    pub machine_id: MachineId,
    pub agent_id: AgentId,
    pub disabled: bool,
}

/// Ordre prêt à partir pour une machine réservée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateDispatch {
    pub machine_id: MachineId,
    pub sha256: [u8; 32],
    pub size: u64,
    pub update_signature: Option<String>,
}

/// Campagne active vue par le planificateur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchedulerCampaign {
    pub org: OrgId,
    pub id: UpdateCampaignId,
    pub version: String,
    pub batch_size: u32,
    pub rollback_after_secs: u32,
}

/// Fichier servi à un agent pour une cible en cours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseGrant {
    pub org: OrgId,
    pub sha256: [u8; 32],
    pub size: u64,
    pub file_name: String,
}

const RELEASE_COLUMNS: &str = "id, version, os_family, arch, kind, file_name, sha256, size_bytes, \
     notes, update_signature, published_by, published_at, retired_at";

#[derive(sqlx::FromRow)]
struct ReleaseRow {
    id: Uuid,
    version: String,
    os_family: String,
    arch: String,
    kind: String,
    file_name: String,
    sha256: Vec<u8>,
    size_bytes: i64,
    notes: String,
    update_signature: Option<String>,
    published_by: String,
    published_at: OffsetDateTime,
    retired_at: Option<OffsetDateTime>,
}

impl TryFrom<ReleaseRow> for AgentRelease {
    type Error = Error;

    fn try_from(row: ReleaseRow) -> Result<Self> {
        Ok(Self {
            id: AgentReleaseId(row.id),
            version: row.version,
            os_family: parse_os_family(&row.os_family)?,
            arch: parse_arch(&row.arch)?,
            kind: ReleaseKind::parse(&row.kind)?,
            file_name: row.file_name,
            sha256: sha256_from_db("agent_releases.sha256", &row.sha256)?,
            size: u64::try_from(row.size_bytes).unwrap_or(0),
            notes: row.notes,
            update_signature: row.update_signature,
            published_by: row.published_by,
            published_at: row.published_at,
            retired_at: row.retired_at,
        })
    }
}

/// Colonnes d'une campagne et de son décompte (sous-requête sur ses cibles).
const CAMPAIGN_SELECT: &str = "SELECT c.id, c.name, c.version, c.target_group_id, c.batch_size, \
     c.failure_threshold_percent, c.rollback_after_secs, c.status, c.stop_reason, c.created_by, \
     c.created_at, c.deadline_at, c.finished_at, \
     COUNT(t.machine_id) FILTER (WHERE t.status = 'pending') AS pending, \
     COUNT(t.machine_id) FILTER \
       (WHERE t.status IN ('sent', 'downloading', 'verified', 'awaiting_user')) AS in_flight, \
     COUNT(t.machine_id) FILTER (WHERE t.status = 'succeeded') AS succeeded, \
     COUNT(t.machine_id) FILTER (WHERE t.status = 'rejected') AS rejected, \
     COUNT(t.machine_id) FILTER (WHERE t.status = 'rolled_back') AS rolled_back, \
     COUNT(t.machine_id) FILTER (WHERE t.status = 'unsupported') AS unsupported, \
     COUNT(t.machine_id) FILTER (WHERE t.status = 'failed') AS failed, \
     COUNT(t.machine_id) FILTER (WHERE t.status = 'skipped') AS skipped, \
     COUNT(t.machine_id) FILTER (WHERE t.status = 'cancelled') AS cancelled \
     FROM rmm.agent_update_campaigns c \
     LEFT JOIN rmm.agent_update_targets t \
       ON t.organization_id = c.organization_id AND t.campaign_id = c.id";

const CAMPAIGN_GROUP_BY: &str = "GROUP BY c.id";

#[derive(sqlx::FromRow)]
struct CampaignRow {
    id: Uuid,
    name: String,
    version: String,
    target_group_id: Option<Uuid>,
    batch_size: i32,
    failure_threshold_percent: i32,
    rollback_after_secs: i32,
    status: String,
    stop_reason: Option<String>,
    created_by: String,
    created_at: OffsetDateTime,
    deadline_at: OffsetDateTime,
    finished_at: Option<OffsetDateTime>,
    pending: i64,
    in_flight: i64,
    succeeded: i64,
    rejected: i64,
    rolled_back: i64,
    unsupported: i64,
    failed: i64,
    skipped: i64,
    cancelled: i64,
}

fn count(value: i64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

fn positive(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

impl TryFrom<CampaignRow> for Campaign {
    type Error = Error;

    fn try_from(row: CampaignRow) -> Result<Self> {
        Ok(Self {
            id: UpdateCampaignId(row.id),
            name: row.name,
            version: row.version,
            target_group_id: row.target_group_id.map(GroupId),
            batch_size: positive(row.batch_size),
            failure_threshold_percent: positive(row.failure_threshold_percent),
            rollback_after_secs: positive(row.rollback_after_secs),
            status: CampaignStatus::parse(&row.status)?,
            stop_reason: row.stop_reason,
            created_by: row.created_by,
            created_at: row.created_at,
            deadline_at: row.deadline_at,
            finished_at: row.finished_at,
            counts: CampaignCounts {
                pending: count(row.pending),
                in_flight: count(row.in_flight),
                succeeded: count(row.succeeded),
                rejected: count(row.rejected),
                rolled_back: count(row.rolled_back),
                unsupported: count(row.unsupported),
                failed: count(row.failed),
                skipped: count(row.skipped),
                cancelled: count(row.cancelled),
            },
        })
    }
}

#[derive(sqlx::FromRow)]
struct TargetRow {
    machine_id: Uuid,
    hostname: String,
    machine_deleted: bool,
    os_family: Option<String>,
    arch: Option<String>,
    from_version: Option<String>,
    current_version: String,
    release_id: Option<Uuid>,
    status: String,
    reason: Option<String>,
    dispatched_at: Option<OffsetDateTime>,
    updated_at: Option<OffsetDateTime>,
    finished_at: Option<OffsetDateTime>,
}

impl TryFrom<TargetRow> for CampaignTarget {
    type Error = Error;

    fn try_from(row: TargetRow) -> Result<Self> {
        Ok(Self {
            machine_id: MachineId(row.machine_id),
            hostname: row.hostname,
            machine_deleted: row.machine_deleted,
            os_family: row.os_family.as_deref().map(parse_os_family).transpose()?,
            arch: row.arch.as_deref().map(parse_arch).transpose()?,
            from_version: row.from_version,
            current_version: row.current_version,
            release_id: row.release_id.map(AgentReleaseId),
            status: UpdateTargetStatus::parse(&row.status)?,
            reason: row.reason,
            dispatched_at: row.dispatched_at,
            updated_at: row.updated_at,
            finished_at: row.finished_at,
        })
    }
}

/// Motif d'une machine écartée parce que son agent n'annonce pas l'auto-mise à jour.
pub const SELF_UPDATE_DECLINED: &str = "l'agent ne se met pas à jour par la console \
     (installé depuis Google Play, hors service, ou construit sans clé de mise à jour)";

/// Machine visée lue à la création d'une campagne.
#[derive(sqlx::FromRow)]
struct MachineRow {
    id: Uuid,
    os_family: Option<String>,
    arch: Option<String>,
    agent_version: String,
    /// Capacités annoncées à la dernière connexion ; `None` : jamais connectée.
    capabilities: Option<Vec<String>>,
}

impl MachineRow {
    /// L'agent a annoncé ses capacités, sans l'auto-mise à jour : un ordre `UpdateAgent` serait
    /// refusé (version Google Play de l'agent Android, agent hors service).
    fn declines_self_update(&self) -> bool {
        let wanted = capability_name(AgentCapability::SelfUpdate);
        self.capabilities
            .as_ref()
            .is_some_and(|names| !names.iter().any(|name| Some(name) == wanted.as_ref()))
    }
}

/// Cause bornée, sans caractère de contrôle.
fn clip_reason(reason: &str) -> String {
    reason
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_REASON_LEN)
        .collect()
}

fn check_range(what: &str, value: u32, min: u32, max: u32) -> Result<u32> {
    if !(min..=max).contains(&value) {
        return Err(Error::Invalid(format!("{what} : de {min} à {max}")));
    }
    Ok(value)
}

async fn campaign_row(
    conn: &mut PgConnection,
    org: &OrgId,
    id: UpdateCampaignId,
) -> Result<Campaign> {
    let row: CampaignRow = sqlx::query_as(&format!(
        "{CAMPAIGN_SELECT} WHERE c.organization_id = $1 AND c.id = $2 {CAMPAIGN_GROUP_BY}"
    ))
    .bind(org.as_str())
    .bind(id.0)
    .fetch_optional(conn)
    .await?
    .ok_or(Error::NotFound)?;
    Campaign::try_from(row)
}

/// Verrouille (par `id` croissant) les campagnes où la machine a encore une cible en attente ou en
/// vol, avant toute écriture sur ces cibles : ordre des verrous du module [`crate::repo`]. Rend
/// leurs identifiants.
pub(crate) async fn lock_campaigns_of_machine(
    conn: &mut PgConnection,
    org: &OrgId,
    machine: MachineId,
) -> Result<Vec<Uuid>> {
    Ok(sqlx::query_scalar(
        "SELECT c.id FROM rmm.agent_update_campaigns c \
         WHERE c.organization_id = $1 AND c.id IN (SELECT t.campaign_id \
           FROM rmm.agent_update_targets t WHERE t.organization_id = $1 AND t.machine_id = $2 \
           AND t.status IN ('pending', 'sent', 'downloading', 'verified', 'awaiting_user')) \
         ORDER BY c.id FOR UPDATE",
    )
    .bind(org.as_str())
    .bind(machine.0)
    .fetch_all(conn)
    .await?)
}

/// Clôt `cancelled` les cibles en attente ou en vol d'une machine qui quitte l'organisation
/// (retrait du parc, ADR 0012, ou transfert), dans la transaction de l'appelant, pour les seules
/// campagnes `locked` que l'appelant a verrouillées ([`lock_campaigns_of_machine`]), avec le motif
/// `reason` ; chaque campagne concernée s'achève s'il ne lui reste rien à faire. Rend le nombre de
/// cibles closes.
pub(crate) async fn cancel_targets_of_removed_machine(
    conn: &mut PgConnection,
    org: &OrgId,
    machine: MachineId,
    locked: &[Uuid],
    now: OffsetDateTime,
    reason: &str,
) -> Result<u64> {
    let closed: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE rmm.agent_update_targets SET status = 'cancelled', reason = $3, \
         finished_at = $4, updated_at = $4, download_token_hash = NULL, \
         download_token_expires_at = NULL \
         WHERE organization_id = $1 AND machine_id = $2 AND campaign_id = ANY($5) \
         AND status IN ('pending', 'sent', 'downloading', 'verified', 'awaiting_user') \
         RETURNING campaign_id",
    )
    .bind(org.as_str())
    .bind(machine.0)
    .bind(reason)
    .bind(now)
    .bind(locked)
    .fetch_all(&mut *conn)
    .await?;
    for campaign in &closed {
        complete_if_done(conn, org, UpdateCampaignId(*campaign), now).await?;
    }
    Ok(u64::try_from(closed.len()).unwrap_or(u64::MAX))
}

/// Clôt la campagne si plus rien n'est en attente ni en vol.
async fn complete_if_done(
    conn: &mut PgConnection,
    org: &OrgId,
    id: UpdateCampaignId,
    now: OffsetDateTime,
) -> Result<()> {
    sqlx::query(
        "UPDATE rmm.agent_update_campaigns SET status = 'completed', finished_at = $3 \
         WHERE organization_id = $1 AND id = $2 AND status = 'running' \
         AND NOT EXISTS (SELECT 1 FROM rmm.agent_update_targets t \
           WHERE t.organization_id = $1 AND t.campaign_id = $2 \
           AND t.status IN ('pending', 'sent', 'downloading', 'verified', 'awaiting_user'))",
    )
    .bind(org.as_str())
    .bind(id.0)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// Arrête la campagne (verrouillée par l'appelant) dont le seuil d'échecs est dépassé : ses
/// machines en attente sont closes `cancelled`, l'arrêt est journalisé. `late` : l'échec qui fait
/// dépasser le seuil est arrivé après la clôture de la campagne (voir
/// [`Database::record_agent_update_status`]).
async fn stop_over_threshold(
    conn: &mut PgConnection,
    scope: &OrgScope,
    campaign: &Campaign,
    now: OffsetDateTime,
    late: bool,
) -> Result<()> {
    let counts = campaign.counts;
    let reason = format!(
        "seuil d'échecs dépassé{} : {} échec(s) sur {} machine(s) terminée(s) (seuil {} %)",
        if late {
            " après la clôture (échec rapporté tardivement)"
        } else {
            ""
        },
        counts.failures(),
        counts.finished(),
        campaign.failure_threshold_percent
    );
    sqlx::query(
        "UPDATE rmm.agent_update_campaigns SET status = 'stopped', stop_reason = $3, \
         finished_at = $4 WHERE organization_id = $1 AND id = $2",
    )
    .bind(scope.org_id().as_str())
    .bind(campaign.id.0)
    .bind(&reason)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE rmm.agent_update_targets SET status = 'cancelled', \
         reason = 'campagne arrêtée : seuil d''échecs dépassé', finished_at = $3, \
         updated_at = $3 \
         WHERE organization_id = $1 AND campaign_id = $2 AND status = 'pending'",
    )
    .bind(scope.org_id().as_str())
    .bind(campaign.id.0)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    crate::audit::insert(
        conn,
        scope,
        &AuditEvent::new("agent_update.campaign.stop")
            .target("agent_update_campaign", campaign.id)
            .outcome(crate::audit::Outcome::Failure)
            .details(json!({ "version": campaign.version, "reason": reason, "late": late })),
    )
    .await
}

impl Database {
    // ------------------------------------------------------------------------------------------
    // Versions publiées (catalogue de l'instance)

    /// Publie une version d'agent dont le fichier est reçu (`file`, pas encore rangé). L'appelant a
    /// vérifié que l'acteur administre l'instance. L'audit va dans l'organisation de l'acteur.
    pub async fn publish_agent_release(
        &self,
        scope: &OrgScope,
        request: NewAgentRelease,
        file: StoredFile,
    ) -> Result<AgentRelease> {
        let version = check_version(&request.version)?;
        let file_name = clean_file_name(&request.file_name)?;
        let notes = request.notes.trim().to_owned();
        if notes.chars().count() > 2000 {
            return Err(Error::Invalid("notes : 2000 caractères au plus".into()));
        }
        if request.kind != ReleaseKind::Binary && request.os_family != OsFamily::Linux {
            return Err(Error::Invalid(
                "type : les paquets deb et rpm sont réservés à Linux".into(),
            ));
        }
        check_update_signature(
            request.update_signature.as_deref(),
            request.os_family,
            request.kind,
        )?;
        let mut tx = self.begin_write(scope).await?;
        // Une suppression d'orphelin concurrente du même contenu attend cette publication.
        lock_package_file(tx.conn(), &file.sha256).await?;
        let row: ReleaseRow = sqlx::query_as(&format!(
            "INSERT INTO rmm.agent_releases (id, version, os_family, arch, kind, file_name, \
             sha256, size_bytes, notes, update_signature, published_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) \
             RETURNING {RELEASE_COLUMNS}"
        ))
        .bind(AgentReleaseId::new_random().0)
        .bind(&version)
        .bind(os_family_str(request.os_family))
        .bind(arch_str(request.arch))
        .bind(request.kind.as_str())
        .bind(&file_name)
        .bind(file.sha256.as_slice())
        .bind(i64::try_from(file.size).unwrap_or(i64::MAX))
        .bind(&notes)
        .bind(&request.update_signature)
        .bind(scope.actor().id())
        .fetch_one(tx.conn())
        .await
        .map_err(|error| match Error::from(error) {
            Error::Conflict(_) => Error::Conflict(
                "cette version est déjà publiée pour ce système, cette architecture et ce type",
            ),
            other => other,
        })?;
        let release = AgentRelease::try_from(row)?;
        tx.commit(
            AuditEvent::new("agent_release.publish")
                .target("agent_release", release.id)
                .details(json!({
                    "version": release.version,
                    "os_family": os_family_str(release.os_family),
                    "arch": arch_str(release.arch),
                    "kind": release.kind.as_str(),
                    "file_name": release.file_name,
                    "sha256": sha256_hex(&release.sha256),
                    "size": release.size,
                    "update_signature": release.update_signature,
                })),
        )
        .await?;
        Ok(release)
    }

    /// Versions publiées, les plus récentes d'abord ; les retirées seulement sur demande. Le
    /// catalogue est le même pour toutes les organisations et ne contient aucune donnée
    /// d'organisation.
    pub async fn list_agent_releases(&self, include_retired: bool) -> Result<Vec<AgentRelease>> {
        let rows: Vec<ReleaseRow> = sqlx::query_as(&format!(
            "SELECT {RELEASE_COLUMNS} FROM rmm.agent_releases \
             WHERE ($1 OR retired_at IS NULL) ORDER BY published_at DESC, id LIMIT 500"
        ))
        .bind(include_retired)
        .fetch_all(self.pool())
        .await?;
        rows.into_iter().map(AgentRelease::try_from).collect()
    }

    /// Une version publiée **non retirée** (téléchargement de l'installeur depuis la console,
    /// ADR 0015) : `NotFound` si elle n'existe pas ou a été retirée. Le catalogue est celui de
    /// l'instance : pas de filtre d'organisation (exception C3 déclarée).
    pub async fn get_active_agent_release(&self, id: AgentReleaseId) -> Result<AgentRelease> {
        let row: Option<ReleaseRow> = sqlx::query_as(&format!(
            "SELECT {RELEASE_COLUMNS} FROM rmm.agent_releases \
             WHERE id = $1 AND retired_at IS NULL"
        ))
        .bind(id.0)
        .fetch_optional(self.pool())
        .await?;
        row.ok_or(Error::NotFound).and_then(AgentRelease::try_from)
    }

    /// Retire une version (suppression logique). **Toujours possible** : c'est le retrait
    /// d'urgence d'un binaire défectueux. Réservé à l'administrateur de l'instance (vérifié par la
    /// couche API).
    ///
    /// **Portée de l'instance, explicite** : le catalogue est commun à toutes les organisations,
    /// donc les machines qui attendent ou reçoivent ce binaire (`pending`, `sent`, `downloading`,
    /// `verified`) sont closes `cancelled` dans **toutes** les organisations, jeton de
    /// téléchargement effacé (requêtes sans filtre d'organisation, comme les fonctions système du
    /// planificateur) ; les campagnes en cours qui n'ont plus rien à faire sont closes. Une machine
    /// déjà en période d'essai (binaire téléchargé) peut encore basculer : sa version annoncée fait
    /// foi. Le téléchargement d'une version retirée est refusé ([`Database::release_grant`]).
    ///
    /// Audit : `agent_release.retire` dans l'organisation de l'acteur (nombre total de machines
    /// closes), et une entrée système dans chaque autre organisation touchée (ses machines closes).
    /// Rend l'empreinte du fichier, à supprimer du dépôt si plus rien ne la cite.
    pub async fn retire_agent_release(
        &self,
        scope: &OrgScope,
        id: AgentReleaseId,
    ) -> Result<[u8; 32]> {
        let mut tx = self.begin_write(scope).await?;
        let row: Option<(String, Vec<u8>)> = sqlx::query_as(
            "UPDATE rmm.agent_releases SET retired_at = now() \
             WHERE id = $1 AND retired_at IS NULL RETURNING version, sha256",
        )
        .bind(id.0)
        .fetch_optional(tx.conn())
        .await?;
        let (version, sha256) = row.ok_or(Error::NotFound)?;
        let sha256 = sha256_from_db("agent_releases.sha256", &sha256)?;
        // Toutes organisations : portée de l'instance (le binaire est le même pour toutes).
        let cancelled: Vec<(String,)> = sqlx::query_as(
            "UPDATE rmm.agent_update_targets SET status = 'cancelled', \
             reason = 'version retirée par l''administrateur de l''instance', \
             finished_at = now(), updated_at = now(), download_token_hash = NULL, \
             download_token_expires_at = NULL \
             WHERE release_id = $1 \
             AND status IN ('pending', 'sent', 'downloading', 'verified', 'awaiting_user') \
             RETURNING organization_id",
        )
        .bind(id.0)
        .fetch_all(tx.conn())
        .await?;
        sqlx::query(
            "UPDATE rmm.agent_update_campaigns c SET status = 'completed', finished_at = now() \
             WHERE c.status = 'running' \
             AND EXISTS (SELECT 1 FROM rmm.agent_update_targets t \
               WHERE t.organization_id = c.organization_id AND t.campaign_id = c.id \
               AND t.release_id = $1) \
             AND NOT EXISTS (SELECT 1 FROM rmm.agent_update_targets t \
               WHERE t.organization_id = c.organization_id AND t.campaign_id = c.id \
               AND t.status IN ('pending', 'sent', 'downloading', 'verified', 'awaiting_user'))",
        )
        .bind(id.0)
        .execute(tx.conn())
        .await?;
        let mut per_org: BTreeMap<String, u64> = BTreeMap::new();
        for (org,) in &cancelled {
            *per_org.entry(org.clone()).or_default() += 1;
        }
        for (org, count) in &per_org {
            if org == scope.org_id().as_str() {
                continue;
            }
            let affected = OrgScope::system_for(OrgId::new(org.clone())?, "agent-release-retire");
            tx.audit_also(
                &affected,
                &AuditEvent::new("agent_release.retire")
                    .target("agent_release", id)
                    .details(json!({
                        "version": version,
                        "sha256": sha256_hex(&sha256),
                        "cancelled_targets": count,
                    })),
            )
            .await?;
        }
        tx.commit(
            AuditEvent::new("agent_release.retire")
                .target("agent_release", id)
                .details(json!({
                    "version": version,
                    "sha256": sha256_hex(&sha256),
                    "cancelled_targets": cancelled.len(),
                    "organizations": per_org.len(),
                })),
        )
        .await?;
        Ok(sha256)
    }

    // ------------------------------------------------------------------------------------------
    // Campagnes (organisation)

    /// Crée une campagne : machines figées à la création, binaire retenu par machine.
    pub async fn create_agent_update_campaign(
        &self,
        scope: &OrgScope,
        request: NewCampaign,
    ) -> Result<Campaign> {
        let name = clean_name("nom de la campagne", &request.name)?;
        let version = check_version(&request.version)?;
        let batch_size = check_range(
            "taille de lot",
            request.batch_size.unwrap_or(DEFAULT_BATCH_SIZE),
            1,
            1000,
        )?;
        let threshold = check_range(
            "seuil d'échecs (%)",
            request
                .failure_threshold_percent
                .unwrap_or(DEFAULT_FAILURE_THRESHOLD_PERCENT),
            0,
            100,
        )?;
        let rollback_after = check_range(
            "délai de retour arrière (s)",
            request
                .rollback_after_secs
                .unwrap_or(DEFAULT_ROLLBACK_AFTER_SECS),
            MIN_ROLLBACK_AFTER_SECS,
            MAX_ROLLBACK_AFTER_SECS,
        )?;
        let deadline_hours = check_range(
            "échéance (heures)",
            request.deadline_hours.unwrap_or(DEFAULT_DEADLINE_HOURS),
            MIN_DEADLINE_HOURS,
            MAX_DEADLINE_HOURS,
        )?;
        let org = scope.org_id().as_str();
        let mut tx = self.begin_write(scope).await?;
        // Sérialise les créations d'une organisation : le plafond tient sous la concurrence.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("rmm.agent_update_campaigns.running:{org}"))
            .execute(tx.conn())
            .await?;
        let running: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM rmm.agent_update_campaigns \
             WHERE organization_id = $1 AND status = 'running'",
        )
        .bind(org)
        .fetch_one(tx.conn())
        .await?;
        if running >= MAX_RUNNING_CAMPAIGNS_PER_ORG {
            return Err(Error::Rejected {
                code: "campaign_limit",
                message: "trop de campagnes de mise à jour en cours dans l'organisation : en \
                          terminer ou en annuler avant d'en créer une autre"
                    .into(),
            });
        }
        let published: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM rmm.agent_releases WHERE version = $1 AND kind = 'binary' \
             AND retired_at IS NULL LIMIT 1",
        )
        .bind(&version)
        .fetch_optional(tx.conn())
        .await?;
        if published.is_none() {
            return Err(Error::Invalid(format!(
                "aucun binaire publié pour la version {version}"
            )));
        }
        let (group, machines): (Option<GroupId>, Vec<MachineRow>) = match &request.targets {
            CampaignTargets::Machines(ids) => {
                let mut ids: Vec<Uuid> = ids.iter().map(|m| m.0).collect();
                ids.sort_unstable();
                ids.dedup();
                if ids.is_empty() || ids.len() > MAX_MACHINES_PER_DEPLOYMENT {
                    return Err(Error::Invalid(format!(
                        "de 1 à {MAX_MACHINES_PER_DEPLOYMENT} machines par campagne"
                    )));
                }
                let found: Vec<MachineRow> = sqlx::query_as(
                    "SELECT id, os_family, arch, agent_version, capabilities FROM rmm.machines \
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
            CampaignTargets::Group(group) => {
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
                let found: Vec<MachineRow> = sqlx::query_as(
                    "SELECT id, os_family, arch, agent_version, capabilities FROM rmm.machines \
                     WHERE organization_id = $1 AND group_id = $2 AND disabled_at IS NULL \
                     AND deleted_at IS NULL ORDER BY id LIMIT $3",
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
                        "de 1 à {MAX_MACHINES_PER_DEPLOYMENT} machines par campagne"
                    )));
                }
                (Some(*group), found)
            }
        };
        let id = UpdateCampaignId::new_random();
        sqlx::query(
            "INSERT INTO rmm.agent_update_campaigns (id, organization_id, name, version, \
             target_group_id, batch_size, failure_threshold_percent, rollback_after_secs, \
             created_by, deadline_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, now() + make_interval(hours => $10::int))",
        )
        .bind(id.0)
        .bind(org)
        .bind(&name)
        .bind(&version)
        .bind(group.map(|g| g.0))
        .bind(i32::try_from(batch_size).unwrap_or(i32::MAX))
        .bind(i32::try_from(threshold).unwrap_or(i32::MAX))
        .bind(i32::try_from(rollback_after).unwrap_or(i32::MAX))
        .bind(scope.actor().id())
        .bind(i32::try_from(deadline_hours).unwrap_or(i32::MAX))
        .execute(tx.conn())
        .await?;
        for machine in &machines {
            let release: Option<Uuid> = match (&machine.os_family, &machine.arch) {
                (Some(os), Some(arch)) => {
                    sqlx::query_scalar(
                        "SELECT id FROM rmm.agent_releases WHERE version = $1 \
                         AND os_family = $2 AND arch = $3 AND kind = 'binary' \
                         AND retired_at IS NULL",
                    )
                    .bind(&version)
                    .bind(os)
                    .bind(arch)
                    .fetch_optional(tx.conn())
                    .await?
                }
                _ => None,
            };
            let (status, reason) = if machine.agent_version == version {
                ("skipped", Some("déjà à la version cible"))
            } else if machine.declines_self_update() {
                ("unsupported", Some(SELF_UPDATE_DECLINED))
            } else if release.is_none() {
                (
                    "unsupported",
                    Some("aucun binaire publié pour ce système et cette architecture"),
                )
            } else {
                ("pending", None)
            };
            sqlx::query(
                "INSERT INTO rmm.agent_update_targets (campaign_id, machine_id, organization_id, \
                 release_id, from_version, status, reason, finished_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, \
                   CASE WHEN $6 = 'pending' THEN NULL ELSE now() END)",
            )
            .bind(id.0)
            .bind(machine.id)
            .bind(org)
            .bind(release)
            .bind(&machine.agent_version)
            .bind(status)
            .bind(reason)
            .execute(tx.conn())
            .await?;
        }
        complete_if_done(tx.conn(), scope.org_id(), id, OffsetDateTime::now_utc()).await?;
        let campaign = campaign_row(tx.conn(), scope.org_id(), id).await?;
        tx.commit(
            AuditEvent::new("agent_update.campaign.create")
                .target("agent_update_campaign", id)
                .details(json!({
                    "name": campaign.name,
                    "version": campaign.version,
                    "machines": campaign.counts.total(),
                    "batch_size": batch_size,
                    "failure_threshold_percent": threshold,
                    "rollback_after_secs": rollback_after,
                    "deadline_hours": deadline_hours,
                })),
        )
        .await?;
        Ok(campaign)
    }

    pub async fn get_agent_update_campaign(
        &self,
        scope: &OrgScope,
        id: UpdateCampaignId,
    ) -> Result<Campaign> {
        let mut conn = self.pool().acquire().await?;
        campaign_row(&mut conn, scope.org_id(), id).await
    }

    /// Campagnes de l'organisation, les plus récentes d'abord.
    pub async fn list_agent_update_campaigns(
        &self,
        scope: &OrgScope,
        page: PageRequest,
    ) -> Result<Page<Campaign>> {
        let rows: Vec<CampaignRow> = sqlx::query_as(&format!(
            "{CAMPAIGN_SELECT} WHERE c.organization_id = $1 {CAMPAIGN_GROUP_BY} \
             ORDER BY c.created_at DESC, c.id LIMIT $2 OFFSET $3"
        ))
        .bind(scope.org_id().as_str())
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .fetch_all(self.pool())
        .await?;
        let campaigns = rows
            .into_iter()
            .map(Campaign::try_from)
            .collect::<Result<Vec<_>>>()?;
        Ok(page.into_page(campaigns))
    }

    /// Machines d'une campagne, par nom.
    pub async fn list_agent_update_targets(
        &self,
        scope: &OrgScope,
        id: UpdateCampaignId,
    ) -> Result<Vec<CampaignTarget>> {
        let org = scope.org_id().as_str();
        let known: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM rmm.agent_update_campaigns WHERE organization_id = $1 AND id = $2",
        )
        .bind(org)
        .bind(id.0)
        .fetch_optional(self.pool())
        .await?;
        if known.is_none() {
            return Err(Error::NotFound);
        }
        let rows: Vec<TargetRow> = sqlx::query_as(
            // Jointure à gauche, sur l'organisation de la cible : la cible d'une machine transférée
            // depuis reste à la campagne (historique, ADR 0004), sans rien de ce qu'est devenue la
            // machine dans sa nouvelle organisation.
            "SELECT t.machine_id, coalesce(m.hostname, '') AS hostname, \
             coalesce(m.deleted_at IS NOT NULL, false) AS machine_deleted, \
             m.os_family, m.arch, t.from_version, \
             coalesce(m.agent_version, '') AS current_version, t.release_id, t.status, t.reason, \
             t.dispatched_at, t.updated_at, t.finished_at \
             FROM rmm.agent_update_targets t \
             LEFT JOIN rmm.machines m ON m.organization_id = t.organization_id \
               AND m.id = t.machine_id \
             WHERE t.organization_id = $1 AND t.campaign_id = $2 \
             ORDER BY lower(m.hostname), t.machine_id",
        )
        .bind(org)
        .bind(id.0)
        .fetch_all(self.pool())
        .await?;
        rows.into_iter().map(CampaignTarget::try_from).collect()
    }

    /// Annule une campagne en cours : les machines en attente sont closes `cancelled` ; celles dont
    /// la mise à jour est en vol vont à leur terme (l'agent ne sait pas l'interrompre sans risque).
    pub async fn cancel_agent_update_campaign(
        &self,
        scope: &OrgScope,
        id: UpdateCampaignId,
    ) -> Result<Campaign> {
        let org = scope.org_id().as_str();
        let mut tx = self.begin_write(scope).await?;
        let status: Option<String> = sqlx::query_scalar(
            "SELECT status FROM rmm.agent_update_campaigns \
             WHERE organization_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(org)
        .bind(id.0)
        .fetch_optional(tx.conn())
        .await?;
        let status = CampaignStatus::parse(&status.ok_or(Error::NotFound)?)?;
        if status != CampaignStatus::Running {
            return Err(Error::Conflict("la campagne n'est plus en cours"));
        }
        sqlx::query(
            "UPDATE rmm.agent_update_campaigns SET status = 'cancelled', finished_at = now() \
             WHERE organization_id = $1 AND id = $2",
        )
        .bind(org)
        .bind(id.0)
        .execute(tx.conn())
        .await?;
        sqlx::query(
            "UPDATE rmm.agent_update_targets SET status = 'cancelled', \
             reason = 'campagne annulée', finished_at = now(), updated_at = now() \
             WHERE organization_id = $1 AND campaign_id = $2 AND status = 'pending'",
        )
        .bind(org)
        .bind(id.0)
        .execute(tx.conn())
        .await?;
        let campaign = campaign_row(tx.conn(), scope.org_id(), id).await?;
        tx.commit(
            AuditEvent::new("agent_update.campaign.cancel")
                .target("agent_update_campaign", id)
                .details(json!({ "version": campaign.version })),
        )
        .await?;
        Ok(campaign)
    }

    // ------------------------------------------------------------------------------------------
    // Planificateur (portée système de chaque organisation)

    /// Campagnes en cours, toutes organisations (le planificateur prend ensuite la portée système
    /// de chacune).
    pub async fn scheduler_running_campaigns(&self) -> Result<Vec<SchedulerCampaign>> {
        let rows: Vec<(String, Uuid, String, i32, i32)> = sqlx::query_as(
            "SELECT organization_id, id, version, batch_size, rollback_after_secs \
             FROM rmm.agent_update_campaigns WHERE status = 'running' ORDER BY created_at, id",
        )
        .fetch_all(self.pool())
        .await?;
        rows.into_iter()
            .map(|(org, id, version, batch_size, rollback)| {
                Ok(SchedulerCampaign {
                    org: OrgId::new(org)?,
                    id: UpdateCampaignId(id),
                    version,
                    batch_size: positive(batch_size),
                    rollback_after_secs: positive(rollback),
                })
            })
            .collect()
    }

    /// Clôt les machines en vol dont l'issue est connue ou perdue : reconnectée avec la version
    /// cible → `succeeded` ; envoyée avant `lost_before` sans issue → `failed`. Rend le nombre de
    /// machines closes.
    ///
    /// `machines.agent_version` est la version **installée** : la passerelle ne l'écrit pas pour
    /// un candidat en période d'essai (`AgentInfo::on_probation`, ADR 0007). Le succès n'est donc
    /// constaté qu'à la connexion de l'agent relancé par le gestionnaire de services après la
    /// bascule, celle qui confirme la mise à jour côté agent. Un candidat antérieur à ce champ
    /// n'est pas distingué : son essai suffit encore au succès, qu'un retour arrière rapporté
    /// ensuite défait (voir [`Self::record_agent_update_status`]).
    pub async fn close_campaign_targets(
        &self,
        scope: &OrgScope,
        id: UpdateCampaignId,
        now: OffsetDateTime,
        lost_before: OffsetDateTime,
    ) -> Result<u64> {
        let org = scope.org_id().as_str();
        let mut tx = self.pool().begin().await?;
        let succeeded = sqlx::query(
            "UPDATE rmm.agent_update_targets t SET status = 'succeeded', reason = NULL, \
             finished_at = $3, updated_at = $3, download_token_hash = NULL, \
             download_token_expires_at = NULL \
             FROM rmm.machines m, rmm.agent_update_campaigns c \
             WHERE t.organization_id = $1 AND t.campaign_id = $2 \
             AND t.status IN ('sent', 'downloading', 'verified', 'awaiting_user') \
             AND m.organization_id = t.organization_id AND m.id = t.machine_id \
             AND c.organization_id = t.organization_id AND c.id = t.campaign_id \
             AND m.agent_version = c.version",
        )
        .bind(org)
        .bind(id.0)
        .bind(now)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        let lost = sqlx::query(
            "UPDATE rmm.agent_update_targets SET status = 'failed', \
             reason = 'aucun résultat de l''agent dans le délai', finished_at = $3, \
             updated_at = $3, download_token_hash = NULL, download_token_expires_at = NULL \
             WHERE organization_id = $1 AND campaign_id = $2 \
             AND status IN ('sent', 'downloading', 'verified', 'awaiting_user') \
             AND dispatched_at < $4",
        )
        .bind(org)
        .bind(id.0)
        .bind(now)
        .bind(lost_before)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        tx.commit().await?;
        Ok(succeeded + lost)
    }

    /// Fait **expirer** la campagne si son échéance est passée (`now >= deadline_at`) : ses
    /// machines non terminées, en attente ou en vol, sont closes `cancelled` (jeton effacé) et la
    /// campagne passe `expired`. Sinon, l'arrête si le seuil d'échecs est dépassé
    /// ([`exceeds_threshold`]), ou la clôt si tout est terminé. Rend la campagne à jour.
    pub async fn evaluate_campaign(
        &self,
        scope: &OrgScope,
        id: UpdateCampaignId,
        now: OffsetDateTime,
    ) -> Result<Campaign> {
        let mut tx = self.pool().begin().await?;
        sqlx::query(
            "SELECT 1 FROM rmm.agent_update_campaigns \
             WHERE organization_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .execute(&mut *tx)
        .await?;
        let campaign = campaign_row(&mut tx, scope.org_id(), id).await?;
        if campaign.status != CampaignStatus::Running {
            tx.commit().await?;
            return Ok(campaign);
        }
        if now >= campaign.deadline_at {
            let closed = sqlx::query(
                "UPDATE rmm.agent_update_targets SET status = 'cancelled', \
                 reason = 'échéance de la campagne atteinte', finished_at = $3, updated_at = $3, \
                 download_token_hash = NULL, download_token_expires_at = NULL \
                 WHERE organization_id = $1 AND campaign_id = $2 \
                 AND status IN ('pending', 'sent', 'downloading', 'verified', 'awaiting_user')",
            )
            .bind(scope.org_id().as_str())
            .bind(id.0)
            .bind(now)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            let reason = format!("échéance atteinte : {closed} machine(s) non terminée(s) closes");
            sqlx::query(
                "UPDATE rmm.agent_update_campaigns SET status = 'expired', stop_reason = $3, \
                 finished_at = $4 WHERE organization_id = $1 AND id = $2",
            )
            .bind(scope.org_id().as_str())
            .bind(id.0)
            .bind(&reason)
            .bind(now)
            .execute(&mut *tx)
            .await?;
            crate::audit::insert(
                &mut tx,
                scope,
                &AuditEvent::new("agent_update.campaign.expire")
                    .target("agent_update_campaign", id)
                    .details(json!({
                        "version": campaign.version,
                        "deadline_at": campaign.deadline_at.unix_timestamp(),
                        "cancelled_targets": closed,
                    })),
            )
            .await?;
        } else if exceeds_threshold(
            &campaign.counts,
            campaign.batch_size,
            campaign.failure_threshold_percent,
        ) {
            stop_over_threshold(&mut tx, scope, &campaign, now, false).await?;
        } else {
            complete_if_done(&mut tx, scope.org_id(), id, now).await?;
        }
        let campaign = campaign_row(&mut tx, scope.org_id(), id).await?;
        tx.commit().await?;
        Ok(campaign)
    }

    /// Machines en attente d'une campagne, avec leur identité d'agent.
    pub async fn campaign_candidates(
        &self,
        scope: &OrgScope,
        id: UpdateCampaignId,
    ) -> Result<Vec<UpdateCandidate>> {
        let rows: Vec<(Uuid, Vec<u8>, Option<OffsetDateTime>)> = sqlx::query_as(
            "SELECT t.machine_id, m.public_key, m.disabled_at \
             FROM rmm.agent_update_targets t \
             JOIN rmm.machines m ON m.organization_id = t.organization_id AND m.id = t.machine_id \
             AND m.deleted_at IS NULL \
             WHERE t.organization_id = $1 AND t.campaign_id = $2 AND t.status = 'pending' \
             ORDER BY t.machine_id LIMIT $3",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(i64::try_from(MAX_MACHINES_PER_DEPLOYMENT).unwrap_or(i64::MAX))
        .fetch_all(self.pool())
        .await?;
        rows.into_iter()
            .map(|(machine, key, disabled_at)| {
                let key: [u8; 32] = key
                    .as_slice()
                    .try_into()
                    .map_err(|_| unexpected("machines.public_key", "longueur ≠ 32"))?;
                Ok(UpdateCandidate {
                    machine_id: MachineId(machine),
                    agent_id: AgentId::from_public_key(&key),
                    disabled: disabled_at.is_some(),
                })
            })
            .collect()
    }

    /// Réserve des machines en attente, dans l'ordre donné, sans dépasser la taille de lot (moins
    /// les machines déjà en vol). Chaque machine réservée passe `sent` avec son jeton de
    /// téléchargement (haché) valable jusqu'à `token_expires_at`. La campagne est verrouillée le
    /// temps de la réservation : deux planificateurs ne réservent jamais la même machine.
    pub async fn claim_update_targets(
        &self,
        scope: &OrgScope,
        id: UpdateCampaignId,
        claims: &[(MachineId, [u8; 32])],
        now: OffsetDateTime,
        token_expires_at: OffsetDateTime,
    ) -> Result<Vec<UpdateDispatch>> {
        let org = scope.org_id().as_str();
        let mut tx = self.pool().begin().await?;
        let row: Option<(String, i32)> = sqlx::query_as(
            "SELECT status, batch_size FROM rmm.agent_update_campaigns \
             WHERE organization_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(org)
        .bind(id.0)
        .fetch_optional(&mut *tx)
        .await?;
        let (status, batch_size) = row.ok_or(Error::NotFound)?;
        if CampaignStatus::parse(&status)? != CampaignStatus::Running {
            return Ok(Vec::new());
        }
        let in_flight: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM rmm.agent_update_targets WHERE organization_id = $1 \
             AND campaign_id = $2 \
             AND status IN ('sent', 'downloading', 'verified', 'awaiting_user')",
        )
        .bind(org)
        .bind(id.0)
        .fetch_one(&mut *tx)
        .await?;
        let free =
            usize::try_from(i64::from(batch_size).saturating_sub(in_flight).max(0)).unwrap_or(0);
        let mut claimed = Vec::new();
        for (machine, token_hash) in claims {
            if claimed.len() >= free {
                break;
            }
            let row: Option<(Vec<u8>, i64, Option<String>)> = sqlx::query_as(
                "UPDATE rmm.agent_update_targets t SET status = 'sent', reason = NULL, \
                 dispatched_at = $4, updated_at = $4, download_token_hash = $5, \
                 download_token_expires_at = $6 \
                 FROM rmm.agent_releases r \
                 WHERE t.organization_id = $1 AND t.campaign_id = $2 AND t.machine_id = $3 \
                 AND t.status = 'pending' AND r.id = t.release_id AND r.retired_at IS NULL \
                 AND r.kind = 'binary' \
                 AND EXISTS (SELECT 1 FROM rmm.machines m WHERE m.organization_id = $1 \
                   AND m.id = $3 AND m.deleted_at IS NULL) \
                 RETURNING r.sha256, r.size_bytes, r.update_signature",
            )
            .bind(org)
            .bind(id.0)
            .bind(machine.0)
            .bind(now)
            .bind(token_hash.as_slice())
            .bind(token_expires_at)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some((sha256, size, update_signature)) = row {
                claimed.push(UpdateDispatch {
                    machine_id: *machine,
                    sha256: sha256_from_db("agent_releases.sha256", &sha256)?,
                    size: u64::try_from(size).unwrap_or(0),
                    update_signature,
                });
            }
        }
        tx.commit().await?;
        Ok(claimed)
    }

    /// L'ordre n'a pas pu être remis (agent déconnecté entre la réservation et l'envoi) : la
    /// machine repart en attente.
    pub async fn release_update_target(
        &self,
        scope: &OrgScope,
        id: UpdateCampaignId,
        machine: MachineId,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE rmm.agent_update_targets SET status = 'pending', dispatched_at = NULL, \
             download_token_hash = NULL, download_token_expires_at = NULL \
             WHERE organization_id = $1 AND campaign_id = $2 AND machine_id = $3 \
             AND status = 'sent'",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(machine.0)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    // ------------------------------------------------------------------------------------------
    // Passerelle (portée de l'agent)

    /// Enregistre l'avancement rapporté par l'agent d'une machine, sur **sa dernière tentative**
    /// pour cette version : la cible dont l'ordre est parti le plus récemment (voir
    /// [`Self::update_target_from_agent`]). Un `RolledBack` l'emporte aussi sur un succès déjà
    /// constaté de cette tentative (bascule défaite après coup) ou sur une absence de résultat.
    /// Si la campagne était déjà close (`completed`) et que cet échec lui fait dépasser son seuil,
    /// elle passe `stopped` : un succès constaté à tort ne contourne pas l'arrêt automatique.
    /// Rend `true` si une cible a changé.
    pub async fn record_agent_update_status(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        update: &UpdateStatus,
        now: OffsetDateTime,
    ) -> Result<bool> {
        let (status, reason, terminal, from) = match &update.state {
            UpdateState::Downloading => ("downloading", None, false, "('sent')"),
            UpdateState::Verified => ("verified", None, false, "('sent', 'downloading')"),
            // Android : le paquet est vérifié, l'utilisateur doit confirmer l'installation. La
            // cible reste en vol : la reconnexion avec la version cible la conclut, l'absence de
            // résultat dans le délai la fait échouer, comme pour les autres systèmes.
            UpdateState::AwaitingUser => (
                "awaiting_user",
                None,
                false,
                "('sent', 'downloading', 'verified')",
            ),
            UpdateState::Rejected { reason } => (
                "rejected",
                Some(clip_reason(reason)),
                true,
                // `succeeded` : un candidat antérieur à `AgentInfo::on_probation` s'est connecté
                // pendant l'essai (sa version a été tenue pour installée), puis la bascule a
                // échoué ; l'ancien binaire est resté. Un candidat qui annonce son essai ne
                // clôt plus la cible : elle est encore en vol.
                "('sent', 'downloading', 'verified', 'awaiting_user', 'failed', 'succeeded')",
            ),
            UpdateState::RolledBack { reason, .. } => (
                "rolled_back",
                Some(clip_reason(reason.as_deref().unwrap_or(
                    "le nouvel agent ne s'est pas connecté : ancien binaire remis",
                ))),
                true,
                "('sent', 'downloading', 'verified', 'awaiting_user', 'failed', 'succeeded')",
            ),
        };
        self.update_target_from_agent(
            scope,
            machine,
            &update.version,
            status,
            reason,
            terminal,
            from,
            now,
        )
        .await
    }

    /// Enregistre une erreur de l'agent corrélée à une mise à jour : `Unsupported` (agent sans
    /// auto-mise à jour) → `unsupported` ; `Busy` (une mise à jour est déjà en cours sur le poste)
    /// → ignorée, l'issue de celle-ci suivra ; autre → `failed`.
    pub async fn record_agent_update_error(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        version: &str,
        error: &AgentError,
        now: OffsetDateTime,
    ) -> Result<bool> {
        let status = match error.code {
            AgentErrorCode::Busy => return Ok(false),
            AgentErrorCode::Unsupported => "unsupported",
            AgentErrorCode::InvalidRequest
            | AgentErrorCode::NotFound
            | AgentErrorCode::AccessDenied
            | AgentErrorCode::Internal => "failed",
        };
        self.update_target_from_agent(
            scope,
            machine,
            version,
            status,
            Some(clip_reason(&error.message)),
            true,
            "('sent', 'downloading', 'verified', 'awaiting_user')",
            now,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn update_target_from_agent(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        version: &str,
        status: &str,
        reason: Option<String>,
        terminal: bool,
        from: &str,
        now: OffsetDateTime,
    ) -> Result<bool> {
        // Seule la cible de la tentative la plus récente vers cette version (ordre envoyé le plus
        // récemment) peut changer : l'historique d'une campagne passée vers la même version
        // (succès avant une rétrogradation, par exemple) n'est jamais réécrit. Une tentative close
        // entre-temps (annulée, expirée) ne cède pas la place à une plus ancienne.
        //
        // La campagne est verrouillée **avant** la cible (ordre des verrous du module
        // [`crate::repo`]) : pas d'interblocage avec le planificateur ni le retrait de la machine,
        // et l'évaluation de la campagne ne croise pas cet échec à moitié écrit.
        let org = scope.org_id().as_str();
        let mut tx = self.pool().begin().await?;
        let campaign: Option<(Uuid, String)> = sqlx::query_as(
            "SELECT c.id, c.status FROM rmm.agent_update_campaigns c \
             WHERE c.organization_id = $1 AND c.id = (SELECT l.campaign_id \
               FROM rmm.agent_update_targets l \
               JOIN rmm.agent_update_campaigns v \
                 ON v.organization_id = l.organization_id AND v.id = l.campaign_id \
               WHERE l.organization_id = $1 AND l.machine_id = $2 AND v.version = $3 \
               AND l.dispatched_at IS NOT NULL \
               ORDER BY l.dispatched_at DESC, l.campaign_id DESC LIMIT 1) \
             FOR UPDATE",
        )
        .bind(org)
        .bind(machine.0)
        .bind(version)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((campaign_id, campaign_status)) = campaign else {
            tx.commit().await?;
            return Ok(false);
        };
        // `from` est une liste fixe de ce module, jamais une donnée reçue.
        let changed = sqlx::query(&format!(
            "UPDATE rmm.agent_update_targets t SET status = $4, \
             reason = COALESCE($5, t.reason), updated_at = $6, \
             finished_at = CASE WHEN $7 THEN $6 ELSE t.finished_at END, \
             download_token_hash = CASE WHEN $7 THEN NULL ELSE t.download_token_hash END, \
             download_token_expires_at = \
               CASE WHEN $7 THEN NULL ELSE t.download_token_expires_at END \
             WHERE t.organization_id = $1 AND t.machine_id = $2 AND t.status IN {from} \
             AND t.campaign_id = $3"
        ))
        .bind(org)
        .bind(machine.0)
        .bind(campaign_id)
        .bind(status)
        .bind(reason)
        .bind(now)
        .bind(terminal)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        // Échec arrivé après la clôture de la campagne (un succès constaté défait après coup) :
        // le seuil d'arrêt joue comme si l'échec était arrivé à temps. Une campagne close n'a plus
        // de machine en attente : l'arrêt ne change que son état et sa cause, journalisés.
        if changed > 0
            && matches!(status, "rejected" | "rolled_back" | "failed")
            && CampaignStatus::parse(&campaign_status)? == CampaignStatus::Completed
        {
            let id = UpdateCampaignId(campaign_id);
            let campaign = campaign_row(&mut tx, scope.org_id(), id).await?;
            if exceeds_threshold(
                &campaign.counts,
                campaign.batch_size,
                campaign.failure_threshold_percent,
            ) {
                stop_over_threshold(&mut tx, scope, &campaign, now, true).await?;
            }
        }
        tx.commit().await?;
        Ok(changed > 0)
    }

    // ------------------------------------------------------------------------------------------
    // Dépôt des binaires (écouteur agents)

    /// Fichier à servir pour `(campagne, machine, jeton)` : le jeton (haché) doit être celui de la
    /// cible, encore valable, la mise à jour en vol et la version **non retirée** (un retrait
    /// d'urgence coupe aussi les téléchargements déjà autorisés). La machine doit être active : une
    /// machine désactivée ou retirée ne télécharge plus, même avec un jeton encore valable (#18).
    pub async fn release_grant(
        &self,
        campaign: UpdateCampaignId,
        machine: MachineId,
        token_hash: &[u8; 32],
        now: OffsetDateTime,
    ) -> Result<ReleaseGrant> {
        let row: Option<(String, Vec<u8>, i64, String)> = sqlx::query_as(
            "SELECT t.organization_id, r.sha256, r.size_bytes, r.file_name \
             FROM rmm.agent_update_targets t \
             JOIN rmm.agent_releases r ON r.id = t.release_id \
             JOIN rmm.machines m ON m.organization_id = t.organization_id \
               AND m.id = t.machine_id AND m.disabled_at IS NULL AND m.deleted_at IS NULL \
             WHERE t.download_token_hash = $3 AND t.campaign_id = $1 AND t.machine_id = $2 \
             AND t.status IN ('sent', 'downloading', 'verified', 'awaiting_user') \
             AND t.download_token_expires_at > $4 AND r.retired_at IS NULL \
             AND r.kind = 'binary'",
        )
        .bind(campaign.0)
        .bind(machine.0)
        .bind(token_hash.as_slice())
        .bind(now)
        .fetch_optional(self.pool())
        .await?;
        let (org, sha256, size, file_name) = row.ok_or(Error::NotFound)?;
        Ok(ReleaseGrant {
            org: OrgId::new(org)?,
            sha256: sha256_from_db("agent_releases.sha256", &sha256)?,
            size: u64::try_from(size).unwrap_or(0),
            file_name,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(succeeded: u32, failed: u32, pending: u32) -> CampaignCounts {
        CampaignCounts {
            succeeded,
            rolled_back: failed,
            pending,
            ..CampaignCounts::default()
        }
    }

    #[test]
    fn la_campagne_s_arrete_quand_les_echecs_d_un_lot_depassent_le_seuil() {
        // Lot de 10, seuil 20 % : deux échecs sur le premier lot ne suffisent pas, trois oui.
        assert!(!exceeds_threshold(&counts(0, 2, 98), 10, 20));
        assert!(exceeds_threshold(&counts(0, 3, 97), 10, 20));
        // Un échec isolé dans un grand parc déjà avancé ne l'arrête pas.
        assert!(!exceeds_threshold(&counts(90, 1, 9), 10, 20));
        // Une seule machine : son échec dépasse tout seuil inférieur à 100 %.
        assert!(exceeds_threshold(&counts(0, 1, 0), 10, 20));
        // Seuil 0 % : le premier échec arrête la campagne ; 100 % : jamais.
        assert!(exceeds_threshold(&counts(5, 1, 50), 10, 0));
        assert!(!exceeds_threshold(&counts(0, 10, 0), 10, 100));
        assert!(!exceeds_threshold(&CampaignCounts::default(), 10, 20));
    }

    #[test]
    fn les_machines_hors_champ_ne_comptent_pas_comme_echecs() {
        let counts = CampaignCounts {
            unsupported: 5,
            skipped: 5,
            cancelled: 5,
            succeeded: 1,
            ..CampaignCounts::default()
        };
        assert_eq!(counts.failures(), 0);
        assert_eq!(counts.attempted(), 1);
        assert_eq!(counts.total(), 16);
        assert!(!exceeds_threshold(&counts, 10, 0));
    }

    #[test]
    fn une_version_est_celle_que_l_agent_accepte() {
        assert_eq!(check_version(" 0.3.0 ").ok().as_deref(), Some("0.3.0"));
        for good in ["1.0.0-rc.1", "1.0.0+b5", "2026_11"] {
            assert!(check_version(good).is_ok(), "{good}");
        }
        for bad in ["", ".0.3", "-1", "0.3/x", "0.3 0", &"9".repeat(65)] {
            assert!(check_version(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn chaque_etat_de_cible_se_relit() {
        for status in UpdateTargetStatus::ALL {
            assert_eq!(
                UpdateTargetStatus::parse(status.as_str()).ok(),
                Some(status)
            );
        }
        assert!(UpdateTargetStatus::parse("inconnu").is_err());
        assert!(UpdateTargetStatus::Verified.is_in_flight());
        assert!(UpdateTargetStatus::AwaitingUser.is_in_flight());
        assert!(!UpdateTargetStatus::Succeeded.is_in_flight());
        for status in ["running", "stopped", "completed", "cancelled", "expired"] {
            assert_eq!(
                CampaignStatus::parse(status)
                    .map(CampaignStatus::as_str)
                    .ok(),
                Some(status)
            );
        }
    }

    #[test]
    fn une_cause_est_bornee_et_sans_controle() {
        assert_eq!(clip_reason("a\nb"), "ab");
        assert_eq!(
            clip_reason(&"x".repeat(2000)).chars().count(),
            MAX_REASON_LEN
        );
    }
}
