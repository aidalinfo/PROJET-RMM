//! Disques montés : `/proc/self/mountinfo` filtré sur les systèmes de fichiers de stockage, puis
//! `statvfs` pour la taille et la place libre.
//!
//! Un même périphérique monté plusieurs fois (sous-volumes btrfs, montages liés, fichiers montés
//! dans un conteneur) n'est compté qu'une fois, sous son point de montage le plus court.

use std::collections::BTreeMap;

use rmm_protocol::inventory::DiskInfo;

/// Systèmes de fichiers de stockage retenus (les pseudo-systèmes `proc`, `tmpfs`, `overlay`,
/// `squashfs` des snaps… sont écartés).
const STORAGE_FS: &[&str] = &[
    "ext2",
    "ext3",
    "ext4",
    "xfs",
    "btrfs",
    "zfs",
    "f2fs",
    "jfs",
    "reiserfs",
    "vfat",
    "exfat",
    "ntfs",
    "ntfs3",
    "fuseblk",
    "nfs",
    "nfs4",
    "cifs",
    "smb3",
    "ceph",
    "glusterfs",
];

/// Une ligne utile de `mountinfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    pub device: String,
    pub mount_point: String,
    pub file_system: String,
}

pub fn mounted() -> Vec<DiskInfo> {
    let Ok(text) = std::fs::read_to_string("/proc/self/mountinfo") else {
        tracing::warn!("/proc/self/mountinfo illisible : disques non inventoriés");
        return Vec::new();
    };
    storage_mounts(&text)
        .into_iter()
        .filter(|mount| std::path::Path::new(&mount.mount_point).is_dir())
        .filter_map(|mount| measure(mount.mount_point, mount.file_system))
        .collect()
}

/// Taille et place libre d'un point de montage.
pub fn measure(mount_point: String, file_system: String) -> Option<DiskInfo> {
    match nix::sys::statvfs::statvfs(mount_point.as_str()) {
        Ok(stats) => {
            let block = stats.fragment_size();
            Some(DiskInfo {
                total_bytes: stats.blocks().saturating_mul(block),
                // Place disponible pour les comptes ordinaires (hors réserve de root).
                free_bytes: stats.blocks_available().saturating_mul(block),
                mount_point,
                file_system: Some(file_system),
            })
        }
        Err(error) => {
            tracing::debug!(%mount_point, %error, "statvfs impossible");
            None
        }
    }
}

/// Montages de stockage, un par périphérique, triés par point de montage.
pub fn storage_mounts(mountinfo: &str) -> Vec<Mount> {
    let mut by_device: BTreeMap<String, Mount> = BTreeMap::new();
    for mount in mountinfo.lines().filter_map(parse_line) {
        if !STORAGE_FS.contains(&mount.file_system.as_str()) {
            continue;
        }
        let keep = by_device
            .get(&mount.device)
            .is_none_or(|kept| mount.mount_point.len() < kept.mount_point.len());
        if keep {
            by_device.insert(mount.device.clone(), mount);
        }
    }
    let mut mounts: Vec<Mount> = by_device.into_values().collect();
    mounts.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    mounts
}

/// `36 35 98:0 /mnt1 /mnt2 rw,noatime master:1 - ext3 /dev/root rw,errors=continue`
fn parse_line(line: &str) -> Option<Mount> {
    let (left, right) = line.split_once(" - ")?;
    let mut left = left.split(' ');
    let device = left.nth(2)?.to_owned();
    let mount_point = unescape(left.nth(1)?);
    let file_system = right.split(' ').next()?.to_owned();
    Some(Mount {
        device,
        mount_point,
        file_system,
    })
}

/// Le noyau écrit espace, tabulation, saut de ligne et barre oblique inverse en octal (`\040`).
fn unescape(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && let Some(octal) = bytes.get(i + 1..i + 4)
            && octal.iter().all(|b| (b'0'..=b'7').contains(b))
        {
            let value = octal
                .iter()
                .fold(0u32, |acc, digit| acc * 8 + u32::from(digit - b'0'));
            if let Ok(byte) = u8::try_from(value) {
                out.push(byte);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUNTINFO: &str = "\
22 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw,errors=remount-ro
23 22 0:21 / /proc rw,nosuid shared:12 - proc proc rw
24 22 0:22 / /sys rw,nosuid shared:2 - sysfs sysfs rw
25 22 259:1 / /boot/efi rw,relatime shared:3 - vfat /dev/nvme0n1p1 rw,fmask=0077
26 22 0:25 / /run rw,nosuid shared:5 - tmpfs tmpfs rw,size=1628956k
27 22 7:3 / /snap/core22/1380 ro,nodev shared:6 - squashfs /dev/loop3 ro
28 22 0:40 /@home /home rw,relatime shared:7 - btrfs /dev/sda1 rw,subvol=/@home
29 22 0:40 /@data /srv/donn\\303\\251es\\040partag\\303\\251es rw shared:8 - btrfs /dev/sda1 rw
30 22 259:2 /var/lib/docker /var/lib/docker rw shared:1 - ext4 /dev/nvme0n1p2 rw
31 22 0:50 / /mnt/nas rw shared:9 - nfs4 nas:/export rw,vers=4.2
32 22 0:51 / /var/lib/docker/overlay2/x/merged rw - overlay overlay rw
";

    #[test]
    fn seuls_les_systemes_de_stockage_sont_gardes_une_fois_par_peripherique() {
        let mounts = storage_mounts(MOUNTINFO);
        let points: Vec<_> = mounts.iter().map(|m| m.mount_point.as_str()).collect();
        assert_eq!(points, ["/", "/boot/efi", "/home", "/mnt/nas"]);
        assert_eq!(mounts[0].file_system, "ext4");
        assert_eq!(mounts[2].file_system, "btrfs");
    }

    #[test]
    fn les_echappements_octaux_sont_decodes() {
        assert_eq!(unescape("/srv/a\\040b"), "/srv/a b");
        assert_eq!(
            unescape("/srv/donn\\303\\251es"),
            "/srv/données",
            "UTF-8 encodé octet par octet"
        );
        assert_eq!(unescape("/fin\\"), "/fin\\");
        assert_eq!(unescape("/x\\09"), "/x\\09");
    }

    #[test]
    fn une_ligne_tronquee_est_ignoree() {
        assert_eq!(parse_line("22 1 259:2 / /"), None);
        assert_eq!(storage_mounts("n'importe quoi\n"), Vec::new());
    }

    #[test]
    fn la_racine_reelle_est_mesuree() {
        let root = measure("/".into(), "ext4".into()).expect("statvfs de /");
        assert!(root.total_bytes > 0, "{root:?}");
        assert!(root.free_bytes <= root.total_bytes, "{root:?}");
        for disk in mounted() {
            assert!(disk.free_bytes <= disk.total_bytes, "{disk:?}");
        }
    }
}
