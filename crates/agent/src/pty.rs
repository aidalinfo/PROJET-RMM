//! Pseudo-terminal Unix (Linux et macOS) pour le terminal interactif.
//!
//! Le shell est lancé dans une **session** à lui (`setsid`), avec l'esclave du PTY pour terminal de
//! contrôle (`TIOCSCTTY`) : il se comporte comme dans un vrai terminal (invite, saisie, contrôle
//! des tâches, `SIGWINCH` au redimensionnement). Le contrôle des tâches place chaque tâche de fond
//! dans son propre groupe : l'arrêt tue donc **toute la session** du shell (processus dont
//! l'identifiant de session est celui du shell, lus dans `/proc` sous Linux, par `proc_listallpids`
//! et `getsid` sous macOS), enfants compris. Le maître est lu et écrit par deux fils dédiés : ses
//! lectures sont bloquantes.
//!
//! Les deux bouts du terminal sont « fermés à l'exécution » **dès leur ouverture** ([`open_pty`],
//! `O_CLOEXEC` atomique) : un processus lancé au même moment par un autre fil de l'agent (commande
//! sous le compte de l'utilisateur, assistant de bureau…) ne peut pas hériter de l'esclave d'un
//! terminal root (#13). Seul le shell le reçoit, sur ses descripteurs 0, 1 et 2.

use std::ffi::{CStr, OsStr};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use nix::errno::Errno;
use nix::pty::Winsize;
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::exec::unix::RunAs;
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

/// Numéro de requête `ioctl` au type attendu par `libc::ioctl` : `TIOCSCTTY` est un `u32` sous
/// macOS, alors que `ioctl` y prend un `c_ulong` ; sous Linux, les deux sont des `c_ulong`.
fn ioctl_request<T: Into<libc::c_ulong>>(request: T) -> libc::c_ulong {
    request.into()
}

/// Ouvre un pseudo-terminal de `cols` × `rows` : (maître, esclave). Les deux descripteurs sont
/// « fermés à l'exécution » dès leur création : `std` ouvre toujours avec `O_CLOEXEC`, sans la
/// fenêtre qu'`openpty` laissait entre l'ouverture et le marquage, pendant laquelle un `fork` d'un
/// autre fil emportait l'esclave (#13). `O_NOCTTY` : l'agent ne prend pas le terminal pour lui.
fn open_pty(cols: u16, rows: u16) -> io::Result<(OwnedFd, OwnedFd)> {
    let open = |path: &Path| -> io::Result<OwnedFd> {
        OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOCTTY)
            .open(path)
            .map(OwnedFd::from)
    };
    let master = open(Path::new("/dev/ptmx"))?;
    // SAFETY : `master` est le maître ouvert, valable pendant l'appel.
    if unsafe { libc::grantpt(master.as_raw_fd()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY : idem.
    if unsafe { libc::unlockpt(master.as_raw_fd()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let slave = open(&slave_name(&master)?)?;
    let size = winsize(cols, rows);
    // SAFETY : `master` est ouvert ; `size` vit pendant l'appel.
    if unsafe { libc::ioctl(master.as_raw_fd(), ioctl_request(libc::TIOCSWINSZ), &size) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok((master, slave))
}

/// Chemin de l'esclave du maître `master` (`/dev/pts/N`).
#[cfg(target_os = "linux")]
fn slave_name(master: &OwnedFd) -> io::Result<PathBuf> {
    let mut buffer: [libc::c_char; 128] = [0; 128];
    // SAFETY : `buffer` est un tampon de `buffer.len()` octets, valable pendant l'appel ; la
    // fonction y écrit un nom terminé par NUL ou rend un code d'erreur.
    let rc = unsafe { libc::ptsname_r(master.as_raw_fd(), buffer.as_mut_ptr(), buffer.len()) };
    if rc != 0 {
        return Err(io::Error::from_raw_os_error(rc));
    }
    // SAFETY : `ptsname_r` a réussi : `buffer` contient une chaîne terminée par NUL.
    let name = unsafe { CStr::from_ptr(buffer.as_ptr()) };
    Ok(PathBuf::from(OsStr::from_bytes(name.to_bytes())))
}

/// Chemin de l'esclave du maître `master` (`/dev/ttysNNN`). `ptsname` rend un tampon statique :
/// les appels de l'agent sont sérialisés et le nom est copié sous le verrou.
#[cfg(target_os = "macos")]
fn slave_name(master: &OwnedFd) -> io::Result<PathBuf> {
    static PTSNAME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _serialized = PTSNAME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // SAFETY : `master` est le maître ouvert ; le tampon rendu reste valable jusqu'au prochain
    // appel de `ptsname`, que le verrou empêche pendant la copie.
    let name = unsafe { libc::ptsname(master.as_raw_fd()) };
    if name.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY : `ptsname` a réussi : `name` pointe une chaîne terminée par NUL.
    let name = unsafe { CStr::from_ptr(name) };
    Ok(PathBuf::from(OsStr::from_bytes(name.to_bytes())))
}

/// Lance `shell` dans un nouveau pseudo-terminal de `cols` × `rows`, avec l'environnement de
/// l'agent et `TERM=xterm-256color`.
pub fn spawn(shell: &Path, cols: u16, rows: u16) -> io::Result<TerminalProcess> {
    spawn_as(shell, cols, rows, None)
}

/// Comme [`spawn`] ; avec `run_as`, le shell tourne sous ce compte, avec son environnement (et
/// `TERM`), et l'esclave du terminal lui est donné (comme le fait `login`). Le terminal de contrôle
/// est pris avant le changement de compte.
pub fn spawn_as(
    shell: &Path,
    cols: u16,
    rows: u16,
    run_as: Option<&RunAs>,
) -> io::Result<TerminalProcess> {
    let (master, slave) = open_pty(cols, rows)?;
    if let Some(run_as) = run_as {
        give_terminal(&slave, run_as.uid);
    }

    let mut command = Command::new(shell);
    command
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
        if unsafe { libc::ioctl(0, ioctl_request(libc::TIOCSCTTY), 0) } == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    };
    // SAFETY : la fonction ne fait que `setsid` et `ioctl`, sûrs entre `fork` et `exec` ; elle
    // n'alloue pas et ne prend aucun verrou.
    unsafe {
        command.pre_exec(detach);
    }
    // Après `detach` : environnement du compte, puis changement d'identité dans l'enfant.
    if let Some(run_as) = run_as {
        run_as.apply(&mut command)?;
    }
    command.env("TERM", "xterm-256color");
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
                // D'abord la filiation du shell, encore vivant (pas encore récolté : son pid ne
                // peut pas avoir été réattribué) : un descendant passé par `setsid` n'est plus dans
                // sa session (#14).
                if let Some(pid) = pid {
                    crate::proctree::kill_tree(pid);
                }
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

/// Donne l'esclave du terminal au compte `uid` (comme `login`) : `tty`, `mesg` et les programmes
/// qui rouvrent leur terminal fonctionnent. Sans effet hors root ; un échec n'empêche pas le shell
/// de tourner (il garde les descripteurs ouverts), il est journalisé.
fn give_terminal(slave: &OwnedFd, uid: u32) {
    // SAFETY : `geteuid` n'a pas de précondition.
    if unsafe { libc::geteuid() } != 0 {
        return;
    }
    // SAFETY : `slave` est un descripteur ouvert ; `gid_t::MAX` (-1) laisse le groupe inchangé.
    if unsafe { libc::fchown(slave.as_raw_fd(), uid, libc::gid_t::MAX) } == -1 {
        tracing::warn!(
            error = %io::Error::last_os_error(),
            uid,
            "terminal non attribué à l'utilisateur"
        );
    }
}

/// Tue tous les processus de la session `sid` (le shell en est le chef). Plusieurs passes : un processus peut en créer un autre pendant la lecture de `/proc`.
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
#[cfg(target_os = "linux")]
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

/// Processus dont l'identifiant de session est `sid` (macOS : pas de `/proc`). La liste des
/// processus vient de `proc_listallpids` (libproc, dans libSystem), la session de `getsid`. Un
/// zombie peut y figurer : le tuer ne fait rien, et les passes de [`kill_session`] sont bornées.
#[cfg(target_os = "macos")]
fn session_members(sid: i32) -> Vec<i32> {
    // SAFETY : tampon nul et taille 0 : la fonction ne fait que compter les processus.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let Ok(count) = usize::try_from(count) else {
        return Vec::new();
    };
    // Marge : des processus peuvent naître entre les deux appels.
    let capacity = count + 64;
    let mut pids: Vec<libc::pid_t> = vec![0; capacity];
    let bytes = capacity.saturating_mul(std::mem::size_of::<libc::pid_t>());
    let Ok(bytes) = libc::c_int::try_from(bytes) else {
        return Vec::new();
    };
    // SAFETY : `pids` est un tampon de `bytes` octets, valable pendant l'appel ; la fonction y
    // écrit au plus `bytes` octets et rend le nombre de pid écrits.
    let filled = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    let Ok(filled) = usize::try_from(filled) else {
        return Vec::new();
    };
    pids.truncate(filled.min(capacity));
    pids.into_iter()
        .filter(|pid| *pid > 0)
        .filter(|pid| {
            nix::unistd::getsid(Some(Pid::from_raw(*pid)))
                .is_ok_and(|session| session.as_raw() == sid)
        })
        .collect()
}

/// État et session d'une ligne `/proc/<pid>/stat` : `pid (nom) état ppid pgrp session …`. Le nom
/// peut contenir des espaces et des parenthèses : on lit après la dernière `)`.
#[cfg(target_os = "linux")]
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
                let request = ioctl_request(libc::TIOCSWINSZ);
                // SAFETY : `writer` est le maître ouvert ; `size` vit pendant l'appel.
                if unsafe { libc::ioctl(writer.as_raw_fd(), request, &size) } == -1 {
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
    use std::path::PathBuf;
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
    #[cfg(target_os = "linux")]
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

    fn close_on_exec(fd: &OwnedFd) -> bool {
        // SAFETY : `fd` est ouvert pendant l'appel.
        let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFD) };
        assert_ne!(flags, -1, "{}", io::Error::last_os_error());
        flags & libc::FD_CLOEXEC != 0
    }

    #[test]
    fn les_deux_bouts_du_terminal_sont_fermes_a_l_execution_des_l_ouverture() {
        let (master, slave) = open_pty(80, 24).expect("terminal");
        assert!(close_on_exec(&master), "maître");
        assert!(close_on_exec(&slave), "esclave");
    }

    /// Un processus lancé pendant qu'un terminal est ouvert (comme une commande sous le compte de
    /// l'utilisateur lancée par un autre fil) ne reçoit aucun bout du terminal.
    #[cfg(target_os = "linux")]
    #[test]
    fn un_processus_lance_a_cote_n_herite_pas_du_terminal() {
        let (master, slave) = open_pty(80, 24).expect("terminal");
        let slave_path = std::fs::read_link(format!("/proc/self/fd/{}", slave.as_raw_fd()))
            .expect("chemin de l'esclave");
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", "for fd in /proc/self/fd/*; do readlink \"$fd\"; done"])
            .stdin(Stdio::null())
            .output()
            .expect("processus");
        let seen = String::from_utf8_lossy(&output.stdout);
        assert!(
            !seen
                .lines()
                .any(|line| Path::new(line) == slave_path || line.ends_with("ptmx")),
            "{slave_path:?} hérité : {seen}"
        );
        drop((master, slave));
    }

    #[cfg(target_os = "linux")]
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
    async fn un_terminal_sous_un_compte_n_herite_que_son_environnement() {
        // SAFETY : `getuid` et `getgid` n'ont pas de précondition.
        let (current, current_gid) = unsafe { (libc::getuid(), libc::getgid()) };
        // En root (étape test-x11 de l'image de construction), le terminal prend vraiment le
        // compte `nobody` ; ailleurs, le compte courant (pas de changement possible sans root).
        let (uid, gid) = if current == 0 {
            (65_534, 65_534)
        } else {
            (current, current_gid)
        };
        let run_as = RunAs {
            uid,
            gid,
            groups: vec![gid],
            env: vec![
                ("MARQUE".into(), "session".into()),
                ("PATH".into(), "/usr/bin:/bin".into()),
            ],
            cwd: PathBuf::from("/"),
        };
        let mut process = spawn_as(Path::new("/bin/sh"), 80, 24, Some(&run_as)).expect("terminal");
        send(
            &process,
            "echo \"r=$(id -u):$MARQUE:$TERM:$(pwd):${HOME-x}=\"; exit 3\n",
        )
        .await;
        read_until(
            &mut process,
            &format!("r={uid}:session:xterm-256color:/:x="),
        )
        .await;
        let code = tokio::time::timeout(Duration::from_secs(10), &mut process.exit)
            .await
            .expect("fin du shell")
            .expect("code");
        assert_eq!(code, Some(3));
    }

    // Vérification par `/proc` : Linux seulement (sous macOS, à jouer sur un Mac, voir
    // docs/exploitation/agent-macos.md).
    #[cfg(target_os = "linux")]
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
