//! Vie d'une session d'agent établie : ordres sortants, `Ping` à chaque battement, détection de
//! connexion morte, enregistrement en base des messages qui doivent survivre, diffusion aux
//! abonnés.
//!
//! Tout se passe dans la tâche de la session : les écritures en base d'un agent ne bloquent que
//! lui, jamais le registre ni les autres agents.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use rmm_protocol::codec;
use rmm_protocol::ids::AgentId;
use rmm_protocol::messages::{AgentMessage, ServerMessage};
use rmm_protocol::update::UpdateState;
use rmm_server_core::repo::machines::MachineStatus;
use rmm_server_core::{AgentEvent, AgentHub, AuditEvent, Database, MachineId, OrgScope, Outcome};
use serde_json::json;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::{Instant, MissedTickBehavior};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

use crate::config::GatewayConfig;
use crate::handshake::Admitted;
use crate::hub::{self, Hub, Registration};

/// Délai maximal d'écriture d'une trame : au-delà, la connexion est tenue pour morte.
const SEND_TIMEOUT: Duration = Duration::from_secs(30);
/// Délai accordé à la trame de fermeture.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
/// Intervalle minimal entre deux mises à jour de `last_seen_at` pendant une session.
const LAST_SEEN_REFRESH: Duration = Duration::from_secs(60);

/// Pourquoi une session s'est terminée.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SessionEnd {
    /// Arrêt du serveur.
    Shutdown,
    /// Une nouvelle connexion du même agent a pris la place.
    Replaced,
    /// L'agent a fermé proprement.
    ClosedByAgent,
    /// Fin de flux ou erreur de transport.
    ConnectionLost(String),
    /// Aucune trame de l'agent depuis plusieurs battements.
    HeartbeatTimeout,
}

/// Ce que la session partage avec la passerelle.
pub(crate) struct SessionContext {
    pub(crate) db: Database,
    pub(crate) hub: Arc<Hub>,
    pub(crate) config: GatewayConfig,
    pub(crate) peer: IpAddr,
    pub(crate) shutdown: CancellationToken,
}

/// Retire la session du registre quand la tâche se termine, même interrompue.
struct RegistrationGuard {
    hub: Arc<Hub>,
    registration: Registration,
    released: bool,
}

impl RegistrationGuard {
    /// Retire la session ; rend `true` si c'était encore la session courante de l'agent.
    fn release(&mut self) -> bool {
        if self.released {
            return false;
        }
        self.released = true;
        hub::close_pending(&self.registration.pending);
        self.hub
            .unregister(&self.registration.agent, self.registration.generation)
    }
}

impl Drop for RegistrationGuard {
    fn drop(&mut self) {
        self.release();
    }
}

/// Une session, de l'inscription au registre jusqu'à sa fin.
struct Session<'a> {
    ctx: &'a SessionContext,
    agent: AgentId,
    machine: MachineId,
    scope: OrgScope,
}

/// Fait vivre la session d'un agent admis jusqu'à sa fin.
pub(crate) async fn run<S>(mut ws: WebSocketStream<S>, admitted: Admitted, ctx: &SessionContext)
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let Admitted {
        agent_id,
        session,
        info,
    } = admitted;
    let session = Session {
        ctx,
        agent: agent_id,
        machine: session.machine.id,
        scope: session.scope.with_source_ip(ctx.peer),
    };
    let registration = ctx
        .hub
        .register(agent_id, session.scope.org_id().clone(), session.machine);
    let mut guard = RegistrationGuard {
        hub: Arc::clone(&ctx.hub),
        registration,
        released: false,
    };
    tracing::info!(
        agent_id = %agent_id,
        machine = %session.machine,
        org = %session.scope.org_id(),
        peer = %ctx.peer,
        agent_version = %info.agent_version,
        "session d'agent établie"
    );
    session
        .set_status(MachineStatus::Online, Some(&info.agent_version))
        .await;

    let end = session.serve(&mut ws, &mut guard.registration).await;
    if matches!(end, SessionEnd::Shutdown | SessionEnd::Replaced) {
        match tokio::time::timeout(CLOSE_TIMEOUT, ws.close(None)).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::debug!(%error, "fermeture WebSocket incomplète"),
            Err(_) => tracing::debug!("fermeture WebSocket sans réponse"),
        }
    }
    tracing::info!(agent_id = %agent_id, machine = %session.machine, ?end, "session d'agent terminée");

    if guard.release() {
        session.set_status(MachineStatus::Offline, None).await;
        // Une nouvelle session a pu s'inscrire et écrire « en ligne » avant notre « hors ligne » :
        // on rétablit l'état qu'elle a écrit.
        if ctx.hub.is_online(&agent_id) {
            session.set_status(MachineStatus::Online, None).await;
        }
    }
}

impl Session<'_> {
    async fn serve<S>(
        &self,
        ws: &mut WebSocketStream<S>,
        registration: &mut Registration,
    ) -> SessionEnd
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let config = self.ctx.config;
        let mut ping =
            tokio::time::interval_at(Instant::now() + config.heartbeat, config.heartbeat);
        ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut seq: u64 = 0;
        let mut last_frame = Instant::now();
        let mut last_refresh = Instant::now();
        loop {
            tokio::select! {
                () = self.ctx.shutdown.cancelled() => return SessionEnd::Shutdown,
                () = registration.replaced.cancelled() => return SessionEnd::Replaced,
                () = tokio::time::sleep_until(last_frame + config.dead_after()) => {
                    tracing::warn!(
                        agent_id = %self.agent,
                        silence_secs = config.dead_after().as_secs(),
                        "aucune trame de l'agent : connexion tenue pour morte"
                    );
                    return SessionEnd::HeartbeatTimeout;
                }
                _ = ping.tick() => {
                    seq += 1;
                    if let Err(end) = send(ws, &ServerMessage::Ping { seq }).await {
                        return end;
                    }
                }
                outgoing = registration.outgoing.recv() => {
                    // Le registre ne garde l'émetteur que tant que la session est inscrite.
                    let Some(outgoing) = outgoing else {
                        return SessionEnd::Replaced;
                    };
                    if let Err(end) = send(ws, &outgoing).await {
                        return end;
                    }
                }
                frame = ws.next() => {
                    let frame = match frame {
                        None => return SessionEnd::ConnectionLost("fin du flux".into()),
                        Some(Err(error)) => return SessionEnd::ConnectionLost(error.to_string()),
                        Some(Ok(frame)) => frame,
                    };
                    last_frame = Instant::now();
                    match frame {
                        Message::Text(text) => match codec::decode::<AgentMessage>(text.as_str()) {
                            Ok(message) => {
                                if matches!(message, AgentMessage::Pong { .. })
                                    && last_refresh.elapsed() >= LAST_SEEN_REFRESH
                                {
                                    last_refresh = Instant::now();
                                    self.set_status(MachineStatus::Online, None).await;
                                }
                                self.on_message(message, registration).await;
                            }
                            Err(error) => {
                                tracing::warn!(agent_id = %self.agent, %error, "trame d'agent illisible ignorée");
                            }
                        },
                        Message::Close(_) => return SessionEnd::ClosedByAgent,
                        Message::Binary(_) => {
                            tracing::warn!(agent_id = %self.agent, "trame binaire inattendue ignorée");
                        }
                        Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
                    }
                }
            }
        }
    }

    async fn set_status(&self, status: MachineStatus, agent_version: Option<&str>) {
        if let Err(error) = self
            .ctx
            .db
            .set_machine_status(&self.scope, self.machine, status, agent_version)
            .await
        {
            tracing::warn!(
                agent_id = %self.agent,
                status = status.as_str(),
                %error,
                "état de la machine non enregistré"
            );
        }
    }

    /// Enregistre ce qui doit survivre, remet une réponse attendue, puis diffuse.
    async fn on_message(&self, message: AgentMessage, registration: &Registration) {
        if let AgentMessage::Pong { .. } = message {
            return;
        }
        self.persist(&message).await;
        hub::deliver_reply(&registration.pending, &message);
        self.ctx.hub.publish(AgentEvent {
            org: self.scope.org_id().clone(),
            machine: self.machine,
            agent: self.agent,
            message,
        });
    }

    async fn persist(&self, message: &AgentMessage) {
        let db = &self.ctx.db;
        let (what, result) = match message {
            AgentMessage::Inventory { inventory, .. } => (
                "inventaire",
                db.store_inventory(&self.scope, self.machine, inventory)
                    .await,
            ),
            AgentMessage::CommandOutput(output) => {
                let result = db
                    .append_command_output(
                        &self.scope,
                        output.job_id,
                        self.machine,
                        output.stream,
                        &output.data,
                    )
                    .await;
                if let Ok(true) = result {
                    tracing::debug!(job_id = %output.job_id, "sortie de commande tronquée au plafond");
                }
                ("sortie de commande", result.map(|_| ()))
            }
            AgentMessage::CommandFinished(finished) => (
                "fin de commande",
                db.finish_command(&self.scope, self.machine, finished).await,
            ),
            AgentMessage::ChannelRefused { session_id, reason } => {
                tracing::info!(agent_id = %self.agent, %session_id, ?reason, "canal refusé par l'agent");
                let event = AuditEvent::new("channel.refused")
                    .target("relay_session", session_id)
                    .outcome(Outcome::Failure)
                    .details(json!({ "machine_id": self.machine, "reason": reason }));
                ("refus de canal", db.record_audit(&self.scope, event).await)
            }
            AgentMessage::UpdateStatus(status) => {
                tracing::info!(agent_id = %self.agent, ?status, "état de mise à jour de l'agent");
                let outcome = match status.state {
                    UpdateState::Rejected { .. } | UpdateState::RolledBack { .. } => {
                        Outcome::Failure
                    }
                    UpdateState::Downloading | UpdateState::Verified => Outcome::Success,
                };
                let event = AuditEvent::new("agent.update_status")
                    .target("machine", self.machine)
                    .outcome(outcome)
                    .details(serde_json::to_value(status).unwrap_or_default());
                (
                    "état de mise à jour",
                    db.record_audit(&self.scope, event).await,
                )
            }
            AgentMessage::Error { correlation, error } => {
                tracing::warn!(
                    agent_id = %self.agent,
                    ?correlation,
                    code = ?error.code,
                    message = %error.message,
                    "erreur rapportée par l'agent"
                );
                return;
            }
            AgentMessage::Unknown => {
                tracing::debug!(agent_id = %self.agent, "message d'agent inconnu ignoré");
                return;
            }
            _ => return,
        };
        if let Err(error) = result {
            tracing::warn!(agent_id = %self.agent, what, %error, "message d'agent non enregistré");
        }
    }
}

async fn send<S>(ws: &mut WebSocketStream<S>, message: &ServerMessage) -> Result<(), SessionEnd>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let text = match codec::encode(message) {
        Ok(text) => text,
        Err(error) => {
            // Ordre trop gros ou non sérialisable : il est perdu, la session continue.
            tracing::error!(%error, "ordre non encodable abandonné");
            return Ok(());
        }
    };
    match tokio::time::timeout(SEND_TIMEOUT, ws.send(Message::text(text))).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => Err(SessionEnd::ConnectionLost(error.to_string())),
        Err(_) => Err(SessionEnd::ConnectionLost("écriture bloquée".into())),
    }
}
