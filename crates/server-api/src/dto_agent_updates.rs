//! Formes échangées avec la console pour l'auto-mise à jour des agents (mécanisme 7) : versions
//! publiées (catalogue de l'instance), campagnes et état par machine.

use rmm_server_core::repo::agent_updates::{
    AgentRelease, Campaign, CampaignCounts, CampaignStatus, CampaignTarget, ReleaseKind,
    UpdateTargetStatus,
};
use rmm_server_core::store::sha256_hex;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::dto::{ArchDto, OsFamilyDto};

/// Type de fichier d'une version publiée (ADR 0015).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseKindDto {
    /// Binaire nu (`rmm-agent.exe`, `rmm-agent`) : auto-mise à jour, et installeur sous Windows et
    /// macOS.
    #[default]
    Binary,
    /// Paquet Debian/Ubuntu (Linux) : installeur seulement.
    Deb,
    /// Paquet Rocky/AlmaLinux/Fedora (Linux) : installeur seulement.
    Rpm,
}

impl From<ReleaseKind> for ReleaseKindDto {
    fn from(kind: ReleaseKind) -> Self {
        match kind {
            ReleaseKind::Binary => Self::Binary,
            ReleaseKind::Deb => Self::Deb,
            ReleaseKind::Rpm => Self::Rpm,
        }
    }
}

impl From<ReleaseKindDto> for ReleaseKind {
    fn from(kind: ReleaseKindDto) -> Self {
        match kind {
            ReleaseKindDto::Binary => Self::Binary,
            ReleaseKindDto::Deb => Self::Deb,
            ReleaseKindDto::Rpm => Self::Rpm,
        }
    }
}

/// Version d'agent publiée pour un système, une architecture et un type de fichier.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AgentReleaseDto {
    pub id: Uuid,
    pub version: String,
    pub os_family: OsFamilyDto,
    pub arch: ArchDto,
    pub kind: ReleaseKindDto,
    pub file_name: String,
    /// SHA-256 du binaire, calculé par le serveur (hexadécimal) : l'agent le vérifie avant toute
    /// bascule.
    pub sha256: String,
    pub size_bytes: u64,
    pub notes: String,
    /// Signature transmise aux agents avec l'ordre de mise à jour (ADR 0044).
    pub update_signature: Option<String>,
    // L'auteur de la publication (administrateur de l'instance) n'est pas exposé : le catalogue
    // est lu par toutes les organisations. Il est dans le journal d'audit.
    #[serde(with = "time::serde::rfc3339")]
    pub published_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub retired_at: Option<OffsetDateTime>,
}

impl From<AgentRelease> for AgentReleaseDto {
    fn from(r: AgentRelease) -> Self {
        Self {
            id: r.id.0,
            version: r.version,
            os_family: r.os_family.into(),
            arch: r.arch.into(),
            kind: r.kind.into(),
            file_name: r.file_name,
            sha256: sha256_hex(&r.sha256),
            size_bytes: r.size,
            notes: r.notes,
            update_signature: r.update_signature,
            published_at: r.published_at,
            retired_at: r.retired_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AgentReleaseListDto {
    pub items: Vec<AgentReleaseDto>,
}

/// Filtre de la liste des versions.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AgentReleaseListQuery {
    /// Inclure les versions retirées.
    #[serde(default)]
    pub include_retired: bool,
}

/// Paramètres de la publication d'une version (le binaire est le corps de la requête).
#[derive(Debug, Clone, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PublishAgentReleaseQuery {
    pub version: String,
    pub os_family: OsFamilyDto,
    pub arch: ArchDto,
    /// Type de fichier : `binary` par défaut ; `deb` et `rpm` pour Linux seulement.
    #[serde(default)]
    pub kind: ReleaseKindDto,
    /// Nom d'origine du fichier (`rmm-agent.exe`, `rmm-agent`, `rmm-agent_<version>-1_amd64.deb`).
    pub file_name: String,
    /// Notes de version (2000 caractères au plus).
    #[serde(default)]
    pub notes: String,
    /// Signature de la mise à jour (`v1:…`, ADR 0044) : binaires Windows, Linux et macOS seulement.
    pub signature: Option<String>,
}

/// Corps de la publication : le binaire, en flux (`application/octet-stream`).
#[derive(Debug, Clone, ToSchema)]
#[schema(value_type = String, format = Binary)]
pub struct AgentReleaseFileBody(pub Vec<u8>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CampaignStatusDto {
    Running,
    /// Arrêtée automatiquement : seuil d'échecs dépassé (`stop_reason`).
    Stopped,
    Completed,
    Cancelled,
    /// Échéance atteinte : les machines non terminées ont été closes (`stop_reason`).
    Expired,
}

impl From<CampaignStatus> for CampaignStatusDto {
    fn from(status: CampaignStatus) -> Self {
        match status {
            CampaignStatus::Running => Self::Running,
            CampaignStatus::Stopped => Self::Stopped,
            CampaignStatus::Completed => Self::Completed,
            CampaignStatus::Cancelled => Self::Cancelled,
            CampaignStatus::Expired => Self::Expired,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum UpdateTargetStatusDto {
    Pending,
    Sent,
    Downloading,
    Verified,
    /// Paquet vérifié, installation demandée à l'utilisateur du téléphone (Android).
    AwaitingUser,
    Succeeded,
    /// Binaire refusé par l'agent (taille, empreinte) : ancien agent intact.
    Rejected,
    /// Le nouvel agent ne s'est pas connecté à temps : ancien binaire remis.
    RolledBack,
    /// Aucun binaire publié pour ce système, ou agent sans auto-mise à jour.
    Unsupported,
    /// Erreur de l'agent, ou aucun résultat dans le délai.
    Failed,
    /// Déjà à la version cible.
    Skipped,
    Cancelled,
}

impl From<UpdateTargetStatus> for UpdateTargetStatusDto {
    fn from(status: UpdateTargetStatus) -> Self {
        match status {
            UpdateTargetStatus::Pending => Self::Pending,
            UpdateTargetStatus::Sent => Self::Sent,
            UpdateTargetStatus::Downloading => Self::Downloading,
            UpdateTargetStatus::Verified => Self::Verified,
            UpdateTargetStatus::AwaitingUser => Self::AwaitingUser,
            UpdateTargetStatus::Succeeded => Self::Succeeded,
            UpdateTargetStatus::Rejected => Self::Rejected,
            UpdateTargetStatus::RolledBack => Self::RolledBack,
            UpdateTargetStatus::Unsupported => Self::Unsupported,
            UpdateTargetStatus::Failed => Self::Failed,
            UpdateTargetStatus::Skipped => Self::Skipped,
            UpdateTargetStatus::Cancelled => Self::Cancelled,
        }
    }
}

/// Décompte des machines d'une campagne.
#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
pub struct CampaignCountsDto {
    pub pending: u32,
    /// Ordre envoyé, téléchargement ou période d'essai en cours.
    pub in_flight: u32,
    pub succeeded: u32,
    pub rejected: u32,
    pub rolled_back: u32,
    pub unsupported: u32,
    pub failed: u32,
    pub skipped: u32,
    pub cancelled: u32,
    pub total: u32,
}

impl From<CampaignCounts> for CampaignCountsDto {
    fn from(c: CampaignCounts) -> Self {
        Self {
            pending: c.pending,
            in_flight: c.in_flight,
            succeeded: c.succeeded,
            rejected: c.rejected,
            rolled_back: c.rolled_back,
            unsupported: c.unsupported,
            failed: c.failed,
            skipped: c.skipped,
            cancelled: c.cancelled,
            total: c.total(),
        }
    }
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CampaignDto {
    pub id: Uuid,
    pub name: String,
    /// Version cible.
    pub version: String,
    pub target_group_id: Option<Uuid>,
    /// Machines mises à jour en même temps, au plus.
    pub batch_size: u32,
    /// Seuil d'échecs (%) au-delà duquel la campagne s'arrête.
    pub failure_threshold_percent: u32,
    /// Délai accordé au nouvel agent pour se connecter avant le retour arrière.
    pub rollback_after_secs: u32,
    pub status: CampaignStatusDto,
    /// Cause d'un arrêt (seuil d'échecs) ou d'une expiration (échéance atteinte).
    pub stop_reason: Option<String>,
    pub created_by: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// Échéance : au-delà, les machines non terminées sont closes et la campagne expire.
    #[serde(with = "time::serde::rfc3339")]
    pub deadline_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
    pub counts: CampaignCountsDto,
}

impl From<Campaign> for CampaignDto {
    fn from(c: Campaign) -> Self {
        Self {
            id: c.id.0,
            name: c.name,
            version: c.version,
            target_group_id: c.target_group_id.map(|g| g.0),
            batch_size: c.batch_size,
            failure_threshold_percent: c.failure_threshold_percent,
            rollback_after_secs: c.rollback_after_secs,
            status: c.status.into(),
            stop_reason: c.stop_reason,
            created_by: c.created_by,
            created_at: c.created_at,
            deadline_at: c.deadline_at,
            finished_at: c.finished_at,
            counts: c.counts.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CampaignPageDto {
    pub items: Vec<CampaignDto>,
    /// Décalage de la page suivante, absent sur la dernière page.
    pub next_offset: Option<u64>,
}

/// Machine d'une campagne.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CampaignTargetDto {
    pub machine_id: Uuid,
    pub hostname: String,
    /// La machine a été retirée du parc : la ligne reste son historique, sous son nom d'hôte.
    pub machine_deleted: bool,
    pub os_family: Option<OsFamilyDto>,
    pub arch: Option<ArchDto>,
    /// Version de l'agent à la création de la campagne.
    pub from_version: Option<String>,
    /// Version annoncée par l'agent à sa dernière connexion.
    pub current_version: String,
    pub release_id: Option<Uuid>,
    pub status: UpdateTargetStatusDto,
    /// Cause d'un refus, d'un retour arrière ou d'un échec, telle que rapportée.
    pub reason: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub dispatched_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub updated_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
}

impl From<CampaignTarget> for CampaignTargetDto {
    fn from(t: CampaignTarget) -> Self {
        Self {
            machine_id: t.machine_id.0,
            hostname: t.hostname,
            machine_deleted: t.machine_deleted,
            os_family: t.os_family.map(Into::into),
            arch: t.arch.map(Into::into),
            from_version: t.from_version,
            current_version: t.current_version,
            release_id: t.release_id.map(|r| r.0),
            status: t.status.into(),
            reason: t.reason,
            dispatched_at: t.dispatched_at,
            updated_at: t.updated_at,
            finished_at: t.finished_at,
        }
    }
}

/// Campagne et ses machines.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CampaignDetailDto {
    pub campaign: CampaignDto,
    pub targets: Vec<CampaignTargetDto>,
}

/// Nouvelle campagne : une version publiée, sur des machines ou un groupe.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewCampaignDto {
    pub name: String,
    /// Version cible (au moins un binaire publié).
    pub version: String,
    pub machine_ids: Option<Vec<Uuid>>,
    pub group_id: Option<Uuid>,
    /// Machines mises à jour en même temps (1 à 1000, 10 par défaut).
    pub batch_size: Option<u32>,
    /// Seuil d'échecs en % (0 à 100, 20 par défaut).
    pub failure_threshold_percent: Option<u32>,
    /// Délai de retour arrière en secondes (30 à 3600, 300 par défaut).
    pub rollback_after_secs: Option<u32>,
    /// Échéance en heures après la création (1 à 2160, soit 90 jours ; 168, soit 7 jours, par
    /// défaut). À l'échéance, les machines non terminées (hors ligne, par exemple) sont closes et la
    /// campagne expire.
    pub deadline_hours: Option<u32>,
}

// ---------------------------------------------------------------- liens APK (lot 13)

/// Demande d'un lien de téléchargement sans compte de l'APK Android.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct NewAgentDownloadLinkDto {
    /// Durée de validité, en secondes (de 1 s à 7 jours ; 24 heures par défaut).
    pub valid_for_secs: Option<u32>,
    /// Téléchargements permis par ce lien (de 1 à 100 ; 10 par défaut). Au-delà, le lien ne sert
    /// plus rien.
    pub max_downloads: Option<u32>,
}

/// Lien créé. Le secret est dans `path` : il n'est rendu **qu'ici**, la base n'en garde que
/// l'empreinte. À ouvrir tel quel depuis le téléphone (même origine que l'API).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AgentDownloadLinkDto {
    pub id: Uuid,
    pub release_id: Uuid,
    /// Chemin absolu du téléchargement (`/api/v1/agent-downloads/rmm_apk_…`), sans compte.
    pub path: String,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
    /// Téléchargements permis par ce lien.
    pub max_downloads: u32,
}
