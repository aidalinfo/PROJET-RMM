//! Inventaire d'un poste (lot 0 : minimal ; lot 1 : complet).

use std::net::IpAddr;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::handshake::{Arch, OsFamily};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inventory {
    #[serde(with = "time::serde::rfc3339")]
    pub collected_at: OffsetDateTime,
    pub hostname: String,
    /// Domaine Active Directory ou groupe de travail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    pub os: OsInfo,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardware: Option<HardwareInfo>,
    #[serde(default)]
    pub disks: Vec<DiskInfo>,
    #[serde(default)]
    pub network: Vec<NetworkInterface>,
    /// Utilisateurs ayant une session interactive ouverte.
    #[serde(default)]
    pub logged_on_users: Vec<String>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub boot_time: Option<OffsetDateTime>,
    #[serde(default)]
    pub software: Vec<InstalledSoftware>,
    /// Informations propres aux téléphones et tablettes (Android, ADR 0020). Absent des autres
    /// systèmes et des agents antérieurs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mobile: Option<MobileInfo>,
}

/// État d'un téléphone ou d'une tablette, tel que l'agent le lit. Chaque champ est facultatif :
/// le système peut en refuser la lecture.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileInfo {
    /// Charge de la batterie, de 0 à 100.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battery_percent: Option<u8>,
    /// Batterie en charge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charging: Option<bool>,
    /// Niveau du correctif de sécurité Android, ex. « 2026-11-01 ».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_patch: Option<String>,
    /// Réseau utilisé, ex. « wifi », « cellular ».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<String>,
    /// Nom de l'appareil donné par l'utilisateur.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsInfo {
    pub family: OsFamily,
    /// Nom commercial, ex. « Windows 11 Pro ».
    pub name: String,
    /// Version, ex. « 24H2 » ou « 12 (bookworm) ».
    pub version: String,
    /// Numéro de build ou version du noyau.
    pub build: String,
    pub arch: Arch,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manufacturer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial_number: Option<String>,
    pub cpu_model: String,
    pub cpu_cores: u32,
    pub cpu_threads: u32,
    pub memory_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskInfo {
    /// Lettre de lecteur ou point de montage.
    pub mount_point: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_system: Option<String>,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkInterface {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mac_address: Option<String>,
    #[serde(default)]
    pub addresses: Vec<IpAddr>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledSoftware {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    /// Date d'installation déclarée par l'installeur (format libre selon le système).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_date: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_inventaire_minimal_du_lot_0_se_lit() {
        let json = serde_json::json!({
            "collected_at": "2026-11-26T10:00:00Z",
            "hostname": "PC-COMPTA-01",
            "os": {
                "family": "windows",
                "name": "Windows 11 Pro",
                "version": "24H2",
                "build": "26100.2314",
                "arch": "x86_64"
            },
            "network": [{"name": "Ethernet", "addresses": ["192.168.1.20", "fe80::1"]}]
        });
        let inventory: Inventory = serde_json::from_value(json).expect("lecture");
        assert_eq!(inventory.hostname, "PC-COMPTA-01");
        assert_eq!(inventory.os.family, OsFamily::Windows);
        assert_eq!(inventory.network[0].addresses.len(), 2);
        assert!(inventory.software.is_empty());
        let again = serde_json::to_value(&inventory).expect("json");
        assert_eq!(
            serde_json::from_value::<Inventory>(again).expect("relecture"),
            inventory
        );
        assert_eq!(inventory.mobile, None);
        // Sans état de téléphone, l'inventaire s'écrit comme avant.
        let written = serde_json::to_value(&inventory).expect("json");
        assert!(written.get("mobile").is_none());
    }

    #[test]
    fn un_inventaire_android_porte_l_etat_du_telephone() {
        let json = serde_json::json!({
            "collected_at": "2026-12-01T10:00:00Z",
            "hostname": "pixel-8",
            "os": {
                "family": "android",
                "name": "Android",
                "version": "15",
                "build": "AP4A.250105.002",
                "arch": "aarch64"
            },
            "mobile": {
                "battery_percent": 82,
                "charging": false,
                "security_patch": "2026-11-01",
                "network": "wifi",
                "device_name": "Téléphone de Lucie"
            }
        });
        let inventory: Inventory = serde_json::from_value(json.clone()).expect("lecture");
        assert_eq!(inventory.os.family, OsFamily::Android);
        let mobile = inventory.mobile.clone().expect("état du téléphone");
        assert_eq!(mobile.battery_percent, Some(82));
        assert_eq!(mobile.charging, Some(false));
        assert_eq!(mobile.security_patch.as_deref(), Some("2026-11-01"));
        let written = serde_json::to_value(&inventory).expect("json");
        assert_eq!(written["mobile"], json["mobile"]);
        assert_eq!(written["os"]["family"], "android");
        assert_eq!(
            serde_json::from_value::<Inventory>(written).expect("relecture"),
            inventory
        );
        assert_eq!(
            serde_json::to_value(OsFamily::Android).expect("json"),
            "android"
        );

        // Tous les champs sont facultatifs : un téléphone qui ne dit rien donne un objet vide.
        let empty: MobileInfo = serde_json::from_value(serde_json::json!({})).expect("lecture");
        assert_eq!(empty, MobileInfo::default());
        assert_eq!(
            serde_json::to_value(&empty).expect("json"),
            serde_json::json!({})
        );
        // Une charge hors de l'octet est illisible.
        assert!(
            serde_json::from_value::<MobileInfo>(serde_json::json!({"battery_percent": 300}))
                .is_err()
        );
    }
}
