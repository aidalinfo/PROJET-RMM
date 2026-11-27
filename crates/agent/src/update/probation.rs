//! Période d'essai du nouveau binaire, sous la surveillance de l'ancien agent.
//!
//! L'ancien agent (qui garde le service et le chemin de démarrage) lance le candidat comme
//! **processus enfant**, avec la même configuration et la variable
//! [`super::PROBATION_MARKER_ENV`] qui désigne un fichier témoin. Le candidat y écrit sa version
//! après sa première poignée de main réussie. L'essai finit :
//! - en succès dès que le témoin porte la version attendue ;
//! - en échec si l'enfant s'arrête avant (plantage, erreur de démarrage : échec immédiat, sans
//!   attendre le délai) ou si le délai passe sans témoin ;
//! - interrompu si l'agent lui-même s'arrête.
//!
//! Dans tous les cas l'enfant et ses descendants sont arrêtés à la fin de l'essai. Le temps est
//! celui de tokio : les tests le figent et l'avancent ([`tokio::time::pause`]).

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// Pas de la surveillance.
pub const POLL: Duration = Duration::from_millis(200);
/// Délai laissé à l'enfant pour s'arrêter proprement avant d'être tué.
pub const STOP_GRACE: Duration = Duration::from_secs(5);

/// Lance le candidat.
pub trait ChildLauncher: Send + Sync {
    /// Lance `program args…` avec la variable du témoin posée sur `marker`.
    fn spawn(
        &self,
        program: &Path,
        args: &[OsString],
        marker: &Path,
    ) -> io::Result<Box<dyn ChildProcess>>;
}

/// Processus candidat en cours.
pub trait ChildProcess: Send {
    /// `Some(description de la fin)` si le processus est terminé.
    fn try_wait(&mut self) -> io::Result<Option<String>>;
    /// Demande l'arrêt propre du processus et de ses descendants.
    fn request_stop(&mut self);
    /// Tue le processus et ses descendants.
    fn kill(&mut self);
}

/// Issue d'un essai.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Le candidat a réussi sa poignée de main.
    Connected,
    /// Le candidat a échoué ; la cause est lisible et sans donnée sensible.
    Failed(String),
    /// L'agent s'arrête : essai abandonné.
    Interrupted,
}

/// Paramètres d'un essai.
pub struct Trial<'a> {
    pub launcher: &'a dyn ChildLauncher,
    pub program: &'a Path,
    pub args: &'a [OsString],
    pub marker: &'a Path,
    pub expected_version: &'a str,
    pub deadline: Duration,
}

/// Vrai si le témoin existe et porte `version`.
fn marker_reached(marker: &Path, version: &str) -> bool {
    std::fs::read_to_string(marker).is_ok_and(|text| text.trim() == version)
}

fn remove_marker(marker: &Path) {
    if let Err(error) = std::fs::remove_file(marker)
        && error.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!(path = %marker.display(), %error, "témoin de période d'essai non supprimé");
    }
}

/// Fait tourner l'essai jusqu'à son issue.
pub async fn run(trial: Trial<'_>, shutdown: &CancellationToken) -> Outcome {
    remove_marker(trial.marker);
    let mut child = match trial
        .launcher
        .spawn(trial.program, trial.args, trial.marker)
    {
        Ok(child) => child,
        Err(error) => {
            return Outcome::Failed(format!("lancement du nouvel agent impossible : {error}"));
        }
    };
    tracing::info!(
        version = trial.expected_version,
        deadline_secs = trial.deadline.as_secs(),
        "période d'essai du nouvel agent"
    );
    let deadline = Instant::now() + trial.deadline;
    let outcome = loop {
        if marker_reached(trial.marker, trial.expected_version) {
            break Outcome::Connected;
        }
        match child.try_wait() {
            Ok(Some(end)) => {
                break Outcome::Failed(format!(
                    "le nouvel agent s'est arrêté avant de se connecter ({end})"
                ));
            }
            Ok(None) => {}
            Err(error) => tracing::warn!(%error, "état du nouvel agent illisible"),
        }
        if Instant::now() >= deadline {
            break Outcome::Failed(format!(
                "le nouvel agent ne s'est pas connecté dans le délai ({} s)",
                trial.deadline.as_secs()
            ));
        }
        tokio::select! {
            () = shutdown.cancelled() => break Outcome::Interrupted,
            () = tokio::time::sleep(POLL.min(deadline.saturating_duration_since(Instant::now()))) => {}
        }
    };
    stop(child.as_mut()).await;
    remove_marker(trial.marker);
    outcome
}

/// Arrête l'enfant : demande polie, puis mise à mort après [`STOP_GRACE`].
async fn stop(child: &mut dyn ChildProcess) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    child.request_stop();
    let deadline = Instant::now() + STOP_GRACE;
    while Instant::now() < deadline {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        tokio::time::sleep(POLL).await;
    }
    tracing::warn!("le nouvel agent ne s'arrête pas : il est tué");
    child.kill();
    for _ in 0..10 {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        tokio::time::sleep(POLL).await;
    }
    tracing::warn!("fin du nouvel agent non constatée après sa mise à mort");
}

/// Chemin du témoin dans le répertoire d'état.
pub fn marker_path(state_dir: &Path) -> PathBuf {
    state_dir.join(super::MARKER_FILE)
}

#[cfg(unix)]
pub use unix::UnixLauncher;

#[cfg(unix)]
mod unix {
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command, Stdio};

    use nix::sys::signal::{Signal, killpg};
    use nix::unistd::Pid;

    use super::*;

    /// Lance le candidat dans son propre groupe de processus, pour l'arrêter avec ses descendants.
    #[derive(Debug, Clone, Copy, Default)]
    pub struct UnixLauncher;

    struct UnixChild {
        child: Child,
    }

    impl ChildLauncher for UnixLauncher {
        fn spawn(
            &self,
            program: &Path,
            args: &[OsString],
            marker: &Path,
        ) -> io::Result<Box<dyn ChildProcess>> {
            let mut attempt = 0;
            loop {
                let spawned = Command::new(program)
                    .args(args)
                    .env(super::super::PROBATION_MARKER_ENV, marker)
                    .stdin(Stdio::null())
                    .process_group(0)
                    .spawn();
                match spawned {
                    Ok(child) => return Ok(Box::new(UnixChild { child })),
                    // Fichier encore ouvert en écriture par un processus en cours de `fork` (le
                    // descripteur est fermé à son `exec`) : on réessaie brièvement.
                    Err(error)
                        if error.raw_os_error() == Some(libc::ETXTBSY)
                            && attempt < SPAWN_RETRIES =>
                    {
                        attempt += 1;
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    Err(error) => return Err(error),
                }
            }
        }
    }

    /// Nouvelles tentatives de lancement sur `ETXTBSY`.
    const SPAWN_RETRIES: u32 = 5;

    impl UnixChild {
        fn signal(&self, signal: Signal) {
            let Ok(pid) = i32::try_from(self.child.id()) else {
                return;
            };
            if let Err(error) = killpg(Pid::from_raw(pid), signal) {
                tracing::debug!(%error, ?signal, "signal au groupe du nouvel agent non remis");
            }
        }
    }

    impl ChildProcess for UnixChild {
        fn try_wait(&mut self) -> io::Result<Option<String>> {
            Ok(self.child.try_wait()?.map(|status| status.to_string()))
        }

        fn request_stop(&mut self) {
            self.signal(Signal::SIGTERM);
        }

        fn kill(&mut self) {
            self.signal(Signal::SIGKILL);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// Comportement scripté d'un faux candidat, relatif au lancement (temps de tokio).
    #[derive(Debug, Clone, Default)]
    pub(crate) struct Script {
        /// Écrit le témoin (avec cette version) après ce délai.
        pub(crate) connects_after: Option<(Duration, String)>,
        /// S'arrête seul après ce délai.
        pub(crate) exits_after: Option<Duration>,
        /// Ignore la demande d'arrêt poli.
        pub(crate) ignores_stop: bool,
    }

    /// Ce que le faux lanceur a observé.
    #[derive(Debug, Default)]
    pub(crate) struct Seen {
        pub(crate) spawned: Vec<(PathBuf, Vec<OsString>, PathBuf)>,
        pub(crate) stop_requested: bool,
        pub(crate) killed: bool,
    }

    pub(crate) struct FakeLauncher {
        pub(crate) script: Script,
        pub(crate) seen: Arc<Mutex<Seen>>,
        pub(crate) fail_spawn: bool,
    }

    impl FakeLauncher {
        pub(crate) fn new(script: Script) -> Self {
            Self {
                script,
                seen: Arc::default(),
                fail_spawn: false,
            }
        }
    }

    struct FakeChild {
        script: Script,
        started: Instant,
        marker: PathBuf,
        seen: Arc<Mutex<Seen>>,
        ended: bool,
    }

    impl ChildLauncher for FakeLauncher {
        fn spawn(
            &self,
            program: &Path,
            args: &[OsString],
            marker: &Path,
        ) -> io::Result<Box<dyn ChildProcess>> {
            if self.fail_spawn {
                return Err(io::Error::new(io::ErrorKind::NotFound, "binaire absent"));
            }
            self.seen.lock().expect("verrou").spawned.push((
                program.to_owned(),
                args.to_vec(),
                marker.to_owned(),
            ));
            Ok(Box::new(FakeChild {
                script: self.script.clone(),
                started: Instant::now(),
                marker: marker.to_owned(),
                seen: Arc::clone(&self.seen),
                ended: false,
            }))
        }
    }

    impl ChildProcess for FakeChild {
        fn try_wait(&mut self) -> io::Result<Option<String>> {
            if self.ended {
                return Ok(Some("arrêté".into()));
            }
            let elapsed = self.started.elapsed();
            if let Some((after, version)) = &self.script.connects_after
                && elapsed >= *after
                && !self.marker.exists()
            {
                std::fs::write(&self.marker, version)?;
            }
            if self
                .script
                .exits_after
                .is_some_and(|after| elapsed >= after)
            {
                self.ended = true;
                return Ok(Some("code de sortie : 3".into()));
            }
            Ok(None)
        }

        fn request_stop(&mut self) {
            self.seen.lock().expect("verrou").stop_requested = true;
            if !self.script.ignores_stop {
                self.ended = true;
            }
        }

        fn kill(&mut self) {
            self.seen.lock().expect("verrou").killed = true;
            self.ended = true;
        }
    }

    async fn trial(
        launcher: &FakeLauncher,
        marker: &Path,
        deadline: Duration,
        shutdown: &CancellationToken,
    ) -> (Outcome, Duration) {
        let started = Instant::now();
        let args = vec![OsString::from("run")];
        let outcome = run(
            Trial {
                launcher,
                program: Path::new("/opt/rmm-agent.new"),
                args: &args,
                marker,
                expected_version: "0.3.0",
                deadline,
            },
            shutdown,
        )
        .await;
        (outcome, started.elapsed())
    }

    #[tokio::test(start_paused = true)]
    async fn un_candidat_qui_se_connecte_reussit_son_essai_puis_est_arrete() {
        let dir = tempfile::tempdir().expect("répertoire");
        let marker = marker_path(dir.path());
        let launcher = FakeLauncher::new(Script {
            connects_after: Some((Duration::from_secs(3), "0.3.0".into())),
            ..Script::default()
        });
        let (outcome, elapsed) = trial(
            &launcher,
            &marker,
            Duration::from_secs(60),
            &CancellationToken::new(),
        )
        .await;
        assert_eq!(outcome, Outcome::Connected);
        assert!(elapsed < Duration::from_secs(4), "{elapsed:?}");
        let seen = launcher.seen.lock().expect("verrou");
        assert_eq!(seen.spawned.len(), 1);
        assert_eq!(seen.spawned[0].0, Path::new("/opt/rmm-agent.new"));
        assert_eq!(seen.spawned[0].2, marker);
        assert!(seen.stop_requested, "l'enfant est arrêté après l'essai");
        assert!(!marker.exists(), "le témoin est effacé");
    }

    #[tokio::test(start_paused = true)]
    async fn un_candidat_muet_echoue_au_delai_exact() {
        let dir = tempfile::tempdir().expect("répertoire");
        let marker = marker_path(dir.path());
        let launcher = FakeLauncher::new(Script::default());
        let (outcome, elapsed) = trial(
            &launcher,
            &marker,
            Duration::from_secs(90),
            &CancellationToken::new(),
        )
        .await;
        assert!(
            matches!(&outcome, Outcome::Failed(reason) if reason.contains("délai")),
            "{outcome:?}"
        );
        assert!(elapsed >= Duration::from_secs(90), "{elapsed:?}");
        assert!(elapsed < Duration::from_secs(90) + POLL, "{elapsed:?}");
        assert!(launcher.seen.lock().expect("verrou").stop_requested);
    }

    #[tokio::test(start_paused = true)]
    async fn un_candidat_qui_plante_echoue_sans_attendre_le_delai() {
        let dir = tempfile::tempdir().expect("répertoire");
        let marker = marker_path(dir.path());
        let launcher = FakeLauncher::new(Script {
            exits_after: Some(Duration::from_secs(1)),
            ..Script::default()
        });
        let (outcome, elapsed) = trial(
            &launcher,
            &marker,
            Duration::from_secs(600),
            &CancellationToken::new(),
        )
        .await;
        assert!(
            matches!(&outcome, Outcome::Failed(reason) if reason.contains("arrêté")),
            "{outcome:?}"
        );
        assert!(elapsed < Duration::from_secs(2), "{elapsed:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn un_temoin_d_une_autre_version_ne_compte_pas() {
        let dir = tempfile::tempdir().expect("répertoire");
        let marker = marker_path(dir.path());
        let launcher = FakeLauncher::new(Script {
            connects_after: Some((Duration::from_secs(1), "0.2.0".into())),
            ..Script::default()
        });
        let (outcome, _) = trial(
            &launcher,
            &marker,
            Duration::from_secs(30),
            &CancellationToken::new(),
        )
        .await;
        assert!(matches!(outcome, Outcome::Failed(_)), "{outcome:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn un_temoin_ancien_est_efface_avant_l_essai() {
        let dir = tempfile::tempdir().expect("répertoire");
        let marker = marker_path(dir.path());
        std::fs::write(&marker, "0.3.0").expect("écriture");
        let launcher = FakeLauncher::new(Script::default());
        let (outcome, _) = trial(
            &launcher,
            &marker,
            Duration::from_secs(30),
            &CancellationToken::new(),
        )
        .await;
        assert!(matches!(outcome, Outcome::Failed(_)), "{outcome:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn un_candidat_sourd_a_l_arret_est_tue() {
        let dir = tempfile::tempdir().expect("répertoire");
        let marker = marker_path(dir.path());
        let launcher = FakeLauncher::new(Script {
            ignores_stop: true,
            ..Script::default()
        });
        let (outcome, elapsed) = trial(
            &launcher,
            &marker,
            Duration::from_secs(10),
            &CancellationToken::new(),
        )
        .await;
        assert!(matches!(outcome, Outcome::Failed(_)));
        let seen = launcher.seen.lock().expect("verrou");
        assert!(seen.stop_requested && seen.killed);
        assert!(
            elapsed >= Duration::from_secs(10) + STOP_GRACE,
            "{elapsed:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn l_arret_de_l_agent_interrompt_l_essai() {
        let dir = tempfile::tempdir().expect("répertoire");
        let marker = marker_path(dir.path());
        let launcher = FakeLauncher::new(Script::default());
        let shutdown = CancellationToken::new();
        let token = shutdown.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(5)).await;
            token.cancel();
        });
        let (outcome, elapsed) =
            trial(&launcher, &marker, Duration::from_secs(120), &shutdown).await;
        assert_eq!(outcome, Outcome::Interrupted);
        assert!(elapsed < Duration::from_secs(6), "{elapsed:?}");
        assert!(launcher.seen.lock().expect("verrou").stop_requested);
    }

    #[tokio::test(start_paused = true)]
    async fn un_lancement_impossible_est_un_echec() {
        let dir = tempfile::tempdir().expect("répertoire");
        let mut launcher = FakeLauncher::new(Script::default());
        launcher.fail_spawn = true;
        let (outcome, _) = trial(
            &launcher,
            &marker_path(dir.path()),
            Duration::from_secs(30),
            &CancellationToken::new(),
        )
        .await;
        assert!(
            matches!(&outcome, Outcome::Failed(reason) if reason.contains("lancement")),
            "{outcome:?}"
        );
    }

    /// Vrai processus : le témoin est écrit par l'enfant, et l'arrêt atteint ses descendants.
    #[cfg(unix)]
    #[tokio::test]
    async fn le_lanceur_unix_pose_le_temoin_et_arrete_tout_le_groupe() {
        let dir = tempfile::tempdir().expect("répertoire");
        let marker = marker_path(dir.path());
        let pid_file = dir.path().join("petit-enfant");
        let script = format!(
            "sleep 300 & echo $! > {pids}; printf 0.3.0 > \"$RMM_AGENT_PROBATION_MARKER\"; wait",
            pids = pid_file.display()
        );
        let args = vec![OsString::from("-c"), OsString::from(script)];
        let outcome = run(
            Trial {
                launcher: &UnixLauncher,
                program: Path::new("/bin/sh"),
                args: &args,
                marker: &marker,
                expected_version: "0.3.0",
                deadline: Duration::from_secs(20),
            },
            &CancellationToken::new(),
        )
        .await;
        assert_eq!(outcome, Outcome::Connected);
        let pid: i32 = std::fs::read_to_string(&pid_file)
            .expect("pid du petit-enfant")
            .trim()
            .parse()
            .expect("pid");
        // Le petit-enfant (`sleep`) a reçu le signal du groupe : il disparaît (ou n'est plus qu'un
        // zombie en attente de son nouveau parent, si le premier processus du conteneur ne
        // récolte pas ses orphelins).
        let mut gone = false;
        for _ in 0..50 {
            let zombie = std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .is_ok_and(|stat| stat.contains(") Z "));
            if zombie || nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_err() {
                gone = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(
            gone,
            "le petit-enfant {pid} doit être arrêté avec le groupe"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn le_lanceur_unix_voit_un_candidat_qui_plante() {
        let dir = tempfile::tempdir().expect("répertoire");
        let args = vec![OsString::from("-c"), OsString::from("exit 7")];
        let outcome = run(
            Trial {
                launcher: &UnixLauncher,
                program: Path::new("/bin/sh"),
                args: &args,
                marker: &marker_path(dir.path()),
                expected_version: "0.3.0",
                deadline: Duration::from_secs(20),
            },
            &CancellationToken::new(),
        )
        .await;
        assert!(
            matches!(&outcome, Outcome::Failed(reason) if reason.contains('7')),
            "{outcome:?}"
        );
    }
}
