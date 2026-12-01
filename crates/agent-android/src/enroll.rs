//! Enrôlement du téléphone : lien du QR code affiché par la console, ou saisie manuelle, puis
//! fichier de configuration de l'agent dans le répertoire privé de l'application.
//!
//! Format du lien (défini par la console, lot 13 étape 3) : **une seule fonction le lit**,
//! [`parse_link`], à ajuster si le format change.
//!
//! ```text
//! rmm-enroll:v1?url=<wss://…>&fp=<SHA-256 hexadécimal du certificat>&token=<jeton d'enrôlement>
//! ```
//!
//! Les valeurs peuvent être encodées en pourcentage (`wss%3A%2F%2F…`). Un `+` reste un `+` (un
//! jeton en base64 peut en contenir). Les paramètres inconnus sont ignorés (version future du
//! lien) ; un paramètre répété est refusé.
//!
//! Le jeton est un secret (S5, S11) : il n'apparaît dans aucun journal ni `Debug`
//! ([`EnrollmentToken`]), il n'est écrit que dans `agent.toml` (fichier privé de l'application), et
//! le cœur de l'agent l'en efface dès l'enrôlement réussi.

use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};

use rmm_agent::config::{self, AgentConfig, EnrollmentToken};
use zeroize::Zeroizing;

/// Préfixe du lien d'enrôlement (comparé sans tenir compte de la casse).
pub const LINK_SCHEME: &str = "rmm-enroll:";
/// Seule version du lien connue de cet agent.
pub const LINK_VERSION: &str = "v1";
/// Longueur maximale d'un jeton d'enrôlement accepté.
pub const MAX_TOKEN_LEN: usize = 512;
/// Longueur maximale de l'URL du serveur.
pub const MAX_URL_LEN: usize = 2048;

/// Fichier de configuration de l'agent, dans le répertoire privé de l'application.
pub const CONFIG_FILE: &str = "agent.toml";
/// Répertoire des clés de l'agent, dans le répertoire privé de l'application.
pub const STATE_DIR: &str = "state";

/// Lien ou champs refusés. Le message ne contient jamais le jeton.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EnrollError {
    #[error("ce n'est pas un lien d'enrôlement (rmm-enroll:v1?…)")]
    NotALink,
    #[error("version du lien d'enrôlement non prise en charge : {0}")]
    UnsupportedVersion(String),
    #[error("paramètre manquant dans le lien : {0}")]
    Missing(&'static str),
    #[error("paramètre répété dans le lien : {0}")]
    Repeated(String),
    #[error("encodage invalide dans le lien")]
    BadEncoding,
    #[error("l'adresse du serveur doit commencer par wss://")]
    NotTls,
    #[error("adresse du serveur invalide")]
    BadUrl,
    #[error("empreinte du certificat invalide : 64 caractères hexadécimaux attendus")]
    BadFingerprint,
    #[error("jeton d'enrôlement invalide")]
    BadToken,
    #[error("écriture de la configuration impossible : {0}")]
    Write(String),
}

/// Ce qu'il faut pour enrôler le téléphone.
#[derive(Clone, PartialEq, Eq)]
pub struct Enrollment {
    pub server_url: String,
    pub fingerprint: [u8; 32],
    pub token: EnrollmentToken,
}

impl fmt::Debug for Enrollment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Enrollment")
            .field("server_url", &self.server_url)
            .field("fingerprint", &hex::encode(self.fingerprint))
            .field("token", &self.token)
            .finish()
    }
}

impl Enrollment {
    /// Vérifie et assemble les trois valeurs.
    pub fn new(server_url: &str, fingerprint: &str, token: &str) -> Result<Self, EnrollError> {
        let server_url = server_url.trim();
        if server_url.is_empty() {
            return Err(EnrollError::Missing("url"));
        }
        let is_tls = server_url
            .get(..6)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("wss://"));
        if !is_tls {
            return Err(EnrollError::NotTls);
        }
        let host = &server_url[6..];
        if server_url.len() > MAX_URL_LEN
            || host.is_empty()
            || host.starts_with('/')
            || server_url
                .chars()
                .any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(EnrollError::BadUrl);
        }
        let fingerprint = fingerprint.trim();
        if fingerprint.is_empty() {
            return Err(EnrollError::Missing("fp"));
        }
        let fingerprint =
            config::parse_fingerprint(fingerprint).map_err(|_| EnrollError::BadFingerprint)?;
        let token = token.trim();
        if token.is_empty() {
            return Err(EnrollError::Missing("token"));
        }
        if token.len() > MAX_TOKEN_LEN || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(EnrollError::BadToken);
        }
        Ok(Self {
            server_url: server_url.to_owned(),
            fingerprint,
            token: EnrollmentToken::new(token),
        })
    }

    /// Saisie manuelle : trois champs, ou le lien complet collé dans le champ de l'adresse.
    pub fn from_fields(
        server_url: &str,
        fingerprint: &str,
        token: &str,
    ) -> Result<Self, EnrollError> {
        if is_link(server_url) {
            return parse_link(server_url);
        }
        Self::new(server_url, fingerprint, token)
    }

    /// Texte TOML de la configuration de l'agent (`state_dir` : répertoire des clés).
    pub fn to_config_toml(&self, state_dir: &Path) -> String {
        let mut document = toml_edit::DocumentMut::new();
        document["server_url"] = toml_edit::value(self.server_url.as_str());
        document["server_certificate_sha256"] = toml_edit::value(hex::encode(self.fingerprint));
        document["enrollment_token"] = toml_edit::value(self.token.expose());
        document["state_dir"] = toml_edit::value(state_dir.to_string_lossy().as_ref());
        document.to_string()
    }
}

/// Vrai si `text` ressemble à un lien d'enrôlement (préfixe `rmm-enroll:`).
pub fn is_link(text: &str) -> bool {
    text.trim()
        .get(..LINK_SCHEME.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(LINK_SCHEME))
}

/// Lit le lien du QR code d'enrôlement. **Seul endroit qui connaît son format.**
pub fn parse_link(text: &str) -> Result<Enrollment, EnrollError> {
    let text = text.trim();
    if !is_link(text) {
        return Err(EnrollError::NotALink);
    }
    let rest = &text[LINK_SCHEME.len()..];
    // Toléré : `rmm-enroll://v1?…`, produit par certains générateurs de QR.
    let rest = rest.strip_prefix("//").unwrap_or(rest);
    let (version, query) = rest.split_once('?').ok_or(EnrollError::NotALink)?;
    let version = version.trim_end_matches('/');
    if !version.eq_ignore_ascii_case(LINK_VERSION) {
        return Err(EnrollError::UnsupportedVersion(
            version.chars().take(16).collect(),
        ));
    }
    let (mut url, mut fp, mut token) = (None, None, None);
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let slot = match key {
            "url" => &mut url,
            "fp" => &mut fp,
            "token" => &mut token,
            _ => continue,
        };
        if slot.is_some() {
            return Err(EnrollError::Repeated(key.to_owned()));
        }
        *slot = Some(percent_decode(value)?);
    }
    let url = url.ok_or(EnrollError::Missing("url"))?;
    let fp = fp.ok_or(EnrollError::Missing("fp"))?;
    let token = Zeroizing::new(token.ok_or(EnrollError::Missing("token"))?);
    Enrollment::new(&url, &fp, token.as_str())
}

/// Décodage `%XX` (UTF-8). Un `%` mal formé ou un résultat non UTF-8 est refusé.
fn percent_decode(value: &str) -> Result<String, EnrollError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                let hex = bytes
                    .get(index + 1..index + 3)
                    .ok_or(EnrollError::BadEncoding)?;
                let text = std::str::from_utf8(hex).map_err(|_| EnrollError::BadEncoding)?;
                let byte = u8::from_str_radix(text, 16).map_err(|_| EnrollError::BadEncoding)?;
                out.push(byte);
                index += 3;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| EnrollError::BadEncoding)
}

/// Emplacements des fichiers de l'agent dans le répertoire privé de l'application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub config: PathBuf,
    pub state_dir: PathBuf,
}

impl Paths {
    pub fn new(files_dir: &Path) -> Self {
        Self {
            config: files_dir.join(CONFIG_FILE),
            state_dir: files_dir.join(STATE_DIR),
        }
    }

    /// Vrai si une configuration lisible est en place (enrôlé, ou enrôlement en cours).
    pub fn is_configured(&self) -> bool {
        AgentConfig::load(&self.config).is_ok()
    }

    /// Vrai si l'enrôlement a réussi (clé publique du serveur enregistrée par le cœur).
    pub fn is_enrolled(&self) -> bool {
        use rmm_agent::KeyStore;
        matches!(
            rmm_agent::FileKeyStore::new(&self.state_dir).load_server_key(),
            Ok(Some(_))
        )
    }

    /// Écrit la configuration (fichier privé, écriture atomique) puis la relit pour la valider.
    /// Une configuration précédente est remplacée ; les clés de l'ancien enrôlement sont effacées
    /// (un nouvel enrôlement donne une nouvelle identité).
    pub fn write(&self, enrollment: &Enrollment) -> Result<(), EnrollError> {
        let text = enrollment.to_config_toml(&self.state_dir);
        AgentConfig::parse(&text).map_err(|error| EnrollError::Write(error.to_string()))?;
        self.forget()?;
        write_private(&self.config, text.as_bytes())
            .map_err(|error| EnrollError::Write(error.to_string()))
    }

    /// Oublie l'enrôlement : configuration et clés.
    pub fn forget(&self) -> Result<(), EnrollError> {
        match std::fs::remove_file(&self.config) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(EnrollError::Write(error.to_string())),
        }
        match std::fs::remove_dir_all(&self.state_dir) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(EnrollError::Write(error.to_string())),
        }
    }
}

/// Écrit `bytes` dans `path` par un fichier temporaire renommé, réservé au propriétaire.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("toml.tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FP: &str = "ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01ab01";

    fn link(query: &str) -> String {
        format!("rmm-enroll:v1?{query}")
    }

    #[test]
    fn un_lien_complet_se_lit() {
        let text = link(&format!(
            "url=wss%3A%2F%2Frmm.example.fr%3A8443%2Fagent&fp={FP}&token=Ab-12_x%2By"
        ));
        let enrollment = parse_link(&text).expect("lien");
        assert_eq!(enrollment.server_url, "wss://rmm.example.fr:8443/agent");
        assert_eq!(enrollment.fingerprint[0], 0xab);
        assert_eq!(enrollment.token.expose(), "Ab-12_x+y");
    }

    #[test]
    fn les_valeurs_non_encodees_et_le_plus_sont_gardees() {
        let text = link(&format!("url=wss://h/agent&fp={FP}&token=a+b"));
        let enrollment = parse_link(&text).expect("lien");
        assert_eq!(enrollment.server_url, "wss://h/agent");
        assert_eq!(enrollment.token.expose(), "a+b");
    }

    #[test]
    fn la_casse_du_prefixe_et_les_parametres_inconnus_sont_toleres() {
        let text = format!(" RMM-ENROLL:V1?org=x&url=wss://h&fp={FP}&token=t&extra ");
        assert!(parse_link(&text).is_ok());
        let slashes = format!("rmm-enroll://v1/?url=wss://h&fp={FP}&token=t");
        assert!(parse_link(&slashes).is_ok());
    }

    #[test]
    fn les_liens_invalides_sont_refuses_avec_leur_motif() {
        assert_eq!(parse_link("https://x"), Err(EnrollError::NotALink));
        assert_eq!(parse_link("rmm-enroll:v1"), Err(EnrollError::NotALink));
        assert!(matches!(
            parse_link(&format!("rmm-enroll:v2?url=wss://h&fp={FP}&token=t")),
            Err(EnrollError::UnsupportedVersion(v)) if v == "v2"
        ));
        assert_eq!(
            parse_link(&link(&format!("fp={FP}&token=t"))),
            Err(EnrollError::Missing("url"))
        );
        assert_eq!(
            parse_link(&link("url=wss://h&token=t")),
            Err(EnrollError::Missing("fp"))
        );
        assert_eq!(
            parse_link(&link(&format!("url=wss://h&fp={FP}"))),
            Err(EnrollError::Missing("token"))
        );
        assert_eq!(
            parse_link(&link(&format!("url=ws://h&fp={FP}&token=t"))),
            Err(EnrollError::NotTls)
        );
        assert_eq!(
            parse_link(&link("url=wss://h&fp=abcd&token=t")),
            Err(EnrollError::BadFingerprint)
        );
        assert_eq!(
            parse_link(&link(&format!("url=wss://h&url=wss://i&fp={FP}&token=t"))),
            Err(EnrollError::Repeated("url".into()))
        );
        assert_eq!(
            parse_link(&link(&format!("url=wss://h&fp={FP}&token=%zz"))),
            Err(EnrollError::BadEncoding)
        );
        assert_eq!(
            parse_link(&link(&format!("url=wss://h&fp={FP}&token=a%20b"))),
            Err(EnrollError::BadToken)
        );
        assert_eq!(
            parse_link(&link(&format!("url=wss://&fp={FP}&token=t"))),
            Err(EnrollError::BadUrl)
        );
    }

    #[test]
    fn le_jeton_n_apparait_ni_dans_le_debug_ni_dans_les_erreurs() {
        let enrollment =
            parse_link(&link(&format!("url=wss://h&fp={FP}&token=tres-secret-42"))).expect("lien");
        let debug = format!("{enrollment:?}");
        assert!(!debug.contains("tres-secret-42"), "{debug}");
        let error = parse_link(&link("url=ws://h&fp=00&token=tres-secret-42")).expect_err("refus");
        assert!(!error.to_string().contains("tres-secret-42"));
    }

    #[test]
    fn la_saisie_manuelle_accepte_les_champs_ou_le_lien_colle() {
        let fields =
            Enrollment::from_fields(" wss://h/agent ", &FP.to_uppercase(), " t ").expect("champs");
        assert_eq!(fields.server_url, "wss://h/agent");
        assert_eq!(fields.token.expose(), "t");
        let pasted =
            Enrollment::from_fields(&link(&format!("url=wss://h&fp={FP}&token=t")), "", "")
                .expect("lien collé");
        assert_eq!(pasted.server_url, "wss://h");
        // Empreinte au format d'openssl (deux-points) acceptée.
        let colons = FP
            .as_bytes()
            .chunks(2)
            .map(|pair| std::str::from_utf8(pair).expect("ascii"))
            .collect::<Vec<_>>()
            .join(":");
        assert!(Enrollment::from_fields("wss://h", &colons, "t").is_ok());
        assert_eq!(
            Enrollment::from_fields("", FP, "t"),
            Err(EnrollError::Missing("url"))
        );
    }

    #[test]
    fn la_configuration_ecrite_est_celle_de_l_agent_et_reste_privee() {
        let dir = tempfile::tempdir().expect("répertoire");
        let paths = Paths::new(dir.path());
        assert!(!paths.is_configured());
        let enrollment =
            parse_link(&link(&format!("url=wss://h:8443/agent&fp={FP}&token=t\"x"))).expect("lien");
        paths.write(&enrollment).expect("écriture");
        assert!(paths.is_configured());
        let config = AgentConfig::load(&paths.config).expect("relecture");
        assert_eq!(config.server_url, "wss://h:8443/agent");
        assert_eq!(config.server_certificate_sha256, enrollment.fingerprint);
        assert_eq!(
            config
                .enrollment_token
                .as_ref()
                .map(EnrollmentToken::expose),
            Some("t\"x")
        );
        assert_eq!(config.state_dir(), paths.state_dir);
        // Le cœur efface le jeton après l'enrôlement : le fichier doit le permettre.
        config::remove_enrollment_token(&paths.config).expect("effacement");
        assert!(
            AgentConfig::load(&paths.config)
                .expect("relecture")
                .enrollment_token
                .is_none()
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&paths.config)
                .expect("métadonnées")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn un_nouvel_enrolement_efface_l_ancienne_identite() {
        let dir = tempfile::tempdir().expect("répertoire");
        let paths = Paths::new(dir.path());
        std::fs::create_dir_all(&paths.state_dir).expect("répertoire");
        std::fs::write(paths.state_dir.join("agent.key"), [1u8; 32]).expect("clé");
        let enrollment = parse_link(&link(&format!("url=wss://h&fp={FP}&token=t"))).expect("lien");
        paths.write(&enrollment).expect("écriture");
        assert!(!paths.state_dir.join("agent.key").exists());
        paths.forget().expect("oubli");
        assert!(!paths.config.exists());
        paths.forget().expect("oubli idempotent");
    }
}
