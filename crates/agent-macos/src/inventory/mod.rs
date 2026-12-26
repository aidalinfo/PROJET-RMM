//! Inventaire complet du lot 1 sous macOS.
//!
//! | Rubrique | Source |
//! |---|---|
//! | version de macOS, build | `sw_vers` |
//! | modèle, n° de série | `system_profiler SPHardwareDataType -json` |
//! | processeur, cœurs, mémoire, démarrage | `sysctl` (`machdep.cpu.brand_string`, `hw.*`, `kern.boottime`) |
//! | disques montés | `mount` (volumes locaux visibles) + `statvfs` |
//! | interfaces, MAC, adresses | `getifaddrs` |
//! | utilisateurs connectés | utilisateur de la console (SystemConfiguration), puis `who` |
//! | applications | `Info.plist` des paquets `.app` de `/Applications` |
//! | paquets installés | `pkgutil --pkgs`, puis `pkgutil --pkg-info` pour chacun |
//!
//! Les outils sont lancés par [`command::Tools`] : sur le poste, les vrais programmes (avec un
//! délai) ; dans les tests, des sorties de référence relevées sur un Mac (`tests/fixtures/`). Une
//! rubrique illisible est laissée vide (et journalisée) plutôt que de faire échouer tout
//! l'inventaire ; seule l'absence d'interfaces réseau est une erreur (le poste ne serait pas
//! joignable).

pub mod command;
pub mod disks;
pub mod hardware;
pub mod network;
pub mod os;
pub mod software;
pub mod users;

use std::path::PathBuf;

use rmm_protocol::handshake::{Arch, OsFamily};
use rmm_protocol::inventory::{Inventory, OsInfo};
use time::OffsetDateTime;

use self::command::{SystemTools, Tools};

/// `sw_vers` du système.
pub const SW_VERS: &str = "/usr/bin/sw_vers";
/// `sysctl` du système.
pub const SYSCTL: &str = "/usr/sbin/sysctl";
/// `system_profiler` du système.
pub const SYSTEM_PROFILER: &str = "/usr/sbin/system_profiler";
/// `mount` du système (liste des montages sans argument).
pub const MOUNT: &str = "/sbin/mount";
/// `who` du système.
pub const WHO: &str = "/usr/bin/who";
/// `pkgutil` du système.
pub const PKGUTIL: &str = "/usr/sbin/pkgutil";
/// Répertoires d'applications parcourus.
pub const APPLICATION_DIRS: &[&str] = &["/Applications"];

/// Échec de l'inventaire.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct InventoryError(pub String);

/// D'où l'inventaire lit le poste.
pub struct Sources<'a> {
    pub tools: &'a dyn Tools,
    pub application_dirs: Vec<PathBuf>,
    /// Interfaces réseau (`getifaddrs` sur le poste).
    pub network: fn() -> Result<Vec<rmm_protocol::inventory::NetworkInterface>, String>,
    /// Mesure d'un point de montage (`statvfs` sur le poste).
    pub measure: fn(&disks::Mount) -> Option<rmm_protocol::inventory::DiskInfo>,
    /// Utilisateur de la console ([`crate::session::console_user`] sur le poste).
    pub console_user: fn(&dyn Tools) -> Option<String>,
}

impl Sources<'static> {
    /// Le poste réel.
    pub fn system() -> Self {
        Sources {
            tools: &SystemTools,
            application_dirs: APPLICATION_DIRS.iter().map(PathBuf::from).collect(),
            network: network::interfaces,
            measure: disks::measure,
            console_user: |_| crate::session::console_user().map(|user| user.name),
        }
    }
}

/// Collecte l'inventaire du poste (bloquant : à lancer hors du moteur asynchrone).
pub fn collect(arch: Arch) -> Result<Inventory, InventoryError> {
    collect_from(&Sources::system(), arch)
}

/// Collecte l'inventaire depuis `sources`.
pub fn collect_from(sources: &Sources<'_>, arch: Arch) -> Result<Inventory, InventoryError> {
    let tools = sources.tools;
    let release = tools
        .output(SW_VERS, &[])
        .map(|text| os::parse_sw_vers(&text))
        .unwrap_or_default();
    let sysctl = tools
        .output(SYSCTL, hardware::SYSCTL_KEYS)
        .map(|text| hardware::parse_sysctl(&text))
        .unwrap_or_default();
    let profile = tools
        .output(SYSTEM_PROFILER, &["SPHardwareDataType", "-json"])
        .and_then(|text| hardware::parse_hardware_profile(&text));
    let disks = tools
        .output(MOUNT, &[])
        .map(|text| disks::visible_local_mounts(&text))
        .unwrap_or_default()
        .iter()
        .filter_map(sources.measure)
        .collect();
    let mut logged_on_users = Vec::new();
    if let Some(user) = (sources.console_user)(tools) {
        logged_on_users.push(user);
    }
    if let Some(text) = tools.output(WHO, &[]) {
        users::merge(&mut logged_on_users, users::parse_who(&text));
    }
    let mut software = software::applications(&sources.application_dirs);
    software.extend(software::packages(tools));

    Ok(Inventory {
        collected_at: OffsetDateTime::now_utc(),
        hostname: hostname(),
        // Liaison Active Directory (`dsconfigad -show`) : pas relevée dans cette phase.
        domain: None,
        os: OsInfo {
            family: OsFamily::Macos,
            name: release.name_or_default(),
            version: release.version.clone().unwrap_or_default(),
            build: release.build.clone().unwrap_or_default(),
            arch,
        },
        hardware: hardware::assemble(&sysctl, profile.as_ref()),
        disks,
        network: (sources.network)().map_err(InventoryError)?,
        logged_on_users,
        boot_time: sysctl
            .get("kern.boottime")
            .map(String::as_str)
            .and_then(hardware::parse_boot_time),
        software,
        mobile: None,
    })
}

/// Nom court du poste : nom d'hôte jusqu'au premier point (`MacBook-Air.local` → `MacBook-Air`).
pub fn hostname() -> String {
    nix::unistd::gethostname()
        .ok()
        .and_then(|name| name.into_string().ok())
        .map(|name| short_hostname(&name))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "inconnu".to_owned())
}

fn short_hostname(name: &str) -> String {
    name.trim().split('.').next().unwrap_or_default().to_owned()
}

/// Version annoncée à chaque connexion : `macOS 27.2.1 (26B131)`.
pub fn os_description(tools: &dyn Tools) -> String {
    tools
        .output(SW_VERS, &[])
        .map(|text| os::parse_sw_vers(&text))
        .unwrap_or_default()
        .description()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::net::{IpAddr, Ipv4Addr};

    use rmm_protocol::inventory::{DiskInfo, NetworkInterface};

    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!("{FIXTURES}/{name}")).expect("sortie de référence")
    }

    /// Outils simulés : sorties de référence d'un Mac (Apple Silicon), relevées sur un vrai poste.
    struct Recorded(BTreeMap<String, String>);

    impl Recorded {
        fn mac() -> Self {
            let mut outputs = BTreeMap::new();
            let pkg_info = fixture("pkgutil-pkg-info.txt");
            outputs.insert(SW_VERS.to_owned(), fixture("sw_vers.txt"));
            outputs.insert(SYSCTL.to_owned(), fixture("sysctl.txt"));
            outputs.insert(
                SYSTEM_PROFILER.to_owned(),
                fixture("system-profiler-hardware.json"),
            );
            outputs.insert(MOUNT.to_owned(), fixture("mount.txt"));
            outputs.insert(WHO.to_owned(), fixture("who.txt"));
            outputs.insert(
                format!("{PKGUTIL} --pkgs"),
                "com.apple.pkg.CLTools_Executables\ncom.microsoft.OneDrive\n".to_owned(),
            );
            outputs.insert(
                format!("{PKGUTIL} --pkg-info com.apple.pkg.CLTools_Executables"),
                pkg_info,
            );
            outputs.insert(
                format!("{PKGUTIL} --pkg-info com.microsoft.OneDrive"),
                fixture("pkgutil-pkg-info-onedrive.txt"),
            );
            Self(outputs)
        }
    }

    impl Tools for Recorded {
        fn output(&self, program: &str, args: &[&str]) -> Option<String> {
            let key = if program == PKGUTIL {
                format!("{program} {}", args.join(" "))
            } else {
                program.to_owned()
            };
            self.0.get(&key).cloned()
        }
    }

    fn fake_network() -> Result<Vec<NetworkInterface>, String> {
        Ok(vec![NetworkInterface {
            name: "lo0".into(),
            mac_address: None,
            addresses: vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
        }])
    }

    fn fake_measure(mount: &disks::Mount) -> Option<DiskInfo> {
        Some(DiskInfo {
            mount_point: mount.mount_point.clone(),
            file_system: Some(mount.file_system.clone()),
            total_bytes: 494_384_795_648,
            free_bytes: 201_000_000_000,
        })
    }

    #[test]
    fn l_inventaire_assemble_les_sorties_de_reference_d_un_mac() {
        let tools = Recorded::mac();
        let apps = tempfile::tempdir().expect("répertoire");
        software::tests::fake_app(apps.path(), "Caffeine.app", &fixture("Caffeine-Info.plist"));
        let sources = Sources {
            tools: &tools,
            application_dirs: vec![apps.path().to_owned()],
            network: fake_network,
            measure: fake_measure,
            console_user: |_| Some("alice".to_owned()),
        };
        let inventory = collect_from(&sources, Arch::Aarch64).expect("inventaire");

        assert_eq!(inventory.os.family, OsFamily::Macos);
        assert_eq!(inventory.os.name, "macOS");
        assert_eq!(inventory.os.version, "27.2.1");
        assert_eq!(inventory.os.build, "26B131");
        assert_eq!(inventory.os.arch, Arch::Aarch64);

        let hardware = inventory.hardware.expect("matériel");
        assert_eq!(hardware.manufacturer.as_deref(), Some("Apple Inc."));
        assert_eq!(hardware.model.as_deref(), Some("MacBook Air (Mac17,4)"));
        assert_eq!(hardware.serial_number.as_deref(), Some("C02TEST0XYZ"));
        assert_eq!(hardware.cpu_model, "Apple M5");
        assert_eq!(hardware.cpu_cores, 10);
        assert_eq!(hardware.cpu_threads, 10);
        assert_eq!(hardware.memory_bytes, 17_179_869_184);

        let mounts: Vec<_> = inventory
            .disks
            .iter()
            .map(|d| d.mount_point.as_str())
            .collect();
        assert_eq!(mounts, ["/", "/Volumes/Sauvegarde Externe"]);
        assert_eq!(inventory.logged_on_users, ["alice", "admin"]);
        assert_eq!(
            inventory.boot_time.map(OffsetDateTime::unix_timestamp),
            Some(1_795_455_593)
        );

        let names: Vec<_> = inventory.software.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Caffeine",
                "com.apple.pkg.CLTools_Executables",
                "com.microsoft.OneDrive"
            ]
        );
        assert_eq!(inventory.software[0].version.as_deref(), Some("1.1.4"));
        assert_eq!(
            inventory.software[2].version.as_deref(),
            Some("26.213.1101")
        );
        assert_eq!(inventory.network.len(), 1);
    }

    #[test]
    fn sans_aucun_outil_l_inventaire_reste_lisible() {
        let tools = Recorded(BTreeMap::new());
        let sources = Sources {
            tools: &tools,
            application_dirs: vec![PathBuf::from("/nulle/part")],
            network: fake_network,
            measure: fake_measure,
            console_user: |_| None,
        };
        let inventory = collect_from(&sources, Arch::X86_64).expect("inventaire");
        assert_eq!(inventory.os.name, "macOS");
        assert!(inventory.os.version.is_empty());
        assert_eq!(inventory.hardware, None);
        assert!(inventory.disks.is_empty());
        assert!(inventory.software.is_empty());
        assert!(inventory.logged_on_users.is_empty());
        assert_eq!(inventory.boot_time, None);
    }

    #[test]
    fn sans_interface_reseau_l_inventaire_echoue() {
        let tools = Recorded(BTreeMap::new());
        let sources = Sources {
            tools: &tools,
            application_dirs: Vec::new(),
            network: || Err("interfaces réseau illisibles".to_owned()),
            measure: fake_measure,
            console_user: |_| None,
        };
        assert!(collect_from(&sources, Arch::X86_64).is_err());
    }

    #[test]
    fn le_nom_court_s_arrete_au_premier_point() {
        assert_eq!(
            short_hostname("MacBook-Air-de-Alice.local"),
            "MacBook-Air-de-Alice"
        );
        assert_eq!(short_hostname("mac01.corp.example\n"), "mac01");
        assert_eq!(short_hostname("poste"), "poste");
        assert!(!hostname().is_empty());
    }

    #[test]
    fn la_description_reprend_nom_version_et_build() {
        assert_eq!(os_description(&Recorded::mac()), "macOS 27.2.1 (26B131)");
        assert_eq!(os_description(&Recorded(BTreeMap::new())), "macOS");
    }

    /// Sur un vrai Mac seulement : l'inventaire réel est cohérent. NE TOURNE PAS dans `seve test`
    /// (Linux) ; à jouer sur un Mac (`cargo test -p rmm-agent-macos`), voir la doc d'exploitation.
    #[cfg(target_os = "macos")]
    #[test]
    fn l_inventaire_reel_d_un_mac_est_coherent() {
        let arch = match std::env::consts::ARCH {
            "aarch64" => Arch::Aarch64,
            _ => Arch::X86_64,
        };
        let inventory = collect(arch).expect("inventaire");
        assert!(inventory.os.version.starts_with(char::is_numeric));
        assert!(!inventory.os.build.is_empty());
        let hardware = inventory.hardware.expect("matériel");
        assert!(hardware.cpu_threads >= hardware.cpu_cores && hardware.cpu_cores >= 1);
        assert!(hardware.memory_bytes > 0);
        assert!(hardware.serial_number.is_some());
        assert!(inventory.disks.iter().any(|disk| disk.mount_point == "/"));
        assert!(inventory.boot_time.is_some());
        assert!(!inventory.software.is_empty());
    }
}
