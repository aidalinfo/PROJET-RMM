//! Formes échangées pour l'usage facturable de l'organisation (ADR 0035 § 5, #109).

use std::collections::BTreeMap;

use rmm_server_core::repo::usage::{DailyDeviceUsage, DeviceUsage};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// Jours d'historique rendus sans précision.
pub const DEFAULT_USAGE_DAYS: u16 = 31;
/// Jours d'historique rendus au plus : une année et un mois.
pub const MAX_USAGE_DAYS: u16 = 400;

/// Paramètres de l'usage facturable.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BillingUsageQuery {
    /// Jours d'historique, aujourd'hui compris (1 à 400, 31 par défaut).
    pub days: Option<u16>,
}

/// Nombre d'appareils facturables : machines du parc ni supprimées ni désactivées.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct DeviceUsageDto {
    pub devices: u64,
    /// Répartition par système (`windows`, `linux`, `macos`, `android`, `unknown`).
    pub by_os: BTreeMap<String, u64>,
}

/// Relevé d'un jour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct DailyDeviceUsageDto {
    /// Jour du relevé (UTC), `AAAA-MM-JJ`.
    #[schema(format = Date)]
    pub day: String,
    pub devices: u64,
    /// Répartition par système (`windows`, `linux`, `macos`, `android`, `unknown`).
    pub by_os: BTreeMap<String, u64>,
}

/// Usage facturable de l'organisation. Une mesure : elle ne limite rien.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct BillingUsageDto {
    /// L'organisation entre-t-elle dans le relevé facturable ? Faux pour l'organisation interne et
    /// pour une organisation sans facturation : `current` est alors absent et `history` vide.
    pub tracked: bool,
    /// Compte à l'instant de la requête, non enregistré.
    pub current: Option<DeviceUsageDto>,
    /// Relevés quotidiens, du plus ancien au plus récent. Un jour absent n'a pas été relevé.
    pub history: Vec<DailyDeviceUsageDto>,
}

impl From<DeviceUsage> for DeviceUsageDto {
    fn from(usage: DeviceUsage) -> Self {
        Self {
            devices: usage.devices,
            by_os: usage.by_os,
        }
    }
}

impl From<DailyDeviceUsage> for DailyDeviceUsageDto {
    fn from(daily: DailyDeviceUsage) -> Self {
        Self {
            day: daily.day.to_string(),
            devices: daily.usage.devices,
            by_os: daily.usage.by_os,
        }
    }
}
