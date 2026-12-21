//! Dépôt des fichiers de paquets (lot 5) : sur disque, **hors base**, adressés par leur SHA-256
//! (CDC §4.3 mécanisme 8). La base n'enregistre que l'empreinte, la taille et le nom d'origine.
//!
//! Arborescence sous la racine (par défaut `RMM_DATA_DIR/packages`) :
//! - `sha256/<64 hexadécimaux>` : un fichier par contenu, partagé si deux versions ont le même
//!   contenu (le chemin ne dit rien de l'organisation, et l'empreinte est calculée par le serveur :
//!   rien n'est révélé à l'envoyeur) ;
//! - `tmp/` : fichiers en cours de réception, hachés au fil de l'eau, renommés à la fin.
//!
//! Le contenu d'un fichier adressé ne change jamais : l'écrire deux fois est sans effet.

use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

/// Empreinte SHA-256 en hexadécimal minuscule.
pub fn sha256_hex(hash: &[u8; 32]) -> String {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(64);
    for byte in hash {
        // L'écriture dans une `String` n'échoue pas.
        if write!(text, "{byte:02x}").is_err() {
            break;
        }
    }
    text
}

/// Erreur du dépôt de fichiers.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Le fichier dépasse la taille permise (plafond par fichier ou quota restant).
    #[error("fichier trop volumineux : {limit} octets au plus")]
    TooLarge { limit: u64 },
    #[error("fichier vide")]
    Empty,
    #[error("entrée-sortie du dépôt de paquets")]
    Io(#[from] io::Error),
}

/// Fichier déposé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredFile {
    pub sha256: [u8; 32],
    pub size: u64,
}

/// Dépôt des fichiers de paquets. Clonable.
#[derive(Debug, Clone)]
pub struct PackageStore {
    root: PathBuf,
}

impl PackageStore {
    /// Ouvre le dépôt, en créant ses répertoires (`0700`) s'ils manquent.
    pub fn open(root: impl Into<PathBuf>) -> io::Result<Self> {
        let store = Self { root: root.into() };
        for dir in [store.root.clone(), store.objects_dir(), store.tmp_dir()] {
            create_private_dir(&dir)?;
        }
        Ok(store)
    }

    /// Supprime les fichiers temporaires laissés par des dépôts interrompus (arrêt du processus
    /// pendant un envoi, #281). À appeler au démarrage du serveur, avant toute réception : un dépôt
    /// en cours y perdrait son fichier.
    pub fn purge_tmp(&self) -> io::Result<usize> {
        let mut removed = 0;
        for entry in std::fs::read_dir(self.tmp_dir())? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                std::fs::remove_file(entry.path())?;
                removed += 1;
            }
        }
        Ok(removed)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn objects_dir(&self) -> PathBuf {
        self.root.join("sha256")
    }

    fn tmp_dir(&self) -> PathBuf {
        self.root.join("tmp")
    }

    /// Chemin du fichier de contenu `sha256`.
    pub fn path_of(&self, sha256: &[u8; 32]) -> PathBuf {
        self.objects_dir().join(sha256_hex(sha256))
    }

    /// Commence la réception d'un fichier d'au plus `max_bytes` octets.
    pub async fn begin_upload(&self, max_bytes: u64) -> Result<Upload, StoreError> {
        let path = self.tmp_dir().join(Uuid::new_v4().simple().to_string());
        let file = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .await?;
        Ok(Upload {
            store: self.clone(),
            file: Some(file),
            path,
            hasher: Sha256::new(),
            size: 0,
            max_bytes,
            done: false,
        })
    }

    /// Supprime le fichier de contenu `sha256` s'il existe.
    pub async fn remove(&self, sha256: &[u8; 32]) -> Result<(), StoreError> {
        match tokio::fs::remove_file(self.path_of(sha256)).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(unix)]
fn create_private_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    if dir.is_dir() {
        return Ok(());
    }
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn create_private_dir(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)
}

/// Fichier en cours de réception. Abandonné (non terminé par [`Upload::finish`]), son fichier
/// temporaire est supprimé.
#[derive(Debug)]
pub struct Upload {
    store: PackageStore,
    file: Option<tokio::fs::File>,
    path: PathBuf,
    hasher: Sha256,
    size: u64,
    max_bytes: u64,
    done: bool,
}

impl Upload {
    /// Octets reçus jusqu'ici.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Ajoute un morceau ; au-delà de la taille permise, [`StoreError::TooLarge`].
    pub async fn write(&mut self, chunk: &[u8]) -> Result<(), StoreError> {
        let len = u64::try_from(chunk.len()).unwrap_or(u64::MAX);
        let size = self.size.saturating_add(len);
        if size > self.max_bytes {
            return Err(StoreError::TooLarge {
                limit: self.max_bytes,
            });
        }
        let file = self
            .file
            .as_mut()
            .ok_or_else(|| io::Error::other("réception déjà close"))?;
        file.write_all(chunk).await?;
        self.hasher.update(chunk);
        self.size = size;
        Ok(())
    }

    /// Termine la réception : le fichier est écrit sur disque puis rangé sous son empreinte.
    pub async fn finish(self) -> Result<StoredFile, StoreError> {
        self.seal().await?.place().await
    }

    /// Termine la réception sans ranger le fichier : il est écrit sur disque et haché, et reste
    /// temporaire jusqu'à [`SealedUpload::place`] (abandonné, il est supprimé). Le dépôt de paquets
    /// enregistre la version en base **avant** de ranger le fichier : une suppression d'orphelin
    /// concurrente (même contenu, autre organisation) ne peut pas emporter un fichier que la base
    /// cite (`Database::remove_package_file_if_unused`).
    pub async fn seal(mut self) -> Result<SealedUpload, StoreError> {
        if self.size == 0 {
            return Err(StoreError::Empty);
        }
        let mut file = self
            .file
            .take()
            .ok_or_else(|| io::Error::other("réception déjà close"))?;
        file.flush().await?;
        file.sync_all().await?;
        drop(file);
        let sha256: [u8; 32] = std::mem::take(&mut self.hasher).finalize().into();
        let file = StoredFile {
            sha256,
            size: self.size,
        };
        Ok(SealedUpload { upload: self, file })
    }
}

/// Fichier reçu et haché, pas encore rangé sous son empreinte. Abandonné, son fichier temporaire
/// est supprimé.
#[derive(Debug)]
pub struct SealedUpload {
    upload: Upload,
    file: StoredFile,
}

impl SealedUpload {
    /// Empreinte et taille du fichier reçu.
    pub fn file(&self) -> StoredFile {
        self.file
    }

    /// Range le fichier sous son empreinte (sans effet si ce contenu est déjà présent).
    pub async fn place(mut self) -> Result<StoredFile, StoreError> {
        let target = self.upload.store.path_of(&self.file.sha256);
        if tokio::fs::try_exists(&target).await? {
            // Même contenu déjà présent : le temporaire est superflu (supprimé par `Drop`).
            return Ok(self.file);
        }
        tokio::fs::rename(&self.upload.path, &target).await?;
        self.upload.done = true;
        Ok(self.file)
    }
}

impl Drop for Upload {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        self.file.take();
        if let Err(error) = std::fs::remove_file(&self.path)
            && error.kind() != io::ErrorKind::NotFound
        {
            tracing::warn!(%error, path = %self.path.display(), "fichier temporaire de paquet non supprimé");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("rmm-store-{name}-{}", Uuid::new_v4().simple()))
    }

    #[test]
    fn l_empreinte_s_ecrit_en_hexadecimal_minuscule() {
        let mut hash = [0u8; 32];
        hash[0] = 0xab;
        hash[31] = 0x01;
        let text = sha256_hex(&hash);
        assert_eq!(text.len(), 64);
        assert!(text.starts_with("ab00"));
        assert!(text.ends_with("01"));
    }

    /// #281 : les temporaires d'un dépôt interrompu par l'arrêt du processus sont supprimés au
    /// démarrage ; les fichiers rangés restent.
    #[tokio::test]
    async fn les_temporaires_laisses_sont_supprimes_au_demarrage() {
        let root = temp_root("purge");
        let store = PackageStore::open(&root).expect("dépôt");
        let mut kept = store.begin_upload(1024).await.expect("début");
        kept.write(b"contenu").await.expect("morceau");
        let stored = kept.finish().await.expect("fin");
        std::fs::write(root.join("tmp").join("orphelin"), b"reste").expect("orphelin");
        assert_eq!(store.purge_tmp().expect("purge"), 1);
        assert_eq!(std::fs::read_dir(root.join("tmp")).expect("tmp").count(), 0);
        assert!(store.path_of(&stored.sha256).exists());
    }

    #[tokio::test]
    async fn un_fichier_est_range_sous_son_empreinte_et_le_temporaire_disparait() {
        let root = temp_root("ok");
        let store = PackageStore::open(&root).expect("dépôt");
        let mut upload = store.begin_upload(1024).await.expect("début");
        upload.write(b"bonjour ").await.expect("morceau");
        upload.write(b"le monde").await.expect("morceau");
        let stored = upload.finish().await.expect("fin");
        let expected: [u8; 32] = Sha256::digest(b"bonjour le monde").into();
        assert_eq!(stored.sha256, expected);
        assert_eq!(stored.size, 16);
        let content = std::fs::read(store.path_of(&expected)).expect("lecture");
        assert_eq!(content, b"bonjour le monde");

        // Même contenu une seconde fois : même emplacement, aucun temporaire laissé.
        let mut again = store.begin_upload(1024).await.expect("début");
        again.write(b"bonjour le monde").await.expect("morceau");
        assert_eq!(again.finish().await.expect("fin").sha256, expected);
        let leftovers = std::fs::read_dir(root.join("tmp")).expect("tmp").count();
        assert_eq!(leftovers, 0);

        store.remove(&expected).await.expect("suppression");
        assert!(!store.path_of(&expected).exists());
        store
            .remove(&expected)
            .await
            .expect("suppression idempotente");
        std::fs::remove_dir_all(&root).expect("nettoyage");
    }

    #[tokio::test]
    async fn un_fichier_scelle_n_est_range_qu_a_la_demande_et_abandonne_il_disparait() {
        let root = temp_root("scelle");
        let store = PackageStore::open(&root).expect("dépôt");
        let mut upload = store.begin_upload(1024).await.expect("début");
        upload.write(b"contenu scelle").await.expect("morceau");
        let sealed = upload.seal().await.expect("scellé");
        let expected: [u8; 32] = Sha256::digest(b"contenu scelle").into();
        assert_eq!(sealed.file().sha256, expected);
        assert!(!store.path_of(&expected).exists(), "pas encore rangé");
        drop(sealed);
        assert_eq!(std::fs::read_dir(root.join("tmp")).expect("tmp").count(), 0);
        assert!(!store.path_of(&expected).exists());

        let mut upload = store.begin_upload(1024).await.expect("début");
        upload.write(b"contenu scelle").await.expect("morceau");
        let sealed = upload.seal().await.expect("scellé");
        // Rangé à la demande, sous son empreinte.
        assert_eq!(sealed.place().await.expect("rangé").sha256, expected);
        assert_eq!(
            std::fs::read(store.path_of(&expected)).expect("lecture"),
            b"contenu scelle"
        );
        std::fs::remove_dir_all(&root).expect("nettoyage");
    }

    #[tokio::test]
    async fn un_fichier_trop_gros_est_refuse_et_rien_ne_reste() {
        let root = temp_root("gros");
        let store = PackageStore::open(&root).expect("dépôt");
        let mut upload = store.begin_upload(10).await.expect("début");
        upload.write(b"0123456789").await.expect("dans la limite");
        assert!(matches!(
            upload.write(b"x").await,
            Err(StoreError::TooLarge { limit: 10 })
        ));
        drop(upload);
        let leftovers = std::fs::read_dir(root.join("tmp")).expect("tmp").count();
        assert_eq!(leftovers, 0);
        let empty = store.begin_upload(10).await.expect("début");
        assert!(matches!(empty.finish().await, Err(StoreError::Empty)));
        std::fs::remove_dir_all(&root).expect("nettoyage");
    }
}
