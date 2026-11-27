//! Installation et désinstallation sur le poste (Windows). À lancer depuis une invite
//! d'administrateur.

use std::io;
use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use super::{
    ConfigError, InstallOptions, ReadTokenError, TokenSource, read_token, render_agent_config,
};
use crate::service::{self, ServiceError};
use crate::{DATA_DIR, EXECUTABLE_NAME, INSTALL_DIR, SystemError, acl};

/// Nom du fichier de configuration dans `C:\ProgramData\rmm`.
pub const CONFIG_FILE: &str = "agent.toml";

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Token(#[from] ReadTokenError),
    #[error("{what} ({path}) : {source}")]
    Io {
        what: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    #[error(transparent)]
    System(#[from] SystemError),
    #[error(transparent)]
    Service(#[from] ServiceError),
}

fn io_error(what: &'static str, path: &Path) -> impl FnOnce(io::Error) -> InstallError {
    let path = path.to_owned();
    move |source| InstallError::Io { what, path, source }
}

/// Installe l'agent et démarre le service ; rend le chemin du binaire installé.
pub fn install(options: &InstallOptions) -> Result<PathBuf, InstallError> {
    let token = match &options.token_source {
        TokenSource::File(path) => {
            let file =
                std::fs::File::open(path).map_err(io_error("lecture du fichier de jeton", path))?;
            read_token(file)?
        }
        TokenSource::Stdin => read_token(io::stdin().lock())?,
    };
    let config = Zeroizing::new(render_agent_config(
        &options.server_url,
        &options.pin,
        &token,
    )?);
    if service::is_installed()? {
        return Err(ServiceError::AlreadyInstalled.into());
    }

    // Un `C:\ProgramData\rmm` préexistant n'est accepté que s'il appartient à SYSTEM ou aux
    // administrateurs, n'est pas un point d'analyse, et que tout son contenu suit la même règle
    // (réinstallation après `uninstall` sans `--purge`) ; sinon l'installation est refusée avec la
    // marche à suivre, sans rien écrire dedans.
    let data_dir = Path::new(DATA_DIR);
    acl::ensure_private_dir(data_dir)?;
    acl::check_private_tree(data_dir)?;
    let config_path = data_dir.join(CONFIG_FILE);
    crate::keystore::write_atomic(&config_path, config.as_bytes())
        .map_err(io_error("écriture de la configuration", &config_path))?;

    let install_dir = Path::new(INSTALL_DIR);
    std::fs::create_dir_all(install_dir).map_err(io_error(
        "création du répertoire d'installation",
        install_dir,
    ))?;
    let installed = install_dir.join(EXECUTABLE_NAME);
    let current =
        std::env::current_exe().map_err(io_error("chemin du binaire courant", Path::new(".")))?;
    if !same_file(&current, &installed) {
        std::fs::copy(&current, &installed).map_err(io_error("copie du binaire", &installed))?;
    }

    service::install(&installed)?;
    service::start()?;
    Ok(installed)
}

/// Arrête et supprime le service ; avec `purge`, supprime aussi la configuration et l'identité de
/// l'agent (`C:\ProgramData\rmm`) et les binaires installés (mises à jour comprises). Rend `false`
/// si le service n'existait pas.
pub fn uninstall(purge: bool) -> Result<bool, InstallError> {
    let removed = service::uninstall()?;
    if purge {
        let data_dir = Path::new(DATA_DIR);
        match std::fs::remove_dir_all(data_dir) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_error("suppression des données", data_dir)(error)),
        }
        remove_binaries(Path::new(INSTALL_DIR))?;
        if let Err(error) = std::fs::remove_dir(INSTALL_DIR)
            && error.kind() != io::ErrorKind::NotFound
        {
            tracing::warn!(%error, "répertoire d'installation non supprimé (non vide ?)");
        }
    }
    Ok(removed)
}

/// Supprime les binaires de l'agent du répertoire d'installation : `rmm-agent.exe` et ceux des
/// mises à jour (`rmm-agent-<version>.exe`), sauf celui qui exécute cette commande.
fn remove_binaries(install_dir: &Path) -> Result<(), InstallError> {
    let entries = match std::fs::read_dir(install_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(io_error(
                "lecture du répertoire d'installation",
                install_dir,
            )(error));
        }
    };
    let current = std::env::current_exe().ok();
    for entry in entries {
        let entry = entry.map_err(io_error(
            "lecture du répertoire d'installation",
            install_dir,
        ))?;
        let path = entry.path();
        if !entry
            .file_name()
            .to_str()
            .is_some_and(crate::update::is_agent_binary)
        {
            continue;
        }
        if current
            .as_deref()
            .is_some_and(|current| same_file(current, &path))
        {
            tracing::warn!(
                path = %path.display(),
                "binaire en cours d'exécution : à supprimer à la main après cette commande"
            );
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_error("suppression du binaire", &path)(error)),
        }
    }
    Ok(())
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}
