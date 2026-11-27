//! Utilisateur connecté à la console et environnement de sa session (contexte `LoggedOnUser`).
//!
//! « Utilisateur connecté » a sous Linux le sens qu'il a sous Windows (session de la console) et
//! macOS (utilisateur de la console) : la **session active du siège `seat0`** tenue par
//! `systemd-logind`, c'est-à-dire celle qui a l'écran, le clavier et la souris du poste. Une session
//! SSH (sans siège, `REMOTE=1`) n'est pas « l'utilisateur connecté » ; l'écran de connexion
//! (`CLASS=greeter`) non plus : personne n'est alors connecté, et l'exécution est **refusée**, jamais
//! repliée sur root.
//!
//! Source : les fichiers d'état de logind, `/run/systemd/seats/seat0` (`ACTIVE=<session>`) et
//! `/run/systemd/sessions/<session>` (`UID`, `USER`, `CLASS`, `TYPE`, `REMOTE`, `STATE`, `DISPLAY`,
//! `SCOPE`…). Ce sont ces fichiers que lit `sd-login`, l'API C publique de libsystemd
//! (`sd_seat_get_active`, `sd_session_get_type`…) : leur format est donc tenu stable d'une version
//! de systemd à l'autre. Le même format est déjà lu par l'inventaire ([`crate::inventory::users`]).
//! Pas de `loginctl` (absent des images minimales) ni de client D-Bus (dépendance de plus).
//!
//! L'environnement de la session (`DISPLAY`, `XAUTHORITY`, `WAYLAND_DISPLAY`, bus D-Bus…) n'est pas
//! dans l'environnement du service : il est relu dans `/proc/<pid>/environ` d'un processus de la
//! session (même groupe de contrôle `…/session-N.scope`), puis **filtré par une liste blanche**.
//! Le reste (`HOME`, `SHELL`, `USER`, `PATH`, `XDG_RUNTIME_DIR`) vient du compte et de logind.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Variables reprises de l'environnement d'un processus de la session (liste blanche). Tout le
/// reste (`LD_PRELOAD`, variables de l'utilisateur…) est ignoré.
pub const SESSION_ENV_ALLOWLIST: &[&str] = &[
    "DISPLAY",
    "XAUTHORITY",
    "WAYLAND_DISPLAY",
    "DBUS_SESSION_BUS_ADDRESS",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_DESKTOP",
    "DESKTOP_SESSION",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
];

/// `PATH` des processus lancés pour l'utilisateur (celui de `login.defs` pour un compte ordinaire,
/// complété des répertoires d'administration).
pub const USER_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// Où lire l'état du système (remplacé dans les tests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionPaths {
    /// État de logind (`/run/systemd`).
    pub logind: PathBuf,
    /// Processus (`/proc`).
    pub proc: PathBuf,
    /// Répertoires d'exécution des utilisateurs (`/run/user`).
    pub runtime: PathBuf,
}

impl SessionPaths {
    pub fn system() -> Self {
        Self {
            logind: PathBuf::from("/run/systemd"),
            proc: PathBuf::from("/proc"),
            runtime: PathBuf::from("/run/user"),
        }
    }
}

/// Type de session, tel que logind le déclare (`TYPE=`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionType {
    X11,
    Wayland,
    Tty,
    /// `mir`, `unspecified`, ou une valeur inconnue de cette version.
    Other(String),
}

impl SessionType {
    fn parse(value: &str) -> Self {
        match value {
            "x11" => Self::X11,
            "wayland" => Self::Wayland,
            "tty" => Self::Tty,
            other => Self::Other(other.to_owned()),
        }
    }

    /// Valeur de `XDG_SESSION_TYPE`.
    pub fn as_str(&self) -> &str {
        match self {
            Self::X11 => "x11",
            Self::Wayland => "wayland",
            Self::Tty => "tty",
            Self::Other(other) => other,
        }
    }
}

/// Session active de la console.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleSession {
    /// Identifiant logind (`2`, `c1`…).
    pub id: String,
    pub uid: u32,
    pub user: String,
    pub kind: SessionType,
    /// `DISPLAY` enregistré par logind (sessions X11).
    pub display: Option<String>,
    /// Unité de la session (`session-2.scope`) : ses processus sont dans ce groupe de contrôle.
    pub scope: Option<String>,
    /// Processus chef de la session.
    pub leader: Option<u32>,
}

/// Échec de la lecture de l'état des sessions.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// Pas de logind (conteneur, système sans systemd) : on ne sait pas qui est connecté.
    #[error(
        "sessions de systemd-logind introuvables ({0}) : impossible de savoir quel utilisateur est \
         connecté"
    )]
    NoLogind(String),
    #[error("état de la session {session} illisible : {source}")]
    Read {
        session: String,
        source: std::io::Error,
    },
    #[error("compte de l'utilisateur {uid} introuvable")]
    UnknownAccount { uid: u32 },
    #[error("compte de l'utilisateur {uid} illisible : {detail}")]
    Account { uid: u32, detail: String },
}

/// Lit un fichier `CLÉ=valeur` de logind (lignes de commentaire et lignes sans `=` ignorées).
pub fn parse_state_file(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.trim().to_owned(), value.trim().to_owned()))
        .collect()
}

/// Un identifiant de session logind sûr à joindre à un chemin.
fn valid_session_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Session décrite par `fields`, si c'est celle d'un utilisateur, locale et ouverte.
pub fn console_session_from(id: &str, fields: &BTreeMap<String, String>) -> Option<ConsoleSession> {
    let get = |key: &str| fields.get(key).map(String::as_str);
    // `CLASS=greeter` (écran de connexion), `lock-screen`, `background` : personne à servir.
    if get("CLASS").is_some_and(|class| class != "user") {
        return None;
    }
    if get("REMOTE") == Some("1") {
        return None;
    }
    if get("STATE").is_some_and(|state| state == "closing") {
        return None;
    }
    let uid = get("UID")?.parse::<u32>().ok()?;
    let user = get("USER").filter(|user| !user.is_empty())?.to_owned();
    Some(ConsoleSession {
        id: id.to_owned(),
        uid,
        user,
        kind: SessionType::parse(get("TYPE").unwrap_or("unspecified")),
        display: get("DISPLAY")
            .filter(|display| !display.is_empty())
            .map(str::to_owned),
        scope: get("SCOPE")
            .filter(|scope| !scope.is_empty())
            .map(str::to_owned),
        leader: get("LEADER").and_then(|leader| leader.parse().ok()),
    })
}

/// Session active de la console (`seat0`) : `Ok(None)` si personne n'y est connecté.
pub fn console_session(paths: &SessionPaths) -> Result<Option<ConsoleSession>, SessionError> {
    let seat = paths.logind.join("seats").join("seat0");
    let seat_text = match std::fs::read_to_string(&seat) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // logind présent mais aucun siège (serveur sans écran) : personne à la console.
            if paths.logind.join("sessions").is_dir() {
                return Ok(None);
            }
            return Err(SessionError::NoLogind(seat.display().to_string()));
        }
        Err(error) => {
            return Err(SessionError::Read {
                session: "seat0".into(),
                source: error,
            });
        }
    };
    let seat_fields = parse_state_file(&seat_text);
    let Some(active) = seat_fields.get("ACTIVE").filter(|id| valid_session_id(id)) else {
        return Ok(None);
    };
    let session_file = paths.logind.join("sessions").join(active);
    let text = match std::fs::read_to_string(&session_file) {
        Ok(text) => text,
        // Session close entre les deux lectures.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(SessionError::Read {
                session: active.clone(),
                source: error,
            });
        }
    };
    Ok(console_session_from(active, &parse_state_file(&text)))
}

/// Compte d'un utilisateur (base des comptes du système).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub name: String,
    pub uid: u32,
    pub gid: u32,
    pub home: PathBuf,
    pub shell: PathBuf,
}

/// Lit le compte `uid` (`getpwuid_r`, donc aussi les comptes d'annuaire via NSS).
pub fn account(uid: u32) -> Result<Account, SessionError> {
    let user = nix::unistd::User::from_uid(nix::unistd::Uid::from_raw(uid))
        .map_err(|error| SessionError::Account {
            uid,
            detail: error.to_string(),
        })?
        .ok_or(SessionError::UnknownAccount { uid })?;
    Ok(Account {
        name: user.name,
        uid,
        gid: user.gid.as_raw(),
        home: user.dir,
        shell: user.shell,
    })
}

/// Groupes complémentaires du compte (`getgrouplist`), groupe principal compris.
pub fn groups(account: &Account) -> Result<Vec<u32>, SessionError> {
    let name =
        std::ffi::CString::new(account.name.as_bytes()).map_err(|_| SessionError::Account {
            uid: account.uid,
            detail: "nom de compte invalide".into(),
        })?;
    let groups = nix::unistd::getgrouplist(&name, nix::unistd::Gid::from_raw(account.gid))
        .map_err(|error| SessionError::Account {
            uid: account.uid,
            detail: format!("groupes illisibles : {error}"),
        })?;
    Ok(groups.into_iter().map(|gid| gid.as_raw()).collect())
}

/// Lit un `environ` (`CLÉ=valeur` séparés par NUL) et ne garde que la liste blanche.
pub fn parse_environ(bytes: &[u8]) -> BTreeMap<String, String> {
    bytes
        .split(|byte| *byte == 0)
        .filter_map(|entry| {
            let entry = std::str::from_utf8(entry).ok()?;
            let (key, value) = entry.split_once('=')?;
            SESSION_ENV_ALLOWLIST
                .contains(&key)
                .then(|| (key.to_owned(), value.to_owned()))
        })
        .collect()
}

/// Où se trouve un processus par rapport à la session (contenu de `/proc/<pid>/cgroup`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Placement {
    /// Ailleurs : ignoré.
    Elsewhere,
    /// Dans la tranche de l'utilisateur (`user-<uid>.slice`), hors de la session : services de
    /// `systemd --user`, où GNOME et Plasma font tourner leurs applications.
    UserSlice,
    /// Dans le groupe de contrôle de la session (`session-N.scope`).
    Scope,
}

fn placement(cgroup: &str, scope: Option<&str>, uid: u32) -> Placement {
    let slice = format!("/user.slice/user-{uid}.slice/");
    let mut best = Placement::Elsewhere;
    for line in cgroup.lines() {
        let Some((_, path)) = line.rsplit_once(':') else {
            continue;
        };
        if scope.is_some_and(|scope| path.rsplit('/').next() == Some(scope)) {
            return Placement::Scope;
        }
        if path.starts_with(&slice) {
            best = Placement::UserSlice;
        }
    }
    best
}

/// Environnement graphique de la session (liste blanche), lu chez un processus du compte de la
/// session. Ordre de préférence : un processus du groupe de contrôle de la session qui porte
/// `DISPLAY` ou `WAYLAND_DISPLAY` ; à défaut, un processus de la tranche de l'utilisateur
/// (applications lancées par `systemd --user`) qui en porte un ; à défaut, le premier processus de
/// la session qui porte une variable de la liste blanche.
pub fn session_process_environment(
    paths: &SessionPaths,
    session: &ConsoleSession,
) -> BTreeMap<String, String> {
    use std::os::unix::fs::MetadataExt;
    let Ok(entries) = std::fs::read_dir(&paths.proc) else {
        return BTreeMap::new();
    };
    let mut pids: Vec<u32> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok())
        .collect();
    pids.sort_unstable();
    let mut graphical_in_slice = None;
    let mut fallback = BTreeMap::new();
    for pid in pids {
        let dir = paths.proc.join(pid.to_string());
        // Seuls les processus du compte de la session : pas un programme privilégié du scope.
        if std::fs::metadata(&dir).map(|meta| meta.uid()).ok() != Some(session.uid) {
            continue;
        }
        let Ok(cgroup) = std::fs::read_to_string(dir.join("cgroup")) else {
            continue;
        };
        let place = placement(&cgroup, session.scope.as_deref(), session.uid);
        if place == Placement::Elsewhere {
            continue;
        }
        let Ok(environ) = std::fs::read(dir.join("environ")) else {
            continue;
        };
        let env = parse_environ(&environ);
        let graphical = env.contains_key("DISPLAY") || env.contains_key("WAYLAND_DISPLAY");
        match place {
            Placement::Scope if graphical => return env,
            Placement::Scope if fallback.is_empty() => fallback = env,
            Placement::UserSlice if graphical && graphical_in_slice.is_none() => {
                graphical_in_slice = Some(env);
            }
            _ => {}
        }
    }
    graphical_in_slice.unwrap_or(fallback)
}

/// Fichier d'autorisation X11 quand aucun processus de la session ne le donne : celui de GDM
/// (`/run/user/<uid>/gdm/Xauthority`), sinon `~/.Xauthority` (LightDM, startx…), s'il existe.
fn default_xauthority(runtime: &Path, home: &Path) -> Option<PathBuf> {
    [
        runtime.join("gdm").join("Xauthority"),
        home.join(".Xauthority"),
    ]
    .into_iter()
    .find(|path| path.is_file())
}

/// Environnement complet d'un processus lancé pour l'utilisateur de `session` : compte, logind,
/// répertoire d'exécution, puis variables de la session (liste blanche). Aucune variable du
/// service n'y passe.
pub fn user_environment(
    paths: &SessionPaths,
    session: &ConsoleSession,
    account: &Account,
) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    let text = |path: &Path| path.as_os_str().to_string_lossy().into_owned();
    env.insert("HOME".to_owned(), text(&account.home));
    env.insert("USER".to_owned(), account.name.clone());
    env.insert("LOGNAME".to_owned(), account.name.clone());
    env.insert("SHELL".to_owned(), text(&account.shell));
    env.insert("PATH".to_owned(), USER_PATH.to_owned());
    env.insert("XDG_SESSION_ID".to_owned(), session.id.clone());
    env.insert(
        "XDG_SESSION_TYPE".to_owned(),
        session.kind.as_str().to_owned(),
    );
    let runtime = paths.runtime.join(account.uid.to_string());
    if runtime.is_dir() {
        let bus = runtime.join("bus");
        if bus.exists() {
            env.insert(
                "DBUS_SESSION_BUS_ADDRESS".to_owned(),
                format!("unix:path={}", text(&bus)),
            );
        }
        env.insert("XDG_RUNTIME_DIR".to_owned(), text(&runtime));
    }
    if let Some(display) = &session.display {
        env.insert("DISPLAY".to_owned(), display.clone());
    }
    env.extend(session_process_environment(paths, session));
    if session.kind == SessionType::X11
        && !env.contains_key("XAUTHORITY")
        && let Some(path) = default_xauthority(&runtime, &account.home)
    {
        env.insert("XAUTHORITY".to_owned(), text(&path));
    }
    env
}

/// Tout ce qu'il faut pour lancer un processus dans la session de l'utilisateur connecté.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserContext {
    pub session: ConsoleSession,
    pub account: Account,
    /// Groupes complémentaires (`setgroups`), groupe principal compris.
    pub groups: Vec<u32>,
    pub env: BTreeMap<String, String>,
    /// Répertoire de travail ([`working_dir`]).
    pub cwd: PathBuf,
}

/// Répertoire de travail d'un processus lancé pour `account` : son répertoire personnel s'il est
/// traversable par l'agent (`access(X_OK)`), `/` sinon (compte sans répertoire, montage absent).
pub fn working_dir(account: &Account) -> PathBuf {
    let usable = account.home.is_dir()
        && nix::unistd::access(&account.home, nix::unistd::AccessFlags::X_OK).is_ok();
    if usable {
        account.home.clone()
    } else {
        PathBuf::from("/")
    }
}

/// Utilisateur connecté à la console et son contexte ; `Ok(None)` : personne.
pub fn logged_on_user(paths: &SessionPaths) -> Result<Option<UserContext>, SessionError> {
    let Some(session) = console_session(paths)? else {
        return Ok(None);
    };
    let account = account(session.uid)?;
    let groups = groups(&account)?;
    let env = user_environment(paths, &session, &account);
    let cwd = working_dir(&account);
    Ok(Some(UserContext {
        session,
        account,
        groups,
        env,
        cwd,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SESSION_X11: &str = "# This is private data. Do not parse.\nUID=1000\nUSER=alice\n\
        ACTIVE=1\nIS_DISPLAY=1\nSTATE=active\nREMOTE=0\nTYPE=x11\nCLASS=user\n\
        SCOPE=session-2.scope\nSEAT=seat0\nDISPLAY=:0\nLEADER=812\n";

    struct Fixture {
        _dir: tempfile::TempDir,
        paths: SessionPaths,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("répertoire");
            let paths = SessionPaths {
                logind: dir.path().join("systemd"),
                proc: dir.path().join("proc"),
                runtime: dir.path().join("user"),
            };
            for sub in ["systemd/seats", "systemd/sessions", "proc", "user"] {
                std::fs::create_dir_all(dir.path().join(sub)).expect("arborescence");
            }
            Self { _dir: dir, paths }
        }

        fn seat(&self, text: &str) {
            std::fs::write(self.paths.logind.join("seats/seat0"), text).expect("siège");
        }

        fn session(&self, id: &str, text: &str) {
            std::fs::write(self.paths.logind.join("sessions").join(id), text).expect("session");
        }

        /// Processus factice de l'utilisateur courant (les fichiers lui appartiennent).
        fn process(&self, pid: u32, cgroup: &str, environ: &[&str]) {
            let dir = self.paths.proc.join(pid.to_string());
            std::fs::create_dir_all(&dir).expect("processus");
            std::fs::write(dir.join("cgroup"), cgroup).expect("cgroup");
            let mut bytes = Vec::new();
            for entry in environ {
                bytes.extend_from_slice(entry.as_bytes());
                bytes.push(0);
            }
            std::fs::write(dir.join("environ"), bytes).expect("environ");
        }
    }

    fn current_uid() -> u32 {
        nix::unistd::getuid().as_raw()
    }

    #[test]
    fn la_session_active_du_siege_est_l_utilisateur_connecte() {
        let fixture = Fixture::new();
        fixture
            .seat("# This is private data. Do not parse.\nIS_SEAT0=1\nACTIVE=2\nACTIVE_UID=1000\n");
        fixture.session("2", SESSION_X11);
        fixture.session("5", &SESSION_X11.replace("USER=alice", "USER=bob"));
        let session = console_session(&fixture.paths)
            .expect("lecture")
            .expect("session");
        assert_eq!(session.id, "2");
        assert_eq!(session.uid, 1000);
        assert_eq!(session.user, "alice");
        assert_eq!(session.kind, SessionType::X11);
        assert_eq!(session.display.as_deref(), Some(":0"));
        assert_eq!(session.scope.as_deref(), Some("session-2.scope"));
        assert_eq!(session.leader, Some(812));
    }

    #[test]
    fn personne_a_la_console_ne_donne_aucun_utilisateur() {
        let fixture = Fixture::new();
        // Siège sans session active (écran éteint, aucun gestionnaire de connexion).
        fixture.seat("IS_SEAT0=1\nCAN_GRAPHICAL=1\n");
        assert_eq!(console_session(&fixture.paths).expect("lecture"), None);
        // Session active disparue entre les deux lectures.
        fixture.seat("ACTIVE=9\n");
        assert_eq!(console_session(&fixture.paths).expect("lecture"), None);
        // Identifiant qui sortirait du répertoire : ignoré.
        fixture.seat("ACTIVE=../../etc/passwd\n");
        assert_eq!(console_session(&fixture.paths).expect("lecture"), None);
    }

    #[test]
    fn l_ecran_de_connexion_une_session_distante_ou_qui_se_ferme_ne_comptent_pas() {
        let fixture = Fixture::new();
        fixture.seat("ACTIVE=c1\n");
        fixture.session(
            "c1",
            "UID=120\nUSER=gdm\nSTATE=active\nREMOTE=0\nTYPE=wayland\nCLASS=greeter\n",
        );
        assert_eq!(console_session(&fixture.paths).expect("lecture"), None);

        let remote = SESSION_X11.replace("REMOTE=0", "REMOTE=1");
        assert_eq!(console_session_from("3", &parse_state_file(&remote)), None);
        let closing = SESSION_X11.replace("STATE=active", "STATE=closing");
        assert_eq!(console_session_from("3", &parse_state_file(&closing)), None);
        let no_uid = SESSION_X11.replace("UID=1000\n", "");
        assert_eq!(console_session_from("3", &parse_state_file(&no_uid)), None);
    }

    #[test]
    fn une_console_texte_ou_wayland_est_reconnue_avec_son_type() {
        let tty = SESSION_X11
            .replace("TYPE=x11", "TYPE=tty")
            .replace("DISPLAY=:0\n", "");
        let session = console_session_from("4", &parse_state_file(&tty)).expect("session");
        assert_eq!(session.kind, SessionType::Tty);
        assert_eq!(session.display, None);
        let wayland = SESSION_X11.replace("TYPE=x11", "TYPE=wayland");
        let session = console_session_from("4", &parse_state_file(&wayland)).expect("session");
        assert_eq!(session.kind, SessionType::Wayland);
        assert_eq!(session.kind.as_str(), "wayland");
        let mir = SESSION_X11.replace("TYPE=x11", "TYPE=mir");
        let session = console_session_from("4", &parse_state_file(&mir)).expect("session");
        assert_eq!(session.kind, SessionType::Other("mir".into()));
    }

    #[test]
    fn sans_logind_l_erreur_est_explicite() {
        let dir = tempfile::tempdir().expect("répertoire");
        let paths = SessionPaths {
            logind: dir.path().join("absent"),
            proc: dir.path().join("proc"),
            runtime: dir.path().join("user"),
        };
        let error = console_session(&paths).expect_err("pas de logind");
        assert!(matches!(error, SessionError::NoLogind(_)));
        assert!(error.to_string().contains("systemd-logind"));

        // logind présent, sans siège (serveur sans écran) : personne, pas une erreur.
        std::fs::create_dir_all(dir.path().join("absent/sessions")).expect("sessions");
        assert_eq!(console_session(&paths).expect("lecture"), None);
    }

    #[test]
    fn l_environnement_ne_garde_que_la_liste_blanche() {
        let env = parse_environ(
            b"DISPLAY=:1\0XAUTHORITY=/run/user/1000/gdm/Xauthority\0LD_PRELOAD=/tmp/x.so\0\
              PATH=/home/alice/bin\0LANG=fr_FR.UTF-8\0sans-egal\0\xff\xfe=1\0",
        );
        assert_eq!(env.get("DISPLAY").map(String::as_str), Some(":1"));
        assert_eq!(
            env.get("XAUTHORITY").map(String::as_str),
            Some("/run/user/1000/gdm/Xauthority")
        );
        assert_eq!(env.get("LANG").map(String::as_str), Some("fr_FR.UTF-8"));
        assert!(!env.contains_key("LD_PRELOAD"));
        assert!(!env.contains_key("PATH"));
        assert_eq!(env.len(), 3);
    }

    #[test]
    fn l_environnement_vient_d_un_processus_de_la_session() {
        let fixture = Fixture::new();
        let uid = current_uid();
        let session = ConsoleSession {
            id: "2".into(),
            uid,
            user: "alice".into(),
            kind: SessionType::X11,
            display: Some(":0".into()),
            scope: Some("session-2.scope".into()),
            leader: Some(10),
        };
        // Processus d'une autre session : ignoré.
        fixture.process(
            5,
            "0::/user.slice/user-1000.slice/session-7.scope\n",
            &["DISPLAY=:7"],
        );
        // Chef de session sans affichage (gdm-session-worker) : repli seulement.
        fixture.process(
            10,
            "0::/user.slice/user-1000.slice/session-2.scope\n",
            &["LANG=fr_FR.UTF-8"],
        );
        // Processus graphique de la session : retenu.
        fixture.process(
            20,
            "12:pids:/user.slice/user-1000.slice/session-2.scope\n\
             0::/user.slice/user-1000.slice/session-2.scope\n",
            &[
                "DISPLAY=:1",
                "XAUTHORITY=/home/alice/.Xauthority",
                "LD_PRELOAD=x",
            ],
        );
        let runtime = fixture.paths.runtime.join(uid.to_string());
        std::fs::create_dir_all(&runtime).expect("répertoire d'exécution");
        std::fs::write(runtime.join("bus"), b"").expect("bus");

        let account = Account {
            name: "alice".into(),
            uid,
            gid: 1000,
            home: PathBuf::from("/home/alice"),
            shell: PathBuf::from("/bin/bash"),
        };
        let env = user_environment(&fixture.paths, &session, &account);
        let get = |key: &str| env.get(key).map(String::as_str);
        assert_eq!(
            get("DISPLAY"),
            Some(":1"),
            "le processus graphique l'emporte"
        );
        assert_eq!(get("XAUTHORITY"), Some("/home/alice/.Xauthority"));
        assert_eq!(get("HOME"), Some("/home/alice"));
        assert_eq!(get("USER"), Some("alice"));
        assert_eq!(get("LOGNAME"), Some("alice"));
        assert_eq!(get("SHELL"), Some("/bin/bash"));
        assert_eq!(get("PATH"), Some(USER_PATH));
        assert_eq!(get("XDG_SESSION_TYPE"), Some("x11"));
        assert_eq!(get("XDG_SESSION_ID"), Some("2"));
        let runtime_text = runtime.display().to_string();
        assert_eq!(get("XDG_RUNTIME_DIR"), Some(runtime_text.as_str()));
        assert_eq!(
            get("DBUS_SESSION_BUS_ADDRESS"),
            Some(format!("unix:path={runtime_text}/bus").as_str())
        );
        assert!(!env.contains_key("LD_PRELOAD"));
        assert!(!env.contains_key("LANG"), "repli non utilisé");
    }

    #[test]
    fn sans_processus_graphique_le_display_de_logind_reste() {
        let fixture = Fixture::new();
        let session = ConsoleSession {
            id: "2".into(),
            uid: current_uid(),
            user: "alice".into(),
            kind: SessionType::X11,
            display: Some(":0".into()),
            scope: Some("session-2.scope".into()),
            leader: None,
        };
        fixture.process(
            10,
            "0::/user.slice/user-1000.slice/session-2.scope\n",
            &["LANG=C.UTF-8"],
        );
        let account = Account {
            name: "alice".into(),
            uid: session.uid,
            gid: 1000,
            home: PathBuf::from("/home/alice"),
            shell: PathBuf::from("/bin/sh"),
        };
        let env = user_environment(&fixture.paths, &session, &account);
        assert_eq!(env.get("DISPLAY").map(String::as_str), Some(":0"));
        assert_eq!(env.get("LANG").map(String::as_str), Some("C.UTF-8"));
        assert!(!env.contains_key("XDG_RUNTIME_DIR"), "répertoire absent");
    }

    #[test]
    fn hors_du_scope_un_processus_graphique_de_la_tranche_utilisateur_sert() {
        let fixture = Fixture::new();
        let uid = current_uid();
        let session = ConsoleSession {
            id: "3".into(),
            uid,
            user: "alice".into(),
            kind: SessionType::X11,
            display: Some(":0".into()),
            scope: Some("session-3.scope".into()),
            leader: None,
        };
        // Lanceur de la session sans affichage, application de `systemd --user` avec affichage,
        // processus d'un autre compte (tranche différente) ignoré.
        fixture.process(
            10,
            &format!("0::/user.slice/user-{uid}.slice/session-3.scope\n"),
            &["LANG=fr_FR.UTF-8"],
        );
        fixture.process(
            11,
            &format!(
                "0::/user.slice/user-{}.slice/user@.service/app.slice/x.scope\n",
                uid + 1
            ),
            &["DISPLAY=:9"],
        );
        fixture.process(
            12,
            &format!("0::/user.slice/user-{uid}.slice/user@{uid}.service/app.slice/term.scope\n"),
            &["DISPLAY=:0", "XAUTHORITY=/run/user/1000/gdm/Xauthority"],
        );
        let env = session_process_environment(&fixture.paths, &session);
        assert_eq!(env.get("DISPLAY").map(String::as_str), Some(":0"));
        assert_eq!(
            env.get("XAUTHORITY").map(String::as_str),
            Some("/run/user/1000/gdm/Xauthority")
        );
    }

    #[test]
    fn sans_xauthority_connu_celui_de_gdm_puis_du_compte_sert() {
        let fixture = Fixture::new();
        let uid = current_uid();
        let home = fixture.paths.proc.parent().expect("racine").join("home");
        std::fs::create_dir_all(&home).expect("maison");
        let session = ConsoleSession {
            id: "2".into(),
            uid,
            user: "alice".into(),
            kind: SessionType::X11,
            display: Some(":0".into()),
            scope: Some("session-2.scope".into()),
            leader: None,
        };
        let account = Account {
            name: "alice".into(),
            uid,
            gid: 1000,
            home: home.clone(),
            shell: PathBuf::from("/bin/sh"),
        };
        let env = user_environment(&fixture.paths, &session, &account);
        assert!(!env.contains_key("XAUTHORITY"), "aucun fichier : rien");

        std::fs::write(home.join(".Xauthority"), b"cookie").expect("fichier");
        let env = user_environment(&fixture.paths, &session, &account);
        let home_file = home.join(".Xauthority").display().to_string();
        assert_eq!(env.get("XAUTHORITY"), Some(&home_file));

        let gdm = fixture.paths.runtime.join(uid.to_string()).join("gdm");
        std::fs::create_dir_all(&gdm).expect("gdm");
        std::fs::write(gdm.join("Xauthority"), b"cookie").expect("fichier");
        let env = user_environment(&fixture.paths, &session, &account);
        let gdm_file = gdm.join("Xauthority").display().to_string();
        assert_eq!(env.get("XAUTHORITY"), Some(&gdm_file));
    }

    #[test]
    fn le_compte_courant_se_lit_avec_ses_groupes() {
        let uid = current_uid();
        let account = account(uid).expect("compte courant");
        assert_eq!(account.uid, uid);
        assert!(!account.name.is_empty());
        let groups = groups(&account).expect("groupes");
        assert!(groups.contains(&account.gid), "groupe principal inclus");
        // Un uid sans compte : erreur explicite.
        let error = super::account(4_000_000_000).expect_err("compte inexistant");
        assert!(matches!(error, SessionError::UnknownAccount { .. }));
    }
}
