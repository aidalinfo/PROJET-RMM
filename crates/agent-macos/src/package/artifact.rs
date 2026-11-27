//! Fichier téléchargé d'un paquet : écrit au fil de l'eau, vérifié avant usage, supprimé après.
//!
//! Même logique que `rmm-agent-linux` (module `package::artifact`), mais privé à root : `installer`
//! tourne en root, aucun autre compte n'a à relire le paquet (répertoire 0700, fichier 0600).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::fsutil;

#[derive(Debug, thiserror::Error)]
pub enum ArtifactError {
    #[error("{what} ({path}) : {source}")]
    Io {
        what: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    #[error(transparent)]
    Dir(#[from] fsutil::FsError),
    #[error("nom de fichier de paquet invalide")]
    InvalidName,
    /// Le serveur envoie plus d'octets que la taille annoncée.
    #[error("le serveur envoie plus de {expected} octets (taille annoncée)")]
    TooLarge { expected: u64 },
    #[error("taille reçue {received} octets, {expected} attendus")]
    SizeMismatch { expected: u64, received: u64 },
    #[error("empreinte SHA-256 différente de celle annoncée")]
    DigestMismatch,
}

impl ArtifactError {
    /// Écart de taille ou d'empreinte : l'ordre finit en `IntegrityError`, rien n'est exécuté.
    pub fn is_integrity(&self) -> bool {
        matches!(
            self,
            Self::TooLarge { .. } | Self::SizeMismatch { .. } | Self::DigestMismatch
        )
    }
}

/// Paquet en cours de réception. Abandonné (sans [`ArtifactFile::finish`]), le fichier est supprimé.
#[derive(Debug)]
pub struct ArtifactFile {
    path: PathBuf,
    file: File,
    hasher: Sha256,
    written: u64,
    expected_size: u64,
    expected_sha256: [u8; 32],
    done: bool,
}

/// Paquet vérifié, prêt pour l'installeur ; le fichier est supprimé quand la valeur est abandonnée.
#[derive(Debug)]
pub struct VerifiedPackage {
    path: PathBuf,
}

impl VerifiedPackage {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for VerifiedPackage {
    fn drop(&mut self) {
        remove_quietly(&self.path);
    }
}

fn remove_quietly(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!(path = %path.display(), %error, "paquet téléchargé non supprimé");
    }
}

impl ArtifactFile {
    /// Crée (ou vide) `dir/name`. Le répertoire est créé en 0700 et doit appartenir au compte du
    /// service ; le fichier est en 0600. `name` est un simple nom de fichier, sans `/`.
    pub fn create(
        dir: &Path,
        name: &str,
        expected_size: u64,
        expected_sha256: [u8; 32],
    ) -> Result<Self, ArtifactError> {
        if name.is_empty() || name.starts_with('.') || name.contains('/') {
            return Err(ArtifactError::InvalidName);
        }
        fsutil::ensure_owned_dir(dir, 0o700)?;
        let path = dir.join(name);
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)
            .map_err(|source| ArtifactError::Io {
                what: "création du fichier du paquet",
                path: path.clone(),
                source,
            })?;
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|source| ArtifactError::Io {
                what: "droits du fichier du paquet",
                path: path.clone(),
                source,
            })?;
        Ok(Self {
            path,
            file,
            hasher: Sha256::new(),
            written: 0,
            expected_size,
            expected_sha256,
            done: false,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Octets reçus : le décalage à demander pour reprendre.
    pub fn written(&self) -> u64 {
        self.written
    }

    /// Repart de zéro (le serveur a ignoré la demande de reprise et renvoie tout le fichier).
    pub fn restart(&mut self) -> Result<(), ArtifactError> {
        let io = |source| ArtifactError::Io {
            what: "remise à zéro du fichier du paquet",
            path: self.path.clone(),
            source,
        };
        self.file.set_len(0).map_err(io)?;
        self.file.rewind().map_err(|source| ArtifactError::Io {
            what: "remise à zéro du fichier du paquet",
            path: self.path.clone(),
            source,
        })?;
        self.hasher = Sha256::new();
        self.written = 0;
        Ok(())
    }

    /// Ajoute un morceau ; refuse tout octet au-delà de la taille annoncée.
    pub fn write(&mut self, chunk: &[u8]) -> Result<(), ArtifactError> {
        let after = self.written.saturating_add(chunk.len() as u64);
        if after > self.expected_size {
            return Err(ArtifactError::TooLarge {
                expected: self.expected_size,
            });
        }
        self.file
            .write_all(chunk)
            .map_err(|source| ArtifactError::Io {
                what: "écriture du paquet",
                path: self.path.clone(),
                source,
            })?;
        self.hasher.update(chunk);
        self.written = after;
        Ok(())
    }

    /// Vérifie taille et empreinte. En cas d'écart, le fichier est supprimé.
    pub fn finish(mut self) -> Result<VerifiedPackage, ArtifactError> {
        if self.written != self.expected_size {
            return Err(ArtifactError::SizeMismatch {
                expected: self.expected_size,
                received: self.written,
            });
        }
        let digest: [u8; 32] = std::mem::take(&mut self.hasher).finalize().into();
        if digest != self.expected_sha256 {
            return Err(ArtifactError::DigestMismatch);
        }
        self.file.sync_all().map_err(|source| ArtifactError::Io {
            what: "synchronisation du paquet",
            path: self.path.clone(),
            source,
        })?;
        self.done = true;
        Ok(VerifiedPackage {
            path: self.path.clone(),
        })
    }
}

impl Drop for ArtifactFile {
    fn drop(&mut self) {
        if !self.done {
            remove_quietly(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha256(bytes: &[u8]) -> [u8; 32] {
        Sha256::digest(bytes).into()
    }

    #[test]
    fn un_paquet_conforme_est_verifie_puis_supprime_apres_usage() {
        let dir = tempfile::tempdir().expect("répertoire");
        let cache = dir.path().join("cache");
        let content = b"paquet macOS factice";
        let mut file =
            ArtifactFile::create(&cache, "d1.pkg", content.len() as u64, sha256(content))
                .expect("création");
        file.write(&content[..7]).expect("écriture");
        file.write(&content[7..]).expect("écriture");
        let package = file.finish().expect("vérification");
        let path = package.path().to_owned();
        assert_eq!(fs::read(&path).expect("lecture"), content);
        let mode = fs::metadata(&path).expect("méta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let dir_mode = fs::metadata(&cache).expect("méta").permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700);
        drop(package);
        assert!(!path.exists(), "le paquet est supprimé après usage");
    }

    #[test]
    fn une_empreinte_ou_une_taille_fausse_est_refusee_et_le_fichier_supprime() {
        let dir = tempfile::tempdir().expect("répertoire");
        let content = b"contenu";
        let mut file = ArtifactFile::create(dir.path(), "a.pkg", 7, [0u8; 32]).expect("création");
        file.write(content).expect("écriture");
        let path = file.path().to_owned();
        let error = file.finish().expect_err("empreinte fausse");
        assert!(error.is_integrity());
        assert!(!path.exists());

        let mut file =
            ArtifactFile::create(dir.path(), "b.pkg", 7, sha256(content)).expect("création");
        file.write(b"cont").expect("écriture");
        assert!(matches!(
            file.finish(),
            Err(ArtifactError::SizeMismatch {
                expected: 7,
                received: 4
            })
        ));

        let mut file =
            ArtifactFile::create(dir.path(), "c.pkg", 3, sha256(b"abc")).expect("création");
        let error = file.write(b"abcd").expect_err("trop long");
        assert!(matches!(error, ArtifactError::TooLarge { expected: 3 }));
        assert!(error.is_integrity());
    }

    #[test]
    fn une_reprise_depuis_zero_recalcule_l_empreinte() {
        let dir = tempfile::tempdir().expect("répertoire");
        let content = b"0123456789";
        let mut file =
            ArtifactFile::create(dir.path(), "r.pkg", 10, sha256(content)).expect("création");
        file.write(b"XXXXX").expect("début corrompu");
        assert_eq!(file.written(), 5);
        file.restart().expect("remise à zéro");
        file.write(content).expect("écriture");
        file.finish().expect("vérification");
    }

    #[test]
    fn un_nom_de_fichier_avec_chemin_est_refuse() {
        let dir = tempfile::tempdir().expect("répertoire");
        for name in ["", "../x.pkg", "a/b.pkg", ".cache"] {
            assert!(
                matches!(
                    ArtifactFile::create(dir.path(), name, 1, [0; 32]),
                    Err(ArtifactError::InvalidName)
                ),
                "{name}"
            );
        }
    }
}
