//! Utilisateurs connectés.
//!
//! Deux sources, réunies (sans doublon, triées) :
//! - **utmp** (`/run/utmp`), lu directement : enregistrements `USER_PROCESS` dont le processus vit
//!   encore. C'est la source historique (Debian 12, Ubuntu 24.04, Rocky 9) ;
//! - les **sessions de `systemd-logind`** (`/run/systemd/sessions/*`, fichiers `CLÉ=valeur`), qui
//!   restent la source fiable quand utmp n'est plus tenu à jour (distributions récentes, où glibc et
//!   systemd abandonnent utmp à cause de son horodatage sur 32 bits).
//!
//! Le format binaire d'utmp est celui de glibc sur Linux 64 bits (x86_64 et aarch64 : enregistrement
//! de 384 octets) ; il est décodé champ par champ, sans `unsafe`.

use std::collections::BTreeSet;
use std::path::Path;

/// Taille d'un enregistrement `struct utmp` (glibc, Linux 64 bits).
pub const UTMP_RECORD: usize = 384;
/// `ut_type` d'une session ouverte.
const USER_PROCESS: i16 = 7;
const PID_OFFSET: usize = 4;
const LINE_OFFSET: usize = 8;
const USER_OFFSET: usize = 44;
const FIELD_LEN: usize = 32;

pub fn logged_on() -> Vec<String> {
    let mut users = BTreeSet::new();
    match std::fs::read("/run/utmp") {
        Ok(bytes) => {
            for entry in parse_utmp(&bytes) {
                if Path::new(&format!("/proc/{}", entry.pid)).exists() {
                    users.insert(entry.user);
                }
            }
        }
        Err(error) => tracing::debug!(%error, "/run/utmp illisible"),
    }
    users.extend(logind_users(Path::new("/run/systemd/sessions")));
    users.into_iter().collect()
}

/// Session ouverte lue dans utmp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UtmpEntry {
    pub pid: i32,
    pub line: String,
    pub user: String,
}

/// Enregistrements `USER_PROCESS` d'un fichier utmp (un reste incomplet en fin de fichier est ignoré).
pub fn parse_utmp(bytes: &[u8]) -> Vec<UtmpEntry> {
    let (records, _rest) = bytes.as_chunks::<UTMP_RECORD>();
    records
        .iter()
        .filter_map(|record| {
            let kind = i16::from_ne_bytes([record[0], record[1]]);
            if kind != USER_PROCESS {
                return None;
            }
            let pid = i32::from_ne_bytes([
                record[PID_OFFSET],
                record[PID_OFFSET + 1],
                record[PID_OFFSET + 2],
                record[PID_OFFSET + 3],
            ]);
            let user = c_field(&record[USER_OFFSET..USER_OFFSET + FIELD_LEN]);
            (!user.is_empty()).then(|| UtmpEntry {
                pid,
                line: c_field(&record[LINE_OFFSET..LINE_OFFSET + FIELD_LEN]),
                user,
            })
        })
        .collect()
}

/// Champ de taille fixe terminé par un octet nul (ou plein).
fn c_field(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

/// Utilisateurs des sessions `systemd-logind` ouvertes (classe `user`, état autre que `closing`).
pub fn logind_users(dir: &Path) -> BTreeSet<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return BTreeSet::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
        .filter_map(|text| session_user(&text))
        .collect()
}

fn session_user(text: &str) -> Option<String> {
    let mut user = None;
    let mut class = None;
    let mut state = None;
    for line in text.lines() {
        match line.split_once('=') {
            Some(("USER", value)) => user = Some(value.trim().to_owned()),
            Some(("CLASS", value)) => class = Some(value.trim().to_owned()),
            Some(("STATE", value)) => state = Some(value.trim().to_owned()),
            _ => {}
        }
    }
    let is_user = class.as_deref().is_none_or(|class| class == "user");
    let open = state.as_deref() != Some("closing");
    user.filter(|user| is_user && open && !user.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(kind: i16, pid: i32, line: &str, user: &str) -> Vec<u8> {
        let mut bytes = vec![0u8; UTMP_RECORD];
        bytes[..2].copy_from_slice(&kind.to_ne_bytes());
        bytes[PID_OFFSET..PID_OFFSET + 4].copy_from_slice(&pid.to_ne_bytes());
        bytes[LINE_OFFSET..LINE_OFFSET + line.len()].copy_from_slice(line.as_bytes());
        bytes[USER_OFFSET..USER_OFFSET + user.len()].copy_from_slice(user.as_bytes());
        bytes
    }

    #[test]
    fn seules_les_sessions_ouvertes_d_utmp_sont_lues() {
        let mut file = record(2, 0, "~", "reboot"); // BOOT_TIME
        file.extend(record(USER_PROCESS, 1234, "pts/0", "alice"));
        file.extend(record(8, 99, "pts/1", "bob")); // DEAD_PROCESS
        file.extend(record(USER_PROCESS, 1240, "tty1", &"x".repeat(FIELD_LEN)));
        file.extend([0u8; 100]); // reste incomplet
        let entries = parse_utmp(&file);
        assert_eq!(entries.len(), 2);
        assert_eq!(
            entries[0],
            UtmpEntry {
                pid: 1234,
                line: "pts/0".into(),
                user: "alice".into()
            }
        );
        assert_eq!(
            entries[1].user.len(),
            FIELD_LEN,
            "nom plein, sans octet nul"
        );
    }

    #[test]
    fn les_sessions_logind_ouvertes_de_classe_user_sont_lues() {
        let dir = tempfile::tempdir().expect("répertoire");
        let write = |name: &str, text: &str| {
            std::fs::write(dir.path().join(name), text).expect("écriture");
        };
        write(
            "2",
            "# This is private data.\nUID=1000\nUSER=alice\nACTIVE=1\nSTATE=active\nREMOTE=0\nCLASS=user\n",
        );
        write(
            "5",
            "UID=1001\nUSER=bob\nSTATE=online\nREMOTE=1\nCLASS=user\n",
        );
        write("c1", "UID=114\nUSER=gdm\nSTATE=online\nCLASS=greeter\n");
        write("7", "UID=1002\nUSER=carol\nSTATE=closing\nCLASS=user\n");
        write("8", "UID=1003\nUSER=dave\nSTATE=active\n");
        let users: Vec<_> = logind_users(dir.path()).into_iter().collect();
        assert_eq!(users, ["alice", "bob", "dave"]);
        assert!(logind_users(&dir.path().join("absent")).is_empty());
    }
}
