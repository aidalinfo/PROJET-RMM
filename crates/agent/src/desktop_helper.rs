//! Côté service, l'assistant de bureau d'un poste Unix (Linux X11 : ADR 0010 ; macOS : ADR 0019) :
//! processus lancé **sous le compte de l'utilisateur de la session**, relié au service par ses
//! tubes standard (tubes anonymes créés ici, que personne d'autre ne tient), trames préfixées par
//! leur longueur ([`rmm_desktop::framing`]).
//!
//! 1. [`spawn`] lance la commande préparée par la plateforme (`RunAs` sous Linux, `launchctl
//!    asuser … sudo -u …` sous macOS) et récupère ses tubes ;
//! 2. [`await_startup`] attend son compte rendu de démarrage ([`HelperStartup`]) : un affichage
//!    indisponible (cookie X refusé, autorisation « Enregistrement de l'écran » manquante…) devient
//!    un refus typé (`display_unavailable (<cause>)`), au lieu d'une capture qui s'arrête sans motif ;
//! 3. [`relay`] pompe entre la jambe agent du relais et les tubes, et observe la console du poste
//!    toutes les secondes : si la session change (fin de session, changement d'utilisateur), le
//!    bureau se ferme (`no_interactive_session`).

use std::fs::File;
use std::os::fd::{AsRawFd, OwnedFd};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use rmm_desktop::framing::{read_frame, write_frame};
use rmm_protocol::desktop::{DesktopControl, HelperStartup};
use rmm_protocol::messages::{ChannelRefusal, DisplayFailure};
use rmm_protocol::relay::{RelayFrame, RelayOpen};
use tokio::process::{Child, Command};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::desktop::{CONTROL_QUEUE, DesktopStream, FRAME_QUEUE};
use crate::platform::ChannelContext;
use crate::relay::RelayStats;

/// Pas de l'observation de la console pendant une session de bureau.
pub const CONSOLE_POLL: Duration = Duration::from_secs(1);
/// Délai laissé à l'assistant pour relâcher les entrées et sortir après la fin de la session.
pub const HELPER_EXIT_GRACE: Duration = Duration::from_secs(2);
/// Délai laissé à l'assistant pour ouvrir l'affichage et rendre compte de son démarrage.
pub const HELPER_STARTUP: Duration = Duration::from_secs(20);

/// La session de la console est-elle toujours celle qui a consenti ? Appelée toutes les
/// [`CONSOLE_POLL`], hors du moteur asynchrone (elle peut lancer un programme ou lire des fichiers).
pub type ConsoleWatch = Arc<dyn Fn() -> bool + Send + Sync>;

/// Assistant lancé : processus, sortie (trames vers le service) et entrée (contrôles).
#[derive(Debug)]
pub struct Helper {
    pub child: Child,
    pub images: File,
    pub controls: File,
}

/// Repasse un descripteur en mode bloquant (tokio crée ses tubes non bloquants) : les fils de
/// relais y lisent et y écrivent en bloquant.
pub fn blocking_file(fd: OwnedFd) -> std::io::Result<File> {
    // SAFETY: `fd` est ouvert et possédé pendant les deux appels.
    let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) };
    if flags == -1 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: idem.
    if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags & !libc::O_NONBLOCK) } == -1 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(File::from(fd))
}

pub fn failed(what: &str, error: impl std::fmt::Display) -> ChannelRefusal {
    ChannelRefusal::Failed {
        detail: format!("{what} : {error}"),
    }
}

pub fn display_unavailable(cause: DisplayFailure, detail: impl Into<String>) -> ChannelRefusal {
    ChannelRefusal::DisplayUnavailable {
        cause,
        detail: detail.into(),
    }
}

/// Lance l'assistant : `command` est déjà préparé (programme, arguments, identité) ; ses tubes
/// standard sont créés ici, il a son propre groupe de processus et meurt avec la session.
pub fn spawn(mut command: Command) -> Result<Helper, ChannelRefusal> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .process_group(0);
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
    let controls = match child.stdin.take() {
        Some(stdin) => to_file(stdin.into_owned_fd())?,
        None => return Err(failed("assistant de bureau", "entrée absente")),
    };
    Ok(Helper {
        child,
        images,
        controls,
    })
}

/// Attend le compte rendu de démarrage de l'assistant (première trame de sa sortie) : rend la
/// sortie, prête pour les trames du relais, ou le refus à rapporter.
pub async fn await_startup(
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

/// Fait vivre la session : trames de l'assistant (`images`, après le compte rendu) vers le relais,
/// contrôles des spectateurs vers l'assistant, observation de la console par `watch`. Arrête
/// l'assistant proprement en sortie (entrée fermée, puis tué s'il tarde).
pub async fn relay(
    relay: RelayOpen,
    context: ChannelContext,
    stats: Option<&RelayStats>,
    mut child: Child,
    mut images: File,
    mut controls_pipe: File,
    watch: ConsoleWatch,
) -> Result<(), ChannelRefusal> {
    let session_id = relay.session_id;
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
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    () = stop.cancelled() => return,
                    () = tokio::time::sleep(CONSOLE_POLL) => {}
                }
                let check = Arc::clone(&watch);
                let same = tokio::task::spawn_blocking(move || check())
                    .await
                    .unwrap_or(false);
                if same {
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

#[cfg(test)]
mod tests {
    use super::*;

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
    async fn une_autorisation_macos_manquante_devient_un_refus_type() {
        let detail = "autorisation « Enregistrement de l'écran » manquante";
        let file =
            frames_file(&[
                HelperStartup::failed(DisplayFailure::ScreenRecordingDenied, detail)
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
                cause: DisplayFailure::ScreenRecordingDenied,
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

    #[tokio::test]
    async fn l_assistant_lance_a_ses_tubes_et_rend_compte() {
        // `cat` renvoie sur sa sortie ce qu'il lit : le compte rendu écrit sur son entrée revient.
        let mut helper = spawn(Command::new("/bin/cat")).expect("lancement");
        write_frame(
            &mut helper.controls,
            &HelperStartup::Ready.to_json().expect("encodage"),
        )
        .expect("écriture");
        let images = await_startup(helper.images, &mut helper.child, Duration::from_secs(10)).await;
        assert!(images.is_ok(), "{images:?}");
    }

    #[test]
    fn un_tube_non_bloquant_redevient_bloquant() {
        let (reader, writer) = std::io::pipe().expect("tube");
        let fd = OwnedFd::from(reader);
        // SAFETY: descripteur ouvert.
        let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) };
        // SAFETY: idem.
        let set = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) };
        assert_ne!(set, -1);
        let file = blocking_file(fd).expect("mode bloquant");
        // SAFETY: idem.
        let after = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
        assert_eq!(after & libc::O_NONBLOCK, 0);
        drop(writer);
    }
}
