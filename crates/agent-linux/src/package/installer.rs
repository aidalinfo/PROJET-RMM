//! Lancement de `apt-get` ou `dnf` sur un paquet vérifié.

use std::ffi::OsString;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use rmm_protocol::package::InstallStatus;
use time::OffsetDateTime;

use crate::inventory::software::find_program;

/// Taille maximale de la fin de sortie gardée pour `PackageResult.log_tail`.
pub const LOG_TAIL_BYTES: usize = 32 * 1024;
/// Pas de l'attente (annulation et délai sont vus au plus tard après ce pas).
const POLL: Duration = Duration::from_millis(100);
/// Délai entre `SIGTERM` et `SIGKILL` au groupe de l'installeur.
const KILL_GRACE: Duration = Duration::from_secs(5);
/// Après la fin de l'installeur, délai laissé aux tubes pour se vider (un service lancé par un
/// script du paquet peut les garder ouverts : on ne l'attend pas au-delà).
const DRAIN_GRACE: Duration = Duration::from_secs(2);
/// Attente du verrou de dpkg (autre installation, mises à jour automatiques), en secondes.
const DPKG_LOCK_TIMEOUT_SECS: u32 = 300;
/// Fichier posé par Debian et Ubuntu quand un redémarrage est nécessaire.
const DEBIAN_REBOOT_MARKER: &str = "/run/reboot-required";

/// Format de paquet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageKind {
    Deb,
    Rpm,
}

impl PackageKind {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Deb => "deb",
            Self::Rpm => "rpm",
        }
    }

    fn program_name(self) -> &'static str {
        match self {
            Self::Deb => "apt-get",
            Self::Rpm => "dnf",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InstallerError {
    #[error("{program} absent : paquets .{extension} non pris en charge sur ce système")]
    Missing {
        program: &'static str,
        extension: &'static str,
    },
}

/// Drapeau d'annulation partagé entre la colle asynchrone et l'attente bloquante.
#[derive(Debug, Clone, Default)]
pub struct CancelFlag(Arc<AtomicBool>);

impl CancelFlag {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Programme d'installation d'un format de paquet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installer {
    kind: PackageKind,
    program: PathBuf,
    reboot_marker: Option<PathBuf>,
}

impl Installer {
    /// `apt-get` pour `.deb`, `dnf` pour `.rpm`, cherchés dans les répertoires système.
    pub fn detect(kind: PackageKind) -> Result<Self, InstallerError> {
        let program = find_program(kind.program_name()).ok_or(InstallerError::Missing {
            program: kind.program_name(),
            extension: kind.extension(),
        })?;
        Ok(Self::with_program(kind, program))
    }

    /// Programme donné (tests : un faux `apt-get`).
    pub fn with_program(kind: PackageKind, program: impl Into<PathBuf>) -> Self {
        Self {
            kind,
            program: program.into(),
            reboot_marker: match kind {
                PackageKind::Deb => Some(PathBuf::from(DEBIAN_REBOOT_MARKER)),
                // RHEL n'a pas de marqueur : `needs-restarting -r` n'est pas interrogé.
                PackageKind::Rpm => None,
            },
        }
    }

    /// Marqueur de redémarrage lu après une installation réussie (tests).
    pub fn with_reboot_marker(mut self, marker: Option<PathBuf>) -> Self {
        self.reboot_marker = marker;
        self
    }

    pub fn kind(&self) -> PackageKind {
        self.kind
    }

    /// Arguments passés au programme. Le chemin du paquet est absolu : `apt-get` ne prend un
    /// fichier local pour un paquet que s'il contient une `/`.
    pub fn arguments(&self, package: &Path, extra: &[String]) -> Vec<OsString> {
        let mut args: Vec<OsString> = match self.kind {
            PackageKind::Deb => [
                "install".to_owned(),
                "-y".to_owned(),
                "-o".to_owned(),
                "Dpkg::Options::=--force-confdef".to_owned(),
                "-o".to_owned(),
                "Dpkg::Options::=--force-confold".to_owned(),
                "-o".to_owned(),
                format!("DPkg::Lock::Timeout={DPKG_LOCK_TIMEOUT_SECS}"),
            ]
            .into_iter()
            .map(OsString::from)
            .collect(),
            PackageKind::Rpm => vec!["install".into(), "-y".into()],
        };
        args.extend(extra.iter().map(OsString::from));
        args.push(package.as_os_str().to_owned());
        args
    }

    /// Environnement non interactif : aucune question de debconf, `needrestart` (Ubuntu) en mode
    /// automatique, sortie en anglais pour un journal lisible partout.
    fn environment(&self) -> &'static [(&'static str, &'static str)] {
        match self.kind {
            PackageKind::Deb => &[
                ("DEBIAN_FRONTEND", "noninteractive"),
                ("NEEDRESTART_MODE", "a"),
                ("APT_LISTCHANGES_FRONTEND", "none"),
                ("LANG", "C.UTF-8"),
                ("LC_ALL", "C.UTF-8"),
            ],
            PackageKind::Rpm => &[("LANG", "C.UTF-8"), ("LC_ALL", "C.UTF-8")],
        }
    }
}

/// Fin d'une installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallOutcome {
    pub status: InstallStatus,
    pub exit_code: Option<i32>,
    pub started_at: OffsetDateTime,
    pub duration: Duration,
    pub log_tail: String,
}

/// Lance l'installeur sur `package` et attend sa fin, le délai ou l'annulation.
pub fn run_installer(
    installer: &Installer,
    package: &Path,
    extra_args: &[String],
    success_exit_codes: &[i32],
    timeout: Duration,
    cancel: &CancelFlag,
) -> InstallOutcome {
    let started_at = OffsetDateTime::now_utc();
    let start = Instant::now();
    let program = installer.program.display().to_string();
    let tail = Arc::new(Mutex::new(Tail::default()));
    let finish =
        |status: InstallStatus, exit_code: Option<i32>, tail: &Mutex<Tail>| InstallOutcome {
            status,
            exit_code,
            started_at,
            duration: start.elapsed(),
            log_tail: tail.lock().map(|tail| tail.text()).unwrap_or_default(),
        };

    let mut command = Command::new(&installer.program);
    command
        .args(installer.arguments(package, extra_args))
        .envs(installer.environment().iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let reason = format!("lancement de {program} impossible : {error}");
            return finish(InstallStatus::Failed { reason }, None, &tail);
        }
    };
    tracing::info!(%program, package = %package.display(), "installation du paquet lancée");

    let (done_tx, done_rx) = mpsc::channel::<()>();
    let mut readers = 0;
    let pipes: [Option<Box<dyn Read + Send>>; 2] = [
        child
            .stdout
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
    ];
    for pipe in pipes.into_iter().flatten() {
        let (tail, done) = (Arc::clone(&tail), done_tx.clone());
        let spawned = std::thread::Builder::new()
            .name("installeur-sortie".into())
            .spawn(move || {
                pump(pipe, &tail);
                // Le destinataire a pu cesser d'attendre (délai de vidage) : rien à signaler.
                if done.send(()).is_err() {
                    tracing::trace!("fin de lecture sans destinataire");
                }
            });
        match spawned {
            Ok(_) => readers += 1,
            Err(error) => tracing::warn!(%error, "sortie de l'installeur non lue"),
        }
    }
    drop(done_tx);

    let pid = Pid::from_raw(i32::try_from(child.id()).unwrap_or(i32::MAX));
    let deadline = start + timeout;
    let mut stopped: Option<InstallStatus> = None;
    let mut term_sent_at: Option<Instant> = None;
    let exit = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(%error, "attente de l'installeur impossible");
                signal_group(pid, Signal::SIGKILL);
                match child.wait() {
                    Ok(status) => {
                        tracing::info!(%status, "installeur arrêté après SIGKILL");
                        break Some(status);
                    }
                    Err(error) => {
                        tracing::warn!(%error, "issue de l'installeur inconnue après SIGKILL");
                        break None;
                    }
                }
            }
        }
        if stopped.is_none() {
            if cancel.is_cancelled() {
                stopped = Some(InstallStatus::Failed {
                    reason: "installation interrompue par l'arrêt de l'agent".into(),
                });
            } else if Instant::now() >= deadline {
                stopped = Some(InstallStatus::TimedOut);
            }
            if stopped.is_some() {
                signal_group(pid, Signal::SIGTERM);
                term_sent_at = Some(Instant::now());
            }
        } else if term_sent_at.is_some_and(|sent| sent.elapsed() >= KILL_GRACE) {
            signal_group(pid, Signal::SIGKILL);
            term_sent_at = None;
        }
        std::thread::sleep(POLL);
    };
    if stopped.is_some() {
        // Descendants restants du groupe (dpkg, scripts du paquet).
        signal_group(pid, Signal::SIGKILL);
    }

    let drain_deadline = Instant::now() + DRAIN_GRACE;
    for _ in 0..readers {
        let left = drain_deadline.saturating_duration_since(Instant::now());
        if done_rx.recv_timeout(left).is_err() {
            break;
        }
    }

    let exit_code = exit.and_then(|status| status.code());
    let status = match stopped {
        Some(status) => status,
        None => match exit {
            Some(status) => outcome(installer, &program, status, success_exit_codes),
            None => InstallStatus::Failed {
                reason: format!("fin de {program} illisible"),
            },
        },
    };
    tracing::info!(%program, ?status, ?exit_code, "installation du paquet terminée");
    finish(status, exit_code, &tail)
}

fn outcome(
    installer: &Installer,
    program: &str,
    status: ExitStatus,
    success_exit_codes: &[i32],
) -> InstallStatus {
    match status.code() {
        Some(code) if success_exit_codes.contains(&code) => InstallStatus::Succeeded {
            reboot_required: installer.reboot_marker.as_deref().is_some_and(Path::exists),
        },
        Some(code) => InstallStatus::Failed {
            reason: format!("{program} a rendu le code {code}"),
        },
        None => {
            use std::os::unix::process::ExitStatusExt;
            let signal = status.signal().unwrap_or_default();
            InstallStatus::Failed {
                reason: format!("{program} arrêté par le signal {signal}"),
            }
        }
    }
}

fn signal_group(pid: Pid, signal: Signal) {
    match killpg(pid, signal) {
        Ok(()) | Err(nix::errno::Errno::ESRCH) => {}
        Err(error) => {
            tracing::warn!(%error, ?signal, "signal au groupe de l'installeur impossible")
        }
    }
}

fn pump(mut pipe: Box<dyn Read + Send>, tail: &Mutex<Tail>) {
    let mut buffer = [0u8; 8192];
    loop {
        match pipe.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(n) => match tail.lock() {
                Ok(mut tail) => tail.push(&buffer[..n]),
                Err(_) => break,
            },
        }
    }
}

/// Fin de sortie bornée à [`LOG_TAIL_BYTES`].
#[derive(Debug, Default)]
struct Tail {
    bytes: Vec<u8>,
    truncated: bool,
}

impl Tail {
    fn push(&mut self, chunk: &[u8]) {
        self.bytes.extend_from_slice(chunk);
        if self.bytes.len() > 2 * LOG_TAIL_BYTES {
            let excess = self.bytes.len() - LOG_TAIL_BYTES;
            self.bytes.drain(..excess);
            self.truncated = true;
        }
    }

    fn text(&self) -> String {
        let start = self.bytes.len().saturating_sub(LOG_TAIL_BYTES);
        let text = String::from_utf8_lossy(&self.bytes[start..]);
        if self.truncated || start > 0 {
            format!("[…début du journal tronqué…]\n{text}")
        } else {
            text.into_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// Faux installeur : un script shell.
    fn fake(dir: &Path, body: &str) -> PathBuf {
        let path = dir.join("faux-installeur");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("écriture");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("droits");
        path
    }

    fn run(installer: &Installer, timeout: Duration) -> InstallOutcome {
        run_installer(
            installer,
            Path::new("/var/cache/rmm-agent/packages/d.deb"),
            &["--allow-downgrades".to_owned()],
            &[0, 3010],
            timeout,
            &CancelFlag::new(),
        )
    }

    #[test]
    fn apt_get_recoit_un_chemin_absolu_et_des_options_non_interactives() {
        let installer = Installer::with_program(PackageKind::Deb, "/usr/bin/apt-get");
        let args = installer.arguments(Path::new("/var/cache/x/d.deb"), &["--reinstall".into()]);
        let args: Vec<_> = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args[..2], ["install", "-y"]);
        assert!(args.contains(&"Dpkg::Options::=--force-confold".to_owned()));
        assert_eq!(
            args[args.len() - 2..],
            ["--reinstall", "/var/cache/x/d.deb"]
        );
        let rpm = Installer::with_program(PackageKind::Rpm, "/usr/bin/dnf");
        let args: Vec<_> = rpm
            .arguments(Path::new("/c/p.rpm"), &[])
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args, ["install", "-y", "/c/p.rpm"]);
    }

    #[test]
    fn un_code_de_succes_rend_succeeded_avec_le_journal_et_l_environnement() {
        let dir = tempfile::tempdir().expect("répertoire");
        let marker = dir.path().join("reboot-required");
        let program = fake(
            dir.path(),
            "echo \"front=$DEBIAN_FRONTEND args=$*\"; echo avertissement >&2; exit 0",
        );
        let installer = Installer::with_program(PackageKind::Deb, program)
            .with_reboot_marker(Some(marker.clone()));
        let outcome = run(&installer, Duration::from_secs(30));
        assert_eq!(
            outcome.status,
            InstallStatus::Succeeded {
                reboot_required: false
            }
        );
        assert_eq!(outcome.exit_code, Some(0));
        assert!(
            outcome.log_tail.contains("front=noninteractive"),
            "{}",
            outcome.log_tail
        );
        assert!(
            outcome
                .log_tail
                .contains("--allow-downgrades /var/cache/rmm-agent/packages/d.deb")
        );
        assert!(outcome.log_tail.contains("avertissement"));

        std::fs::write(&marker, b"*** System restart required ***\n").expect("marqueur");
        let outcome = run(&installer, Duration::from_secs(30));
        assert_eq!(
            outcome.status,
            InstallStatus::Succeeded {
                reboot_required: true
            }
        );
    }

    #[test]
    fn un_code_hors_liste_rend_failed_avec_le_code() {
        let dir = tempfile::tempdir().expect("répertoire");
        let program = fake(
            dir.path(),
            "echo 'E: Unable to locate package' >&2; exit 100",
        );
        let installer = Installer::with_program(PackageKind::Deb, program);
        let outcome = run(&installer, Duration::from_secs(30));
        assert_eq!(outcome.exit_code, Some(100));
        match outcome.status {
            InstallStatus::Failed { reason } => assert!(reason.contains("100"), "{reason}"),
            other => panic!("échec attendu : {other:?}"),
        }
        assert!(outcome.log_tail.contains("Unable to locate"));
    }

    #[test]
    fn un_installeur_absent_rend_failed() {
        let installer = Installer::with_program(PackageKind::Rpm, "/nulle/part/dnf");
        let outcome = run(&installer, Duration::from_secs(5));
        assert!(matches!(outcome.status, InstallStatus::Failed { .. }));
        assert_eq!(outcome.exit_code, None);
    }

    #[test]
    fn le_delai_depasse_tue_tout_le_groupe() {
        let dir = tempfile::tempdir().expect("répertoire");
        let pid_file = dir.path().join("enfant.pid");
        // L'enfant ignore SIGTERM : seul le SIGKILL au groupe l'arrête.
        let program = fake(
            dir.path(),
            &format!(
                "sh -c 'trap \"\" TERM; echo $$ > {}; exec sleep 300' &\nsleep 300",
                pid_file.display()
            ),
        );
        let installer = Installer::with_program(PackageKind::Deb, program);
        let started = Instant::now();
        let outcome = run(&installer, Duration::from_secs(1));
        assert_eq!(outcome.status, InstallStatus::TimedOut);
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "{:?}",
            started.elapsed()
        );
        let pid = std::fs::read_to_string(&pid_file).expect("pid de l'enfant");
        let pid = pid.trim();
        // `run_installer` a envoyé SIGKILL au groupe, mais la mort du petit-enfant est asynchrone : ses
        // tubes se ferment (fin de lecture, retour de `run_installer`) avant qu'il passe à l'état
        // zombie. On attend donc sa fin ; l'échéance ne sert qu'à conclure s'il a survécu au SIGKILL.
        let until = Instant::now() + Duration::from_secs(10);
        while !ended(pid) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(ended(pid), "le petit-enfant {pid} doit être terminé");
    }

    /// Le processus `pid` est fini : disparu, zombie (`Z`) ou en cours de libération (`X`).
    fn ended(pid: &str) -> bool {
        match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
            // L'état suit la parenthèse fermante du nom de la commande.
            Ok(stat) => stat
                .rsplit_once(')')
                .and_then(|(_, rest)| rest.trim_start().chars().next())
                .is_some_and(|state| matches!(state, 'Z' | 'X' | 'x')),
            Err(_) => true,
        }
    }

    #[test]
    fn l_annulation_arrete_l_installation() {
        let dir = tempfile::tempdir().expect("répertoire");
        let program = fake(dir.path(), "sleep 300");
        let installer = Installer::with_program(PackageKind::Rpm, program);
        let cancel = CancelFlag::new();
        let trigger = cancel.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            trigger.cancel();
        });
        let outcome = run_installer(
            &installer,
            Path::new("/tmp/p.rpm"),
            &[],
            &[0],
            Duration::from_secs(60),
            &cancel,
        );
        canceller.join().expect("fil d'annulation");
        match outcome.status {
            InstallStatus::Failed { reason } => assert!(reason.contains("arrêt"), "{reason}"),
            other => panic!("échec attendu : {other:?}"),
        }
    }

    #[test]
    fn le_journal_est_borne_a_sa_fin() {
        let mut tail = Tail::default();
        for i in 0..10_000 {
            tail.push(format!("ligne {i}\n").as_bytes());
        }
        let text = tail.text();
        assert!(text.len() <= LOG_TAIL_BYTES + 64, "{}", text.len());
        assert!(text.starts_with("[…début du journal tronqué…]"));
        assert!(text.ends_with("ligne 9999\n"));
        let mut short = Tail::default();
        short.push(b"ok\n");
        assert_eq!(short.text(), "ok\n");
    }
}
