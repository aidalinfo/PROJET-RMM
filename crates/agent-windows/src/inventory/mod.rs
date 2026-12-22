//! Inventaire du poste (CDC lot 0 : nom, OS, version, adresses ; lot 1 : inventaire complet).
//!
//! Sources, sans WMI (pas de COM dans le processus du service) :
//! - registre `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion` : nom, version, build de l'OS ;
//! - registre `…\CurrentVersion\Uninstall`, vues 64 **et** 32 bits : logiciels installés ;
//! - table SMBIOS (`GetSystemFirmwareTable('RSMB')`, structure de type 1) : fabricant, modèle,
//!   numéro de série ;
//! - `GetLogicalProcessorInformationEx`, `GlobalMemoryStatusEx`, registre `CentralProcessor\0` :
//!   processeur et mémoire ;
//! - `GetComputerNameExW`, `NetGetJoinInformation` : nom, domaine ou groupe de travail ;
//! - `GetLogicalDriveStringsW`, `GetDiskFreeSpaceExW` : disques fixes ;
//! - `GetAdaptersAddresses` : interfaces et adresses ;
//! - `WTSEnumerateSessionsW` : utilisateurs connectés ; `GetTickCount64` : heure de démarrage.
//!
//! Les fonctions de ce module analysent ce que rendent ces API ; elles sont portables et testées
//! sous Linux. La collecte elle-même est dans `native` (Windows seulement).

#[cfg(windows)]
mod native;
#[cfg(windows)]
mod registry;
pub mod smbios;
pub mod software;

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use rmm_protocol::handshake::Arch;
use time::OffsetDateTime;

use crate::SystemError;

#[cfg(windows)]
pub use native::{collect, describe, hostname, network};

/// Valeur d'une source de l'inventaire, ou sa valeur vide si elle est illisible : l'échec est
/// journalisé en WARN (fonction système et code), les autres sources sont lues quand même.
#[cfg_attr(not(windows), allow(dead_code))]
fn read_or_default<T: Default>(source: &'static str, read: Result<T, SystemError>) -> T {
    read.unwrap_or_else(|error| {
        tracing::warn!(source, %error, "source de l'inventaire illisible");
        T::default()
    })
}

/// Premier build de Windows 11 : le registre y garde un `ProductName` « Windows 10 … ».
const FIRST_WINDOWS_11_BUILD: u32 = 22_000;

/// Nom commercial de l'OS à partir de `ProductName` et du numéro de build.
pub fn os_name(product_name: &str, build: u32) -> String {
    let name = product_name.trim();
    if build >= FIRST_WINDOWS_11_BUILD && name.starts_with("Windows 10") {
        format!("Windows 11{}", &name["Windows 10".len()..])
    } else if name.is_empty() {
        "Windows".to_owned()
    } else {
        name.to_owned()
    }
}

/// Version affichée (`DisplayVersion`, ex. « 24H2 »), à défaut `ReleaseId` (ex. « 2009 »).
pub fn os_version(display_version: Option<&str>, release_id: Option<&str>) -> String {
    [display_version, release_id]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|value| !value.is_empty())
        .unwrap_or_default()
        .to_owned()
}

/// Build complet, `CurrentBuild.UBR` (ex. « 26100.2314 »).
pub fn os_build(current_build: &str, ubr: Option<u32>) -> String {
    let build = current_build.trim();
    match ubr {
        Some(ubr) if !build.is_empty() => format!("{build}.{ubr}"),
        _ => build.to_owned(),
    }
}

/// Architecture du binaire de l'agent.
pub fn current_arch() -> Option<Arch> {
    match std::env::consts::ARCH {
        "x86_64" => Some(Arch::X86_64),
        "aarch64" => Some(Arch::Aarch64),
        _ => None,
    }
}

/// Adresse MAC au format `aa:bb:cc:dd:ee:ff` ; `None` si absente ou nulle.
pub fn format_mac(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() || bytes.iter().all(|&byte| byte == 0) {
        return None;
    }
    Some(
        bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<Vec<_>>()
            .join(":"),
    )
}

/// Famille d'adresse Windows : `AF_INET`.
const AF_INET: u16 = 2;
/// Famille d'adresse Windows : `AF_INET6`.
const AF_INET6: u16 = 23;

/// Adresse IP d'une structure `SOCKADDR_IN` ou `SOCKADDR_IN6` brute (petit-boutiste pour la
/// famille, ordre réseau pour l'adresse).
pub fn parse_sockaddr(bytes: &[u8]) -> Option<IpAddr> {
    let family = u16::from_le_bytes([*bytes.first()?, *bytes.get(1)?]);
    match family {
        AF_INET => {
            let octets: [u8; 4] = bytes.get(4..8)?.try_into().ok()?;
            Some(IpAddr::V4(Ipv4Addr::from(octets)))
        }
        AF_INET6 => {
            let octets: [u8; 16] = bytes.get(8..24)?.try_into().ok()?;
            Some(IpAddr::V6(Ipv6Addr::from(octets)))
        }
        _ => None,
    }
}

/// Heure de démarrage à partir de l'heure courante et du temps écoulé depuis le démarrage.
pub fn boot_time(now: OffsetDateTime, uptime: Duration) -> Option<OffsetDateTime> {
    now.checked_sub(time::Duration::try_from(uptime).ok()?)
}

/// Utilisateur `DOMAINE\nom`, ou `nom` sans domaine ; `None` si le nom est vide.
pub fn qualified_user(domain: &str, user: &str) -> Option<String> {
    let user = user.trim();
    if user.is_empty() {
        return None;
    }
    let domain = domain.trim();
    Some(if domain.is_empty() {
        user.to_owned()
    } else {
        format!("{domain}\\{user}")
    })
}

/// Cœurs physiques et processeurs logiques, d'après le tampon rendu par
/// `GetLogicalProcessorInformationEx(RelationProcessorCore)`.
///
/// Chaque enregistrement : `Relationship` (u32), `Size` (u32), puis `PROCESSOR_RELATIONSHIP` :
/// `Flags` (u8), `EfficiencyClass` (u8), 20 octets réservés, `GroupCount` (u16), puis à l'offset 32
/// (aligné sur 8) `GroupCount` structures `GROUP_AFFINITY` de 16 octets (`Mask` sur 8 octets en
/// 64 bits, `Group`, réservé).
pub fn cpu_topology(buffer: &[u8]) -> (u32, u32) {
    const RELATION_PROCESSOR_CORE: u32 = 0;
    const HEADER: usize = 8;
    const GROUP_COUNT_OFFSET: usize = HEADER + 22;
    const GROUP_MASK_OFFSET: usize = HEADER + 24;
    const GROUP_AFFINITY_SIZE: usize = 16;

    let read_u32 = |offset: usize| -> Option<u32> {
        Some(u32::from_le_bytes(
            buffer.get(offset..offset + 4)?.try_into().ok()?,
        ))
    };
    let mut cores = 0u32;
    let mut threads = 0u32;
    let mut offset = 0usize;
    while let (Some(relation), Some(size)) = (read_u32(offset), read_u32(offset + 4)) {
        let size = size as usize;
        let Some(record) = buffer.get(offset..offset + size).filter(|_| size >= HEADER) else {
            break;
        };
        if relation == RELATION_PROCESSOR_CORE {
            cores += 1;
            let groups = record
                .get(GROUP_COUNT_OFFSET..GROUP_COUNT_OFFSET + 2)
                .map_or(0, |b| usize::from(u16::from_le_bytes([b[0], b[1]])));
            for group in 0..groups {
                let start = GROUP_MASK_OFFSET + group * GROUP_AFFINITY_SIZE;
                if let Some(mask) = record.get(start..start + 8) {
                    let mask = u64::from_le_bytes(mask.try_into().unwrap_or_default());
                    threads += mask.count_ones();
                }
            }
        }
        offset += size;
    }
    (cores, threads)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_source_illisible_rend_une_valeur_vide() {
        let failed = Err(SystemError::other("GetLogicalDriveStringsW", "essai"));
        assert!(read_or_default::<Vec<u8>>("disques", failed).is_empty());
        assert_eq!(read_or_default("mémoire", Ok(42u64)), 42);
    }

    #[test]
    fn windows_11_est_reconnu_malgre_le_registre() {
        assert_eq!(os_name("Windows 10 Pro", 26_100), "Windows 11 Pro");
        assert_eq!(
            os_name("Windows 10 Enterprise", 22_631),
            "Windows 11 Enterprise"
        );
        assert_eq!(os_name("Windows 10 Pro", 19_045), "Windows 10 Pro");
        assert_eq!(
            os_name("Windows Server 2022 Standard", 20_348),
            "Windows Server 2022 Standard"
        );
        assert_eq!(os_name(" ", 26_100), "Windows");
    }

    #[test]
    fn la_version_et_le_build_viennent_du_registre() {
        assert_eq!(os_version(Some("24H2"), Some("2009")), "24H2");
        assert_eq!(os_version(None, Some("1809")), "1809");
        assert_eq!(os_version(Some(""), None), "");
        assert_eq!(os_build("26100", Some(2314)), "26100.2314");
        assert_eq!(os_build("17763", None), "17763");
    }

    #[test]
    fn les_adresses_brutes_sont_lues() {
        let mut v4 = vec![2, 0, 0, 0, 192, 168, 1, 20];
        v4.extend_from_slice(&[0; 8]);
        assert_eq!(
            parse_sockaddr(&v4),
            Some("192.168.1.20".parse().expect("ip"))
        );
        let mut v6 = vec![23, 0, 0, 0, 0, 0, 0, 0];
        v6.extend_from_slice(&[0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
        v6.extend_from_slice(&[0; 4]);
        assert_eq!(parse_sockaddr(&v6), Some("fe80::1".parse().expect("ip")));
        assert_eq!(parse_sockaddr(&[2, 0, 0]), None);
        assert_eq!(parse_sockaddr(&[17, 0, 0, 0, 1, 2, 3, 4]), None);
    }

    #[test]
    fn l_adresse_mac_est_formatee() {
        assert_eq!(
            format_mac(&[0x00, 0x15, 0x5d, 0x01, 0x02, 0xab]).as_deref(),
            Some("00:15:5d:01:02:ab")
        );
        assert_eq!(format_mac(&[0; 6]), None);
        assert_eq!(format_mac(&[]), None);
    }

    #[test]
    fn l_heure_de_demarrage_se_deduit_du_temps_ecoule() {
        let now = time::macros::datetime!(2026-11-27 12:00:00 UTC);
        assert_eq!(
            boot_time(now, Duration::from_secs(3600)),
            Some(time::macros::datetime!(2026-11-27 11:00:00 UTC))
        );
    }

    #[test]
    fn l_utilisateur_est_qualifie_par_son_domaine() {
        assert_eq!(
            qualified_user("CORP", "alice").as_deref(),
            Some("CORP\\alice")
        );
        assert_eq!(qualified_user("", "bob").as_deref(), Some("bob"));
        assert_eq!(qualified_user("CORP", " "), None);
    }

    fn core_record(masks: &[u64]) -> Vec<u8> {
        let size = 32 + masks.len() * 16;
        let mut record = vec![0u8; size];
        record[0..4].copy_from_slice(&0u32.to_le_bytes());
        record[4..8].copy_from_slice(&(size as u32).to_le_bytes());
        record[30..32].copy_from_slice(&(masks.len() as u16).to_le_bytes());
        for (i, mask) in masks.iter().enumerate() {
            let start = 32 + i * 16;
            record[start..start + 8].copy_from_slice(&mask.to_le_bytes());
        }
        record
    }

    #[test]
    fn la_topologie_compte_coeurs_et_fils() {
        // 4 cœurs, dont 2 avec hyperthreading (2 processeurs logiques chacun).
        let mut buffer = Vec::new();
        buffer.extend(core_record(&[0b0011]));
        buffer.extend(core_record(&[0b1100]));
        buffer.extend(core_record(&[0b1_0000]));
        buffer.extend(core_record(&[0b10_0000]));
        assert_eq!(cpu_topology(&buffer), (4, 6));
        // Enregistrement tronqué : ignoré sans paniquer.
        let truncated = &buffer[..buffer.len() - 3];
        assert_eq!(cpu_topology(truncated), (3, 5));
        assert_eq!(cpu_topology(&[]), (0, 0));
    }
}
