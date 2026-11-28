//! Bureau distant de l'agent Linux, côté service (lot 9 ; décisions :
//! `docs/adr/0010-bureau-distant-x11.md`, `docs/adr/0009-wayland-agent-linux.md`).
//!
//! 1. Session de la console (logind) : personne, écran de connexion ou console texte →
//!    `no_interactive_session` ; **Wayland → `wayland_session`** (non pris en charge) ; X11 → suite.
//! 2. Consentement du groupe (`ask`, `notify`, `none`), affiché sous le compte de l'utilisateur
//!    ([`rmm_agent_linux::desktop::consent`]).
//! 3. Assistant `rmm-agent desktop-helper` lancé **sous le compte de l'utilisateur**, avec
//!    l'environnement de sa session ([`RunAs`]) : il capture, encode et injecte. Le service relaie
//!    ses tubes standard vers la jambe agent du relais ([`crate::desktop::run_desktop`]). La jambe
//!    ne s'ouvre qu'après son compte rendu de démarrage ([`HelperStartup`]) : un affichage
//!    indisponible (`DISPLAY` injoignable, cookie X refusé…) est refusé avec sa cause
//!    (`display_unavailable`), au lieu d'une capture qui s'arrête sans motif.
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
use rmm_protocol::desktop::{DesktopControl, HelperStartup};
use rmm_protocol::messages::{ChannelRefusal, DisplayFailure};
use rmm_protocol::relay::{DesktopParams, RelayFrame, RelayOpen};
use tokio::process::{Child, Command};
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
/// Délai laissé à l'assistant pour ouvrir l'affichage et rendre compte de son démarrage.
const HELPER_STARTUP: Duration = Duration::from_secs(20);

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

fn display_unavailable(cause: DisplayFailure, detail: impl Into<String>) -> ChannelRefusal {
    ChannelRefusal::DisplayUnavailable {
        cause,
        detail: detail.into(),
    }
}

/// Attend le compte rendu de démarrage de l'assistant (première trame de sa sortie) : rend la
/// sortie, prête pour les trames du relais, ou le refus à rapporter.
async fn await_startup(
    mut images: File,
    child: &mut Child,
    limit: Duration,
) -> Result<File, ChannelRefusal> {
    let reading = tokio::task::spawn_blocking(move || {
        let first = read_frame(&mut images);
        (images, first)
    });
    let refusal = match tokio::time::timeout(limit, reading).await {
        Ok(Ok((images, Ok(Some(frame))))) => match HelperStartup::parse(&frame) {
            Some(HelperStartup::Ready) => return Ok(images),
            Some(HelperStartup::Failed { cause, detail }) => display_unavailable(cause, detail),
            None => display_unavailable(
                DisplayFailure::HelperExited,
                "compte rendu de démarrage de l'assistant illisible",
            ),
        },
        Ok(Ok((_, Ok(None)))) => display_unavailable(
            DisplayFailure::HelperExited,
            format!(
                "assistant de bureau arrêté sans compte rendu ({}) : voir le journal du service",
                exit_status(child).await
            ),
        ),
        Ok(Ok((_, Err(error)))) => display_unavailable(
            DisplayFailure::HelperExited,
            format!("sortie de l'assistant de bureau illisible : {error}"),
        ),
        Ok(Err(error)) => failed("compte rendu de l'assistant de bureau", error),
        Err(_) => {
            // Tué : son tube se ferme, la lecture en attente se termine.
            if let Err(error) = child.kill().await {
                tracing::debug!(%error, "assistant de bureau déjà terminé");
            }
            display_unavailable(
                DisplayFailure::HelperExited,
                format!(
                    "pas de compte rendu de l'assistant de bureau en {} s",
                    limit.as_secs()
                ),
            )
        }
    };
    Err(refusal)
}

/// Code de sortie de l'assistant, pour le détail d'un refus.
async fn exit_status(child: &mut Child) -> String {
    match tokio::time::timeout(HELPER_EXIT_GRACE, child.wait()).await {
        Ok(Ok(status)) => match status.code() {
            Some(code) => format!("code de sortie {code}"),
            None => format!("{status}"),
        },
        Ok(Err(error)) => format!("fin illisible : {error}"),
        Err(_) => "toujours en cours".to_owned(),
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
    let images = match child.stdout.take() {
        Some(stdout) => to_file(stdout.into_owned_fd())?,
        None => return Err(failed("assistant de bureau", "sortie absente")),
    };
    let mut controls_pipe = match child.stdin.take() {
        Some(stdin) => to_file(stdin.into_owned_fd())?,
        None => return Err(failed("assistant de bureau", "entrée absente")),
    };
    let mut images = match await_startup(images, &mut child, HELPER_STARTUP).await {
        Ok(images) => images,
        Err(refusal) => {
            tracing::warn!(%session_id, ?refusal, "bureau distant X11 : assistant en échec");
            return Err(refusal);
        }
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
                let json = match control.to_json() {
                    Ok(json) => json,
                    Err(error) => {
                        tracing::warn!(%error, "contrôle de bureau non encodé : ignoré");
                        continue;
                    }
                };
                let frame = RelayFrame::Control(json).encode();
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

    /// Lance `program`, puis attend son compte rendu de démarrage comme pour l'assistant.
    async fn startup_of(
        program: &str,
        args: &[&str],
        limit: Duration,
    ) -> Result<File, ChannelRefusal> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .expect("processus");
        let stdout = child.stdout.take().expect("sortie");
        let images = blocking_file(stdout.into_owned_fd().expect("descripteur")).expect("tube");
        await_startup(images, &mut child, limit).await
    }

    /// Fichier de trames (lu par `cat` dans les tests).
    fn frames_file(frames: &[Vec<u8>]) -> tempfile::NamedTempFile {
        let mut file = tempfile::NamedTempFile::new().expect("fichier");
        for frame in frames {
            write_frame(&mut file, frame).expect("trame");
        }
        file
    }

    #[tokio::test]
    async fn un_echec_rapporte_par_l_assistant_devient_un_refus_type() {
        let detail = "DISPLAY=:0 : connexion refusée par le serveur X : No protocol specified";
        let file =
            frames_file(&[
                HelperStartup::failed(DisplayFailure::AuthorizationRefused, detail)
                    .to_json()
                    .expect("encodage"),
            ]);
        let path = file.path().to_str().expect("chemin");
        let refusal = startup_of("/bin/cat", &[path], Duration::from_secs(10))
            .await
            .expect_err("refus attendu");
        assert_eq!(
            refusal,
            ChannelRefusal::DisplayUnavailable {
                cause: DisplayFailure::AuthorizationRefused,
                detail: detail.into(),
            }
        );
    }

    #[tokio::test]
    async fn apres_le_compte_rendu_pret_les_trames_suivent() {
        let next = RelayFrame::Close("suite".into()).encode();
        let file = frames_file(&[
            HelperStartup::Ready.to_json().expect("encodage"),
            next.clone(),
        ]);
        let path = file.path().to_str().expect("chemin");
        let mut images = startup_of("/bin/cat", &[path], Duration::from_secs(10))
            .await
            .expect("assistant prêt");
        assert_eq!(read_frame(&mut images).expect("lecture"), Some(next));
    }

    #[tokio::test]
    async fn un_assistant_muet_qui_s_arrete_est_un_refus_type_avec_son_code() {
        let refusal = startup_of("/bin/sh", &["-c", "exit 3"], Duration::from_secs(10))
            .await
            .expect_err("refus attendu");
        let ChannelRefusal::DisplayUnavailable { cause, detail } = refusal else {
            panic!("affichage indisponible attendu : {refusal:?}");
        };
        assert_eq!(cause, DisplayFailure::HelperExited);
        assert!(detail.contains("code de sortie 3"), "{detail}");

        // Trame qui n'est pas un compte rendu.
        let file = frames_file(&[b"pas du json".to_vec()]);
        let path = file.path().to_str().expect("chemin");
        let refusal = startup_of("/bin/cat", &[path], Duration::from_secs(10))
            .await
            .expect_err("refus attendu");
        assert!(
            matches!(
                refusal,
                ChannelRefusal::DisplayUnavailable {
                    cause: DisplayFailure::HelperExited,
                    ..
                }
            ),
            "{refusal:?}"
        );
    }

    #[tokio::test]
    async fn un_assistant_qui_ne_rend_pas_compte_est_arrete() {
        let started = std::time::Instant::now();
        let refusal = startup_of("/bin/sleep", &["30"], Duration::from_millis(300))
            .await
            .expect_err("refus attendu");
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "attente bornée"
        );
        let ChannelRefusal::DisplayUnavailable { cause, detail } = refusal else {
            panic!("affichage indisponible attendu : {refusal:?}");
        };
        assert_eq!(cause, DisplayFailure::HelperExited);
        assert!(detail.contains("pas de compte rendu"), "{detail}");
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
