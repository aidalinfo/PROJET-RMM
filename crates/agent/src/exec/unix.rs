//! Moteur d'exécution Unix : `tokio::process`, groupe de processus dédié.
//!
//! Le script est écrit dans un fichier temporaire privé (0600) et passé à l'interpréteur : il
//! n'apparaît pas dans la ligne de commande visible de tous (`/proc/<pid>/cmdline`, S11), et l'entrée
//! standard reste fermée. L'interpréteur est chef d'un **groupe de processus** à lui : au délai
//! dépassé ou à l'annulation, tout le groupe reçoit `SIGKILL`, enfants compris (lot 2, critère 3).

use std::ffi::OsString;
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

/// Programme qui lance le script : l'interpréteur lui-même, ou une enveloppe qui change de session
/// et de compte avant de l'exécuter (macOS, contexte `LoggedOnUser` : `launchctl asuser <uid> sudo
/// -n -H -u <nom> -- <interpréteur>`). Le chemin du script est ajouté après `args`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launcher {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    /// Compte (uid, gid) qui reçoit le fichier du script (0600) : celui qui doit le lire, quand
    /// l'enveloppe change de compte.
    pub script_owner: Option<(u32, u32)>,
    /// Changement de compte fait par l'agent lui-même, sans enveloppe (Linux, contexte
    /// `LoggedOnUser`).
    pub run_as: Option<RunAs>,
}

impl Launcher {
    /// L'interpréteur seul, dans le compte du service.
    pub fn interpreter(interpreter: &Path) -> Self {
        Self {
            program: interpreter.to_owned(),
            args: Vec::new(),
            script_owner: None,
            run_as: None,
        }
    }

    /// L'interpréteur, lancé sous le compte de `run_as` (qui reçoit aussi le fichier du script).
    pub fn as_user(interpreter: &Path, run_as: RunAs) -> Self {
        Self {
            program: interpreter.to_owned(),
            args: Vec::new(),
            script_owner: Some((run_as.uid, run_as.gid)),
            run_as: Some(run_as),
        }
    }
}

/// Nombre de groupes attendu par `setgroups` (`size_t` sous Linux, `int` ailleurs).
#[cfg(target_os = "linux")]
type GroupCount = libc::size_t;
#[cfg(not(target_os = "linux"))]
type GroupCount = libc::c_int;

#[cfg(target_os = "linux")]
fn group_count(count: usize) -> io::Result<GroupCount> {
    Ok(count)
}

#[cfg(not(target_os = "linux"))]
fn group_count(count: usize) -> io::Result<GroupCount> {
    GroupCount::try_from(count).map_err(|_| io::Error::other("trop de groupes complémentaires"))
}

/// Compte sous lequel l'agent (root) lance un processus : identité complète (uid, gid, groupes
/// complémentaires) et **environnement complet** — celui du service n'est pas hérité.
///
/// Le changement d'identité se fait dans l'enfant, entre `fork` et `exec`, dans cet ordre :
/// `setgroups`, `setgid`, `setuid` (après `setuid`, les deux autres seraient refusés). Il n'utilise
/// pas `Command::uid`/`gid` de la bibliothèque standard : elle les applique **avant** les fonctions
/// `pre_exec`, ce qui interdirait de poser les groupes et, pour le terminal, de prendre le terminal
/// de contrôle en root. Un échec fait échouer le lancement : jamais de repli sur root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunAs {
    pub uid: u32,
    pub gid: u32,
    /// Groupes complémentaires (groupe principal compris).
    pub groups: Vec<u32>,
    pub env: Vec<(OsString, OsString)>,
    /// Répertoire de travail.
    pub cwd: PathBuf,
}

impl RunAs {
    /// Prépare `command` : environnement remplacé, répertoire de travail, changement d'identité
    /// dans l'enfant (après les `pre_exec` déjà posés).
    pub fn apply(&self, command: &mut Command) -> io::Result<()> {
        let groups: Vec<libc::gid_t> = self.groups.clone();
        let count = group_count(groups.len())?;
        let (uid, gid) = (self.uid, self.gid);
        command
            .env_clear()
            .envs(self.env.iter().cloned())
            .current_dir(&self.cwd);
        let switch = move || -> io::Result<()> { switch_identity(uid, gid, &groups, count) };
        // SAFETY : `switch_identity` n'appelle que `getuid`, `getgid`, `setgroups`, `setgid` et
        // `setuid`, sûrs entre `fork` et `exec` ; le tableau des groupes est alloué avant `fork`
        // et seulement lu ici.
        unsafe {
            command.pre_exec(switch);
        }
        Ok(())
    }
}

/// Prend l'identité (`uid`, `gid`, `groups`) dans l'enfant. Sans effet si le processus l'a déjà
/// (tests, qui ne tournent pas en root).
fn switch_identity(
    uid: u32,
    gid: u32,
    groups: &[libc::gid_t],
    count: GroupCount,
) -> io::Result<()> {
    // SAFETY : `getuid` et `getgid` n'ont pas de précondition.
    let (current_uid, current_gid) = unsafe { (libc::getuid(), libc::getgid()) };
    if current_uid == uid && current_gid == gid {
        return Ok(());
    }
    // SAFETY : `groups` pointe sur `count` identifiants valables pendant l'appel.
    if unsafe { libc::setgroups(count, groups.as_ptr()) } == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY : appels sans précondition ; le résultat est vérifié.
    if unsafe { libc::setgid(gid) } == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY : idem.
    if unsafe { libc::setuid(uid) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Exécute `order.script` avec `interpreter` (ex. `/bin/sh`), dans le contexte du service.
pub async fn run_script(
    order: &RunCommand,
    interpreter: &Path,
    context: CommandContext,
) -> CommandFinished {
    run_script_with(order, &Launcher::interpreter(interpreter), context).await
}

/// Exécute `order.script` par `launcher` : `<programme> <args…> <fichier du script>`.
pub async fn run_script_with(
    order: &RunCommand,
    launcher: &Launcher,
    context: CommandContext,
) -> CommandFinished {
    let CommandContext { mut output, cancel } = context;
    let started_at = OffsetDateTime::now_utc();
    let start = Instant::now();
    let finish = |output: crate::exec::OutputSink, status: CommandStatus| {
        output.finish(status, order.context, started_at, start.elapsed())
    };

    let script = match ScriptFile::create(order, launcher.script_owner) {
        Ok(script) => script,
        Err(error) => {
            let reason = format!("écriture du script impossible : {error}");
            return finish(output, CommandStatus::Failed { reason });
        }
    };

    let mut command = Command::new(&launcher.program);
    command
        .args(&launcher.args)
        .arg(script.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .process_group(0);
    if let Some(run_as) = &launcher.run_as
        && let Err(error) = run_as.apply(&mut command)
    {
        let reason = format!("changement de compte impossible : {error}");
        return finish(output, CommandStatus::Failed { reason });
    }
    // Paramètres : après l'environnement du compte cible (qui l'efface et le remplace), pour
    // qu'ils s'y ajoutent ; leurs noms réservés (`PATH`…) sont refusés en amont.
    command.envs(
        order
            .parameters
            .iter()
            .map(|parameter| (&parameter.name, parameter.value.expose())),
    );
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let reason = format!(
                "lancement de {} impossible : {error}",
                launcher.program.display()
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

/// Termine l'interpréteur et **tous ses descendants**, y compris ceux qui ont quitté son groupe ou
/// sa session par `setsid` (filiation suivie par [`crate::proctree::kill_tree`], #14), puis le groupe
/// de processus (ce qui y resterait). Limite : un descendant déjà orphelin (double `fork`) n'est
/// plus rattaché à l'exécution (voir `crate::proctree`).
fn kill_group(pid: Option<u32>) {
    let Some(raw) = pid.and_then(|pid| i32::try_from(pid).ok()) else {
        return;
    };
    crate::proctree::kill_tree(raw);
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

/// Répertoire du fichier de script. Lu par le compte du service : son répertoire temporaire. Lu par
/// un autre compte (`script_owner`) : `/tmp`, que tout compte peut traverser (bit collant). Le
/// répertoire temporaire d'un démon launchd en root (`/var/folders/zz/…/T`, 0700) est fermé à
/// l'utilisateur de la console, qui ne pourrait pas y lire son script (défaut M1, recette macOS).
fn script_dir(owner: Option<(u32, u32)>) -> PathBuf {
    match owner {
        Some(_) => PathBuf::from("/tmp"),
        None => std::env::temp_dir(),
    }
}

/// Fichier de script privé, supprimé à la fin de l'exécution.
struct ScriptFile {
    path: PathBuf,
}

impl ScriptFile {
    fn create(order: &RunCommand, owner: Option<(u32, u32)>) -> io::Result<Self> {
        use std::io::Write;
        let mut suffix = [0u8; 8];
        getrandom::fill(&mut suffix).map_err(|error| io::Error::other(error.to_string()))?;
        let path = script_dir(owner).join(format!(
            "rmm-job-{}-{}.sh",
            order.job_id,
            hex::encode(suffix)
        ));
        // `create_new` (O_EXCL) refuse un fichier ou un lien symbolique déjà présent sous ce nom.
        let mut file = fsutil::create_private(&path)?;
        let script = Self { path };
        if let Some((uid, gid)) = owner {
            std::os::unix::fs::fchown(&file, Some(uid), Some(gid))?;
        }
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

    #[tokio::test]
    async fn une_enveloppe_lance_l_interpreteur_avec_le_script_en_dernier() {
        use rmm_protocol::command::{ExecContext, Shell};
        use rmm_protocol::ids::JobId;
        use rmm_protocol::messages::AgentMessage;

        let order = RunCommand {
            job_id: JobId::new_random(),
            shell: Shell::Sh,
            context: ExecContext::LoggedOnUser,
            script: "echo \"$ENVELOPPE : script lu par $(id -u)\"".into(),
            timeout_secs: 30,
            max_output_bytes: 4096,
            parameters: Vec::new(),
        };
        // Compte courant, lu sur un fichier qu'on vient de créer (le fichier du script lui est
        // donné : sans droits de root, seul ce compte-là est permis).
        use std::os::unix::fs::MetadataExt;
        let probe = tempfile::NamedTempFile::new().expect("fichier");
        let metadata = probe.as_file().metadata().expect("métadonnées");
        let (uid, gid) = (metadata.uid(), metadata.gid());
        // `env A=B sh <script>` : une enveloppe, ses arguments, puis le script.
        let launcher = Launcher {
            program: PathBuf::from("/usr/bin/env"),
            args: vec!["ENVELOPPE=oui".into(), "/bin/sh".into()],
            script_owner: Some((uid, gid)),
            run_as: None,
        };
        let (outbox, mut messages) = crate::Outbox::channel();
        let context = CommandContext {
            output: crate::exec::OutputSink::new(outbox, order.job_id, order.max_output_bytes),
            cancel: tokio_util::sync::CancellationToken::new(),
        };
        let finished = run_script_with(&order, &launcher, context).await;
        assert_eq!(finished.status, CommandStatus::Completed { exit_code: 0 });
        let mut text = String::new();
        while let Ok(message) = messages.try_recv() {
            if let AgentMessage::CommandOutput(chunk) = message {
                text.push_str(&chunk.data);
            }
        }
        assert_eq!(text, format!("oui : script lu par {uid}\n"));
    }

    #[test]
    fn le_script_d_un_autre_compte_est_ecrit_dans_un_repertoire_traversable() {
        use rmm_protocol::command::{ExecContext, Shell};
        use rmm_protocol::ids::JobId;
        use std::os::unix::fs::{MetadataExt, PermissionsExt};

        // Sans autre compte : le répertoire temporaire du service (privé sous macOS en root).
        assert_eq!(script_dir(None), std::env::temp_dir());
        // Pour un autre compte : `/tmp`, traversable par tout compte et collant sur un vrai système
        // (les droits du `/tmp` du bac à sable des tests ne sont pas ceux d'un poste).
        let (uid, gid) = current_ids();
        let dir = script_dir(Some((uid, gid)));
        assert_eq!(dir, PathBuf::from("/tmp"));

        let order = RunCommand {
            job_id: JobId::new_random(),
            shell: Shell::Sh,
            context: ExecContext::LoggedOnUser,
            script: "id -u".into(),
            timeout_secs: 30,
            max_output_bytes: 4096,
            parameters: Vec::new(),
        };
        let script = ScriptFile::create(&order, Some((uid, gid))).expect("script");
        assert_eq!(script.path().parent(), Some(dir.as_path()));
        let metadata = std::fs::metadata(script.path()).expect("métadonnées");
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
        assert_eq!((metadata.uid(), metadata.gid()), (uid, gid));
        let path = script.path().to_owned();
        drop(script);
        assert!(!path.exists(), "script temporaire non supprimé");
    }

    fn current_ids() -> (u32, u32) {
        // SAFETY : `getuid` et `getgid` n'ont pas de précondition.
        unsafe { (libc::getuid(), libc::getgid()) }
    }

    async fn run_with(launcher: &Launcher, script: &str) -> (CommandStatus, String) {
        use rmm_protocol::command::{ExecContext, Shell};
        use rmm_protocol::ids::JobId;
        use rmm_protocol::messages::AgentMessage;

        let order = RunCommand {
            job_id: JobId::new_random(),
            shell: Shell::Sh,
            context: ExecContext::LoggedOnUser,
            script: script.into(),
            timeout_secs: 30,
            max_output_bytes: 4096,
            parameters: Vec::new(),
        };
        let (outbox, mut messages) = crate::Outbox::channel();
        let context = CommandContext {
            output: crate::exec::OutputSink::new(outbox, order.job_id, order.max_output_bytes),
            cancel: tokio_util::sync::CancellationToken::new(),
        };
        let finished = run_script_with(&order, launcher, context).await;
        let mut text = String::new();
        while let Ok(message) = messages.try_recv() {
            if let AgentMessage::CommandOutput(chunk) = message {
                text.push_str(&chunk.data);
            }
        }
        (finished.status, text)
    }

    #[tokio::test]
    async fn un_compte_cible_recoit_son_seul_environnement_et_son_repertoire() {
        let (uid, gid) = current_ids();
        let cwd = tempfile::tempdir().expect("répertoire");
        let run_as = RunAs {
            uid,
            gid,
            groups: vec![gid],
            env: vec![
                ("MARQUE".into(), "oui".into()),
                ("PATH".into(), "/usr/bin:/bin".into()),
            ],
            cwd: cwd.path().to_owned(),
        };
        let launcher = Launcher::as_user(Path::new("/bin/sh"), run_as);
        let (status, text) = run_with(
            &launcher,
            "echo \"$(id -u):$MARQUE:$(pwd):${HOME-sans-home}:${CARGO-sans-cargo}\"",
        )
        .await;
        assert_eq!(status, CommandStatus::Completed { exit_code: 0 }, "{text}");
        // L'environnement du service (HOME, variables de cargo) n'est pas hérité.
        assert_eq!(
            text,
            format!(
                "{uid}:oui:{}:sans-home:sans-cargo\n",
                cwd.path().canonicalize().expect("chemin").display()
            )
        );
    }

    #[tokio::test]
    async fn un_changement_de_compte_impossible_echoue_sans_repli() {
        let (uid, _) = current_ids();
        // Hors root, prendre l'identité de root est refusé par le noyau (EPERM) : le lancement
        // échoue, le script ne tourne pas sous le compte du service. En root (image de
        // construction), le compte `nobody` (65534) est pris pour de bon.
        let target = if uid == 0 { 65_534 } else { 0 };
        let run_as = RunAs {
            uid: target,
            gid: target,
            groups: vec![target],
            env: vec![("PATH".into(), "/usr/bin:/bin".into())],
            cwd: PathBuf::from("/"),
        };
        let mut launcher = Launcher::as_user(Path::new("/bin/sh"), run_as);
        if uid != 0 {
            // Le fichier du script reste au compte courant (le donner à root serait refusé avant
            // même le lancement) : c'est le changement d'identité dans l'enfant qui est éprouvé.
            launcher.script_owner = None;
        }
        let (status, text) = run_with(&launcher, "id -u").await;
        if uid == 0 {
            assert_eq!(status, CommandStatus::Completed { exit_code: 0 });
            assert_eq!(text, "65534\n");
        } else {
            let CommandStatus::Failed { reason } = status else {
                panic!("échec attendu : {status:?} ({text})");
            };
            assert!(
                reason.contains("lancement de /bin/sh impossible"),
                "{reason}"
            );
            assert!(text.is_empty(), "rien n'a tourné : {text}");
        }
    }

    #[tokio::test]
    async fn les_parametres_arrivent_en_variables_d_environnement_hors_ligne_de_commande() {
        use rmm_protocol::command::{ExecContext, ParameterValue, ScriptParameter, Shell};
        use rmm_protocol::ids::JobId;
        use rmm_protocol::messages::AgentMessage;

        let (uid, gid) = current_ids();
        let cwd = tempfile::tempdir().expect("répertoire");
        let run_as = RunAs {
            uid,
            gid,
            groups: vec![gid],
            env: vec![("PATH".into(), "/usr/bin:/bin".into())],
            cwd: cwd.path().to_owned(),
        };
        let parameter = |name: &str, value: &str| ScriptParameter {
            name: name.into(),
            value: ParameterValue::new(value),
        };
        for launcher in [
            Launcher::interpreter(Path::new("/bin/sh")),
            Launcher::as_user(Path::new("/bin/sh"), run_as.clone()),
        ] {
            let order = RunCommand {
                job_id: JobId::new_random(),
                shell: Shell::Sh,
                context: ExecContext::System,
                // `$#` : aucun argument ; `$0` : le fichier du script, pas les valeurs.
                script: "printf '%s|%s|%s|%s' \"$#\" \"$DRY_RUN\" \"$WIFI_KEY\" \"$PATH\"; \
                         case \"$(cat /proc/$$/cmdline 2>/dev/null | tr '\\0' ' ')\" in \
                         *s3cr3t*) echo ' visible' ;; *) echo ' cache' ;; esac"
                    .into(),
                timeout_secs: 30,
                max_output_bytes: 4096,
                parameters: vec![
                    parameter("DRY_RUN", "1"),
                    parameter("WIFI_KEY", "s3cr3t 'avec' \"guillemets\" $et; espaces"),
                ],
            };
            let (outbox, mut messages) = crate::Outbox::channel();
            let context = CommandContext {
                output: crate::exec::OutputSink::new(outbox, order.job_id, order.max_output_bytes),
                cancel: tokio_util::sync::CancellationToken::new(),
            };
            let finished = run_script_with(&order, &launcher, context).await;
            let mut text = String::new();
            while let Ok(message) = messages.try_recv() {
                if let AgentMessage::CommandOutput(chunk) = message {
                    text.push_str(&chunk.data);
                }
            }
            assert_eq!(
                finished.status,
                CommandStatus::Completed { exit_code: 0 },
                "{text}"
            );
            let path = if launcher.run_as.is_some() {
                "/usr/bin:/bin".to_owned()
            } else {
                std::env::var("PATH").unwrap_or_default()
            };
            assert_eq!(
                text,
                format!("0|1|s3cr3t 'avec' \"guillemets\" $et; espaces|{path} cache\n")
            );
        }
    }

    #[test]
    fn un_signal_donne_128_plus_son_numero() {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(exit_code(ExitStatus::from_raw(3 << 8)), 3);
        assert_eq!(exit_code(ExitStatus::from_raw(9)), 137);
    }
}
