//! Dialogue avec le gestionnaire de services (Windows), par le crate `windows-service`.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_service::service::{
    ServiceAccess, ServiceAction, ServiceActionType, ServiceControl, ServiceControlAccept,
    ServiceErrorControl, ServiceExitCode, ServiceFailureActions, ServiceFailureResetPeriod,
    ServiceInfo, ServiceStartType, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{
    self, ServiceControlHandlerResult, ServiceStatusHandle,
};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
use windows_service::{define_windows_service, service_dispatcher};

use super::{
    DESCRIPTION, DISPLAY_NAME, FAILURE_RESET_PERIOD, FATAL_EXIT_CODE, RESTART_DELAYS,
    SERVICE_ARGUMENT, SERVICE_NAME, STOP_WAIT_HINT, ServiceBody, StopSignal,
};

/// Code Win32 `ERROR_SERVICE_DOES_NOT_EXIST`.
const ERROR_SERVICE_DOES_NOT_EXIST: i32 = 1060;
/// Code Win32 `ERROR_SERVICE_EXISTS`.
const ERROR_SERVICE_EXISTS: i32 = 1073;
/// Attente maximale de l'arrêt du service à la désinstallation.
const STOP_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error("gestionnaire de services : {0}")]
    Scm(#[from] windows_service::Error),
    #[error("le service {SERVICE_NAME} est déjà installé : désinstallez-le d'abord")]
    AlreadyInstalled,
    #[error("le service {SERVICE_NAME} ne s'est pas arrêté dans le délai")]
    StopTimeout,
    #[error("le corps du service est absent (point d'entrée appelé deux fois ?)")]
    MissingBody,
    #[error("{0}")]
    Body(String),
}

/// Corps du service, déposé par [`run_dispatcher`] et repris par le point d'entrée du SCM.
static BODY: Mutex<Option<ServiceBody>> = Mutex::new(None);
/// Handle d'état, partagé avec le gestionnaire d'ordres (`StopPending`).
static STATUS: OnceLock<ServiceStatusHandle> = OnceLock::new();

/// Point d'entrée du mode service : rend la main au SCM, qui appelle `body` sur son propre fil.
/// Ne revient qu'à l'arrêt du service. Échoue si le processus n'a pas été lancé par le SCM.
pub fn run_dispatcher(body: ServiceBody) -> Result<(), ServiceError> {
    *BODY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(body);
    service_dispatcher::start(SERVICE_NAME, ffi_service_main)?;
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
    let handle = service_control_handler::register(SERVICE_NAME, handler)?;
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

/// Description du service : `LocalSystem`, démarrage automatique, binaire `executable` lancé avec
/// l'argument du mode service.
fn service_info(executable: &Path) -> ServiceInfo {
    ServiceInfo {
        name: OsString::from(SERVICE_NAME),
        display_name: OsString::from(DISPLAY_NAME),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: executable.to_owned(),
        launch_arguments: vec![OsString::from(SERVICE_ARGUMENT)],
        dependencies: Vec::new(),
        // `None` : compte LocalSystem à la création, compte inchangé à la modification.
        account_name: None,
        account_password: None,
    }
}

/// Change le binaire lancé par le service (auto-mise à jour) : une seule écriture de la
/// configuration par `ChangeServiceConfigW`, prise en compte au prochain démarrage. Les actions de
/// récupération ne sont pas touchées.
pub fn set_executable(executable: &Path) -> Result<(), ServiceError> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    let service = manager.open_service(SERVICE_NAME, ServiceAccess::CHANGE_CONFIG)?;
    service.change_config(&service_info(executable))?;
    Ok(())
}

/// Enregistre le service : `LocalSystem`, démarrage automatique, relance sur échec. Ne le démarre
/// pas (voir [`start`]).
pub fn install(executable: &Path) -> Result<(), ServiceError> {
    let manager = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )?;
    let info = service_info(executable);
    let access = ServiceAccess::CHANGE_CONFIG | ServiceAccess::START | ServiceAccess::QUERY_STATUS;
    let service = match manager.create_service(&info, access) {
        Ok(service) => service,
        Err(error) if win32_code(&error) == Some(ERROR_SERVICE_EXISTS) => {
            return Err(ServiceError::AlreadyInstalled);
        }
        Err(error) => return Err(error.into()),
    };
    service.set_description(DESCRIPTION)?;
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

/// Démarre le service installé.
pub fn start() -> Result<(), ServiceError> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    let service = manager.open_service(SERVICE_NAME, ServiceAccess::START)?;
    service.start::<&OsStr>(&[])?;
    Ok(())
}

/// Arrête puis supprime le service. Sans effet s'il n'est pas installé (rend `false`).
pub fn uninstall() -> Result<bool, ServiceError> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    let access = ServiceAccess::QUERY_STATUS | ServiceAccess::STOP | ServiceAccess::DELETE;
    let service = match manager.open_service(SERVICE_NAME, access) {
        Ok(service) => service,
        Err(error) if win32_code(&error) == Some(ERROR_SERVICE_DOES_NOT_EXIST) => {
            return Ok(false);
        }
        Err(error) => return Err(error.into()),
    };
    if service.query_status()?.current_state != ServiceState::Stopped {
        service.stop()?;
        let deadline = Instant::now() + STOP_TIMEOUT;
        while service.query_status()?.current_state != ServiceState::Stopped {
            if Instant::now() >= deadline {
                return Err(ServiceError::StopTimeout);
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }
    service.delete()?;
    Ok(true)
}

fn win32_code(error: &windows_service::Error) -> Option<i32> {
    match error {
        windows_service::Error::Winapi(io) => io.raw_os_error(),
        _ => None,
    }
}
