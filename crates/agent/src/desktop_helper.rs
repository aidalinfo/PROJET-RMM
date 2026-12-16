//! Côté service, l'assistant de bureau d'un poste Unix (Linux X11 : ADR 0010 ; macOS : ADR 0019) :
//! processus lancé **sous le compte de l'utilisateur de la session**, relié au service par son
//! entrée et sa sortie standard (tubes anonymes sous Linux ; sous macOS, paire de sockets Unix dont
//! l'assistant vérifie que le pair est root, #52 : [`Transport`]), créées ici et que personne
//! d'autre ne tient, trames préfixées par leur longueur ([`rmm_desktop::framing`]).
//!
//! 1. [`spawn`] lance la commande préparée par la plateforme (`RunAs` sous Linux, `launchctl
//!    asuser … sudo -u …` sous macOS) et récupère ses tubes ;
//! 2. [`await_startup`] attend son compte rendu de démarrage ([`HelperStartup`]) : un affichage
//!    indisponible (cookie X refusé, autorisation « Enregistrement de l'écran » manquante…) devient
//!    un refus typé (`display_unavailable (<cause>)`), au lieu d'une capture qui s'arrête sans motif ;
//! 3. [`relay`] pompe entre la jambe agent du relais et les tubes, et observe la console du poste
//!    toutes les secondes : si la session change (fin de session, changement d'utilisateur), le
//!    bureau se ferme (`no_interactive_session`).
//!
//! L'assistant tourne sous le compte de l'utilisateur : le service ne lui fait **pas confiance**
//! (#15). Seules passent vers le relais les trames qu'un assistant légitime produit
//! ([`admit_helper_frame`] : images et une liste fermée de contrôles revérifiés) ; une autre trame
//! (consentement, fermeture, pause du contrôle…) ferme la session. Sa sortie d'erreur passe par un
//! tube relu ligne à ligne, borné, débarrassé de ses caractères de contrôle et préfixé
//! ([`forward_log`]), au lieu d'écrire directement dans le journal du service.

use std::fs::File;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rmm_desktop::framing::{read_frame, write_frame};
use rmm_protocol::desktop::{DesktopControl, HelperStartup};
use rmm_protocol::messages::{ChannelRefusal, DisplayFailure};
use rmm_protocol::relay::{LegRole, RelayFrame, RelayOpen};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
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
/// Longueur maximale d'une ligne du journal de l'assistant reprise dans celui du service ; au-delà,
/// la ligne est tronquée.
pub const MAX_LOG_LINE: usize = 1024;
/// Lignes du journal de l'assistant reprises par fenêtre de [`LOG_WINDOW`] ; au-delà, elles sont
/// lues et jetées (une seule mention par fenêtre).
pub const MAX_LOG_LINES: u32 = 60;
/// Fenêtre du plafond de débit du journal de l'assistant.
pub const LOG_WINDOW: Duration = Duration::from_secs(60);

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

/// Liaison entre le service et l'entrée et la sortie standard de l'assistant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    /// Deux tubes anonymes (Linux X11 ; durcissement suivi par #60).
    Pipes,
    /// Une paire de sockets Unix : une extrémité devient l'entrée **et** la sortie standard de
    /// l'assistant, qui lit les identifiants de son pair et refuse de démarrer si ce n'est pas
    /// le service root (macOS, #52 : `rmm_agent_macos::desktop::peer`).
    SocketPair,
}

/// Lance l'assistant : `command` est déjà préparé (programme, arguments, identité) ; ses tubes
/// standard (ou sa paire de sockets, selon `transport`) sont créés ici, il a son propre groupe de
/// processus et meurt avec la session.
pub fn spawn(mut command: Command, transport: Transport) -> Result<Helper, ChannelRefusal> {
    let ours = match transport {
        Transport::Pipes => {
            command.stdin(Stdio::piped()).stdout(Stdio::piped());
            None
        }
        Transport::SocketPair => {
            let (ours, theirs) = UnixStream::pair()
                .map_err(|error| failed("paire de sockets de l'assistant de bureau", error))?;
            let theirs_in = theirs
                .try_clone()
                .map_err(|error| failed("paire de sockets de l'assistant de bureau", error))?;
            command
                .stdin(Stdio::from(OwnedFd::from(theirs_in)))
                .stdout(Stdio::from(OwnedFd::from(theirs)));
            Some(ours)
        }
    };
    command
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .process_group(0);
    // Le journal de l'assistant suit celui du service, jamais l'environnement de l'utilisateur.
    let filter = std::env::var("RUST_LOG").unwrap_or_else(|_| "info".to_owned());
    command.env("RUST_LOG", filter);
    let mut child = command
        .spawn()
        .map_err(|error| failed("lancement de l'assistant de bureau", error))?;
    if let Some(stderr) = child.stderr.take() {
        tokio::spawn(forward_log(stderr, |line| {
            tracing::info!(target: "desktop_helper", "assistant de bureau : {line}");
        }));
    }
    // L'extrémité de l'assistant n'est plus tenue ici (la commande, qui la portait, est rendue
    // avec la fin de cette fonction) : sa fermeture par l'assistant se voit comme une fin de flux.
    drop(command);
    let to_file = |fd: std::io::Result<OwnedFd>| {
        fd.and_then(blocking_file)
            .map_err(|error| failed("tubes de l'assistant de bureau", error))
    };
    if let Some(ours) = ours {
        let images = to_file(ours.try_clone().map(OwnedFd::from))?;
        let controls = to_file(Ok(OwnedFd::from(ours)))?;
        return Ok(Helper {
            child,
            images,
            controls,
        });
    }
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
        .spawn(move || pump_helper_frames(&mut images, &frames_tx))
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
            close_controls(&controls_pipe);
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

/// Signale la fin des contrôles à l'assistant. Avec une paire de sockets, la sortie (lue par un
/// autre fil) tient la même socket ouverte : fermer ce descripteur ne suffit pas, il faut fermer
/// le sens service → assistant (`shutdown`) pour qu'il lise une fin de flux, relâche les entrées et
/// sorte. Sur un tube, `shutdown` échoue (`ENOTSOCK`) et la fermeture du descripteur suffit.
pub fn close_controls(controls: &File) {
    // SAFETY: `controls` est ouvert pendant l'appel.
    if unsafe { libc::shutdown(controls.as_raw_fd(), libc::SHUT_WR) } == -1 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::ENOTSOCK) {
            tracing::debug!(%error, "fin des contrôles de l'assistant");
        }
    }
}

/// Trame de l'assistant admise vers le relais : `Some` pour une image (`Data`) ou un contrôle que
/// produit un assistant légitime (écrans, encodeur, mesures, `pong`, presse-papiers), revérifié
/// (jambe agent, bornes) ; `None` pour tout le reste. Le consentement, la fermeture, la pause ou la
/// disponibilité du contrôle et le changement de bureau ne viennent que du service : l'assistant,
/// sous le compte de l'utilisateur, ne peut pas les affirmer (#15).
pub fn admit_helper_frame(frame: RelayFrame) -> Option<RelayFrame> {
    match &frame {
        RelayFrame::Data(_) => Some(frame),
        RelayFrame::Control(json) => match DesktopControl::parse_from(json, LegRole::Agent) {
            Ok(
                DesktopControl::Screens { .. }
                | DesktopControl::Encoder { .. }
                | DesktopControl::Stats { .. }
                | DesktopControl::Pong { .. }
                | DesktopControl::Clipboard { .. },
            ) => Some(frame),
            Ok(_) | Err(_) => None,
        },
        RelayFrame::Close(_) => None,
    }
}

/// Lit les trames de l'assistant et transmet celles qu'admet [`admit_helper_frame`] jusqu'à la fin
/// de sa sortie. Une trame refusée arrête la lecture : l'assistant n'en produit pas, elle est donc
/// forgée, et la session se ferme (« capture terminée ») au lieu de continuer avec lui.
fn pump_helper_frames(images: &mut File, frames_tx: &mpsc::Sender<RelayFrame>) {
    loop {
        match read_frame(images) {
            Ok(Some(bytes)) => match RelayFrame::decode(&bytes) {
                Ok(frame) => {
                    let Some(frame) = admit_helper_frame(frame) else {
                        tracing::warn!(
                            "trame non admise de l'assistant de bureau : session fermée"
                        );
                        break;
                    };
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
}

/// Relit la sortie d'erreur de l'assistant ligne à ligne jusqu'à sa fin et passe chaque ligne à
/// `sink`, **assainie** : tronquée à [`MAX_LOG_LINE`] octets, caractères de contrôle échappés
/// (l'utilisateur ne peut pas fabriquer de fausses lignes du journal du service), au plus
/// [`MAX_LOG_LINES`] lignes par [`LOG_WINDOW`] (les suivantes sont lues et jetées, avec une mention).
pub async fn forward_log(reader: impl AsyncRead + Unpin, mut sink: impl FnMut(&str)) {
    let mut reader = BufReader::new(reader);
    let mut line = Vec::new();
    let mut window_start = Instant::now();
    let mut in_window: u32 = 0;
    let limit = u64::try_from(MAX_LOG_LINE).unwrap_or(u64::MAX);
    loop {
        line.clear();
        let read = match (&mut reader).take(limit).read_until(b'\n', &mut line).await {
            Ok(0) => return,
            Ok(read) => read,
            Err(error) => {
                tracing::debug!(%error, "journal de l'assistant de bureau interrompu");
                return;
            }
        };
        // Ligne trop longue : la suite, jusqu'à la fin de ligne, est lue et jetée.
        if read >= MAX_LOG_LINE && line.last() != Some(&b'\n') && !skip_line(&mut reader).await {
            return;
        }
        if window_start.elapsed() >= LOG_WINDOW {
            window_start = Instant::now();
            in_window = 0;
        }
        in_window = in_window.saturating_add(1);
        if in_window > MAX_LOG_LINES {
            if in_window == MAX_LOG_LINES + 1 {
                sink("(lignes suivantes jetées : débit du journal de l'assistant dépassé)");
            }
            continue;
        }
        sink(&sanitize_log_line(&line));
    }
}

/// Lit et jette jusqu'à la fin de ligne ; `false` à la fin du flux ou sur erreur.
async fn skip_line(reader: &mut (impl AsyncBufReadExt + Unpin)) -> bool {
    loop {
        let (consumed, done) = match reader.fill_buf().await {
            Ok([]) | Err(_) => return false,
            Ok(buffer) => match buffer.iter().position(|b| *b == b'\n') {
                Some(at) => (at + 1, true),
                None => (buffer.len(), false),
            },
        };
        reader.consume(consumed);
        if done {
            return true;
        }
    }
}

/// Ligne lisible sur une seule ligne du journal : fin de ligne retirée, caractères de contrôle
/// (dont `\r`, `\n`, échappements de terminal) échappés.
fn sanitize_log_line(line: &[u8]) -> String {
    let text = String::from_utf8_lossy(line.trim_ascii_end());
    let mut clean = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_control() {
            clean.extend(c.escape_default());
        } else {
            clean.push(c);
        }
    }
    clean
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
    async fn l_assistant_relie_par_une_paire_de_sockets_rend_compte_puis_sort_a_la_fin_des_controles()
     {
        // `cat` renvoie sur sa sortie (la même socket) ce qu'il lit sur son entrée.
        let mut helper = spawn(Command::new("/bin/cat"), Transport::SocketPair).expect("lancement");
        write_frame(
            &mut helper.controls,
            &HelperStartup::Ready.to_json().expect("encodage"),
        )
        .expect("écriture");
        let mut images = await_startup(helper.images, &mut helper.child, Duration::from_secs(10))
            .await
            .expect("assistant prêt");
        // L'entrée et la sortie de l'assistant sont des sockets, pas des tubes.
        #[cfg(target_os = "linux")]
        for fd in [0, 1] {
            let pid = helper.child.id().expect("pid");
            let link = std::fs::read_link(format!("/proc/{pid}/fd/{fd}")).expect("descripteur");
            assert!(
                link.to_string_lossy().starts_with("socket:"),
                "{fd} : {link:?}"
            );
        }
        // Fin des contrôles : l'assistant lit une fin de flux et sort, alors que la sortie est
        // toujours ouverte de ce côté.
        close_controls(&helper.controls);
        let status = tokio::time::timeout(Duration::from_secs(10), helper.child.wait())
            .await
            .expect("assistant sorti à la fin des contrôles")
            .expect("statut");
        assert!(status.success(), "{status}");
        assert_eq!(read_frame(&mut images).expect("lecture"), None);
    }

    #[tokio::test]
    async fn l_assistant_lance_a_ses_tubes_et_rend_compte() {
        // `cat` renvoie sur sa sortie ce qu'il lit : le compte rendu écrit sur son entrée revient.
        let mut helper = spawn(Command::new("/bin/cat"), Transport::Pipes).expect("lancement");
        write_frame(
            &mut helper.controls,
            &HelperStartup::Ready.to_json().expect("encodage"),
        )
        .expect("écriture");
        let images = await_startup(helper.images, &mut helper.child, Duration::from_secs(10)).await;
        assert!(images.is_ok(), "{images:?}");
    }

    fn control(control: &DesktopControl) -> RelayFrame {
        RelayFrame::Control(control.to_json().expect("encodage"))
    }

    #[test]
    fn seules_les_trames_d_un_assistant_legitime_sont_admises() {
        use rmm_protocol::desktop::{ConsentState, DesktopKind};
        let admitted = [
            RelayFrame::Data(vec![1, 2, 3]),
            control(&DesktopControl::Pong { seq: 4 }),
            control(&DesktopControl::Clipboard { text: "x".into() }),
            control(&DesktopControl::Stats {
                fps: 30,
                kbps: 1000,
                frames_encoded: 10,
                cpu_permille: 5,
            }),
        ];
        for frame in admitted {
            assert_eq!(admit_helper_frame(frame.clone()), Some(frame));
        }
        // Réservées au service (ou au spectateur) : un assistant sous le compte de l'utilisateur
        // ne peut pas les affirmer.
        let refused = [
            RelayFrame::Close("texte arbitraire".into()),
            control(&DesktopControl::Consent {
                state: ConsentState::Granted,
            }),
            control(&DesktopControl::ControlPaused { paused: true }),
            control(&DesktopControl::ControlAvailable { available: false }),
            control(&DesktopControl::DesktopChanged {
                desktop: DesktopKind::Secure,
            }),
            control(&DesktopControl::ReleaseAll),
            RelayFrame::Control(b"pas du json".to_vec()),
        ];
        for frame in refused {
            assert_eq!(admit_helper_frame(frame.clone()), None, "{frame:?}");
        }
    }

    #[test]
    fn une_trame_forgee_par_l_assistant_ferme_la_session() {
        use rmm_protocol::desktop::ConsentState;
        let image = RelayFrame::Data(vec![7; 16]);
        let consent = control(&DesktopControl::Consent {
            state: ConsentState::Granted,
        });
        let file = frames_file(&[
            image.encode(),
            consent.encode(),
            RelayFrame::Data(vec![8; 16]).encode(),
        ]);
        let mut images = File::open(file.path()).expect("fichier");
        let (frames_tx, mut frames) = mpsc::channel(8);
        pump_helper_frames(&mut images, &frames_tx);
        drop(frames_tx);
        assert_eq!(frames.try_recv().ok(), Some(image));
        // Ni le consentement forgé, ni ce qui suit.
        assert!(frames.try_recv().is_err());
    }

    #[tokio::test]
    async fn le_journal_de_l_assistant_est_borne_et_assaini() {
        let mut input = Vec::new();
        // Fausse ligne du journal du service, glissée par un retour chariot et une séquence ANSI.
        input.extend_from_slice(b"ok\r2026-12-07 INFO faux\x1b[2K\n");
        input.extend(std::iter::repeat_n(b'a', MAX_LOG_LINE * 3));
        input.push(b'\n');
        input.extend_from_slice(b"suite\n");
        for n in 0..(MAX_LOG_LINES * 2) {
            input.extend_from_slice(format!("ligne {n}\n").as_bytes());
        }
        let mut lines = Vec::new();
        forward_log(&input[..], |line| lines.push(line.to_owned())).await;

        assert_eq!(lines[0], "ok\\r2026-12-07 INFO faux\\u{1b}[2K");
        assert!(
            lines
                .iter()
                .all(|line| !line.contains(['\r', '\n', '\x1b']))
        );
        assert_eq!(lines[1].len(), MAX_LOG_LINE, "ligne tronquée");
        assert_eq!(
            lines[2], "suite",
            "la suite de la ligne trop longue est jetée"
        );
        let max = usize::try_from(MAX_LOG_LINES).expect("borne");
        assert_eq!(lines.len(), max + 1, "plafond de débit, plus une mention");
        assert!(lines[max].contains("jetées"), "{:?}", lines[max]);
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
