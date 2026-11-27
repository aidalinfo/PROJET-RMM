//! Installation et désinstallation sur le poste (Windows). À lancer depuis une invite
//! d'administrateur.

use std::io;
use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use windows::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
use windows::core::{HSTRING, PCWSTR};

use super::{
    ConfigError, InstallOptions, ReadTokenError, TokenSource, Uninstalled, identity_kept,
    read_token, removal_deferrable, render_agent_config, require_token,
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
    let kept = identity_kept(Path::new(DATA_DIR), crate::keystore::AGENT_KEY_FILE);
    let token = match require_token(options.token_source.as_ref(), kept)? {
        Some(TokenSource::File(path)) => {
            let file =
                std::fs::File::open(path).map_err(io_error("lecture du fichier de jeton", path))?;
            Some(read_token(file)?)
        }
        Some(TokenSource::Stdin) => Some(read_token(io::stdin().lock())?),
        None => None,
    };
    let config = Zeroizing::new(render_agent_config(
        &options.server_url,
        &options.pin,
        token.as_ref().map(|token| token.as_str()),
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

/// Arrête et supprime le service, la configuration et les binaires installés (mises à jour
/// comprises), puis le répertoire d'installation ; avec `purge`, supprime aussi l'identité de
/// l'agent et la clé du serveur (`C:\ProgramData\rmm` entier). Un binaire en cours d'exécution est
/// supprimé au prochain redémarrage, son répertoire aussi ([`Uninstalled::at_reboot`]).
pub fn uninstall(purge: bool) -> Result<Uninstalled, InstallError> {
    let service_removed = service::uninstall()?;
    let data_dir = Path::new(DATA_DIR);
    if purge {
        match std::fs::remove_dir_all(data_dir) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_error("suppression des données", data_dir)(error)),
        }
    } else {
        let config = data_dir.join(CONFIG_FILE);
        match std::fs::remove_file(&config) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_error("suppression de la configuration", &config)(error)),
        }
    }
    let install_dir = Path::new(INSTALL_DIR);
    let mut at_reboot = remove_binaries(install_dir)?;
    match std::fs::remove_dir(install_dir) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        // Il reste un binaire en cours d'exécution : le répertoire suit au redémarrage, après lui
        // (les suppressions programmées s'appliquent dans l'ordre d'inscription).
        Err(_) if !at_reboot.is_empty() => {
            delete_at_reboot(install_dir)?;
            at_reboot.push(install_dir.to_owned());
        }
        Err(error) => {
            tracing::warn!(%error, "répertoire d'installation non supprimé (non vide ?)");
        }
    }
    Ok(Uninstalled {
        service_removed,
        at_reboot,
    })
}

/// Supprime les binaires de l'agent du répertoire d'installation : `rmm-agent.exe` et ceux des
/// mises à jour (`rmm-agent-<version>.exe`). Rend ceux qui, en cours d'exécution, ne seront
/// supprimés qu'au prochain redémarrage.
fn remove_binaries(install_dir: &Path) -> Result<Vec<PathBuf>, InstallError> {
    let entries = match std::fs::read_dir(install_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(io_error(
                "lecture du répertoire d'installation",
                install_dir,
            )(error));
        }
    };
    let mut at_reboot = Vec::new();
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
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            // Le binaire qui exécute cette commande (ou un assistant encore actif) : Windows refuse
            // de supprimer l'image d'un processus vivant.
            Err(error) if removal_deferrable(&error) => {
                delete_at_reboot(&path)?;
                tracing::info!(
                    path = %path.display(),
                    "binaire en cours d'exécution : supprimé au prochain redémarrage"
                );
                at_reboot.push(path);
            }
            Err(error) => return Err(io_error("suppression du binaire", &path)(error)),
        }
    }
    Ok(at_reboot)
}

/// Programme la suppression de `path` (fichier, ou répertoire vide à ce moment-là) au prochain
/// redémarrage : `MoveFileExW(path, NULL, MOVEFILE_DELAY_UNTIL_REBOOT)`, réservé aux
/// administrateurs (valeur `PendingFileRenameOperations` du gestionnaire de session).
fn delete_at_reboot(path: &Path) -> Result<(), InstallError> {
    // SAFETY : chaîne HSTRING vivante pendant l'appel ; destination nulle = suppression.
    unsafe {
        MoveFileExW(
            &HSTRING::from(path),
            PCWSTR::null(),
            MOVEFILE_DELAY_UNTIL_REBOOT,
        )
    }
    .map_err(|error| InstallError::Io {
        what: "suppression programmée au redémarrage",
        path: path.to_owned(),
        source: io::Error::from_raw_os_error(error.code().0 & 0xffff),
    })
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}
