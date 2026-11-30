//! Icône des sessions de techniciens, côté service, commune aux trois systèmes (macOS : ADR 0021).
//!
//! Tant qu'un utilisateur tient la console (relu toutes les [`CONSOLE_POLL`]), le service garde dans
//! sa session un **assistant** (`rmm-agent menubar-helper` sous macOS, `tray-helper` ailleurs),
//! lancé par la plateforme ([`TrayPlatform::launch`]) et relié par ses tubes standard :
//!
//! - à chaque changement du registre des sessions ([`Activity`]), de la connexion au serveur ou du
//!   poste, l'état complet part sur son entrée, une ligne JSON ([`MenuState`]) ;
//! - chaque ligne de sa sortie est une demande de l'utilisateur ([`HelperRequest`]) : mettre fin à
//!   une session ([`Activity::close_by_user`], motif « fermée par l'utilisateur du poste ») ;
//! - sa sortie d'erreur va au journal du service.
//!
//! L'utilisateur de la console change (déconnexion, changement d'utilisateur) : l'entrée de
//! l'assistant est fermée (il s'arrête), un autre est lancé pour le nouvel utilisateur. Un assistant
//! qui s'arrête vite (interface graphique absente, binaire inaccessible) est relancé avec un délai
//! croissant, plafonné à [`RETRY_MAX`]. Jamais bloquant pour le reste de l'agent.
//!
//! Testé sous Linux avec un faux assistant (`sh`) ; chaque système fournit sa [`TrayPlatform`].

use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use rmm_desktop::tray::{
    Device, HelperRequest, MAX_LINE, MenuSession, MenuState, decode_line, encode_line,
};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

use crate::activity::{ActiveSession, Activity};

/// Relecture de l'utilisateur de la console.
const CONSOLE_POLL: Duration = Duration::from_secs(5);
/// Délai laissé à l'assistant pour s'arrêter après la fermeture de son entrée.
const STOP_GRACE: Duration = Duration::from_secs(3);
/// Délai d'écriture d'un état : au-delà, l'assistant ne lit plus, il est arrêté.
const WRITE_TIMEOUT: Duration = Duration::from_secs(2);
/// Un assistant arrêté avant ce délai compte comme un échec de lancement.
const QUICK_EXIT: Duration = Duration::from_secs(30);
/// Délai avant de relancer après un premier échec, doublé à chaque échec suivant.
const RETRY_MIN: Duration = Duration::from_secs(5);
const RETRY_MAX: Duration = Duration::from_secs(300);
/// Demandes en attente venant de l'assistant.
const REQUEST_QUEUE: usize = 16;

/// Utilisateur de la console, tel que la plateforme le reconnaît.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleSession {
    /// Identité stable de la session (UID, numéro de session Windows et compte…) : un changement
    /// relance l'assistant.
    pub key: String,
    /// Nom du compte, pour le journal.
    pub name: String,
}

/// Processus de l'assistant.
#[async_trait]
pub trait HelperProcess: Send {
    /// Attend sa fin.
    async fn wait(&mut self) -> io::Result<()>;
    /// Le tue.
    async fn kill(&mut self) -> io::Result<()>;
}

#[async_trait]
impl HelperProcess for tokio::process::Child {
    async fn wait(&mut self) -> io::Result<()> {
        tokio::process::Child::wait(self).await.map(|_| ())
    }

    async fn kill(&mut self) -> io::Result<()> {
        tokio::process::Child::kill(self).await
    }
}

/// Assistant lancé, avec ses tubes.
pub struct Launched {
    pub stdin: Box<dyn AsyncWrite + Unpin + Send>,
    pub stdout: Box<dyn AsyncRead + Unpin + Send>,
    pub stderr: Option<Box<dyn AsyncRead + Unpin + Send>>,
    pub process: Box<dyn HelperProcess>,
}

impl Launched {
    /// D'un processus `tokio` lancé avec ses trois tubes (`Stdio::piped()`).
    pub fn from_child(mut child: tokio::process::Child) -> Result<Self, String> {
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err("tubes de l'assistant absents".into());
        };
        let stderr = child
            .stderr
            .take()
            .map(|stderr| Box::new(stderr) as Box<dyn AsyncRead + Unpin + Send>);
        Ok(Self {
            stdin: Box::new(stdin),
            stdout: Box::new(stdout),
            stderr,
            process: Box::new(child),
        })
    }
}

/// Ce que chaque système fournit.
pub trait TrayPlatform: Send + Sync + 'static {
    /// Utilisateur de la console (bloquant : appelé hors du moteur asynchrone). `None` : personne,
    /// ou écran de connexion.
    fn console_session(&self) -> Option<ConsoleSession>;
    /// Lance l'assistant dans la session `session`, sous son compte (appelé dans le moteur
    /// asynchrone : rapide, sans attente).
    fn launch(&self, session: &ConsoleSession) -> Result<Launched, String>;
    /// Le poste, vu par l'utilisateur (bloquant).
    fn device(&self) -> Device;
}

/// Assistant en cours pour la session `key`.
struct Running {
    key: String,
    stdin: Box<dyn AsyncWrite + Unpin + Send>,
    process: Box<dyn HelperProcess>,
    started: Instant,
    requests: mpsc::Receiver<HelperRequest>,
}

enum Event {
    Shutdown,
    /// Relecture périodique, changement des sessions ou de la connexion : état à renvoyer.
    Update,
    /// Demande de l'assistant ; `None` : sa sortie est fermée (il s'est arrêté).
    Request(Option<HelperRequest>),
}

/// Garde l'icône jusqu'à l'annulation de `shutdown`. `connected` : canal de contrôle établi
/// (icône grisée sinon).
pub async fn run(
    platform: Arc<dyn TrayPlatform>,
    activity: Activity,
    mut connected: watch::Receiver<bool>,
    shutdown: CancellationToken,
) {
    let mut sessions = activity.subscribe();
    let mut helper: Option<Running> = None;
    // Dernier état remis à l'assistant : rien n'est renvoyé s'il n'a pas changé.
    let mut sent: Option<MenuState> = None;
    let mut failures = 0u32;
    let mut next_attempt = Instant::now();
    let mut last_error: Option<String> = None;
    loop {
        let console = Arc::clone(&platform);
        let user = tokio::task::spawn_blocking(move || console.console_session())
            .await
            .ok()
            .flatten();
        let wanted = user.as_ref().map(|user| user.key.as_str());
        if helper
            .as_ref()
            .is_some_and(|running| Some(running.key.as_str()) != wanted)
        {
            tracing::info!("utilisateur de la console changé : icône des sessions relancée");
            stop(helper.take()).await;
        }
        if helper.is_none()
            && let Some(user) = &user
            && Instant::now() >= next_attempt
        {
            match start(platform.as_ref(), user) {
                Ok(running) => {
                    tracing::info!(user = %user.name, "icône des sessions lancée");
                    last_error = None;
                    helper = Some(running);
                    sent = None;
                }
                Err(error) => {
                    failures = failures.saturating_add(1);
                    next_attempt = Instant::now() + retry_delay(failures);
                    // Un même échec n'est journalisé qu'une fois.
                    if last_error.as_deref() != Some(error.as_str()) {
                        tracing::warn!(user = %user.name, %error, "icône des sessions impossible à lancer");
                        last_error = Some(error);
                    }
                }
            }
        }

        if helper.is_some() {
            let host = Arc::clone(&platform);
            let device = tokio::task::spawn_blocking(move || host.device())
                .await
                .ok();
            let state = menu_state(
                &sessions.borrow_and_update(),
                *connected.borrow_and_update(),
                device,
            );
            if sent.as_ref() != Some(&state) {
                let alive = match &mut helper {
                    Some(running) => send_state(running, &state).await,
                    None => true,
                };
                if alive {
                    sent = Some(state);
                } else {
                    stop(helper.take()).await;
                    continue;
                }
            }
        }

        let event = tokio::select! {
            () = shutdown.cancelled() => Event::Shutdown,
            () = tokio::time::sleep(CONSOLE_POLL) => Event::Update,
            changed = sessions.changed() => match changed {
                Ok(()) => Event::Update,
                Err(_) => Event::Shutdown,
            },
            changed = connected.changed() => match changed {
                Ok(()) => Event::Update,
                // Plus d'émetteur : l'agent s'arrête.
                Err(_) => Event::Shutdown,
            },
            request = next_request(&mut helper) => Event::Request(request),
        };
        match event {
            Event::Shutdown => break,
            Event::Update => {}
            Event::Request(Some(HelperRequest::EndSession { session_id })) => {
                if activity.close_by_user(session_id) {
                    tracing::warn!(%session_id, "session fermée par l'utilisateur du poste (icône)");
                } else {
                    tracing::info!(%session_id, "fin demandée pour une session déjà finie");
                }
            }
            Event::Request(None) => {
                let Some(running) = helper.take() else {
                    continue;
                };
                let lived = running.started.elapsed();
                stop(Some(running)).await;
                if lived < QUICK_EXIT {
                    failures = failures.saturating_add(1);
                    next_attempt = Instant::now() + retry_delay(failures);
                    tracing::warn!(
                        lived_secs = lived.as_secs(),
                        failures,
                        "icône des sessions arrêtée aussitôt : relance différée"
                    );
                } else {
                    failures = 0;
                    tracing::info!("icône des sessions arrêtée : relance");
                }
            }
        }
    }
    stop(helper.take()).await;
}

/// Prochaine demande de l'assistant (en attente indéfinie s'il n'y en a pas).
async fn next_request(helper: &mut Option<Running>) -> Option<HelperRequest> {
    match helper {
        Some(running) => running.requests.recv().await,
        None => std::future::pending().await,
    }
}

/// Délai avant la relance qui suit le `failures`-ième échec consécutif.
fn retry_delay(failures: u32) -> Duration {
    let factor = 1u32 << failures.saturating_sub(1).min(8);
    (RETRY_MIN * factor).min(RETRY_MAX)
}

fn menu_state(sessions: &[ActiveSession], connected: bool, device: Option<Device>) -> MenuState {
    MenuState {
        connected,
        device,
        sessions: sessions
            .iter()
            .map(|session| MenuSession {
                session_id: session.session_id,
                kind: session.kind,
                operator: session.operator.clone(),
                started_at: session.started_at.unix_timestamp(),
            })
            .collect(),
    }
}

/// Lance l'assistant dans la session `user` et branche ses sorties.
fn start(platform: &dyn TrayPlatform, user: &ConsoleSession) -> Result<Running, String> {
    let launched = platform.launch(user)?;
    let (requests_tx, requests) = mpsc::channel(REQUEST_QUEUE);
    tokio::spawn(read_lines(launched.stdout, move |line| {
        match decode_line::<HelperRequest>(line) {
            Some(request) => match requests_tx.try_send(request) {
                Ok(()) => true,
                Err(mpsc::error::TrySendError::Full(_)) => {
                    tracing::warn!("demandes de l'icône en surnombre : demande ignorée");
                    true
                }
                Err(mpsc::error::TrySendError::Closed(_)) => false,
            },
            None => {
                tracing::warn!(bytes = line.len(), "demande de l'icône illisible : ignorée");
                true
            }
        }
    }));
    if let Some(stderr) = launched.stderr {
        tokio::spawn(read_lines(stderr, |line| {
            tracing::info!(
                target: "tray_helper",
                "{}",
                String::from_utf8_lossy(line.trim_ascii_end())
            );
            true
        }));
    }
    Ok(Running {
        key: user.key.clone(),
        stdin: launched.stdin,
        process: launched.process,
        started: Instant::now(),
        requests,
    })
}

/// Lit `reader` ligne à ligne (au plus [`MAX_LINE`] octets par ligne) jusqu'à sa fin, une ligne
/// trop longue, ou `on_line` qui rend `false`.
async fn read_lines(reader: impl AsyncRead + Unpin, mut on_line: impl FnMut(&[u8]) -> bool) {
    let mut reader = BufReader::new(reader);
    let mut line = Vec::new();
    let limit = u64::try_from(MAX_LINE + 1).unwrap_or(u64::MAX);
    loop {
        line.clear();
        match (&mut reader).take(limit).read_until(b'\n', &mut line).await {
            Ok(0) => return,
            Ok(_) if line.len() > MAX_LINE => {
                tracing::warn!("ligne de l'icône des sessions trop longue : lecture arrêtée");
                return;
            }
            Ok(_) => {
                if !on_line(&line) {
                    return;
                }
            }
            Err(error) => {
                tracing::debug!(%error, "lecture de l'icône des sessions interrompue");
                return;
            }
        }
    }
}

/// Envoie l'état ; `false` : l'assistant ne lit plus (à arrêter).
async fn send_state(running: &mut Running, state: &MenuState) -> bool {
    let line = match encode_line(state) {
        Ok(line) => line,
        Err(error) => {
            tracing::warn!(%error, "état de l'icône non encodé");
            return true;
        }
    };
    let write = async {
        running.stdin.write_all(&line).await?;
        running.stdin.flush().await
    };
    match tokio::time::timeout(WRITE_TIMEOUT, write).await {
        Ok(Ok(())) => true,
        Ok(Err(error)) => {
            tracing::info!(%error, "icône des sessions injoignable");
            false
        }
        Err(_) => {
            tracing::warn!("icône des sessions bloquée : arrêtée");
            false
        }
    }
}

/// Arrête l'assistant : entrée fermée (il s'arrête de lui-même), tué s'il tarde.
async fn stop(helper: Option<Running>) {
    let Some(Running {
        mut process, stdin, ..
    }) = helper
    else {
        return;
    };
    drop(stdin);
    match tokio::time::timeout(STOP_GRACE, process.wait()).await {
        Ok(Ok(())) => tracing::debug!("icône des sessions arrêtée"),
        Ok(Err(error)) => tracing::debug!(%error, "fin de l'icône des sessions illisible"),
        Err(_) => {
            if let Err(error) = process.kill().await {
                tracing::debug!(%error, "icône des sessions déjà arrêtée");
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::PathBuf;
    use std::process::Stdio;

    use rmm_protocol::ids::SessionId;
    use rmm_protocol::relay::ChannelKind;
    use time::OffsetDateTime;

    use super::*;
    use crate::platform::CloseOrigin;

    /// Plateforme de test : un utilisateur fixe, un assistant `sh -c <script>`.
    struct ShellTray {
        script: String,
    }

    impl TrayPlatform for ShellTray {
        fn console_session(&self) -> Option<ConsoleSession> {
            Some(ConsoleSession {
                key: "501:alice".into(),
                name: "alice".into(),
            })
        }

        fn launch(&self, _session: &ConsoleSession) -> Result<Launched, String> {
            let child = tokio::process::Command::new("/bin/sh")
                .arg("-c")
                .arg(&self.script)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .map_err(|error| error.to_string())?;
            Launched::from_child(child)
        }

        fn device(&self) -> Device {
            Device {
                name: "poste".into(),
                address: Some("10.0.0.2".into()),
                agent_version: "0.0.0".into(),
            }
        }
    }

    fn terminal(activity: &Activity) -> (SessionId, CancellationToken, CloseOrigin, impl Drop) {
        let session_id = SessionId::new_random();
        let cancel = CancellationToken::new();
        let origin = CloseOrigin::default();
        let guard = activity.begin(
            ActiveSession {
                session_id,
                kind: ChannelKind::Terminal,
                operator: "tech@exemple.fr".into(),
                started_at: OffsetDateTime::now_utc(),
            },
            cancel.clone(),
            origin.clone(),
        );
        (session_id, cancel, origin, guard)
    }

    fn start(
        script: String,
        activity: &Activity,
    ) -> (
        CancellationToken,
        tokio::task::JoinHandle<()>,
        watch::Sender<bool>,
    ) {
        let (connected_tx, connected) = watch::channel(true);
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(run(
            Arc::new(ShellTray { script }),
            activity.clone(),
            connected,
            shutdown.clone(),
        ));
        (shutdown, task, connected_tx)
    }

    async fn wait_for(path: &PathBuf, wanted: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let text = std::fs::read_to_string(path).unwrap_or_default();
            if text.contains(wanted) {
                return text;
            }
            assert!(
                Instant::now() < deadline,
                "attendu « {wanted} » dans {text:?}"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    #[tokio::test]
    async fn l_assistant_recoit_l_etat_des_sessions_et_de_la_connexion() {
        let dir = tempfile::tempdir().expect("répertoire");
        let out = dir.path().join("etats");
        let script = format!(
            "while IFS= read -r line; do printf '%s\\n' \"$line\" >> '{}'; done",
            out.display()
        );
        let activity = Activity::new();
        let (session_id, _cancel, _origin, guard) = terminal(&activity);
        let (shutdown, task, connected) = start(script, &activity);

        let text = wait_for(&out, &session_id.to_string()).await;
        let first: MenuState =
            decode_line(text.lines().next().expect("ligne").as_bytes()).expect("état lisible");
        assert_eq!(first.sessions.len(), 1);
        assert_eq!(first.sessions[0].operator, "tech@exemple.fr");
        assert!(first.connected);
        assert_eq!(first.device.expect("poste").name, "poste");

        // Fin de la session, puis coupure du serveur : deux nouveaux états.
        drop(guard);
        connected.send_replace(false);
        let text = wait_for(&out, "\"connected\":false").await;
        let last: MenuState =
            decode_line(text.lines().last().expect("ligne").as_bytes()).expect("état lisible");
        assert!(last.sessions.is_empty());
        assert!(!last.connected);

        shutdown.cancel();
        task.await.expect("supervision arrêtée");
    }

    #[tokio::test]
    async fn une_demande_de_fin_de_l_assistant_ferme_la_session() {
        let activity = Activity::new();
        let (session_id, cancel, origin, _guard) = terminal(&activity);
        // L'assistant lit le premier état, demande la fin de la session, puis attend.
        let script = format!(
            "read -r line; printf '{{\"type\":\"end_session\",\"session_id\":\"{session_id}\"}}\\n'; cat >/dev/null"
        );
        let (shutdown, task, _connected) = start(script, &activity);

        tokio::time::timeout(Duration::from_secs(10), cancel.cancelled())
            .await
            .expect("session fermée à temps");
        assert!(origin.by_user());
        assert_eq!(origin.reason(), "fermée par l'utilisateur du poste");

        shutdown.cancel();
        task.await.expect("supervision arrêtée");
    }

    #[test]
    fn le_delai_de_relance_double_puis_plafonne() {
        assert_eq!(retry_delay(1), Duration::from_secs(5));
        assert_eq!(retry_delay(2), Duration::from_secs(10));
        assert_eq!(retry_delay(4), Duration::from_secs(40));
        assert_eq!(retry_delay(30), RETRY_MAX);
    }
}
