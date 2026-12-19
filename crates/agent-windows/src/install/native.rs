//! Installation et désinstallation sur le poste (Windows). À lancer depuis une invite
//! d'administrateur.

use std::io;
use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_MULTI_SZ, REG_VALUE_TYPE,
    RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
use windows::core::{HSTRING, Owned, PCWSTR};

use super::pending_renames::{self, PENDING_VALUES};
use super::{
    ConfigError, InstallOptions, LicenceFile, ReadTokenError, TokenSource, Uninstalled,
    identity_kept, install_dir_in, licences_dir, read_token, removal_deferrable,
    render_agent_config, require_token, write_licences,
};
use crate::service::{self, ServiceError};
use crate::{DATA_DIR, EXECUTABLE_NAME, SystemError, acl};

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

/// Installe l'agent, pose la licence et les notices (`<dossier d'installation>\licences`, échec =
/// installation refusée) et démarre le service ; rend le chemin du binaire installé.
pub fn install(
    options: &InstallOptions,
    licences: &[LicenceFile],
) -> Result<PathBuf, InstallError> {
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

    // `<Program Files>\rmm` du système (pas un `C:` supposé), créé avec sa liste protégée ou, déjà
    // présent, vérifié (propriétaire, point d'analyse, contenu) avant toute copie (#16).
    let install_dir = &resolve_install_dir()?;
    acl::ensure_install_dir(install_dir)?;
    // Avant la copie, et même si elle est sautée (installation lancée depuis le binaire déjà en
    // place) : une suppression différée laissée par un `uninstall` antérieur effacerait sinon le
    // binaire et le dossier au prochain redémarrage.
    cancel_pending_deletions(install_dir)?;
    let installed = install_dir.join(EXECUTABLE_NAME);
    let current =
        std::env::current_exe().map_err(io_error("chemin du binaire courant", Path::new(".")))?;
    if !same_file(&current, &installed) {
        std::fs::copy(&current, &installed).map_err(io_error("copie du binaire", &installed))?;
    }

    let licences_dir = licences_dir(install_dir);
    write_licences(&licences_dir, licences).map_err(io_error(
        "écriture de la licence et des notices",
        &licences_dir,
    ))?;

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
    let install_dir = &resolve_install_dir()?;
    // Dossier de la licence et des notices : jamais un binaire en cours d'exécution, supprimé d'un coup.
    let licences_dir = licences_dir(install_dir);
    match std::fs::remove_dir_all(&licences_dir) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(io_error(
                "suppression de la licence et des notices",
                &licences_dir,
            )(error));
        }
    }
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
        install_dir: install_dir.clone(),
        service_removed,
        at_reboot,
    })
}

/// Répertoire d'installation : `<Program Files>\rmm`, le dossier « Program Files » étant demandé au
/// système (`FOLDERID_ProgramFiles`), sur le volume où Windows est installé.
pub fn resolve_install_dir() -> Result<PathBuf, SystemError> {
    // SAFETY : identifiant connu, sans jeton (compte courant : administrateur ou SYSTEM) ; la
    // chaîne rendue est libérée par `CoTaskMemFree` après la copie.
    let raw = unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None) }
        .map_err(|error| SystemError::from_windows("SHGetKnownFolderPath", &error))?;
    // SAFETY : chaîne terminée par un zéro, valide jusqu'à sa libération ci-dessous.
    let text = unsafe { raw.to_string() };
    // SAFETY : chaîne allouée par le système pour l'appelant, libérée une seule fois.
    unsafe { CoTaskMemFree(Some(raw.0.cast_const().cast())) };
    let program_files =
        text.map_err(|_| SystemError::other("SHGetKnownFolderPath", "chemin non UTF-16"))?;
    install_dir_in(&program_files).ok_or_else(|| {
        SystemError::other(
            "SHGetKnownFolderPath",
            format!("dossier Program Files inattendu : {program_files}"),
        )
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

/// Clé du gestionnaire de session qui porte les opérations différées au redémarrage.
const SESSION_MANAGER_KEY: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager";

/// Retire des valeurs `PendingFileRenameOperations` les suppressions qui visent `install_dir` ou
/// son contenu (voir [`pending_renames`]), sans toucher aux autres entrées ; une valeur vidée est
/// supprimée (son absence est l'état normal). Une valeur d'un autre type ou mal formée est laissée
/// intacte avec un avertissement : on ne réécrit pas ce qu'on ne sait pas relire. Un échec de
/// l'API du registre arrête l'installation : la poursuivre donnerait une installation effacée au
/// redémarrage, sans le dire.
fn cancel_pending_deletions(install_dir: &Path) -> Result<(), InstallError> {
    let key_path = crate::wide::to_wide(SESSION_MANAGER_KEY);
    let mut handle = HKEY::default();
    // SAFETY : chemin terminé par un zéro ; la clé rendue est aussitôt confiée à `Owned<HKEY>`.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(key_path.as_ptr()),
            None,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            &mut handle,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(SystemError::from_win32("RegOpenKeyExW", status.0).into());
    }
    // SAFETY : clé valide, possédée par nous seuls.
    let key = unsafe { Owned::new(handle) };
    let install_dir = install_dir.to_string_lossy();
    for name in PENDING_VALUES {
        let wide_name = crate::wide::to_wide(name);
        let name_ptr = PCWSTR::from_raw(wide_name.as_ptr());
        let Some((kind, bytes)) = query_value(*key, name_ptr)? else {
            continue;
        };
        if kind != REG_MULTI_SZ {
            tracing::warn!(value = name, "valeur d'un type inattendu, laissée intacte");
            continue;
        }
        let Some(operations) = pending_renames::units_from_bytes(&bytes)
            .and_then(|units| pending_renames::parse(&units))
        else {
            tracing::warn!(value = name, "valeur mal formée, laissée intacte");
            continue;
        };
        let filtered = pending_renames::without_deletions_under(operations, &install_dir);
        if filtered.removed.is_empty() {
            continue;
        }
        let (call, status) = if filtered.kept.is_empty() {
            // SAFETY : clé ouverte avec `KEY_SET_VALUE`, nom terminé par un zéro.
            ("RegDeleteValueW", unsafe {
                RegDeleteValueW(*key, name_ptr)
            })
        } else {
            let data = pending_renames::bytes_from_units(&pending_renames::encode(&filtered.kept));
            // SAFETY : clé ouverte avec `KEY_SET_VALUE`, nom terminé par un zéro, données
            // `REG_MULTI_SZ` terminées par la chaîne vide de fin de liste.
            let status = unsafe { RegSetValueExW(*key, name_ptr, None, REG_MULTI_SZ, Some(&data)) };
            ("RegSetValueExW", status)
        };
        if status != ERROR_SUCCESS {
            return Err(SystemError::from_win32(call, status.0).into());
        }
        for operation in &filtered.removed {
            tracing::info!(
                value = name,
                path = %operation.source_lossy(),
                "suppression différée laissée par une désinstallation : annulée"
            );
        }
    }
    Ok(())
}

/// Lit une valeur : `None` si elle n'existe pas. Relit si elle a grandi entre la mesure et la
/// lecture.
fn query_value(key: HKEY, name: PCWSTR) -> Result<Option<(REG_VALUE_TYPE, Vec<u8>)>, InstallError> {
    for _ in 0..4 {
        let mut kind = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        // SAFETY : nom terminé par un zéro ; premier appel pour la taille, sorties locales.
        let status =
            unsafe { RegQueryValueExW(key, name, None, Some(&mut kind), None, Some(&mut size)) };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status != ERROR_SUCCESS {
            return Err(SystemError::from_win32("RegQueryValueExW", status.0).into());
        }
        let mut buffer = vec![0u8; size as usize];
        // SAFETY : tampon de `size` octets, `size` en entrée comme en sortie.
        let status = unsafe {
            RegQueryValueExW(
                key,
                name,
                None,
                Some(&mut kind),
                Some(buffer.as_mut_ptr()),
                Some(&mut size),
            )
        };
        if status == ERROR_MORE_DATA {
            continue;
        }
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status != ERROR_SUCCESS {
            return Err(SystemError::from_win32("RegQueryValueExW", status.0).into());
        }
        buffer.truncate(size as usize);
        return Ok(Some((kind, buffer)));
    }
    Err(SystemError::from_win32("RegQueryValueExW", ERROR_MORE_DATA.0).into())
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}
