//! Formes échangées avec la console pour le lot 5 : dépôt de paquets, fenêtres de maintenance,
//! déploiements, correctifs Windows.

use rmm_protocol::package::WindowsUpdate;
use rmm_server_core::repo::deployments::{
    Deployment, DeploymentEvent, DeploymentKind, DeploymentStatus, DeploymentTarget, TargetCounts,
    TargetStatus,
};
use rmm_server_core::repo::maintenance::{MaintenanceWindow, WindowRule};
use rmm_server_core::repo::packages::{Package, PackageKind, PackageVersion};
use rmm_server_core::repo::updates::PendingUpdates;
use rmm_server_core::store::sha256_hex;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::error::ApiError;

/// Page de résultats : `next_offset` est présent s'il reste des éléments.
macro_rules! page_dto {
    ($(#[$meta:meta])* $name:ident, $item:ty) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Serialize, ToSchema)]
        pub struct $name {
            pub items: Vec<$item>,
            /// Décalage de la page suivante, absent sur la dernière page.
            pub next_offset: Option<u64>,
        }

        impl $name {
            pub(crate) fn from_page<T>(page: rmm_server_core::Page<T>) -> Self
            where
                $item: From<T>,
            {
                Self {
                    items: page.items.into_iter().map(<$item>::from).collect(),
                    next_offset: page.next_offset,
                }
            }
        }
    };
}

// ---------------------------------------------------------------- paquets

/// Type d'installation (ADR 0005 : winget, pas de Chocolatey). MSI, EXE et winget vont aux machines
/// Windows, `.deb` et `.rpm` aux machines Linux.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PackageKindDto {
    /// Windows Installer, `msiexec /i … /qn /norestart`.
    Msi,
    /// Installeur exécutable silencieux, avec ses arguments.
    Exe,
    /// Gestionnaire winget, par identifiant exact.
    Winget,
    /// Paquet Debian (`apt-get install`) : Debian, Ubuntu.
    Deb,
    /// Paquet RPM (`dnf install`) : Rocky Linux, AlmaLinux, Fedora.
    Rpm,
}

impl From<PackageKind> for PackageKindDto {
    fn from(kind: PackageKind) -> Self {
        match kind {
            PackageKind::Msi => Self::Msi,
            PackageKind::Exe => Self::Exe,
            PackageKind::Winget => Self::Winget,
            PackageKind::Deb => Self::Deb,
            PackageKind::Rpm => Self::Rpm,
        }
    }
}

impl From<PackageKindDto> for PackageKind {
    fn from(kind: PackageKindDto) -> Self {
        match kind {
            PackageKindDto::Msi => Self::Msi,
            PackageKindDto::Exe => Self::Exe,
            PackageKindDto::Winget => Self::Winget,
            PackageKindDto::Deb => Self::Deb,
            PackageKindDto::Rpm => Self::Rpm,
        }
    }
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PackageDto {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub created_by: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// Présente si le paquet est retiré du dépôt (l'historique des déploiements le cite encore).
    #[serde(with = "time::serde::rfc3339::option")]
    pub retired_at: Option<OffsetDateTime>,
}

impl From<Package> for PackageDto {
    fn from(p: Package) -> Self {
        Self {
            id: p.id.0,
            name: p.name,
            description: p.description,
            created_by: p.created_by,
            created_at: p.created_at,
            retired_at: p.retired_at,
        }
    }
}

page_dto!(PackagePageDto, PackageDto);

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PackageVersionDto {
    pub id: Uuid,
    pub package_id: Uuid,
    pub version: String,
    pub kind: PackageKindDto,
    pub install_args: Vec<String>,
    /// Codes de retour tenus pour un succès (3010 : succès, redémarrage requis).
    pub success_exit_codes: Vec<i32>,
    pub timeout_secs: u32,
    pub winget_id: Option<String>,
    pub winget_version: Option<String>,
    /// Source winget précisée (ex. `msstore`) ; absente : l'agent passe `--source winget`.
    pub winget_source: Option<String>,
    /// Nom d'origine du fichier déposé (MSI, EXE).
    pub file_name: Option<String>,
    /// SHA-256 du fichier, calculé par le serveur (hexadécimal).
    pub sha256: Option<String>,
    pub size_bytes: Option<u64>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub uploaded_at: Option<OffsetDateTime>,
    /// Installable : non retirée, et fichier déposé si son type en demande un.
    pub ready: bool,
    pub created_by: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub retired_at: Option<OffsetDateTime>,
}

impl From<PackageVersion> for PackageVersionDto {
    fn from(v: PackageVersion) -> Self {
        let ready = v.is_ready();
        Self {
            id: v.id.0,
            package_id: v.package_id.0,
            version: v.version,
            kind: v.kind.into(),
            install_args: v.install_args,
            success_exit_codes: v.success_exit_codes,
            timeout_secs: v.timeout_secs,
            winget_id: v.winget_id,
            winget_version: v.winget_version,
            winget_source: v.winget_source,
            file_name: v.file.as_ref().map(|f| f.file_name.clone()),
            sha256: v.file.as_ref().map(|f| sha256_hex(&f.sha256)),
            size_bytes: v.file.as_ref().map(|f| f.size),
            uploaded_at: v.file.as_ref().map(|f| f.uploaded_at),
            ready,
            created_by: v.created_by,
            created_at: v.created_at,
            retired_at: v.retired_at,
        }
    }
}

/// Paquet et ses versions (200 plus récentes).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PackageDetailDto {
    pub package: PackageDto,
    pub versions: Vec<PackageVersionDto>,
}

/// Liste des paquets.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PackageListQuery {
    /// Inclure les paquets retirés (exclus par défaut).
    pub include_retired: Option<bool>,
    pub limit: Option<u32>,
    pub offset: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewPackageDto {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

/// Modification d'un paquet : seuls les champs présents changent.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct PackagePatchDto {
    pub name: Option<String>,
    pub description: Option<String>,
}

/// Nouvelle version. MSI, EXE, `.deb` et `.rpm` : le fichier se dépose ensuite
/// (`PUT /package-versions/{id}/file`).
/// winget : `winget_id` exact (ex. `7zip.7zip`), `winget_version` et `winget_source` facultatives.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewPackageVersionDto {
    pub version: String,
    pub kind: PackageKindDto,
    /// Arguments de l'installeur (EXE silencieux : par exemple `/S`).
    #[serde(default)]
    pub install_args: Vec<String>,
    /// Vide : 0 et 3010.
    #[serde(default)]
    pub success_exit_codes: Vec<i32>,
    /// Délai d'installation en secondes (3600 par défaut).
    pub timeout_secs: Option<u32>,
    pub winget_id: Option<String>,
    pub winget_version: Option<String>,
    /// Source winget (`--source`), ex. `msstore` pour une application du Microsoft Store. Absente
    /// ou vide : `winget`, le dépôt communautaire (ADR 0005).
    pub winget_source: Option<String>,
}

/// Correction d'une version : tous les champs sont remplacés (un champ absent est vidé). Le type ne
/// change pas, ni le fichier déposé. Refusée (`409`) tant qu'un déploiement actif l'utilise.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct PackageVersionUpdateDto {
    pub version: String,
    /// Arguments de l'installeur (EXE silencieux : par exemple `/S`).
    #[serde(default)]
    pub install_args: Vec<String>,
    /// Vide : 0 et 3010.
    #[serde(default)]
    pub success_exit_codes: Vec<i32>,
    /// Délai d'installation en secondes (3600 par défaut).
    pub timeout_secs: Option<u32>,
    pub winget_id: Option<String>,
    pub winget_version: Option<String>,
    pub winget_source: Option<String>,
}

/// Dépôt du fichier d'une version.
#[derive(Debug, Clone, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PackageFileQuery {
    /// Nom d'origine du fichier (sans chemin), ex. `setup.msi`.
    pub file_name: String,
}

/// Contenu brut du fichier (`application/octet-stream`), envoyé en flux.
#[derive(Debug, Clone, ToSchema)]
#[schema(value_type = String, format = Binary)]
pub struct PackageFileBody(pub Vec<u8>);

// ---------------------------------------------------------------- fenêtres de maintenance

/// Jour de la semaine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WeekdayDto {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl WeekdayDto {
    const ALL: [WeekdayDto; 7] = [
        Self::Monday,
        Self::Tuesday,
        Self::Wednesday,
        Self::Thursday,
        Self::Friday,
        Self::Saturday,
        Self::Sunday,
    ];

    fn index(self) -> usize {
        Self::ALL.iter().position(|d| *d == self).unwrap_or(0)
    }
}

fn days_mask(days: &[WeekdayDto]) -> u8 {
    days.iter().fold(0u8, |mask, day| mask | (1 << day.index()))
}

fn days_from_mask(mask: u8) -> Vec<WeekdayDto> {
    WeekdayDto::ALL
        .into_iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
        .map(|(_, day)| day)
        .collect()
}

/// Lit `HH:MM` en minute de la journée.
pub(crate) fn parse_start_time(text: &str) -> Result<u32, ApiError> {
    let invalid = || ApiError::invalid("start_time : heure locale HH:MM attendue (00:00 à 23:59)");
    let (hours, minutes) = text.trim().split_once(':').ok_or_else(invalid)?;
    if hours.len() != 2 || minutes.len() != 2 {
        return Err(invalid());
    }
    let hours: u32 = hours.parse().map_err(|_| invalid())?;
    let minutes: u32 = minutes.parse().map_err(|_| invalid())?;
    if hours > 23 || minutes > 59 {
        return Err(invalid());
    }
    Ok(hours * 60 + minutes)
}

fn format_start_time(minute: u32) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MaintenanceWindowDto {
    pub id: Uuid,
    pub name: String,
    /// Fuseau horaire IANA (`Europe/Paris`) dans lequel s'entendent les heures.
    pub timezone: String,
    pub days: Vec<WeekdayDto>,
    /// Heure locale d'ouverture, `HH:MM`.
    pub start_time: String,
    pub duration_minutes: u32,
    /// Prochaine ouverture (en cours ou à venir), si elle se calcule.
    #[serde(with = "time::serde::rfc3339::option")]
    pub next_opening_at: Option<OffsetDateTime>,
    pub created_by: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl MaintenanceWindowDto {
    pub(crate) fn at(window: MaintenanceWindow, now: OffsetDateTime) -> Self {
        let next = match window.rule.open_at(now) {
            Ok(Some(opening)) => Some(opening.start),
            _ => window
                .rule
                .next_opening_after(now)
                .ok()
                .flatten()
                .map(|o| o.start),
        };
        Self {
            id: window.id.0,
            name: window.name,
            timezone: window.rule.timezone.clone(),
            days: days_from_mask(window.rule.days_mask),
            start_time: format_start_time(window.rule.start_minute),
            duration_minutes: window.rule.duration_minutes,
            next_opening_at: next,
            created_by: window.created_by,
            created_at: window.created_at,
        }
    }
}

impl From<MaintenanceWindow> for MaintenanceWindowDto {
    fn from(window: MaintenanceWindow) -> Self {
        Self::at(window, OffsetDateTime::now_utc())
    }
}

page_dto!(MaintenanceWindowPageDto, MaintenanceWindowDto);

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewMaintenanceWindowDto {
    pub name: String,
    /// Fuseau horaire IANA, obligatoire : « 22 h » n'a de sens que dans un fuseau.
    pub timezone: String,
    pub days: Vec<WeekdayDto>,
    /// Heure locale d'ouverture, `HH:MM`.
    pub start_time: String,
    /// Durée en minutes (1 à 1440) ; la fenêtre peut passer minuit.
    pub duration_minutes: u32,
}

impl NewMaintenanceWindowDto {
    pub(crate) fn rule(&self) -> Result<WindowRule, ApiError> {
        Ok(WindowRule {
            timezone: self.timezone.trim().to_owned(),
            days_mask: days_mask(&self.days),
            start_minute: parse_start_time(&self.start_time)?,
            duration_minutes: self.duration_minutes,
        })
    }
}

/// Modification d'une fenêtre : seuls les champs présents changent.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct MaintenanceWindowPatchDto {
    pub name: Option<String>,
    pub timezone: Option<String>,
    pub days: Option<Vec<WeekdayDto>>,
    pub start_time: Option<String>,
    pub duration_minutes: Option<u32>,
}

impl MaintenanceWindowPatchDto {
    /// Règle modifiée, ou `None` si aucun champ horaire n'est présent.
    pub(crate) fn rule(&self, current: &WindowRule) -> Result<Option<WindowRule>, ApiError> {
        if self.timezone.is_none()
            && self.days.is_none()
            && self.start_time.is_none()
            && self.duration_minutes.is_none()
        {
            return Ok(None);
        }
        Ok(Some(WindowRule {
            timezone: self
                .timezone
                .as_deref()
                .map_or_else(|| current.timezone.clone(), |t| t.trim().to_owned()),
            days_mask: self.days.as_deref().map_or(current.days_mask, days_mask),
            start_minute: self
                .start_time
                .as_deref()
                .map(parse_start_time)
                .transpose()?
                .unwrap_or(current.start_minute),
            duration_minutes: self.duration_minutes.unwrap_or(current.duration_minutes),
        }))
    }
}

// ---------------------------------------------------------------- déploiements

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DeploymentKindDto {
    Package,
    WindowsUpdates,
}

impl From<DeploymentKind> for DeploymentKindDto {
    fn from(kind: DeploymentKind) -> Self {
        match kind {
            DeploymentKind::Package => Self::Package,
            DeploymentKind::WindowsUpdates => Self::WindowsUpdates,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DeploymentStatusDto {
    /// Rien encore servi : début programmé, fenêtre fermée, machines hors ligne.
    Scheduled,
    Running,
    Completed,
    Cancelled,
}

impl From<DeploymentStatus> for DeploymentStatusDto {
    fn from(status: DeploymentStatus) -> Self {
        match status {
            DeploymentStatus::Scheduled => Self::Scheduled,
            DeploymentStatus::Running => Self::Running,
            DeploymentStatus::Completed => Self::Completed,
            DeploymentStatus::Cancelled => Self::Cancelled,
        }
    }
}

/// État d'installation sur une machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TargetStatusDto {
    Pending,
    Running,
    Succeeded,
    SucceededRebootRequired,
    Failed,
    /// Machine non jointe avant l'échéance du déploiement.
    Offline,
    Cancelled,
    /// Machine d'un groupe dont le système ne convient pas au contenu (paquet Windows sur Linux,
    /// `.rpm` sur Debian…) : rien ne lui est envoyé.
    NotApplicable,
}

impl From<TargetStatus> for TargetStatusDto {
    fn from(status: TargetStatus) -> Self {
        match status {
            TargetStatus::Pending => Self::Pending,
            TargetStatus::Running => Self::Running,
            TargetStatus::Succeeded => Self::Succeeded,
            TargetStatus::SucceededRebootRequired => Self::SucceededRebootRequired,
            TargetStatus::Failed => Self::Failed,
            TargetStatus::Offline => Self::Offline,
            TargetStatus::Cancelled => Self::Cancelled,
            TargetStatus::NotApplicable => Self::NotApplicable,
        }
    }
}

/// Machines par état.
#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
pub struct TargetCountsDto {
    pub pending: u32,
    pub running: u32,
    pub succeeded: u32,
    pub succeeded_reboot_required: u32,
    pub failed: u32,
    pub offline: u32,
    pub cancelled: u32,
    pub not_applicable: u32,
    pub total: u32,
}

impl From<TargetCounts> for TargetCountsDto {
    fn from(c: TargetCounts) -> Self {
        Self {
            pending: c.pending,
            running: c.running,
            succeeded: c.succeeded,
            succeeded_reboot_required: c.succeeded_reboot_required,
            failed: c.failed,
            offline: c.offline,
            cancelled: c.cancelled,
            not_applicable: c.not_applicable,
            total: c.total(),
        }
    }
}

/// Paquet déployé, tel qu'il était à la création (gardé même s'il est retiré du dépôt).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DeployedPackageDto {
    pub name: String,
    pub version: String,
    pub kind: PackageKindDto,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DeploymentDto {
    pub id: Uuid,
    pub name: String,
    pub kind: DeploymentKindDto,
    pub package_version_id: Option<Uuid>,
    pub package: Option<DeployedPackageDto>,
    /// Correctifs nommés ; vide : tous ceux en attente sur chaque machine.
    pub update_ids: Vec<String>,
    pub target_group_id: Option<Uuid>,
    pub maintenance_window_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub start_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
    pub max_concurrency: u32,
    pub max_attempts: u32,
    pub timeout_secs: u32,
    pub status: DeploymentStatusDto,
    pub created_by: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub cancelled_at: Option<OffsetDateTime>,
    pub counts: TargetCountsDto,
}

impl From<Deployment> for DeploymentDto {
    fn from(d: Deployment) -> Self {
        Self {
            id: d.id.0,
            name: d.name,
            kind: d.kind.into(),
            package_version_id: d.package_version_id.map(|v| v.0),
            package: d.package.map(|p| DeployedPackageDto {
                name: p.name,
                version: p.version,
                kind: p.kind.into(),
                sha256: p.sha256.as_ref().map(sha256_hex),
            }),
            update_ids: d.update_ids,
            target_group_id: d.target_group_id.map(|g| g.0),
            maintenance_window_id: d.maintenance_window_id.map(|w| w.0),
            start_at: d.start_at,
            expires_at: d.expires_at,
            max_concurrency: d.max_concurrency,
            max_attempts: d.max_attempts,
            timeout_secs: d.timeout_secs,
            status: d.status.into(),
            created_by: d.created_by,
            created_at: d.created_at,
            finished_at: d.finished_at,
            cancelled_at: d.cancelled_at,
            counts: d.counts.into(),
        }
    }
}

page_dto!(DeploymentPageDto, DeploymentDto);

/// État d'une machine dans un déploiement (lot 5 critère 1 : état, code de retour, date).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DeploymentTargetDto {
    pub machine_id: Uuid,
    pub hostname: String,
    /// La machine a été retirée du parc : la ligne reste son historique, sous son nom d'hôte.
    pub machine_deleted: bool,
    pub status: TargetStatusDto,
    pub attempts: u32,
    /// Étape rapportée par l'agent : `downloading`, `verifying`, `installing`.
    pub stage: Option<String>,
    /// Déploiement annulé pendant l'installation : `stop_requested`, `stop_unsupported` ou
    /// `stop_too_late` (l'installation se termine). Absent dès que la machine n'est plus en cours.
    pub stop: Option<String>,
    pub exit_code: Option<i32>,
    pub failure_reason: Option<String>,
    /// Fin du journal de l'installeur.
    pub log_tail: String,
    /// Résultat par correctif (correctifs Windows), tel que rapporté par l'agent.
    #[schema(value_type = Option<Object>)]
    pub update_results: Option<serde_json::Value>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub dispatched_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub started_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
}

impl From<DeploymentTarget> for DeploymentTargetDto {
    fn from(t: DeploymentTarget) -> Self {
        Self {
            machine_id: t.machine_id.0,
            hostname: t.hostname,
            machine_deleted: t.machine_deleted,
            status: t.status.into(),
            attempts: t.attempts,
            stage: t.stage,
            stop: t.stop,
            exit_code: t.exit_code,
            failure_reason: t.failure_reason,
            log_tail: t.log_tail,
            update_results: t.update_results,
            dispatched_at: t.dispatched_at,
            started_at: t.started_at,
            finished_at: t.finished_at,
        }
    }
}

page_dto!(DeploymentTargetPageDto, DeploymentTargetDto);

/// Entrée du journal d'exécution.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DeploymentEventDto {
    pub id: i64,
    pub machine_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub occurred_at: OffsetDateTime,
    /// `created`, `dispatched`, `send_failed`, `succeeded`, `failed`, `failed_retry`, `expired`,
    /// `retried`, `cancelled`, `stop_requested`, `stop_unsupported`,
    /// `stop_too_late`, `completed`.
    pub kind: String,
    pub message: String,
}

impl From<DeploymentEvent> for DeploymentEventDto {
    fn from(e: DeploymentEvent) -> Self {
        Self {
            id: e.id,
            machine_id: e.machine_id.map(|m| m.0),
            occurred_at: e.occurred_at,
            kind: e.kind,
            message: e.message,
        }
    }
}

page_dto!(DeploymentEventPageDto, DeploymentEventDto);

/// Déploiement d'un paquet. Cible : `machine_ids` **ou** `group_id` (machines actives du groupe à
/// la création).
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewDeploymentDto {
    pub name: String,
    pub package_version_id: Uuid,
    pub machine_ids: Option<Vec<Uuid>>,
    pub group_id: Option<Uuid>,
    /// Début programmé (RFC 3339) ; absent : tout de suite.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub start_at: Option<OffsetDateTime>,
    /// Échéance ; absente : début + 7 jours.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    pub maintenance_window_id: Option<Uuid>,
    /// Installations simultanées au plus (1 à 1000, 10 par défaut).
    pub max_concurrency: Option<u32>,
    /// Tentatives automatiques par machine (1 à 10, 1 par défaut).
    pub max_attempts: Option<u32>,
    /// Délai d'installation ; absent : celui de la version.
    pub timeout_secs: Option<u32>,
}

/// Installation de correctifs Windows (lot 5 critère 4). `update_ids` vide : tous les correctifs
/// en attente relevés sur chaque machine au moment de l'envoi.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewUpdatesDeploymentDto {
    pub name: String,
    #[serde(default)]
    pub update_ids: Vec<String>,
    pub machine_ids: Option<Vec<Uuid>>,
    pub group_id: Option<Uuid>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub start_at: Option<OffsetDateTime>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    pub maintenance_window_id: Option<Uuid>,
    pub max_concurrency: Option<u32>,
    pub max_attempts: Option<u32>,
    pub timeout_secs: Option<u32>,
}

/// Relance : échéance repoussée (RFC 3339) ; absente, une échéance passée est repoussée de 24 h.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RetryQuery {
    pub expires_at: Option<String>,
}

/// Résultat d'une relance.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RetriedDeploymentDto {
    /// Machines relancées (en échec ou hors ligne) ; celles qui ont réussi ne sont pas touchées.
    pub retried: u32,
    pub deployment: DeploymentDto,
}

// ---------------------------------------------------------------- correctifs Windows

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WindowsUpdateDto {
    pub update_id: String,
    pub revision: u32,
    pub title: String,
    pub kb_article_ids: Vec<String>,
    pub classification: Option<String>,
    pub severity: Option<String>,
    pub size_bytes: Option<u64>,
    pub is_downloaded: bool,
    pub reboot_required: bool,
}

impl From<WindowsUpdate> for WindowsUpdateDto {
    fn from(u: WindowsUpdate) -> Self {
        Self {
            update_id: u.update_id,
            revision: u.revision,
            title: u.title,
            kb_article_ids: u.kb_article_ids,
            classification: u.classification,
            severity: u.severity,
            size_bytes: u.size_bytes,
            is_downloaded: u.is_downloaded,
            reboot_required: u.reboot_required,
        }
    }
}

/// Correctifs en attente d'une machine, au dernier relevé.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PendingUpdatesDto {
    pub machine_id: Uuid,
    /// Date du relevé ; absente si la machine n'a jamais été interrogée.
    #[serde(with = "time::serde::rfc3339::option")]
    pub collected_at: Option<OffsetDateTime>,
    /// Date du dernier échec depuis ce relevé (quotidien ou manuel) ; absente s'il n'y en a pas eu.
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_failure_at: Option<OffsetDateTime>,
    /// Motif de cet échec : `timeout` (pas de réponse), `agent`, ou un code Windows (`0x8024402C`).
    pub last_failure_code: Option<String>,
    pub updates: Vec<WindowsUpdateDto>,
}

impl From<PendingUpdates> for PendingUpdatesDto {
    fn from(p: PendingUpdates) -> Self {
        let (last_failure_at, last_failure_code) = p.last_failure.unzip();
        Self {
            machine_id: p.machine_id.0,
            collected_at: p.collected_at,
            last_failure_at,
            last_failure_code,
            updates: p.updates.into_iter().map(Into::into).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_heure_d_ouverture_se_lit_et_s_ecrit() {
        assert_eq!(parse_start_time("22:00").ok(), Some(1320));
        assert_eq!(parse_start_time("00:05").ok(), Some(5));
        for bad in ["24:00", "7:00", "22h00", "22:60", ""] {
            assert!(parse_start_time(bad).is_err(), "{bad}");
        }
        assert_eq!(format_start_time(1320), "22:00");
    }

    #[test]
    fn les_jours_font_un_masque_et_reviennent() {
        let days = [WeekdayDto::Monday, WeekdayDto::Sunday];
        let mask = days_mask(&days);
        assert_eq!(mask, 0b100_0001);
        assert_eq!(days_from_mask(mask), days);
    }
}
