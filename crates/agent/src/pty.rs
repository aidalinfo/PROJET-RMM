//! Pseudo-terminal Linux pour le terminal interactif.
//!
//! Le shell est lancé dans une **session** à lui (`setsid`), avec l'esclave du PTY pour terminal de
//! contrôle (`TIOCSCTTY`) : il se comporte comme dans un vrai terminal (invite, saisie, contrôle
//! des tâches, `SIGWINCH` au redimensionnement). Le contrôle des tâches place chaque tâche de fond
//! dans son propre groupe : l'arrêt tue donc **toute la session** du shell (processus dont
//! l'identifiant de session est celui du shell, lus dans `/proc`), enfants compris. Le maître est lu
//! et écrit par deux fils dédiés : ses lectures sont bloquantes.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::Path;
use std::process::Stdio;

use nix::errno::Errno;
use nix::pty::{Winsize, openpty};
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::relay::{TerminalInput, TerminalProcess};

/// Taille des lectures du maître, donc taille maximale d'une trame de sortie.
const READ_CHUNK: usize = 8 * 1024;
/// Morceaux de sortie en attente vers le relais ; au-delà, la lecture du PTY attend (contre-pression).
const OUTPUT_QUEUE: usize = 64;
/// Entrées en attente vers le shell.
const INPUT_QUEUE: usize = 64;

fn winsize(cols: u16, rows: u16) -> Winsize {
    Winsize {
        ws_row: rows.max(1),
        ws_col: cols.max(1),
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

/// Marque un descripteur « fermé à l'exécution » : le shell n'hérite pas du maître.
fn set_cloexec(fd: &OwnedFd) -> io::Result<()> {
    // SAFETY : `fd` est un descripteur ouvert, possédé, valable pendant l'appel.
    let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFD) };
    if flags == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY : idem.
    if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, flags | libc::FD_CLOEXEC) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Lance `shell` dans un nouveau pseudo-terminal de `cols` × `rows`, avec l'environnement de
/// l'agent et `TERM=xterm-256color`.
pub fn spawn(shell: &Path, cols: u16, rows: u16) -> io::Result<TerminalProcess> {
    let pty = openpty(Some(&winsize(cols, rows)), None).map_err(io::Error::from)?;
    let master = pty.master;
    let slave = pty.slave;
    set_cloexec(&master)?;

    let mut command = Command::new(shell);
    command
        .env("TERM", "xterm-256color")
        .stdin(Stdio::from(slave.try_clone()?))
        .stdout(Stdio::from(slave.try_clone()?))
        .stderr(Stdio::from(slave))
        .kill_on_drop(true);
    // Dans l'enfant, entre `fork` et `exec` : seulement des appels sûrs à ce moment-là.
    let detach = || -> io::Result<()> {
        // SAFETY : `setsid` n'a pas de précondition ; l'enfant n'est pas chef de groupe.
        if unsafe { libc::setsid() } == -1 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY : le descripteur 0 est l'esclave du PTY (posé par `stdin`) ; l'argument 0 ne
        // vole pas un terminal déjà attribué.
        if unsafe { libc::ioctl(0, libc::TIOCSCTTY, 0) } == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    };
    // SAFETY : la fonction ne fait que `setsid` et `ioctl`, sûrs entre `fork` et `exec` ; elle
    // n'alloue pas et ne prend aucun verrou.
    unsafe {
        command.pre_exec(detach);
    }
    let mut child = command.spawn()?;
    // Les copies de l'esclave tenues par `command` se ferment ici : seule celle du shell reste, et
    // la lecture du maître voit la fin du terminal quand le shell et ses enfants sont partis.
    drop(command);
    let pid = child.id().and_then(|id| i32::try_from(id).ok());

    let reader = File::from(master.try_clone()?);
    let writer = File::from(master);
    let (output_tx, output) = mpsc::channel(OUTPUT_QUEUE);
    let (input, input_rx) = mpsc::channel(INPUT_QUEUE);
    std::thread::Builder::new()
        .name("pty-lecture".into())
        .spawn(move || read_loop(reader, &output_tx))?;
    std::thread::Builder::new()
        .name("pty-ecriture".into())
        .spawn(move || write_loop(writer, input_rx))?;

    let kill = CancellationToken::new();
    let (exit_tx, exit) = oneshot::channel();
    let token = kill.clone();
    tokio::spawn(async move {
        let status = tokio::select! {
            status = child.wait() => status,
            () = token.cancelled() => {
                kill_session(pid);
                child.wait().await
            }
        };
        // Les enfants restés dans la session (tâches de fond du shell) partent avec elle.
        kill_session(pid);
        let code = match status {
            Ok(status) => status.code(),
            Err(error) => {
                tracing::warn!(%error, "fin du shell du terminal illisible");
                None
            }
        };
        if exit_tx.send(code).is_err() {
            tracing::debug!("fin du shell sans destinataire");
        }
    });
    Ok(TerminalProcess {
        output,
        input,
        exit,
        kill,
    })
}

/// Tue tous les processus de la session `sid` (le shell en est le chef). Plusieurs passes : un
/// processus peut en créer un autre pendant la lecture de `/proc`.
fn kill_session(sid: Option<i32>) {
    let Some(sid) = sid else { return };
    for _ in 0..5 {
        let members = session_members(sid);
        if members.is_empty() {
            return;
        }
        for pid in members {
            match kill(Pid::from_raw(pid), Signal::SIGKILL) {
                Ok(()) | Err(Errno::ESRCH) => {}
                Err(error) => tracing::warn!(pid, %error, "processus du terminal non terminé"),
            }
        }
    }
}

/// Processus vivants (non zombies) dont l'identifiant de session est `sid`.
fn session_members(sid: i32) -> Vec<i32> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().to_str()?.parse::<i32>().ok())
        .filter(|pid| {
            std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .ok()
                .and_then(|stat| parse_stat(&stat))
                .is_some_and(|(state, session)| session == sid && state != 'Z')
        })
        .collect()
}

/// État et session d'une ligne `/proc/<pid>/stat` : `pid (nom) état ppid pgrp session …`. Le nom
/// peut contenir des espaces et des parenthèses : on lit après la dernière `)`.
fn parse_stat(stat: &str) -> Option<(char, i32)> {
    let rest = &stat[stat.rfind(')')? + 1..];
    let mut fields = rest.split_whitespace();
    let state = fields.next()?.chars().next()?;
    let session = fields.nth(2)?.parse().ok()?;
    Some((state, session))
}

fn read_loop(mut reader: File, output: &mpsc::Sender<Vec<u8>>) {
    let mut buffer = vec![0u8; READ_CHUNK];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                if output.blocking_send(buffer[..n].to_vec()).is_err() {
                    break;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            // EIO : plus aucun processus ne tient l'esclave, le terminal est fini.
            Err(_) => break,
        }
    }
}

fn write_loop(mut writer: File, mut input: mpsc::Receiver<TerminalInput>) {
    while let Some(message) = input.blocking_recv() {
        match message {
            TerminalInput::Data(bytes) => {
                if let Err(error) = writer.write_all(&bytes) {
                    tracing::debug!(%error, "écriture dans le terminal impossible");
                    break;
                }
            }
            TerminalInput::Resize { cols, rows } => {
                let size = winsize(cols, rows);
                // SAFETY : `writer` est le maître ouvert ; `size` vit pendant l'appel.
                if unsafe { libc::ioctl(writer.as_raw_fd(), libc::TIOCSWINSZ, &size) } == -1 {
                    tracing::debug!(
                        error = %io::Error::last_os_error(),
                        "redimensionnement du terminal impossible"
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// Lit la sortie jusqu'à ce que `found` y trouve ce qu'il cherche.
    async fn read_for<T>(
        process: &mut TerminalProcess,
        what: &str,
        found: impl Fn(&str) -> Option<T>,
    ) -> T {
        let mut seen = String::new();
        let result = tokio::time::timeout(Duration::from_secs(10), async {
            while let Some(chunk) = process.output.recv().await {
                seen.push_str(&String::from_utf8_lossy(&chunk));
                if let Some(value) = found(&seen) {
                    return Some(value);
                }
            }
            None
        })
        .await;
        match result {
            Ok(Some(value)) => value,
            _ => panic!("{what} attendu dans la sortie : {seen:?}"),
        }
    }

    async fn read_until(process: &mut TerminalProcess, needle: &str) {
        read_for(process, needle, |seen| seen.contains(needle).then_some(())).await;
    }

    /// `marqueur=<nombre>=` dans la sortie (l'écho de la commande montre `$!`, pas un nombre).
    fn number_after(seen: &str, marker: &str) -> Option<i32> {
        seen.split(marker).skip(1).find_map(|rest| {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            let after = rest.get(digits.len()..)?;
            if digits.is_empty() || !after.starts_with('=') {
                return None;
            }
            digits.parse().ok()
        })
    }

    async fn send(process: &TerminalProcess, text: &str) {
        process
            .input
            .send(TerminalInput::Data(text.as_bytes().to_vec()))
            .await
            .expect("entrée du terminal");
    }

    #[test]
    fn la_ligne_stat_se_lit_meme_avec_un_nom_bizarre() {
        assert_eq!(
            parse_stat("4242 (a) b (c) S 1 4242 4242 34816 4242 4194560"),
            Some(('S', 4242))
        );
        assert_eq!(parse_stat("12 (zz) Z 1 12 99 0"), Some(('Z', 99)));
        assert_eq!(parse_stat("illisible"), None);
    }

    #[tokio::test]
    async fn le_shell_lit_une_saisie_et_voit_sa_taille_changer() {
        let mut process = spawn(Path::new("/bin/sh"), 80, 24).expect("terminal");
        send(&process, "stty size; read x; echo \"lu:$x\"\n").await;
        read_until(&mut process, "24 80").await;
        send(&process, "bonjour\n").await;
        read_until(&mut process, "lu:bonjour").await;

        process
            .input
            .send(TerminalInput::Resize {
                cols: 132,
                rows: 50,
            })
            .await
            .expect("redimensionnement");
        send(&process, "stty size\n").await;
        read_until(&mut process, "50 132").await;

        send(&process, "exit 7\n").await;
        let code = tokio::time::timeout(Duration::from_secs(10), &mut process.exit)
            .await
            .expect("fin du shell")
            .expect("code");
        assert_eq!(code, Some(7));
    }

    #[tokio::test]
    async fn l_arret_tue_le_shell_et_ses_enfants() {
        let mut process = spawn(Path::new("/bin/sh"), 80, 24).expect("terminal");
        send(&process, "sleep 300 & echo \"enfant=$!=\"\n").await;
        let child = read_for(&mut process, "pid de l'enfant", |seen| {
            number_after(seen, "enfant=")
        })
        .await;
        process.kill.cancel();
        let code = tokio::time::timeout(Duration::from_secs(10), &mut process.exit)
            .await
            .expect("fin du shell")
            .expect("code");
        assert_eq!(code, None, "tué par un signal");
        let gone = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                // Un zombie non encore récolté compte comme parti.
                let alive = std::fs::read_to_string(format!("/proc/{child}/stat"))
                    .ok()
                    .and_then(|stat| parse_stat(&stat))
                    .is_some_and(|(state, _)| state != 'Z');
                if !alive {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        assert!(gone.is_ok(), "l'enfant {child} doit être terminé");
    }
}
