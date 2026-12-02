//! Formes échangées pour les interrupteurs des fonctionnalités de l'organisation (ADR 0026).

use rmm_server_core::OrgFeatures;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Interrupteurs de l'organisation, tous activés par défaut. Une fonctionnalité coupée est retirée
/// à tous les rôles, owner compris. Réponse de `GET /features` et de `PUT /features`, corps de
/// `PUT /features` (tous les champs exigés).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct OrgFeaturesDto {
    /// Prise en main du bureau, dépannage visuel des agents IA compris (`remote_control`).
    pub remote_control: bool,
    /// Terminal interactif (`open_terminal`).
    pub terminal: bool,
    /// Commandes ponctuelles et bibliothèque de scripts (`run_commands`, `manage_scripts`).
    pub scripts: bool,
    /// Transfert de fichiers (`transfer_files`).
    pub files: bool,
    /// Paquets et correctifs (`manage_packages`, `install_patches`).
    pub packages: bool,
    /// Journaux d'événements, *Security* compris (`read_event_logs`, `read_security_log`).
    pub event_logs: bool,
}

impl From<OrgFeatures> for OrgFeaturesDto {
    fn from(features: OrgFeatures) -> Self {
        Self {
            remote_control: features.remote_control,
            terminal: features.terminal,
            scripts: features.scripts,
            files: features.files,
            packages: features.packages,
            event_logs: features.event_logs,
        }
    }
}

impl From<OrgFeaturesDto> for OrgFeatures {
    fn from(dto: OrgFeaturesDto) -> Self {
        Self {
            remote_control: dto.remote_control,
            terminal: dto.terminal,
            scripts: dto.scripts,
            files: dto.files,
            packages: dto.packages,
            event_logs: dto.event_logs,
        }
    }
}
