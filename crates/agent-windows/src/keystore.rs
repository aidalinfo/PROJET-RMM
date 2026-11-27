//! Stockage de la clé de l'agent (S4) : graine Ed25519 **chiffrée par DPAPI** dans la portée du
//! compte du service (`SYSTEM`), sous `C:\ProgramData\rmm`, répertoire réservé à `SYSTEM` et aux
//! administrateurs.
//!
//! La logique de fichiers (format, écriture atomique, fichier abîmé) est portable et testée sous
//! Linux avec un [`Protector`] factice ; seul [`Dpapi`] appelle le système.
//!
//! Portée DPAPI : **utilisateur** (pas `CRYPTPROTECT_LOCAL_MACHINE`). Le service tourne en `SYSTEM`,
//! donc seul un processus `SYSTEM` du même poste peut déchiffrer la clé ; un administrateur qui lance
//! `rmm-agent run` depuis sa propre session ne la lit pas (il faut passer par le service).

use std::hash::BuildHasher;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use zeroize::Zeroizing;

/// Chiffrement local d'un petit secret.
pub trait Protector: Send + Sync {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, KeyStoreError>;
    fn unprotect(&self, blob: &[u8]) -> Result<Zeroizing<Vec<u8>>, KeyStoreError>;
}

#[derive(Debug, thiserror::Error)]
pub enum KeyStoreError {
    #[error("accès à {path} : {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("contenu invalide dans {0}")]
    Corrupt(PathBuf),
    #[error("protection de la clé : {0}")]
    Protection(String),
}

/// Fichier de la clé de l'agent, chiffrée.
pub const AGENT_KEY_FILE: &str = "agent.key.dpapi";
/// Fichier de la clé publique du serveur (non secrète ; protégée en écriture par l'ACL du
/// répertoire).
pub const SERVER_KEY_FILE: &str = "server.pub";

/// En-tête du fichier chiffré : format et version.
const MAGIC: &[u8; 4] = b"RMMK";
const FORMAT_VERSION: u8 = 1;

/// Clés de l'agent dans un répertoire privé, la clé privée chiffrée par `P`.
#[derive(Debug)]
pub struct ProtectedKeyStore<P> {
    dir: PathBuf,
    protector: P,
}

impl<P: Protector> ProtectedKeyStore<P> {
    pub fn new(dir: impl Into<PathBuf>, protector: P) -> Self {
        Self {
            dir: dir.into(),
            protector,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn agent_key_path(&self) -> PathBuf {
        self.dir.join(AGENT_KEY_FILE)
    }

    pub fn server_key_path(&self) -> PathBuf {
        self.dir.join(SERVER_KEY_FILE)
    }

    /// Graine Ed25519 de l'agent, si elle existe.
    pub fn load_agent_key(&self) -> Result<Option<Zeroizing<[u8; 32]>>, KeyStoreError> {
        ensure_private_dir(&self.dir)?;
        let path = self.agent_key_path();
        let Some(blob) = read_optional(&path)? else {
            return Ok(None);
        };
        let protected = blob
            .strip_prefix(MAGIC.as_slice())
            .and_then(|rest| rest.split_first())
            .filter(|(version, _)| **version == FORMAT_VERSION)
            .map(|(_, protected)| protected)
            .ok_or_else(|| KeyStoreError::Corrupt(path.clone()))?;
        let plain = self.protector.unprotect(protected)?;
        let seed: [u8; 32] = plain
            .as_slice()
            .try_into()
            .map_err(|_| KeyStoreError::Corrupt(path))?;
        Ok(Some(Zeroizing::new(seed)))
    }

    /// Enregistre la graine de l'agent, chiffrée.
    pub fn store_agent_key(&self, seed: &[u8; 32]) -> Result<(), KeyStoreError> {
        let protected = self.protector.protect(seed)?;
        let mut blob = Vec::with_capacity(MAGIC.len() + 1 + protected.len());
        blob.extend_from_slice(MAGIC);
        blob.push(FORMAT_VERSION);
        blob.extend_from_slice(&protected);
        self.write(AGENT_KEY_FILE, &blob)
    }

    pub fn load_server_key(&self) -> Result<Option<[u8; 32]>, KeyStoreError> {
        ensure_private_dir(&self.dir)?;
        let path = self.server_key_path();
        let Some(bytes) = read_optional(&path)? else {
            return Ok(None);
        };
        let key: [u8; 32] = bytes
            .as_slice()
            .try_into()
            .map_err(|_| KeyStoreError::Corrupt(path))?;
        Ok(Some(key))
    }

    pub fn store_server_key(&self, key: &[u8; 32]) -> Result<(), KeyStoreError> {
        self.write(SERVER_KEY_FILE, key)
    }

    fn write(&self, name: &str, contents: &[u8]) -> Result<(), KeyStoreError> {
        ensure_private_dir(&self.dir)?;
        let path = self.dir.join(name);
        write_atomic(&path, contents).map_err(|source| KeyStoreError::Io { path, source })
    }
}

fn read_optional(path: &Path) -> Result<Option<Zeroizing<Vec<u8>>>, KeyStoreError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(Zeroizing::new(bytes))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(KeyStoreError::Io {
            path: path.to_owned(),
            source,
        }),
    }
}

/// Fichier temporaire voisin, synchronisé, puis renommé par-dessus la cible : une coupure laisse
/// l'ancien contenu ou le nouveau, jamais un fichier tronqué. Le fichier hérite de l'ACL du
/// répertoire, qui doit être un répertoire privé déjà validé ([`ensure_private_dir`]).
///
/// Le temporaire porte un nom aléatoire ([`temporary_path`]) et est créé en **exclusivité**
/// (`CREATE_NEW`) : un fichier ou un lien déposé à l'avance n'est jamais réutilisé ni suivi, et le
/// renommage remplace la cible elle-même, pas ce vers quoi elle pointerait.
pub(crate) fn write_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    let temporary = temporary_path(path);
    let result = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, path)
    })();
    if let Err(error) = &result {
        match std::fs::remove_file(&temporary) {
            Ok(()) => {}
            Err(removal) if removal.kind() == io::ErrorKind::NotFound => {}
            Err(removal) => {
                return Err(io::Error::new(
                    error.kind(),
                    format!(
                        "{error} ; fichier temporaire {} non supprimé : {removal}",
                        temporary.display()
                    ),
                ));
            }
        }
    }
    result
}

/// Nom du fichier temporaire de `path`, dans le même répertoire : `.<nom>.<16 chiffres
/// hexadécimaux aléatoires>.tmp`. Imprévisible et unique dans le processus (compteur dans
/// l'entrée du hachage à clé aléatoire) ; l'exclusivité reste garantie par `CREATE_NEW`.
pub(crate) fn temporary_path(path: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    let random = std::collections::hash_map::RandomState::new().hash_one((
        nanos,
        NEXT.fetch_add(1, Ordering::Relaxed),
        std::process::id(),
    ));
    path.with_file_name(format!(".{name}.{random:016x}.tmp"))
}

/// Crée ou valide le répertoire privé `dir` : sous Windows, chaque niveau sous
/// `C:\ProgramData\rmm` doit être un vrai répertoire (pas une jonction ni un lien) appartenant à
/// `SYSTEM` ou aux administrateurs, sinon l'opération échoue ; la liste de contrôle protégée est
/// reposée. À appeler avant toute lecture ou écriture dans `dir`.
#[cfg(windows)]
pub fn ensure_private_dir(dir: &Path) -> Result<(), KeyStoreError> {
    crate::acl::ensure_private_dir(dir)
        .map_err(|error| KeyStoreError::Protection(error.to_string()))
}

/// Hors Windows (tests) : simple création.
#[cfg(not(windows))]
pub fn ensure_private_dir(dir: &Path) -> Result<(), KeyStoreError> {
    std::fs::create_dir_all(dir).map_err(|source| KeyStoreError::Io {
        path: dir.to_owned(),
        source,
    })
}

/// DPAPI (`CryptProtectData`), portée du compte appelant, sans interface utilisateur.
#[cfg(windows)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Dpapi;

/// Entropie complémentaire propre à l'agent : un autre programme du compte `SYSTEM` qui appelle
/// DPAPI sans la connaître ne déchiffre pas la clé.
#[cfg(windows)]
const DPAPI_ENTROPY: &[u8] = b"rmm-agent/agent-key/v1";

#[cfg(windows)]
impl Protector for Dpapi {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, KeyStoreError> {
        dpapi::protect(plain, DPAPI_ENTROPY)
            .map(|blob| blob.to_vec())
            .map_err(|error| KeyStoreError::Protection(error.to_string()))
    }

    fn unprotect(&self, blob: &[u8]) -> Result<Zeroizing<Vec<u8>>, KeyStoreError> {
        dpapi::unprotect(blob, DPAPI_ENTROPY)
            .map_err(|error| KeyStoreError::Protection(error.to_string()))
    }
}

#[cfg(windows)]
mod dpapi {
    use windows::Win32::Foundation::HLOCAL;
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    use windows::core::{Owned, PCWSTR};
    use zeroize::Zeroizing;

    use crate::SystemError;

    fn input(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB, SystemError> {
        Ok(CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(bytes.len())
                .map_err(|_| SystemError::other("CryptProtectData", "donnée trop grande"))?,
            pbData: bytes.as_ptr().cast_mut(),
        })
    }

    /// Copie la sortie allouée par le système puis la libère (`LocalFree`).
    fn take_output(output: CRYPT_INTEGER_BLOB) -> Zeroizing<Vec<u8>> {
        // SAFETY : `pbData` a été alloué par LocalAlloc dans l'appel ; il est confié à `Owned` qui
        // le libère, après copie de `cbData` octets.
        let owned = unsafe { Owned::new(HLOCAL(output.pbData.cast())) };
        let bytes = if output.pbData.is_null() {
            Vec::new()
        } else {
            // SAFETY : tampon de `cbData` octets valide jusqu'à la libération par `owned`.
            unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec()
        };
        drop(owned);
        Zeroizing::new(bytes)
    }

    pub(super) fn protect(plain: &[u8], entropy: &[u8]) -> Result<Zeroizing<Vec<u8>>, SystemError> {
        let data = input(plain)?;
        let entropy = input(entropy)?;
        let mut output = CRYPT_INTEGER_BLOB::default();
        // SAFETY : entrées vivantes pendant l'appel ; la sortie est reprise par `take_output`.
        unsafe {
            CryptProtectData(
                &data,
                PCWSTR::null(),
                Some(&entropy),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
        .map_err(|error| SystemError::from_windows("CryptProtectData", &error))?;
        Ok(take_output(output))
    }

    pub(super) fn unprotect(
        blob: &[u8],
        entropy: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, SystemError> {
        let data = input(blob)?;
        let entropy = input(entropy)?;
        let mut output = CRYPT_INTEGER_BLOB::default();
        // SAFETY : entrées vivantes pendant l'appel ; la sortie est reprise par `take_output`.
        unsafe {
            CryptUnprotectData(
                &data,
                None,
                Some(&entropy),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
        .map_err(|error| SystemError::from_windows("CryptUnprotectData", &error))?;
        Ok(take_output(output))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chiffrement factice : XOR, pour vérifier que le fichier ne contient pas la graine en clair.
    struct Xor;

    impl Protector for Xor {
        fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, KeyStoreError> {
            Ok(plain.iter().map(|b| b ^ 0x5A).collect())
        }

        fn unprotect(&self, blob: &[u8]) -> Result<Zeroizing<Vec<u8>>, KeyStoreError> {
            Ok(Zeroizing::new(blob.iter().map(|b| b ^ 0x5A).collect()))
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "rmm-keystore-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).expect("ancien répertoire");
        }
        std::fs::create_dir_all(&dir).expect("répertoire");
        dir
    }

    #[test]
    fn la_cle_fait_l_aller_retour_sans_apparaitre_en_clair() {
        let dir = temp_dir("aller");
        let store = ProtectedKeyStore::new(dir.join("etat"), Xor);
        assert!(store.load_agent_key().expect("lecture").is_none());
        let seed = [7u8; 32];
        store.store_agent_key(&seed).expect("écriture");
        let on_disk = std::fs::read(store.agent_key_path()).expect("fichier");
        assert!(on_disk.starts_with(b"RMMK\x01"));
        assert!(!on_disk.windows(32).any(|window| window == seed));
        let loaded = store.load_agent_key().expect("relecture").expect("clé");
        assert_eq!(*loaded, seed);
        let leftovers: Vec<_> = std::fs::read_dir(dir.join("etat"))
            .expect("liste")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
        std::fs::remove_dir_all(dir).expect("nettoyage");
    }

    #[test]
    fn un_fichier_abime_est_refuse() {
        let dir = temp_dir("abime");
        let store = ProtectedKeyStore::new(&dir, Xor);
        std::fs::write(store.agent_key_path(), b"XXXX\x01abc").expect("écriture");
        assert!(matches!(
            store.load_agent_key(),
            Err(KeyStoreError::Corrupt(_))
        ));
        std::fs::write(store.agent_key_path(), b"RMMK\x02abc").expect("écriture");
        assert!(matches!(
            store.load_agent_key(),
            Err(KeyStoreError::Corrupt(_))
        ));
        let mut short = b"RMMK\x01".to_vec();
        short.extend_from_slice(&[0x5A; 31]);
        std::fs::write(store.agent_key_path(), short).expect("écriture");
        assert!(matches!(
            store.load_agent_key(),
            Err(KeyStoreError::Corrupt(_))
        ));
        std::fs::remove_dir_all(dir).expect("nettoyage");
    }

    #[test]
    fn le_nom_temporaire_est_voisin_cache_et_jamais_le_meme() {
        let target = Path::new("/etat/agent.toml");
        let first = temporary_path(target);
        let second = temporary_path(target);
        assert_ne!(first, second);
        for temporary in [&first, &second] {
            assert_eq!(temporary.parent(), target.parent());
            let name = temporary
                .file_name()
                .expect("nom")
                .to_string_lossy()
                .into_owned();
            let random = name
                .strip_prefix(".agent.toml.")
                .and_then(|rest| rest.strip_suffix(".tmp"))
                .expect("forme .<nom>.<aléa>.tmp");
            assert_eq!(random.len(), 16, "{name}");
            assert!(random.bytes().all(|b| b.is_ascii_hexdigit()), "{name}");
        }
        assert_ne!(first, PathBuf::from("/etat/agent.toml.tmp"));
    }

    #[test]
    fn un_temporaire_depose_a_l_avance_n_est_ni_reutilise_ni_touche() {
        let dir = temp_dir("depose");
        let target = dir.join("agent.toml");
        let planted = dir.join("agent.toml.tmp");
        std::fs::write(&planted, b"piege").expect("dépôt");
        write_atomic(&target, b"vrai").expect("écriture");
        assert_eq!(std::fs::read(&target).expect("cible"), b"vrai");
        assert_eq!(std::fs::read(&planted).expect("dépôt"), b"piege");
        let names: Vec<String> = std::fs::read_dir(&dir)
            .expect("liste")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
        std::fs::remove_dir_all(dir).expect("nettoyage");
    }

    #[test]
    fn la_cle_du_serveur_fait_l_aller_retour() {
        let dir = temp_dir("serveur");
        let store = ProtectedKeyStore::new(&dir, Xor);
        assert_eq!(store.load_server_key().expect("lecture"), None);
        store.store_server_key(&[9u8; 32]).expect("écriture");
        assert_eq!(store.load_server_key().expect("lecture"), Some([9u8; 32]));
        std::fs::write(store.server_key_path(), [1u8; 31]).expect("écriture");
        assert!(matches!(
            store.load_server_key(),
            Err(KeyStoreError::Corrupt(_))
        ));
        std::fs::remove_dir_all(dir).expect("nettoyage");
    }
}
