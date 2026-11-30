//! Icône de la barre des menus macOS, côté démon (décisions :
//! `docs/adr/0021-icone-barre-des-menus-macos.md`).
//!
//! Tant qu'un utilisateur tient la console (`scutil`, relu toutes les [`CONSOLE_POLL`]), le démon
//! garde dans sa session l'assistant `rmm-agent menubar-helper`, lancé comme l'assistant de bureau
//! (`launchctl asuser <uid> sudo -n -H -u <nom>`) et relié par ses tubes standard :
//!
//! - à chaque changement du registre des sessions ([`Activity`]), l'état complet part sur son
//!   entrée, une ligne JSON ;
//! - chaque ligne de sa sortie est une demande de l'utilisateur ([`HelperRequest`]) : mettre fin à
//!   une session ([`Activity::close_by_user`], motif « fermée par l'utilisateur du poste ») ;
//! - sa sortie d'erreur va au journal du démon.
//!
//! L'utilisateur de la console change (déconnexion, changement rapide d'utilisateur) : l'entrée de
//! l'assistant est fermée (il s'arrête), un autre est lancé pour le nouvel utilisateur. Un assistant
//! qui s'arrête vite (AppKit absent, binaire inaccessible) est relancé avec un délai croissant,
//! plafonné à [`RETRY_MAX`]. Jamais bloquant pour le reste de l'agent.
//!
//! Ce module ne compile que pour macOS (analysé par clippy dans `build/agent-macos/`) ; la logique
//! testable (protocole, menu) est dans `rmm_agent_macos::menubar`, le registre dans
//! [`crate::activity`], testés sous Linux.

use std::process::Stdio;
use std::time::{Duration, Instant};

use rmm_agent_macos::menubar::{
    Device, HELPER_COMMAND, HelperRequest, MAX_LINE, MenuSession, MenuState, decode_line,
    encode_line, primary_address,
};
use rmm_agent_macos::session::{self, ConsoleUser, UserLaunch};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

use crate::activity::{ActiveSession, Activity};
use crate::macos_desktop::current_binary;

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

/// Assistant en cours pour l'utilisateur `uid`.
struct Running {
    uid: u32,
    child: Child,
    stdin: ChildStdin,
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

/// Garde l'icône de la barre des menus jusqu'à l'annulation de `shutdown`. `connected` : canal de
/// contrôle établi (icône grisée sinon).
pub async fn run(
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
        let user = tokio::task::spawn_blocking(session::console_user)
            .await
            .ok()
            .flatten();
        let wanted = user.as_ref().map(|user| user.uid);
        if helper
            .as_ref()
            .is_some_and(|running| Some(running.uid) != wanted)
        {
            tracing::info!(
                "utilisateur de la console changé : icône de la barre des menus relancée"
            );
            stop(helper.take()).await;
        }
        if helper.is_none()
            && let Some(user) = &user
            && Instant::now() >= next_attempt
        {
            match start(user) {
                Ok(running) => {
                    tracing::info!(user = %user.name, "icône de la barre des menus lancée");
                    last_error = None;
                    helper = Some(running);
                    sent = None;
                }
                Err(error) => {
                    failures = failures.saturating_add(1);
                    next_attempt = Instant::now() + retry_delay(failures);
                    // Un même échec n'est journalisé qu'une fois.
                    if last_error.as_deref() != Some(error.as_str()) {
                        tracing::warn!(user = %user.name, %error, "icône de la barre des menus impossible à lancer");
                        last_error = Some(error);
                    }
                }
            }
        }

        if helper.is_some() {
            let device = tokio::task::spawn_blocking(device).await.ok();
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
                    tracing::warn!(%session_id, "session fermée par l'utilisateur du poste (barre des menus)");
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
                        "icône de la barre des menus arrêtée aussitôt : relance différée"
                    );
                } else {
                    failures = 0;
                    tracing::info!("icône de la barre des menus arrêtée : relance");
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

/// Poste vu par l'utilisateur : nom, adresse IPv4 principale, version de l'agent.
fn device() -> Device {
    let address = rmm_agent_macos::inventory::network::interfaces()
        .ok()
        .and_then(|interfaces| primary_address(&interfaces))
        .map(|address| address.to_string());
    Device {
        name: rmm_agent_macos::inventory::hostname(),
        address,
        agent_version: crate::AGENT_VERSION.to_owned(),
    }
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

/// Lance l'assistant dans la session de `user`.
fn start(user: &ConsoleUser) -> Result<Running, String> {
    let program = current_binary();
    if let Some(blocker) = session::launch_blocker(&program, user) {
        return Err(blocker.to_string());
    }
    let launch = UserLaunch::new(user, &program);
    let mut command = Command::new(&launch.program);
    command
        .args(&launch.args)
        .arg(HELPER_COMMAND)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command
        .spawn()
        .map_err(|error| format!("lancement de {} : {error}", launch.program.display()))?;
    let (Some(stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return Err("tubes de l'assistant absents".into());
    };

    let (requests_tx, requests) = mpsc::channel(REQUEST_QUEUE);
    tokio::spawn(read_lines(stdout, move |line| {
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
    tokio::spawn(read_lines(stderr, |line| {
        tracing::info!(
            target: "menubar_helper",
            "{}",
            String::from_utf8_lossy(line.trim_ascii_end())
        );
        true
    }));
    Ok(Running {
        uid: user.uid,
        child,
        stdin,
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
                tracing::warn!(
                    "ligne de l'icône de la barre des menus trop longue : lecture arrêtée"
                );
                return;
            }
            Ok(_) => {
                if !on_line(&line) {
                    return;
                }
            }
            Err(error) => {
                tracing::debug!(%error, "lecture de l'icône de la barre des menus interrompue");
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
            tracing::warn!(%error, "état de la barre des menus non encodé");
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
            tracing::info!(%error, "icône de la barre des menus injoignable");
            false
        }
        Err(_) => {
            tracing::warn!("icône de la barre des menus bloquée : arrêtée");
            false
        }
    }
}

/// Arrête l'assistant : entrée fermée (il s'arrête de lui-même), tué s'il tarde.
async fn stop(helper: Option<Running>) {
    let Some(Running {
        mut child, stdin, ..
    }) = helper
    else {
        return;
    };
    drop(stdin);
    match tokio::time::timeout(STOP_GRACE, child.wait()).await {
        Ok(Ok(status)) => tracing::debug!(?status, "icône de la barre des menus arrêtée"),
        Ok(Err(error)) => tracing::debug!(%error, "fin de l'icône de la barre des menus illisible"),
        Err(_) => {
            if let Err(error) = child.kill().await {
                tracing::debug!(%error, "icône de la barre des menus déjà arrêtée");
            }
        }
    }
}
