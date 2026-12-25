//! Auto-mise à jour sous Windows : branche la bascule par le chemin du binaire du service et le
//! lanceur en objet de travail de `rmm-agent-windows` sur les traits de `rmm-agent`.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rmm_agent::download::Downloader;
use rmm_agent::update::{
    BinarySwitch, ChildLauncher, ChildProcess, CommitRecord, FsOps, PROBATION_MARKER_ENV, RealFs,
    SignaturePolicy, Updater, UpdaterConfig, probation_args,
};
use rmm_agent_windows::update::{ImageSwitch, JobChild, ScmImage, Swap, spawn_in_job};

/// Bascule par le chemin du binaire du service (et gardien du retour arrière, voir
/// `ImageSwitch::commit`).
pub(crate) struct WindowsSwitch(ImageSwitch<ScmImage>);

impl WindowsSwitch {
    /// `running` : binaire du processus en cours.
    pub(crate) fn new(running: PathBuf) -> Self {
        Self(ImageSwitch::new(running, ScmImage))
    }
}

pub(crate) fn swap(record: &CommitRecord) -> Swap {
    Swap {
        current: record.current.clone(),
        previous: record.previous.clone(),
    }
}

impl BinarySwitch for WindowsSwitch {
    fn staging_path(&self, version: &str) -> PathBuf {
        self.0.staging_path(version)
    }

    fn plan(&self, staged: &Path) -> CommitRecord {
        let swap = self.0.plan(staged);
        CommitRecord {
            current: swap.current,
            previous: swap.previous,
            previous_sha256: None,
        }
    }

    /// L'ancien binaire est celui en cours : il reste à sa place après la bascule.
    fn rollback_image(&self, record: &CommitRecord) -> PathBuf {
        record.previous.clone()
    }

    /// Le nouvel agent tourne depuis le candidat : `plan` ne redonne pas la bascule écrite par
    /// l'ancien, la règle de `ImageSwitch::accepts` la vérifie.
    fn accepts(&self, staged: &Path, record: &CommitRecord) -> bool {
        self.0.accepts(staged, &swap(record))
    }

    fn commit(&self, record: &CommitRecord, _staged: &Path) -> io::Result<()> {
        self.0.commit(&swap(record))
    }

    fn restore(&self, record: &CommitRecord) -> io::Result<()> {
        self.0.restore(&swap(record))
    }

    fn finalize(&self, _record: &CommitRecord) -> io::Result<()> {
        self.0.finalize()
    }

    fn discard(&self, staged: &Path, _record: Option<&CommitRecord>) -> io::Result<()> {
        self.0.discard(staged)
    }

    fn discard_stale(&self) -> io::Result<()> {
        self.0.discard_stale()
    }
}

/// Candidat lancé dans un objet de travail.
struct JobLauncher;

struct JobProcess(JobChild);

impl ChildLauncher for JobLauncher {
    fn spawn(
        &self,
        program: &Path,
        args: &[OsString],
        marker: &Path,
    ) -> io::Result<Box<dyn ChildProcess>> {
        let child = spawn_in_job(program, args, (PROBATION_MARKER_ENV, marker))
            .map_err(io::Error::other)?;
        Ok(Box::new(JobProcess(child)))
    }
}

impl ChildProcess for JobProcess {
    fn try_wait(&mut self) -> io::Result<Option<String>> {
        self.0.try_wait()
    }

    /// Pas d'arrêt poli sous Windows (le candidat n'a pas de console) : l'objet de travail est
    /// terminé.
    fn request_stop(&mut self) {
        self.0.kill();
    }

    fn kill(&mut self) {
        self.0.kill();
    }
}

/// Auto-mise à jour du service : candidat déposé à côté du binaire en cours, essayé avec la même
/// configuration.
pub fn updater(
    state_dir: PathBuf,
    config_path: &Path,
    downloader: Downloader,
) -> Result<Updater, String> {
    let running = std::env::current_exe()
        .map_err(|error| format!("chemin du binaire en cours illisible : {error}"))?;
    let ops: Arc<dyn FsOps> = Arc::new(RealFs);
    Ok(Updater::new(UpdaterConfig {
        state_dir,
        downloader,
        switch: Arc::new(WindowsSwitch::new(running)),
        launcher: Arc::new(JobLauncher),
        child_args: probation_args(config_path),
        current_version: rmm_agent::AGENT_VERSION.to_owned(),
        ops,
        signature: SignaturePolicy::embedded(),
    }))
}
