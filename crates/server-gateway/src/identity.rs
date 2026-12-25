//! Matériel cryptographique du serveur (B1, B2) : certificat TLS de l'écouteur agents et clé
//! d'identité Ed25519.
//!
//! - **Certificat TLS** : fourni (PEM, chaîne et clé) ou, à défaut, généré au premier démarrage et
//!   conservé dans le répertoire de données. Les agents **épinglent** son empreinte SHA-256 (S3) : il
//!   doit rester le même d'un redémarrage à l'autre, et sa perte oblige à réinstaller le parc.
//! - **Clé d'identité Ed25519** : générée au premier démarrage. Les agents l'enregistrent à
//!   l'enrôlement et refusent ensuite toute autre clé : sa perte a le même effet.
//!
//! Les fichiers générés sont créés en `0600` dans un répertoire `0700`, jamais écrasés.

use std::fmt;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ed25519_dalek::SigningKey;
use rmm_protocol::handshake::certificate_fingerprint;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use zeroize::Zeroizing;

use crate::cert_validity::{Validity, certificate_validity};

/// Clé d'identité Ed25519 du serveur : les 32 octets bruts de la graine.
pub const SERVER_KEY_FILE: &str = "server-identity.key";
/// Certificat TLS généré de l'écouteur agents (PEM).
pub const TLS_CERT_FILE: &str = "agent-tls.crt";
/// Clé privée du certificat TLS généré (PEM, PKCS#8).
pub const TLS_KEY_FILE: &str = "agent-tls.key";

/// Échec du chargement ou de la création du matériel cryptographique. Aucune variante ne porte de
/// contenu de clé.
#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("{path} : {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{path} : contenu invalide ({reason})")]
    Invalid { path: PathBuf, reason: String },
    /// Un seul des deux fichiers du certificat généré existe : on ne régénère pas, les agents
    /// épinglent le certificat.
    #[error(
        "certificat TLS incomplet dans {0} : {TLS_CERT_FILE} et {TLS_KEY_FILE} vont ensemble, \
         restaurer la sauvegarde"
    )]
    IncompleteCertificate(PathBuf),
    #[error("génération du certificat TLS : {0}")]
    Generate(#[from] rcgen::Error),
    #[error("aléa du système indisponible")]
    Random,
    #[error("configuration TLS : {0}")]
    Tls(#[from] rustls::Error),
}

/// Où trouver (ou créer) le matériel cryptographique.
#[derive(Debug, Clone)]
pub struct IdentityFiles {
    /// Répertoire des données du serveur : clé d'identité et certificat généré.
    pub data_dir: PathBuf,
    /// Certificat (chaîne PEM, la feuille en premier) et clé privée (PEM) fournis. Sinon, le
    /// certificat est généré dans `data_dir`.
    pub provided_tls: Option<(PathBuf, PathBuf)>,
    /// Noms (DNS ou adresses IP) inscrits dans le certificat généré. Les agents ne vérifient que
    /// l'empreinte, mais un nom juste aide au diagnostic.
    pub hostnames: Vec<String>,
}

/// Matériel cryptographique chargé.
pub struct ServerIdentity {
    certificate_chain: Vec<CertificateDer<'static>>,
    tls_key: PrivateKeyDer<'static>,
    certificate_sha256: [u8; 32],
    certificate_provided: bool,
    signing_key: SigningKey,
}

impl fmt::Debug for ServerIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerIdentity")
            .field("certificate_sha256", &self.certificate_fingerprint_hex())
            .field("server_public_key", &hex::encode(self.server_public_key()))
            .finish_non_exhaustive()
    }
}

impl ServerIdentity {
    /// Charge le matériel existant, ou crée ce qui manque au premier démarrage.
    pub fn load_or_create(files: &IdentityFiles) -> Result<Self, IdentityError> {
        create_private_dir(&files.data_dir)?;
        let signing_key = load_or_create_server_key(&files.data_dir.join(SERVER_KEY_FILE))?;
        let (cert_path, key_path) = match &files.provided_tls {
            Some((cert, key)) => (cert.clone(), key.clone()),
            None => {
                let cert = files.data_dir.join(TLS_CERT_FILE);
                let key = files.data_dir.join(TLS_KEY_FILE);
                match (cert.exists(), key.exists()) {
                    (true, true) => {}
                    (false, false) => generate_certificate(&cert, &key, &files.hostnames)?,
                    _ => return Err(IdentityError::IncompleteCertificate(files.data_dir.clone())),
                }
                (cert, key)
            }
        };
        let certificate_chain = load_certificates(&cert_path)?;
        let tls_key = load_private_key(&key_path)?;
        let certificate_sha256 = certificate_chain
            .first()
            .map(|leaf| certificate_fingerprint(leaf.as_ref()))
            .ok_or_else(|| IdentityError::Invalid {
                path: cert_path.clone(),
                reason: "aucun certificat".into(),
            })?;
        let identity = Self {
            certificate_chain,
            tls_key,
            certificate_sha256,
            certificate_provided: files.provided_tls.is_some(),
            signing_key,
        };
        // Vérifie tout de suite que la clé correspond au certificat.
        identity.tls_server_config()?;
        Ok(identity)
    }

    /// Empreinte SHA-256 du certificat TLS (la feuille), celle que l'installeur de l'agent épingle.
    pub fn certificate_sha256(&self) -> [u8; 32] {
        self.certificate_sha256
    }

    /// Empreinte en hexadécimal minuscule, au format de `server_certificate_sha256` de l'agent.
    pub fn certificate_fingerprint_hex(&self) -> String {
        hex::encode(self.certificate_sha256)
    }

    /// Validité du certificat (la feuille), si elle se lit. Celui généré au premier démarrage court
    /// jusqu'en 4096 : l'échéance n'a de sens que pour un certificat fourni.
    pub fn certificate_validity(&self) -> Option<Validity> {
        certificate_validity(self.certificate_chain.first()?.as_ref())
    }

    /// Le certificat est-il fourni par l'exploitant (`RMM_AGENT_TLS_CERT`) plutôt que généré ?
    pub fn certificate_provided(&self) -> bool {
        self.certificate_provided
    }

    /// Clé publique d'identité du serveur.
    pub fn server_public_key(&self) -> [u8; 32] {
        self.signing_key.verifying_key().to_bytes()
    }

    pub(crate) fn signing_key(&self) -> &SigningKey {
        &self.signing_key
    }

    /// Configuration TLS de l'écouteur agents : TLS 1.3 seul, fournisseur `ring`, pas de certificat
    /// client (l'agent prouve son identité par la poignée de main applicative).
    pub(crate) fn tls_server_config(&self) -> Result<Arc<rustls::ServerConfig>, IdentityError> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_no_client_auth()
            .with_single_cert(self.certificate_chain.clone(), self.tls_key.clone_key())?;
        Ok(Arc::new(config))
    }
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> IdentityError + '_ {
    move |source| IdentityError::Io {
        path: path.to_owned(),
        source,
    }
}

fn load_or_create_server_key(path: &Path) -> Result<SigningKey, IdentityError> {
    match std::fs::read(path) {
        Ok(bytes) => {
            let bytes = Zeroizing::new(bytes);
            let Ok(seed) = <[u8; 32]>::try_from(bytes.as_slice()) else {
                return Err(IdentityError::Invalid {
                    path: path.to_owned(),
                    reason: "32 octets attendus".into(),
                });
            };
            let seed = Zeroizing::new(seed);
            warn_if_readable_by_others(path);
            Ok(SigningKey::from_bytes(&seed))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let mut seed = Zeroizing::new([0u8; 32]);
            getrandom::fill(seed.as_mut()).map_err(|_| IdentityError::Random)?;
            write_private_new(path, seed.as_ref())?;
            tracing::info!(path = %path.display(), "clé d'identité du serveur créée : à sauvegarder");
            Ok(SigningKey::from_bytes(&seed))
        }
        Err(source) => Err(IdentityError::Io {
            path: path.to_owned(),
            source,
        }),
    }
}

fn generate_certificate(
    cert_path: &Path,
    key_path: &Path,
    hostnames: &[String],
) -> Result<(), IdentityError> {
    let names = if hostnames.is_empty() {
        vec!["localhost".to_owned()]
    } else {
        hostnames.to_vec()
    };
    let key_pair = rcgen::KeyPair::generate()?;
    let mut params = rcgen::CertificateParams::new(names)?;
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "rmm agents");
    let certificate = params.self_signed(&key_pair)?;
    let key_pem = Zeroizing::new(key_pair.serialize_pem());
    write_private_new(key_path, key_pem.as_bytes())?;
    write_private_new(cert_path, certificate.pem().as_bytes())?;
    tracing::info!(
        path = %cert_path.display(),
        "certificat TLS de l'écouteur agents généré : à sauvegarder avec sa clé"
    );
    Ok(())
}

fn load_certificates(path: &Path) -> Result<Vec<CertificateDer<'static>>, IdentityError> {
    let invalid = |reason: String| IdentityError::Invalid {
        path: path.to_owned(),
        reason,
    };
    let bytes = std::fs::read(path).map_err(io_error(path))?;
    let chain = CertificateDer::pem_slice_iter(&bytes)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| invalid(format!("PEM illisible : {error:?}")))?;
    if chain.is_empty() {
        return Err(invalid("aucun certificat PEM".into()));
    }
    Ok(chain)
}

fn load_private_key(path: &Path) -> Result<PrivateKeyDer<'static>, IdentityError> {
    let bytes = Zeroizing::new(std::fs::read(path).map_err(io_error(path))?);
    warn_if_readable_by_others(path);
    PrivateKeyDer::from_pem_slice(&bytes).map_err(|_| IdentityError::Invalid {
        path: path.to_owned(),
        reason: "clé privée PEM illisible".into(),
    })
}

fn create_private_dir(dir: &Path) -> Result<(), IdentityError> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir).map_err(io_error(dir))
}

/// Écrit un fichier privé (`0600`) qui n'existe pas encore : fichier temporaire, synchronisation,
/// puis renommage.
fn write_private_new(path: &Path, bytes: &[u8]) -> Result<(), IdentityError> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    match std::fs::remove_file(&temporary) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(source) => {
            return Err(IdentityError::Io {
                path: temporary,
                source,
            });
        }
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary).map_err(io_error(&temporary))?;
    file.write_all(bytes).map_err(io_error(&temporary))?;
    file.sync_all().map_err(io_error(&temporary))?;
    drop(file);
    std::fs::rename(&temporary, path).map_err(io_error(path))
}

#[cfg(unix)]
fn warn_if_readable_by_others(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(path) {
        Ok(metadata) if metadata.permissions().mode() & 0o077 != 0 => tracing::warn!(
            path = %path.display(),
            "clé du serveur lisible par d'autres comptes que son propriétaire (0600 attendu)"
        ),
        Ok(_) => {}
        Err(error) => tracing::warn!(path = %path.display(), %error, "permissions illisibles"),
    }
}

#[cfg(not(unix))]
fn warn_if_readable_by_others(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(dir: &Path) -> IdentityFiles {
        IdentityFiles {
            data_dir: dir.join("donnees"),
            provided_tls: None,
            hostnames: vec!["agents.example".into(), "127.0.0.1".into()],
        }
    }

    #[test]
    fn le_materiel_est_cree_une_fois_puis_relu_a_l_identique() {
        let dir = tempfile::tempdir().expect("répertoire");
        let first = ServerIdentity::load_or_create(&files(dir.path())).expect("création");
        let second = ServerIdentity::load_or_create(&files(dir.path())).expect("relecture");
        assert_eq!(first.certificate_sha256(), second.certificate_sha256());
        assert_eq!(first.server_public_key(), second.server_public_key());
        assert_eq!(first.certificate_fingerprint_hex().len(), 64);
        // Certificat généré : non fourni, validité lisible et identique à la relecture.
        assert!(!first.certificate_provided());
        let validity = first.certificate_validity().expect("validité");
        assert_eq!(second.certificate_validity(), Some(validity));

        let other = tempfile::tempdir().expect("répertoire");
        let third = ServerIdentity::load_or_create(&files(other.path())).expect("création");
        assert_ne!(first.certificate_sha256(), third.certificate_sha256());
        assert_ne!(first.server_public_key(), third.server_public_key());
    }

    #[cfg(unix)]
    #[test]
    fn les_fichiers_generes_sont_prives() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("répertoire");
        let files = files(dir.path());
        ServerIdentity::load_or_create(&files).expect("création");
        for name in [SERVER_KEY_FILE, TLS_CERT_FILE, TLS_KEY_FILE] {
            let mode = std::fs::metadata(files.data_dir.join(name))
                .expect("fichier")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "{name}");
        }
        let mode = std::fs::metadata(&files.data_dir)
            .expect("répertoire")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[test]
    fn un_certificat_incomplet_n_est_pas_regenere() {
        let dir = tempfile::tempdir().expect("répertoire");
        let files = files(dir.path());
        ServerIdentity::load_or_create(&files).expect("création");
        std::fs::remove_file(files.data_dir.join(TLS_KEY_FILE)).expect("suppression");
        assert!(matches!(
            ServerIdentity::load_or_create(&files),
            Err(IdentityError::IncompleteCertificate(_))
        ));
    }

    /// Caractérisation (#70) : renouveler le certificat, même pour les mêmes noms, change l'empreinte
    /// épinglée ; la clé d'identité du serveur n'en dépend pas.
    #[test]
    fn renouveler_le_certificat_change_l_empreinte_mais_pas_la_cle_d_identite() {
        let dir = tempfile::tempdir().expect("répertoire");
        let files = files(dir.path());
        let before = ServerIdentity::load_or_create(&files).expect("création");
        for name in [TLS_CERT_FILE, TLS_KEY_FILE] {
            std::fs::remove_file(files.data_dir.join(name)).expect("suppression");
        }
        let after = ServerIdentity::load_or_create(&files).expect("démarrage");
        assert_ne!(before.certificate_sha256(), after.certificate_sha256());
        assert_eq!(before.server_public_key(), after.server_public_key());
    }

    #[test]
    fn une_cle_d_identite_corrompue_est_refusee() {
        let dir = tempfile::tempdir().expect("répertoire");
        let files = files(dir.path());
        std::fs::create_dir_all(&files.data_dir).expect("répertoire");
        std::fs::write(files.data_dir.join(SERVER_KEY_FILE), b"court").expect("écriture");
        assert!(matches!(
            ServerIdentity::load_or_create(&files),
            Err(IdentityError::Invalid { .. })
        ));
    }

    #[test]
    fn un_certificat_fourni_est_utilise_tel_quel() {
        let dir = tempfile::tempdir().expect("répertoire");
        let generated = ServerIdentity::load_or_create(&files(dir.path())).expect("création");
        let data = dir.path().join("donnees");
        let other = tempfile::tempdir().expect("répertoire");
        let provided = IdentityFiles {
            data_dir: other.path().join("donnees"),
            provided_tls: Some((data.join(TLS_CERT_FILE), data.join(TLS_KEY_FILE))),
            hostnames: Vec::new(),
        };
        let identity = ServerIdentity::load_or_create(&provided).expect("chargement");
        assert_eq!(
            identity.certificate_sha256(),
            generated.certificate_sha256()
        );
        assert!(!provided.data_dir.join(TLS_CERT_FILE).exists());
        assert!(provided.data_dir.join(SERVER_KEY_FILE).exists());
    }

    #[test]
    fn le_debug_ne_montre_aucune_cle_privee() {
        let dir = tempfile::tempdir().expect("répertoire");
        let identity = ServerIdentity::load_or_create(&files(dir.path())).expect("création");
        let shown = format!("{identity:?}");
        let seed = hex::encode(identity.signing_key().to_bytes());
        assert!(!shown.contains(&seed));
        assert!(shown.contains(&identity.certificate_fingerprint_hex()));
    }

    /// Fait passer les octets en attente d'un côté à l'autre jusqu'à ce que plus rien ne circule.
    fn pump(client: &mut rustls::ClientConnection, server: &mut rustls::ServerConnection) {
        loop {
            let mut to_server = Vec::new();
            while client.wants_write() {
                client.write_tls(&mut to_server).expect("écriture client");
            }
            let mut input = to_server.as_slice();
            while !input.is_empty() {
                server.read_tls(&mut input).expect("lecture serveur");
                server.process_new_packets().expect("serveur");
            }
            let mut to_client = Vec::new();
            while server.wants_write() {
                server.write_tls(&mut to_client).expect("écriture serveur");
            }
            let mut input = to_client.as_slice();
            while !input.is_empty() {
                client.read_tls(&mut input).expect("lecture client");
                client.process_new_packets().expect("client");
            }
            if to_server.is_empty() && to_client.is_empty() {
                return;
            }
        }
    }

    /// Paramètres négociés entre la vraie configuration de l'agent et celle de la passerelle, avec
    /// le certificat généré par défaut (dossier CSPN, document 04).
    #[test]
    fn l_agent_et_la_passerelle_negocient_les_parametres_attendus() {
        use rustls::{CipherSuite, HandshakeKind, NamedGroup, ProtocolVersion};

        let dir = tempfile::tempdir().expect("répertoire");
        let identity = ServerIdentity::load_or_create(&files(dir.path())).expect("création");
        let server_config = identity.tls_server_config().expect("configuration serveur");
        let client_config =
            rmm_agent::tls::client_config(identity.certificate_sha256()).expect("configuration");

        // Seconde connexion : reprise de session TLS, dans la même exécution des deux programmes.
        for expected in [HandshakeKind::Full, HandshakeKind::Resumed] {
            let name = rustls::pki_types::ServerName::try_from("agents.example").expect("nom");
            let mut client =
                rustls::ClientConnection::new(client_config.clone(), name).expect("client");
            let mut server = rustls::ServerConnection::new(server_config.clone()).expect("serveur");
            pump(&mut client, &mut server);
            assert!(!client.is_handshaking() && !server.is_handshaking());
            assert_eq!(client.handshake_kind(), Some(expected));
            assert_eq!(client.protocol_version(), Some(ProtocolVersion::TLSv1_3));
            assert_eq!(
                client.negotiated_cipher_suite().map(|suite| suite.suite()),
                Some(CipherSuite::TLS13_AES_256_GCM_SHA384)
            );
            // Présent aussi à la reprise : l'échange éphémère est refait.
            assert_eq!(
                client
                    .negotiated_key_exchange_group()
                    .map(|group| group.name()),
                Some(NamedGroup::X25519)
            );
            assert_eq!(client.alpn_protocol(), None);
            assert!(server.peer_certificates().is_none(), "pas de mTLS");
        }
    }

    #[test]
    fn le_certificat_genere_est_en_ecdsa_p256_sha256() {
        // Encodages DER des identifiants prime256v1 et ecdsa-with-SHA256.
        const PRIME256V1: &[u8] = &[0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];
        const ECDSA_WITH_SHA256: &[u8] =
            &[0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02];

        let dir = tempfile::tempdir().expect("répertoire");
        let identity = ServerIdentity::load_or_create(&files(dir.path())).expect("création");
        let der = identity.certificate_chain[0].as_ref();
        for oid in [PRIME256V1, ECDSA_WITH_SHA256] {
            assert!(der.windows(oid.len()).any(|window| window == oid));
        }
        // Seul schéma de signature possible avec cette clé pour `CertificateVerify`.
        let key = rustls::crypto::ring::sign::any_supported_type(&identity.tls_key).expect("clé");
        let signer = key
            .choose_scheme(&[
                rustls::SignatureScheme::ECDSA_NISTP384_SHA384,
                rustls::SignatureScheme::ECDSA_NISTP256_SHA256,
                rustls::SignatureScheme::ED25519,
            ])
            .expect("schéma");
        assert_eq!(
            signer.scheme(),
            rustls::SignatureScheme::ECDSA_NISTP256_SHA256
        );
    }

    #[test]
    fn un_client_limite_a_tls_1_2_est_refuse() {
        let dir = tempfile::tempdir().expect("répertoire");
        let identity = ServerIdentity::load_or_create(&files(dir.path())).expect("création");
        let config = rmm_agent::tls::client_config(identity.certificate_sha256()).expect("client");
        let name = rustls::pki_types::ServerName::try_from("agents.example").expect("nom");
        let mut client = rustls::ClientConnection::new(config, name).expect("client");
        let mut hello = Vec::new();
        client.write_tls(&mut hello).expect("ClientHello");

        // L'extension supported_versions n'annonce plus que TLS 1.2 (0x0303).
        let only_tls13 = [0x00, 0x2b, 0x00, 0x03, 0x02, 0x03, 0x04];
        let at = hello
            .windows(only_tls13.len())
            .position(|window| window == only_tls13)
            .expect("extension supported_versions");
        hello[at + only_tls13.len() - 1] = 0x03;

        let config = identity.tls_server_config().expect("configuration serveur");
        let mut server = rustls::ServerConnection::new(config).expect("serveur");
        server.read_tls(&mut hello.as_slice()).expect("lecture");
        assert!(matches!(
            server.process_new_packets(),
            Err(rustls::Error::PeerIncompatible(_))
        ));
    }
}
