//! Bureau distant de l'agent Linux, côté service (lot 9 ; décisions :
//! `docs/adr/0010-bureau-distant-x11.md`, `docs/adr/0009-wayland-agent-linux.md`).
//!
//! 1. Session de la console (logind) : personne, écran de connexion ou console texte →
//!    `no_interactive_session` ; **Wayland → `wayland_session`** (non pris en charge) ; X11 → suite.
//! 2. Consentement du groupe (`ask`, `notify`, `none`), affiché sous le compte de l'utilisateur
//!    ([`rmm_agent_linux::desktop::consent`]).
//! 3. Assistant `rmm-agent desktop-helper` lancé **sous le compte de l'utilisateur**, avec
//!    l'environnement de sa session ([`RunAs`]) : il capture, encode et injecte. Le service relaie
//!    ses tubes standard vers la jambe agent du relais ([`crate::desktop::run_desktop`]).
//! 4. Tant que la session dure, la console est observée : si la session active change (fin de
//!    session, changement d'utilisateur), le bureau se ferme (`no_interactive_session`).

use std::fs::File;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use rmm_agent_linux::desktop::{HELPER_COMMAND, consent};
use rmm_agent_linux::session::{self, SessionPaths, SessionType, UserContext};
use rmm_desktop::framing::{read_frame, write_frame};
use rmm_protocol::desktop::DesktopControl;
use rmm_protocol::messages::ChannelRefusal;
use rmm_protocol::relay::{DesktopParams, RelayFrame, RelayOpen};
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::desktop::{CONTROL_QUEUE, DesktopStream, FRAME_QUEUE};
use crate::exec::unix::RunAs;
use crate::platform::ChannelContext;
use crate::relay::RelayStats;

/// Pas de l'observation de la console pendant une session de bureau.
const CONSOLE_POLL: Duration = Duration::from_secs(1);
/// Délai laissé à l'assistant pour relâcher les entrées et sortir après la fin de la session.
const HELPER_EXIT_GRACE: Duration = Duration::from_secs(2);
/// Attente d'un programme de notification (il rend la main aussitôt d'ordinaire).
const NOTIFY_WAIT: Duration = Duration::from_secs(5);

/// La session de la console permet-elle un bureau distant ?
pub fn desktop_target(kind: &SessionType) -> Result<(), ChannelRefusal> {
    match kind {
        SessionType::X11 => Ok(()),
        SessionType::Wayland => Err(ChannelRefusal::WaylandSession),
        // Console texte, ou type inconnu : pas d'écran X à capturer.
        SessionType::Tty | SessionType::Other(_) => Err(ChannelRefusal::NoInteractiveSession),
    }
}

/// Repasse un descripteur en mode bloquant (tokio crée ses tubes non bloquants) : les fils de
/// relais y lisent et y écrivent en bloquant.
fn blocking_file(fd: OwnedFd) -> std::io::Result<File> {
    // SAFETY : `fd` est ouvert et possédé pendant les deux appels.
    let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) };
    if flags == -1 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY : idem.
    if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags & !libc::O_NONBLOCK) } == -1 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(File::from(fd))
}

fn failed(what: &str, error: impl std::fmt::Display) -> ChannelRefusal {
    ChannelRefusal::Failed {
        detail: format!("{what} : {error}"),
    }
}

/// Applique le consentement `params` pour `user` ; `Err` : refus à rapporter.
async fn apply_consent(
    params: &DesktopParams,
    user: &UserContext,
    run_as: &RunAs,
) -> Result<(), ChannelRefusal> {
    let step = consent::plan(params.consent, &params.operator_name);
    let path = user
        .env
        .get("PATH")
        .cloned()
        .unwrap_or_else(|| session::USER_PATH.to_owned());
    let commands = consent::commands(&step, &|name| consent::find_program(name, &path));
    let asking = matches!(step, consent::ConsentStep::Ask { .. });
    match step {
        consent::ConsentStep::Proceed => return Ok(()),
        consent::ConsentStep::Ask { .. } if commands.is_empty() => return Err(consent::no_dialog()),
        consent::ConsentStep::Notify { .. } if commands.is_empty() => {
            tracing::warn!(user = %user.account.name, "aucun programme de notification : session ouverte sans annonce");
            return Ok(());
        }
        _ => {}
    }
    for dialog in commands {
        let mut command = Command::new(&dialog.program);
        command
            .args(&dialog.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        run_as
            .apply(&mut command)
            .map_err(|error| failed("consentement", error))?;
        if asking {
            command.kill_on_drop(true);
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                tracing::info!(program = %dialog.program.display(), %error, "dialogue non lancé : suivant");
                continue;
            }
        };
        if asking {
            let waited =
                tokio::time::timeout(consent::ASK_TIMEOUT + Duration::from_secs(2), child.wait())
                    .await;
            let code = match waited {
                Ok(Ok(status)) => status.code(),
                Ok(Err(error)) => return Err(failed("dialogue de consentement", error)),
                Err(_) => {
                    if let Err(error) = child.kill().await {
                        tracing::debug!(%error, "dialogue de consentement déjà fermé");
                    }
                    None
                }
            };
            tracing::info!(
                tool = dialog.tool.program(),
                ?code,
                "réponse au consentement"
            );
            return consent::ask_outcome(dialog.tool, code);
        }
        // Notification : on n'attend pas l'utilisateur.
        match tokio::time::timeout(NOTIFY_WAIT, child.wait()).await {
            Ok(Ok(status)) if status.success() => return Ok(()),
            Ok(Ok(status)) => {
                tracing::info!(
                    tool = dialog.tool.program(),
                    ?status,
                    "notification refusée : suivante"
                );
            }
            Ok(Err(error)) => tracing::info!(%error, "notification illisible : suivante"),
            // Toujours affichée (notification persistante) : c'est une réussite.
            Err(_) => return Ok(()),
        }
    }
    if asking {
        Err(consent::no_dialog())
    } else {
        tracing::warn!(user = %user.account.name, "notification impossible : session ouverte sans annonce");
        Ok(())
    }
}

/// Ouvre un bureau distant X11 : consentement, assistant sous le compte de l'utilisateur, relais.
pub async fn open_desktop(
    relay: RelayOpen,
    params: DesktopParams,
    context: ChannelContext,
    sessions: SessionPaths,
    helper: PathBuf,
    run_as: impl Fn(&UserContext) -> RunAs,
    stats: Option<&RelayStats>,
) -> Result<(), ChannelRefusal> {
    let session_id = relay.session_id;
    let paths = sessions.clone();
    let user = tokio::task::spawn_blocking(move || session::logged_on_user(&paths))
        .await
        .map_err(|error| failed("lecture des sessions", error))?
        .map_err(|error| failed("lecture des sessions", error))?
        .ok_or(ChannelRefusal::NoInteractiveSession)?;
    if let Err(refusal) = desktop_target(&user.session.kind) {
        tracing::info!(%session_id, kind = user.session.kind.as_str(), ?refusal, "bureau distant refusé");
        return Err(refusal);
    }
    let identity = run_as(&user);
    apply_consent(&params, &user, &identity).await?;

    let mut command = Command::new(&helper);
    command
        .arg(HELPER_COMMAND)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .process_group(0);
    identity
        .apply(&mut command)
        .map_err(|error| failed("assistant de bureau", error))?;
    // Le journal de l'assistant suit celui du service.
    if let Ok(filter) = std::env::var("RUST_LOG") {
        command.env("RUST_LOG", filter);
    }
    let mut child = command
        .spawn()
        .map_err(|error| failed("lancement de l'assistant de bureau", error))?;
    let to_file = |fd: std::io::Result<OwnedFd>| {
        fd.and_then(blocking_file)
            .map_err(|error| failed("tubes de l'assistant de bureau", error))
    };
    let mut images = match child.stdout.take() {
        Some(stdout) => to_file(stdout.into_owned_fd())?,
        None => return Err(failed("assistant de bureau", "sortie absente")),
    };
    let mut controls_pipe = match child.stdin.take() {
        Some(stdin) => to_file(stdin.into_owned_fd())?,
        None => return Err(failed("assistant de bureau", "entrée absente")),
    };
    tracing::info!(
        %session_id,
        user = %user.account.name,
        session = %user.session.id,
        "bureau distant X11 : assistant lancé"
    );

    let (frames_tx, frames) = mpsc::channel::<RelayFrame>(FRAME_QUEUE);
    let (controls, mut controls_rx) = mpsc::channel::<DesktopControl>(CONTROL_QUEUE);
    let stop = CancellationToken::new();
    let refusal: Arc<Mutex<Option<ChannelRefusal>>> = Arc::default();
    let announcer = frames_tx.downgrade();

    std::thread::Builder::new()
        .name("bureau-images".into())
        .spawn(move || {
            loop {
                match read_frame(&mut images) {
                    Ok(Some(bytes)) => match RelayFrame::decode(&bytes) {
                        Ok(frame) => {
                            if frames_tx.blocking_send(frame).is_err() {
                                break;
                            }
                        }
                        Err(error) => tracing::debug!(%error, "trame de l'assistant illisible"),
                    },
                    Ok(None) => break,
                    Err(error) => {
                        tracing::info!(%error, "sortie de l'assistant fermée");
                        break;
                    }
                }
            }
        })
        .map_err(|error| failed("fil des images", error))?;
    std::thread::Builder::new()
        .name("bureau-controles".into())
        .spawn(move || {
            while let Some(control) = controls_rx.blocking_recv() {
                let frame = RelayFrame::Control(control.to_json()).encode();
                if let Err(error) = write_frame(&mut controls_pipe, &frame) {
                    tracing::info!(%error, "entrée de l'assistant fermée");
                    break;
                }
            }
        })
        .map_err(|error| failed("fil des contrôles", error))?;

    // Observation de la console : la session de bureau appartient à la session de l'utilisateur
    // qui a consenti ; si elle change, on ferme.
    let watcher = {
        let stop = stop.clone();
        let refusal = Arc::clone(&refusal);
        let initial = user.session.id.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    () = stop.cancelled() => return,
                    () = tokio::time::sleep(CONSOLE_POLL) => {}
                }
                let paths = sessions.clone();
                let now = tokio::task::spawn_blocking(move || session::console_session(&paths))
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .flatten();
                if now.as_ref().is_some_and(|session| session.id == initial) {
                    continue;
                }
                tracing::warn!(%session_id, "la session de la console a changé : bureau fermé");
                *refusal.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(ChannelRefusal::NoInteractiveSession);
                if let Some(frames) = announcer.upgrade()
                    && frames
                        .send(RelayFrame::Close(
                            "la session de la console du poste a changé".into(),
                        ))
                        .await
                        .is_err()
                {
                    tracing::debug!(%session_id, "annonce de fermeture non remise");
                }
                stop.cancel();
                return;
            }
        })
    };

    let stream = DesktopStream {
        frames,
        controls,
        stop: stop.clone(),
    };
    let result = crate::desktop::run_desktop(relay, context, stream, stats).await;
    stop.cancel();
    if let Err(error) = watcher.await {
        tracing::debug!(%error, "observation de la console interrompue");
    }
    // Arrêt propre d'abord : son entrée est fermée (fin de la jambe), l'assistant relâche touches et
    // boutons encore enfoncés puis sort ; tué seulement s'il tarde.
    match tokio::time::timeout(HELPER_EXIT_GRACE, child.wait()).await {
        Ok(Ok(status)) => tracing::debug!(%session_id, ?status, "assistant de bureau terminé"),
        Ok(Err(error)) => tracing::debug!(%error, "fin de l'assistant de bureau illisible"),
        Err(_) => {
            if let Err(error) = child.kill().await {
                tracing::debug!(%error, "assistant de bureau déjà terminé");
            }
        }
    }
    let refused = refusal
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    match refused {
        Some(reason) => Err(reason),
        None => result,
    }
}

/// Binaire de l'agent en cours (l'assistant est ce même binaire).
pub fn current_binary() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| Path::new(rmm_agent_linux::BINARY_PATH).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seule_une_session_x11_ouvre_un_bureau() {
        assert_eq!(desktop_target(&SessionType::X11), Ok(()));
        assert_eq!(
            desktop_target(&SessionType::Wayland),
            Err(ChannelRefusal::WaylandSession)
        );
        assert_eq!(
            desktop_target(&SessionType::Tty),
            Err(ChannelRefusal::NoInteractiveSession)
        );
        assert_eq!(
            desktop_target(&SessionType::Other("mir".into())),
            Err(ChannelRefusal::NoInteractiveSession)
        );
    }

    #[test]
    fn un_tube_non_bloquant_redevient_bloquant() {
        let (reader, writer) = std::io::pipe().expect("tube");
        let fd = OwnedFd::from(reader);
        // SAFETY : descripteur ouvert.
        let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) };
        // SAFETY : idem.
        let set = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) };
        assert_ne!(set, -1);
        let file = blocking_file(fd).expect("mode bloquant");
        // SAFETY : idem.
        let after = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
        assert_eq!(after & libc::O_NONBLOCK, 0);
        drop(writer);
    }
}
