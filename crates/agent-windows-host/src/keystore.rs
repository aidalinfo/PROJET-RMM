//! Magasin de clés de l'agent : `rmm_agent::KeyStore` au-dessus du stockage DPAPI de
//! `rmm-agent-windows`.

use std::path::PathBuf;

use ed25519_dalek::SigningKey;
use rmm_agent::{KeyStore, KeyStoreError};
use rmm_agent_windows::keystore::{self as windows_keystore, Dpapi, ProtectedKeyStore};
use zeroize::Zeroizing;

pub struct DpapiKeyStore(ProtectedKeyStore<Dpapi>);

impl DpapiKeyStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self(ProtectedKeyStore::new(dir, Dpapi))
    }
}

fn convert(error: windows_keystore::KeyStoreError) -> KeyStoreError {
    match error {
        windows_keystore::KeyStoreError::Io { path, source } => KeyStoreError::Io { path, source },
        windows_keystore::KeyStoreError::Corrupt(path) => KeyStoreError::Corrupt(path),
        windows_keystore::KeyStoreError::Protection(message) => KeyStoreError::Backend(message),
    }
}

impl KeyStore for DpapiKeyStore {
    fn load_agent_key(&self) -> Result<Option<SigningKey>, KeyStoreError> {
        let seed = self.0.load_agent_key().map_err(convert)?;
        Ok(seed.map(|seed| SigningKey::from_bytes(&seed)))
    }

    fn store_agent_key(&self, key: &SigningKey) -> Result<(), KeyStoreError> {
        let seed = Zeroizing::new(key.to_bytes());
        self.0.store_agent_key(&seed).map_err(convert)
    }

    fn load_server_key(&self) -> Result<Option<[u8; 32]>, KeyStoreError> {
        self.0.load_server_key().map_err(convert)
    }

    fn store_server_key(&self, key: &[u8; 32]) -> Result<(), KeyStoreError> {
        self.0.store_server_key(key).map_err(convert)
    }
}
