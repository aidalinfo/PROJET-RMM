//! Configuration de l'agent : un fichier TOML écrit par l'installeur.
//!
//! ```toml
//! server_url = "wss://rmm.example.com:8443/agent"
//! # Empreinte SHA-256 du certificat du serveur (DER de la feuille), fournie par l'installeur.
//! server_certificate_sha256 = "3f…"
//! # Premier démarrage seulement : effacé du fichier dès l'enrôlement réussi.
//! enrollment_token = "…"
//!
//! [command]
//! max_output_bytes = 1048576
//! ```
//!
//! Le jeton d'enrôlement est un secret (S5, S11) : il n'apparaît dans aucun journal ni dans aucun
//! `Debug` (voir [`EnrollmentToken`]).

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rmm_protocol::eventlog::{DEFAULT_PAGE_SIZE, MAX_PAGE_SIZE};
use serde::{Deserialize, Deserializer};

use crate::fsutil;

/// Chemin par défaut de la configuration sous Windows.
pub const DEFAULT_CONFIG_PATH_WINDOWS: &str = r"C:\ProgramData\rmm\agent.toml";
/// Chemin par défaut de la configuration ailleurs.
pub const DEFAULT_CONFIG_PATH_UNIX: &str = "/etc/rmm-agent/agent.toml";
/// Répertoire d'état par défaut sous Windows (clés).
pub const DEFAULT_STATE_DIR_WINDOWS: &str = r"C:\ProgramData\rmm";
/// Répertoire d'état par défaut ailleurs (clés).
pub const DEFAULT_STATE_DIR_UNIX: &str = "/var/lib/rmm-agent";

/// Plafond par défaut de la sortie capturée d'une commande (stdout + stderr).
pub const DEFAULT_MAX_OUTPUT_BYTES: u64 = 1024 * 1024;
/// Plafond par défaut de la durée d'une commande.
pub const DEFAULT_MAX_TIMEOUT_SECS: u32 = 24 * 3600;

/// Chemin de configuration par défaut du système courant.
///
/// `cfg!` et non `#[cfg]` : les deux branches compilent sur toute cible, ce crate ne contient aucun
/// code réservé à Windows.
pub fn default_config_path() -> PathBuf {
    PathBuf::from(if cfg!(windows) {
        DEFAULT_CONFIG_PATH_WINDOWS
    } else {
        DEFAULT_CONFIG_PATH_UNIX
    })
}

fn default_state_dir() -> PathBuf {
    PathBuf::from(if cfg!(windows) {
        DEFAULT_STATE_DIR_WINDOWS
    } else {
        DEFAULT_STATE_DIR_UNIX
    })
}

/// Jeton d'enrôlement : secret, jamais affiché.
#[derive(Clone, PartialEq, Eq)]
pub struct EnrollmentToken(String);

impl EnrollmentToken {
    pub fn new(token: impl Into<String>) -> Self {
        Self(token.into())
    }

    /// Valeur en clair, pour l'envoyer au serveur et à rien d'autre.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for EnrollmentToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("EnrollmentToken(***)")
    }
}

impl Drop for EnrollmentToken {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.0);
    }
}

/// Configuration de l'agent.
#[derive(Debug, Clone, Deserialize)]
pub struct AgentConfig {
    /// URL de l'écouteur agents, obligatoirement `wss://`.
    pub server_url: String,
    /// Empreinte SHA-256 épinglée du certificat du serveur (hexadécimal, `:` tolérés).
    #[serde(deserialize_with = "deserialize_fingerprint")]
    pub server_certificate_sha256: [u8; 32],
    /// Jeton d'enrôlement du premier démarrage. Effacé du fichier après enrôlement réussi.
    #[serde(default, deserialize_with = "deserialize_token")]
    pub enrollment_token: Option<EnrollmentToken>,
    /// Répertoire des clés. Par défaut `C:\ProgramData\rmm` ou `/var/lib/rmm-agent`.
    #[serde(default)]
    pub state_dir: Option<PathBuf>,
    /// Taille de page maximale d'une lecture de journal (bornée par le protocole).
    #[serde(default = "default_page_size")]
    pub max_event_log_page_size: u32,
    #[serde(default)]
    pub command: CommandLimits,
    #[serde(default)]
    pub connection: ConnectionSettings,
}

fn default_page_size() -> u32 {
    DEFAULT_PAGE_SIZE
}

/// Plafonds appliqués à tout ordre d'exécution, quoi que demande le serveur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CommandLimits {
    /// Sortie capturée maximale (stdout + stderr) d'une exécution.
    pub max_output_bytes: u64,
    /// Durée maximale d'une exécution, en secondes.
    pub max_timeout_secs: u32,
}

impl Default for CommandLimits {
    fn default() -> Self {
        Self {
            max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
            max_timeout_secs: DEFAULT_MAX_TIMEOUT_SECS,
        }
    }
}

/// Réglages de connexion. Les valeurs par défaut tiennent le lot 0 (reconnexion seule en moins de
/// 60 s) ; les tests les raccourcissent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ConnectionSettings {
    /// Premier délai de repli avant une reconnexion, en millisecondes.
    pub reconnect_initial_ms: u64,
    /// Plafond du délai de repli, en millisecondes.
    pub reconnect_max_ms: u64,
    /// Délai d'établissement TCP, TLS et WebSocket, en secondes.
    pub connect_timeout_secs: u64,
    /// Délai de la poignée de main applicative, en secondes.
    pub handshake_timeout_secs: u64,
    /// Nombre d'intervalles de battement sans aucune trame du serveur avant de déclarer la connexion
    /// morte.
    pub missed_heartbeats: u32,
}

impl Default for ConnectionSettings {
    fn default() -> Self {
        Self {
            reconnect_initial_ms: 1_000,
            reconnect_max_ms: 30_000,
            connect_timeout_secs: 15,
            handshake_timeout_secs: 30,
            missed_heartbeats: 3,
        }
    }
}

impl ConnectionSettings {
    pub fn reconnect_initial(&self) -> Duration {
        Duration::from_millis(self.reconnect_initial_ms)
    }

    pub fn reconnect_max(&self) -> Duration {
        Duration::from_millis(self.reconnect_max_ms)
    }

    pub fn connect_timeout(&self) -> Duration {
        Duration::from_secs(self.connect_timeout_secs)
    }

    pub fn handshake_timeout(&self) -> Duration {
        Duration::from_secs(self.handshake_timeout_secs)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("lecture de la configuration {path} : {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("écriture de la configuration {path} : {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("configuration {path} illisible : {message}")]
    Parse { path: PathBuf, message: String },
    #[error("configuration invalide : {0}")]
    Invalid(String),
}

impl AgentConfig {
    /// Lit et valide la configuration.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_owned(),
            source,
        })?;
        Self::parse(&text).map_err(|error| match error {
            ConfigError::Parse { message, .. } => ConfigError::Parse {
                path: path.to_owned(),
                message,
            },
            other => other,
        })
    }

    /// Analyse et valide un texte TOML.
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let config: Self = toml_edit::de::from_str(text).map_err(|error| ConfigError::Parse {
            path: PathBuf::new(),
            message: error.message().to_owned(),
        })?;
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<(), ConfigError> {
        let scheme_ok = self
            .server_url
            .get(..6)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("wss://"));
        if !scheme_ok {
            return Err(ConfigError::Invalid(
                "server_url doit commencer par wss:// (TLS obligatoire)".into(),
            ));
        }
        if !(1..=MAX_PAGE_SIZE).contains(&self.max_event_log_page_size) {
            return Err(ConfigError::Invalid(format!(
                "max_event_log_page_size doit être entre 1 et {MAX_PAGE_SIZE}"
            )));
        }
        if self.command.max_output_bytes == 0 || self.command.max_timeout_secs == 0 {
            return Err(ConfigError::Invalid(
                "les plafonds de commande doivent être strictement positifs".into(),
            ));
        }
        let connection = &self.connection;
        if connection.reconnect_initial_ms == 0
            || connection.reconnect_max_ms < connection.reconnect_initial_ms
        {
            return Err(ConfigError::Invalid(
                "reconnect_initial_ms doit être positif et au plus reconnect_max_ms".into(),
            ));
        }
        if connection.connect_timeout_secs == 0
            || connection.handshake_timeout_secs == 0
            || connection.missed_heartbeats == 0
        {
            return Err(ConfigError::Invalid(
                "les délais de connexion doivent être strictement positifs".into(),
            ));
        }
        Ok(())
    }

    /// Répertoire des clés.
    pub fn state_dir(&self) -> PathBuf {
        self.state_dir.clone().unwrap_or_else(default_state_dir)
    }
}

/// Efface le jeton d'enrôlement du fichier, en gardant le reste (commentaires compris), par une
/// écriture atomique.
pub fn remove_enrollment_token(path: &Path) -> Result<(), ConfigError> {
    let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
        path: path.to_owned(),
        source,
    })?;
    let mut document: toml_edit::DocumentMut =
        text.parse()
            .map_err(|error: toml_edit::TomlError| ConfigError::Parse {
                path: path.to_owned(),
                message: error.message().to_owned(),
            })?;
    if document.remove("enrollment_token").is_none() {
        return Ok(());
    }
    fsutil::write_atomic_private(path, document.to_string().as_bytes()).map_err(|source| {
        ConfigError::Write {
            path: path.to_owned(),
            source,
        }
    })
}

/// Lit une empreinte SHA-256 en hexadécimal ; les `:` (format d'`openssl x509 -fingerprint`) et la
/// casse sont tolérés.
pub fn parse_fingerprint(text: &str) -> Result<[u8; 32], String> {
    let compact: String = text.chars().filter(|c| *c != ':').collect();
    let mut out = [0u8; 32];
    hex::decode_to_slice(compact.trim(), &mut out)
        .map_err(|_| "empreinte SHA-256 attendue : 64 caractères hexadécimaux".to_owned())?;
    Ok(out)
}

fn deserialize_fingerprint<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<[u8; 32], D::Error> {
    let text = String::deserialize(deserializer)?;
    parse_fingerprint(&text).map_err(serde::de::Error::custom)
}

fn deserialize_token<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<EnrollmentToken>, D::Error> {
    let token = Option::<String>::deserialize(deserializer)?;
    Ok(token
        .filter(|t| !t.trim().is_empty())
        .map(EnrollmentToken::new))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIN: &str = "ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01";

    fn minimal(extra: &str) -> String {
        format!(
            "server_url = \"wss://rmm.example.com/agent\"\nserver_certificate_sha256 = \"{PIN}\"\n{extra}"
        )
    }

    #[test]
    fn une_configuration_minimale_prend_les_valeurs_par_defaut() {
        let config = AgentConfig::parse(&minimal("")).expect("configuration");
        assert_eq!(config.server_certificate_sha256[0], 0xab);
        assert!(config.enrollment_token.is_none());
        assert_eq!(config.max_event_log_page_size, DEFAULT_PAGE_SIZE);
        assert_eq!(config.command, CommandLimits::default());
        assert_eq!(config.connection, ConnectionSettings::default());
    }

    #[test]
    fn l_empreinte_accepte_le_format_openssl() {
        let with_colons = PIN
            .as_bytes()
            .chunks(2)
            .map(|pair| std::str::from_utf8(pair).expect("ascii").to_uppercase())
            .collect::<Vec<_>>()
            .join(":");
        assert_eq!(
            parse_fingerprint(&with_colons).expect("empreinte"),
            parse_fingerprint(PIN).expect("empreinte")
        );
        assert!(parse_fingerprint("abcd").is_err());
    }

    #[test]
    fn le_jeton_n_apparait_jamais_dans_le_debug() {
        let config =
            AgentConfig::parse(&minimal("enrollment_token = \"tres-secret-42\"")).expect("config");
        assert_eq!(
            config
                .enrollment_token
                .as_ref()
                .map(EnrollmentToken::expose),
            Some("tres-secret-42")
        );
        let debug = format!("{config:?}");
        assert!(!debug.contains("tres-secret-42"), "{debug}");
    }

    #[test]
    fn un_jeton_vide_vaut_absence() {
        let config = AgentConfig::parse(&minimal("enrollment_token = \"\"")).expect("config");
        assert!(config.enrollment_token.is_none());
    }

    #[test]
    fn une_url_sans_tls_est_refusee() {
        let text =
            format!("server_url = \"ws://x/agent\"\nserver_certificate_sha256 = \"{PIN}\"\n");
        assert!(matches!(
            AgentConfig::parse(&text),
            Err(ConfigError::Invalid(_))
        ));
    }

    #[test]
    fn une_page_hors_bornes_est_refusee() {
        let text = minimal(&format!("max_event_log_page_size = {}", MAX_PAGE_SIZE + 1));
        assert!(matches!(
            AgentConfig::parse(&text),
            Err(ConfigError::Invalid(_))
        ));
    }

    #[test]
    fn l_effacement_du_jeton_garde_le_reste_du_fichier() {
        let dir = tempfile::tempdir().expect("répertoire");
        let path = dir.path().join("agent.toml");
        let text = minimal(
            "enrollment_token = \"tres-secret-42\"\n\n[command]\n# commentaire de l'installeur\nmax_output_bytes = 2048\n",
        );
        std::fs::write(&path, text).expect("écriture");
        remove_enrollment_token(&path).expect("effacement");
        let after = std::fs::read_to_string(&path).expect("lecture");
        assert!(!after.contains("tres-secret-42"));
        assert!(!after.contains("enrollment_token"));
        assert!(after.contains("# commentaire de l'installeur"));
        let config = AgentConfig::load(&path).expect("relecture");
        assert!(config.enrollment_token.is_none());
        assert_eq!(config.command.max_output_bytes, 2048);
    }
}
