//! Utilisateur de la console et exécution dans sa session (contexte `LoggedOnUser`).
//!
//! L'utilisateur « connecté » sous macOS est celui de la **console** (la session graphique au
//! premier plan), lu par `SCDynamicStoreCopyConsoleUser` ([`crate::desktop::ffi::console`]) : un nom de
//! compte et un UID, jamais un texte à analyser (issue #285 : le nom complet d'un compte, libre,
//! pouvait masquer ou imiter `Name` et `UID` dans la sortie de `scutil`). L'UID est
//! ensuite cherché dans la base des comptes, qui donne le nom ([`resolve`]) ; si elle se contredit ou ne
//! répond pas, il n'y a **aucun** utilisateur. Quand personne n'est connecté, la fenêtre de connexion tient la console : le nom vaut
//! `loginwindow` (UID 0), ce qui doit donner « aucun utilisateur connecté », **jamais** une exécution
//! en root.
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
use std::sync::{Mutex, PoisonError};

use crate::desktop::ffi::accounts::{self, Account};
use crate::desktop::ffi::console::{self, ConsoleRecord};

/// `launchctl` du système.
pub const LAUNCHCTL: &str = "/bin/launchctl";
/// `sudo` du système.
pub const SUDO: &str = "/usr/bin/sudo";

/// Utilisateur de la console.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleUser {
    pub name: String,
    pub uid: u32,
    pub gid: u32,
}

/// Base des comptes. `Ok(None)` : compte inconnu ; `Err` : base illisible.
pub trait Accounts {
    fn by_uid(&self, uid: u32) -> Result<Option<Account>, String>;
    fn by_name(&self, name: &str) -> Result<Option<Account>, String>;
}

/// Base des comptes du système : `getpwuid_r` et `getpwnam_r` (comptes locaux et d'annuaire).
#[derive(Debug, Default)]
pub struct SystemAccounts;

impl Accounts for SystemAccounts {
    fn by_uid(&self, uid: u32) -> Result<Option<Account>, String> {
        accounts::by_uid(uid)
    }

    fn by_name(&self, name: &str) -> Result<Option<Account>, String> {
        accounts::by_name(name)
    }
}

/// Aucun utilisateur : UID 0, nom vide, fenêtre de connexion, compte de service `_…`.
fn is_nobody(name: &str, uid: u32) -> bool {
    uid == 0 || name.is_empty() || name == "loginwindow" || name.starts_with('_')
}

/// Utilisateur désigné par `record`, d'après la base des comptes.
///
/// L'**UID** fait foi. Le nom est celui que la base donne à cet UID, jamais le nom annoncé, qui peut
/// être un alias ou une autre écriture du même compte. `Ok(None)` : personne ([`is_nobody`]).
/// `Err` : compte inconnu, base illisible, ou nom que `sudo -u` résoudrait vers un autre UID que
/// celui donné à `launchctl asuser` ; l'appelant n'a alors **aucun** utilisateur.
pub fn resolve(
    record: &ConsoleRecord,
    accounts: &dyn Accounts,
) -> Result<Option<ConsoleUser>, String> {
    let uid = record.uid;
    if is_nobody(&record.name, uid) {
        return Ok(None);
    }
    let Account { name, gid, .. } = accounts
        .by_uid(uid)?
        .ok_or_else(|| format!("compte d'UID {uid} inconnu ou annuaire injoignable"))?;
    if is_nobody(&name, uid) {
        return Ok(None);
    }
    // `sudo -u '#<n>'` désigne l'UID <n>, pas un compte qui porterait ce nom.
    if name.starts_with('#') {
        return Err(format!("nom de compte {name:?} refusé (UID {uid})"));
    }
    // Le nom, dans l'autre sens : c'est lui que `sudo -u` résout.
    match accounts.by_name(&name)? {
        Some(named) if named.uid == uid => Ok(Some(ConsoleUser { name, uid, gid })),
        Some(named) => Err(format!(
            "le compte {name:?} a l'UID {}, pas {uid}",
            named.uid
        )),
        None => Err(format!("le compte {name:?} (UID {uid}) est introuvable")),
    }
}

/// Utilisateur de la console du poste (`None` : personne, console illisible, ou compte refusé par
/// [`resolve`]).
pub fn console_user() -> Option<ConsoleUser> {
    let (user, note) = match console::read() {
        Ok(None) => (None, None),
        Ok(Some(record)) => match resolve(&record, &SystemAccounts) {
            Ok(Some(user)) => {
                let note = (user.name != record.name).then(|| {
                    format!(
                        "la console annonce {:?}, la base des comptes {:?} (UID {}) : la base fait foi",
                        record.name, user.name, user.uid
                    )
                });
                (Some(user), note)
            }
            Ok(None) => (None, None),
            Err(reason) => (None, Some(format!("aucun utilisateur retenu : {reason}"))),
        },
        Err(error) => (None, Some(format!("lecture impossible : {error}"))),
    };
    // La console est relue toutes les quelques secondes : une même note n'est journalisée qu'une fois.
    static LAST_NOTE: Mutex<Option<String>> = Mutex::new(None);
    let mut last = LAST_NOTE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(note) = note.as_deref()
        && last.as_deref() != Some(note)
    {
        tracing::warn!(note, "utilisateur de la console");
    }
    *last = note;
    user
}

/// L'utilisateur `uid`, déjà vérifié par [`console_user`], tient-il toujours la console ? L'UID est
/// comparé (et la fenêtre de connexion écartée) sans la base des comptes : une panne passagère de l'annuaire ne ferme pas une prise
/// en main ouverte.
pub fn still_at_console(uid: u32) -> bool {
    match console::read() {
        Ok(record) => holds_console(record.as_ref(), uid),
        Err(error) => {
            tracing::warn!(%error, "utilisateur de la console : lecture impossible");
            false
        }
    }
}

fn holds_console(record: Option<&ConsoleRecord>, uid: u32) -> bool {
    record.is_some_and(|now| now.uid == uid && !is_nobody(&now.name, now.uid))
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

    /// Base des comptes simulée ; `Err` si `broken`.
    #[derive(Default)]
    struct FakeAccounts {
        by_uid: Vec<(u32, Account)>,
        by_name: Vec<(&'static str, Account)>,
        broken: bool,
    }

    impl Accounts for FakeAccounts {
        fn by_uid(&self, uid: u32) -> Result<Option<Account>, String> {
            if self.broken {
                return Err("annuaire injoignable".into());
            }
            let found = self.by_uid.iter().find(|(key, _)| *key == uid);
            Ok(found.map(|(_, account)| account.clone()))
        }

        fn by_name(&self, name: &str) -> Result<Option<Account>, String> {
            let found = self.by_name.iter().find(|(key, _)| *key == name);
            Ok(found.map(|(_, account)| account.clone()))
        }
    }

    fn account(name: &str, uid: u32, gid: u32) -> Account {
        Account {
            name: name.into(),
            uid,
            gid,
        }
    }

    /// root (0) et alice (501, groupe principal 80).
    fn accounts() -> FakeAccounts {
        FakeAccounts {
            by_uid: vec![(0, account("root", 0, 0)), (501, account("alice", 501, 80))],
            by_name: vec![
                ("root", account("root", 0, 0)),
                ("alice", account("alice", 501, 80)),
            ],
            broken: false,
        }
    }

    fn record(name: &str, uid: u32) -> ConsoleRecord {
        ConsoleRecord {
            name: name.into(),
            uid,
        }
    }

    #[test]
    fn l_utilisateur_de_la_console_est_celui_de_la_base_des_comptes() {
        assert_eq!(
            resolve(&record("alice", 501), &accounts()),
            Ok(Some(ConsoleUser {
                name: "alice".into(),
                uid: 501,
                gid: 80
            }))
        );
    }

    #[test]
    fn la_fenetre_de_connexion_et_les_comptes_de_service_ne_sont_pas_des_utilisateurs() {
        // Refusés avant la base des comptes : illisible, elle ne change rien.
        let broken = FakeAccounts {
            broken: true,
            ..accounts()
        };
        for (name, uid) in [
            ("loginwindow", 0),
            ("loginwindow", 501),
            ("root", 0),
            ("alice", 0),
            ("", 501),
            ("_mbsetupuser", 248),
        ] {
            assert_eq!(
                resolve(&record(name, uid), &broken),
                Ok(None),
                "{name} {uid}"
            );
        }
    }

    #[test]
    fn le_nom_annonce_ne_choisit_jamais_le_compte() {
        // `root` : la forgerie de l'issue #285, avec l'UID de la personne à la console. Les autres :
        // alias ou autre écriture d'un compte normal, à ne pas refuser.
        for name in ["root", "Alice", "alice.martin", "alicé"] {
            let user = resolve(&record(name, 501), &accounts());
            let user = user.expect(name).expect(name);
            assert_eq!((user.name.as_str(), user.uid), ("alice", 501), "{name}");
        }
    }

    #[test]
    fn un_uid_sans_compte_est_refuse() {
        for uid in [502, u32::MAX] {
            let refused = resolve(&record("alice", uid), &accounts());
            assert!(refused.is_err(), "{uid} : {refused:?}");
        }
    }

    #[test]
    fn un_compte_de_service_de_la_base_n_est_pas_un_utilisateur() {
        let service = FakeAccounts {
            by_uid: vec![(248, account("_mbsetupuser", 248, 248))],
            ..accounts()
        };
        assert_eq!(resolve(&record("alice", 248), &service), Ok(None));
    }

    #[test]
    fn la_surveillance_suit_l_uid_et_ecarte_la_fenetre_de_connexion() {
        // Nom annoncé différent : même UID, la prise en main continue.
        assert!(holds_console(Some(&record("Alice", 501)), 501));
        assert!(!holds_console(Some(&record("bob", 502)), 501));
        assert!(!holds_console(Some(&record("loginwindow", 0)), 501));
        assert!(!holds_console(Some(&record("loginwindow", 501)), 501));
        assert!(!holds_console(None, 501));
    }

    #[test]
    fn un_nom_que_sudo_resoudrait_vers_un_autre_compte_est_refuse() {
        // Même nom dans deux annuaires : `sudo -u alice` prendrait l'autre UID.
        let mut twins = accounts();
        twins.by_name = vec![("alice", account("alice", 0, 0))];
        assert!(resolve(&record("alice", 501), &twins).is_err());
        twins.by_name.clear();
        assert!(resolve(&record("alice", 501), &twins).is_err());

        // `sudo -u '#0'` désigne l'UID 0, même si un compte porte ce nom.
        let hash = FakeAccounts {
            by_uid: vec![(501, account("#0", 501, 20))],
            by_name: vec![("#0", account("#0", 501, 20))],
            broken: false,
        };
        assert!(resolve(&record("#0", 501), &hash).is_err());
    }

    #[test]
    fn une_base_des_comptes_illisible_ne_donne_aucun_utilisateur() {
        let broken = FakeAccounts {
            broken: true,
            ..accounts()
        };
        assert!(resolve(&record("alice", 501), &broken).is_err());
    }

    /// Sans SystemConfiguration (Linux) : aucun utilisateur, sans plantage.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn sans_systemconfiguration_il_n_y_a_aucun_utilisateur() {
        assert_eq!(console_user(), None);
        assert!(!still_at_console(501));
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
