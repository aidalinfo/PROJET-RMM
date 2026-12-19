//! Ligne de commande de `rmm-agent.exe` et installation sur le poste.
//!
//! ```text
//! rmm-agent.exe install --server-url wss://rmm.example.com:8443/agent --pin <sha256> \
//!                       --enrollment-token-file <fichier | ->
//! rmm-agent.exe uninstall [--purge]
//! rmm-agent.exe run [--config <chemin>]
//! rmm-agent.exe licences           (licence, notices et code source correspondant, sans droits)
//! rmm-agent.exe service            (lancé par le gestionnaire de services, jamais à la main)
//! rmm-agent.exe recover            (gardien du retour arrière, lancé par le gestionnaire de
//!                                   services après une mise à jour, jamais à la main)
//! ```
//!
//! **Le jeton d'enrôlement n'est jamais un argument** (S11) : il se lit dans un fichier, ou sur
//! l'entrée standard avec `-`. Une option qui le passerait en clair est refusée avec un message
//! explicite.
//!
//! L'installeur écrit `C:\ProgramData\rmm\agent.toml` (répertoire réservé à `SYSTEM` et aux
//! administrateurs), copie le binaire dans `C:\Program Files\rmm\`, enregistre le service et le
//! démarre. Ce module décrit tout ce qui se calcule sans le système ; `native` exécute.
//!
//! `install` écrit aussi la licence, les notices et la déclaration du code source correspondant
//! dans `<dossier d'installation>\licences\` ([`licences_dir`], [`write_licences`], issue #257) ;
//! une écriture impossible fait ÉCHOUER l'installation (une licence absente est un défaut de
//! conformité). `uninstall` supprime ce dossier avec les binaires.
//!
//! `uninstall` supprime le service, la configuration (`agent.toml`) et les binaires de
//! `C:\Program Files\rmm` (mises à jour comprises), puis le répertoire. Un binaire en cours
//! d'exécution (celui qui lance `uninstall`, ou un assistant de bureau pas encore sorti) ne peut
//! pas être supprimé : il l'est au prochain redémarrage (`MOVEFILE_DELAY_UNTIL_REBOOT`), le
//! répertoire aussi. Une installation retire ces suppressions avant de recopier le binaire
//! ([`pending_renames`]) : une réinstallation faite avant le redémarrage n'est pas effacée par
//! lui. L'identité de l'agent (clé chiffrée, clé publique du serveur `server.pub`) et
//! ses journaux restent dans `C:\ProgramData\rmm` pour une réinstallation vers **le même**
//! serveur ; `--purge` les supprime (obligatoire avant de réinstaller vers un autre serveur : la
//! clé gardée y serait refusée).

#[cfg(windows)]
mod native;
pub mod pending_renames;

use std::io::Read;
use std::path::PathBuf;

use zeroize::Zeroizing;

#[cfg(windows)]
pub use native::{InstallError, install, uninstall};

/// Commande demandée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Point d'entrée du gestionnaire de services.
    Service,
    /// Gardien du retour arrière après une mise à jour (service `rmm-agent-recovery`, lancé par
    /// le gestionnaire de services). Aucune option : tout se lit dans le journal de mise à jour.
    Recover,
    /// Exécution au premier plan (diagnostic).
    Run {
        config: Option<PathBuf>,
    },
    Install(InstallOptions),
    Uninstall {
        purge: bool,
    },
    /// Processus assistant du bureau distant, lancé par le service dans la session de la console
    /// (jamais à la main) ; `pipe` : base du nom de ses tubes.
    DesktopHelper {
        pipe: String,
    },
    /// Icône des sessions de techniciens, lancée par le service dans la session de l'utilisateur
    /// et sous son compte (jamais à la main) : états sur l'entrée standard, demandes sur la sortie.
    TrayHelper,
    /// Affiche la licence, les notices et le code source correspondant embarqués (issue #257).
    Licences,
    Help,
}

/// Options d'installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallOptions {
    pub server_url: String,
    pub pin: String,
    /// Jeton d'enrôlement : absent pour une réinstallation qui garde l'identité de l'agent.
    pub token_source: Option<TokenSource>,
}

/// Provenance du jeton d'enrôlement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenSource {
    File(PathBuf),
    Stdin,
}

/// Aide affichée par `help` et sur erreur.
pub const USAGE: &str = "usage :
  rmm-agent install --server-url <wss://…> --pin <empreinte SHA-256> [--enrollment-token-file <fichier|->]
  rmm-agent uninstall [--purge]
  rmm-agent run [--config <chemin>]
  rmm-agent licences       (licence AGPL-3.0-only, notices et code source correspondant ; sans droits)
  rmm-agent service        (réservé au gestionnaire de services)
  rmm-agent recover        (réservé au gestionnaire de services : retour arrière après une mise à jour)
  rmm-agent desktop-helper --pipe <tube>   (réservé au service : bureau distant)
  rmm-agent tray-helper    (réservé au service : icône des sessions dans la session de l'utilisateur)

Le jeton d'enrôlement se lit dans un fichier ou sur l'entrée standard (-), jamais en argument.
Il est obligatoire, sauf pour réinstaller un agent dont l'identité a été gardée (uninstall sans --purge).";

/// Erreur de ligne de commande, affichée telle quelle avec l'aide.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct UsageError(pub String);

fn usage(message: impl Into<String>) -> UsageError {
    UsageError(message.into())
}

/// Options qui passeraient le jeton en clair : refusées (S11).
const FORBIDDEN_TOKEN_OPTIONS: &[&str] = &["--enrollment-token", "--token", "-t"];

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
            "--purge" if inline.is_none() => options.purge = true,
            "--pipe" => options.pipe = Some(value()?),
            "-h" | "--help" => return Ok(Command::Help),
            other => return Err(usage(format!("argument inconnu : {other}"))),
        }
    }
    options.into_command(&command)
}

#[derive(Default)]
struct Options {
    server_url: Option<String>,
    pin: Option<String>,
    token_file: Option<String>,
    config: Option<PathBuf>,
    purge: bool,
    pipe: Option<String>,
}

impl Options {
    fn into_command(self, command: &str) -> Result<Command, UsageError> {
        let unexpected = |what: &str| usage(format!("{what} : sans objet pour « {command} »"));
        match command {
            "help" | "-h" | "--help" => Ok(Command::Help),
            "desktop-helper" => {
                let only_pipe = self.server_url.is_none()
                    && self.pin.is_none()
                    && self.token_file.is_none()
                    && self.config.is_none()
                    && !self.purge;
                match self.pipe {
                    Some(pipe) if only_pipe && crate::desktop::pipe::valid_pipe_name(&pipe) => {
                        Ok(Command::DesktopHelper { pipe })
                    }
                    Some(_) if only_pipe => Err(usage("nom de tube refusé")),
                    None if only_pipe => Err(usage("--pipe est obligatoire")),
                    _ => Err(unexpected("option")),
                }
            }
            _ if self.pipe.is_some() => Err(unexpected("--pipe")),
            "licences" => {
                if self.server_url.is_some()
                    || self.pin.is_some()
                    || self.token_file.is_some()
                    || self.config.is_some()
                    || self.purge
                {
                    return Err(unexpected("option"));
                }
                Ok(Command::Licences)
            }
            "tray-helper" => {
                if self.server_url.is_some()
                    || self.pin.is_some()
                    || self.token_file.is_some()
                    || self.config.is_some()
                    || self.purge
                {
                    return Err(unexpected("option"));
                }
                Ok(Command::TrayHelper)
            }
            "service" | "run" | "uninstall" | "recover" => {
                if self.server_url.is_some() || self.pin.is_some() || self.token_file.is_some() {
                    return Err(unexpected("options d'installation"));
                }
                match command {
                    "service" if self.config.is_none() && !self.purge => Ok(Command::Service),
                    "recover" if self.config.is_none() && !self.purge => Ok(Command::Recover),
                    "run" if !self.purge => Ok(Command::Run {
                        config: self.config,
                    }),
                    "uninstall" if self.config.is_none() => {
                        Ok(Command::Uninstall { purge: self.purge })
                    }
                    _ => Err(unexpected("option")),
                }
            }
            "install" => {
                if self.config.is_some() || self.purge {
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
                }))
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

/// Vrai si `state_dir` garde une identité complète : clé de l'agent (`agent_key_file`) et clé
/// publique du serveur (`server.pub`), laissées par une désinstallation sans `--purge`.
pub fn identity_kept(state_dir: &std::path::Path, agent_key_file: &str) -> bool {
    state_dir.join(agent_key_file).is_file() && state_dir.join("server.pub").is_file()
}

/// Taille maximale du fichier de jeton.
const MAX_TOKEN_BYTES: u64 = 4096;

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

/// Lecture du jeton impossible.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReadTokenError {
    #[error("lecture du jeton : {0}")]
    Io(String),
    #[error(transparent)]
    Config(ConfigError),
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

/// Contenu de `agent.toml` (format lu par `rmm-agent`, `AgentConfig`). Le jeton y figure jusqu'au
/// premier enrôlement réussi, après quoi l'agent l'efface du fichier.
pub fn render_agent_config(
    server_url: &str,
    pin: &str,
    token: Option<&str>,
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
    Ok(format!(
        "# Écrit par « rmm-agent install ». Le jeton d'enrôlement est effacé de ce fichier par\n\
         # l'agent dès le premier enrôlement réussi.\n{document}"
    ))
}

/// Répertoire d'installation sous `program_files`, le dossier « Program Files » rendu par le
/// système : refusé s'il n'est pas un chemin absolu à lettre de lecteur (`X:\…`), plutôt que
/// d'installer un binaire lancé en `SYSTEM` à un endroit relatif ou inattendu.
pub fn install_dir_in(program_files: &str) -> Option<PathBuf> {
    let bytes = program_files.as_bytes();
    let absolute =
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    let clean = !program_files
        .split('\\')
        .any(|part| part == ".." || part == ".");
    (absolute && clean).then(|| {
        PathBuf::from(format!(
            "{}\\{}",
            program_files.trim_end_matches('\\'),
            crate::INSTALL_DIR_NAME
        ))
    })
}

/// Nom du sous-dossier de la licence et des notices, dans le répertoire d'installation.
pub const LICENCES_DIR_NAME: &str = "licences";

/// Fichier de licence ou de notices à poser sur le poste : `(nom, contenu)`.
pub type LicenceFile = (&'static str, String);

/// Dossier de la licence et des notices : `<install_dir>\licences`, à côté du binaire copié.
pub fn licences_dir(install_dir: &std::path::Path) -> PathBuf {
    install_dir.join(LICENCES_DIR_NAME)
}

/// Écrit (ou réécrit) les fichiers de `files` dans `dir`, créé au besoin ; chaque fichier passe par
/// un voisin temporaire puis un renommage (jamais de fichier à moitié écrit). Les droits viennent de
/// la liste de contrôle d'accès du répertoire d'installation (lecture pour les utilisateurs).
pub fn write_licences(dir: &std::path::Path, files: &[LicenceFile]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for (name, content) in files {
        let path = dir.join(name);
        let temporary = dir.join(format!(".{name}.{}.tmp", std::process::id()));
        let written = std::fs::write(&temporary, content.as_bytes())
            .and_then(|()| std::fs::rename(&temporary, &path));
        if let Err(error) = written {
            if let Err(cleanup) = std::fs::remove_file(&temporary)
                && cleanup.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(path = %temporary.display(), error = %cleanup, "fichier temporaire non supprimé");
            }
            return Err(error);
        }
    }
    Ok(())
}

/// Bilan d'une désinstallation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Uninstalled {
    /// Répertoire d'installation traité.
    pub install_dir: PathBuf,
    /// Le service existait et a été supprimé.
    pub service_removed: bool,
    /// Fichiers et répertoire dont la suppression est programmée au prochain redémarrage.
    pub at_reboot: Vec<PathBuf>,
}

impl Uninstalled {
    /// Lignes affichées à l'administrateur après la désinstallation.
    pub fn report(&self, purge: bool) -> Vec<String> {
        let service = crate::service::SERVICE_NAME;
        let mut lines = vec![if self.service_removed {
            format!("service « {service} » supprimé")
        } else {
            format!("service « {service} » absent")
        }];
        if self.at_reboot.is_empty() {
            lines.push(format!(
                "binaires supprimés ({})",
                self.install_dir.display()
            ));
        } else {
            let paths: Vec<String> = self
                .at_reboot
                .iter()
                .map(|path| path.display().to_string())
                .collect();
            lines.push(format!(
                "en cours d'exécution, supprimés au prochain redémarrage : {}",
                paths.join(", ")
            ));
        }
        lines.push(if purge {
            format!("identité et données supprimées ({})", crate::DATA_DIR)
        } else {
            format!(
                "identité gardée ({}) pour une réinstallation vers le même serveur : \
                 --purge pour la supprimer",
                crate::DATA_DIR
            )
        });
        lines
    }
}

/// Échec de suppression à reporter au redémarrage : fichier en cours d'exécution ou ouvert par un
/// autre processus (codes Win32 `ERROR_ACCESS_DENIED`, `ERROR_SHARING_VIOLATION`).
pub fn removal_deferrable(error: &std::io::Error) -> bool {
    matches!(error.raw_os_error(), Some(5 | 32))
}

#[cfg(test)]
mod tests {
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
        let text = render_agent_config("wss://rmm/agent", PIN, None).expect("toml");
        let document: toml_edit::DocumentMut = text.parse().expect("relecture");
        assert!(document.get("enrollment_token").is_none(), "{text}");
    }

    #[test]
    fn un_binaire_en_cours_d_execution_est_supprime_au_redemarrage() {
        // Windows refuse de supprimer l'image d'un processus vivant (5) ou un fichier ouvert (32).
        assert!(removal_deferrable(&std::io::Error::from_raw_os_error(5)));
        assert!(removal_deferrable(&std::io::Error::from_raw_os_error(32)));
        // Autres échecs : rapportés, pas reportés en silence.
        assert!(!removal_deferrable(&std::io::Error::from_raw_os_error(2)));
        assert!(!removal_deferrable(&std::io::Error::other("x")));
        assert_eq!(Uninstalled::default().at_reboot, Vec::<PathBuf>::new());
    }

    #[test]
    fn le_bilan_de_la_desinstallation_dit_ce_qui_reste() {
        let deferred = Uninstalled {
            install_dir: PathBuf::from(r"C:\Program Files\rmm"),
            service_removed: true,
            at_reboot: vec![
                PathBuf::from(r"C:\Program Files\rmm\rmm-agent.exe"),
                PathBuf::from(r"C:\Program Files\rmm"),
            ],
        };
        let lines = deferred.report(false);
        assert_eq!(lines[0], "service « rmm-agent » supprimé");
        assert!(lines[1].contains("prochain redémarrage"), "{lines:?}");
        assert!(lines[1].contains(r"rmm-agent.exe"), "{lines:?}");
        assert!(lines[2].contains("--purge"), "{lines:?}");
        let purged = Uninstalled::default().report(true);
        assert_eq!(purged[0], "service « rmm-agent » absent");
        assert!(purged[1].starts_with("binaires supprimés"), "{purged:?}");
        assert!(
            purged[2].starts_with("identité et données supprimées"),
            "{purged:?}"
        );
    }

    #[test]
    fn le_repertoire_d_installation_suit_le_program_files_du_systeme() {
        // Windows sur `D:` : le binaire va sur `D:`, pas sur un `C:` de données inscriptible.
        assert_eq!(
            install_dir_in(r"D:\Program Files"),
            Some(PathBuf::from(r"D:\Program Files\rmm"))
        );
        assert_eq!(
            install_dir_in(r"C:\Program Files\"),
            Some(PathBuf::from(r"C:\Program Files\rmm"))
        );
        let without_dir = Uninstalled {
            install_dir: PathBuf::from(r"D:\Program Files\rmm"),
            ..Uninstalled::default()
        };
        assert!(without_dir.report(false)[1].contains(r"D:\Program Files\rmm"));
        for refused in [
            "",
            "Program Files",
            r"\Program Files",
            r"\\serveur\partage",
            r"C:Program Files",
            r"C:\Program Files\..\Users\Public",
            r"C:\.\x",
        ] {
            assert_eq!(install_dir_in(refused), None, "{refused:?}");
        }
    }

    const PIN: &str = "AB01AB01AB01AB01AB01AB01AB01AB01AB01AB01AB01AB01AB01AB01AB01AB01";

    fn sample_licences() -> Vec<LicenceFile> {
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

    #[test]
    fn la_sous_commande_licences_se_lance_sans_option_et_figure_dans_l_aide() {
        assert_eq!(
            parse_args(args(&["licences"])).expect("commande"),
            Command::Licences
        );
        assert!(parse_args(args(&["licences", "--purge"])).is_err());
        assert!(parse_args(args(&["licences", "--pin", "x"])).is_err());
        assert!(USAGE.contains("rmm-agent licences"));
    }

    #[test]
    fn la_licence_s_ecrit_a_cote_du_binaire_et_la_reecriture_est_idempotente() {
        let root = tempfile::tempdir().expect("répertoire");
        let install_dir = root.path().join("Program Files").join("rmm");
        let dir = licences_dir(&install_dir);
        assert_eq!(dir, install_dir.join("licences"));
        write_licences(&dir, &sample_licences()).expect("écriture");
        write_licences(&dir, &sample_licences()).expect("réécriture");
        for (name, content) in sample_licences() {
            assert_eq!(
                std::fs::read_to_string(dir.join(name)).expect("lecture"),
                content
            );
        }
        assert_eq!(std::fs::read_dir(&dir).expect("liste").count(), 5);
    }

    #[test]
    fn une_ecriture_de_licence_impossible_est_une_erreur() {
        let root = tempfile::tempdir().expect("répertoire");
        let blocker = root.path().join("licences");
        std::fs::write(&blocker, "x").expect("obstacle");
        assert!(write_licences(&blocker, &sample_licences()).is_err());
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn l_installation_lit_ses_options() {
        let command = parse_args(args(&[
            "install",
            "--server-url",
            "wss://rmm.example.com:8443/agent",
            "--pin",
            PIN,
            "--enrollment-token-file=C:\\jeton.txt",
        ]))
        .expect("commande");
        assert_eq!(
            command,
            Command::Install(InstallOptions {
                server_url: "wss://rmm.example.com:8443/agent".into(),
                pin: PIN.into(),
                token_source: Some(TokenSource::File(PathBuf::from("C:\\jeton.txt"))),
            })
        );
        let command = parse_args(args(&[
            "install",
            "--enrollment-token-file",
            "-",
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
                ..
            })
        ));
    }

    #[test]
    fn l_assistant_du_bureau_distant_n_accepte_que_son_tube() {
        let pipe = r"\\.\pipe\rmm-desktop-0123456789abcdef0123456789abcdef";
        assert_eq!(
            parse_args(args(&["desktop-helper", "--pipe", pipe])).expect("commande"),
            Command::DesktopHelper { pipe: pipe.into() }
        );
        assert!(parse_args(args(&["desktop-helper"])).is_err());
        assert_eq!(
            parse_args(args(&["tray-helper"])).expect("commande"),
            Command::TrayHelper
        );
        assert!(parse_args(args(&["tray-helper", "--purge"])).is_err());
        assert!(parse_args(args(&["tray-helper", "--pipe", pipe])).is_err());
        assert!(parse_args(args(&["desktop-helper", "--pipe", r"\\.\pipe\autre"])).is_err());
        assert!(parse_args(args(&["desktop-helper", "--pipe", pipe, "--purge"])).is_err());
        assert!(parse_args(args(&["run", "--pipe", pipe])).is_err());
    }

    #[test]
    fn le_jeton_en_argument_est_refuse() {
        for forbidden in [
            vec!["install", "--enrollment-token", "secret"],
            vec!["install", "--enrollment-token=secret"],
            vec!["install", "--token", "secret"],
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
        assert!(parse_args(args(&["install", "--server-url"])).is_err());
        assert!(parse_args(args(&["run", "--pin", PIN])).is_err());
        assert!(parse_args(args(&["service", "--purge"])).is_err());
        assert!(parse_args(args(&["installer"])).is_err());
        assert_eq!(parse_args(args(&["service"])), Ok(Command::Service));
        assert_eq!(parse_args(args(&["recover"])), Ok(Command::Recover));
        for extra in [
            vec!["recover", "--purge"],
            vec!["recover", "--config", "D:\\a.toml"],
            vec!["recover", "--server-url", "wss://x"],
            vec!["recover", "--pipe", "p"],
            vec!["recover", "C:\\Windows\\System32\\cmd.exe"],
        ] {
            assert!(parse_args(args(&extra)).is_err(), "{extra:?}");
        }
        assert_eq!(
            parse_args(args(&["run", "--config", "D:\\a.toml"])),
            Ok(Command::Run {
                config: Some(PathBuf::from("D:\\a.toml"))
            })
        );
        assert_eq!(
            parse_args(args(&["uninstall", "--purge"])),
            Ok(Command::Uninstall { purge: true })
        );
        assert_eq!(parse_args(args(&["help"])), Ok(Command::Help));
        assert_eq!(parse_args(args(&["run", "--help"])), Ok(Command::Help));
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
        let long = "a".repeat(5000);
        assert_eq!(
            read_token(long.as_bytes()),
            Err(ReadTokenError::Config(ConfigError::InvalidToken))
        );
    }

    #[test]
    fn l_empreinte_est_normalisee() {
        let with_colons = PIN
            .as_bytes()
            .chunks(2)
            .map(|pair| std::str::from_utf8(pair).expect("ascii"))
            .collect::<Vec<_>>()
            .join(":");
        assert_eq!(normalize_pin(&with_colons), Ok(PIN.to_ascii_lowercase()));
        assert_eq!(normalize_pin("abcd"), Err(ConfigError::InvalidPin));
        assert_eq!(normalize_pin(&"g".repeat(64)), Err(ConfigError::InvalidPin));
    }

    #[test]
    fn la_configuration_ecrite_est_du_toml_valide_et_echappe() {
        let token = "jeton\"avec\\caractères";
        let text =
            render_agent_config("wss://rmm.example.com/agent", PIN, Some(token)).expect("toml");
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
        assert!(text.starts_with("# Écrit par"));
    }

    #[test]
    fn une_configuration_sans_tls_est_refusee() {
        assert_eq!(
            render_agent_config("ws://rmm/agent", PIN, Some("x")),
            Err(ConfigError::InsecureUrl)
        );
        assert_eq!(
            render_agent_config("wss://rmm/agent\nx = 1", PIN, Some("x")),
            Err(ConfigError::InvalidUrl)
        );
        assert_eq!(
            render_agent_config("wss://rmm/agent", PIN, Some("")),
            Err(ConfigError::EmptyToken)
        );
    }
}
