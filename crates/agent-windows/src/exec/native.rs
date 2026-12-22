//! Moteur d'exécution Windows : processus créé suspendu, objet de travail, tubes lus en flux.
//!
//! Fonction bloquante : l'appelant (la colle asynchrone de l'agent) la lance sur un fil dédié.
//! Tous les handles sont confiés à `OwnedHandle` dès leur réception.

use std::fs::File;
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use time::OffsetDateTime;
use windows::Win32::Foundation::{
    HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS, HLOCAL, SetHandleInformation, WAIT_OBJECT_0,
};
use windows::Win32::Globalization::{CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_USER, TokenUser};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::RemoteDesktop::{
    WTS_CURRENT_SERVER_HANDLE, WTS_SESSION_INFOW, WTSActive, WTSEnumerateSessionsW, WTSFreeMemory,
    WTSGetActiveConsoleSessionId, WTSQueryUserToken,
};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW,
    CreateProcessW, GetExitCodeProcess, OpenProcess, PROCESS_INFORMATION, PROCESS_TERMINATE,
    ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOW, TerminateProcess, WaitForSingleObject,
};
use windows::core::{BOOL, Owned, PCWSTR, PWSTR};

use super::decode::Utf8Normalizer;
use super::{
    CancelFlag, CommandLine, CommandStatus, ExecContext, ExecOutcome, ExecRequest, Interpreter,
    OutputStream, ProcessEnd, READ_CHUNK, descendants, environment, exit_code, script_file_name,
};
use crate::wide::{from_wide, to_wide};
use crate::{SystemError, acl, sddl};

/// Pas de la boucle d'attente (annulation et délai sont vus au plus tard après ce pas).
const POLL: Duration = Duration::from_millis(50);
/// Attente de la fin du processus après l'ordre d'arrêt.
const KILL_WAIT_MS: u32 = 5_000;
/// Après la fin du processus, délai laissé aux tubes pour se vider.
const DRAIN_GRACE: Duration = Duration::from_secs(1);
/// Code de sortie imposé aux processus terminés par l'agent.
const KILLED_EXIT_CODE: u32 = 1;
/// Bureau interactif de la session de l'utilisateur.
pub(crate) const USER_DESKTOP: &str = r"winsta0\default";

/// Création des tubes héritables et du processus sous un même verrou : un autre lancement
/// concurrent n'hérite pas des extrémités de celui-ci (sinon ses tubes ne se fermeraient qu'à la fin
/// de l'autre processus).
static SPAWN_LOCK: Mutex<()> = Mutex::new(());

/// Exécute le script et rend sa fin ; la sortie est passée à `on_output` au fil de l'eau, sur le fil
/// appelant. N'échoue jamais : un empêchement devient `CommandStatus::Failed` avec sa raison.
pub fn run(
    request: &ExecRequest<'_>,
    cancel: &CancelFlag,
    on_output: &mut dyn FnMut(OutputStream, &[u8]),
) -> ExecOutcome {
    let started_at = OffsetDateTime::now_utc();
    let start = Instant::now();
    // Sortie ramenée en UTF-8 : ce que `ping` écrit en page OEM compris (#340).
    let mut utf8 = Utf8Normalizer::new(oem_text);
    let status = match execute(
        request,
        cancel,
        &mut |stream, bytes| on_output(stream, &utf8.push(stream, bytes)),
        start,
    ) {
        Ok(status) => status,
        Err(reason) => CommandStatus::Failed { reason },
    };
    for stream in [OutputStream::Stdout, OutputStream::Stderr] {
        on_output(stream, &utf8.finish(stream));
    }
    ExecOutcome {
        status,
        started_at,
        duration: start.elapsed(),
    }
}

/// Texte d'octets écrits dans la page de code OEM du poste. En cas d'échec de la conversion,
/// les caractères illisibles sont remplacés.
fn oem_text(bytes: &[u8]) -> String {
    let flags = MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
    // SAFETY : tranche d'entrée valide ; sans tampon de sortie, seule la taille est rendue.
    let needed = unsafe { MultiByteToWideChar(CP_OEMCP, flags, bytes, None) };
    let mut wide = vec![0u16; usize::try_from(needed).unwrap_or(0)];
    // SAFETY : entrée et sortie sont des tranches valides, de longueurs transmises à l'API.
    let written = unsafe { MultiByteToWideChar(CP_OEMCP, flags, bytes, Some(&mut wide)) };
    match usize::try_from(written) {
        Ok(written) if written > 0 => String::from_utf16_lossy(&wide[..written.min(wide.len())]),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn execute(
    request: &ExecRequest<'_>,
    cancel: &CancelFlag,
    on_output: &mut dyn FnMut(OutputStream, &[u8]),
    start: Instant,
) -> Result<CommandStatus, String> {
    let interpreter = Interpreter::for_shell(request.shell).map_err(|error| error.to_string())?;
    let user = match request.context {
        ExecContext::System => None,
        ExecContext::LoggedOnUser => Some(UserSession::open()?),
    };
    let script = ScriptFile::create(
        request,
        interpreter,
        user.as_ref().map(|user| user.sid.as_str()),
    )
    .map_err(|error| format!("écriture du script impossible : {error}"))?;
    let system_dir = system_directory().map_err(|error| error.to_string())?;
    let line = interpreter
        .command_line(&system_dir, &script.path.to_string_lossy())
        .map_err(|error| error.to_string())?;

    // Paramètres : environnement du compte qui exécute, complété (sinon celui-ci, inchangé).
    let environment = (!request.parameters.is_empty()).then(|| {
        let base = match &user {
            Some(user) => user.environment.entries(),
            None => std::env::vars_os()
                .map(|(name, value)| {
                    let mut entry = name;
                    entry.push("=");
                    entry.push(value);
                    entry.encode_wide().collect()
                })
                .collect(),
        };
        environment::merge_block(base, request.parameters)
    });
    let end = run_process(
        &line,
        user.as_ref(),
        environment.as_deref(),
        start + request.timeout,
        cancel,
        on_output,
    )?;
    drop(script);

    Ok(match end {
        ProcessEnd::Exited(code) => CommandStatus::Completed {
            exit_code: exit_code(code),
        },
        ProcessEnd::TimedOut => CommandStatus::TimedOut,
        ProcessEnd::Cancelled => CommandStatus::Cancelled,
        ProcessEnd::Failed(reason) => CommandStatus::Failed {
            reason: format!("attente du processus impossible : {reason}"),
        },
    })
}

/// Lance `line` dans un objet de travail et le suit jusqu'à sa fin, au plus tard jusqu'à `deadline`
/// ou à l'annulation : dans ces deux cas, le processus **et ses descendants** sont terminés. La
/// sortie est passée à `on_output` au fil de l'eau. `environment` : bloc d'environnement UTF-16
/// (`CREATE_UNICODE_ENVIRONMENT`), à la place de celui du service ou de l'utilisateur.
pub(crate) fn run_process(
    line: &CommandLine,
    user: Option<&UserSession>,
    environment: Option<&[u16]>,
    deadline: Instant,
    cancel: &CancelFlag,
    on_output: &mut dyn FnMut(OutputStream, &[u8]),
) -> Result<ProcessEnd, String> {
    let job = Job::create().map_err(|error| error.to_string())?;
    let child = spawn(&line.application, &line.command_line, user, environment)
        .map_err(|error| format!("lancement de {} impossible : {error}", line.application))?;
    // Placé dans l'objet de travail AVANT de démarrer : aucun descendant n'y échappe.
    let contained = match job.assign(&child.process) {
        Ok(()) => true,
        Err(error) => {
            // Secours (ex. processus d'une autre session refusé par le système) : l'arbre sera
            // terminé processus par processus.
            tracing::warn!(%error, "objet de travail refusé : arrêt processus par processus");
            false
        }
    };
    // SAFETY : handle de fil valide, possédé par `child`.
    if unsafe { ResumeThread(HANDLE(child.thread.as_raw_handle())) } == u32::MAX {
        let error = SystemError::last("ResumeThread");
        kill(&job, contained, child.pid, &child.process);
        return Err(format!("démarrage du processus impossible : {error}"));
    }

    let (chunks_tx, chunks) = mpsc::channel::<(OutputStream, Vec<u8>)>();
    spawn_reader(child.stdout, OutputStream::Stdout, chunks_tx.clone());
    spawn_reader(child.stderr, OutputStream::Stderr, chunks_tx);

    let end = loop {
        drain(&chunks, on_output);
        if cancel.is_cancelled() {
            break ProcessEnd::Cancelled;
        }
        if Instant::now() >= deadline {
            break ProcessEnd::TimedOut;
        }
        // SAFETY : handle de processus valide pendant l'appel.
        let wait = unsafe {
            WaitForSingleObject(
                HANDLE(child.process.as_raw_handle()),
                POLL.as_millis() as u32,
            )
        };
        if wait == WAIT_OBJECT_0 {
            break match exit_status(&child.process) {
                Ok(code) => ProcessEnd::Exited(code),
                Err(error) => ProcessEnd::Failed(error.to_string()),
            };
        }
    };
    if !matches!(end, ProcessEnd::Exited(_)) {
        kill(&job, contained, child.pid, &child.process);
    }
    // Ferme l'objet de travail : `KILL_ON_JOB_CLOSE` termine les descendants encore vivants, et
    // leurs extrémités de tubes avec eux.
    drop(job);

    let grace = Instant::now() + DRAIN_GRACE;
    loop {
        let left = grace.saturating_duration_since(Instant::now());
        match chunks.recv_timeout(left) {
            Ok((stream, bytes)) => on_output(stream, &bytes),
            Err(_) => break,
        }
    }
    Ok(end)
}

fn drain(
    chunks: &mpsc::Receiver<(OutputStream, Vec<u8>)>,
    on_output: &mut dyn FnMut(OutputStream, &[u8]),
) {
    while let Ok((stream, bytes)) = chunks.try_recv() {
        on_output(stream, &bytes);
    }
}

fn spawn_reader(
    handle: OwnedHandle,
    stream: OutputStream,
    chunks: mpsc::Sender<(OutputStream, Vec<u8>)>,
) {
    // Fil détaché : il finit à la fermeture du tube (fin de tous les processus qui le tiennent).
    std::thread::spawn(move || {
        let mut pipe = File::from(handle);
        let mut buffer = vec![0u8; READ_CHUNK];
        loop {
            match pipe.read(&mut buffer) {
                // `File::read` rend 0 sur un tube cassé (`ERROR_BROKEN_PIPE`) : fin du flux.
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    if chunks.send((stream, buffer[..read].to_vec())).is_err() {
                        break;
                    }
                }
            }
        }
    });
}

/// Termine le processus et ses descendants, puis attend sa fin.
fn kill(job: &Job, contained: bool, pid: u32, process: &OwnedHandle) {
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
    // SAFETY : handle de processus valide pendant l'appel.
    unsafe { WaitForSingleObject(HANDLE(process.as_raw_handle()), KILL_WAIT_MS) };
}

/// Termine `root` et ses descendants (les plus profonds d'abord), d'après un instantané des
/// processus.
pub(crate) fn kill_tree(root: u32) {
    let mut targets = descendants(root, &process_list());
    targets.push(root);
    for pid in targets {
        // SAFETY : appel sans effet de bord sur notre mémoire ; le handle rendu est aussitôt confié à
        // `OwnedHandle`.
        let Ok(handle) = (unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }) else {
            continue;
        };
        // SAFETY : handle valide, possédé par nous seuls.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle.0) };
        // SAFETY : handle ouvert avec le droit `PROCESS_TERMINATE`.
        if let Err(error) =
            unsafe { TerminateProcess(HANDLE(handle.as_raw_handle()), KILLED_EXIT_CODE) }
        {
            tracing::warn!(pid, %error, "arrêt d'un processus impossible");
        }
    }
}

/// `(pid, pid du parent)` de tous les processus.
fn process_list() -> Vec<(u32, u32)> {
    // SAFETY : instantané des processus ; le handle rendu est aussitôt confié à `OwnedHandle`.
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return Vec::new();
    };
    // SAFETY : handle valide, possédé par nous seuls.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot.0) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut list = Vec::new();
    // SAFETY : instantané valide ; `entry.dwSize` renseigné comme l'exige l'API.
    let mut next = unsafe { Process32FirstW(HANDLE(snapshot.as_raw_handle()), &mut entry) };
    while next.is_ok() {
        list.push((entry.th32ProcessID, entry.th32ParentProcessID));
        // SAFETY : idem.
        next = unsafe { Process32NextW(HANDLE(snapshot.as_raw_handle()), &mut entry) };
    }
    list
}

fn exit_status(process: &OwnedHandle) -> Result<u32, SystemError> {
    let mut code = 0u32;
    // SAFETY : handle valide ; sortie locale.
    unsafe { GetExitCodeProcess(HANDLE(process.as_raw_handle()), &mut code) }
        .map_err(|error| SystemError::from_windows("GetExitCodeProcess", &error))?;
    Ok(code)
}

/// Objet de travail : ses processus meurent avec lui.
pub(crate) struct Job(OwnedHandle);

impl Job {
    pub(crate) fn create() -> Result<Self, SystemError> {
        // SAFETY : objet anonyme, attributs par défaut ; le handle rendu est aussitôt confié à
        // `OwnedHandle`.
        let handle = unsafe { CreateJobObjectW(None, PCWSTR::null()) }
            .map_err(|error| SystemError::from_windows("CreateJobObjectW", &error))?;
        // SAFETY : handle valide, possédé par nous seuls.
        let job = Self(unsafe { OwnedHandle::from_raw_handle(handle.0) });
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
        // SAFETY : structure locale de la taille annoncée.
        unsafe {
            SetInformationJobObject(
                job.raw(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        }
        .map_err(|error| SystemError::from_windows("SetInformationJobObject", &error))?;
        Ok(job)
    }

    pub(crate) fn raw(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }

    pub(crate) fn assign(&self, process: &OwnedHandle) -> Result<(), SystemError> {
        self.assign_raw(HANDLE(process.as_raw_handle()))
    }

    /// Comme [`Job::assign`], pour un handle détenu ailleurs (`std::process::Child`), valide
    /// pendant l'appel.
    pub(crate) fn assign_raw(&self, process: HANDLE) -> Result<(), SystemError> {
        // SAFETY : deux handles valides pendant l'appel.
        unsafe { AssignProcessToJobObject(self.raw(), process) }
            .map_err(|error| SystemError::from_windows("AssignProcessToJobObject", &error))
    }
}

/// Processus créé (suspendu) et extrémités de lecture de ses tubes.
struct Child {
    process: OwnedHandle,
    thread: OwnedHandle,
    pid: u32,
    stdout: OwnedHandle,
    stderr: OwnedHandle,
}

/// Tube anonyme dont seule l'extrémité destinée à l'enfant est héritable.
struct Pipe {
    read: OwnedHandle,
    write: OwnedHandle,
}

impl Pipe {
    fn new(child_reads: bool) -> Result<Self, SystemError> {
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: BOOL(1),
        };
        let mut read = HANDLE::default();
        let mut write = HANDLE::default();
        // SAFETY : sorties locales ; les deux handles sont aussitôt confiés à `OwnedHandle`.
        unsafe { CreatePipe(&mut read, &mut write, Some(&attributes), 0) }
            .map_err(|error| SystemError::from_windows("CreatePipe", &error))?;
        // SAFETY : handles valides, possédés par nous seuls.
        let pipe = unsafe {
            Self {
                read: OwnedHandle::from_raw_handle(read.0),
                write: OwnedHandle::from_raw_handle(write.0),
            }
        };
        let ours = if child_reads { &pipe.write } else { &pipe.read };
        // SAFETY : handle valide ; retire l'héritage de l'extrémité gardée par l'agent.
        unsafe {
            SetHandleInformation(
                HANDLE(ours.as_raw_handle()),
                HANDLE_FLAG_INHERIT.0,
                HANDLE_FLAGS(0),
            )
        }
        .map_err(|error| SystemError::from_windows("SetHandleInformation", &error))?;
        Ok(pipe)
    }
}

fn spawn(
    application: &str,
    command_line: &str,
    user: Option<&UserSession>,
    environment: Option<&[u16]>,
) -> Result<Child, SystemError> {
    let application = to_wide(application);
    let mut command_line = to_wide(command_line);
    let mut desktop = to_wide(USER_DESKTOP);

    let _guard = SPAWN_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let stdin = Pipe::new(true)?;
    let stdout = Pipe::new(false)?;
    let stderr = Pipe::new(false)?;
    let mut startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESTDHANDLES,
        hStdInput: HANDLE(stdin.read.as_raw_handle()),
        hStdOutput: HANDLE(stdout.write.as_raw_handle()),
        hStdError: HANDLE(stderr.write.as_raw_handle()),
        ..Default::default()
    };
    let flags = CREATE_SUSPENDED | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT;
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY : chaînes terminées par un zéro et vivantes pendant l'appel (la ligne de commande est un
    // tampon modifiable, comme l'exige l'API) ; handles des tubes valides ; sorties locales.
    let created = unsafe {
        match user {
            None => CreateProcessW(
                PCWSTR::from_raw(application.as_ptr()),
                Some(PWSTR::from_raw(command_line.as_mut_ptr())),
                None,
                None,
                true,
                flags,
                environment.map(|block| block.as_ptr().cast::<core::ffi::c_void>()),
                PCWSTR::null(),
                &startup,
                &mut info,
            ),
            Some(user) => {
                startup.lpDesktop = PWSTR::from_raw(desktop.as_mut_ptr());
                CreateProcessAsUserW(
                    Some(HANDLE(user.token.as_raw_handle())),
                    PCWSTR::from_raw(application.as_ptr()),
                    Some(PWSTR::from_raw(command_line.as_mut_ptr())),
                    None,
                    None,
                    true,
                    flags,
                    Some(environment.map_or(user.environment.as_ptr(), |block| {
                        block.as_ptr().cast::<core::ffi::c_void>()
                    })),
                    PCWSTR::null(),
                    &startup,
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
    // Les extrémités de l'enfant sont fermées ici (fin de portée de `stdin`, `stdout.write`,
    // `stderr.write`) : seul l'enfant les tient, la lecture verra la fin du flux à sa sortie.
    drop(stdin);
    // SAFETY : handles rendus par CreateProcess*, possédés par nous seuls.
    let (process, thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(info.hProcess.0),
            OwnedHandle::from_raw_handle(info.hThread.0),
        )
    };
    Ok(Child {
        process,
        thread,
        pid: info.dwProcessId,
        stdout: stdout.read,
        stderr: stderr.read,
    })
}

/// Assistant lancé dans la session de l'utilisateur (icône des sessions) : processus et nos
/// extrémités de ses trois tubes.
pub struct UserHelper {
    pub process: OwnedHandle,
    pub stdin: File,
    pub stdout: File,
    pub stderr: File,
}

/// Identité de la session interactive (SID de son utilisateur), `None` si personne n'est
/// connecté : un changement relance l'assistant de l'icône.
pub fn console_user_key() -> Option<String> {
    UserSession::open().ok().map(|user| user.sid)
}

/// Lance `program` avec la ligne de commande `command_line` sous le compte de l'utilisateur de la
/// session interactive, sur son bureau (`winsta0\default`), sans fenêtre de console, avec ses
/// tubes standard (entrée comprise). Le processus démarre aussitôt.
pub fn spawn_user_helper(program: &Path, command_line: &str) -> Result<UserHelper, SystemError> {
    let user =
        UserSession::open().map_err(|reason| SystemError::other("WTSQueryUserToken", reason))?;
    let application = to_wide(&program.to_string_lossy());
    let mut command_line = to_wide(command_line);
    let mut desktop = to_wide(USER_DESKTOP);

    let _guard = SPAWN_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let stdin = Pipe::new(true)?;
    let stdout = Pipe::new(false)?;
    let stderr = Pipe::new(false)?;
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESTDHANDLES,
        hStdInput: HANDLE(stdin.read.as_raw_handle()),
        hStdOutput: HANDLE(stdout.write.as_raw_handle()),
        hStdError: HANDLE(stderr.write.as_raw_handle()),
        lpDesktop: PWSTR::from_raw(desktop.as_mut_ptr()),
        ..Default::default()
    };
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY : chaînes terminées par un zéro et vivantes pendant l'appel (ligne de commande
    // modifiable) ; jeton et bloc d'environnement de l'utilisateur valides ; handles des tubes
    // valides, seules leurs extrémités destinées à l'enfant sont héritables.
    unsafe {
        CreateProcessAsUserW(
            Some(HANDLE(user.token.as_raw_handle())),
            PCWSTR::from_raw(application.as_ptr()),
            Some(PWSTR::from_raw(command_line.as_mut_ptr())),
            None,
            None,
            true,
            CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
            Some(user.environment()),
            PCWSTR::null(),
            &startup,
            &mut info,
        )
    }
    .map_err(|error| SystemError::from_windows("CreateProcessAsUserW", &error))?;
    // SAFETY : handles rendus par CreateProcessAsUserW, possédés par nous seuls.
    let (process, thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(info.hProcess.0),
            OwnedHandle::from_raw_handle(info.hThread.0),
        )
    };
    drop(thread);
    // Les extrémités de l'enfant sont fermées ici : seul l'enfant les tient.
    Ok(UserHelper {
        process,
        stdin: File::from(stdin.write),
        stdout: File::from(stdout.read),
        stderr: File::from(stderr.read),
    })
}

/// Attend la fin de `process` (bloquant).
pub fn wait_process(process: &OwnedHandle) {
    // SAFETY : handle de processus valide pendant l'appel.
    unsafe { WaitForSingleObject(HANDLE(process.as_raw_handle()), u32::MAX) };
}

/// Termine `process`.
pub fn terminate_process(process: &OwnedHandle) -> Result<(), SystemError> {
    // SAFETY : handle de processus valide (droit PROCESS_TERMINATE : créé par nous).
    unsafe { TerminateProcess(HANDLE(process.as_raw_handle()), 1) }
        .map_err(|error| SystemError::from_windows("TerminateProcess", &error))
}

/// Session de l'utilisateur connecté : jeton, SID et environnement.
pub(crate) struct UserSession {
    pub(crate) token: OwnedHandle,
    sid: String,
    environment: EnvironmentBlock,
}

impl UserSession {
    /// Session de la console si un utilisateur y est connecté, sinon la première session active
    /// (bureau à distance). Échec explicite si personne n'est connecté.
    pub(crate) fn open() -> Result<Self, String> {
        let token = user_token().ok_or_else(|| {
            "aucun utilisateur connecté à une session interactive : exécution en tant \
             qu'utilisateur connecté impossible"
                .to_owned()
        })?;
        let sid = token_sid(&token).map_err(|error| error.to_string())?;
        let environment = EnvironmentBlock::for_token(&token).map_err(|error| error.to_string())?;
        Ok(Self {
            token,
            sid,
            environment,
        })
    }
}

fn user_token() -> Option<OwnedHandle> {
    // SAFETY : fonction sans paramètre.
    let console = unsafe { WTSGetActiveConsoleSessionId() };
    if console != u32::MAX
        && let Some(token) = session_token(console)
    {
        return Some(token);
    }
    active_sessions().into_iter().find_map(session_token)
}

fn session_token(session: u32) -> Option<OwnedHandle> {
    let mut token = HANDLE::default();
    // SAFETY : sortie locale ; le service tourne en `SYSTEM` (privilège `SeTcbPrivilege`). Le handle
    // rendu est aussitôt confié à `OwnedHandle`.
    unsafe { WTSQueryUserToken(session, &mut token) }.ok()?;
    // SAFETY : handle valide, possédé par nous seuls.
    Some(unsafe { OwnedHandle::from_raw_handle(token.0) })
}

/// Identifiants des sessions à l'état actif.
pub(crate) fn active_sessions() -> Vec<u32> {
    sessions()
        .into_iter()
        .filter(|(_, active)| *active)
        .map(|(id, _)| id)
        .collect()
}

/// Sessions du poste : `(identifiant, active)`.
pub(crate) fn sessions() -> Vec<(u32, bool)> {
    try_sessions().unwrap_or_default()
}

/// Comme [`sessions`], avec l'erreur du système si l'énumération échoue.
pub(crate) fn try_sessions() -> Result<Vec<(u32, bool)>, SystemError> {
    let mut list: *mut WTS_SESSION_INFOW = std::ptr::null_mut();
    let mut count = 0u32;
    // SAFETY : sorties locales ; le tableau rendu est libéré par `WTSFreeMemory` ci-dessous.
    unsafe { WTSEnumerateSessionsW(Some(WTS_CURRENT_SERVER_HANDLE), 0, 1, &mut list, &mut count) }
        .map_err(|error| SystemError::from_windows("WTSEnumerateSessionsW", &error))?;
    if list.is_null() {
        return Ok(Vec::new());
    }
    // SAFETY : tableau de `count` éléments rendu par le système, valide jusqu'à sa libération.
    let entries = unsafe { std::slice::from_raw_parts(list, count as usize) };
    let result = entries
        .iter()
        .map(|entry| (entry.SessionId, entry.State == WTSActive))
        .collect();
    // SAFETY : tableau alloué par WTSEnumerateSessionsW, libéré une seule fois.
    unsafe { WTSFreeMemory(list.cast()) };
    Ok(result)
}

fn token_sid(token: &OwnedHandle) -> Result<String, SystemError> {
    let mut needed = 0u32;
    // SAFETY : premier appel pour connaître la taille (échec attendu).
    let sizing = unsafe {
        GetTokenInformation(
            HANDLE(token.as_raw_handle()),
            TokenUser,
            None,
            0,
            &mut needed,
        )
    };
    if needed == 0 {
        return Err(match sizing {
            Err(error) => SystemError::from_windows("GetTokenInformation", &error),
            Ok(()) => SystemError::other("GetTokenInformation", "taille nulle"),
        });
    }
    // Tampon aligné sur 8 octets pour la structure `TOKEN_USER`.
    let mut buffer = vec![0u64; (needed as usize).div_ceil(8)];
    // SAFETY : tampon d'au moins `needed` octets.
    unsafe {
        GetTokenInformation(
            HANDLE(token.as_raw_handle()),
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            needed,
            &mut needed,
        )
    }
    .map_err(|error| SystemError::from_windows("GetTokenInformation", &error))?;
    // SAFETY : le tampon contient une structure TOKEN_USER valide, alignée.
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    let mut text = PWSTR::null();
    // SAFETY : SID valide (dans `buffer`) ; la chaîne rendue est libérée par `LocalFree` (Owned).
    unsafe { ConvertSidToStringSidW(user.User.Sid, &mut text) }
        .map_err(|error| SystemError::from_windows("ConvertSidToStringSidW", &error))?;
    // SAFETY : chaîne allouée par LocalAlloc, confiée à `Owned` qui la libère.
    let _owned = unsafe { Owned::new(HLOCAL(text.0.cast())) };
    // SAFETY : chaîne terminée par un zéro, valide jusqu'à la libération par `_owned`.
    let sid = unsafe { text.to_string() }
        .map_err(|_| SystemError::other("ConvertSidToStringSidW", "SID non UTF-16"))?;
    Ok(sid)
}

/// Bloc d'environnement de l'utilisateur, libéré par `DestroyEnvironmentBlock`.
struct EnvironmentBlock(*mut core::ffi::c_void);

impl UserSession {
    /// Bloc d'environnement de l'utilisateur, pour `CreateProcessAsUserW`.
    pub(crate) fn environment(&self) -> *const core::ffi::c_void {
        self.environment.as_ptr()
    }
}

impl EnvironmentBlock {
    fn for_token(token: &OwnedHandle) -> Result<Self, SystemError> {
        let mut block: *mut core::ffi::c_void = std::ptr::null_mut();
        // SAFETY : jeton valide ; le bloc rendu est confié à `Self` (libéré dans `Drop`).
        unsafe { CreateEnvironmentBlock(&mut block, Some(HANDLE(token.as_raw_handle())), false) }
            .map_err(|error| SystemError::from_windows("CreateEnvironmentBlock", &error))?;
        Ok(Self(block))
    }

    fn as_ptr(&self) -> *const core::ffi::c_void {
        self.0.cast_const()
    }

    /// Entrées `nom=valeur` du bloc.
    fn entries(&self) -> Vec<Vec<u16>> {
        let start = self.0.cast::<u16>().cast_const();
        let mut len = 0usize;
        // SAFETY : bloc rendu par CreateEnvironmentBlock, vivant tant que `self` : une suite de
        // chaînes UTF-16 terminées par un zéro, close par une chaîne vide (deux zéros de suite).
        // On ne lit que jusqu'à ces deux zéros.
        unsafe {
            while !(*start.add(len) == 0 && (len == 0 || *start.add(len - 1) == 0)) {
                len += 1;
            }
            environment::split_block(std::slice::from_raw_parts(start, len + 1))
        }
    }
}

impl Drop for EnvironmentBlock {
    fn drop(&mut self) {
        // SAFETY : bloc rendu par CreateEnvironmentBlock, libéré une seule fois.
        if let Err(error) = unsafe { DestroyEnvironmentBlock(self.0.cast_const()) } {
            tracing::warn!(%error, "bloc d'environnement non libéré");
        }
    }
}

// SAFETY : le bloc n'est lu que par CreateProcessAsUserW, sur le fil qui le possède.
unsafe impl Send for EnvironmentBlock {}

/// `C:\Windows\System32`.
pub(crate) fn system_directory() -> Result<String, SystemError> {
    let mut buffer = vec![0u16; 260];
    // SAFETY : tampon local de la taille annoncée.
    let len = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if len == 0 || len >= buffer.len() {
        return Err(SystemError::last("GetSystemDirectoryW"));
    }
    Ok(from_wide(&buffer[..len]))
}

/// Script temporaire, supprimé en fin d'exécution.
struct ScriptFile {
    path: PathBuf,
}

/// Compteur des noms de fichiers temporaires (unicité dans le processus ; `CREATE_NEW` garantit
/// qu'aucun fichier existant n'est réutilisé).
static NEXT_SCRIPT: AtomicU64 = AtomicU64::new(0);

impl ScriptFile {
    fn create(
        request: &ExecRequest<'_>,
        interpreter: Interpreter,
        reader_sid: Option<&str>,
    ) -> Result<Self, SystemError> {
        use std::io::Write;
        let dir = Path::new(crate::DATA_DIR).join("jobs");
        acl::ensure_private_dir(&dir)?;
        let unique = (OffsetDateTime::now_utc().unix_timestamp_nanos() as u64)
            ^ NEXT_SCRIPT.fetch_add(1, Ordering::Relaxed).rotate_left(48);
        let path = dir.join(script_file_name(request.label, unique, interpreter));
        let descriptor = sddl::private_file(reader_sid)
            .map_err(|error| SystemError::other("sddl", error.to_string()))?;
        let mut file = acl::create_file(&path, &descriptor)?;
        let script = Self { path };
        file.write_all(&interpreter.encode_script(request.script))
            .and_then(|()| file.sync_all())
            .map_err(|error| acl::io_error("WriteFile", &error))?;
        Ok(script)
    }
}

impl Drop for ScriptFile {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_file(&self.path) {
            tracing::warn!(%error, path = %self.path.display(), "script temporaire non supprimé");
        }
    }
}
