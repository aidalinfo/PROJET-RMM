//! Opérations de fichiers de la mise à jour, derrière un trait.
//!
//! Chaque opération est **atomique** au sens du système de fichiers (écriture par fichier temporaire
//! puis renommage, renommage, lien) : une coupure de courant laisse l'état d'avant ou l'état
//! d'après, jamais un état intermédiaire. Le trait permet aux tests de simuler une coupure après
//! la n-ième opération ([`tests::PowerCut`]) et de vérifier que chaque état reste récupérable.

use std::io;
use std::path::Path;

use crate::fsutil;

/// Opérations de fichiers utilisées par le journal et la bascule.
pub trait FsOps: Send + Sync {
    /// Remplace atomiquement le contenu de `path` (fichier privé, synchronisé sur disque).
    fn write_atomic(&self, path: &Path, contents: &[u8]) -> io::Result<()>;
    /// Renomme `from` en `to`, en remplaçant `to` s'il existe (atomique sur un même volume).
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// Crée `link`, second nom du fichier `original` (même volume).
    fn hard_link(&self, original: &Path, link: &Path) -> io::Result<()>;
    /// Supprime `path` ; un fichier déjà absent n'est pas une erreur.
    fn remove_file(&self, path: &Path) -> io::Result<()>;
}

/// Le vrai système de fichiers.
#[derive(Debug, Clone, Copy, Default)]
pub struct RealFs;

impl FsOps for RealFs {
    fn write_atomic(&self, path: &Path, contents: &[u8]) -> io::Result<()> {
        fsutil::write_atomic_private(path, contents)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::rename(from, to)?;
        sync_parent(to)
    }

    fn hard_link(&self, original: &Path, link: &Path) -> io::Result<()> {
        std::fs::hard_link(original, link)?;
        sync_parent(link)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        match std::fs::remove_file(path) {
            Ok(()) => sync_parent(path),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }
}

/// Rend durable le changement d'entrée de répertoire (Unix ; sans effet ailleurs).
fn sync_parent(path: &Path) -> io::Result<()> {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => fsutil::sync_dir(parent),
        _ => Ok(()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// Système de fichiers qui « perd le courant » après `budget` opérations : les suivantes
    /// échouent sans rien faire, comme si la machine s'était éteinte.
    #[derive(Debug)]
    pub(crate) struct PowerCut {
        remaining: AtomicUsize,
    }

    impl PowerCut {
        pub(crate) fn after(budget: usize) -> Self {
            Self {
                remaining: AtomicUsize::new(budget),
            }
        }

        fn spend(&self) -> io::Result<()> {
            let mut left = self.remaining.load(Ordering::SeqCst);
            loop {
                let Some(next) = left.checked_sub(1) else {
                    return Err(io::Error::other("coupure de courant simulée"));
                };
                match self.remaining.compare_exchange(
                    left,
                    next,
                    Ordering::SeqCst,
                    Ordering::SeqCst,
                ) {
                    Ok(_) => return Ok(()),
                    Err(actual) => left = actual,
                }
            }
        }

        /// Vrai si la coupure a eu lieu (toutes les opérations permises ont été jouées).
        pub(crate) fn tripped(&self) -> bool {
            self.remaining.load(Ordering::SeqCst) == 0
        }
    }

    impl FsOps for PowerCut {
        fn write_atomic(&self, path: &Path, contents: &[u8]) -> io::Result<()> {
            self.spend()?;
            RealFs.write_atomic(path, contents)
        }

        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            self.spend()?;
            RealFs.rename(from, to)
        }

        fn hard_link(&self, original: &Path, link: &Path) -> io::Result<()> {
            self.spend()?;
            RealFs.hard_link(original, link)
        }

        fn remove_file(&self, path: &Path) -> io::Result<()> {
            self.spend()?;
            RealFs.remove_file(path)
        }
    }

    #[test]
    fn la_suppression_d_un_fichier_absent_n_est_pas_une_erreur() {
        let dir = tempfile::tempdir().expect("répertoire");
        RealFs
            .remove_file(&dir.path().join("absent"))
            .expect("suppression");
    }

    #[test]
    fn le_renommage_remplace_la_cible() {
        let dir = tempfile::tempdir().expect("répertoire");
        let from = dir.path().join("a");
        let to = dir.path().join("b");
        std::fs::write(&from, b"nouveau").expect("écriture");
        std::fs::write(&to, b"ancien").expect("écriture");
        RealFs.rename(&from, &to).expect("renommage");
        assert_eq!(std::fs::read(&to).expect("lecture"), b"nouveau");
        assert!(!from.exists());
    }

    #[test]
    fn la_coupure_bloque_toute_operation_suivante() {
        let dir = tempfile::tempdir().expect("répertoire");
        let ops = PowerCut::after(1);
        ops.write_atomic(&dir.path().join("a"), b"1")
            .expect("première opération permise");
        assert!(ops.tripped());
        assert!(ops.write_atomic(&dir.path().join("b"), b"2").is_err());
        assert!(!dir.path().join("b").exists());
    }
}
