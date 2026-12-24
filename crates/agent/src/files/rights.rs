//! Droits d'un fichier remplacé par un envoi avec écrasement (Unix) : propriétaire, groupe, mode et,
//! sous Linux, liste d'accès POSIX. Politique : `docs/adr/0008-transfert-de-fichiers.md`.
//!
//! La liste d'accès compte même pour qui ne regarde que le mode : quand elle existe, les bits de
//! groupe du mode en sont le **masque**, pas les droits du groupe. Reprendre le mode sans elle
//! donnerait au groupe propriétaire des droits qu'il n'avait pas.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, fchown};
use std::path::Path;

use rmm_protocol::files::{FilesError, FilesErrorCode};

use super::disk::io_error;

/// Bits du mode repris : ni setuid, ni setgid, ni « sticky ».
const KEPT_MODE: u32 = 0o777;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Rights {
    uid: u32,
    gid: u32,
    mode: u32,
    /// Liste d'accès, sous la forme brute du noyau.
    #[cfg(target_os = "linux")]
    acl: Option<Vec<u8>>,
}

impl Rights {
    /// Droits du fichier à `target`, ou `None` s'il n'existe pas. Tout est lu sur un même
    /// descripteur, ouvert sans suivre un lien final.
    pub(super) fn of_target(target: &Path) -> Result<Option<Self>, FilesError> {
        let opened = OpenOptions::new()
            .read(true)
            // `O_NONBLOCK` : un tube nommé posé entre-temps ne bloque pas l'ouverture.
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(target);
        let file = match opened {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) if error.raw_os_error() == Some(libc::ELOOP) => {
                return Err(FilesError::new(
                    FilesErrorCode::IsLink,
                    "la cible est un lien : écriture refusée",
                ));
            }
            Err(error) => return Err(io_error("droits du fichier à remplacer", &error)),
        };
        let metadata = file
            .metadata()
            .map_err(|error| io_error("droits du fichier à remplacer", &error))?;
        if !metadata.is_file() {
            return Err(FilesError::new(
                FilesErrorCode::NotAFile,
                "la cible existe et n'est pas un fichier",
            ));
        }
        Self::of_file(&file)
            .map(Some)
            .map_err(|error| io_error("droits du fichier à remplacer", &error))
    }

    fn of_file(file: &File) -> io::Result<Self> {
        let metadata = file.metadata()?;
        Ok(Self {
            uid: metadata.uid(),
            gid: metadata.gid(),
            mode: metadata.mode() & KEPT_MODE,
            #[cfg(target_os = "linux")]
            acl: acl::read(file)?,
        })
    }

    /// Pose ces droits sur `file`, encore privé (`0600`), puis les relit : un système de fichiers
    /// qui les ignore en silence ne doit pas laisser le fichier plus ouvert ([`Self::covers`]).
    ///
    /// L'ordre évite toute ouverture passagère : le propriétaire et le groupe d'abord (le groupe n'a
    /// encore aucun droit), la liste d'accès ensuite, le mode en dernier.
    pub(super) fn apply(&self, file: &File) -> Result<(), FilesError> {
        let applied = self
            .try_apply(file)
            .and_then(|()| Self::of_file(file))
            .map_err(|error| io_error("droits du fichier remplacé non conservés", &error))?;
        if self.covers(&applied, ownership_ignored(file)) {
            Ok(())
        } else {
            Err(FilesError::new(
                FilesErrorCode::AccessDenied,
                "droits du fichier remplacé non conservés par le système de fichiers",
            ))
        }
    }

    /// `true` si `applied` n'ouvre rien de plus que ces droits : mode égal ou plus restrictif (des
    /// systèmes de fichiers en masquent des bits), même liste d'accès, même propriétaire et même
    /// groupe. Ces deux derniers ne se comparent pas sur un volume qui les ignore.
    fn covers(&self, applied: &Self, ownership_ignored: bool) -> bool {
        let same_owner = ownership_ignored || (applied.uid, applied.gid) == (self.uid, self.gid);
        #[cfg(target_os = "linux")]
        let same_acl = applied.acl == self.acl;
        #[cfg(not(target_os = "linux"))]
        let same_acl = true;
        same_owner && same_acl && applied.mode & !self.mode == 0
    }

    fn try_apply(&self, file: &File) -> io::Result<()> {
        let current = file.metadata()?;
        if (current.uid(), current.gid()) != (self.uid, self.gid) {
            fchown(file, Some(self.uid), Some(self.gid))?;
        }
        #[cfg(target_os = "linux")]
        acl::write(file, self.acl.as_deref())?;
        file.set_permissions(fs::Permissions::from_mode(self.mode))
    }
}

/// Volume monté sans propriétaires (« Ignorer les autorisations de ce volume » : disques externes) :
/// macOS y présente un propriétaire de façade, que `fchown` ne change pas. En cas de doute, `false` :
/// la comparaison reste stricte.
#[cfg(target_os = "macos")]
pub(super) fn ownership_ignored(file: &File) -> bool {
    use std::os::fd::AsRawFd;

    let mut stats = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY : descripteur ouvert pendant l'appel, structure inscriptible de la bonne taille.
    let status = unsafe { libc::fstatfs(file.as_raw_fd(), stats.as_mut_ptr()) };
    if status != 0 {
        return false;
    }
    // SAFETY : `fstatfs` a réussi, la structure est remplie.
    let stats = unsafe { stats.assume_init() };
    stats.f_flags & (libc::MNT_IGNORE_OWNERSHIP as u32) != 0
}

#[cfg(not(target_os = "macos"))]
pub(super) fn ownership_ignored(_file: &File) -> bool {
    false
}

/// Liste d'accès POSIX d'un fichier ouvert (`acl(5)`), copiée telle quelle.
#[cfg(target_os = "linux")]
mod acl {
    use std::ffi::CStr;
    use std::fs::File;
    use std::io;
    use std::os::fd::AsRawFd;

    const NAME: &CStr = c"system.posix_acl_access";
    /// Taille maximale d'un attribut étendu sous Linux (`XATTR_SIZE_MAX`).
    const MAX_BYTES: usize = 64 * 1024;

    /// Pas de liste, ou système de fichiers qui n'en a pas.
    fn is_absent(error: &io::Error) -> bool {
        matches!(error.raw_os_error(), Some(libc::ENODATA | libc::EOPNOTSUPP))
    }

    pub(super) fn read(file: &File) -> io::Result<Option<Vec<u8>>> {
        let mut value = vec![0u8; MAX_BYTES];
        // SAFETY : descripteur ouvert pendant l'appel, nom terminé par un octet nul, tampon
        // inscriptible de la longueur annoncée.
        let read = unsafe {
            libc::fgetxattr(
                file.as_raw_fd(),
                NAME.as_ptr(),
                value.as_mut_ptr().cast(),
                value.len(),
            )
        };
        match usize::try_from(read) {
            Ok(len) => {
                value.truncate(len);
                Ok(Some(value))
            }
            Err(_) => {
                let error = io::Error::last_os_error();
                if is_absent(&error) {
                    Ok(None)
                } else {
                    Err(error)
                }
            }
        }
    }

    /// Pose `value`, ou retire la liste héritée du répertoire quand le fichier remplacé n'en avait
    /// pas : sinon, le mode posé ensuite en ouvrirait le masque. Rien n'est écrit si la liste est
    /// déjà la bonne (des systèmes de fichiers refusent jusqu'au retrait d'une liste absente).
    pub(super) fn write(file: &File, value: Option<&[u8]>) -> io::Result<()> {
        if read(file)?.as_deref() == value {
            return Ok(());
        }
        let status = match value {
            // SAFETY : descripteur ouvert pendant l'appel, nom terminé par un octet nul, tampon
            // lisible de la longueur annoncée.
            Some(value) => unsafe {
                libc::fsetxattr(
                    file.as_raw_fd(),
                    NAME.as_ptr(),
                    value.as_ptr().cast(),
                    value.len(),
                    0,
                )
            },
            // SAFETY : descripteur ouvert pendant l'appel, nom terminé par un octet nul.
            None => unsafe { libc::fremovexattr(file.as_raw_fd(), NAME.as_ptr()) },
        };
        if status == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if value.is_none() && is_absent(&error) {
            Ok(())
        } else {
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rights(mode: u32) -> Rights {
        Rights {
            uid: 1,
            gid: 2,
            mode,
            #[cfg(target_os = "linux")]
            acl: None,
        }
    }

    #[test]
    fn des_droits_relus_plus_restrictifs_sont_admis_jamais_plus_ouverts() {
        let wanted = rights(0o640);
        assert!(wanted.covers(&rights(0o640), false));
        assert!(wanted.covers(&rights(0o600), false));
        assert!(!wanted.covers(&rights(0o644), false));
        // Moins de bits au total, mais un bit de plus pour les autres comptes.
        assert!(!wanted.covers(&rights(0o604), false));
    }

    #[test]
    fn un_autre_proprietaire_n_est_admis_que_si_le_volume_les_ignore() {
        let wanted = rights(0o640);
        for other in [
            Rights {
                uid: 9,
                ..rights(0o640)
            },
            Rights {
                gid: 9,
                ..rights(0o640)
            },
        ] {
            assert!(!wanted.covers(&other, false));
            assert!(wanted.covers(&other, true));
        }
        // Le mode reste contrôlé sur un tel volume.
        assert!(!wanted.covers(&rights(0o644), true));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn une_autre_liste_d_acces_est_refusee() {
        let other = Rights {
            acl: Some(vec![2, 0, 0, 0]),
            ..rights(0o640)
        };
        assert!(!rights(0o640).covers(&other, false));
        assert!(!other.covers(&rights(0o640), false));
    }

    /// Le propriétaire est vraiment reposé : sous root, le fichier change de main ; sans privilège, le
    /// système refuse et l'erreur remonte, sans que le mode voulu soit posé.
    #[test]
    fn le_proprietaire_d_un_autre_compte_est_repose_ou_refuse() {
        let file = tempfile::tempfile().expect("fichier temporaire");
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .expect("mode");
        let before = Rights::of_file(&file).expect("droits");
        let wanted = Rights {
            uid: before.uid + 1,
            mode: 0o644,
            ..before.clone()
        };

        let result = wanted.apply(&file);
        let after = Rights::of_file(&file).expect("droits");
        if before.uid == 0 {
            result.expect("root change le propriétaire");
            assert_eq!(after, wanted);
        } else {
            let error = result.expect_err("refus attendu");
            // Refus de `fchown` lui-même : `EPERM`, ou `EINVAL` dans un conteneur dont l'espace de
            // comptes ne connaît pas ce propriétaire (runners de la CI).
            assert!(
                [libc::EPERM, libc::EINVAL]
                    .iter()
                    .any(|errno| error.message.ends_with(&format!("(os error {errno})"))),
                "{error}"
            );
            assert_eq!(after, before);
        }
    }
}
