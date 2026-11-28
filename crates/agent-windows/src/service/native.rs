//! Dialogue avec le gestionnaire de services (Windows), par le crate `windows-service`.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_service::service::{
    Service, ServiceAccess, ServiceAction, ServiceActionType, ServiceControl, ServiceControlAccept,
    ServiceErrorControl, ServiceExitCode, ServiceFailureActions, ServiceFailureResetPeriod,
    ServiceInfo, ServiceStartType, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{
    self, ServiceControlHandlerResult, ServiceStatusHandle,
};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
use windows_service::{define_windows_service, service_dispatcher};

use super::{
    DESCRIPTION, DISPLAY_NAME, FAILURE_RESET_PERIOD, FATAL_EXIT_CODE, Forget, RECOVERY_ARGUMENT,
    RECOVERY_DESCRIPTION, RECOVERY_DISPLAY_NAME, RECOVERY_SERVICE_NAME, RESTART_DELAYS,
    SERVICE_ARGUMENT, SERVICE_NAME, STOP_WAIT_HINT, ServiceBody, StopSignal,
    executable_from_command_line, recovery_is_own,
};

/// Code Win32 `ERROR_SERVICE_ALREADY_RUNNING`.
const ERROR_SERVICE_ALREADY_RUNNING: i32 = 1056;
/// Code Win32 `ERROR_SERVICE_DOES_NOT_EXIST`.
const ERROR_SERVICE_DOES_NOT_EXIST: i32 = 1060;
/// Code Win32 `ERROR_SERVICE_NOT_ACTIVE`.
const ERROR_SERVICE_NOT_ACTIVE: i32 = 1062;
/// Code Win32 `ERROR_SERVICE_MARKED_FOR_DELETE`.
const ERROR_SERVICE_MARKED_FOR_DELETE: i32 = 1072;
/// Code Win32 `ERROR_SERVICE_EXISTS`.
const ERROR_SERVICE_EXISTS: i32 = 1073;
/// Attente maximale de l'arrêt du service à la désinstallation.
const STOP_TIMEOUT: Duration = Duration::from_secs(60);
/// Pas de l'attente d'un changement d'état.
const STATE_POLL: Duration = Duration::from_millis(500);

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error("gestionnaire de services : {0}")]
    Scm(#[from] windows_service::Error),
    #[error("le service {SERVICE_NAME} est déjà installé : désinstallez-le d'abord")]
    AlreadyInstalled,
    #[error("le service {0} ne s'est pas arrêté dans le délai")]
    StopTimeout(&'static str),
    #[error("le service {SERVICE_NAME} n'a pas démarré dans le délai")]
    StartTimeout,
    /// Gardien d'une mise à jour précédente non désarmé (ou en cours de suppression).
    #[error("le service {RECOVERY_SERVICE_NAME} est encore enregistré")]
    RecoveryStillRegistered,
    /// Le processus qui tourne n'est pas le gardien qui vient d'être enregistré.
    #[error("le service {RECOVERY_SERVICE_NAME} tourne déjà")]
    RecoveryAlreadyRunning,
    #[error("le service {RECOVERY_SERVICE_NAME} n'a pas disparu dans le délai")]
    RecoveryDeleteTimeout,
    #[error("le corps du service est absent (point d'entrée appelé deux fois ?)")]
    MissingBody,
    #[error("{0}")]
    Body(String),
}

/// Corps du service, déposé par [`run_dispatcher`] et repris par le point d'entrée du SCM.
static BODY: Mutex<Option<ServiceBody>> = Mutex::new(None);
/// Handle d'état, partagé avec le gestionnaire d'ordres (`StopPending`).
static STATUS: OnceLock<ServiceStatusHandle> = OnceLock::new();
/// Nom du service que ce processus incarne (principal ou gardien).
static NAME: OnceLock<&'static str> = OnceLock::new();

/// Point d'entrée du mode service : rend la main au SCM, qui appelle `body` sur son propre fil.
/// Ne revient qu'à l'arrêt du service. Échoue si le processus n'a pas été lancé par le SCM.
pub fn run_dispatcher(body: ServiceBody) -> Result<(), ServiceError> {
    dispatch(SERVICE_NAME, body)
}

/// Point d'entrée du gardien du retour arrière ([`RECOVERY_SERVICE_NAME`]), comme
/// [`run_dispatcher`].
pub fn run_recovery_dispatcher(body: ServiceBody) -> Result<(), ServiceError> {
    dispatch(RECOVERY_SERVICE_NAME, body)
}

fn dispatch(name: &'static str, body: ServiceBody) -> Result<(), ServiceError> {
    if NAME.set(name).is_err() {
        return Err(ServiceError::MissingBody);
    }
    *BODY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(body);
    service_dispatcher::start(name, ffi_service_main)?;
    Ok(())
}

define_windows_service!(ffi_service_main, service_main);

fn service_main(_arguments: Vec<OsString>) {
    if let Err(error) = run_service() {
        tracing::error!(%error, "service arrêté sur erreur");
    }
}

fn status(state: ServiceState, exit_code: ServiceExitCode, wait_hint: Duration) -> ServiceStatus {
    let controls_accepted = if state == ServiceState::Running {
        ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN
    } else {
        ServiceControlAccept::empty()
    };
    ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: state,
        controls_accepted,
        exit_code,
        checkpoint: 0,
        wait_hint,
        process_id: None,
    }
}

fn run_service() -> Result<(), ServiceError> {
    let body = BODY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
        .ok_or(ServiceError::MissingBody)?;
    let stop = StopSignal::new();
    let handler_stop = stop.clone();
    let handler = move |control| match control {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            handler_stop.request();
            if let Some(handle) = STATUS.get() {
                let pending = status(
                    ServiceState::StopPending,
                    ServiceExitCode::Win32(0),
                    STOP_WAIT_HINT,
                );
                if let Err(error) = handle.set_service_status(pending) {
                    tracing::warn!(%error, "état « arrêt en cours » non transmis");
                }
            }
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let name = NAME.get().copied().ok_or(ServiceError::MissingBody)?;
    let handle = service_control_handler::register(name, handler)?;
    if STATUS.set(handle).is_err() {
        return Err(ServiceError::MissingBody);
    }
    handle.set_service_status(status(
        ServiceState::Running,
        ServiceExitCode::Win32(0),
        Duration::ZERO,
    ))?;

    let result = body(stop);
    let exit_code = match &result {
        Ok(()) => ServiceExitCode::Win32(0),
        // Code non nul : le SCM applique les actions de récupération (relance).
        Err(_) => ServiceExitCode::ServiceSpecific(FATAL_EXIT_CODE),
    };
    handle.set_service_status(status(ServiceState::Stopped, exit_code, Duration::ZERO))?;
    result.map_err(ServiceError::Body)
}

/// Vrai si le service est enregistré.
pub fn is_installed() -> Result<bool, ServiceError> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    match manager.open_service(SERVICE_NAME, ServiceAccess::QUERY_STATUS) {
        Ok(_) => Ok(true),
        Err(error) if win32_code(&error) == Some(ERROR_SERVICE_DOES_NOT_EXIST) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Description d'un service : `LocalSystem`, démarrage automatique, binaire `executable` lancé
/// avec `argument`.
fn service_info(name: &str, display_name: &str, executable: &Path, argument: &str) -> ServiceInfo {
    ServiceInfo {
        name: OsString::from(name),
        display_name: OsString::from(display_name),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: executable.to_owned(),
        launch_arguments: vec![OsString::from(argument)],
        dependencies: Vec::new(),
        // `None` : compte LocalSystem à la création, compte inchangé à la modification.
        account_name: None,
        account_password: None,
    }
}

fn main_info(executable: &Path) -> ServiceInfo {
    service_info(SERVICE_NAME, DISPLAY_NAME, executable, SERVICE_ARGUMENT)
}

fn recovery_info(executable: &Path) -> ServiceInfo {
    service_info(
        RECOVERY_SERVICE_NAME,
        RECOVERY_DISPLAY_NAME,
        executable,
        RECOVERY_ARGUMENT,
    )
}

/// Actions de récupération : relance après 5 s, 30 s, puis 60 s ; compteur remis à zéro après un
/// jour ; appliquées aussi à un arrêt en erreur (`SERVICE_CONFIG_FAILURE_ACTIONS` et
/// `SERVICE_CONFIG_FAILURE_ACTIONS_FLAG` par `ChangeServiceConfig2W`). Le handle doit avoir les
/// droits `SERVICE_CHANGE_CONFIG` et `SERVICE_START` (action de relance).
fn configure_failure_actions(service: &Service) -> Result<(), ServiceError> {
    let actions = RESTART_DELAYS
        .iter()
        .map(|&delay| ServiceAction {
            action_type: ServiceActionType::Restart,
            delay,
        })
        .collect();
    service.update_failure_actions(ServiceFailureActions {
        reset_period: ServiceFailureResetPeriod::After(FAILURE_RESET_PERIOD),
        reboot_msg: None,
        command: None,
        actions: Some(actions),
    })?;
    service.set_failure_actions_on_non_crash_failures(true)?;
    Ok(())
}

/// Change le binaire lancé par le service (auto-mise à jour) : une écriture de la configuration
/// par `ChangeServiceConfigW`, prise en compte au prochain démarrage, puis réécriture des actions
/// de récupération (relances), pour qu'une configuration altérée entre-temps ne prive pas le
/// nouveau binaire de ses relances.
pub fn set_executable(executable: &Path) -> Result<(), ServiceError> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    let service = manager.open_service(
        SERVICE_NAME,
        ServiceAccess::CHANGE_CONFIG | ServiceAccess::START,
    )?;
    service.change_config(&main_info(executable))?;
    configure_failure_actions(&service)?;
    Ok(())
}

/// Binaire désigné par le service principal (`QueryServiceConfigW`).
pub fn executable() -> Result<PathBuf, ServiceError> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    let service = manager.open_service(SERVICE_NAME, ServiceAccess::QUERY_CONFIG)?;
    let config = service.query_config()?;
    Ok(executable_from_command_line(
        &config.executable_path.to_string_lossy(),
    ))
}

/// Enregistre le service : `LocalSystem`, démarrage automatique, relance sur échec. Ne le démarre
/// pas (voir [`start`]). Un gardien du retour arrière resté d'une installation précédente est
/// désenregistré.
pub fn install(executable: &Path) -> Result<(), ServiceError> {
    disarm_recovery()?;
    let manager = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )?;
    let info = main_info(executable);
    let access = ServiceAccess::CHANGE_CONFIG | ServiceAccess::START | ServiceAccess::QUERY_STATUS;
    let service = match manager.create_service(&info, access) {
        Ok(service) => service,
        Err(error) if win32_code(&error) == Some(ERROR_SERVICE_EXISTS) => {
            return Err(ServiceError::AlreadyInstalled);
        }
        Err(error) => return Err(error.into()),
    };
    service.set_description(DESCRIPTION)?;
    configure_failure_actions(&service)?;
    Ok(())
}

/// Démarre le service installé.
pub fn start() -> Result<(), ServiceError> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    let service = manager.open_service(SERVICE_NAME, ServiceAccess::START)?;
    service.start::<&OsStr>(&[])?;
    Ok(())
}

/// Démarre `service` ; déjà démarré : sans effet.
fn start_service(service: &Service) -> Result<(), ServiceError> {
    match service.start::<&OsStr>(&[]) {
        Ok(()) => Ok(()),
        Err(error) if win32_code(&error) == Some(ERROR_SERVICE_ALREADY_RUNNING) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// Enregistre le gardien du retour arrière sur `fallback` (l'ancien binaire) : `LocalSystem`,
/// démarrage automatique (il reprend après une coupure de courant), relance sur échec. Ne le
/// démarre pas (voir [`start_recovery`]). **Création seulement** : un gardien encore enregistré
/// (à désarmer d'abord, [`clear_recovery`]) est une erreur. Le reconfigurer en place laisserait
/// tourner son processus, sur l'ancienne configuration et avec l'ancien état.
pub fn arm_recovery(fallback: &Path) -> Result<(), ServiceError> {
    let manager = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )?;
    let info = recovery_info(fallback);
    let access = ServiceAccess::CHANGE_CONFIG | ServiceAccess::START;
    let service = match manager.create_service(&info, access) {
        Ok(service) => service,
        Err(error) if still_registered(&error) => {
            return Err(ServiceError::RecoveryStillRegistered);
        }
        Err(error) => return Err(error.into()),
    };
    service.set_description(RECOVERY_DESCRIPTION)?;
    configure_failure_actions(&service)?;
    tracing::info!(binary = %fallback.display(), "gardien du retour arrière enregistré");
    Ok(())
}

/// Démarre le gardien qui vient d'être enregistré. **Déjà démarré : erreur**
/// ([`ServiceError::RecoveryAlreadyRunning`]) : le processus qui tourne n'est pas celui qui vient
/// d'être enregistré (gardien d'une mise à jour précédente), il ne surveille pas cette bascule.
pub fn start_recovery() -> Result<(), ServiceError> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    let service = manager.open_service(RECOVERY_SERVICE_NAME, ServiceAccess::START)?;
    match service.start::<&OsStr>(&[]) {
        Ok(()) => Ok(()),
        Err(error) if win32_code(&error) == Some(ERROR_SERVICE_ALREADY_RUNNING) => {
            Err(ServiceError::RecoveryAlreadyRunning)
        }
        Err(error) => Err(error.into()),
    }
}

/// Arrête et désenregistre le gardien (absent : sans effet), sans attendre sa disparition.
/// Jamais appelé par le gardien lui-même (il attendrait son propre arrêt) : voir
/// [`forget_recovery`].
pub fn disarm_recovery() -> Result<(), ServiceError> {
    if stop_and_delete(RECOVERY_SERVICE_NAME, super::CONTROL_TIMEOUT)? {
        tracing::info!("gardien du retour arrière désenregistré");
    }
    Ok(())
}

/// Comme [`disarm_recovery`], puis attend que le service ait disparu du gestionnaire de services
/// (au plus [`super::CONTROL_TIMEOUT`]) : un service marqué pour suppression ne disparaît qu'une
/// fois son processus terminé et tous ses handles fermés, et ne peut pas être recréé avant.
/// Préalable à [`arm_recovery`].
pub fn clear_recovery() -> Result<(), ServiceError> {
    if !stop_and_delete(RECOVERY_SERVICE_NAME, super::CONTROL_TIMEOUT)? {
        return Ok(());
    }
    let deadline = Instant::now() + super::CONTROL_TIMEOUT;
    loop {
        if !recovery_exists()? {
            tracing::info!("gardien du retour arrière désarmé");
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(ServiceError::RecoveryDeleteTimeout);
        }
        std::thread::sleep(STATE_POLL);
    }
}

/// Vrai si le gardien est encore enregistré (même marqué pour suppression). Aucun handle n'est
/// gardé : un handle ouvert retarderait lui-même la suppression.
fn recovery_exists() -> Result<bool, ServiceError> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    match manager.open_service(RECOVERY_SERVICE_NAME, ServiceAccess::QUERY_STATUS) {
        Ok(_) => Ok(true),
        Err(error) if win32_code(&error) == Some(ERROR_SERVICE_DOES_NOT_EXIST) => Ok(false),
        Err(error) if win32_code(&error) == Some(ERROR_SERVICE_MARKED_FOR_DELETE) => Ok(true),
        Err(error) => Err(error.into()),
    }
}

/// Gardien : se désenregistre sans s'arrêter (la suppression prend effet à la fin du processus),
/// **seulement si le service désigne son propre binaire** `me`. Sinon le service est celui d'un
/// gardien plus récent, armé après ce processus : il n'est pas touché ([`Forget::NotOwn`]).
pub fn forget_recovery(me: &Path) -> Result<Forget, ServiceError> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    let access = ServiceAccess::QUERY_CONFIG | ServiceAccess::DELETE;
    let service = match manager.open_service(RECOVERY_SERVICE_NAME, access) {
        Ok(service) => service,
        Err(error) if win32_code(&error) == Some(ERROR_SERVICE_DOES_NOT_EXIST) => {
            return Ok(Forget::Absent);
        }
        Err(error) if win32_code(&error) == Some(ERROR_SERVICE_MARKED_FOR_DELETE) => {
            return Ok(Forget::Deleted);
        }
        Err(error) => return Err(error.into()),
    };
    let line = service
        .query_config()?
        .executable_path
        .to_string_lossy()
        .into_owned();
    if !recovery_is_own(&line, me) {
        return Ok(Forget::NotOwn(executable_from_command_line(&line)));
    }
    match service.delete() {
        Ok(()) => Ok(Forget::Deleted),
        Err(error) if win32_code(&error) == Some(ERROR_SERVICE_MARKED_FOR_DELETE) => {
            Ok(Forget::Deleted)
        }
        Err(error) => Err(error.into()),
    }
}

/// Attend que `service` soit arrêté, au plus `timeout`.
fn wait_stopped(service: &Service, timeout: Duration) -> Result<bool, ServiceError> {
    let deadline = Instant::now() + timeout;
    loop {
        if service.query_status()?.current_state == ServiceState::Stopped {
            return Ok(true);
        }
        if Instant::now() >= deadline {
            return Ok(false);
        }
        std::thread::sleep(STATE_POLL);
    }
}

/// Demande l'arrêt de `service` (déjà arrêté ou qui n'accepte pas l'ordre : journalisé).
fn request_stop(service: &Service) {
    match service.stop() {
        Ok(_) => {}
        Err(error) if win32_code(&error) == Some(ERROR_SERVICE_NOT_ACTIVE) => {}
        Err(error) => tracing::warn!(%error, "ordre d'arrêt refusé"),
    }
}

/// Arrête puis supprime le service `name`. Rend `false` s'il n'existait pas.
fn stop_and_delete(name: &'static str, timeout: Duration) -> Result<bool, ServiceError> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    let access = ServiceAccess::QUERY_STATUS | ServiceAccess::STOP | ServiceAccess::DELETE;
    let service = match manager.open_service(name, access) {
        Ok(service) => service,
        Err(error) if win32_code(&error) == Some(ERROR_SERVICE_DOES_NOT_EXIST) => {
            return Ok(false);
        }
        Err(error) => return Err(error.into()),
    };
    if service.query_status()?.current_state != ServiceState::Stopped {
        request_stop(&service);
        if !wait_stopped(&service, timeout)? {
            return Err(ServiceError::StopTimeout(name));
        }
    }
    match service.delete() {
        Ok(()) => Ok(true),
        Err(error) if win32_code(&error) == Some(ERROR_SERVICE_MARKED_FOR_DELETE) => Ok(true),
        Err(error) => Err(error.into()),
    }
}

/// Arrête puis supprime le service et son gardien du retour arrière. Sans effet s'il n'est pas
/// installé (rend `false`).
pub fn uninstall() -> Result<bool, ServiceError> {
    disarm_recovery()?;
    stop_and_delete(SERVICE_NAME, STOP_TIMEOUT)
}

/// Gardien, après avoir remis l'ancien binaire : arrête le service principal s'il tourne encore
/// (ordre d'arrêt, puis fin forcée de son processus après `timeout` : un processus figé avant
/// `StartServiceCtrlDispatcher` n'obéit à aucun ordre), puis le démarre.
pub fn restart(timeout: Duration) -> Result<(), ServiceError> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    let access = ServiceAccess::QUERY_STATUS | ServiceAccess::STOP | ServiceAccess::START;
    let service = manager.open_service(SERVICE_NAME, access)?;
    if service.query_status()?.current_state != ServiceState::Stopped {
        request_stop(&service);
        if !wait_stopped(&service, timeout)? {
            if let Some(pid) = service.query_status()?.process_id.filter(|pid| *pid != 0) {
                tracing::warn!(pid, "le service ne s'arrête pas : processus terminé");
                crate::exec::kill_tree(pid);
            }
            if !wait_stopped(&service, timeout)? {
                return Err(ServiceError::StopTimeout(SERVICE_NAME));
            }
        }
    }
    start_service(&service)
}

/// Démarre le service principal s'il est arrêté, et attend qu'il tourne, au plus `timeout`. Ne
/// l'arrête jamais.
pub fn ensure_running(timeout: Duration) -> Result<(), ServiceError> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    let access = ServiceAccess::QUERY_STATUS | ServiceAccess::START;
    let service = manager.open_service(SERVICE_NAME, access)?;
    let deadline = Instant::now() + timeout;
    loop {
        match service.query_status()?.current_state {
            ServiceState::Running => return Ok(()),
            ServiceState::Stopped => start_service(&service)?,
            _ => {}
        }
        if Instant::now() >= deadline {
            return Err(ServiceError::StartTimeout);
        }
        std::thread::sleep(STATE_POLL);
    }
}

/// Création refusée : le service existe encore, ou attend sa suppression.
fn still_registered(error: &windows_service::Error) -> bool {
    matches!(
        win32_code(error),
        Some(ERROR_SERVICE_EXISTS | ERROR_SERVICE_MARKED_FOR_DELETE)
    )
}

fn win32_code(error: &windows_service::Error) -> Option<i32> {
    match error {
        windows_service::Error::Winapi(io) => io.raw_os_error(),
        _ => None,
    }
}
