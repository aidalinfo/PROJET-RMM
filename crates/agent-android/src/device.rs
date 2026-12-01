//! Description du téléphone, lue par l'application Java (`Build`, batterie, stockage, réseau) et
//! remise au cœur en JSON : nom annoncé à chaque connexion, inventaire réduit (ADR 0020 : modèle,
//! version d'Android, batterie, stockage, réseau, correctif de sécurité).

use rmm_protocol::handshake::{Arch, OsFamily};
use rmm_protocol::inventory::{DiskInfo, HardwareInfo, Inventory, MobileInfo, OsInfo};
use serde::Deserialize;
use time::OffsetDateTime;

/// Ce que Java sait du téléphone. Chaque champ est facultatif : le système peut en refuser la
/// lecture, et une version de l'application peut en envoyer plus ou moins.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct DeviceInfo {
    /// `Build.MANUFACTURER`.
    pub manufacturer: Option<String>,
    /// `Build.MODEL`.
    pub model: Option<String>,
    /// Nom donné par l'utilisateur (`Settings.Global.DEVICE_NAME`).
    pub device_name: Option<String>,
    /// `Build.VERSION.RELEASE` (ex. « 15 »).
    pub release: Option<String>,
    /// `Build.VERSION.SDK_INT`.
    pub sdk: Option<u32>,
    /// `Build.DISPLAY` (numéro de build).
    pub build: Option<String>,
    /// `Build.VERSION.SECURITY_PATCH` (ex. « 2026-11-01 »).
    pub security_patch: Option<String>,
    /// `Build.SOC_MODEL` ou `Build.HARDWARE`.
    pub soc: Option<String>,
    pub cpu_cores: Option<u32>,
    pub memory_bytes: Option<u64>,
    pub storage_total_bytes: Option<u64>,
    pub storage_free_bytes: Option<u64>,
    pub battery_percent: Option<u8>,
    pub charging: Option<bool>,
    /// « wifi », « cellular », « ethernet » ou absent (hors ligne).
    pub network: Option<String>,
}

fn non_empty(value: Option<&String>) -> Option<&str> {
    value.map(|s| s.trim()).filter(|s| !s.is_empty())
}

impl DeviceInfo {
    /// Lit le JSON envoyé par Java.
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    /// Nom annoncé au serveur : celui de l'utilisateur, sinon fabricant et modèle.
    pub fn hostname(&self) -> String {
        if let Some(name) = non_empty(self.device_name.as_ref()) {
            return name.to_owned();
        }
        match (
            non_empty(self.manufacturer.as_ref()),
            non_empty(self.model.as_ref()),
        ) {
            (Some(maker), Some(model))
                if model.to_lowercase().starts_with(&maker.to_lowercase()) =>
            {
                model.to_owned()
            }
            (Some(maker), Some(model)) => format!("{maker} {model}"),
            (None, Some(model)) => model.to_owned(),
            _ => "android".to_owned(),
        }
    }

    /// Version annoncée (ex. « 15 »).
    pub fn os_version(&self) -> String {
        non_empty(self.release.as_ref())
            .unwrap_or("inconnue")
            .to_owned()
    }

    /// Inventaire réduit d'un téléphone.
    pub fn inventory(&self, arch: Arch) -> Inventory {
        let hardware = HardwareInfo {
            manufacturer: non_empty(self.manufacturer.as_ref()).map(str::to_owned),
            model: non_empty(self.model.as_ref()).map(str::to_owned),
            serial_number: None,
            cpu_model: non_empty(self.soc.as_ref()).unwrap_or_default().to_owned(),
            cpu_cores: self.cpu_cores.unwrap_or(0),
            cpu_threads: self.cpu_cores.unwrap_or(0),
            memory_bytes: self.memory_bytes.unwrap_or(0),
        };
        let disks = match (self.storage_total_bytes, self.storage_free_bytes) {
            (Some(total), Some(free)) if total > 0 => vec![DiskInfo {
                mount_point: "/data".to_owned(),
                file_system: None,
                total_bytes: total,
                free_bytes: free.min(total),
            }],
            _ => Vec::new(),
        };
        let build = match (non_empty(self.build.as_ref()), self.sdk) {
            (Some(build), Some(sdk)) => format!("{build} (API {sdk})"),
            (Some(build), None) => build.to_owned(),
            (None, Some(sdk)) => format!("API {sdk}"),
            (None, None) => String::new(),
        };
        Inventory {
            collected_at: OffsetDateTime::now_utc(),
            hostname: self.hostname(),
            domain: None,
            os: OsInfo {
                family: OsFamily::Android,
                name: "Android".to_owned(),
                version: self.os_version(),
                build,
                arch,
            },
            hardware: Some(hardware),
            disks,
            network: Vec::new(),
            logged_on_users: Vec::new(),
            boot_time: None,
            software: Vec::new(),
            mobile: Some(MobileInfo {
                battery_percent: self.battery_percent.map(|p| p.min(100)),
                charging: self.charging,
                security_patch: non_empty(self.security_patch.as_ref()).map(str::to_owned),
                network: non_empty(self.network.as_ref()).map(str::to_owned),
                device_name: non_empty(self.device_name.as_ref()).map(str::to_owned),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_json_de_java_donne_l_inventaire_du_telephone() {
        let info = DeviceInfo::from_json(
            r#"{"manufacturer":"Google","model":"Pixel 8","device_name":"Téléphone de Lucie",
                "release":"15","sdk":35,"build":"AP4A.250105.002","security_patch":"2026-11-01",
                "soc":"Tensor G3","cpu_cores":9,"memory_bytes":8000000000,
                "storage_total_bytes":128000000000,"storage_free_bytes":40000000000,
                "battery_percent":82,"charging":false,"network":"wifi","inconnu":1}"#,
        )
        .expect("lecture");
        let inventory = info.inventory(Arch::Aarch64);
        assert_eq!(inventory.hostname, "Téléphone de Lucie");
        assert_eq!(inventory.os.family, OsFamily::Android);
        assert_eq!(inventory.os.version, "15");
        assert_eq!(inventory.os.build, "AP4A.250105.002 (API 35)");
        let hardware = inventory.hardware.as_ref().expect("matériel");
        assert_eq!(hardware.model.as_deref(), Some("Pixel 8"));
        assert_eq!(hardware.cpu_model, "Tensor G3");
        assert_eq!(inventory.disks[0].free_bytes, 40_000_000_000);
        let mobile = inventory.mobile.as_ref().expect("téléphone");
        assert_eq!(mobile.battery_percent, Some(82));
        assert_eq!(mobile.charging, Some(false));
        assert_eq!(mobile.security_patch.as_deref(), Some("2026-11-01"));
        assert_eq!(mobile.network.as_deref(), Some("wifi"));
        // L'inventaire passe par le protocole sans perte.
        let json = serde_json::to_value(&inventory).expect("json");
        assert_eq!(json["os"]["family"], "android");
        assert_eq!(json["mobile"]["battery_percent"], 82);
    }

    #[test]
    fn un_telephone_qui_ne_dit_rien_reste_annoncable() {
        let info = DeviceInfo::from_json("{}").expect("lecture");
        assert_eq!(info.hostname(), "android");
        assert_eq!(info.os_version(), "inconnue");
        let inventory = info.inventory(Arch::X86_64);
        assert!(inventory.disks.is_empty());
        assert_eq!(inventory.mobile, Some(MobileInfo::default()));
    }

    #[test]
    fn le_nom_annonce_evite_les_repetitions() {
        let named = |maker: &str, model: &str| DeviceInfo {
            manufacturer: Some(maker.into()),
            model: Some(model.into()),
            device_name: Some("  ".into()),
            ..DeviceInfo::default()
        };
        assert_eq!(named("samsung", "SM-S921B").hostname(), "samsung SM-S921B");
        assert_eq!(named("Google", "google Pixel").hostname(), "google Pixel");
    }
}
