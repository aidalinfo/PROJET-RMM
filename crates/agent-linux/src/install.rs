//! Ligne de commande de `rmm-agent` sous Linux, et installation sur le poste.
//!
//! ```text
//! rmm-agent install --server-url wss://rmm.example.com:8443/agent --pin <sha256> \
//!                   --enrollment-token-file <fichier | -> [--no-start]
//! rmm-agent uninstall [--purge]
//! rmm-agent run [--config <chemin>]
//! rmm-agent inventory
//! rmm-agent install-package --file <paquet.deb|paquet.rpm> --sha256 <empreinte>
//! ```
//!
//! **Le jeton d'enrôlement n'est jamais un argument** (S11 ; `/proc/<pid>/cmdline` est lisible par
//! tous les comptes) : il se lit dans un fichier, ou sur l'entrée standard avec `-`. Une option qui
//! le passerait en clair est refusée avec un message explicite.
//!
//! Le paquet `.deb`/`.rpm` installe le binaire et l'unité systemd ; `install` écrit
//! [`crate::CONFIG_PATH`] (0600, dans un répertoire 0700 à root), crée [`crate::STATE_DIR`] (0700)
//! puis active et démarre le service (`systemctl enable --now`). Sans systemd (conteneur), ou avec
//! `--no-start`, le service n'est pas démarré et la commande le dit.
//!
//! Ce module reprend la forme de la ligne de commande de `rmm-agent.exe` (`crates/agent-windows`,
//! module `install`) ; les deux n'ont pas de code commun, chacun restant dans son crate système.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};
use std::time::Duration;

use rmm_protocol::enrollment::is_enrollment_token;
use zeroize::Zeroizing;

use crate::fsutil::{self, FsError};
use crate::package::{
    ArtifactError, ArtifactFile, CancelFlag, InstallOutcome, Installer, InstallerError,
    PackageKind, run_installer,
};
use crate::{CONFIG_PATH, PACKAGE_CACHE_DIR, STATE_DIR, UNIT_NAME};

/// Commande demandée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Exécution de l'agent (lancée par systemd, ou au premier plan pour un diagnostic).
    Run {
        config: Option<PathBuf>,
    },
    Install(InstallOptions),
    Uninstall {
        purge: bool,
    },
    /// Affiche l'inventaire du poste en JSON (diagnostic).
    Inventory,
    /// Installe un paquet local par le même chemin qu'un ordre du serveur (diagnostic).
    InstallPackage {
        file: PathBuf,
        sha256: String,
    },
    /// Assistant de bureau distant X11, lancé par le service sous le compte de l'utilisateur
    /// connecté (usage interne : tubes standard).
    DesktopHelper,
    /// Icône des sessions de techniciens dans la zone de notification, lancée par le service sous
    /// le compte de l'utilisateur connecté (entrée standard : états ; sortie standard : demandes).
    TrayHelper,
    Help,
}

/// Options d'installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallOptions {
    pub server_url: String,
    pub pin: String,
    /// Jeton d'enrôlement : absent pour une réinstallation qui garde l'identité de l'agent.
    pub token_source: Option<TokenSource>,
    /// Activer et démarrer le service systemd (défaut) ; `--no-start` pour préparer une image.
    pub start: bool,
}

/// Provenance du jeton d'enrôlement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenSource {
    File(PathBuf),
    Stdin,
}

/// Aide affichée par `--help` et sur erreur.
pub const USAGE: &str = "usage :
  rmm-agent install --server-url <wss://…> --pin <empreinte SHA-256> [--enrollment-token-file <fichier|->] [--no-start]
  rmm-agent uninstall [--purge]
  rmm-agent run [--config <chemin>]
  rmm-agent inventory
  rmm-agent install-package --file <paquet.deb|paquet.rpm> --sha256 <empreinte>

Le jeton d'enrôlement se lit dans un fichier ou sur l'entrée standard (-), jamais en argument.
Il est obligatoire, sauf pour réinstaller un agent dont l'identité a été gardée (uninstall sans --purge).
install, uninstall et install-package demandent les droits de root.";

/// Erreur de ligne de commande, affichée telle quelle avec l'aide.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct UsageError(pub String);

fn usage(message: impl Into<String>) -> UsageError {
    UsageError(message.into())
}

/// Options qui passeraient le jeton en clair : refusées (S11).
const FORBIDDEN_TOKEN_OPTIONS: &[&str] = &["--enrollment-token", "--token", "-t"];

#[derive(Default)]
struct Options {
    server_url: Option<String>,
    pin: Option<String>,
    token_file: Option<String>,
    config: Option<PathBuf>,
    file: Option<PathBuf>,
    sha256: Option<String>,
    purge: bool,
    no_start: bool,
}

/// Refus d'un jeton passé en argument.
const TOKEN_AS_ARGUMENT: &str = "le jeton d'enrôlement ne se passe jamais en argument (il serait visible de tous \
     les comptes du poste) : utilisez --enrollment-token-file <fichier> ou \
     --enrollment-token-file - (entrée standard)";

/// Analyse les arguments (sans le nom du programme).
pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Command, UsageError> {
    let args: Vec<String> = args.into_iter().collect();
    // Un jeton mis à la place d'une autre valeur (nom de fichier, commande…) serait répété par le
    // message d'erreur : refusé avant toute analyse, sans le citer.
    if args
        .iter()
        .any(|arg| arg.split('=').any(|part| is_enrollment_token(part.trim())))
    {
        return Err(usage(TOKEN_AS_ARGUMENT));
    }
    let mut args = args.into_iter();
    let Some(command) = args.next() else {
        return Err(usage("commande attendue"));
    };
    let mut options = Options::default();
    while let Some(arg) = args.next() {
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) if name.starts_with("--") => {
                (name.to_owned(), Some(value.to_owned()))
            }
            _ => (arg.clone(), None),
        };
        if FORBIDDEN_TOKEN_OPTIONS.contains(&name.as_str()) {
            return Err(usage(TOKEN_AS_ARGUMENT));
        }
        let mut value = || -> Result<String, UsageError> {
            match &inline {
                Some(value) => Ok(value.clone()),
                None => args
                    .next()
                    .ok_or_else(|| usage(format!("{name} attend une valeur"))),
            }
        };
        match name.as_str() {
            "--server-url" => options.server_url = Some(value()?),
            "--pin" => options.pin = Some(value()?),
            "--enrollment-token-file" => options.token_file = Some(value()?),
            "--config" => options.config = Some(PathBuf::from(value()?)),
            "--file" => options.file = Some(PathBuf::from(value()?)),
            "--sha256" => options.sha256 = Some(value()?),
            "--purge" if inline.is_none() => options.purge = true,
            "--no-start" if inline.is_none() => options.no_start = true,
            "-h" | "--help" => return Ok(Command::Help),
            other => return Err(usage(format!("argument inconnu : {other}"))),
        }
    }
    options.into_command(&command)
}

impl Options {
    fn into_command(self, command: &str) -> Result<Command, UsageError> {
        let unexpected = |what: &str| usage(format!("{what} : sans objet pour « {command} »"));
        let install_options =
            self.server_url.is_some() || self.pin.is_some() || self.token_file.is_some();
        let package_options = self.file.is_some() || self.sha256.is_some();
        match command {
            "help" | "-h" | "--help" => Ok(Command::Help),
            "install" => {
                if self.config.is_some() || self.purge || package_options {
                    return Err(unexpected("option"));
                }
                let server_url = self
                    .server_url
                    .ok_or_else(|| usage("--server-url est obligatoire"))?;
                let pin = self.pin.ok_or_else(|| usage("--pin est obligatoire"))?;
                // Facultatif ici : obligatoire seulement sans identité gardée (`require_token`).
                let token_source = self.token_file.map(|token_file| {
                    if token_file == "-" {
                        TokenSource::Stdin
                    } else {
                        TokenSource::File(PathBuf::from(token_file))
                    }
                });
                Ok(Command::Install(InstallOptions {
                    server_url,
                    pin,
                    token_source,
                    start: !self.no_start,
                }))
            }
            "install-package" => {
                if install_options || self.config.is_some() || self.purge || self.no_start {
                    return Err(unexpected("option"));
                }
                let file = self.file.ok_or_else(|| usage("--file est obligatoire"))?;
                let sha256 = self
                    .sha256
                    .ok_or_else(|| usage("--sha256 est obligatoire"))?;
                Ok(Command::InstallPackage { file, sha256 })
            }
            "desktop-helper" | "tray-helper" => {
                if install_options
                    || package_options
                    || self.config.is_some()
                    || self.purge
                    || self.no_start
                {
                    return Err(unexpected("option"));
                }
                if command == "desktop-helper" {
                    Ok(Command::DesktopHelper)
                } else {
                    Ok(Command::TrayHelper)
                }
            }
            "run" | "uninstall" | "inventory" => {
                if install_options || package_options || self.no_start {
                    return Err(unexpected("option"));
                }
                match command {
                    "run" if !self.purge => Ok(Command::Run {
                        config: self.config,
                    }),
                    "uninstall" if self.config.is_none() => {
                        Ok(Command::Uninstall { purge: self.purge })
                    }
                    "inventory" if self.config.is_none() && !self.purge => Ok(Command::Inventory),
                    _ => Err(unexpected("option")),
                }
            }
            other => Err(usage(format!("commande inconnue : {other}"))),
        }
    }
}

/// Erreur de validation d'une installation.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("l'URL du serveur doit commencer par wss:// (TLS obligatoire)")]
    InsecureUrl,
    #[error("l'URL du serveur contient un caractère interdit")]
    InvalidUrl,
    #[error("empreinte attendue : SHA-256 en hexadécimal (64 caractères, « : » tolérés)")]
    InvalidPin,
    #[error("jeton d'enrôlement vide")]
    EmptyToken,
    #[error(
        "jeton d'enrôlement invalide : attendu « rmm_enr_ » suivi de 43 caractères (lettres, \
         chiffres, « - » ou « _ »), seul sur une ligne, en UTF-8 sans BOM. Le fichier ou l'entrée standard \
         doit contenir le jeton affiché à sa création dans la console, pas la commande d'installation"
    )]
    InvalidToken,
    #[error(
        "--enrollment-token-file est obligatoire : aucune identité d'agent gardée sur ce poste \
         (première installation, ou désinstallation avec --purge)"
    )]
    TokenRequired,
}

/// Jeton à lire pour cette installation. Obligatoire sans identité gardée ; facultatif avec
/// (clé de l'agent et clé du serveur présentes) : le serveur reconnaît la clé de l'agent et
/// n'utilise pas de jeton.
pub fn require_token(
    source: Option<&TokenSource>,
    identity_kept: bool,
) -> Result<Option<&TokenSource>, ConfigError> {
    match (source, identity_kept) {
        (Some(source), _) => Ok(Some(source)),
        (None, true) => Ok(None),
        (None, false) => Err(ConfigError::TokenRequired),
    }
}

/// Fichier de la clé de l'agent dans le répertoire d'état.
const IDENTITY_KEY_FILE: &str = "agent.key";

/// Vrai si `state_dir` garde une identité complète : clé de l'agent (`agent_key_file`) et clé
/// publique du serveur (`server.pub`), laissées par une désinstallation sans `--purge`.
pub fn identity_kept(state_dir: &std::path::Path, agent_key_file: &str) -> bool {
    state_dir.join(agent_key_file).is_file() && state_dir.join("server.pub").is_file()
}

/// Taille maximale du fichier de jeton.
const MAX_TOKEN_BYTES: u64 = 4096;

/// Lecture du jeton impossible.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReadTokenError {
    #[error("lecture du jeton : {0}")]
    Io(String),
    #[error(transparent)]
    Config(ConfigError),
}

/// Lit le jeton (fichier ou entrée standard) : contenu sans les blancs de début et de fin.
pub fn read_token(reader: impl Read) -> Result<Zeroizing<String>, ReadTokenError> {
    let mut text = Zeroizing::new(String::new());
    reader
        .take(MAX_TOKEN_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|error| match error.kind() {
            // Contenu qui n'est pas de l'UTF-8 (fichier en UTF-16 de PowerShell 5.1, binaire).
            std::io::ErrorKind::InvalidData => ReadTokenError::Config(ConfigError::InvalidToken),
            _ => ReadTokenError::Io(error.to_string()),
        })?;
    if text.len() as u64 > MAX_TOKEN_BYTES {
        return Err(ReadTokenError::Config(ConfigError::InvalidToken));
    }
    let token = Zeroizing::new(text.trim().to_owned());
    validate_token(&token).map_err(ReadTokenError::Config)?;
    Ok(token)
}

fn validate_token(token: &str) -> Result<(), ConfigError> {
    if token.is_empty() {
        return Err(ConfigError::EmptyToken);
    }
    if !is_enrollment_token(token) {
        return Err(ConfigError::InvalidToken);
    }
    Ok(())
}

/// Empreinte SHA-256 normalisée : 64 caractères hexadécimaux minuscules, sans `:`.
pub fn normalize_pin(pin: &str) -> Result<String, ConfigError> {
    let compact: String = pin.trim().chars().filter(|c| *c != ':').collect();
    if compact.len() == 64 && compact.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(compact.to_ascii_lowercase())
    } else {
        Err(ConfigError::InvalidPin)
    }
}

/// Contenu de `agent.toml` (format lu par `rmm_agent::AgentConfig`). Le jeton y figure jusqu'au
/// premier enrôlement réussi, après quoi l'agent l'efface du fichier.
pub fn render_agent_config(
    server_url: &str,
    pin: &str,
    token: Option<&str>,
    state_dir: &Path,
) -> Result<String, ConfigError> {
    let url = server_url.trim();
    let secure = url
        .get(..6)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("wss://"));
    if !secure {
        return Err(ConfigError::InsecureUrl);
    }
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(ConfigError::InvalidUrl);
    }
    let pin = normalize_pin(pin)?;
    if let Some(token) = token {
        validate_token(token)?;
    }
    let mut document = toml_edit::DocumentMut::new();
    document["server_url"] = toml_edit::value(url);
    document["server_certificate_sha256"] = toml_edit::value(pin);
    if let Some(token) = token {
        document["enrollment_token"] = toml_edit::value(token);
    }
    document["state_dir"] = toml_edit::value(state_dir.to_string_lossy().into_owned());
    Ok(format!(
        "# Écrit par « rmm-agent install ». Le jeton d'enrôlement est effacé de ce fichier par\n\
         # l'agent dès le premier enrôlement réussi.\n{document}"
    ))
}

/// Emplacements de l'agent sur le poste (modifiables pour les tests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub config_path: PathBuf,
    pub state_dir: PathBuf,
}

impl Layout {
    pub fn system() -> Self {
        Self {
            config_path: PathBuf::from(CONFIG_PATH),
            state_dir: PathBuf::from(STATE_DIR),
        }
    }

    fn config_dir(&self) -> &Path {
        self.config_path.parent().unwrap_or(Path::new("/"))
    }
}

/// Gestionnaire de services (systemd ; remplacé dans les tests).
pub trait ServiceManager {
    /// systemd est-il le gestionnaire du poste (`/run/systemd/system` présent) ?
    fn available(&self) -> bool;
    /// `systemctl enable --now rmm-agent.service`.
    fn enable_now(&self) -> Result<(), String>;
    /// `systemctl disable --now rmm-agent.service`.
    fn disable_now(&self) -> Result<(), String>;
}

/// systemd réel, par `systemctl`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Systemd;

impl Systemd {
    fn systemctl(args: &[&str]) -> Result<(), String> {
        let output = Process::new("systemctl")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("systemctl impossible : {error}"))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "systemctl {} : {} {}",
                args.join(" "),
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ))
        }
    }
}

impl ServiceManager for Systemd {
    fn available(&self) -> bool {
        Path::new("/run/systemd/system").is_dir()
    }

    fn enable_now(&self) -> Result<(), String> {
        Self::systemctl(&["daemon-reload"])?;
        Self::systemctl(&["enable", "--now", UNIT_NAME])
    }

    fn disable_now(&self) -> Result<(), String> {
        Self::systemctl(&["disable", "--now", UNIT_NAME])
    }
}

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error("{0} : réservé à root (sudo)")]
    NotRoot(&'static str),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Token(#[from] ReadTokenError),
    #[error(transparent)]
    Fs(#[from] FsError),
    #[error("lecture du fichier de jeton {0} : {1}")]
    TokenFile(PathBuf, String),
    #[error(
        "{0} existe déjà : l'agent est déjà installé (« rmm-agent uninstall --purge » d'abord)"
    )]
    AlreadyInstalled(PathBuf),
    #[error("service systemd : {0}")]
    Service(String),
    #[error(transparent)]
    Artifact(#[from] ArtifactError),
    #[error(transparent)]
    Installer(#[from] InstallerError),
    #[error("{0}")]
    Package(String),
}

/// Refuse une commande d'administration lancée sans les droits de root.
pub fn require_root(what: &'static str) -> Result<(), InstallError> {
    if nix::unistd::geteuid().is_root() {
        Ok(())
    } else {
        Err(InstallError::NotRoot(what))
    }
}

/// Ce qu'a fait l'installation pour le service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceState {
    /// Activé et démarré.
    Started,
    /// `--no-start` : configuration écrite, service non démarré.
    NotStarted,
    /// Pas de systemd sur ce poste (conteneur) : à démarrer autrement (`rmm-agent run`).
    NoSystemd,
}

/// Écrit la configuration, crée le répertoire d'état et démarre le service.
pub fn install(
    options: &InstallOptions,
    layout: &Layout,
    services: &dyn ServiceManager,
) -> Result<ServiceState, InstallError> {
    let kept = identity_kept(&layout.state_dir, IDENTITY_KEY_FILE);
    let token = match require_token(options.token_source.as_ref(), kept)? {
        Some(TokenSource::File(path)) => {
            let file = std::fs::File::open(path)
                .map_err(|error| InstallError::TokenFile(path.clone(), error.to_string()))?;
            Some(read_token(file)?)
        }
        Some(TokenSource::Stdin) => Some(read_token(io::stdin().lock())?),
        None => None,
    };
    let config = Zeroizing::new(render_agent_config(
        &options.server_url,
        &options.pin,
        token.as_ref().map(|token| token.as_str()),
        &layout.state_dir,
    )?);
    if layout.config_path.exists() {
        return Err(InstallError::AlreadyInstalled(layout.config_path.clone()));
    }
    fsutil::ensure_owned_dir(layout.config_dir(), 0o700)?;
    fsutil::write_atomic(&layout.config_path, config.as_bytes(), 0o600)?;
    fsutil::ensure_owned_dir(&layout.state_dir, 0o700)?;

    if !options.start {
        return Ok(ServiceState::NotStarted);
    }
    if !services.available() {
        return Ok(ServiceState::NoSystemd);
    }
    services.enable_now().map_err(InstallError::Service)?;
    Ok(ServiceState::Started)
}

/// Arrête et désactive le service, supprime la configuration ; avec `purge`, supprime aussi
/// l'identité de l'agent (répertoire d'état). Le binaire et l'unité appartiennent au paquet
/// (`apt-get purge rmm-agent`, `dnf remove rmm-agent`).
pub fn uninstall(
    purge: bool,
    layout: &Layout,
    services: &dyn ServiceManager,
) -> Result<(), InstallError> {
    if services.available() {
        services.disable_now().map_err(InstallError::Service)?;
    }
    fsutil::remove_all(&layout.config_path)?;
    if purge {
        fsutil::remove_all(&layout.state_dir)?;
        let config_dir = layout.config_dir();
        if let Err(error) = std::fs::remove_dir(config_dir)
            && error.kind() != io::ErrorKind::NotFound
        {
            tracing::warn!(path = %config_dir.display(), %error, "répertoire non supprimé (non vide ?)");
        }
    }
    Ok(())
}

/// Délai d'une installation locale (diagnostic).
const LOCAL_PACKAGE_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// Installe un paquet local : copie dans le cache, vérification de la taille et de l'empreinte
/// données, puis le même installeur qu'un ordre du serveur.
pub fn install_local_package(file: &Path, sha256: &str) -> Result<InstallOutcome, InstallError> {
    let kind = match file.extension().and_then(|ext| ext.to_str()) {
        Some("deb") => PackageKind::Deb,
        Some("rpm") => PackageKind::Rpm,
        _ => {
            return Err(InstallError::Package(
                "extension .deb ou .rpm attendue".into(),
            ));
        }
    };
    let expected = parse_sha256(sha256).ok_or_else(|| {
        InstallError::Package("SHA-256 attendu : 64 caractères hexadécimaux".into())
    })?;
    let installer = Installer::detect(kind)?;
    let mut source = std::fs::File::open(file)
        .map_err(|error| InstallError::Package(format!("{} : {error}", file.display())))?;
    let size = source
        .metadata()
        .map_err(|error| InstallError::Package(format!("{} : {error}", file.display())))?
        .len();
    let name = format!("local-{}.{}", std::process::id(), kind.extension());
    let mut artifact = ArtifactFile::create(Path::new(PACKAGE_CACHE_DIR), &name, size, expected)?;
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = source
            .read(&mut buffer)
            .map_err(|error| InstallError::Package(format!("{} : {error}", file.display())))?;
        if read == 0 {
            break;
        }
        artifact.write(&buffer[..read])?;
    }
    let package = artifact.finish()?;
    Ok(run_installer(
        &installer,
        package.path(),
        &[],
        &[0],
        LOCAL_PACKAGE_TIMEOUT,
        &CancelFlag::new(),
    ))
}

fn parse_sha256(text: &str) -> Option<[u8; 32]> {
    let mut out = [0u8; 32];
    hex::decode_to_slice(text.trim(), &mut out).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn le_jeton_n_est_facultatif_qu_avec_une_identite_gardee() {
        let stdin = TokenSource::Stdin;
        assert_eq!(require_token(Some(&stdin), false), Ok(Some(&stdin)));
        assert_eq!(require_token(Some(&stdin), true), Ok(Some(&stdin)));
        assert_eq!(require_token(None, true), Ok(None));
        let error = require_token(None, false).expect_err("jeton exigé");
        assert_eq!(error, ConfigError::TokenRequired);
        assert!(
            error
                .to_string()
                .contains("--enrollment-token-file est obligatoire")
        );
        assert!(error.to_string().contains("--purge"));
    }

    #[test]
    fn l_identite_gardee_exige_les_deux_cles() {
        let dir = tempfile::tempdir().expect("répertoire");
        assert!(!identity_kept(dir.path(), "agent.key"));
        std::fs::write(dir.path().join("agent.key"), [1u8; 32]).expect("clé");
        assert!(!identity_kept(dir.path(), "agent.key"), "server.pub manque");
        std::fs::write(dir.path().join("server.pub"), [2u8; 32]).expect("clé du serveur");
        assert!(identity_kept(dir.path(), "agent.key"));
        assert!(!identity_kept(&dir.path().join("absent"), "agent.key"));
    }

    #[test]
    fn sans_jeton_la_configuration_n_a_pas_de_cle_enrollment_token() {
        let text =
            render_agent_config("wss://rmm/agent", PIN, None, Path::new("/s")).expect("toml");
        let document: toml_edit::DocumentMut = text.parse().expect("relecture");
        assert!(document.get("enrollment_token").is_none(), "{text}");
        assert_eq!(document["server_url"].as_str(), Some("wss://rmm/agent"));
    }

    const PIN: &str = "AB01AB01AB01AB01AB01AB01AB01AB01AB01AB01AB01AB01AB01AB01AB01AB01";
    /// Jeton fictif au format du serveur.
    const TOKEN: &str = "rmm_enr_Ab1-_Ab1-_Ab1-_Ab1-_Ab1-_Ab1-_Ab1-_Ab1-_xyz";

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn les_assistants_se_lancent_sans_option() {
        assert_eq!(
            parse_args(args(&["desktop-helper"])),
            Ok(Command::DesktopHelper)
        );
        assert_eq!(parse_args(args(&["tray-helper"])), Ok(Command::TrayHelper));
        assert!(parse_args(args(&["tray-helper", "--purge"])).is_err());
    }

    #[test]
    fn l_installation_lit_ses_options() {
        let command = parse_args(args(&[
            "install",
            "--server-url",
            "wss://rmm.example.com:8443/agent",
            "--pin",
            PIN,
            "--enrollment-token-file=/root/jeton.txt",
        ]))
        .expect("commande");
        assert_eq!(
            command,
            Command::Install(InstallOptions {
                server_url: "wss://rmm.example.com:8443/agent".into(),
                pin: PIN.into(),
                token_source: Some(TokenSource::File(PathBuf::from("/root/jeton.txt"))),
                start: true,
            })
        );
        let command = parse_args(args(&[
            "install",
            "--enrollment-token-file",
            "-",
            "--no-start",
            "--pin",
            PIN,
            "--server-url",
            "wss://x/agent",
        ]))
        .expect("commande");
        assert!(matches!(
            command,
            Command::Install(InstallOptions {
                token_source: Some(TokenSource::Stdin),
                start: false,
                ..
            })
        ));
    }

    #[test]
    fn le_jeton_en_argument_est_refuse() {
        for forbidden in [
            vec!["install", "--enrollment-token", "secret"],
            vec!["install", "--enrollment-token=secret"],
            vec!["install", "--token", "secret"],
            vec!["install", "-t", "secret"],
        ] {
            let error = parse_args(args(&forbidden)).expect_err("refus");
            assert!(error.0.contains("jamais en argument"), "{error}");
            assert!(!error.0.contains("secret"));
        }
    }

    #[test]
    fn run_prend_le_chemin_de_configuration() {
        assert_eq!(
            parse_args(args(&["run", "--config", "/tmp/a.toml"])),
            Ok(Command::Run {
                config: Some(PathBuf::from("/tmp/a.toml"))
            })
        );
        assert_eq!(
            parse_args(args(&["run", "--config=/tmp/b.toml"])),
            Ok(Command::Run {
                config: Some(PathBuf::from("/tmp/b.toml"))
            })
        );
        assert_eq!(
            parse_args(args(&["run"])),
            Ok(Command::Run { config: None })
        );
    }

    #[test]
    fn les_options_manquantes_ou_deplacees_sont_signalees() {
        assert!(parse_args(args(&[])).is_err());
        assert!(parse_args(args(&["install", "--pin", PIN])).is_err());
        assert!(parse_args(args(&["install", "--server-url"])).is_err());
        assert!(parse_args(args(&["run", "--pin", PIN])).is_err());
        assert!(parse_args(args(&["run", "--purge"])).is_err());
        assert!(parse_args(args(&["run", "--jeton", "x"])).is_err());
        assert!(parse_args(args(&["inventory", "--config", "/x"])).is_err());
        assert!(parse_args(args(&["uninstall", "--no-start"])).is_err());
        assert!(parse_args(args(&["install-package", "--file", "/x.deb"])).is_err());
        assert!(parse_args(args(&["service"])).is_err());
        assert_eq!(
            parse_args(args(&["uninstall", "--purge"])),
            Ok(Command::Uninstall { purge: true })
        );
        assert_eq!(parse_args(args(&["inventory"])), Ok(Command::Inventory));
        assert_eq!(
            parse_args(args(&[
                "install-package",
                "--file",
                "/a.rpm",
                "--sha256",
                "ab"
            ])),
            Ok(Command::InstallPackage {
                file: PathBuf::from("/a.rpm"),
                sha256: "ab".into()
            })
        );
        assert_eq!(parse_args(args(&["help"])), Ok(Command::Help));
        assert_eq!(parse_args(args(&["--help"])), Ok(Command::Help));
        assert_eq!(parse_args(args(&["run", "--help"])), Ok(Command::Help));
    }

    #[test]
    fn le_jeton_est_lu_sans_ses_blancs() {
        for content in [
            TOKEN.to_owned(),
            format!("{TOKEN}\n"),
            format!("  {TOKEN}\r\n"),
        ] {
            let token = read_token(content.as_bytes()).expect("jeton");
            assert_eq!(token.as_str(), TOKEN);
        }
    }

    #[test]
    fn un_fichier_en_utf_16_est_refuse_comme_jeton_invalide() {
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain(TOKEN.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(
            read_token(utf16.as_slice()),
            Err(ReadTokenError::Config(ConfigError::InvalidToken))
        );
    }

    #[test]
    fn un_jeton_en_argument_n_est_jamais_repete() {
        let inline = format!("--enrollment-token-file={TOKEN}");
        for arguments in [
            vec!["install", "--enrollment-token-file", TOKEN],
            vec!["install", inline.as_str()],
            vec!["install", TOKEN],
            vec![TOKEN],
        ] {
            let error = parse_args(args(&arguments)).expect_err("refus");
            assert!(error.0.contains("jamais en argument"), "{error}");
            assert!(!error.0.contains(TOKEN), "{error}");
        }
    }

    #[test]
    fn un_fichier_de_jeton_vide_est_refuse() {
        for content in ["", "\n\n", "  \r\n"] {
            assert_eq!(
                read_token(content.as_bytes()),
                Err(ReadTokenError::Config(ConfigError::EmptyToken))
            );
        }
    }

    #[test]
    fn un_contenu_qui_n_est_pas_un_jeton_est_refuse_sans_etre_affiche() {
        // La commande de déploiement scripté collée à la place du jeton (issue #336).
        let command = format!(
            "try {{ .\\rmm-agent.exe install --server-url 'wss://h/agent' --pin '{PIN}' \
             --enrollment-token-file 'C:\\ProgramData\\rmm-enrollment.token' }} finally {{ }}"
        );
        for content in [
            command,
            // Trop long : un caractère de plus, deux jetons, plus que la taille lue.
            format!("{TOKEN}A"),
            format!("{TOKEN}\n{TOKEN}"),
            "a".repeat(5000),
            TOKEN[..TOKEN.len() - 1].to_owned(),
            format!("\u{FEFF}{TOKEN}"),
        ] {
            let error = read_token(content.as_bytes()).expect_err("refus");
            assert_eq!(error, ReadTokenError::Config(ConfigError::InvalidToken));
            let message = format!("{error} {error:?}");
            assert!(!message.contains(&TOKEN[8..]), "{message}");
            assert!(!message.contains("wss://"), "{message}");
        }
    }

    #[test]
    fn la_configuration_ecrite_est_du_toml_valide_et_echappe() {
        let token = TOKEN;
        let text = render_agent_config(
            "wss://rmm.example.com/agent",
            PIN,
            Some(token),
            Path::new(STATE_DIR),
        )
        .expect("toml");
        let document: toml_edit::DocumentMut = text.parse().expect("relecture");
        assert_eq!(
            document["server_url"].as_str(),
            Some("wss://rmm.example.com/agent")
        );
        assert_eq!(
            document["server_certificate_sha256"].as_str(),
            Some(PIN.to_ascii_lowercase().as_str())
        );
        assert_eq!(document["enrollment_token"].as_str(), Some(token));
        assert_eq!(document["state_dir"].as_str(), Some("/var/lib/rmm-agent"));
        assert_eq!(
            render_agent_config("ws://rmm/agent", PIN, Some("x"), Path::new("/s")),
            Err(ConfigError::InsecureUrl)
        );
        assert_eq!(
            render_agent_config("wss://rmm/agent\nx = 1", PIN, Some("x"), Path::new("/s")),
            Err(ConfigError::InvalidUrl)
        );
        assert_eq!(
            render_agent_config("wss://rmm/agent", "abcd", Some("x"), Path::new("/s")),
            Err(ConfigError::InvalidPin)
        );
    }

    /// systemd simulé : enregistre les appels.
    #[derive(Default)]
    struct FakeSystemd {
        available: bool,
        calls: RefCell<Vec<&'static str>>,
    }

    impl ServiceManager for FakeSystemd {
        fn available(&self) -> bool {
            self.available
        }
        fn enable_now(&self) -> Result<(), String> {
            self.calls.borrow_mut().push("enable --now");
            Ok(())
        }
        fn disable_now(&self) -> Result<(), String> {
            self.calls.borrow_mut().push("disable --now");
            Ok(())
        }
    }

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path)
            .expect("métadonnées")
            .permissions()
            .mode()
            & 0o7777
    }

    #[test]
    fn l_installation_ecrit_une_configuration_privee_puis_demarre_le_service() {
        let dir = tempfile::tempdir().expect("répertoire");
        let layout = Layout {
            config_path: dir.path().join("etc/rmm-agent/agent.toml"),
            state_dir: dir.path().join("var/lib/rmm-agent"),
        };
        let token_file = dir.path().join("jeton");
        std::fs::write(&token_file, format!("{TOKEN}\n")).expect("jeton");
        let options = InstallOptions {
            server_url: "wss://rmm.example.com/agent".into(),
            pin: PIN.into(),
            token_source: Some(TokenSource::File(token_file)),
            start: true,
        };
        let systemd = FakeSystemd {
            available: true,
            ..FakeSystemd::default()
        };
        assert_eq!(
            install(&options, &layout, &systemd).expect("installation"),
            ServiceState::Started
        );
        assert_eq!(*systemd.calls.borrow(), ["enable --now"]);
        assert_eq!(mode(&layout.config_path), 0o600);
        assert_eq!(mode(layout.config_path.parent().expect("parent")), 0o700);
        assert_eq!(mode(&layout.state_dir), 0o700);
        let text = std::fs::read_to_string(&layout.config_path).expect("lecture");
        assert!(text.contains(TOKEN));

        // Une seconde installation est refusée, sans toucher au fichier.
        assert!(matches!(
            install(&options, &layout, &systemd),
            Err(InstallError::AlreadyInstalled(_))
        ));

        // Désinstallation simple : la configuration part, l'identité reste.
        std::fs::write(layout.state_dir.join("agent.key"), [7u8; 32]).expect("clé");
        uninstall(false, &layout, &systemd).expect("désinstallation");
        assert_eq!(*systemd.calls.borrow(), ["enable --now", "disable --now"]);
        assert!(!layout.config_path.exists());
        assert!(layout.state_dir.join("agent.key").exists());

        // Purge : plus rien.
        uninstall(true, &layout, &systemd).expect("purge");
        assert!(!layout.state_dir.exists());
        assert!(!layout.config_path.parent().expect("parent").exists());
    }

    #[test]
    fn une_reinstallation_qui_garde_l_identite_se_passe_de_jeton() {
        let dir = tempfile::tempdir().expect("répertoire");
        let layout = Layout {
            config_path: dir.path().join("etc/agent.toml"),
            state_dir: dir.path().join("etat"),
        };
        let mut options = InstallOptions {
            server_url: "wss://rmm/agent".into(),
            pin: PIN.into(),
            token_source: None,
            start: false,
        };
        // Première installation : le jeton est exigé, rien n'est écrit.
        assert!(matches!(
            install(&options, &layout, &FakeSystemd::default()),
            Err(InstallError::Config(ConfigError::TokenRequired))
        ));
        assert!(!layout.config_path.exists());

        // Identité gardée par un « uninstall » sans --purge : installation sans jeton.
        std::fs::create_dir_all(&layout.state_dir).expect("état");
        std::fs::write(layout.state_dir.join("agent.key"), [7u8; 32]).expect("clé");
        std::fs::write(layout.state_dir.join("server.pub"), [8u8; 32]).expect("clé du serveur");
        install(&options, &layout, &FakeSystemd::default()).expect("réinstallation");
        let text = std::fs::read_to_string(&layout.config_path).expect("lecture");
        assert!(!text.contains("enrollment_token"), "{text}");

        // Un jeton fourni quand même est écrit (sans effet pour une clé connue du serveur).
        std::fs::remove_file(&layout.config_path).expect("suppression");
        let token_file = dir.path().join("jeton");
        std::fs::write(&token_file, format!("{TOKEN}\n")).expect("jeton");
        options.token_source = Some(TokenSource::File(token_file));
        install(&options, &layout, &FakeSystemd::default()).expect("réinstallation");
        let text = std::fs::read_to_string(&layout.config_path).expect("lecture");
        assert!(text.contains(TOKEN), "{text}");
    }

    #[test]
    fn sans_systemd_ou_avec_no_start_le_service_n_est_pas_demarre() {
        let dir = tempfile::tempdir().expect("répertoire");
        let token_file = dir.path().join("jeton");
        std::fs::write(&token_file, TOKEN).expect("jeton");
        let layout = |name: &str| Layout {
            config_path: dir.path().join(name).join("agent.toml"),
            state_dir: dir.path().join(name).join("etat"),
        };
        let mut options = InstallOptions {
            server_url: "wss://rmm/agent".into(),
            pin: PIN.into(),
            token_source: Some(TokenSource::File(token_file)),
            start: true,
        };
        let no_systemd = FakeSystemd::default();
        assert_eq!(
            install(&options, &layout("a"), &no_systemd).expect("installation"),
            ServiceState::NoSystemd
        );
        options.start = false;
        let systemd = FakeSystemd {
            available: true,
            ..FakeSystemd::default()
        };
        assert_eq!(
            install(&options, &layout("b"), &systemd).expect("installation"),
            ServiceState::NotStarted
        );
        assert!(systemd.calls.borrow().is_empty());
        assert!(no_systemd.calls.borrow().is_empty());
    }

    #[test]
    fn une_configuration_invalide_n_ecrit_rien() {
        let dir = tempfile::tempdir().expect("répertoire");
        let token_file = dir.path().join("jeton");
        std::fs::write(&token_file, TOKEN).expect("jeton");
        let layout = Layout {
            config_path: dir.path().join("etc/agent.toml"),
            state_dir: dir.path().join("etat"),
        };
        let options = InstallOptions {
            server_url: "ws://rmm/agent".into(),
            pin: PIN.into(),
            token_source: Some(TokenSource::File(token_file)),
            start: true,
        };
        assert!(matches!(
            install(&options, &layout, &FakeSystemd::default()),
            Err(InstallError::Config(ConfigError::InsecureUrl))
        ));
        assert!(!dir.path().join("etc").exists());
    }

    #[test]
    fn une_empreinte_de_paquet_illisible_est_refusee() {
        assert_eq!(parse_sha256(&"ab".repeat(32)), Some([0xab; 32]));
        assert_eq!(parse_sha256("abcd"), None);
        assert!(matches!(
            install_local_package(Path::new("/tmp/x.tar.gz"), "ab"),
            Err(InstallError::Package(_))
        ));
    }
}
