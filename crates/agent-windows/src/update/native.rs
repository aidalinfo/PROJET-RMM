//! Appels système de l'auto-mise à jour (Windows) : chemin du binaire du service, candidat dans un
//! objet de travail.

use std::ffi::OsString;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::TerminateJobObject;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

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
