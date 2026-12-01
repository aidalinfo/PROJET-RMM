//! Téléchargement du nouveau binaire avec le téléchargement épinglé du lot 5
//! ([`crate::download::Downloader`]), reprise par `Range` après une coupure, puis vérification de
//! la taille et de l'empreinte SHA-256 **avant** tout usage. Jamais plus de `artifact.size` octets
//! ne sont écrits.

use std::io;
use std::path::Path;
use std::time::Duration;

use rmm_protocol::package::Artifact;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

use crate::download::{DownloadError, Downloader};

/// Échecs consécutifs sans progrès tolérés avant d'abandonner.
const MAX_ATTEMPTS: u32 = 4;
/// Attente avant une nouvelle demande, multipliée par le rang de l'échec.
const RETRY_DELAY: Duration = Duration::from_secs(1);

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("le serveur envoie plus de {expected} octets (taille annoncée)")]
    TooLarge { expected: u64 },
    #[error("taille reçue {received} octets, {expected} attendus")]
    SizeMismatch { expected: u64, received: u64 },
    #[error("empreinte SHA-256 différente de celle annoncée")]
    DigestMismatch,
    #[error("téléchargement impossible : {0}")]
    Download(#[from] DownloadError),
    #[error("écriture du binaire téléchargé impossible : {0}")]
    Io(#[from] io::Error),
}

impl FetchError {
    /// Le fichier reçu n'est pas celui annoncé : refus, l'ancien binaire reste en place.
    pub fn is_integrity(&self) -> bool {
        matches!(
            self,
            Self::TooLarge { .. } | Self::SizeMismatch { .. } | Self::DigestMismatch
        )
    }
}

/// Fichier en cours de réception : taille plafonnée, empreinte calculée au fil de l'eau.
struct Receiver {
    file: tokio::fs::File,
    hasher: Sha256,
    written: u64,
    expected: u64,
}

impl Receiver {
    async fn push(&mut self, bytes: &[u8]) -> Result<(), FetchError> {
        let len = bytes.len() as u64;
        if self.written.saturating_add(len) > self.expected {
            return Err(FetchError::TooLarge {
                expected: self.expected,
            });
        }
        self.file.write_all(bytes).await?;
        self.hasher.update(bytes);
        self.written += len;
        Ok(())
    }

    async fn restart(&mut self) -> Result<(), FetchError> {
        self.file.set_len(0).await?;
        self.file.rewind().await?;
        self.hasher = Sha256::new();
        self.written = 0;
        Ok(())
    }
}

/// Crée le fichier du candidat (exécutable par son propriétaire, jamais un lien suivi).
async fn create(path: &Path) -> io::Result<tokio::fs::File> {
    match tokio::fs::remove_file(path).await {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .await?;
    // Exécutable par tous, modifiable par le seul propriétaire (comme `/usr/bin`), quel que soit
    // le masque du processus.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o755))
            .await?;
    }
    Ok(file)
}

/// Télécharge `artifact` dans `path` et vérifie taille et empreinte. En cas d'échec, l'appelant
/// supprime `path`. Public pour l'agent Android (`rmm-agent-android`), qui vérifie ainsi l'APK de
/// sa mise à jour avant de le remettre à l'installateur du système.
pub async fn download_verified(
    downloader: &Downloader,
    artifact: &Artifact,
    path: &Path,
) -> Result<(), FetchError> {
    let mut receiver = Receiver {
        file: create(path).await?,
        hasher: Sha256::new(),
        written: 0,
        expected: artifact.size,
    };
    let mut failures = 0u32;
    loop {
        let before = receiver.written;
        match receive(downloader, artifact, &mut receiver).await {
            Ok(()) => break,
            Err(error) if error.is_integrity() => return Err(error),
            Err(FetchError::Io(error)) => return Err(FetchError::Io(error)),
            Err(error) => {
                if receiver.written > before {
                    failures = 0;
                }
                failures += 1;
                if failures >= MAX_ATTEMPTS {
                    return Err(error);
                }
                tracing::info!(%error, received = receiver.written, "téléchargement interrompu : reprise");
                tokio::time::sleep(RETRY_DELAY.saturating_mul(failures)).await;
            }
        }
    }
    receiver.file.sync_all().await?;
    if receiver.written != artifact.size {
        return Err(FetchError::SizeMismatch {
            expected: artifact.size,
            received: receiver.written,
        });
    }
    let digest: [u8; 32] = receiver.hasher.finalize().into();
    if digest != artifact.sha256 {
        return Err(FetchError::DigestMismatch);
    }
    Ok(())
}

/// Une requête : à partir de ce qui a déjà été reçu, jusqu'à la fin du corps.
async fn receive(
    downloader: &Downloader,
    artifact: &Artifact,
    receiver: &mut Receiver,
) -> Result<(), FetchError> {
    let mut download = downloader.open(&artifact.url, receiver.written).await?;
    if download.start() == 0 && receiver.written > 0 {
        // Le serveur a ignoré la plage : il renvoie tout le fichier.
        receiver.restart().await?;
    }
    while let Some(chunk) = download.chunk().await? {
        receiver.push(&chunk).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn le_recepteur_refuse_un_octet_de_trop_et_repart_de_zero() {
        let dir = tempfile::tempdir().expect("répertoire");
        let path = dir.path().join("rmm-agent.new");
        std::fs::write(&path, b"reste d'un essai").expect("écriture");
        let mut receiver = Receiver {
            file: create(&path).await.expect("création"),
            hasher: Sha256::new(),
            written: 0,
            expected: 4,
        };
        receiver.push(b"abc").await.expect("écriture");
        assert!(matches!(
            receiver.push(b"de").await,
            Err(FetchError::TooLarge { expected: 4 })
        ));
        receiver.restart().await.expect("remise à zéro");
        receiver.push(b"abcd").await.expect("écriture");
        receiver.file.sync_all().await.expect("synchronisation");
        assert_eq!(std::fs::read(&path).expect("lecture"), b"abcd");
        let digest: [u8; 32] = receiver.hasher.finalize().into();
        let expected: [u8; 32] = Sha256::digest(b"abcd").into();
        assert_eq!(digest, expected);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path)
                .expect("droits")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o755);
        }
    }

    #[test]
    fn seuls_les_ecarts_de_contenu_sont_des_refus() {
        assert!(FetchError::DigestMismatch.is_integrity());
        assert!(FetchError::TooLarge { expected: 1 }.is_integrity());
        assert!(
            FetchError::SizeMismatch {
                expected: 2,
                received: 1
            }
            .is_integrity()
        );
        assert!(!FetchError::Download(DownloadError::Status(404)).is_integrity());
        assert!(!FetchError::Io(io::Error::other("disque plein")).is_integrity());
    }
}
