//! Utilisateur de la console et exécution dans sa session (contexte `LoggedOnUser`).
//!
//! L'utilisateur « connecté » sous macOS est celui de la **console** (la session graphique au
//! premier plan), lu par `scutil` dans la clé dynamique `State:/Users/ConsoleUser`. Quand personne
//! n'est connecté, la fenêtre de connexion tient la console : `Name` vaut `loginwindow` (UID 0), ce
//! qui doit donner « aucun utilisateur connecté », **jamais** une exécution en root.
//!
//! Lancer un programme pour cet utilisateur demande deux choses distinctes :
//! - `launchctl asuser <uid>` : place le processus dans l'espace d'amorçage Mach de la session de
//!   l'utilisateur (accès à ses services : trousseau, `open`, préférences), **sans changer
//!   d'identité** ;
//! - `sudo -n -H -u <nom>` : change d'identité (UID, groupes, `HOME`), sans mot de passe puisque
//!   l'agent est root, sans jamais rien demander (`-n`).
//!
//! La ligne obtenue est `launchctl asuser <uid> sudo -n -H -u <nom> -- <interpréteur> <script>`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `launchctl` du système.
pub const LAUNCHCTL: &str = "/bin/launchctl";
/// `sudo` du système.
pub const SUDO: &str = "/usr/bin/sudo";
/// `scutil` du système.
pub const SCUTIL: &str = "/usr/sbin/scutil";

/// Utilisateur de la console.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleUser {
    pub name: String,
    pub uid: u32,
    pub gid: u32,
}

/// Lit l'utilisateur de la console dans la sortie de `scutil` (`show State:/Users/ConsoleUser`).
///
/// Seules les clés du dictionnaire de premier niveau comptent (`Name`, `UID`, `GID`) : le tableau
/// `SessionInfo` imbriqué reprend des clés voisines pour chaque session (changement rapide
/// d'utilisateur). `None` si personne n'est connecté (`loginwindow`, UID 0, clé absente).
pub fn parse_console_user(scutil: &str) -> Option<ConsoleUser> {
    let mut depth = 0usize;
    let (mut name, mut uid, mut gid) = (None, None, None);
    for line in scutil.lines() {
        let line = line.trim();
        if line.starts_with('}') {
            depth = depth.saturating_sub(1);
            continue;
        }
        if depth == 1
            && let Some((key, value)) = line.split_once(" : ")
        {
            let value = value.trim();
            match key.trim() {
                "Name" => name = Some(value.to_owned()),
                "UID" => uid = value.parse::<u32>().ok(),
                "GID" => gid = value.parse::<u32>().ok(),
                _ => {}
            }
        }
        if line.ends_with('{') {
            depth += 1;
        }
    }
    let (name, uid) = (name?, uid?);
    if uid == 0 || name.is_empty() || name == "loginwindow" || name.starts_with('_') {
        return None;
    }
    Some(ConsoleUser {
        name,
        uid,
        gid: gid.unwrap_or(20),
    })
}

/// Utilisateur de la console du poste (`None` : personne, ou `scutil` illisible).
pub fn console_user() -> Option<ConsoleUser> {
    let output = Command::new(SCUTIL)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .and_then(|mut child| {
            if let Some(mut stdin) = child.stdin.take() {
                use std::io::Write;
                stdin.write_all(b"show State:/Users/ConsoleUser\n")?;
            }
            child.wait_with_output()
        });
    match output {
        Ok(output) if output.status.success() => {
            parse_console_user(&String::from_utf8_lossy(&output.stdout))
        }
        Ok(output) => {
            tracing::warn!(
                status = %output.status,
                "scutil a échoué : utilisateur de la console inconnu"
            );
            None
        }
        Err(error) => {
            tracing::warn!(%error, "scutil impossible : utilisateur de la console inconnu");
            None
        }
    }
}

/// Programme et arguments qui lancent `program` dans la session de `user`. Le dernier argument
/// (le script) est ajouté par l'appelant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserLaunch {
    pub program: PathBuf,
    pub args: Vec<OsString>,
}

impl UserLaunch {
    /// `launchctl asuser <uid> sudo -n -H -u <nom> -- <program>`.
    pub fn new(user: &ConsoleUser, program: &Path) -> Self {
        Self::with_tools(user, program, Path::new(LAUNCHCTL), Path::new(SUDO))
    }

    /// Outils donnés (tests).
    pub fn with_tools(user: &ConsoleUser, program: &Path, launchctl: &Path, sudo: &Path) -> Self {
        let args = vec![
            OsString::from("asuser"),
            OsString::from(user.uid.to_string()),
            sudo.as_os_str().to_owned(),
            OsString::from("-n"),
            OsString::from("-H"),
            OsString::from("-u"),
            OsString::from(&user.name),
            OsString::from("--"),
            program.as_os_str().to_owned(),
        ];
        Self {
            program: launchctl.to_owned(),
            args,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!("{FIXTURES}/{name}")).expect("sortie de référence")
    }

    #[test]
    fn l_utilisateur_de_la_console_est_lu_au_premier_niveau() {
        let user = parse_console_user(&fixture("scutil-console-user.txt")).expect("utilisateur");
        assert_eq!(
            user,
            ConsoleUser {
                name: "alice".into(),
                uid: 501,
                gid: 20
            }
        );
    }

    #[test]
    fn la_fenetre_de_connexion_n_est_pas_un_utilisateur() {
        assert_eq!(
            parse_console_user(&fixture("scutil-console-loginwindow.txt")),
            None
        );
        assert_eq!(parse_console_user("  No such key\n"), None);
        assert_eq!(parse_console_user(""), None);
    }

    #[test]
    fn avec_plusieurs_sessions_seule_celle_de_la_console_compte() {
        let user = parse_console_user(&fixture("scutil-console-fast-switch.txt")).expect("user");
        assert_eq!(user.name, "bob");
        assert_eq!(user.uid, 502);
    }

    #[test]
    fn le_lancement_passe_par_launchctl_asuser_puis_sudo() {
        let user = ConsoleUser {
            name: "alice".into(),
            uid: 501,
            gid: 20,
        };
        let launch = UserLaunch::new(&user, Path::new("/bin/zsh"));
        assert_eq!(launch.program, PathBuf::from("/bin/launchctl"));
        let args: Vec<_> = launch
            .args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            [
                "asuser",
                "501",
                "/usr/bin/sudo",
                "-n",
                "-H",
                "-u",
                "alice",
                "--",
                "/bin/zsh"
            ]
        );
    }
}
