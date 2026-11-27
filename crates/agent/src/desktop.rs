//! Jambe agent du relais pour le bureau distant (lot 4 ; CDC §4.3 mécanisme 5, annexe C.3).
//!
//! La plateforme fournit la capture, l'encodage et l'injection sous la forme d'un
//! [`DesktopStream`] : des trames déjà formées pour le relais (images avec leur en-tête vidéo,
//! contrôles de l'agent vers le navigateur) et une file des contrôles des spectateurs. Ce module
//! ouvre la jambe agent avec le connecteur **épinglé** du canal de contrôle (S3), puis pompe dans
//! les deux sens. **Une seule copie du flux part de l'agent**, quel que soit le nombre de
//! spectateurs : le relais la diffuse, et demande une image clé (`request_keyframe`) à l'arrivée de
//! chacun.
//!
//! Les contrôles reçus sont **revérifiés** ici ([`DesktopControl::parse_from`], rôle spectateur)
//! avant d'atteindre la capture : l'injection d'entrées tourne avec les droits les plus élevés du
//! poste, elle ne reçoit que des messages lisibles, bornés et émis par un spectateur.
//!
//! Contre-pression : la plateforme écrit dans `frames` avec `try_send` ; une file pleine signifie un
//! réseau plus lent que l'encodeur, elle saute alors l'image et force une image clé à la suivante
//! (et baisse son débit), au lieu d'accumuler du retard.

use futures_util::{SinkExt, StreamExt};
use rmm_protocol::desktop::DesktopControl;
use rmm_protocol::messages::ChannelRefusal;
use rmm_protocol::relay::{LegRole, RelayFrame, RelayOpen};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

use crate::platform::ChannelContext;
use crate::relay::{RelayStats, close_leg, connect_leg};

/// Taille conseillée de la file des trames vers le relais (environ une seconde à 30 images/s).
pub const FRAME_QUEUE: usize = 32;
/// Taille conseillée de la file des contrôles des spectateurs.
pub const CONTROL_QUEUE: usize = 256;

/// Capture et injection d'une session de bureau, vues par la jambe du relais.
pub struct DesktopStream {
    /// Trames vers le relais, déjà formées : `RelayFrame::Data` (image avec son en-tête vidéo) ou
    /// `RelayFrame::Control` (contrôle de l'agent vers le navigateur). Fermée : la capture est
    /// finie (fin de session côté poste).
    pub frames: mpsc::Receiver<RelayFrame>,
    /// Contrôles des spectateurs, déjà vérifiés.
    pub controls: mpsc::Sender<DesktopControl>,
    /// Annulé quand la session se termine, quelle qu'en soit la raison : la capture s'arrête.
    pub stop: CancellationToken,
}

/// Ouvre la jambe agent de `relay` et la fait vivre avec `stream` jusqu'à la fin de l'un ou de
/// l'autre, ou jusqu'à l'annulation de `context.cancel`. La capture est toujours arrêtée en sortie.
pub async fn run_desktop(
    relay: RelayOpen,
    context: ChannelContext,
    stream: DesktopStream,
    stats: Option<&RelayStats>,
) -> Result<(), ChannelRefusal> {
    let stop = stream.stop.clone();
    let result = pump(relay, context, stream, stats).await;
    stop.cancel();
    result
}

async fn pump(
    relay: RelayOpen,
    context: ChannelContext,
    mut stream: DesktopStream,
    stats: Option<&RelayStats>,
) -> Result<(), ChannelRefusal> {
    let session_id = relay.session_id;
    let Some(mut ws) = connect_leg(relay, &context).await? else {
        return Ok(());
    };
    tracing::info!(%session_id, "bureau ouvert sur le relais");

    let reason = loop {
        tokio::select! {
            () = context.cancel.cancelled() => break "fermée par le serveur",
            () = stream.stop.cancelled() => break "capture arrêtée",
            frame = stream.frames.recv() => match frame {
                Some(frame) => {
                    let data_len = match &frame {
                        RelayFrame::Data(bytes) => Some(bytes.len()),
                        RelayFrame::Control(_) | RelayFrame::Close(_) => None,
                    };
                    if ws.send(Message::binary(frame.encode())).await.is_err() {
                        break "relais perdu";
                    }
                    if let (Some(len), Some(stats)) = (data_len, stats) {
                        stats.record(len);
                    }
                }
                None => break "capture terminée",
            },
            message = ws.next() => match message {
                Some(Ok(Message::Binary(bytes))) => match RelayFrame::decode(&bytes) {
                    Ok(RelayFrame::Control(json)) => {
                        match DesktopControl::parse_from(&json, LegRole::Viewer) {
                            Ok(control) => {
                                if stream.controls.send(control).await.is_err() {
                                    break "capture terminée";
                                }
                            }
                            Err(error) => {
                                tracing::debug!(%session_id, %error, "contrôle de bureau ignoré");
                            }
                        }
                    }
                    Ok(RelayFrame::Close(_)) => break "fermée par le relais",
                    Ok(RelayFrame::Data(_)) => {
                        tracing::debug!(%session_id, "données inattendues sur un bureau, ignorées");
                    }
                    Err(error) => {
                        tracing::debug!(%session_id, %error, "trame du relais illisible");
                    }
                },
                Some(Ok(Message::Close(_))) | None => break "relais fermé",
                Some(Ok(_)) => {}
                Some(Err(error)) => {
                    tracing::debug!(%session_id, %error, "jambe agent en erreur");
                    break "relais perdu";
                }
            },
        }
    };
    tracing::info!(%session_id, reason, "bureau fermé");
    stream.stop.cancel();
    close_leg(&mut ws, session_id, reason).await;
    Ok(())
}
