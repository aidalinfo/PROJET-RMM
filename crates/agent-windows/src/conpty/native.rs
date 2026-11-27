//! Pseudo-console ConPTY : création, entrée et sortie, redimensionnement, fin.
//!
//! Fonctions bloquantes : la colle asynchrone de l'agent les appelle sur des fils dédiés. Tous les
//! handles sont confiés à `OwnedHandle` (ou à `PseudoTerminal`, qui ferme la pseudo-console) dès
//! leur réception.

use std::fs::File;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Mutex;
use std::time::Duration;

use rmm_protocol::command::{ExecContext, Shell};
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Console::{
    COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole,
};
use windows::Win32::System::JobObjects::TerminateJobObject;
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Threading::{
    CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW, CreateProcessW,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess,
    InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_INFORMATION, ResumeThread, STARTUPINFOEXW,
    STARTUPINFOW, UpdateProcThreadAttribute, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR};

use super::{command, console_size};
use crate::SystemError;
use crate::exec::{Job, USER_DESKTOP, UserSession, kill_tree, system_directory};
use crate::wide::to_wide;

/// Code de sortie imposé aux processus terminés par l'agent.
const KILLED_EXIT_CODE: u32 = 1;

/// Shell interactif attaché à une pseudo-console.
pub struct PseudoTerminal {
    console: Mutex<Option<HPCON>>,
    process: OwnedHandle,
    pid: u32,
    job: Job,
    contained: bool,
    input: Option<File>,
    output: Option<File>,
}

// SAFETY : `HPCON` est un handle opaque du système, utilisable depuis n'importe quel fil ; il est
// protégé par un verrou et fermé une seule fois.
unsafe impl Send for PseudoTerminal {}
// SAFETY : idem ; les autres champs sont `Sync`.
unsafe impl Sync for PseudoTerminal {}

fn coord(cols: u16, rows: u16) -> COORD {
    let (x, y) = console_size(cols, rows);
    COORD { X: x, Y: y }
}

/// Tube anonyme non héritable : la pseudo-console duplique les extrémités qu'on lui donne.
fn pipe() -> Result<(OwnedHandle, OwnedHandle), SystemError> {
    let mut read = HANDLE::default();
    let mut write = HANDLE::default();
    // SAFETY : sorties locales ; les deux handles sont aussitôt confiés à `OwnedHandle`.
    unsafe { CreatePipe(&mut read, &mut write, None, 0) }
        .map_err(|error| SystemError::from_windows("CreatePipe", &error))?;
    // SAFETY : handles valides, possédés par nous seuls.
    Ok(unsafe {
        (
            OwnedHandle::from_raw_handle(read.0),
            OwnedHandle::from_raw_handle(write.0),
        )
    })
}

/// Liste d'attributs de création portant la pseudo-console, libérée à la fin de la portée.
struct AttributeList {
    buffer: Vec<u64>,
}

impl AttributeList {
    fn with_console(console: HPCON) -> Result<Self, SystemError> {
        let mut size = 0usize;
        // SAFETY : premier appel pour connaître la taille ; l'échec « tampon insuffisant » est
        // attendu, seule la taille compte.
        let sizing = unsafe { InitializeProcThreadAttributeList(None, 1, None, &mut size) };
        if size == 0 {
            return Err(match sizing {
                Err(error) => {
                    SystemError::from_windows("InitializeProcThreadAttributeList", &error)
                }
                Ok(()) => SystemError::other("InitializeProcThreadAttributeList", "taille nulle"),
            });
        }
        let mut list = Self {
            buffer: vec![0u64; size.div_ceil(8)],
        };
        // SAFETY : tampon d'au moins `size` octets, aligné sur 8 octets.
        unsafe { InitializeProcThreadAttributeList(Some(list.raw()), 1, None, &mut size) }
            .map_err(|error| {
                SystemError::from_windows("InitializeProcThreadAttributeList", &error)
            })?;
        // SAFETY : liste initialisée ; la valeur de l'attribut est le handle de la pseudo-console
        // lui-même, comme l'exige l'API.
        unsafe {
            UpdateProcThreadAttribute(
                list.raw(),
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                Some(console.0 as *const core::ffi::c_void),
                size_of::<HPCON>(),
                None,
                None,
            )
        }
        .map_err(|error| SystemError::from_windows("UpdateProcThreadAttribute", &error))?;
        Ok(list)
    }

    fn raw(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.buffer.as_mut_ptr().cast())
    }
}

impl Drop for AttributeList {
    fn drop(&mut self) {
        // SAFETY : liste initialisée par `InitializeProcThreadAttributeList`, libérée une fois.
        unsafe { DeleteProcThreadAttributeList(self.raw()) };
    }
}

impl PseudoTerminal {
    /// Lance `shell` dans une nouvelle pseudo-console de `cols` × `rows`, dans le contexte
    /// demandé.
    pub fn spawn(
        shell: Shell,
        context: ExecContext,
        cols: u16,
        rows: u16,
    ) -> Result<Self, SystemError> {
        let system_dir = system_directory()?;
        let line = command(shell, &system_dir)
            .map_err(|error| SystemError::other("terminal", error.to_string()))?;
        let user = match context {
            ExecContext::System => None,
            ExecContext::LoggedOnUser => Some(
                UserSession::open()
                    .map_err(|reason| SystemError::other("WTSQueryUserToken", reason))?,
            ),
        };

        let (input_read, input_write) = pipe()?;
        let (output_read, output_write) = pipe()?;
        // SAFETY : handles de tubes valides pendant l'appel ; la pseudo-console les duplique.
        let console = unsafe {
            CreatePseudoConsole(
                coord(cols, rows),
                HANDLE(input_read.as_raw_handle()),
                HANDLE(output_write.as_raw_handle()),
                0,
            )
        }
        .map_err(|error| SystemError::from_windows("CreatePseudoConsole", &error))?;
        // Désormais tenues par la pseudo-console seule : la lecture de la sortie verra la fin à sa
        // fermeture.
        drop(input_read);
        drop(output_write);
        let mut terminal_console = ConsoleGuard(Some(console));

        let job = Job::create()?;
        let mut attributes = AttributeList::with_console(console)?;
        let mut startup = STARTUPINFOEXW {
            StartupInfo: STARTUPINFOW {
                cb: size_of::<STARTUPINFOEXW>() as u32,
                ..Default::default()
            },
            lpAttributeList: attributes.raw(),
        };
        let application = to_wide(&line.application);
        let mut command_line = to_wide(&line.command_line);
        let mut desktop = to_wide(USER_DESKTOP);
        let flags = EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT;
        let mut info = PROCESS_INFORMATION::default();
        // SAFETY : chaînes terminées par un zéro et vivantes pendant l'appel (ligne de commande
        // modifiable, comme l'exige l'API) ; liste d'attributs initialisée ; sorties locales. Aucun
        // handle n'est hérité : la pseudo-console fournit les entrées et sorties.
        let created = unsafe {
            match &user {
                None => CreateProcessW(
                    PCWSTR::from_raw(application.as_ptr()),
                    Some(PWSTR::from_raw(command_line.as_mut_ptr())),
                    None,
                    None,
                    false,
                    flags,
                    None,
                    PCWSTR::null(),
                    &startup.StartupInfo,
                    &mut info,
                ),
                Some(user) => {
                    startup.StartupInfo.lpDesktop = PWSTR::from_raw(desktop.as_mut_ptr());
                    CreateProcessAsUserW(
                        Some(HANDLE(user.token.as_raw_handle())),
                        PCWSTR::from_raw(application.as_ptr()),
                        Some(PWSTR::from_raw(command_line.as_mut_ptr())),
                        None,
                        None,
                        false,
                        flags,
                        Some(user.environment()),
                        PCWSTR::null(),
                        &startup.StartupInfo,
                        &mut info,
                    )
                }
            }
        };
        created.map_err(|error| {
            SystemError::from_windows(
                if user.is_some() {
                    "CreateProcessAsUserW"
                } else {
                    "CreateProcessW"
                },
                &error,
            )
        })?;
        drop(attributes);
        // SAFETY : handles rendus par CreateProcess*, possédés par nous seuls.
        let (process, thread) = unsafe {
            (
                OwnedHandle::from_raw_handle(info.hProcess.0),
                OwnedHandle::from_raw_handle(info.hThread.0),
            )
        };
        let pid = info.dwProcessId;
        // Placé dans l'objet de travail AVANT de démarrer : aucun descendant n'y échappe.
        let contained = match job.assign(&process) {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(%error, "objet de travail refusé : arrêt processus par processus");
                false
            }
        };
        // SAFETY : handle de fil valide, possédé par nous.
        if unsafe { ResumeThread(HANDLE(thread.as_raw_handle())) } == u32::MAX {
            let error = SystemError::last("ResumeThread");
            terminate(&job, contained, pid);
            return Err(error);
        }
        drop(thread);
        let console = terminal_console.0.take();
        Ok(Self {
            console: Mutex::new(console),
            process,
            pid,
            job,
            contained,
            input: Some(File::from(input_write)),
            output: Some(File::from(output_read)),
        })
    }

    /// Entrée de la pseudo-console (frappes, séquences VT), à prendre une fois.
    pub fn take_input(&mut self) -> Option<File> {
        self.input.take()
    }

    /// Sortie de la pseudo-console (séquences VT), à prendre une fois. Sa lecture finit quand la
    /// pseudo-console est fermée.
    pub fn take_output(&mut self) -> Option<File> {
        self.output.take()
    }

    /// Change la taille de la pseudo-console.
    pub fn resize(&self, cols: u16, rows: u16) -> Result<(), SystemError> {
        let console = self
            .console
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(console) = *console else {
            return Ok(());
        };
        // SAFETY : pseudo-console ouverte (le verrou empêche sa fermeture pendant l'appel).
        unsafe { ResizePseudoConsole(console, coord(cols, rows)) }
            .map_err(|error| SystemError::from_windows("ResizePseudoConsole", &error))
    }

    /// Attend la fin du shell au plus `timeout` : `Some(code)` s'il est fini.
    pub fn wait(&self, timeout: Duration) -> Result<Option<u32>, SystemError> {
        let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
        // SAFETY : handle de processus valide pendant l'appel.
        let wait = unsafe { WaitForSingleObject(HANDLE(self.process.as_raw_handle()), millis) };
        if wait == WAIT_TIMEOUT {
            return Ok(None);
        }
        if wait != WAIT_OBJECT_0 {
            return Err(SystemError::last("WaitForSingleObject"));
        }
        let mut code = 0u32;
        // SAFETY : handle valide ; sortie locale.
        unsafe { GetExitCodeProcess(HANDLE(self.process.as_raw_handle()), &mut code) }
            .map_err(|error| SystemError::from_windows("GetExitCodeProcess", &error))?;
        Ok(Some(code))
    }

    /// Termine le shell et tous ses descendants.
    pub fn kill(&self) {
        terminate(&self.job, self.contained, self.pid);
    }

    /// Ferme la pseudo-console : la lecture de la sortie voit la fin. À appeler une fois le shell
    /// fini (ou tué) et sa sortie lue.
    pub fn close(&self) {
        let console = self
            .console
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(console) = console {
            // SAFETY : pseudo-console ouverte, fermée une seule fois (retirée sous verrou).
            unsafe { ClosePseudoConsole(console) };
        }
    }
}

impl Drop for PseudoTerminal {
    fn drop(&mut self) {
        self.kill();
        self.close();
    }
}

/// Ferme la pseudo-console si la création du processus échoue.
struct ConsoleGuard(Option<HPCON>);

impl Drop for ConsoleGuard {
    fn drop(&mut self) {
        if let Some(console) = self.0.take() {
            // SAFETY : pseudo-console ouverte, fermée une seule fois.
            unsafe { ClosePseudoConsole(console) };
        }
    }
}

fn terminate(job: &Job, contained: bool, pid: u32) {
    if contained {
        // SAFETY : handle d'objet de travail valide.
        if let Err(error) = unsafe { TerminateJobObject(job.raw(), KILLED_EXIT_CODE) } {
            let error = SystemError::from_windows("TerminateJobObject", &error);
            tracing::warn!(%error, "arrêt de l'objet de travail impossible");
            kill_tree(pid);
        }
    } else {
        kill_tree(pid);
    }
}
