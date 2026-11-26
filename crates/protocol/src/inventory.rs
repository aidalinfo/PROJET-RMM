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
    }
}
