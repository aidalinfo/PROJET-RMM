//! Lancement de `installer -pkg <paquet> -target /` sur un paquet vérifié.
//!
//! Même attente que `rmm-agent-linux` (module `package::installer`) : groupe de processus à lui,
//! tué en entier au délai dépassé, fin de sortie bornée. Ce qui change :
//! - le programme (`/usr/sbin/installer`, en root) et ses arguments ;
//! - le redémarrage requis : `installer` réussit (code 0) et l'annonce par une ligne
//!   « The install requires restarting now. » (sortie en anglais, `LANG=C`) ;
//! - un paquet signé par un certificat non approuvé ou expiré est refusé par `installer` sauf
//!   `-allowUntrusted` (argument supplémentaire de l'ordre) ; un paquet non signé s'installe en
//!   ligne de commande (Gatekeeper ne s'applique qu'à l'ouverture depuis le Finder).

use std::ffi::OsString;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use rmm_protocol::package::{CANCELLED_BEFORE_LAUNCH, CANCELLED_PREVIOUS_RUNNING, InstallStatus};
use time::OffsetDateTime;

use crate::inventory::command::run_with_timeout;

/// Taille maximale de la fin de sortie gardée pour `PackageResult.log_tail`.
pub const LOG_TAIL_BYTES: usize = 32 * 1024;
/// `installer` du système.
pub const INSTALLER: &str = "/usr/sbin/installer";
/// Extension des paquets.
pub const EXTENSION: &str = "pkg";
/// Pas de l'attente (le délai est vu au plus tard après ce pas).
const POLL: Duration = Duration::from_millis(100);
/// Délai entre `SIGTERM` et `SIGKILL` au groupe de l'installeur.
const KILL_GRACE: Duration = Duration::from_secs(5);
/// Après la fin de l'installeur, délai laissé aux tubes pour se vider (un service lancé par un
/// script du paquet peut les garder ouverts : on ne l'attend pas au-delà).
const DRAIN_GRACE: Duration = Duration::from_secs(2);
/// Délai de `ps`.
const PS_TIMEOUT: Duration = Duration::from_secs(10);
/// Ce que dit `installer` quand le paquet demande un redémarrage.
const RESTART_MARKER: &str = "requires restarting";

/// Programme d'installation des `.pkg`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installer {
    program: PathBuf,
}

impl Default for Installer {
    fn default() -> Self {
        Self::with_program(INSTALLER)
    }
}

impl Installer {
    /// Programme donné (tests : un faux `installer`).
    pub fn with_program(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
        }
    }

    pub fn program(&self) -> &Path {
        &self.program
    }

    /// `-pkg <paquet> -target / <arguments de l'ordre>`.
    pub fn arguments(&self, package: &Path, extra: &[String]) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec![
            "-pkg".into(),
            package.as_os_str().to_owned(),
            "-target".into(),
            "/".into(),
        ];
        args.extend(extra.iter().map(OsString::from));
        args
    }

    /// Ce programme tourne-t-il déjà sur `package` (laissé par un agent précédent) ?
    pub fn is_running_on(&self, package: &Path) -> bool {
        match run_with_timeout("/bin/ps", &["-axww", "-o", "command="], PS_TIMEOUT) {
            Some(processes) => self.is_listed(&processes, package),
            None => {
                tracing::warn!(
                    "liste des processus illisible : installation précédente non cherchée"
                );
                false
            }
        }
    }

    /// Ce que dit une annulation reçue avant le lancement de cet installeur sur `package`.
    pub fn cancelled_before_launch(&self, package: &Path) -> &'static str {
        before_launch_detail(self.is_running_on(package))
    }

    fn is_listed(&self, processes: &str, package: &Path) -> bool {
        let ours = format!("{} -pkg {} ", self.program.display(), package.display());
        processes
            .lines()
            .any(|line| line.trim_start().starts_with(&ours))
    }

    /// Sortie en anglais : le message de redémarrage est reconnu.
    fn environment(&self) -> &'static [(&'static str, &'static str)] {
        &[("LANG", "C"), ("LC_ALL", "C")]
    }
}

/// Rien n'a été lancé cette fois, mais un `installer` précédent peut encore écrire.
fn before_launch_detail(is_previous_running: bool) -> &'static str {
    if is_previous_running {
        CANCELLED_PREVIOUS_RUNNING
    } else {
        CANCELLED_BEFORE_LAUNCH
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

/// Lance l'installeur sur `package` et attend sa fin ou le délai. Une annulation ne l'arrête pas :
/// interrompu en pleine écriture, il laisserait le système à moitié modifié (ADR 0039). L'appelant
/// annule donc **avant** cet appel, ou laisse finir.
pub fn run_installer(
    installer: &Installer,
    package: &Path,
    extra_args: &[String],
    success_exit_codes: &[i32],
    timeout: Duration,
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
            if Instant::now() >= deadline {
                stopped = Some(InstallStatus::TimedOut);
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
        // Descendants restants du groupe (scripts du paquet).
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
            Some(status) => outcome(&program, status, success_exit_codes, &tail),
            None => InstallStatus::Failed {
                reason: format!("fin de {program} illisible"),
            },
        },
    };
    tracing::info!(%program, ?status, ?exit_code, "installation du paquet terminée");
    finish(status, exit_code, &tail)
}

fn outcome(
    program: &str,
    status: ExitStatus,
    success_exit_codes: &[i32],
    tail: &Mutex<Tail>,
) -> InstallStatus {
    match status.code() {
        Some(code) if success_exit_codes.contains(&code) => InstallStatus::Succeeded {
            reboot_required: tail
                .lock()
                .is_ok_and(|tail| tail.text().contains(RESTART_MARKER)),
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

    /// Écrit un script exécutable. C'est un `sh` à part qui l'écrit, jamais ce processus : un voisin
    /// qui lance un programme au même moment donnerait à son enfant, entre `fork` et `exec`, une copie
    /// du descripteur ouvert en écriture, et le lancement du script échouerait (`ETXTBSY`,
    /// « Text file busy »). Renommer ou fermer le fichier plus tôt n'y change rien.
    fn write_script(path: &Path, script: &str) {
        let status = Command::new("/bin/sh")
            .args(["-c", "printf '%s' \"$2\" > \"$1\"", "sh"])
            .arg(path)
            .arg(script)
            .status()
            .expect("lancement de sh");
        assert!(status.success(), "écriture du script : {status}");
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("droits");
    }

    /// Faux installeur : un script shell.
    fn fake(dir: &Path, body: &str) -> PathBuf {
        let path = dir.join("faux-installer");
        write_script(&path, &format!("#!/bin/sh\n{body}\n"));
        path
    }

    fn run(installer: &Installer, timeout: Duration) -> InstallOutcome {
        run_installer(
            installer,
            Path::new("/Library/Application Support/rmm-agent/packages/d.pkg"),
            &["-allowUntrusted".to_owned()],
            &[0],
            timeout,
        )
    }

    #[test]
    fn installer_recoit_le_paquet_la_cible_et_les_arguments_de_l_ordre() {
        let installer = Installer::default();
        assert_eq!(installer.program(), Path::new("/usr/sbin/installer"));
        let args: Vec<_> = installer
            .arguments(Path::new("/c/p d.pkg"), &["-allowUntrusted".into()])
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            ["-pkg", "/c/p d.pkg", "-target", "/", "-allowUntrusted"]
        );
    }

    #[test]
    fn un_code_de_succes_rend_succeeded_avec_le_journal_et_l_environnement() {
        let dir = tempfile::tempdir().expect("répertoire");
        let program = fake(
            dir.path(),
            "echo \"installer: Package name is Outil (LANG=$LANG) args=$*\"\n\
             echo 'installer: The install was successful.'; echo avertissement >&2; exit 0",
        );
        let outcome = run(&Installer::with_program(program), Duration::from_secs(30));
        assert_eq!(
            outcome.status,
            InstallStatus::Succeeded {
                reboot_required: false
            }
        );
        assert_eq!(outcome.exit_code, Some(0));
        assert!(
            outcome.log_tail.contains("(LANG=C)"),
            "{}",
            outcome.log_tail
        );
        assert!(outcome.log_tail.contains(
            "-pkg /Library/Application Support/rmm-agent/packages/d.pkg -target / -allowUntrusted"
        ));
        assert!(outcome.log_tail.contains("avertissement"));
    }

    #[test]
    fn le_redemarrage_annonce_par_installer_est_remonte() {
        let dir = tempfile::tempdir().expect("répertoire");
        let program = fake(
            dir.path(),
            "echo 'installer: The upgrade was successful.'\n\
             echo 'installer: The install requires restarting now.'",
        );
        let outcome = run(&Installer::with_program(program), Duration::from_secs(30));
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
            "echo 'installer: Error - the package path specified was invalid' >&2; exit 1",
        );
        let outcome = run(&Installer::with_program(program), Duration::from_secs(30));
        assert_eq!(outcome.exit_code, Some(1));
        match outcome.status {
            InstallStatus::Failed { reason } => assert!(reason.contains("code 1"), "{reason}"),
            other => panic!("échec attendu : {other:?}"),
        }
        assert!(
            outcome
                .log_tail
                .contains("package path specified was invalid")
        );
    }

    #[test]
    fn un_installeur_absent_rend_failed() {
        let installer = Installer::with_program("/nulle/part/installer");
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
        let started = Instant::now();
        let outcome = run(&Installer::with_program(program), Duration::from_secs(1));
        assert_eq!(outcome.status, InstallStatus::TimedOut);
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "{:?}",
            started.elapsed()
        );
        let pid: i32 = std::fs::read_to_string(&pid_file)
            .expect("pid de l'enfant")
            .trim()
            .parse()
            .expect("pid");
        let deadline = Instant::now() + Duration::from_secs(5);
        while !process_is_gone(pid) {
            assert!(
                Instant::now() < deadline,
                "le petit-enfant {pid} doit être terminé"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Le processus n'existe plus, ou n'est plus qu'un zombie. Le signal 0 est portable (pas de
    /// `/proc` sous macOS) ; sous Linux, un petit-enfant tué reste zombie tant que le processus 1
    /// du conteneur ne l'a pas récolté, d'où la lecture de son état.
    fn process_is_gone(pid: i32) -> bool {
        if nix::sys::signal::kill(Pid::from_raw(pid), None).is_err() {
            return true;
        }
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|stat| {
                let (_, rest) = stat.rsplit_once(')')?;
                rest.trim_start().chars().next()
            })
            .is_some_and(|state| state == 'Z' || state == 'X')
    }

    #[test]
    fn un_installer_laisse_par_un_agent_precedent_est_reconnu() {
        let installer = Installer::default();
        let package = Path::new("/Library/Application Support/rmm-agent/packages/a.pkg");
        let listed = |line: &str| installer.is_listed(&format!("/sbin/launchd\n{line}\n"), package);
        let same = "/usr/sbin/installer -pkg /Library/Application Support/rmm-agent/packages/a.pkg -target /";
        let other = "/usr/sbin/installer -pkg /Library/Application Support/rmm-agent/packages/b.pkg -target /";
        assert!(listed(same));
        // Autre déploiement, installation lancée par quelqu'un d'autre, ou simple mention du chemin.
        assert!(!listed(other));
        // Annulée pendant qu'il tourne, la nouvelle tentative ne prétend pas que rien n'a été exécuté.
        assert_eq!(
            before_launch_detail(listed(same)),
            CANCELLED_PREVIOUS_RUNNING
        );
        assert_eq!(before_launch_detail(listed(other)), CANCELLED_BEFORE_LAUNCH);
        assert!(!listed("/usr/sbin/installer -pkg /Users/a/a.pkg -target /"));
        assert!(!listed(
            "grep /usr/sbin/installer -pkg /Library/Application Support/rmm-agent/packages/a.pkg -target /"
        ));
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
    }
}
