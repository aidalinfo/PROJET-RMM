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
use std::os::unix::fs::{MetadataExt, PermissionsExt};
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

    /// Garde les variables `names` de l'environnement du lanceur à travers `sudo`, qui repart
    /// sinon d'un environnement neuf (`env_reset`) : `--preserve-env=<noms>`. Seuls les noms
    /// figurent dans la ligne de commande, jamais les valeurs (S11). Permis à root par la règle
    /// `root ALL = (ALL) ALL` du `sudoers` de macOS (`ALL` implique `SETENV`).
    #[must_use]
    pub fn preserving_env(mut self, names: &[&str]) -> Self {
        if names.is_empty() {
            return self;
        }
        let flag = OsString::from(format!("--preserve-env={}", names.join(",")));
        // Avant `-u <nom> -- <programme>` : options de `sudo`, pas arguments du programme.
        let at = self
            .args
            .iter()
            .position(|arg| arg == "-u")
            .unwrap_or(self.args.len());
        self.args.insert(at, flag);
        self
    }
}

/// Ce qui empêche `user` d'exécuter un programme : un répertoire qu'il ne peut pas traverser, ou
/// le fichier lui-même qu'il ne peut pas exécuter (`sudo -u` échouerait sur « Permission denied »,
/// recette M2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchBlocker {
    pub path: PathBuf,
    pub mode: u32,
    pub user: String,
}

impl std::fmt::Display for LaunchBlocker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} (droits {:04o}) n'est pas accessible au compte {} : l'assistant de bureau ne peut \
             pas être lancé (le démon corrige les droits au démarrage ; sinon \
             docs/exploitation/agent-macos.md § 6)",
            self.path.display(),
            self.mode,
            self.user
        )
    }
}

/// Le bit `x` qui s'applique à `user` est-il posé ? Propriétaire : bit du propriétaire ; groupe
/// principal : bit du groupe ; sinon bit des autres, **ou** bit du groupe (l'utilisateur peut en
/// être membre secondaire, ce qu'on ne lit pas ici). Ce contrôle ne refuse donc que ce qui est
/// certainement fermé.
fn may_execute(metadata: &std::fs::Metadata, user: &ConsoleUser) -> bool {
    let mode = metadata.permissions().mode();
    if metadata.uid() == user.uid {
        mode & 0o100 != 0
    } else if metadata.gid() == user.gid {
        mode & 0o010 != 0
    } else {
        mode & 0o011 != 0
    }
}

/// Premier obstacle (répertoire parent non traversable, ou programme non exécutable) qui empêche
/// `user` de lancer `program`, vérifié par le démon avant de lancer l'assistant : un refus clair
/// (`helper_launch_failed`) plutôt qu'un assistant qui s'arrête sans rien dire. `None` : rien de
/// certainement bloquant (un chemin illisible est laissé au lancement, qui dira son erreur).
pub fn launch_blocker(program: &Path, user: &ConsoleUser) -> Option<LaunchBlocker> {
    let mut chain: Vec<&Path> = program.ancestors().collect();
    chain.reverse();
    for path in chain {
        if path.as_os_str().is_empty() {
            continue;
        }
        let Ok(metadata) = std::fs::metadata(path) else {
            return None;
        };
        if !may_execute(&metadata, user) {
            return Some(LaunchBlocker {
                path: path.to_owned(),
                mode: metadata.permissions().mode() & 0o7777,
                user: user.name.clone(),
            });
        }
    }
    None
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
    fn un_repertoire_non_traversable_bloque_le_lancement_de_l_assistant() {
        let dir = tempfile::tempdir().expect("répertoire");
        let agent = dir.path().join("rmm-agent");
        let bin = agent.join("bin");
        std::fs::create_dir_all(&bin).expect("bin");
        let program = bin.join("rmm-agent");
        std::fs::write(&program, b"x").expect("binaire");
        let set = |path: &Path, mode: u32| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("droits");
        };
        set(&program, 0o755);
        set(&bin, 0o755);
        set(&agent, 0o700);
        // `tempdir` crée son répertoire en 0700 : on l'ouvre pour ne tester que ce qui est dessous.
        set(dir.path(), 0o755);
        let owner = std::fs::metadata(&agent).expect("métadonnées");
        // Un autre compte, d'un autre groupe : l'utilisateur de la console face à root.
        let alice = ConsoleUser {
            name: "alice".into(),
            uid: owner.uid().wrapping_add(1),
            gid: owner.gid().wrapping_add(1),
        };
        if let Some(above) = launch_blocker(dir.path(), &alice) {
            // Répertoire temporaire du runner sous un parent fermé : rien de vérifiable ici.
            eprintln!("test sans objet : {above}");
            return;
        }

        let blocker = launch_blocker(&program, &alice).expect("bloqué");
        assert_eq!(blocker.path, agent);
        assert_eq!(blocker.mode, 0o700);
        let text = blocker.to_string();
        assert!(text.contains("0700") && text.contains("alice"), "{text}");

        // Droits de la correction M2 : traversée seule, puis bin/ et binaire 0755.
        set(&agent, 0o711);
        assert_eq!(launch_blocker(&program, &alice), None);

        set(&bin, 0o700);
        assert_eq!(launch_blocker(&program, &alice).expect("bin").path, bin);
        set(&bin, 0o755);
        set(&program, 0o700);
        assert_eq!(
            launch_blocker(&program, &alice).expect("binaire").path,
            program
        );

        // Le propriétaire lui-même n'est pas bloqué par un 0700.
        set(&program, 0o755);
        set(&agent, 0o700);
        let me = ConsoleUser {
            uid: owner.uid(),
            ..alice.clone()
        };
        assert_eq!(launch_blocker(&program, &me), None);
        // Groupe : bit du groupe posé, bit des autres non (membre secondaire possible) : pas de
        // refus certain.
        set(&agent, 0o710);
        assert_eq!(launch_blocker(&program, &alice), None);
        // Chemin absent : laissé au lancement.
        assert_eq!(
            launch_blocker(&dir.path().join("absent/rmm-agent"), &alice),
            None
        );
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

    #[test]
    fn les_variables_des_parametres_traversent_sudo_par_leur_nom() {
        let user = ConsoleUser {
            name: "alice".into(),
            uid: 501,
            gid: 20,
        };
        let launch = UserLaunch::new(&user, Path::new("/bin/zsh"));
        assert_eq!(launch.clone().preserving_env(&[]), launch);
        let args: Vec<_> = launch
            .preserving_env(&["DRY_RUN", "WIFI_KEY"])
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
                "--preserve-env=DRY_RUN,WIFI_KEY",
                "-u",
                "alice",
                "--",
                "/bin/zsh"
            ]
        );
    }
}
