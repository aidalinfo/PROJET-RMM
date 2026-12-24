//! Types du contrat de l'API (requêtes et réponses). Ils sont la seule source du schéma OpenAPI et
//! donc du client TypeScript : les types internes (`rmm-server-core`, `rmm-protocol`) n'y
//! apparaissent jamais directement.

use std::net::IpAddr;

use rmm_protocol::command::{ExecContext, OutputStream, Shell};
use rmm_protocol::eventlog::{EventLevel, EventRecord};
use rmm_protocol::handshake::{AgentCapability, Arch, OsFamily};
use rmm_protocol::help::HelpOrigin;
use rmm_protocol::inventory::{DiskInfo, HardwareInfo, MobileInfo, NetworkInterface, OsInfo};
use rmm_server_core::repo::commands::{
    CommandJob, CommandResult, JobParameter, ResultCounts, ResultStatus,
};
use rmm_server_core::repo::enrollment::EnrollmentToken;
use rmm_server_core::repo::groups::{ConsentMode, MachineGroup};
use rmm_server_core::repo::help_requests::HelpRequestRecord;
use rmm_server_core::repo::inventory::{InventorySnapshot, SoftwareEntry, SoftwareMatch};
use rmm_server_core::repo::ip_allowlist::IpEntry;
use rmm_server_core::repo::machines::{Machine, MachineStatus};
use rmm_server_core::repo::scripts::{ParameterSpec, Script};
use rmm_server_core::{AuditEntry, Capability, InstanceAuditEntry, OrgRole, Outcome};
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

/// Pagination commune : `limit` (1 à 200, 50 par défaut) et `offset`.
pub(crate) fn page_request(
    limit: Option<u32>,
    offset: Option<u64>,
) -> rmm_server_core::PageRequest {
    rmm_server_core::PageRequest::new(
        limit.unwrap_or(rmm_server_core::page::DEFAULT_PAGE_SIZE),
        offset.unwrap_or(0),
    )
}

/// Lit une date RFC 3339 d'un paramètre de requête.
pub(crate) fn parse_time(
    name: &str,
    value: Option<&str>,
) -> Result<Option<OffsetDateTime>, ApiError> {
    value
        .map(|text| {
            OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339)
                .map_err(|_| ApiError::invalid(format!("{name} : date RFC 3339 attendue")))
        })
        .transpose()
}

// ---------------------------------------------------------------- contexte

/// Rôle dans l'organisation active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RoleDto {
    Owner,
    Admin,
    Technician,
    Viewer,
}

impl From<OrgRole> for RoleDto {
    fn from(role: OrgRole) -> Self {
        match role {
            OrgRole::Owner => Self::Owner,
            OrgRole::Admin => Self::Admin,
            OrgRole::Technician => Self::Technician,
            OrgRole::Viewer => Self::Viewer,
        }
    }
}

/// Capacité (CDC §4.3 mécanisme 4). La console s'en sert pour masquer les actions refusées ; le
/// serveur décide seul.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityDto {
    ViewMachines,
    ManageMachines,
    RunCommands,
    OpenTerminal,
    ReadEventLogs,
    ReadSecurityLog,
    RemoteControl,
    ManagePackages,
    InstallPatches,
    TransferFiles,
    ManageScripts,
    ManageEnrollment,
    ManageIpAllowlist,
    ViewAudit,
    ManageMembers,
    ManageBilling,
    ManageAiAccess,
    ManageTerminalRecording,
    ManageDownloadPage,
    ManageFeatures,
}

impl From<Capability> for CapabilityDto {
    fn from(capability: Capability) -> Self {
        match capability {
            Capability::ViewMachines => Self::ViewMachines,
            Capability::ManageMachines => Self::ManageMachines,
            Capability::RunCommands => Self::RunCommands,
            Capability::OpenTerminal => Self::OpenTerminal,
            Capability::ReadEventLogs => Self::ReadEventLogs,
            Capability::ReadSecurityLog => Self::ReadSecurityLog,
            Capability::RemoteControl => Self::RemoteControl,
            Capability::ManagePackages => Self::ManagePackages,
            Capability::InstallPatches => Self::InstallPatches,
            Capability::TransferFiles => Self::TransferFiles,
            Capability::ManageScripts => Self::ManageScripts,
            Capability::ManageEnrollment => Self::ManageEnrollment,
            Capability::ManageIpAllowlist => Self::ManageIpAllowlist,
            Capability::ViewAudit => Self::ViewAudit,
            Capability::ManageMembers => Self::ManageMembers,
            Capability::ManageBilling => Self::ManageBilling,
            Capability::ManageAiAccess => Self::ManageAiAccess,
            Capability::ManageTerminalRecording => Self::ManageTerminalRecording,
            Capability::ManageDownloadPage => Self::ManageDownloadPage,
            Capability::ManageFeatures => Self::ManageFeatures,
        }
    }
}

/// Contexte de la requête courante.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MeDto {
    pub user_id: String,
    pub email: String,
    pub organization_id: String,
    pub role: RoleDto,
    /// Capacités accordées par le rôle dans l'organisation active, fonctionnalités coupées déduites.
    pub capabilities: Vec<CapabilityDto>,
    /// Capacités du **rôle seul**, interrupteurs de l'organisation ignorés. Ne servent qu'à arrêter
    /// ou suivre ce qui tourne déjà (annuler une exécution ou un déploiement, arrêter une session
    /// d'agent IA) : couper une fonctionnalité n'empêche jamais d'arrêter (ADR 0026, #311).
    pub role_capabilities: Vec<CapabilityDto>,
    /// IP du client telle que l'établit le serveur (proxys de confiance seulement).
    pub client_ip: String,
    /// Administrateur de l'instance (publication des versions d'agent) ; ne donne aucun droit
    /// dans l'organisation.
    pub instance_admin: bool,
}

// ---------------------------------------------------------------- machines

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OsFamilyDto {
    Windows,
    Linux,
    Macos,
    Android,
}

impl From<OsFamily> for OsFamilyDto {
    fn from(os: OsFamily) -> Self {
        match os {
            OsFamily::Windows => Self::Windows,
            OsFamily::Linux => Self::Linux,
            OsFamily::Macos => Self::Macos,
            OsFamily::Android => Self::Android,
        }
    }
}

impl From<OsFamilyDto> for OsFamily {
    fn from(os: OsFamilyDto) -> Self {
        match os {
            OsFamilyDto::Windows => Self::Windows,
            OsFamilyDto::Linux => Self::Linux,
            OsFamilyDto::Macos => Self::Macos,
            OsFamilyDto::Android => Self::Android,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ArchDto {
    X86_64,
    Aarch64,
}

impl From<Arch> for ArchDto {
    fn from(arch: Arch) -> Self {
        match arch {
            Arch::X86_64 => Self::X86_64,
            Arch::Aarch64 => Self::Aarch64,
        }
    }
}

impl From<ArchDto> for Arch {
    fn from(arch: ArchDto) -> Self {
        match arch {
            ArchDto::X86_64 => Self::X86_64,
            ArchDto::Aarch64 => Self::Aarch64,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MachineStatusDto {
    Online,
    Offline,
}

impl From<MachineStatus> for MachineStatusDto {
    fn from(status: MachineStatus) -> Self {
        match status {
            MachineStatus::Online => Self::Online,
            MachineStatus::Offline => Self::Offline,
        }
    }
}

impl From<MachineStatusDto> for MachineStatus {
    fn from(status: MachineStatusDto) -> Self {
        match status {
            MachineStatusDto::Online => Self::Online,
            MachineStatusDto::Offline => Self::Offline,
        }
    }
}

/// Fonction que l'agent annonce savoir rendre sur ce poste (poignée de main).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AgentCapabilityDto {
    Inventory,
    Command,
    Terminal,
    EventLog,
    Packages,
    WindowsUpdate,
    Files,
    /// Bureau distant.
    Desktop,
    SelfUpdate,
    /// L'utilisateur du poste peut demander de l'aide depuis l'agent (Android, lot 13).
    HelpRequest,
    /// L'agent passe des paramètres (variables d'environnement) aux scripts exécutés.
    CommandParameters,
    /// L'agent sait arrêter une installation de paquet en cours.
    DeploymentCancel,
}

impl From<AgentCapability> for AgentCapabilityDto {
    fn from(capability: AgentCapability) -> Self {
        match capability {
            AgentCapability::Inventory => Self::Inventory,
            AgentCapability::Command => Self::Command,
            AgentCapability::Terminal => Self::Terminal,
            AgentCapability::EventLog => Self::EventLog,
            AgentCapability::Packages => Self::Packages,
            AgentCapability::WindowsUpdate => Self::WindowsUpdate,
            AgentCapability::Files => Self::Files,
            AgentCapability::Desktop => Self::Desktop,
            AgentCapability::SelfUpdate => Self::SelfUpdate,
            AgentCapability::HelpRequest => Self::HelpRequest,
            AgentCapability::CommandParameters => Self::CommandParameters,
            AgentCapability::DeploymentCancel => Self::DeploymentCancel,
        }
    }
}

/// Machine du parc.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MachineDto {
    pub id: Uuid,
    /// Identité de l'agent : empreinte SHA-256 de sa clé publique, en hexadécimal.
    pub agent_id: String,
    pub group_id: Uuid,
    pub hostname: String,
    pub domain: Option<String>,
    pub os_family: Option<OsFamilyDto>,
    pub os_name: Option<String>,
    pub os_version: Option<String>,
    pub os_build: Option<String>,
    pub arch: Option<ArchDto>,
    pub agent_version: String,
    pub status: MachineStatusDto,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_seen_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub enrolled_at: OffsetDateTime,
    /// Présente si la machine est désactivée (l'agent est refusé à sa connexion).
    #[serde(with = "time::serde::rfc3339::option")]
    pub disabled_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub inventory_at: Option<OffsetDateTime>,
    /// Fonctions annoncées par l'agent à sa dernière connexion (`desktop` : bureau distant pris en
    /// charge). `null` : inconnues, l'agent ne s'est pas reconnecté depuis que le serveur les
    /// retient ; ne rien proposer qu'il n'annonce pas.
    pub capabilities: Option<Vec<AgentCapabilityDto>>,
    /// Utilisateurs connectés au poste, d'après le dernier inventaire.
    pub logged_on_users: Vec<String>,
    /// Adresses IP des interfaces du poste (hors boucle locale), d'après le dernier inventaire.
    pub ip_addresses: Vec<String>,
    /// Demande d'aide ouverte par l'utilisateur du poste (lot 13). Renseignée par la liste
    /// (`GET /machines`) et la fiche (`GET /machines/{id}`) ; `null` ailleurs et sans demande.
    pub help_request: Option<HelpRequestDto>,
}

/// Écran d'où l'utilisateur du poste a demandé de l'aide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum HelpOriginDto {
    /// Bouton « Demander de l'aide » de l'accueil de l'application.
    Home,
    /// « Pas encore » à la fin d'une prise en main : le problème n'est pas réglé.
    SessionEnd,
    Other,
}

impl From<HelpOrigin> for HelpOriginDto {
    fn from(origin: HelpOrigin) -> Self {
        match origin {
            HelpOrigin::Home => Self::Home,
            HelpOrigin::SessionEnd => Self::SessionEnd,
            HelpOrigin::Other => Self::Other,
        }
    }
}

/// Demande d'aide ouverte de l'utilisateur d'un poste.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct HelpRequestDto {
    pub id: Uuid,
    /// Réception par le serveur.
    #[serde(with = "time::serde::rfc3339")]
    pub requested_at: OffsetDateTime,
    pub origin: HelpOriginDto,
    /// Texte libre de l'utilisateur (500 octets au plus).
    pub message: Option<String>,
}

impl From<HelpRequestRecord> for HelpRequestDto {
    fn from(record: HelpRequestRecord) -> Self {
        Self {
            id: record.id,
            requested_at: record.requested_at,
            origin: record.origin.into(),
            message: record.message,
        }
    }
}

impl From<Machine> for MachineDto {
    fn from(m: Machine) -> Self {
        Self {
            id: m.id.0,
            agent_id: m.agent_id.to_string(),
            group_id: m.group_id.0,
            hostname: m.hostname,
            domain: m.domain,
            os_family: m.os_family.map(Into::into),
            os_name: m.os_name,
            os_version: m.os_version,
            os_build: m.os_build,
            arch: m.arch.map(Into::into),
            agent_version: m.agent_version,
            status: m.status.into(),
            last_seen_at: m.last_seen_at,
            enrolled_at: m.enrolled_at,
            disabled_at: m.disabled_at,
            inventory_at: m.inventory_at,
            capabilities: m
                .capabilities
                .map(|list| list.into_iter().map(Into::into).collect()),
            logged_on_users: m.logged_on_users,
            ip_addresses: m.ip_addresses,
            help_request: None,
        }
    }
}

/// Page de machines, avec le nombre total de machines qui répondent au filtre.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MachinePageDto {
    pub items: Vec<MachineDto>,
    pub next_offset: Option<u64>,
    pub total: u64,
}

/// Filtres de la liste des machines.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct MachineQuery {
    /// Fragment du nom d'hôte, sans distinction de casse.
    pub q: Option<String>,
    pub status: Option<MachineStatusDto>,
    pub os: Option<OsFamilyDto>,
    pub group_id: Option<Uuid>,
    /// Version exacte de l'agent.
    pub agent_version: Option<String>,
    /// Inclure les machines désactivées (exclues par défaut).
    pub include_disabled: Option<bool>,
    /// Seulement les machines avec une demande d'aide ouverte.
    pub help_requested: Option<bool>,
    pub limit: Option<u32>,
    pub offset: Option<u64>,
}

/// Pagination simple.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PageQuery {
    /// 1 à 200, 50 par défaut.
    pub limit: Option<u32>,
    pub offset: Option<u64>,
}

/// Liste des exécutions : pagination, et facultativement la machine visée.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ExecutionListQuery {
    /// Seulement les exécutions qui visent cette machine.
    pub machine_id: Option<Uuid>,
    /// Seulement les passages de cette tâche planifiée.
    pub scheduled_task_id: Option<Uuid>,
    /// 1 à 200, 50 par défaut.
    pub limit: Option<u32>,
    pub offset: Option<u64>,
}

/// Nouveau groupe d'une machine.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct MoveMachineDto {
    pub group_id: Uuid,
}

// ---------------------------------------------------------------- inventaire

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OsInfoDto {
    pub family: OsFamilyDto,
    pub name: String,
    pub version: String,
    pub build: String,
    pub arch: ArchDto,
}

impl From<OsInfo> for OsInfoDto {
    fn from(os: OsInfo) -> Self {
        Self {
            family: os.family.into(),
            name: os.name,
            version: os.version,
            build: os.build,
            arch: os.arch.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct HardwareDto {
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub serial_number: Option<String>,
    pub cpu_model: String,
    pub cpu_cores: u32,
    pub cpu_threads: u32,
    pub memory_bytes: u64,
}

impl From<HardwareInfo> for HardwareDto {
    fn from(h: HardwareInfo) -> Self {
        Self {
            manufacturer: h.manufacturer,
            model: h.model,
            serial_number: h.serial_number,
            cpu_model: h.cpu_model,
            cpu_cores: h.cpu_cores,
            cpu_threads: h.cpu_threads,
            memory_bytes: h.memory_bytes,
        }
    }
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DiskDto {
    pub mount_point: String,
    pub file_system: Option<String>,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

impl From<DiskInfo> for DiskDto {
    fn from(d: DiskInfo) -> Self {
        Self {
            mount_point: d.mount_point,
            file_system: d.file_system,
            total_bytes: d.total_bytes,
            free_bytes: d.free_bytes,
        }
    }
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NetworkInterfaceDto {
    pub name: String,
    pub mac_address: Option<String>,
    pub addresses: Vec<String>,
}

impl From<NetworkInterface> for NetworkInterfaceDto {
    fn from(n: NetworkInterface) -> Self {
        Self {
            name: n.name,
            mac_address: n.mac_address,
            addresses: n.addresses.iter().map(IpAddr::to_string).collect(),
        }
    }
}

/// État d'un téléphone ou d'une tablette (agent Android, ADR 0020), tel que l'agent le lit. Chaque
/// champ peut manquer : le système peut en refuser la lecture.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MobileDto {
    /// Charge de la batterie, de 0 à 100.
    pub battery_percent: Option<u8>,
    /// Batterie en charge.
    pub charging: Option<bool>,
    /// Niveau du correctif de sécurité Android, ex. « 2026-11-01 ».
    pub security_patch: Option<String>,
    /// Réseau utilisé, ex. « wifi », « cellular ».
    pub network: Option<String>,
    /// Nom de l'appareil donné par l'utilisateur.
    pub device_name: Option<String>,
}

impl From<MobileInfo> for MobileDto {
    fn from(m: MobileInfo) -> Self {
        Self {
            battery_percent: m.battery_percent,
            charging: m.charging,
            security_patch: m.security_patch,
            network: m.network,
            device_name: m.device_name,
        }
    }
}

/// Dernier inventaire complet d'une machine. Les logiciels sont servis à part, paginés
/// (`/machines/{id}/software`).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InventoryDto {
    pub machine_id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub received_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub collected_at: OffsetDateTime,
    pub hostname: String,
    pub domain: Option<String>,
    pub os: OsInfoDto,
    pub hardware: Option<HardwareDto>,
    pub disks: Vec<DiskDto>,
    pub network: Vec<NetworkInterfaceDto>,
    pub logged_on_users: Vec<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub boot_time: Option<OffsetDateTime>,
    pub software_count: u64,
    /// Téléphone ou tablette (Android) : batterie, réseau, correctif de sécurité… ; absent sinon.
    pub mobile: Option<MobileDto>,
}

impl From<InventorySnapshot> for InventoryDto {
    fn from(s: InventorySnapshot) -> Self {
        let inv = s.inventory;
        Self {
            machine_id: s.machine_id.0,
            received_at: s.received_at,
            collected_at: inv.collected_at,
            hostname: inv.hostname,
            domain: inv.domain,
            os: inv.os.into(),
            hardware: inv.hardware.map(Into::into),
            disks: inv.disks.into_iter().map(Into::into).collect(),
            network: inv.network.into_iter().map(Into::into).collect(),
            logged_on_users: inv.logged_on_users,
            boot_time: inv.boot_time,
            software_count: u64::try_from(inv.software.len()).unwrap_or(u64::MAX),
            mobile: inv.mobile.map(Into::into),
        }
    }
}

/// Logiciel installé sur une machine.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SoftwareDto {
    pub name: String,
    pub version: Option<String>,
    pub publisher: Option<String>,
    pub install_date: Option<String>,
}

impl From<SoftwareEntry> for SoftwareDto {
    fn from(s: SoftwareEntry) -> Self {
        Self {
            name: s.name,
            version: s.version,
            publisher: s.publisher,
            install_date: s.install_date,
        }
    }
}

page_dto!(SoftwarePageDto, SoftwareDto);

/// Machine qui a le logiciel cherché.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SoftwareMatchDto {
    pub machine_id: Uuid,
    pub hostname: String,
    pub name: String,
    pub version: Option<String>,
}

impl From<SoftwareMatch> for SoftwareMatchDto {
    fn from(s: SoftwareMatch) -> Self {
        Self {
            machine_id: s.machine_id.0,
            hostname: s.hostname,
            name: s.name,
            version: s.version,
        }
    }
}

page_dto!(SoftwareMatchPageDto, SoftwareMatchDto);

/// Recherche par logiciel installé.
#[derive(Debug, Clone, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SoftwareSearchQuery {
    /// Nom du logiciel, sans distinction de casse : exact, ou fragment si `partial=true`.
    pub name: String,
    /// `true` : le nom du logiciel **contient** `name` (recherche partielle). Défaut : nom exact.
    pub partial: Option<bool>,
    /// Version exacte (facultative).
    pub version: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u64>,
}

// ---------------------------------------------------------------- groupes

/// Consentement de l'utilisateur du poste avant une prise en main (S9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConsentModeDto {
    Prompt,
    Notify,
    None,
}

impl From<ConsentMode> for ConsentModeDto {
    fn from(mode: ConsentMode) -> Self {
        match mode {
            ConsentMode::Prompt => Self::Prompt,
            ConsentMode::Notify => Self::Notify,
            ConsentMode::None => Self::None,
        }
    }
}

impl From<ConsentModeDto> for ConsentMode {
    fn from(mode: ConsentModeDto) -> Self {
        match mode {
            ConsentModeDto::Prompt => Self::Prompt,
            ConsentModeDto::Notify => Self::Notify,
            ConsentModeDto::None => Self::None,
        }
    }
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct GroupDto {
    pub id: Uuid,
    pub name: String,
    pub consent_mode: ConsentModeDto,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// Machines rangées dans le groupe, désactivées comprises.
    pub machine_count: u64,
}

impl From<MachineGroup> for GroupDto {
    fn from(g: MachineGroup) -> Self {
        Self {
            id: g.id.0,
            name: g.name,
            consent_mode: g.consent_mode.into(),
            created_at: g.created_at,
            machine_count: g.machine_count,
        }
    }
}

page_dto!(GroupPageDto, GroupDto);

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewGroupDto {
    pub name: String,
    pub consent_mode: ConsentModeDto,
}

/// Modification d'un groupe : seuls les champs présents changent.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct GroupPatchDto {
    pub name: Option<String>,
    pub consent_mode: Option<ConsentModeDto>,
}

// ---------------------------------------------------------------- enrôlement

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TokenStateDto {
    Active,
    Expired,
    Exhausted,
    Revoked,
}

/// Jeton d'enrôlement, sans son secret.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EnrollmentTokenDto {
    pub id: Uuid,
    pub group_id: Uuid,
    pub label: String,
    pub created_by: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
    pub max_uses: u32,
    pub use_count: u32,
    #[serde(with = "time::serde::rfc3339::option")]
    pub revoked_at: Option<OffsetDateTime>,
    pub state: TokenStateDto,
}

impl From<EnrollmentToken> for EnrollmentTokenDto {
    fn from(t: EnrollmentToken) -> Self {
        let state = if t.revoked_at.is_some() {
            TokenStateDto::Revoked
        } else if t.expires_at <= OffsetDateTime::now_utc() {
            TokenStateDto::Expired
        } else if t.use_count >= t.max_uses {
            TokenStateDto::Exhausted
        } else {
            TokenStateDto::Active
        };
        Self {
            id: t.id.0,
            group_id: t.group_id.0,
            label: t.label,
            created_by: t.created_by,
            created_at: t.created_at,
            expires_at: t.expires_at,
            max_uses: t.max_uses,
            use_count: t.use_count,
            revoked_at: t.revoked_at,
            state,
        }
    }
}

page_dto!(EnrollmentTokenPageDto, EnrollmentTokenDto);

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewEnrollmentTokenDto {
    pub group_id: Uuid,
    pub label: String,
    /// Durée de validité en secondes (au plus 30 jours).
    pub valid_for_secs: u32,
    /// Nombre d'enrôlements permis (1 à 10 000).
    pub max_uses: u32,
}

/// Ce qu'il faut à l'installation d'un agent (valeurs configurées sur le serveur).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstallInfoDto {
    /// URL du plan agent, ex. `wss://agents.exemple.fr`.
    pub agent_url: Option<String>,
    /// Empreinte SHA-256 du certificat du plan agent, épinglée par l'agent.
    pub server_cert_fingerprint: Option<String>,
}

/// Jeton créé. `secret` n'est rendu **que dans cette réponse** : la base n'en garde que l'empreinte.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CreatedEnrollmentTokenDto {
    pub token: EnrollmentTokenDto,
    pub secret: String,
    pub install: InstallInfoDto,
}

// ---------------------------------------------------------------- scripts et exécutions

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ShellDto {
    Powershell,
    Cmd,
    Sh,
    Bash,
}

impl From<Shell> for ShellDto {
    fn from(shell: Shell) -> Self {
        match shell {
            Shell::PowerShell => Self::Powershell,
            Shell::Cmd => Self::Cmd,
            Shell::Sh => Self::Sh,
            Shell::Bash => Self::Bash,
        }
    }
}

impl From<ShellDto> for Shell {
    fn from(shell: ShellDto) -> Self {
        match shell {
            ShellDto::Powershell => Self::PowerShell,
            ShellDto::Cmd => Self::Cmd,
            ShellDto::Sh => Self::Sh,
            ShellDto::Bash => Self::Bash,
        }
    }
}

/// Contexte d'exécution, toujours explicite (lot 2 critère 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExecContextDto {
    /// Compte du service de l'agent (`SYSTEM` sous Windows, `root` ailleurs).
    System,
    /// Utilisateur connecté à la session interactive.
    LoggedOnUser,
}

impl From<ExecContext> for ExecContextDto {
    fn from(context: ExecContext) -> Self {
        match context {
            ExecContext::System => Self::System,
            ExecContext::LoggedOnUser => Self::LoggedOnUser,
        }
    }
}

impl From<ExecContextDto> for ExecContext {
    fn from(context: ExecContextDto) -> Self {
        match context {
            ExecContextDto::System => Self::System,
            ExecContextDto::LoggedOnUser => Self::LoggedOnUser,
        }
    }
}

/// Paramètre déclaré par un script de la bibliothèque : variable d'environnement que le script lit
/// (`$NOM` en sh/bash, `$env:NOM` en PowerShell, `%NOM%` en cmd).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ScriptParameterDto {
    /// `[A-Za-z_][A-Za-z0-9_]*`, 64 caractères au plus, hors noms réservés (`PATH`, `LD_*`…).
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Valeur prise quand le lancement n'en donne pas ; sans elle, le paramètre est obligatoire.
    /// Jamais pour un paramètre secret.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    /// Valeur saisie à chaque lancement, masquée, jamais conservée ni journalisée.
    #[serde(default)]
    pub secret: bool,
}

impl From<ParameterSpec> for ScriptParameterDto {
    fn from(spec: ParameterSpec) -> Self {
        Self {
            name: spec.name,
            description: spec.description,
            default: spec.default,
            secret: spec.secret,
        }
    }
}

impl From<ScriptParameterDto> for ParameterSpec {
    fn from(dto: ScriptParameterDto) -> Self {
        Self {
            name: dto.name,
            description: dto.description,
            default: dto.default,
            secret: dto.secret,
        }
    }
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ScriptDto {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub shell: ShellDto,
    pub body: String,
    pub parameters: Vec<ScriptParameterDto>,
    pub created_by: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

impl From<Script> for ScriptDto {
    fn from(s: Script) -> Self {
        Self {
            id: s.id.0,
            name: s.name,
            description: s.description,
            shell: s.shell.into(),
            body: s.body,
            parameters: s.parameters.into_iter().map(Into::into).collect(),
            created_by: s.created_by,
            created_at: s.created_at,
            updated_at: s.updated_at,
        }
    }
}

page_dto!(ScriptPageDto, ScriptDto);

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewScriptDto {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub shell: ShellDto,
    pub body: String,
    #[serde(default)]
    pub parameters: Vec<ScriptParameterDto>,
}

/// Modification d'un script : seuls les champs présents changent.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct ScriptPatchDto {
    pub name: Option<String>,
    pub description: Option<String>,
    pub shell: Option<ShellDto>,
    pub body: Option<String>,
    /// Remplace toute la liste des paramètres déclarés.
    pub parameters: Option<Vec<ScriptParameterDto>>,
}

/// Valeur d'un paramètre au lancement d'un script.
#[derive(Clone, Deserialize, ToSchema)]
pub struct ExecutionParameterDto {
    pub name: String,
    pub value: String,
    /// Secret (script en clair seulement ; pour un script de la bibliothèque, c'est sa déclaration
    /// qui le dit) : envoyé aux agents, jamais conservé ni journalisé.
    #[serde(default)]
    pub secret: bool,
}

impl std::fmt::Debug for ExecutionParameterDto {
    // La valeur peut être secrète : jamais affichée.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExecutionParameterDto")
            .field("name", &self.name)
            .field("secret", &self.secret)
            .finish_non_exhaustive()
    }
}

/// Paramètre d'une exécution, tel que conservé : sans valeur s'il est secret.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct JobParameterDto {
    pub name: String,
    pub value: Option<String>,
    pub secret: bool,
}

impl From<JobParameter> for JobParameterDto {
    fn from(parameter: JobParameter) -> Self {
        Self {
            name: parameter.name,
            value: parameter.value.filter(|_| !parameter.secret),
            secret: parameter.secret,
        }
    }
}

/// Lancement d'un script sur une sélection de machines.
///
/// Le script est soit donné en clair (`script` + `shell`), soit pris dans la bibliothèque
/// (`script_id` ; `shell`, s'il est donné, doit être celui du script).
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewExecutionDto {
    pub machine_ids: Vec<Uuid>,
    /// Obligatoire : jamais de contexte implicite.
    pub context: ExecContextDto,
    pub shell: Option<ShellDto>,
    pub script: Option<String>,
    pub script_id: Option<Uuid>,
    /// Délai en secondes (1 à 86 400).
    pub timeout_secs: u32,
    /// Plafond de sortie conservée par machine (1 Mio au plus, par défaut).
    pub max_output_bytes: Option<u64>,
    /// Paramètres, passés au script en variables d'environnement. Pour un script de la
    /// bibliothèque : ses paramètres déclarés seulement (défaut pris pour un paramètre absent).
    #[serde(default)]
    pub parameters: Vec<ExecutionParameterDto>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExecutionDto {
    pub id: Uuid,
    pub author: String,
    pub shell: ShellDto,
    pub context: ExecContextDto,
    pub script: String,
    /// Paramètres de l'exécution ; ceux qui sont secrets sans leur valeur.
    pub parameters: Vec<JobParameterDto>,
    pub script_id: Option<Uuid>,
    pub timeout_secs: u32,
    pub max_output_bytes: u64,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// Demande d'action d'un agent IA, validée par un humain, dont l'exécution est issue
    /// (`GET /ai-actions/{id}`) ; absente pour une exécution lancée depuis la console.
    pub ai_action_request_id: Option<Uuid>,
    /// Tâche planifiée dont l'exécution est un passage (`GET /scheduled-tasks/{id}`) ; l'auteur
    /// est alors `system:scheduled_task`.
    pub scheduled_task_id: Option<Uuid>,
    /// Bilan des machines visées, rendu par la liste (`GET /executions`) seulement (#125).
    pub results: Option<ExecutionResultCountsDto>,
}

/// Bilan des machines d'une exécution. Une machine réussit si elle termine avec le code 0 ;
/// `failed` compte les autres fins (code non nul, délai dépassé, échec), hors machines hors ligne et
/// annulées (`cancelled`) ; `active` compte celles qui n'ont pas fini, dont `queued` celles en file (passage
/// planifié qui partira au retour de la machine). Une machine en file n'est jamais en échec.
#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
pub struct ExecutionResultCountsDto {
    pub total: u32,
    pub succeeded: u32,
    pub failed: u32,
    pub active: u32,
    pub offline: u32,
    pub queued: u32,
    /// Machines annulées : ni réussies ni en échec.
    pub cancelled: u32,
}

impl From<ResultCounts> for ExecutionResultCountsDto {
    fn from(c: ResultCounts) -> Self {
        Self {
            total: c.total,
            succeeded: c.succeeded,
            failed: c.failed,
            active: c.active,
            offline: c.offline,
            queued: c.queued,
            cancelled: c.cancelled,
        }
    }
}

impl From<CommandJob> for ExecutionDto {
    fn from(j: CommandJob) -> Self {
        Self {
            id: j.id.0,
            author: j.author,
            shell: j.shell.into(),
            context: j.context.into(),
            script: j.script,
            parameters: j.parameters.into_iter().map(Into::into).collect(),
            script_id: j.script_id.map(|s| s.0),
            timeout_secs: j.timeout_secs,
            max_output_bytes: j.max_output_bytes,
            created_at: j.created_at,
            ai_action_request_id: j.ai_action_request_id,
            scheduled_task_id: j.scheduled_task_id.map(|t| t.0),
            results: None,
        }
    }
}

page_dto!(ExecutionPageDto, ExecutionDto);

/// Exécution créée : machines à qui l'ordre a été envoyé, et machines hors ligne (signalées, **pas**
/// mises en file d'attente).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CreatedExecutionDto {
    pub execution: ExecutionDto,
    pub dispatched: Vec<Uuid>,
    pub offline: Vec<Uuid>,
    /// Machines dont l'agent, trop ancien, ne sait pas recevoir les paramètres : rien ne leur a été
    /// envoyé (résultat en échec).
    pub unsupported: Vec<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ResultStatusDto {
    /// Passage d'une tâche planifiée pas encore envoyé (machine hors ligne, fenêtre de maintenance
    /// fermée) : envoyé au retour de la machine, dans le délai de rattrapage.
    Queued,
    Pending,
    Running,
    Completed,
    TimedOut,
    Cancelled,
    Failed,
    /// Hors ligne à la création de l'ordre (ou pendant tout le délai de rattrapage d'un passage
    /// planifié) : rien n'a été envoyé.
    Offline,
}

impl From<ResultStatus> for ResultStatusDto {
    fn from(status: ResultStatus) -> Self {
        match status {
            ResultStatus::Queued => Self::Queued,
            ResultStatus::Pending => Self::Pending,
            ResultStatus::Running => Self::Running,
            ResultStatus::Completed => Self::Completed,
            ResultStatus::TimedOut => Self::TimedOut,
            ResultStatus::Cancelled => Self::Cancelled,
            ResultStatus::Failed => Self::Failed,
            ResultStatus::Offline => Self::Offline,
        }
    }
}

/// Pourquoi un passage planifié en attente (`queued`) n'est pas encore parti (recette du
/// 9/12, #125) : la console le dit au technicien au lieu de supposer la machine hors ligne.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WaitingReasonDto {
    /// L'agent n'est pas connecté : l'ordre partira à son retour.
    Offline,
    /// La machine est désactivée : rien ne lui est envoyé tant qu'elle l'est.
    Disabled,
    /// La fenêtre de maintenance de la tâche est fermée : l'ordre partira à son ouverture.
    MaintenanceWindow,
    /// Rien ne retient plus l'ordre : il part au prochain tour du planificateur.
    Dispatching,
}

/// Résultat d'une exécution sur une machine.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExecutionResultDto {
    pub machine_id: Uuid,
    /// Nom d'hôte de la machine, conservé si elle a été retirée du parc ; absent si elle a changé
    /// d'organisation depuis.
    pub hostname: Option<String>,
    /// La machine a été retirée du parc : la ligne reste son historique, sous son nom d'hôte.
    pub machine_deleted: bool,
    pub status: ResultStatusDto,
    /// Motif de l'attente, pour un passage planifié pas encore envoyé (`queued`) ; absent sinon.
    pub waiting_reason: Option<WaitingReasonDto>,
    pub exit_code: Option<i32>,
    pub failure_reason: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub started_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
    pub duration_ms: Option<u64>,
    pub stdout: String,
    pub stderr: String,
    pub output_truncated: bool,
}

impl From<CommandResult> for ExecutionResultDto {
    fn from(r: CommandResult) -> Self {
        Self {
            machine_id: r.machine_id.0,
            hostname: r.hostname,
            machine_deleted: r.machine_deleted,
            status: r.status.into(),
            waiting_reason: None,
            exit_code: r.exit_code,
            failure_reason: r.failure_reason,
            started_at: r.started_at,
            finished_at: r.finished_at,
            duration_ms: r.duration_ms,
            stdout: r.stdout,
            stderr: r.stderr,
            output_truncated: r.output_truncated,
        }
    }
}

page_dto!(ExecutionResultPageDto, ExecutionResultDto);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OutputStreamDto {
    Stdout,
    Stderr,
}

impl From<OutputStream> for OutputStreamDto {
    fn from(stream: OutputStream) -> Self {
        match stream {
            OutputStream::Stdout => Self::Stdout,
            OutputStream::Stderr => Self::Stderr,
        }
    }
}

/// Événement du flux SSE d'une exécution. Le champ `type` est aussi le nom de l'événement SSE.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ExecutionEventDto {
    /// État de chaque machine à l'ouverture du flux.
    Snapshot { results: Vec<ExecutionResultDto> },
    /// Morceau de sortie.
    Output {
        machine_id: Uuid,
        seq: u64,
        stream: OutputStreamDto,
        data: String,
    },
    /// Fin d'exécution sur une machine.
    Finished {
        machine_id: Uuid,
        status: ResultStatusDto,
        exit_code: Option<i32>,
        failure_reason: Option<String>,
        duration_ms: u64,
        output_truncated: bool,
    },
    /// Le flux a pris du retard et perdu des messages : relire les résultats.
    Lagged { missed: u64 },
    /// Toutes les machines ont terminé ; le flux se ferme.
    End,
}

impl ExecutionEventDto {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Snapshot { .. } => "snapshot",
            Self::Output { .. } => "output",
            Self::Finished { .. } => "finished",
            Self::Lagged { .. } => "lagged",
            Self::End => "end",
        }
    }
}

/// Machines à qui l'annulation a été envoyée.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CancelledExecutionDto {
    pub notified: Vec<Uuid>,
}

// ---------------------------------------------------------------- journaux d'événements

/// Journal à lire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EventLogNameDto {
    Application,
    System,
    /// Exige la capacité distincte `read_security_log` (lot 3 critère 5).
    Security,
    Setup,
    /// Canal applicatif, nommé par le paramètre `channel`.
    Channel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EventLevelDto {
    Critical,
    Error,
    Warning,
    Information,
    Verbose,
}

impl From<EventLevel> for EventLevelDto {
    fn from(level: EventLevel) -> Self {
        match level {
            EventLevel::Critical => Self::Critical,
            EventLevel::Error => Self::Error,
            EventLevel::Warning => Self::Warning,
            EventLevel::Information => Self::Information,
            EventLevel::Verbose => Self::Verbose,
        }
    }
}

impl From<EventLevelDto> for EventLevel {
    fn from(level: EventLevelDto) -> Self {
        match level {
            EventLevelDto::Critical => Self::Critical,
            EventLevelDto::Error => Self::Error,
            EventLevelDto::Warning => Self::Warning,
            EventLevelDto::Information => Self::Information,
            EventLevelDto::Verbose => Self::Verbose,
        }
    }
}

/// Requête d'une page de journal. Les listes sont séparées par des virgules.
#[derive(Debug, Clone, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct EventLogParams {
    pub log: EventLogNameDto,
    /// Nom du canal quand `log=channel`, ex. `Microsoft-Windows-PowerShell/Operational`.
    pub channel: Option<String>,
    /// Niveaux, ex. `critical,error`.
    pub levels: Option<String>,
    /// Sources (fournisseurs), ex. `Service Control Manager,Disk`.
    pub providers: Option<String>,
    /// Identifiants d'événement, ex. `7036,41`.
    pub event_ids: Option<String>,
    /// Début de la plage (RFC 3339).
    pub since: Option<String>,
    /// Fin de la plage (RFC 3339).
    pub until: Option<String>,
    /// Taille de page demandée ; l'agent la borne à son maximum.
    pub page_size: Option<u32>,
    /// Curseur rendu par la page précédente (`next_cursor`).
    pub cursor: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormatDto {
    Csv,
    Json,
}

/// Export d'un journal : mêmes filtres qu'une page, toutes les pages jusqu'à `max_records`.
#[derive(Debug, Clone, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct EventLogExportParams {
    pub format: ExportFormatDto,
    pub log: EventLogNameDto,
    pub channel: Option<String>,
    pub levels: Option<String>,
    pub providers: Option<String>,
    pub event_ids: Option<String>,
    pub since: Option<String>,
    pub until: Option<String>,
    /// Nombre maximal d'événements exportés (borné par la configuration du serveur).
    pub max_records: Option<u32>,
}

/// Un événement, avec ses champs d'origine.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EventRecordDto {
    pub record_id: u64,
    pub log: String,
    pub provider: String,
    pub event_id: u32,
    pub level: EventLevelDto,
    #[serde(with = "time::serde::rfc3339")]
    pub time_created: OffsetDateTime,
    pub computer: String,
    pub user_sid: Option<String>,
    pub task: Option<String>,
    pub keywords: Option<String>,
    pub message: Option<String>,
    pub raw_xml: String,
    /// Événement que l'agent n'a pas su analyser, renvoyé en version réduite : seuls `record_id`,
    /// `provider` et `time_created` (sauf `time_unknown`) sont relevés, le reste vaut sa valeur par
    /// défaut ; `raw_xml` est complet, sauf mention de troncature. Faux pour un agent antérieur à ce
    /// marqueur.
    pub reduced: bool,
    /// Date de l'événement illisible : `time_created` (l'époque Unix) ne signifie rien.
    pub time_unknown: bool,
}

impl From<EventRecord> for EventRecordDto {
    fn from(r: EventRecord) -> Self {
        Self {
            record_id: r.record_id,
            log: r.log,
            provider: r.provider,
            event_id: r.event_id,
            level: r.level.into(),
            time_created: r.time_created,
            computer: r.computer,
            user_sid: r.user_sid,
            task: r.task,
            keywords: r.keywords,
            message: r.message,
            raw_xml: r.raw_xml,
            reduced: r.reduced,
            time_unknown: r.time_unknown,
        }
    }
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EventLogPageDto {
    pub records: Vec<EventRecordDto>,
    /// Curseur de la page suivante (plus ancienne), absent à la fin du journal.
    pub next_cursor: Option<u64>,
    /// Taille de page réellement appliquée par l'agent.
    pub page_size: u32,
}

// ---------------------------------------------------------------- audit

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeDto {
    Success,
    Failure,
    Denied,
}

impl From<Outcome> for OutcomeDto {
    fn from(outcome: Outcome) -> Self {
        match outcome {
            Outcome::Success => Self::Success,
            Outcome::Failure => Self::Failure,
            Outcome::Denied => Self::Denied,
        }
    }
}

impl From<OutcomeDto> for Outcome {
    fn from(outcome: OutcomeDto) -> Self {
        match outcome {
            OutcomeDto::Success => Self::Success,
            OutcomeDto::Failure => Self::Failure,
            OutcomeDto::Denied => Self::Denied,
        }
    }
}

/// Entrée du journal d'audit.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AuditEntryDto {
    pub id: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub occurred_at: OffsetDateTime,
    /// `user`, `system` ou `agent`.
    pub actor_kind: String,
    pub actor_id: String,
    pub action: String,
    pub target_kind: Option<String>,
    pub target_id: Option<String>,
    pub outcome: OutcomeDto,
    pub source_ip: Option<String>,
    #[schema(value_type = Object)]
    pub details: serde_json::Value,
}

impl From<AuditEntry> for AuditEntryDto {
    fn from(e: AuditEntry) -> Self {
        Self {
            id: e.id,
            occurred_at: e.occurred_at,
            actor_kind: e.actor_kind,
            actor_id: e.actor_id,
            action: e.action,
            target_kind: e.target_kind,
            target_id: e.target_id,
            outcome: e.outcome.into(),
            source_ip: e.source_ip.map(|ip| ip.to_string()),
            details: e.details,
        }
    }
}

page_dto!(AuditPageDto, AuditEntryDto);

/// Entrée du journal de l'instance (actions de compte et d'instance, hors organisation) : mêmes
/// champs qu'une entrée du journal d'une organisation.
impl From<InstanceAuditEntry> for AuditEntryDto {
    fn from(e: InstanceAuditEntry) -> Self {
        Self {
            id: e.id,
            occurred_at: e.occurred_at,
            actor_kind: e.actor_kind,
            actor_id: e.actor_id,
            action: e.action,
            target_kind: e.target_kind,
            target_id: e.target_id,
            outcome: e.outcome.into(),
            source_ip: e.source_ip.map(|ip| ip.to_string()),
            details: e.details,
        }
    }
}

/// Filtres du journal d'audit.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AuditQuery {
    /// Action exacte (`machine.disable`) ou famille terminée par un point (`machine.`).
    pub action: Option<String>,
    pub actor_id: Option<String>,
    pub target_kind: Option<String>,
    pub target_id: Option<String>,
    pub outcome: Option<OutcomeDto>,
    /// Début (RFC 3339, inclus).
    pub since: Option<String>,
    /// Fin (RFC 3339, exclue).
    pub until: Option<String>,
    /// Canal : `mcp` pour les seules entrées des agents IA (`details.via`). Sans effet sur le
    /// journal de l'instance.
    pub via: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u64>,
}

// ---------------------------------------------------------------- accès des agents IA

/// Accès des agents IA (serveur MCP) à l'organisation : tout désactivé par défaut. Réponse de
/// `GET /ai-access` et de `PUT /ai-access`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct AiAccessDto {
    /// Lecture du parc par le serveur MCP.
    pub enabled: bool,
    /// Propositions d'actions par les agents, chacune validée par un humain dans la console
    /// (exige `enabled`).
    pub actions_enabled: bool,
    /// Dépannage visuel (réservé, exige `actions_enabled`).
    pub desktop_enabled: bool,
}

/// Changement des réglages d'accès des agents IA. Un réglage absent garde sa valeur, sauf qu'une
/// lecture coupée coupe les actions, et des actions coupées le dépannage visuel ; une combinaison
/// explicite incohérente est refusée (400).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, ToSchema)]
pub struct AiAccessUpdateDto {
    pub enabled: bool,
    #[serde(default)]
    pub actions_enabled: Option<bool>,
    #[serde(default)]
    pub desktop_enabled: Option<bool>,
}

// ---------------------------------------------------------------- listes d'IP

/// Entrée de la liste d'IP de l'organisation.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct IpEntryDto {
    pub id: Uuid,
    /// CIDR normalisé, ex. `198.51.100.0/24` ou `203.0.113.7/32`.
    pub cidr: String,
    pub label: String,
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    pub created_by: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// Faux si l'entrée a expiré.
    pub active: bool,
}

impl From<IpEntry> for IpEntryDto {
    fn from(e: IpEntry) -> Self {
        let active = e.expires_at.is_none_or(|at| at > OffsetDateTime::now_utc());
        Self {
            id: e.id.0,
            cidr: e.cidr.to_string(),
            label: e.label,
            expires_at: e.expires_at,
            created_by: e.created_by,
            created_at: e.created_at,
            active,
        }
    }
}

/// Liste d'IP de l'organisation, avec ce qu'elle décide pour l'appelant.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct IpAllowlistDto {
    pub items: Vec<IpEntryDto>,
    pub next_offset: Option<u64>,
    /// Faux si l'organisation n'a aucune entrée : la console n'est alors pas restreinte (à afficher
    /// en clair, R11).
    pub restricted: bool,
    pub client_ip: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewIpEntryDto {
    /// CIDR (`10.0.0.0/24`, `2001:db8::/32`) ou adresse seule ; bits d'hôte non nuls refusés.
    pub cidr: String,
    pub label: String,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
}

/// Modification d'une entrée : seuls les champs présents changent. `clear_expiration` retire
/// l'expiration.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct IpEntryPatchDto {
    /// Nouveau CIDR (même validation qu'à l'ajout) ; l'audit garde l'ancien.
    pub cidr: Option<String>,
    pub label: Option<String>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    #[serde(default)]
    pub clear_expiration: bool,
}

// ---------------------------------------------------------------- terminal interactif

/// Ouverture d'un terminal interactif (lot 2, mode B de l'annexe C.6).
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewTerminalSessionDto {
    /// Interpréteur : `powershell` ou `cmd` sous Windows, `sh` ou `bash` sous Linux.
    pub shell: ShellDto,
    /// Obligatoire : jamais de contexte implicite.
    pub context: ExecContextDto,
    /// Colonnes du terminal (1 à 1000).
    pub cols: u16,
    /// Lignes du terminal (1 à 1000).
    pub rows: u16,
}

/// Accès d'un spectateur à une session : de quoi ouvrir la jambe spectateur du relais.
///
/// Le navigateur ouvre un WebSocket sur `path` (même origine que l'API), en offrant les
/// sous-protocoles `subprotocol` et `rmm.bearer.<jeton Better Auth>` ; il envoie d'abord, en texte,
/// `{"relay_protocol_version", "session_id", "role": "viewer", "token"}`, puis échange des trames
/// binaires du relais (`crates/server-relay/README.md`).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ViewerAccessDto {
    pub session_id: Uuid,
    /// Jeton à usage unique de la jambe spectateur, lié à cette session.
    pub token: String,
    /// Délai, en secondes, pour présenter le jeton.
    pub expires_in_secs: u64,
    /// Chemin du WebSocket de la jambe spectateur, sous l'origine de l'API.
    pub path: String,
    /// Sous-protocole WebSocket à offrir (`rmm.relay.v1`).
    pub subprotocol: String,
    pub relay_protocol_version: u16,
    /// Terminal : le contenu de la session est enregistré (ADR 0024) ; la console l'annonce par un
    /// bandeau. Absent pour les autres natures de session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recorded: Option<bool>,
}

/// Session de terminal ouverte : l'ordre d'ouverture est parti vers l'agent.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TerminalSessionDto {
    pub session_id: Uuid,
    pub machine_id: Uuid,
    pub shell: ShellDto,
    pub context: ExecContextDto,
    pub viewer: ViewerAccessDto,
    /// Le contenu de la session est enregistré (réglage de l'organisation, ADR 0024).
    pub recorded: bool,
}

// ---------------------------------------------------------------- bureau distant

/// Session de bureau distant ouverte, ou rejointe si elle l'était déjà sur cette machine.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DesktopSessionDto {
    pub session_id: Uuid,
    pub machine_id: Uuid,
    /// Consentement demandé à l'utilisateur du poste (mode du groupe de la machine, S9).
    pub consent_mode: ConsentModeDto,
    /// Vrai si la session était déjà ouverte par un autre technicien : ce spectateur la rejoint.
    pub joined: bool,
    /// Session en **vue seule** (ADR 0020) : aucune entrée ne part vers le poste. Une session
    /// rejointe garde le mode choisi par celui qui l'a ouverte.
    pub view_only: bool,
    pub viewer: ViewerAccessDto,
}

/// Ouverture d'une session de bureau.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct OpenDesktopQuery {
    /// `true` : **voir seulement** (ADR 0020). L'agent n'applique aucune entrée et l'annonce à
    /// l'utilisateur ; le relais n'en transmet aucune. Défaut : prise en main.
    pub view_only: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_capacite_a_un_nom_stable() {
        let names: Vec<String> = Capability::ALL
            .into_iter()
            .map(|c| {
                serde_json::to_value(CapabilityDto::from(c))
                    .expect("json")
                    .as_str()
                    .expect("chaîne")
                    .to_owned()
            })
            .collect();
        assert_eq!(names.len(), 20);
        assert!(names.contains(&"read_security_log".to_owned()));
        assert!(names.contains(&"manage_download_page".to_owned()));
        assert!(names.contains(&"manage_features".to_owned()));
        let mut unique = names.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), names.len());
    }

    #[test]
    fn une_date_de_requete_se_lit_en_rfc3339() {
        assert!(parse_time("since", Some("2026-11-26T10:00:00Z")).is_ok());
        assert!(parse_time("since", Some("hier")).is_err());
        assert_eq!(parse_time("since", None).ok(), Some(None));
    }
}
