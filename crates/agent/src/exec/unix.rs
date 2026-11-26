//! Moteur d'exécution Unix : `tokio::process`, groupe de processus dédié.
//!
//! Le script est écrit dans un fichier temporaire privé (0600) et passé à l'interpréteur : il
//! n'apparaît pas dans la ligne de commande visible de tous (`/proc/<pid>/cmdline`, S11), et l'entrée
//! standard reste fermée. L'interpréteur est chef d'un **groupe de processus** à lui : au délai
//! dépassé ou à l'annulation, tout le groupe reçoit `SIGKILL`, enfants compris (lot 2, critère 3).

use std::io;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::{Duration, Instant};

use nix::errno::Errno;
use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use rmm_protocol::command::{CommandFinished, CommandStatus, OutputStream, RunCommand};
use time::OffsetDateTime;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::mpsc;

use crate::fsutil;
use crate::platform::CommandContext;

/// Taille de lecture des tubes, donc taille maximale d'un `CommandOutput`.
const READ_CHUNK: usize = 8 * 1024;
/// Après la fin du processus, délai laissé aux tubes pour se vider (un petit-enfant détaché peut
/// les garder ouverts : on ne l'attend pas au-delà).
const DRAIN_GRACE: Duration = Duration::from_secs(1);

/// Exécute `order.script` avec `interpreter` (ex. `/bin/sh`), dans le contexte du service.
pub async fn run_script(
    order: &RunCommand,
    interpreter: &Path,
    context: CommandContext,
) -> CommandFinished {
    let CommandContext { mut output, cancel } = context;
    let started_at = OffsetDateTime::now_utc();
    let start = Instant::now();
    let finish = |output: crate::exec::OutputSink, status: CommandStatus| {
        output.finish(status, order.context, started_at, start.elapsed())
    };

    let script = match ScriptFile::create(order) {
        Ok(script) => script,
        Err(error) => {
            let reason = format!("écriture du script impossible : {error}");
            return finish(output, CommandStatus::Failed { reason });
        }
    };

    let mut command = Command::new(interpreter);
    command
        .arg(script.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .process_group(0);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let reason = format!(
                "lancement de {} impossible : {error}",
                interpreter.display()
            );
            return finish(output, CommandStatus::Failed { reason });
        }
    };
    let pid = child.id();

    let (chunks_tx, mut chunks) = mpsc::channel::<(OutputStream, Vec<u8>)>(16);
    let mut readers = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        readers.push(tokio::spawn(pump(
            stdout,
            OutputStream::Stdout,
            chunks_tx.clone(),
        )));
    }
    if let Some(stderr) = child.stderr.take() {
        readers.push(tokio::spawn(pump(
            stderr,
            OutputStream::Stderr,
            chunks_tx.clone(),
        )));
    }
    drop(chunks_tx);

    let deadline = tokio::time::sleep(Duration::from_secs(u64::from(order.timeout_secs)));
    tokio::pin!(deadline);
    let mut chunks_open = true;
    let end = loop {
        tokio::select! {
            biased;
            () = cancel.cancelled() => break End::Cancelled,
            () = &mut deadline => break End::TimedOut,
            chunk = chunks.recv(), if chunks_open => match chunk {
                Some((stream, bytes)) => output.push(stream, &bytes),
                None => chunks_open = false,
            },
            status = child.wait() => break match status {
                Ok(status) => End::Exited(status),
                Err(error) => End::WaitFailed(error),
            },
        }
    };

    if !matches!(end, End::Exited(_)) {
        kill_group(pid);
        if let Err(error) = child.wait().await {
            tracing::warn!(%error, job_id = %order.job_id, "récolte du processus impossible");
        }
    }

    // Vide les tubes : jusqu'à leur fermeture, au plus `DRAIN_GRACE`.
    let grace = tokio::time::sleep(DRAIN_GRACE);
    tokio::pin!(grace);
    while chunks_open {
        tokio::select! {
            chunk = chunks.recv() => match chunk {
                Some((stream, bytes)) => output.push(stream, &bytes),
                None => chunks_open = false,
            },
            () = &mut grace => break,
        }
    }
    for reader in readers {
        reader.abort();
    }
    drop(script);

    let status = match end {
        End::Exited(status) => CommandStatus::Completed {
            exit_code: exit_code(status),
        },
        End::TimedOut => CommandStatus::TimedOut,
        End::Cancelled => CommandStatus::Cancelled,
        End::WaitFailed(error) => CommandStatus::Failed {
            reason: format!("attente du processus impossible : {error}"),
        },
    };
    finish(output, status)
}

enum End {
    Exited(ExitStatus),
    TimedOut,
    Cancelled,
    WaitFailed(io::Error),
}

/// Lit un tube jusqu'à sa fermeture et transmet les morceaux.
async fn pump<R: AsyncRead + Unpin>(
    mut reader: R,
    stream: OutputStream,
    chunks: mpsc::Sender<(OutputStream, Vec<u8>)>,
) {
    let mut buffer = vec![0u8; READ_CHUNK];
    loop {
        match reader.read(&mut buffer).await {
            Ok(0) => break,
            Ok(read) => {
                if chunks
                    .send((stream, buffer[..read].to_vec()))
                    .await
                    .is_err()
                {
                    break;
                }
            }
            Err(error) => {
                tracing::debug!(%error, ?stream, "lecture de la sortie interrompue");
                break;
            }
        }
    }
}

/// Termine tout le groupe de processus (l'interpréteur et ses descendants restés dans le groupe).
fn kill_group(pid: Option<u32>) {
    let Some(raw) = pid.and_then(|pid| i32::try_from(pid).ok()) else {
        return;
    };
    match killpg(Pid::from_raw(raw), Signal::SIGKILL) {
        Ok(()) | Err(Errno::ESRCH) => {}
        Err(error) => tracing::warn!(%error, pid = raw, "arrêt du groupe de processus impossible"),
    }
}

/// Code de retour ; un processus tué par un signal rend `128 + signal`, comme les shells.
fn exit_code(status: ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    status
        .code()
        .or_else(|| status.signal().map(|signal| 128 + signal))
        .unwrap_or(-1)
}

/// Fichier de script privé, supprimé à la fin de l'exécution.
struct ScriptFile {
    path: PathBuf,
}

impl ScriptFile {
    fn create(order: &RunCommand) -> io::Result<Self> {
        use std::io::Write;
        let mut suffix = [0u8; 8];
        getrandom::fill(&mut suffix).map_err(|error| io::Error::other(error.to_string()))?;
        let path = std::env::temp_dir().join(format!(
            "rmm-job-{}-{}.sh",
            order.job_id,
            hex::encode(suffix)
        ));
        let mut file = fsutil::create_private(&path)?;
        let script = Self { path };
        file.write_all(order.script.as_bytes())?;
        file.sync_all()?;
        Ok(script)
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ScriptFile {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_file(&self.path) {
            tracing::warn!(%error, path = %self.path.display(), "script temporaire non supprimé");
        }
    }
}

/// Vrai si le processus `pid` n'existe plus ou n'est plus qu'un zombie (Linux, pour les tests et le
/// diagnostic).
#[cfg(target_os = "linux")]
pub fn process_is_gone(pid: u32) -> bool {
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Err(_) => true,
        // Format : `pid (comm) state …` ; `comm` peut contenir des parenthèses.
        Ok(stat) => stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.trim_start().chars().next())
            .is_some_and(|state| state == 'Z' || state == 'X'),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_signal_donne_128_plus_son_numero() {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(exit_code(ExitStatus::from_raw(3 << 8)), 3);
        assert_eq!(exit_code(ExitStatus::from_raw(9)), 137);
    }
}
