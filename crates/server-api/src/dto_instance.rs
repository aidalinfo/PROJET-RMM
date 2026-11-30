//! Forme de l'état de l'instance (écran « Serveur » de la console, lot 11) : agrégats seulement,
//! sans identifiant ni nom d'organisation ou de machine.

use rmm_server_core::repo::instance::{
    AgentVersionCount, BackupInfo, LatestRelease, MachineCounts, OsCount,
};
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;

/// État de l'instance, photographié à la demande.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstanceStatusDto {
    /// Heure de la photographie (horloge du serveur).
    #[serde(with = "time::serde::rfc3339")]
    pub generated_at: OffsetDateTime,
    pub server: ServerInfoDto,
    pub agent_plane: AgentPlaneDto,
    pub machines: MachineCountsDto,
    /// Machines par famille de système, les plus nombreuses d'abord.
    pub machines_by_os: Vec<OsCountDto>,
    /// Versions d'agent du parc, les plus répandues d'abord (20 au plus).
    pub agent_versions: Vec<AgentVersionCountDto>,
    /// Dernière version d'agent publiée par système et architecture (binaires actifs).
    pub latest_agent_releases: Vec<LatestAgentReleaseDto>,
    /// Machines dont la version d'agent diffère de la dernière publiée pour leur système et leur
    /// architecture.
    pub outdated_agents: i64,
    pub sessions: SessionsDto,
    pub activity: ActivityDto,
    pub storage: StorageDto,
    pub database: DatabaseDto,
    pub backup: BackupDto,
}

/// Processus `rmm-server`.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ServerInfoDto {
    pub version: String,
    #[serde(with = "time::serde::rfc3339::option")]
    pub started_at: Option<OffsetDateTime>,
    /// Secondes écoulées depuis le démarrage.
    pub uptime_seconds: Option<i64>,
    /// Écouteur des métriques Prometheus activé (`RMM_METRICS_LISTEN`).
    pub metrics_enabled: bool,
}

/// Plan agent : adresse publique et certificat épinglé par les agents (S3).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AgentPlaneDto {
    pub url: Option<String>,
    /// Empreinte SHA-256 du certificat (hexadécimal).
    pub certificate_sha256: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub certificate_not_before: Option<OffsetDateTime>,
    /// Échéance du certificat. Celui généré au premier démarrage court jusqu'en 4096.
    #[serde(with = "time::serde::rfc3339::option")]
    pub certificate_not_after: Option<OffsetDateTime>,
    /// Certificat fourni par l'exploitant (`RMM_AGENT_TLS_CERT`) plutôt que généré.
    pub certificate_provided: bool,
    /// Sessions d'agent établies sur ce processus.
    pub agents_connected: i64,
}

/// Comptes des machines du parc, toutes organisations confondues (machines retirées exclues).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MachineCountsDto {
    pub total: i64,
    pub online: i64,
    pub disabled: i64,
    pub enrolled_last_24h: i64,
    pub seen_last_24h: i64,
    /// Organisations qui ont au moins une machine.
    pub organizations: i64,
}

impl From<MachineCounts> for MachineCountsDto {
    fn from(c: MachineCounts) -> Self {
        Self {
            total: c.total,
            online: c.online,
            disabled: c.disabled,
            enrolled_last_24h: c.enrolled_last_24h,
            seen_last_24h: c.seen_last_24h,
            organizations: c.organizations,
        }
    }
}

/// Machines d'une famille de système (`null` : pas encore annoncée par l'agent).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OsCountDto {
    pub os_family: Option<String>,
    pub total: i64,
    pub online: i64,
}

impl From<OsCount> for OsCountDto {
    fn from(c: OsCount) -> Self {
        Self {
            os_family: c.os_family,
            total: c.total,
            online: c.online,
        }
    }
}

/// Machines d'une version d'agent.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AgentVersionCountDto {
    pub version: String,
    pub total: i64,
    pub online: i64,
}

impl From<AgentVersionCount> for AgentVersionCountDto {
    fn from(c: AgentVersionCount) -> Self {
        Self {
            version: c.version,
            total: c.total,
            online: c.online,
        }
    }
}

/// Dernière version publiée pour un système et une architecture.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LatestAgentReleaseDto {
    pub os_family: String,
    pub arch: String,
    pub version: String,
    #[serde(with = "time::serde::rfc3339")]
    pub published_at: OffsetDateTime,
}

impl From<LatestRelease> for LatestAgentReleaseDto {
    fn from(r: LatestRelease) -> Self {
        Self {
            os_family: r.os_family,
            arch: r.arch,
            version: r.version,
            published_at: r.published_at,
        }
    }
}

/// Sessions interactives ouvertes sur le relais.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SessionsDto {
    pub terminal: i64,
    pub desktop: i64,
    pub files: i64,
    /// Spectateurs joints, tous types confondus.
    pub viewers: i64,
}

/// Travail en cours sur le parc.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ActivityDto {
    pub deployments_active: i64,
    /// Installations de paquets en cours (ordre envoyé, résultat attendu).
    pub installs_running: i64,
    pub campaigns_running: i64,
    pub executions_running: i64,
    pub executions_last_24h: i64,
}

/// Dépôt des binaires (paquets et versions d'agent).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StorageDto {
    /// Dépôt branché sur ce serveur.
    pub configured: bool,
    pub max_file_bytes: Option<u64>,
    /// Quota par organisation.
    pub org_quota_bytes: Option<u64>,
    pub package_files: i64,
    /// Taille déclarée des versions de paquets actives.
    pub package_bytes: i64,
    pub agent_release_files: i64,
    pub agent_release_bytes: i64,
}

/// Base PostgreSQL et pool de connexions.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DatabaseDto {
    pub server_version: String,
    pub size_bytes: i64,
    pub migrations_applied: i64,
    /// Migrations embarquées dans ce binaire.
    pub migrations_embedded: i64,
    pub last_migration_version: Option<i64>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_migration_at: Option<OffsetDateTime>,
    pub pool_open: i64,
    pub pool_idle: i64,
    pub pool_max: i64,
}

/// Sauvegardes déclarées par le script de sauvegarde (`rmm-server record-backup`).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BackupDto {
    /// `null` : aucune sauvegarde enregistrée.
    pub last: Option<LastBackupDto>,
    pub last_30_days: i64,
}

/// Dernière sauvegarde enregistrée.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LastBackupDto {
    #[serde(with = "time::serde::rfc3339")]
    pub completed_at: OffsetDateTime,
    pub name: Option<String>,
    pub size_bytes: Option<u64>,
    /// Fichiers du dépôt de paquets sauvegardés.
    pub packages: Option<u64>,
    /// Version du serveur au moment de la sauvegarde.
    pub server_version: Option<String>,
}

impl From<BackupInfo> for LastBackupDto {
    fn from(b: BackupInfo) -> Self {
        let text = |key: &str| {
            b.details
                .get(key)
                .and_then(|v| v.as_str())
                .map(str::to_owned)
        };
        let number = |key: &str| b.details.get(key).and_then(serde_json::Value::as_u64);
        Self {
            completed_at: b.completed_at,
            name: text("name"),
            size_bytes: number("size_bytes"),
            packages: number("packages"),
            server_version: text("server_version"),
        }
    }
}
