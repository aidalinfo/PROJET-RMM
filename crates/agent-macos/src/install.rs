//! Ligne de commande de `rmm-agent` sous macOS, et installation sur le poste.
//!
//! ```text
//! rmm-agent install --server-url wss://rmm.example.com:8443/agent --pin <sha256> \
//!                   --enrollment-token-file <fichier | -> [--no-start]
//! rmm-agent uninstall [--purge]
//! rmm-agent run [--config <chemin>]
//! rmm-agent inventory
//! rmm-agent licences
//! rmm-agent install-package --file <paquet.pkg> --sha256 <empreinte>
//! ```
//!
//! **Le jeton d'enrôlement n'est jamais un argument** (S11 ; `ps` montre la ligne de commande de
//! tout processus à tous les comptes) : il se lit dans un fichier, ou sur l'entrée standard avec
//! `-`. Une option qui le passerait en clair est refusée avec un message explicite.
//!
//! Il n'y a pas de gestionnaire de paquets sous macOS : `install` fait tout. Il copie le binaire en
//! cours vers [`crate::BINARY_PATH`] (0755, dans `bin/` 0755), écrit [`crate::CONFIG_PATH`] (0600,
//! dans [`crate::AGENT_DIR`], 0711 à root : traversable par l'assistant de bureau, qui tourne sous
//! le compte de l'utilisateur, mais pas listable), crée [`crate::STATE_DIR`] (0700), écrit le plist du démon
//! ([`crate::LAUNCHD_PLIST_PATH`], 0644) puis le charge (`launchctl bootstrap system`). Avec
//! `--no-start`, rien n'est chargé. `uninstall` défait tout cela, et garde l'identité de l'agent
//! sauf avec `--purge`.
//!
//! `licences` affiche (sortie standard, sans droits root ni connexion) la licence, les notices et la
//! déclaration du code source embarquées dans le binaire (issue #257). `install` les écrit dans
//! [`crate::LICENCES_DIR`] (0755, fichiers 0644) ; une écriture impossible fait ÉCHOUER
//! l'installation (une licence absente est un défaut de conformité). `uninstall` supprime ce dossier
//! avec le binaire.
//!
//! Même forme de ligne de commande que l'agent Linux (`rmm-agent-linux`, module `install`) ; pas de
//! code commun, chacun restant dans son crate système.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use zeroize::Zeroizing;

use crate::fsutil::Widened;
use crate::fsutil::{self, FsError};
use crate::launchd::{self, DaemonDefinition, ServiceManager};
use crate::package::{
    ArtifactError, ArtifactFile, CancelFlag, EXTENSION, InstallOutcome, Installer, run_installer,
};
use crate::{
    AGENT_DIR, AGENT_DIR_MODE, BINARY_DIR_MODE, BINARY_PATH, CONFIG_PATH, LAUNCHD_LABEL,
    LAUNCHD_PLIST_PATH, LICENCES_DIR, LOG_DIR, PACKAGE_CACHE_DIR, STATE_DIR,
};

/// Commande demandée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Exécution de l'agent (lancée par launchd, ou au premier plan pour un diagnostic).
    Run {
        config: Option<PathBuf>,
    },
    Install(InstallOptions),
    Uninstall {
        purge: bool,
    },
    /// Affiche l'inventaire du poste en JSON (diagnostic).
    Inventory,
    /// Affiche la licence, les notices et le code source correspondant embarqués (issue #257).
    Licences,
    /// Installe un paquet local par le même chemin qu'un ordre du serveur (diagnostic).
    InstallPackage {
        file: PathBuf,
        sha256: String,
    },
    /// Assistant de bureau distant, lancé par le démon dans la session de l'utilisateur (sortie
    /// standard réservée aux trames pour le démon).
    DesktopHelper,
    /// Icône de la barre des menus, lancée par le démon dans la session de l'utilisateur (entrée
    /// standard : sessions ouvertes ; sortie standard : demandes de fin, ADR 0021).
    MenubarHelper,
    Help,
}

/// Options d'installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallOptions {
    pub server_url: String,
    pub pin: String,
    /// Jeton d'enrôlement : absent pour une réinstallation qui garde l'identité de l'agent.
    pub token_source: Option<TokenSource>,
    /// Charger le démon launchd (défaut) ; `--no-start` pour préparer un poste modèle.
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
  rmm-agent licences
  rmm-agent install-package --file <paquet.pkg> --sha256 <empreinte>

Le jeton d'enrôlement se lit dans un fichier ou sur l'entrée standard (-), jamais en argument.
Il est obligatoire, sauf pour réinstaller un agent dont l'identité a été gardée (uninstall sans --purge).
install, uninstall et install-package demandent les droits de root (sudo).
licences affiche la licence (AGPL-3.0-only), les notices et le code source correspondant, sans droits ni connexion.";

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

/// Analyse les arguments (sans le nom du programme).
pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Command, UsageError> {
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
            return Err(usage(
                "le jeton d'enrôlement ne se passe jamais en argument (il serait visible de tous \
                 les comptes du poste) : utilisez --enrollment-token-file <fichier> ou \
                 --enrollment-token-file - (entrée standard)",
            ));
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
            "desktop-helper" | "menubar-helper" => {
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
                    Ok(Command::MenubarHelper)
                }
            }
            "licences" => {
                if install_options
                    || package_options
                    || self.config.is_some()
                    || self.purge
                    || self.no_start
                {
                    return Err(unexpected("option"));
                }
                Ok(Command::Licences)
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
        "jeton d'enrôlement invalide (une seule ligne, sans caractère de contrôle, 4 Kio au plus)"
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
        .map_err(|error| ReadTokenError::Io(error.to_string()))?;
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
    if token.chars().any(char::is_control) {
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
    /// Répertoire de l'agent (0711) : contient la configuration, l'identité, les paquets et le
    /// binaire.
    pub agent_dir: PathBuf,
    pub config_path: PathBuf,
    pub state_dir: PathBuf,
    /// Dossier de la licence et des notices ([`crate::LICENCES_DIR`]).
    pub licences_dir: PathBuf,
    pub package_dir: PathBuf,
    pub binary_path: PathBuf,
    pub plist_path: PathBuf,
    pub log_dir: PathBuf,
    pub label: String,
}

impl Layout {
    pub fn system() -> Self {
        Self {
            agent_dir: PathBuf::from(AGENT_DIR),
            config_path: PathBuf::from(CONFIG_PATH),
            state_dir: PathBuf::from(STATE_DIR),
            licences_dir: PathBuf::from(LICENCES_DIR),
            package_dir: PathBuf::from(PACKAGE_CACHE_DIR),
            binary_path: PathBuf::from(BINARY_PATH),
            plist_path: PathBuf::from(LAUNCHD_PLIST_PATH),
            log_dir: PathBuf::from(LOG_DIR),
            label: LAUNCHD_LABEL.to_owned(),
        }
    }

    /// Postes installés avant la correction M2 (répertoire de l'agent et `bin/` en 0700) : ajoute
    /// les bits qui permettent à l'utilisateur de la console d'exécuter le binaire (traversée du
    /// répertoire de l'agent, lecture et exécution de `bin/` et du binaire). N'en retire jamais et
    /// ne touche ni à la configuration, ni à l'identité, ni aux paquets. Un chemin absent est
    /// ignoré ; un lien symbolique ou un autre propriétaire est refusé. Rend ce qui a changé (vide
    /// si tout était déjà en ordre), pour le journaliser une fois.
    pub fn repair_helper_access(&self) -> Result<Vec<Widened>, FsError> {
        let mut targets = vec![(self.agent_dir.as_path(), AGENT_DIR_MODE & 0o077, true)];
        if let Some(bin_dir) = self.binary_dir() {
            targets.push((bin_dir, BINARY_DIR_MODE & 0o077, true));
        }
        targets.push((self.binary_path.as_path(), BINARY_DIR_MODE & 0o077, false));
        let mut widened = Vec::new();
        for (path, bits, dir) in targets {
            if let Some(change) = fsutil::grant_mode_bits(path, bits, dir)? {
                widened.push(change);
            }
        }
        Ok(widened)
    }

    /// Répertoire du binaire (`bin/`), s'il est distinct du répertoire de l'agent.
    fn binary_dir(&self) -> Option<&Path> {
        self.binary_path
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty() && *dir != self.agent_dir)
    }

    fn definition(&self) -> DaemonDefinition<'_> {
        DaemonDefinition {
            label: &self.label,
            binary: &self.binary_path,
            config: &self.config_path,
            log_dir: &self.log_dir,
        }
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
    #[error("copie du binaire {0} : {1}")]
    Binary(PathBuf, String),
    #[error("plist du démon : {0}")]
    Plist(String),
    #[error("démon launchd : {0}")]
    Service(String),
    #[error(transparent)]
    Artifact(#[from] ArtifactError),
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

/// Ce qu'a fait l'installation pour le démon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceState {
    /// Chargé et démarré.
    Started,
    /// `--no-start` : tout est écrit, le démon n'est pas chargé.
    NotStarted,
    /// Pas de launchd (essai hors macOS) : à démarrer autrement (`rmm-agent run`).
    NoLaunchd,
}

/// Fichier de licence et de notices à poser sur le poste : `(nom, contenu)`.
pub type LicenceFile = (&'static str, String);

/// Écrit (ou réécrit) les fichiers de `files` dans `dir` (0755 ; fichiers 0644, écriture atomique).
pub fn write_licences(dir: &Path, files: &[LicenceFile]) -> Result<(), FsError> {
    fsutil::ensure_owned_dir(dir, 0o755)?;
    for (name, content) in files {
        fsutil::write_atomic(&dir.join(name), content.as_bytes(), 0o644)?;
    }
    Ok(())
}

/// Copie le binaire en cours, écrit la configuration, le plist, la licence et les notices
/// ([`write_licences`], échec = installation refusée), puis charge le démon.
/// `current_exe` est le binaire à installer (celui qui s'exécute).
pub fn install(
    options: &InstallOptions,
    layout: &Layout,
    current_exe: &Path,
    services: &dyn ServiceManager,
    licences: &[LicenceFile],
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
    let plist = launchd::render_plist(&layout.definition())
        .map_err(|error| InstallError::Plist(error.to_string()))?;
    if layout.config_path.exists() {
        return Err(InstallError::AlreadyInstalled(layout.config_path.clone()));
    }
    fsutil::ensure_owned_dir(&layout.agent_dir, AGENT_DIR_MODE)?;
    if let Some(config_dir) = layout.config_path.parent()
        && config_dir != layout.agent_dir
    {
        fsutil::ensure_owned_dir(config_dir, 0o700)?;
    }
    install_binary(current_exe, &layout.binary_path)?;
    fsutil::write_atomic(&layout.config_path, config.as_bytes(), 0o600)?;
    fsutil::ensure_owned_dir(&layout.state_dir, 0o700)?;
    fsutil::ensure_owned_dir(&layout.log_dir, 0o755)?;
    fsutil::write_atomic(&layout.plist_path, &plist, 0o644)?;
    write_licences(&layout.licences_dir, licences)?;

    if !options.start {
        return Ok(ServiceState::NotStarted);
    }
    if !services.available() {
        return Ok(ServiceState::NoLaunchd);
    }
    services
        .bootstrap(&layout.label, &layout.plist_path)
        .map_err(InstallError::Service)?;
    Ok(ServiceState::Started)
}

/// Copie `source` vers `target` (0755, répertoire 0755 à root : l'assistant de bureau l'exécute
/// sous le compte de l'utilisateur), sauf si c'est déjà lui.
fn install_binary(source: &Path, target: &Path) -> Result<(), InstallError> {
    let error = |message: String| InstallError::Binary(target.to_owned(), message);
    let same = match (std::fs::canonicalize(source), std::fs::canonicalize(target)) {
        (Ok(source), Ok(target)) => source == target,
        _ => false,
    };
    if same {
        return Ok(());
    }
    if let Some(dir) = target.parent() {
        fsutil::ensure_owned_dir(dir, BINARY_DIR_MODE)?;
    }
    let bytes = std::fs::read(source).map_err(|e| error(format!("lecture : {e}")))?;
    fsutil::write_atomic(target, &bytes, 0o755)?;
    Ok(())
}

/// Décharge le démon, supprime son plist, la configuration et le binaire ; avec `purge`, supprime
/// aussi l'identité de l'agent, les paquets en attente, le répertoire de l'agent et les journaux.
pub fn uninstall(
    purge: bool,
    layout: &Layout,
    services: &dyn ServiceManager,
) -> Result<(), InstallError> {
    if services.available() {
        services
            .bootout(&layout.label)
            .map_err(InstallError::Service)?;
    }
    fsutil::remove_all(&layout.plist_path)?;
    fsutil::remove_all(&layout.config_path)?;
    fsutil::remove_all(&layout.binary_path)?;
    fsutil::remove_all(&layout.licences_dir)?;
    if purge {
        fsutil::remove_all(&layout.agent_dir)?;
        fsutil::remove_all(&layout.log_dir)?;
    } else {
        fsutil::remove_all(&layout.package_dir)?;
    }
    Ok(())
}

/// Délai d'une installation locale (diagnostic).
const LOCAL_PACKAGE_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// Installe un paquet local : copie dans le cache, vérification de la taille et de l'empreinte
/// données, puis le même installeur qu'un ordre du serveur.
pub fn install_local_package(file: &Path, sha256: &str) -> Result<InstallOutcome, InstallError> {
    if file.extension().and_then(|ext| ext.to_str()) != Some(EXTENSION) {
        return Err(InstallError::Package("extension .pkg attendue".into()));
    }
    let expected = parse_sha256(sha256).ok_or_else(|| {
        InstallError::Package("SHA-256 attendu : 64 caractères hexadécimaux".into())
    })?;
    let mut source = std::fs::File::open(file)
        .map_err(|error| InstallError::Package(format!("{} : {error}", file.display())))?;
    let size = source
        .metadata()
        .map_err(|error| InstallError::Package(format!("{} : {error}", file.display())))?
        .len();
    let name = format!("local-{}.{EXTENSION}", std::process::id());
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
        &Installer::default(),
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

    /// Fichiers de licence de test (contenu court, noms réels).
    fn licences() -> Vec<LicenceFile> {
        [
            "LICENSE",
            "NOTICE",
            "COPYRIGHT",
            "SOURCE.txt",
            "THIRD-PARTY-NOTICES.txt",
        ]
        .into_iter()
        .map(|name| (name, format!("contenu de {name}\n")))
        .collect()
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn l_assistant_de_bureau_se_lance_sans_option() {
        assert_eq!(
            parse_args(args(&["desktop-helper"])),
            Ok(Command::DesktopHelper)
        );
        assert!(parse_args(args(&["desktop-helper", "--purge"])).is_err());
        assert_eq!(
            parse_args(args(&["menubar-helper"])),
            Ok(Command::MenubarHelper)
        );
        assert!(parse_args(args(&["menubar-helper", "--config", "/x"])).is_err());
        assert!(parse_args(args(&["desktop-helper", "--config", "/x"])).is_err());
    }

    #[test]
    fn la_sous_commande_licences_se_lance_sans_option_et_figure_dans_l_aide() {
        assert_eq!(parse_args(args(&["licences"])), Ok(Command::Licences));
        assert!(USAGE.contains("rmm-agent licences"));
        assert_eq!(parse_args(args(&["licences", "--help"])), Ok(Command::Help));
    }

    #[test]
    fn l_installation_lit_ses_options() {
        let command = parse_args(args(&[
            "install",
            "--server-url",
            "wss://rmm.example.com:8443/agent",
            "--pin",
            PIN,
            "--enrollment-token-file=/var/root/jeton.txt",
        ]))
        .expect("commande");
        assert_eq!(
            command,
            Command::Install(InstallOptions {
                server_url: "wss://rmm.example.com:8443/agent".into(),
                pin: PIN.into(),
                token_source: Some(TokenSource::File(PathBuf::from("/var/root/jeton.txt"))),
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
    fn les_options_manquantes_ou_deplacees_sont_signalees() {
        assert!(parse_args(args(&[])).is_err());
        assert!(parse_args(args(&["install", "--pin", PIN])).is_err());
        assert!(parse_args(args(&["run", "--pin", PIN])).is_err());
        assert!(parse_args(args(&["licences", "--purge"])).is_err());
        assert!(parse_args(args(&["licences", "--pin", PIN])).is_err());
        assert!(parse_args(args(&["run", "--purge"])).is_err());
        assert!(parse_args(args(&["inventory", "--config", "/x"])).is_err());
        assert!(parse_args(args(&["uninstall", "--no-start"])).is_err());
        assert!(parse_args(args(&["install-package", "--file", "/x.pkg"])).is_err());
        assert!(parse_args(args(&["service"])).is_err());
        assert_eq!(
            parse_args(args(&["run", "--config=/tmp/b.toml"])),
            Ok(Command::Run {
                config: Some(PathBuf::from("/tmp/b.toml"))
            })
        );
        assert_eq!(
            parse_args(args(&["uninstall", "--purge"])),
            Ok(Command::Uninstall { purge: true })
        );
        assert_eq!(parse_args(args(&["inventory"])), Ok(Command::Inventory));
        assert_eq!(
            parse_args(args(&[
                "install-package",
                "--file",
                "/a.pkg",
                "--sha256",
                "ab"
            ])),
            Ok(Command::InstallPackage {
                file: PathBuf::from("/a.pkg"),
                sha256: "ab".into()
            })
        );
        assert_eq!(parse_args(args(&["--help"])), Ok(Command::Help));
    }

    #[test]
    fn le_jeton_est_lu_sans_ses_blancs_et_borne() {
        let token = read_token("  abc.DEF-123\r\n".as_bytes()).expect("jeton");
        assert_eq!(token.as_str(), "abc.DEF-123");
        assert_eq!(
            read_token("\n\n".as_bytes()),
            Err(ReadTokenError::Config(ConfigError::EmptyToken))
        );
        assert_eq!(
            read_token("ab\ncd".as_bytes()),
            Err(ReadTokenError::Config(ConfigError::InvalidToken))
        );
        assert_eq!(
            read_token("a".repeat(5000).as_bytes()),
            Err(ReadTokenError::Config(ConfigError::InvalidToken))
        );
    }

    #[test]
    fn la_configuration_ecrite_est_du_toml_valide_et_echappe() {
        let token = "jeton\"avec\\caractères";
        let text = render_agent_config(
            "wss://rmm.example.com/agent",
            PIN,
            Some(token),
            Path::new(STATE_DIR),
        )
        .expect("toml");
        let document: toml_edit::DocumentMut = text.parse().expect("relecture");
        assert_eq!(document["enrollment_token"].as_str(), Some(token));
        assert_eq!(
            document["state_dir"].as_str(),
            Some("/Library/Application Support/rmm-agent/state")
        );
        assert_eq!(
            document["server_certificate_sha256"].as_str(),
            Some(PIN.to_ascii_lowercase().as_str())
        );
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

    /// launchd simulé : enregistre les appels.
    #[derive(Default)]
    struct FakeLaunchd {
        available: bool,
        calls: RefCell<Vec<String>>,
    }

    impl ServiceManager for FakeLaunchd {
        fn available(&self) -> bool {
            self.available
        }
        fn bootstrap(&self, label: &str, plist: &Path) -> Result<(), String> {
            assert!(plist.exists(), "le plist est écrit avant le chargement");
            self.calls.borrow_mut().push(format!("bootstrap {label}"));
            Ok(())
        }
        fn bootout(&self, label: &str) -> Result<(), String> {
            self.calls.borrow_mut().push(format!("bootout {label}"));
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

    fn set_mode(path: &Path, mode: u32) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("droits");
    }

    /// Emplacements du poste, sous un répertoire de test.
    fn layout(root: &Path) -> Layout {
        let agent_dir = root.join("Library/Application Support/rmm-agent");
        Layout {
            config_path: agent_dir.join("agent.toml"),
            state_dir: agent_dir.join("state"),
            licences_dir: agent_dir.join("licences"),
            package_dir: agent_dir.join("packages"),
            binary_path: agent_dir.join("bin/rmm-agent"),
            plist_path: root.join("Library/LaunchDaemons/fr.aidalinfo.rmm-agent.plist"),
            log_dir: root.join("Library/Logs/rmm-agent"),
            label: LAUNCHD_LABEL.to_owned(),
            agent_dir,
        }
    }

    fn options(token_file: PathBuf) -> InstallOptions {
        InstallOptions {
            server_url: "wss://rmm.example.com/agent".into(),
            pin: PIN.into(),
            token_source: Some(TokenSource::File(token_file)),
            start: true,
        }
    }

    #[test]
    fn l_installation_copie_le_binaire_ecrit_une_configuration_privee_puis_charge_le_demon() {
        let dir = tempfile::tempdir().expect("répertoire");
        let layout = layout(dir.path());
        std::fs::create_dir_all(layout.plist_path.parent().expect("parent")).expect("dossier");
        let token_file = dir.path().join("jeton");
        std::fs::write(&token_file, "jeton-secret-42\n").expect("jeton");
        let exe = dir.path().join("Téléchargements/rmm-agent");
        std::fs::create_dir_all(exe.parent().expect("parent")).expect("dossier");
        std::fs::write(&exe, b"\xcf\xfa\xed\xfe binaire").expect("binaire");
        let launchd = FakeLaunchd {
            available: true,
            ..FakeLaunchd::default()
        };

        let state = install(&options(token_file), &layout, &exe, &launchd, &licences())
            .expect("installation");
        assert_eq!(state, ServiceState::Started);
        assert_eq!(
            *launchd.calls.borrow(),
            ["bootstrap fr.aidalinfo.rmm-agent"]
        );
        // Répertoire traversable (pas listable), `bin/` et binaire exécutables par l'utilisateur
        // de la console (assistant de bureau) ; configuration et identité fermées.
        assert_eq!(mode(&layout.agent_dir), 0o711);
        assert_eq!(mode(layout.binary_path.parent().expect("bin")), 0o755);
        assert_eq!(mode(&layout.config_path), 0o600);
        assert_eq!(mode(&layout.state_dir), 0o700);
        assert_eq!(mode(&layout.binary_path), 0o755);
        assert!(
            layout
                .repair_helper_access()
                .expect("réparation")
                .is_empty(),
            "une installation neuve n'a rien à réparer"
        );
        assert_eq!(mode(&layout.plist_path), 0o644);
        assert_eq!(mode(&layout.licences_dir), 0o755);
        for (name, content) in licences() {
            let path = layout.licences_dir.join(name);
            assert_eq!(std::fs::read_to_string(&path).expect("licence"), content);
            assert_eq!(mode(&path), 0o644);
        }
        assert_eq!(
            std::fs::read(&layout.binary_path).expect("binaire"),
            b"\xcf\xfa\xed\xfe binaire"
        );
        let text = std::fs::read_to_string(&layout.config_path).expect("lecture");
        assert!(text.contains("jeton-secret-42"));
        let plist = plist::Value::from_file(&layout.plist_path).expect("plist");
        let program = plist
            .as_dictionary()
            .and_then(|daemon| daemon.get("ProgramArguments"))
            .and_then(plist::Value::as_array)
            .and_then(|arguments| arguments.first())
            .and_then(plist::Value::as_string)
            .map(PathBuf::from);
        assert_eq!(program.as_ref(), Some(&layout.binary_path));
        assert!(
            !std::fs::read_to_string(&layout.plist_path)
                .expect("plist")
                .contains("jeton-secret-42"),
            "le jeton n'apparaît jamais dans le plist"
        );

        // Une seconde installation est refusée, sans toucher au fichier.
        assert!(matches!(
            install(
                &options(dir.path().join("jeton")),
                &layout,
                &exe,
                &launchd,
                &licences()
            ),
            Err(InstallError::AlreadyInstalled(_))
        ));

        // Désinstallation simple : démon, plist, configuration et binaire partent, l'identité reste.
        std::fs::write(layout.state_dir.join("agent.key"), [7u8; 32]).expect("clé");
        uninstall(false, &layout, &launchd).expect("désinstallation");
        assert_eq!(
            *launchd.calls.borrow(),
            [
                "bootstrap fr.aidalinfo.rmm-agent",
                "bootout fr.aidalinfo.rmm-agent"
            ]
        );
        assert!(!layout.config_path.exists());
        assert!(!layout.plist_path.exists());
        assert!(!layout.binary_path.exists());
        assert!(
            !layout.licences_dir.exists(),
            "le dossier des licences part avec le binaire"
        );
        assert!(layout.state_dir.join("agent.key").exists());

        // Purge : plus rien.
        uninstall(true, &layout, &launchd).expect("purge");
        assert!(!layout.agent_dir.exists());
        assert!(!layout.log_dir.exists());
    }

    #[test]
    fn sans_launchd_ou_avec_no_start_le_demon_n_est_pas_charge() {
        let dir = tempfile::tempdir().expect("répertoire");
        let token_file = dir.path().join("jeton");
        std::fs::write(&token_file, "j").expect("jeton");
        let exe = dir.path().join("rmm-agent");
        std::fs::write(&exe, b"x").expect("binaire");
        let mut options = options(token_file);

        let first = layout(&dir.path().join("a"));
        std::fs::create_dir_all(first.plist_path.parent().expect("parent")).expect("dossier");
        let no_launchd = FakeLaunchd::default();
        assert_eq!(
            install(&options, &first, &exe, &no_launchd, &licences()).expect("installation"),
            ServiceState::NoLaunchd
        );

        options.start = false;
        let second = layout(&dir.path().join("b"));
        std::fs::create_dir_all(second.plist_path.parent().expect("parent")).expect("dossier");
        let launchd = FakeLaunchd {
            available: true,
            ..FakeLaunchd::default()
        };
        assert_eq!(
            install(&options, &second, &exe, &launchd, &licences()).expect("installation"),
            ServiceState::NotStarted
        );
        assert!(second.plist_path.exists());
        assert!(launchd.calls.borrow().is_empty());
        assert!(no_launchd.calls.borrow().is_empty());
    }

    #[test]
    fn un_repertoire_de_l_agent_preexistant_ferme_est_accepte_et_ouvert_a_la_traversee() {
        let dir = tempfile::tempdir().expect("répertoire");
        let layout = layout(dir.path());
        std::fs::create_dir_all(layout.plist_path.parent().expect("parent")).expect("dossier");
        let bin_dir = layout.binary_path.parent().expect("bin");
        std::fs::create_dir_all(bin_dir).expect("bin");
        for path in [layout.agent_dir.as_path(), bin_dir] {
            set_mode(path, 0o700);
        }
        let token_file = dir.path().join("jeton");
        std::fs::write(&token_file, "j").expect("jeton");
        let exe = dir.path().join("rmm-agent");
        std::fs::write(&exe, b"x").expect("binaire");
        let state = install(
            &options(token_file),
            &layout,
            &exe,
            &FakeLaunchd::default(),
            &licences(),
        )
        .expect("installation");
        assert_eq!(state, ServiceState::NoLaunchd);
        assert_eq!(mode(&layout.agent_dir), 0o711);
        assert_eq!(mode(bin_dir), 0o755);
        assert_eq!(mode(&layout.config_path), 0o600);
    }

    #[test]
    fn un_poste_installe_en_0700_est_repare_sans_rien_ouvrir_d_autre() {
        let dir = tempfile::tempdir().expect("répertoire");
        let layout = layout(dir.path());
        let bin_dir = layout.binary_path.parent().expect("bin").to_path_buf();
        // Arborescence d'un agent 0.1.3 : tout fermé.
        std::fs::create_dir_all(&bin_dir).expect("bin");
        std::fs::create_dir_all(&layout.state_dir).expect("state");
        std::fs::create_dir_all(&layout.package_dir).expect("paquets");
        std::fs::write(&layout.binary_path, b"x").expect("binaire");
        std::fs::write(&layout.config_path, b"server_url = 1").expect("config");
        set_mode(&layout.binary_path, 0o755);
        set_mode(&layout.config_path, 0o600);
        for path in [
            &layout.agent_dir,
            &bin_dir,
            &layout.state_dir,
            &layout.package_dir,
        ] {
            set_mode(path, 0o700);
        }

        let widened = layout.repair_helper_access().expect("réparation");
        let changed: Vec<_> = widened
            .iter()
            .map(|change| (change.path.clone(), change.before, change.after))
            .collect();
        assert_eq!(
            changed,
            [
                (layout.agent_dir.clone(), 0o700, 0o711),
                (bin_dir.clone(), 0o700, 0o755),
            ]
        );
        assert_eq!(mode(&layout.agent_dir), 0o711);
        assert_eq!(mode(&bin_dir), 0o755);
        assert_eq!(mode(&layout.binary_path), 0o755);
        // Jamais l'inverse : configuration, identité et paquets restent fermés.
        assert_eq!(mode(&layout.config_path), 0o600);
        assert_eq!(mode(&layout.state_dir), 0o700);
        assert_eq!(mode(&layout.package_dir), 0o700);
        // Une seule fois : le démarrage suivant n'a rien à corriger.
        assert!(layout.repair_helper_access().expect("seconde").is_empty());

        // Un binaire 0700 est rendu exécutable ; des droits plus larges ne sont pas retirés.
        set_mode(&layout.binary_path, 0o700);
        set_mode(&layout.agent_dir, 0o755);
        let widened = layout.repair_helper_access().expect("binaire");
        assert_eq!(widened.len(), 1);
        assert_eq!(mode(&layout.binary_path), 0o755);
        assert_eq!(mode(&layout.agent_dir), 0o755);
    }

    #[test]
    fn la_reparation_ignore_un_poste_sans_agent_et_refuse_un_lien() {
        let dir = tempfile::tempdir().expect("répertoire");
        let layout = layout(dir.path());
        assert!(layout.repair_helper_access().expect("absent").is_empty());
        let elsewhere = dir.path().join("ailleurs");
        std::fs::create_dir_all(&elsewhere).expect("cible");
        std::fs::set_permissions(&elsewhere, std::fs::Permissions::from_mode(0o700))
            .expect("droits");
        std::fs::create_dir_all(layout.agent_dir.parent().expect("parent")).expect("dossier");
        std::os::unix::fs::symlink(&elsewhere, &layout.agent_dir).expect("lien");
        assert!(matches!(
            layout.repair_helper_access(),
            Err(FsError::NotADirectory(_))
        ));
        assert_eq!(
            mode(&elsewhere),
            0o700,
            "rien n'est modifié à travers le lien"
        );
    }

    #[test]
    fn le_binaire_deja_en_place_n_est_pas_recopie() {
        let dir = tempfile::tempdir().expect("répertoire");
        let target = dir.path().join("bin/rmm-agent");
        std::fs::create_dir_all(target.parent().expect("parent")).expect("dossier");
        std::fs::write(&target, b"en place").expect("binaire");
        install_binary(&target, &target).expect("même fichier");
        assert_eq!(std::fs::read(&target).expect("lecture"), b"en place");
    }

    #[test]
    fn un_repertoire_de_l_agent_remplace_par_un_lien_est_refuse() {
        let dir = tempfile::tempdir().expect("répertoire");
        let layout = layout(dir.path());
        let elsewhere = dir.path().join("ailleurs");
        std::fs::create_dir_all(&elsewhere).expect("cible");
        std::fs::create_dir_all(layout.agent_dir.parent().expect("parent")).expect("dossier");
        std::os::unix::fs::symlink(&elsewhere, &layout.agent_dir).expect("lien");
        let token_file = dir.path().join("jeton");
        std::fs::write(&token_file, "j").expect("jeton");
        let exe = dir.path().join("rmm-agent");
        std::fs::write(&exe, b"x").expect("binaire");
        assert!(matches!(
            install(
                &options(token_file),
                &layout,
                &exe,
                &FakeLaunchd::default(),
                &licences()
            ),
            Err(InstallError::Fs(FsError::NotADirectory(_)))
        ));
        assert_eq!(
            std::fs::read_dir(&elsewhere).expect("liste").count(),
            0,
            "rien n'est écrit à travers le lien"
        );
    }

    #[test]
    fn une_configuration_invalide_n_ecrit_rien() {
        let dir = tempfile::tempdir().expect("répertoire");
        let token_file = dir.path().join("jeton");
        std::fs::write(&token_file, "j").expect("jeton");
        let layout = layout(dir.path());
        let mut options = options(token_file);
        options.server_url = "ws://rmm/agent".into();
        assert!(matches!(
            install(
                &options,
                &layout,
                Path::new("/bin/sh"),
                &FakeLaunchd::default(),
                &licences()
            ),
            Err(InstallError::Config(ConfigError::InsecureUrl))
        ));
        assert!(!dir.path().join("Library").exists());
    }

    #[test]
    fn une_empreinte_ou_une_extension_de_paquet_illisible_est_refusee() {
        assert_eq!(parse_sha256(&"ab".repeat(32)), Some([0xab; 32]));
        assert_eq!(parse_sha256("abcd"), None);
        assert!(matches!(
            install_local_package(Path::new("/tmp/x.dmg"), "ab"),
            Err(InstallError::Package(_))
        ));
        assert!(matches!(
            install_local_package(Path::new("/tmp/x.pkg"), "ab"),
            Err(InstallError::Package(_))
        ));
    }
}
