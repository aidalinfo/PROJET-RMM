//! Appels système de l'auto-mise à jour (Windows) : chemin du binaire du service, gardien du
//! retour arrière, candidat dans un objet de travail.

use std::ffi::OsString;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::JobObjects::TerminateJobObject;
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::core::PWSTR;

use super::ImageStore;
use crate::SystemError;
use crate::exec::Job;
use crate::service;

/// Code de sortie imposé au candidat arrêté par l'ancien agent.
const STOPPED_EXIT_CODE: u32 = 1;

/// Chemin du binaire enregistré dans le gestionnaire de services.
#[derive(Debug, Clone, Copy, Default)]
pub struct ScmImage;

impl ImageStore for ScmImage {
    fn set_image(&self, executable: &Path) -> io::Result<()> {
        service::set_executable(executable).map_err(io::Error::other)
    }

    fn image(&self) -> io::Result<PathBuf> {
        service::executable().map_err(io::Error::other)
    }

    fn arm_guard(&self, fallback: &Path) -> io::Result<()> {
        service::arm_recovery(fallback).map_err(io::Error::other)
    }

    fn start_guard(&self) -> io::Result<()> {
        service::start_recovery().map_err(io::Error::other)
    }

    fn disarm_guard(&self) -> io::Result<()> {
        service::disarm_recovery().map_err(io::Error::other)
    }
}

/// Termine les processus dont le binaire est `executable` (le nouvel agent figé avant ou après le
/// SCM, que la restauration remplace). Rend leur nombre. Les autres processus ne sont pas touchés.
pub fn kill_processes_of(executable: &Path) -> usize {
    let mut killed = 0;
    for pid in process_ids() {
        if pid == std::process::id() || pid == 0 {
            continue;
        }
        let Some(image) = process_image(pid) else {
            continue;
        };
        if super::same_path(&image, executable) {
            tracing::warn!(pid, binary = %executable.display(), "processus du binaire remplacé terminé");
            crate::exec::kill_tree(pid);
            killed += 1;
        }
    }
    killed
}

/// Identifiants de tous les processus (instantané).
fn process_ids() -> Vec<u32> {
    // SAFETY : instantané des processus ; le handle rendu est aussitôt confié à `OwnedHandle`.
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return Vec::new();
    };
    // SAFETY : handle valide, possédé par nous seuls.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot.0) };
    let raw = HANDLE(snapshot.as_raw_handle());
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut pids = Vec::new();
    // SAFETY : `entry` initialisée avec sa taille, handle d'instantané valide.
    let mut more = unsafe { Process32FirstW(raw, &mut entry) }.is_ok();
    while more {
        pids.push(entry.th32ProcessID);
        // SAFETY : idem.
        more = unsafe { Process32NextW(raw, &mut entry) }.is_ok();
    }
    pids
}

/// Chemin complet du binaire du processus `pid`, s'il est lisible.
fn process_image(pid: u32) -> Option<PathBuf> {
    // SAFETY : appel sans effet de bord sur notre mémoire ; le handle rendu est aussitôt confié à
    // `OwnedHandle`.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    // SAFETY : handle valide, possédé par nous seuls.
    let handle = unsafe { OwnedHandle::from_raw_handle(handle.0) };
    let mut buffer = vec![0u16; 32 * 1024];
    let mut length = u32::try_from(buffer.len()).ok()?;
    // SAFETY : tampon de `length` caractères, handle ouvert avec le droit de lecture limitée.
    unsafe {
        QueryFullProcessImageNameW(
            HANDLE(handle.as_raw_handle()),
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
    }
    .ok()?;
    let length = usize::try_from(length).ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(
        buffer.get(..length)?,
    )))
}

/// Candidat lancé dans un objet de travail à fermeture fatale.
pub struct JobChild {
    child: Child,
    job: Job,
}

/// Lance `program args…` (sans fenêtre, entrée fermée) avec `env`, dans un nouvel objet de travail :
/// le tuer emporte tous ses descendants.
pub fn spawn_in_job(
    program: &Path,
    args: &[OsString],
    env: (&str, &Path),
) -> Result<JobChild, SystemError> {
    let job = Job::create()?;
    let child = Command::new(program)
        .args(args)
        .env(env.0, env.1)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .map_err(|error| SystemError::other("CreateProcessW", error.to_string()))?;
    let mut child = JobChild { child, job };
    let process = HANDLE(child.child.as_raw_handle());
    if let Err(error) = child.job.assign_raw(process) {
        // Hors de l'objet de travail, l'enfant ne pourrait pas être arrêté avec ses descendants.
        child.kill();
        return Err(error);
    }
    Ok(child)
}

impl JobChild {
    /// `Some(description)` si le processus est terminé.
    pub fn try_wait(&mut self) -> io::Result<Option<String>> {
        Ok(self.child.try_wait()?.map(|status| status.to_string()))
    }

    /// Termine l'objet de travail (le candidat et ses descendants).
    pub fn kill(&mut self) {
        // SAFETY : handle de l'objet de travail valide tant que `self` vit.
        if let Err(error) = unsafe { TerminateJobObject(self.job.raw(), STOPPED_EXIT_CODE) } {
            let error = SystemError::from_windows("TerminateJobObject", &error);
            tracing::warn!(%error, "objet de travail du candidat non terminé : arrêt du seul processus");
            if let Err(error) = self.child.kill() {
                tracing::warn!(%error, "candidat non arrêté");
            }
        }
    }
}
