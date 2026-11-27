//! Disques montés : sortie de `mount` (sans argument), puis `statvfs` pour la taille et la place
//! libre.
//!
//! ```text
//! /dev/disk3s1s1 on / (apfs, sealed, local, read-only, journaled)
//! /dev/disk3s5 on /System/Volumes/Data (apfs, local, journaled, nobrowse, protect, root data)
//! /dev/disk5s1 on /Volumes/Sauvegarde Externe (apfs, local, nodev, nosuid, journaled, …)
//! ```
//!
//! Retenus : les volumes **locaux** et **visibles** (ni `nobrowse`, ni pseudo-système de fichiers).
//! Sous APFS, le système (`/`, instantané scellé en lecture seule) et les données
//! (`/System/Volumes/Data`, marqué `nobrowse`) partagent le même conteneur : `/` suffit à donner la
//! taille et la place libre du disque de démarrage. Les volumes externes sont sous `/Volumes/`. Les
//! partages réseau (`nfs`, `smbfs`…) et les volumes système cachés (VM, Preboot, Recovery, images
//! des simulateurs) sont écartés.

use rmm_protocol::inventory::DiskInfo;

/// Systèmes de fichiers de stockage retenus.
const STORAGE_FS: &[&str] = &["apfs", "hfs", "exfat", "msdos", "ntfs", "ufs"];

/// Une ligne utile de `mount`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    pub device: String,
    pub mount_point: String,
    pub file_system: String,
}

/// Lit une ligne `<périphérique> on <point de montage> (<type>, <options>…)`. Le point de montage
/// peut contenir des espaces : on coupe au premier ` on ` et à la dernière ` (`.
fn parse_line(line: &str) -> Option<(Mount, Vec<String>)> {
    let (device, rest) = line.split_once(" on ")?;
    let open = rest.rfind(" (")?;
    let mount_point = &rest[..open];
    let options = rest[open + 2..].trim_end().strip_suffix(')')?;
    let mut options = options.split(',').map(|option| option.trim().to_owned());
    let file_system = options.next()?;
    Some((
        Mount {
            device: device.to_owned(),
            mount_point: mount_point.to_owned(),
            file_system,
        },
        options.collect(),
    ))
}

/// Volumes locaux visibles, dans l'ordre de `mount`.
pub fn visible_local_mounts(text: &str) -> Vec<Mount> {
    text.lines()
        .filter_map(parse_line)
        .filter(|(mount, options)| {
            STORAGE_FS.contains(&mount.file_system.as_str())
                && mount.device.starts_with("/dev/")
                && options.iter().any(|option| option == "local")
                && !options.iter().any(|option| option == "nobrowse")
        })
        .map(|(mount, _)| mount)
        .collect()
}

/// Taille et place libre d'un point de montage (`statvfs`).
pub fn measure(mount: &Mount) -> Option<DiskInfo> {
    match nix::sys::statvfs::statvfs(mount.mount_point.as_str()) {
        Ok(stats) => {
            let block = to_u64(stats.fragment_size());
            Some(DiskInfo {
                mount_point: mount.mount_point.clone(),
                file_system: Some(mount.file_system.clone()),
                total_bytes: to_u64(stats.blocks()).saturating_mul(block),
                // Place disponible pour les comptes ordinaires (hors réserve de root).
                free_bytes: to_u64(stats.blocks_available()).saturating_mul(block),
            })
        }
        Err(error) => {
            tracing::debug!(mount_point = %mount.mount_point, %error, "statvfs impossible");
            None
        }
    }
}

/// Types de `libc` différents selon le système (`fsblkcnt_t` est 32 bits sous macOS, 64 sous
/// Linux) : conversion générique, sans conversion « inutile » sur l'un ou l'autre.
fn to_u64<T: TryInto<u64>>(value: T) -> u64 {
    value.try_into().unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

    #[test]
    fn seuls_les_volumes_locaux_visibles_sont_retenus() {
        let text = std::fs::read_to_string(format!("{FIXTURES}/mount.txt")).expect("fixture");
        let mounts = visible_local_mounts(&text);
        assert_eq!(
            mounts,
            [
                Mount {
                    device: "/dev/disk3s1s1".into(),
                    mount_point: "/".into(),
                    file_system: "apfs".into(),
                },
                Mount {
                    device: "/dev/disk5s1".into(),
                    mount_point: "/Volumes/Sauvegarde Externe".into(),
                    file_system: "apfs".into(),
                },
            ]
        );
    }

    #[test]
    fn une_ligne_illisible_est_ignoree() {
        assert_eq!(parse_line("n'importe quoi"), None);
        assert_eq!(parse_line("/dev/disk1 on /x apfs"), None);
        let (mount, options) =
            parse_line("/dev/disk2s1 on /Volumes/USB (msdos, local, nodev)").expect("ligne");
        assert_eq!(mount.file_system, "msdos");
        assert_eq!(options, ["local", "nodev"]);
    }

    #[test]
    fn la_racine_du_poste_se_mesure() {
        let root = Mount {
            device: "/dev/root".into(),
            mount_point: "/".into(),
            file_system: "apfs".into(),
        };
        let disk = measure(&root).expect("statvfs de /");
        assert!(disk.total_bytes > 0);
        assert!(disk.free_bytes <= disk.total_bytes);
        let absent = Mount {
            mount_point: "/nulle/part".into(),
            ..root
        };
        assert_eq!(measure(&absent), None);
    }
}
