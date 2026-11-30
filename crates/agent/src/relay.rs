//! Jambe agent du relais pour un terminal interactif (lot 2, mode B de l'annexe C.6).
//!
//! La plateforme lance le processus dans un pseudo-terminal (PTY sous Unix, ConPTY sous Windows)
//! et le décrit par un [`TerminalProcess`] : sortie, entrée, redimensionnement, fin, arrêt. Ce
//! module ouvre la jambe agent vers le relais avec le connecteur **épinglé** du canal de contrôle
//! (S3), s'annonce par un `RelayHello`, puis pompe les trames dans les deux sens. Une seule copie du
//! flux part de l'agent, quel que soit le nombre de spectateurs : le relais la diffuse.
//!
//! Fin du processus : `TerminalControl::Exited` puis `Close`. Fin demandée (spectateur, serveur,
//! arrêt de l'agent) : le processus **et ses enfants** sont terminés.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use rmm_protocol::ids::SessionId;
use rmm_protocol::messages::ChannelRefusal;
use rmm_protocol::relay::{
    LegRole, RELAY_PROTOCOL_VERSION, RelayFrame, RelayHello, RelayOpen, TerminalControl,
};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

use crate::platform::ChannelContext;
use crate::tls::WsStream;

/// Délai laissé à la sortie restante après la fin du processus.
const DRAIN_GRACE: Duration = Duration::from_millis(500);
/// Délai d'attente du code de sortie une fois la sortie du terminal fermée.
const EXIT_WAIT: Duration = Duration::from_secs(5);

/// Ce que reçoit le processus d'un terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalInput {
    /// Frappes du technicien, telles quelles.
    Data(Vec<u8>),
    Resize {
        cols: u16,
        rows: u16,
    },
}

/// Processus lancé dans un pseudo-terminal, vu par la jambe du relais.
pub struct TerminalProcess {
    /// Sortie du terminal, par morceaux ; fermée quand le pseudo-terminal l'est.
    pub output: mpsc::Receiver<Vec<u8>>,
    /// Entrée et redimensionnements.
    pub input: mpsc::Sender<TerminalInput>,
    /// Code de sortie du processus (absent s'il a été tué par un signal).
    pub exit: oneshot::Receiver<Option<i32>>,
    /// Annulé : le processus et ses enfants sont terminés.
    pub kill: CancellationToken,
}

/// Compteurs de la jambe agent (trames de données réellement envoyées par l'agent), pour vérifier
/// que l'agent n'envoie qu'une fois son flux quel que soit le nombre de spectateurs.
#[derive(Debug, Default)]
pub struct RelayStats {
    data_frames: AtomicU64,
    data_bytes: AtomicU64,
}

impl RelayStats {
    pub fn data_frames(&self) -> u64 {
        self.data_frames.load(Ordering::SeqCst)
    }

    pub fn data_bytes(&self) -> u64 {
        self.data_bytes.load(Ordering::SeqCst)
    }

    pub(crate) fn record(&self, bytes: usize) {
        self.data_frames.fetch_add(1, Ordering::SeqCst);
        self.data_bytes
            .fetch_add(u64::try_from(bytes).unwrap_or(u64::MAX), Ordering::SeqCst);
    }
}

/// Résout l'URL de la jambe agent : une URL `wss://` est prise telle quelle ; un chemin seul
/// (`/relay`) l'est contre l'adresse du canal de contrôle (même hôte, même port).
pub fn resolve_url(leg_url: &str, server_url: &str) -> Result<String, ChannelRefusal> {
    if leg_url.starts_with("wss://") {
        return Ok(leg_url.to_owned());
    }
    let refused = || ChannelRefusal::Failed {
        detail: "URL de la jambe agent invalide".into(),
    };
    if !leg_url.starts_with('/') {
        return Err(refused());
    }
    let rest = server_url.strip_prefix("wss://").ok_or_else(refused)?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() {
        return Err(refused());
    }
    Ok(format!("wss://{authority}{leg_url}"))
}

/// Ouvre la jambe agent de `relay` et la fait vivre avec `process` jusqu'à la fin de l'un ou de
/// l'autre, ou jusqu'à l'annulation de `context.cancel`. Le processus est toujours terminé en
/// sortie.
pub async fn run_terminal(
    relay: RelayOpen,
    context: ChannelContext,
    process: TerminalProcess,
    stats: Option<&RelayStats>,
) -> Result<(), ChannelRefusal> {
    let kill = process.kill.clone();
    let result = pump(relay, context, process, stats).await;
    kill.cancel();
    result
}

/// Ouvre la jambe agent de `relay` avec le connecteur épinglé et s'annonce par un `RelayHello`.
/// `None` : annulé avant la connexion.
pub(crate) async fn connect_leg(
    relay: RelayOpen,
    context: &ChannelContext,
) -> Result<Option<WsStream>, ChannelRefusal> {
    let session_id = relay.session_id;
    let (mut ws, _) = tokio::select! {
        () = context.cancel.cancelled() => return Ok(None),
        connected = context.connector.connect(&relay.url) => connected.map_err(|error| {
            tracing::warn!(%session_id, %error, "jambe agent du relais injoignable");
            ChannelRefusal::Failed { detail: format!("relais injoignable : {error}") }
        })?,
    };
    let hello = RelayHello {
        relay_protocol_version: RELAY_PROTOCOL_VERSION,
        session_id,
        role: LegRole::Agent,
        token: relay.token,
    };
    let hello = serde_json::to_string(&hello).map_err(|error| ChannelRefusal::Failed {
        detail: format!("RelayHello : {error}"),
    })?;
    ws.send(Message::text(hello))
        .await
        .map_err(|error| ChannelRefusal::Failed {
            detail: format!("relais : {error}"),
        })?;
    Ok(Some(ws))
}

/// Envoie la fin du canal au relais, puis ferme le WebSocket.
pub(crate) async fn close_leg(ws: &mut WsStream, session_id: SessionId, reason: &str) {
    let close = RelayFrame::Close(reason.to_owned()).encode();
    if let Err(error) = ws.send(Message::binary(close)).await {
        tracing::debug!(%session_id, %error, "fin non remise au relais");
    }
    if let Err(error) = ws.close(None).await {
        tracing::debug!(%session_id, %error, "fermeture du relais incomplète");
    }
}

async fn pump(
    relay: RelayOpen,
    context: ChannelContext,
    mut process: TerminalProcess,
    stats: Option<&RelayStats>,
) -> Result<(), ChannelRefusal> {
    let session_id = relay.session_id;
    let Some(mut ws) = connect_leg(relay, &context).await? else {
        return Ok(());
    };
    tracing::info!(%session_id, "terminal ouvert sur le relais");

    let reason = loop {
        tokio::select! {
            () = context.cancel.cancelled() => break context.origin.reason(),
            chunk = process.output.recv() => match chunk {
                Some(chunk) => {
                    if send_data(&mut ws, chunk, stats).await.is_err() {
                        break "relais perdu";
                    }
                }
                None => {
                    let code = tokio::time::timeout(EXIT_WAIT, &mut process.exit).await;
                    let code = match code {
                        Ok(Ok(code)) => code,
                        Ok(Err(_)) | Err(_) => None,
                    };
                    exited(&mut ws, code).await;
                    break "processus terminé";
                }
            },
            code = &mut process.exit => {
                let code = code.unwrap_or(None);
                // La sortie encore en vol passe avant la fin.
                while let Ok(Some(chunk)) =
                    tokio::time::timeout(DRAIN_GRACE, process.output.recv()).await
                {
                    if send_data(&mut ws, chunk, stats).await.is_err() {
                        break;
                    }
                }
                exited(&mut ws, code).await;
                break "processus terminé";
            }
            message = ws.next() => match message {
                Some(Ok(Message::Binary(bytes))) => match RelayFrame::decode(&bytes) {
                    Ok(RelayFrame::Data(data)) => {
                        if process.input.send(TerminalInput::Data(data)).await.is_err() {
                            break "terminal fermé";
                        }
                    }
                    Ok(RelayFrame::Control(json)) => {
                        match serde_json::from_slice::<TerminalControl>(&json) {
                            Ok(TerminalControl::Resize { cols, rows }) => {
                                let resize = TerminalInput::Resize { cols, rows };
                                if process.input.send(resize).await.is_err() {
                                    break "terminal fermé";
                                }
                            }
                            Ok(TerminalControl::Exited { .. }) | Err(_) => {
                                tracing::debug!(%session_id, "contrôle de terminal ignoré");
                            }
                        }
                    }
                    Ok(RelayFrame::Close(_)) => break "fermée par le relais",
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
    tracing::info!(%session_id, reason, "terminal fermé");
    process.kill.cancel();
    close_leg(&mut ws, session_id, reason).await;
    Ok(())
}

async fn send_data(
    ws: &mut WsStream,
    chunk: Vec<u8>,
    stats: Option<&RelayStats>,
) -> Result<(), tokio_tungstenite::tungstenite::Error> {
    let len = chunk.len();
    ws.send(Message::binary(RelayFrame::Data(chunk).encode()))
        .await?;
    if let Some(stats) = stats {
        stats.record(len);
    }
    Ok(())
}

async fn exited(ws: &mut WsStream, exit_code: Option<i32>) {
    let control = TerminalControl::Exited { exit_code };
    match serde_json::to_vec(&control) {
        Ok(json) => {
            if let Err(error) = ws
                .send(Message::binary(RelayFrame::Control(json).encode()))
                .await
            {
                tracing::debug!(%error, "fin du processus non remise au relais");
            }
        }
        Err(error) => tracing::warn!(%error, "fin du processus non encodée"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_url_de_la_jambe_agent_se_resout_contre_le_canal_de_controle() {
        assert_eq!(
            resolve_url("/relay", "wss://agents.exemple.fr:8443/agent"),
            Ok("wss://agents.exemple.fr:8443/relay".to_owned())
        );
        assert_eq!(
            resolve_url("/relay", "wss://[::1]:8443/agent?x=1"),
            Ok("wss://[::1]:8443/relay".to_owned())
        );
        assert_eq!(
            resolve_url("wss://relais.exemple.fr:8444/relay", "wss://agents/agent"),
            Ok("wss://relais.exemple.fr:8444/relay".to_owned())
        );
        assert!(resolve_url("ws://relais/relay", "wss://agents/agent").is_err());
        assert!(resolve_url("relay", "wss://agents/agent").is_err());
        assert!(resolve_url("/relay", "ws://agents/agent").is_err());
    }

    #[test]
    fn les_compteurs_comptent_les_trames_envoyees() {
        let stats = RelayStats::default();
        stats.record(3);
        stats.record(5);
        assert_eq!((stats.data_frames(), stats.data_bytes()), (2, 8));
    }
}
