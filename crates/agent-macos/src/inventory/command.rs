//! Lancement des outils de macOS qui décrivent le poste, avec un délai.
//!
//! `system_profiler` peut rester bloqué (périphérique qui ne répond pas) : chaque outil a un délai,
//! au-delà duquel il est tué et sa rubrique laissée vide, plutôt que de bloquer tout l'inventaire.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Délai par défaut d'un outil d'inventaire.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
/// Sortie lue au plus (un `pkgutil --pkgs` fait quelques Kio ; `system_profiler -json` du matériel,
/// moins de 2 Kio).
const MAX_OUTPUT: u64 = 8 * 1024 * 1024;
const POLL: Duration = Duration::from_millis(20);

/// Source des sorties des outils (le système réel, ou des sorties de référence dans les tests).
pub trait Tools: Send + Sync {
    /// Sortie standard de `program args…` si le programme a réussi, `None` sinon.
    fn output(&self, program: &str, args: &[&str]) -> Option<String>;
}

/// Les vrais outils du système, avec [`DEFAULT_TIMEOUT`].
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemTools;

impl Tools for SystemTools {
    fn output(&self, program: &str, args: &[&str]) -> Option<String> {
        run_with_timeout(program, args, DEFAULT_TIMEOUT)
    }
}

/// Lance `program args…` (entrée fermée, sortie d'erreur jetée, langue neutre) et rend sa sortie
/// standard s'il finit avec succès avant `timeout` ; le tue sinon.
pub fn run_with_timeout(program: &str, args: &[&str], timeout: Duration) -> Option<String> {
    let mut child = match Command::new(program)
        .args(args)
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            tracing::debug!(%program, %error, "outil d'inventaire absent");
            return None;
        }
    };
    let stdout = child.stdout.take()?;
    // Lecture sur un fil à part : un tube plein bloquerait l'outil, donc l'attente.
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout.take(MAX_OUTPUT).read_to_end(&mut bytes);
        result.map(|_| bytes)
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() >= deadline => {
                tracing::warn!(%program, "outil d'inventaire trop long : arrêté");
                // Tout le groupe : un enfant de l'outil garderait le tube de sortie ouvert.
                kill_group(program, child.id());
                if let Err(error) = child.wait() {
                    tracing::debug!(%program, %error, "récolte de l'outil impossible");
                }
                break None;
            }
            Ok(None) => std::thread::sleep(POLL),
            Err(error) => {
                tracing::debug!(%program, %error, "attente de l'outil impossible");
                break None;
            }
        }
    };
    let bytes = reader.join().ok()?.ok()?;
    match status {
        Some(status) if status.success() => Some(String::from_utf8_lossy(&bytes).into_owned()),
        Some(status) => {
            tracing::debug!(%program, %status, "outil d'inventaire en échec");
            None
        }
        None => None,
    }
}

/// `SIGKILL` au groupe dont `pid` est le chef (jamais au groupe de l'agent).
fn kill_group(program: &str, pid: u32) {
    let Some(raw) = i32::try_from(pid).ok().filter(|raw| *raw > 0) else {
        return;
    };
    let group = nix::unistd::Pid::from_raw(raw);
    match nix::sys::signal::killpg(group, nix::sys::signal::Signal::SIGKILL) {
        Ok(()) | Err(nix::errno::Errno::ESRCH) => {}
        Err(error) => tracing::debug!(%program, %error, "arrêt de l'outil impossible"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_sortie_d_un_outil_reussi_est_rendue() {
        let output = run_with_timeout(
            "/bin/sh",
            &["-c", "echo \"$LC_ALL\"; echo ok"],
            DEFAULT_TIMEOUT,
        );
        assert_eq!(output.as_deref(), Some("C\nok\n"));
    }

    #[test]
    fn un_outil_en_echec_ou_absent_ne_rend_rien() {
        assert_eq!(
            run_with_timeout("/bin/sh", &["-c", "echo x; exit 3"], DEFAULT_TIMEOUT),
            None
        );
        assert_eq!(
            run_with_timeout("/nulle/part/sw_vers", &[], DEFAULT_TIMEOUT),
            None
        );
    }

    #[test]
    fn un_outil_trop_long_est_arrete() {
        let start = Instant::now();
        let output = run_with_timeout(
            "/bin/sh",
            &["-c", "sleep 30; echo fin"],
            Duration::from_millis(300),
        );
        assert_eq!(output, None);
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{:?}",
            start.elapsed()
        );
    }
}
