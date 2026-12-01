//! Inventaire complet du lot 1 sous Linux, lu dans les fichiers du système (aucun outil externe sauf
//! `rpm` pour la liste des paquets RPM, dont la base n'a pas de format texte).
//!
//! | Rubrique | Source |
//! |---|---|
//! | distribution, version | `/etc/os-release` |
//! | noyau | `/proc/sys/kernel/osrelease` |
//! | fabricant, modèle, n° de série | `/sys/class/dmi/id/*` (x86), `/proc/device-tree/*` (ARM) |
//! | processeur, mémoire | `/proc/cpuinfo`, `/proc/meminfo` |
//! | disques montés | `/proc/self/mountinfo` + `statvfs` |
//! | interfaces, MAC, adresses | `getifaddrs` |
//! | utilisateurs connectés | `/run/utmp`, puis les sessions de `systemd-logind` |
//! | heure de démarrage | `btime` de `/proc/stat` |
//! | logiciels installés | `/var/lib/dpkg/status`, ou `rpm -qa` |
//!
//! Une rubrique illisible est laissée vide (et journalisée) plutôt que de faire échouer tout
//! l'inventaire ; seule l'absence d'interfaces réseau est une erreur (le poste ne serait pas joignable).

pub mod disks;
pub mod hardware;
pub mod network;
pub mod software;
pub mod users;

use rmm_protocol::handshake::{Arch, OsFamily};
use rmm_protocol::inventory::{Inventory, OsInfo};
use time::OffsetDateTime;

use crate::os_release::OsRelease;

/// Échec de l'inventaire.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct InventoryError(pub String);

/// Collecte l'inventaire du poste (bloquant : à lancer hors du moteur asynchrone).
pub fn collect(arch: Arch) -> Result<Inventory, InventoryError> {
    let release = OsRelease::read();
    let software = match software::installed() {
        Ok(list) => list,
        Err(error) => {
            tracing::warn!(%error, "liste des paquets installés illisible");
            Vec::new()
        }
    };
    Ok(Inventory {
        collected_at: OffsetDateTime::now_utc(),
        hostname: hostname(),
        domain: domain(),
        os: OsInfo {
            family: OsFamily::Linux,
            name: release.name.clone().unwrap_or_else(|| "Linux".to_owned()),
            version: release
                .version
                .clone()
                .or_else(|| release.version_id.clone())
                .unwrap_or_default(),
            build: kernel_release(),
            arch,
        },
        hardware: hardware::collect(),
        disks: disks::mounted(),
        network: network::interfaces().map_err(InventoryError)?,
        logged_on_users: users::logged_on(),
        boot_time: boot_time(),
        software,
        mobile: None,
    })
}

/// Nom court du poste.
pub fn hostname() -> String {
    ["/proc/sys/kernel/hostname", "/etc/hostname"]
        .iter()
        .find_map(|path| read_trimmed(path))
        .unwrap_or_else(|| "inconnu".to_owned())
}

/// Domaine NIS/YP s'il est posé (`(none)` sinon) ; le domaine DNS n'est pas déduit.
fn domain() -> Option<String> {
    read_trimmed("/proc/sys/kernel/domainname").filter(|domain| domain != "(none)")
}

/// Version du noyau (`uname -r`).
pub fn kernel_release() -> String {
    read_trimmed("/proc/sys/kernel/osrelease").unwrap_or_default()
}

fn boot_time() -> Option<OffsetDateTime> {
    let stat = std::fs::read_to_string("/proc/stat").ok()?;
    parse_boot_time(&stat)
}

fn parse_boot_time(stat: &str) -> Option<OffsetDateTime> {
    let seconds = stat
        .lines()
        .find_map(|line| line.strip_prefix("btime "))?
        .trim()
        .parse::<i64>()
        .ok()?;
    OffsetDateTime::from_unix_timestamp(seconds).ok()
}

/// Contenu d'un fichier sans ses blancs ; `None` s'il est absent, illisible ou vide.
pub(crate) fn read_trimmed(path: &str) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|text| {
            text.trim_matches(|c: char| c.is_whitespace() || c == '\0')
                .to_owned()
        })
        .filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_heure_de_demarrage_vient_de_btime() {
        let stat = "cpu  1 2 3\nbtime 1764150000\nprocesses 42\n";
        assert_eq!(
            parse_boot_time(stat).map(OffsetDateTime::unix_timestamp),
            Some(1_764_150_000)
        );
        assert_eq!(parse_boot_time("cpu 1\n"), None);
    }

    #[test]
    fn l_inventaire_reel_est_coherent() {
        let arch = match std::env::consts::ARCH {
            "aarch64" => Arch::Aarch64,
            _ => Arch::X86_64,
        };
        let inventory = collect(arch).expect("inventaire");
        assert!(!inventory.hostname.is_empty());
        assert_eq!(inventory.os.family, OsFamily::Linux);
        assert!(!inventory.os.build.is_empty(), "version du noyau attendue");
        assert!(inventory.boot_time.is_some(), "btime attendu");
        let hardware = inventory.hardware.expect("matériel");
        assert!(hardware.cpu_threads >= 1);
        assert!(hardware.cpu_cores >= 1 && hardware.cpu_cores <= hardware.cpu_threads);
        assert!(hardware.memory_bytes > 0);
        assert!(
            inventory
                .network
                .iter()
                .flat_map(|interface| &interface.addresses)
                .any(std::net::IpAddr::is_loopback),
            "l'interface de bouclage doit apparaître : {:?}",
            inventory.network
        );
    }
}
