//! Identité de l'agent (S4) : clé Ed25519 générée **sur le poste** au premier démarrage, jamais
//! exportée, et clé publique du serveur enregistrée à l'enrôlement.
//!
//! Le stockage passe par [`KeyStore`] : [`FileKeyStore`] (fichiers 0600, écriture atomique) sert
//! sous Linux et dans les tests ; `agent-windows` fournit une implémentation protégée par DPAPI.

use std::io;
use std::path::{Path, PathBuf};

use ed25519_dalek::SigningKey;
use rmm_protocol::ids::AgentId;
use zeroize::Zeroizing;

use crate::fsutil;

/// Stockage persistant des clés de l'agent.
pub trait KeyStore: Send + Sync {
    /// Clé privée de l'agent, si elle existe déjà.
    fn load_agent_key(&self) -> Result<Option<SigningKey>, KeyStoreError>;
    /// Enregistre la clé privée de l'agent. Appelée une seule fois, au premier démarrage.
    fn store_agent_key(&self, key: &SigningKey) -> Result<(), KeyStoreError>;
    /// Clé publique d'identité du serveur, enregistrée au premier enrôlement réussi.
    fn load_server_key(&self) -> Result<Option<[u8; 32]>, KeyStoreError>;
    fn store_server_key(&self, key: &[u8; 32]) -> Result<(), KeyStoreError>;
}

#[derive(Debug, thiserror::Error)]
pub enum KeyStoreError {
    #[error("accès à {path} : {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("contenu invalide dans {0}")]
    Corrupt(PathBuf),
    #[error("aléa du système indisponible : {0}")]
    Random(String),
    /// Erreur propre à une implémentation (DPAPI…).
    #[error("magasin de clés : {0}")]
    Backend(String),
}

/// Charge la clé de l'agent, ou la génère et l'enregistre au premier démarrage.
pub fn load_or_create_agent_key(store: &dyn KeyStore) -> Result<SigningKey, KeyStoreError> {
    if let Some(key) = store.load_agent_key()? {
        return Ok(key);
    }
    let key = generate_signing_key()?;
    store.store_agent_key(&key)?;
    let id = AgentId::from_public_key(&key.verifying_key().to_bytes());
    tracing::info!(agent_id = %id, "identité de l'agent créée sur le poste");
    Ok(key)
}

/// Génère une clé Ed25519 à partir de l'aléa du système d'exploitation.
pub fn generate_signing_key() -> Result<SigningKey, KeyStoreError> {
    let mut seed = Zeroizing::new([0u8; 32]);
    getrandom::fill(&mut seed[..]).map_err(|error| KeyStoreError::Random(error.to_string()))?;
    Ok(SigningKey::from_bytes(&seed))
}

/// Clés dans deux fichiers d'un répertoire privé : `agent.key` (graine Ed25519, 0600) et
/// `server.pub` (clé publique du serveur).
#[derive(Debug, Clone)]
pub struct FileKeyStore {
    dir: PathBuf,
}

const AGENT_KEY_FILE: &str = "agent.key";
const SERVER_KEY_FILE: &str = "server.pub";

impl FileKeyStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn agent_key_path(&self) -> PathBuf {
        self.dir.join(AGENT_KEY_FILE)
    }

    pub fn server_key_path(&self) -> PathBuf {
        self.dir.join(SERVER_KEY_FILE)
    }

    fn read_32(path: &Path) -> Result<Option<Zeroizing<[u8; 32]>>, KeyStoreError> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => Zeroizing::new(bytes),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(KeyStoreError::Io {
                    path: path.to_owned(),
                    source,
                });
            }
        };
        let array: [u8; 32] = bytes
            .as_slice()
            .try_into()
            .map_err(|_| KeyStoreError::Corrupt(path.to_owned()))?;
        Ok(Some(Zeroizing::new(array)))
    }

    fn write(&self, name: &str, bytes: &[u8]) -> Result<(), KeyStoreError> {
        fsutil::create_private_dir(&self.dir).map_err(|source| KeyStoreError::Io {
            path: self.dir.clone(),
            source,
        })?;
        let path = self.dir.join(name);
        fsutil::write_atomic_private(&path, bytes)
            .map_err(|source| KeyStoreError::Io { path, source })
    }

    #[cfg(unix)]
    fn warn_if_readable_by_others(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        match std::fs::metadata(path) {
            Ok(metadata) if metadata.permissions().mode() & 0o077 != 0 => tracing::warn!(
                path = %path.display(),
                "la clé de l'agent est lisible par d'autres comptes que son propriétaire"
            ),
            Ok(_) => {}
            Err(error) => tracing::warn!(path = %path.display(), %error, "permissions illisibles"),
        }
    }

    #[cfg(not(unix))]
    fn warn_if_readable_by_others(_path: &Path) {}
}

impl KeyStore for FileKeyStore {
    fn load_agent_key(&self) -> Result<Option<SigningKey>, KeyStoreError> {
        let path = self.agent_key_path();
        let Some(seed) = Self::read_32(&path)? else {
            return Ok(None);
        };
        Self::warn_if_readable_by_others(&path);
        Ok(Some(SigningKey::from_bytes(&seed)))
    }

    fn store_agent_key(&self, key: &SigningKey) -> Result<(), KeyStoreError> {
        let seed = Zeroizing::new(key.to_bytes());
        self.write(AGENT_KEY_FILE, &seed[..])
    }

    fn load_server_key(&self) -> Result<Option<[u8; 32]>, KeyStoreError> {
        Ok(Self::read_32(&self.server_key_path())?.map(|key| *key))
    }

    fn store_server_key(&self, key: &[u8; 32]) -> Result<(), KeyStoreError> {
        self.write(SERVER_KEY_FILE, key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_cle_est_creee_une_fois_puis_relue() {
        let dir = tempfile::tempdir().expect("répertoire");
        let store = FileKeyStore::new(dir.path().join("etat"));
        let first = load_or_create_agent_key(&store).expect("création");
        let again = load_or_create_agent_key(&store).expect("relecture");
        assert_eq!(first.to_bytes(), again.to_bytes());
        let other = generate_signing_key().expect("génération");
        assert_ne!(first.to_bytes(), other.to_bytes(), "l'aléa doit varier");
    }

    #[cfg(unix)]
    #[test]
    fn la_cle_est_reservee_au_proprietaire() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("répertoire");
        let store = FileKeyStore::new(dir.path().join("etat"));
        load_or_create_agent_key(&store).expect("création");
        let mode = std::fs::metadata(store.agent_key_path())
            .expect("métadonnées")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        let dir_mode = std::fs::metadata(dir.path().join("etat"))
            .expect("métadonnées")
            .permissions()
            .mode();
        assert_eq!(dir_mode & 0o777, 0o700);
    }

    #[test]
    fn la_cle_du_serveur_fait_l_aller_retour() {
        let dir = tempfile::tempdir().expect("répertoire");
        let store = FileKeyStore::new(dir.path());
        assert_eq!(store.load_server_key().expect("lecture"), None);
        store.store_server_key(&[9u8; 32]).expect("écriture");
        assert_eq!(store.load_server_key().expect("lecture"), Some([9u8; 32]));
    }

    #[test]
    fn un_fichier_de_cle_tronque_est_refuse() {
        let dir = tempfile::tempdir().expect("répertoire");
        let store = FileKeyStore::new(dir.path());
        std::fs::write(store.agent_key_path(), [1u8; 31]).expect("écriture");
        assert!(matches!(
            store.load_agent_key(),
            Err(KeyStoreError::Corrupt(_))
        ));
    }
}
