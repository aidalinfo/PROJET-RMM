//! Arbre des processus (Linux et macOS) : arrêt d'un processus **et de tous ses descendants**,
//! y compris ceux qui ont quitté son groupe ou sa session (`setsid`, #14).
//!
//! Tuer le groupe (`killpg`) ou la session ne suffit pas : un descendant qui a appelé `setsid` n'en
//! fait plus partie. [`kill_tree`] suit donc la **filiation** (`ppid`) : il gèle d'abord la racine
//! puis, passe après passe, chaque descendant trouvé (`SIGSTOP` : un processus gelé ne peut plus
//! rien lancer, et ses enfants restent rattachés à lui), jusqu'à ce qu'une passe n'en trouve plus ;
//! puis il tue tout ce qu'il a gelé (`SIGKILL`).
//!
//! **Limite** (documentée dans le CDC, lot 2 critère 3) : un descendant déjà **orphelin** au moment
//! de l'arrêt (double `fork` : son parent est mort, il a été rattaché à `init` ou à `launchd`)
//! n'a plus de filiation avec l'exécution et n'est pas retrouvé.

use std::collections::{HashMap, HashSet};

use nix::errno::Errno;
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;

/// Passes au plus pour trouver les descendants (chacune gèle ceux qu'elle trouve).
const MAX_PASSES: usize = 16;

/// Descendants de `root` (sans `root`) dans `table`, liste de couples (pid, ppid).
pub fn descendants(root: i32, table: &[(i32, i32)]) -> Vec<i32> {
    let mut children: HashMap<i32, Vec<i32>> = HashMap::new();
    for &(pid, ppid) in table {
        if pid != ppid {
            children.entry(ppid).or_default().push(pid);
        }
    }
    let mut found = Vec::new();
    let mut seen = HashSet::from([root]);
    let mut pending = vec![root];
    while let Some(parent) = pending.pop() {
        for &child in children.get(&parent).map(Vec::as_slice).unwrap_or_default() {
            if seen.insert(child) {
                found.push(child);
                pending.push(child);
            }
        }
    }
    found
}

/// Gèle puis tue `root` et tous ses descendants (voir le module). Sans effet sur un `root` déjà
/// parti. Rend le nombre de descendants tués.
pub fn kill_tree(root: i32) -> usize {
    if root <= 1 {
        return 0;
    }
    signal(root, Signal::SIGSTOP);
    let mut frozen: Vec<i32> = Vec::new();
    let mut known: HashSet<i32> = HashSet::new();
    for _ in 0..MAX_PASSES {
        let fresh: Vec<i32> = descendants(root, &process_table())
            .into_iter()
            .filter(|pid| known.insert(*pid))
            .collect();
        if fresh.is_empty() {
            break;
        }
        for pid in fresh {
            signal(pid, Signal::SIGSTOP);
            frozen.push(pid);
        }
    }
    signal(root, Signal::SIGKILL);
    for pid in &frozen {
        signal(*pid, Signal::SIGKILL);
    }
    frozen.len()
}

fn signal(pid: i32, signal: Signal) {
    match kill(Pid::from_raw(pid), signal) {
        Ok(()) | Err(Errno::ESRCH) => {}
        Err(error) => tracing::warn!(pid, ?signal, %error, "signal non remis"),
    }
}

/// Processus vivants (non zombies) : couples (pid, ppid), lus dans `/proc`.
#[cfg(target_os = "linux")]
pub fn process_table() -> Vec<(i32, i32)> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().to_str()?.parse::<i32>().ok())
        .filter_map(|pid| {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            let (state, ppid) = parse_stat_parent(&stat)?;
            (state != 'Z').then_some((pid, ppid))
        })
        .collect()
}

/// État et parent d'une ligne `/proc/<pid>/stat` : `pid (nom) état ppid …`. Le nom peut contenir
/// des espaces et des parenthèses : on lit après la dernière `)`.
#[cfg(target_os = "linux")]
fn parse_stat_parent(stat: &str) -> Option<(char, i32)> {
    let rest = &stat[stat.rfind(')')? + 1..];
    let mut fields = rest.split_whitespace();
    let state = fields.next()?.chars().next()?;
    let ppid = fields.next()?.parse().ok()?;
    Some((state, ppid))
}

/// Processus : couples (pid, ppid) (macOS : pas de `/proc`). La liste vient de
/// `proc_listallpids`, le parent de `proc_pidinfo(PROC_PIDTBSDINFO)` (libproc, dans libSystem).
#[cfg(target_os = "macos")]
pub fn process_table() -> Vec<(i32, i32)> {
    // SAFETY : tampon nul et taille 0 : la fonction ne fait que compter les processus.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let Ok(count) = usize::try_from(count) else {
        return Vec::new();
    };
    // Marge : des processus peuvent naître entre les deux appels.
    let capacity = count + 64;
    let mut pids: Vec<libc::pid_t> = vec![0; capacity];
    let Ok(bytes) =
        libc::c_int::try_from(capacity.saturating_mul(std::mem::size_of::<libc::pid_t>()))
    else {
        return Vec::new();
    };
    // SAFETY : `pids` est un tampon de `bytes` octets, valable pendant l'appel.
    let filled = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    let Ok(filled) = usize::try_from(filled) else {
        return Vec::new();
    };
    pids.truncate(filled.min(capacity));
    pids.into_iter()
        .filter(|pid| *pid > 0)
        .filter_map(|pid| Some((pid, parent_of(pid)?)))
        .collect()
}

/// Parent de `pid` (macOS), `None` si le processus est parti ou illisible.
#[cfg(target_os = "macos")]
fn parent_of(pid: libc::pid_t) -> Option<i32> {
    // SAFETY : structure C de données simples, valide toute à zéro.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = libc::c_int::try_from(std::mem::size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY : `info` est un tampon de `size` octets, valable pendant l'appel.
    let written = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            std::ptr::addr_of_mut!(info).cast(),
            size,
        )
    };
    if written != size {
        return None;
    }
    i32::try_from(info.pbi_ppid).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_descendants_suivent_la_filiation_et_rien_d_autre() {
        // 10 → 11 → 12 → 13 ; 10 → 14 ; 20 → 21 (étranger) ; 1 → 30 (orphelin).
        let table = [
            (1, 0),
            (10, 1),
            (11, 10),
            (12, 11),
            (13, 12),
            (14, 10),
            (20, 1),
            (21, 20),
            (30, 1),
        ];
        let mut found = descendants(10, &table);
        found.sort_unstable();
        assert_eq!(found, vec![11, 12, 13, 14]);
        assert!(descendants(13, &table).is_empty());
        // Une boucle (pid réutilisé lu entre deux états) ne fait pas tourner la recherche.
        assert_eq!(descendants(40, &[(41, 40), (40, 41)]), vec![41]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn la_ligne_stat_donne_l_etat_et_le_parent() {
        assert_eq!(
            parse_stat_parent("4242 (a) b (c) S 77 4242 4242 34816"),
            Some(('S', 77))
        );
        assert_eq!(parse_stat_parent("illisible"), None);
    }

    /// Un descendant passé par `setsid` (autre session, autre groupe) est tué avec la racine.
    #[cfg(target_os = "linux")]
    #[test]
    fn un_descendant_qui_change_de_session_est_tue_avec_la_racine() {
        use std::io::{BufRead, BufReader};
        use std::process::{Command, Stdio};

        let mut root = Command::new("/bin/sh")
            .args(["-c", "setsid sh -c 'echo $$; exec sleep 300' & sleep 300"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("racine");
        let stdout = root.stdout.take().expect("sortie");
        let mut line = String::new();
        BufReader::new(stdout)
            .read_line(&mut line)
            .expect("lecture");
        let detached: u32 = line.trim().parse().expect("pid du descendant");
        assert!(!crate::exec::unix::process_is_gone(detached));

        let root_pid = i32::try_from(root.id()).expect("pid");
        assert!(kill_tree(root_pid) >= 1);
        root.wait().expect("racine récoltée");
        for _ in 0..200 {
            if crate::exec::unix::process_is_gone(detached) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        panic!("le descendant {detached} tourne encore");
    }
}
