//! Vie d'une session d'agent établie : ordres sortants, `Ping` à chaque battement, détection de
//! connexion morte, enregistrement en base des messages qui doivent survivre (inventaire, sorties
//! et fins de commandes, résultats de déploiement…), diffusion aux abonnés.
//!
//! Fin de session sans session de remplacement : la machine passe hors ligne et ses exécutions de
//! commandes encore en vol sont closes en échec (aucune fin ne viendra plus par cette session). Une
//! session coupée parce que la machine a été désactivée ou retirée ([`AgentHub::disconnect`]) se
//! termine de la même façon.
//!
//! Tout se passe dans la tâche de la session : les écritures en base d'un agent ne bloquent que
//! lui, jamais le registre ni les autres agents.
//!
//! Dans la session, la boucle de la connexion (battements, ordres, lecture des trames) ne
//! s'arrête jamais sur la base : les écritures passent par une file vers l'enregistreur de la
//! session, qui les applique dans l'ordre d'arrivée (état, messages, puis remise de la réponse
//! attendue et diffusion). Une base lente retarde les réponses, elle ne coupe pas la session :
//! sans cela, plus aucun `Ping` ne partait pendant l'écriture et l'agent tenait la connexion pour
//! morte. File pleine : la boucle cesse de lire les trames de l'agent (contre-pression TCP) mais
//! continue d'envoyer ses `Ping`, et ce temps ne compte pas comme un silence de l'agent.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use rmm_protocol::codec;
use rmm_protocol::handshake::OsFamily;
use rmm_protocol::ids::AgentId;
use rmm_protocol::messages::{AgentMessage, Correlation, ServerMessage};
use rmm_protocol::update::UpdateState;
use rmm_server_core::metrics;
use rmm_server_core::repo::machines::MachineStatus;
use rmm_server_core::{AgentEvent, AgentHub, AuditEvent, Database, MachineId, OrgScope, Outcome};
use serde_json::json;
use time::OffsetDateTime;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc;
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
/// Écritures en attente de l'enregistreur, par session.
const WRITE_QUEUE: usize = 64;

/// Écriture confiée à l'enregistreur de la session.
#[derive(Debug)]
enum Write {
    /// État de la machine (et version de l'agent, à l'ouverture).
    Status(MachineStatus, Option<String>),
    /// Message de l'agent : enregistré, remis à la requête qui l'attend, puis diffusé.
    Message(AgentMessage),
}

/// Pourquoi une session s'est terminée.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SessionEnd {
    /// Arrêt du serveur.
    Shutdown,
    /// Une nouvelle connexion du même agent a pris la place.
    Replaced,
    /// Machine désactivée ou retirée du parc : la session est coupée.
    Revoked,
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

/// Compte l'agent dans `rmm_agents_connected` le temps de la session, même interrompue.
struct ConnectedGauge {
    os: &'static str,
    version: String,
}

impl ConnectedGauge {
    fn new(os: OsFamily, version: &str) -> Self {
        let os = match os {
            OsFamily::Windows => "windows",
            OsFamily::Linux => "linux",
            OsFamily::Macos => "macos",
        };
        metrics::AGENTS_CONNECTED.inc(&[os, version]);
        Self {
            os,
            version: version.to_owned(),
        }
    }
}

impl Drop for ConnectedGauge {
    fn drop(&mut self) {
        metrics::AGENTS_CONNECTED.dec(&[self.os, &self.version]);
    }
}

impl SessionEnd {
    /// Motif pour `rmm_agent_sessions_closed_total`.
    fn label(&self) -> &'static str {
        match self {
            Self::Shutdown => "shutdown",
            Self::Replaced => "replaced",
            Self::Revoked => "revoked",
            Self::ClosedByAgent => "closed_by_agent",
            Self::ConnectionLost(_) => "connection_lost",
            Self::HeartbeatTimeout => "heartbeat_timeout",
        }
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
    let connected = ConnectedGauge::new(info.os, &info.agent_version);
    tracing::info!(
        agent_id = %agent_id,
        machine = %session.machine,
        org = %session.scope.org_id(),
        peer = %ctx.peer,
        agent_version = %info.agent_version,
        "session d'agent établie"
    );
    let (writes, queued) = mpsc::channel(WRITE_QUEUE);
    // File neuve : la place est libre, l'état « en ligne » est la première écriture.
    let online = Write::Status(MachineStatus::Online, Some(info.agent_version.clone()));
    if let Err(error) = writes.try_send(online) {
        tracing::warn!(agent_id = %agent_id, %error, "état « en ligne » non mis en file");
    }
    let pending = Arc::clone(&guard.registration.pending);
    let connection = async {
        // `writes` est rendu avec la fin de la boucle : l'enregistreur vide alors sa file et
        // s'arrête.
        let end = session
            .serve(&mut ws, &mut guard.registration, writes)
            .await;
        if matches!(
            end,
            SessionEnd::Shutdown | SessionEnd::Replaced | SessionEnd::Revoked
        ) {
            match tokio::time::timeout(CLOSE_TIMEOUT, ws.close(None)).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => tracing::debug!(%error, "fermeture WebSocket incomplète"),
                Err(_) => tracing::debug!("fermeture WebSocket sans réponse"),
            }
        }
        end
    };
    // Les réponses lues avant la fin sont remises avant la fermeture de la table des requêtes.
    let (end, ()) = tokio::join!(connection, session.record(queued, &pending));
    tracing::info!(
        agent_id = %agent_id,
        machine = %session.machine,
        reason = end.label(),
        ?end,
        "session d'agent terminée"
    );
    metrics::AGENT_SESSIONS_CLOSED.inc(&[end.label()]);
    drop(connected);

    if guard.release() {
        session.set_status(MachineStatus::Offline, None).await;
        // Une nouvelle session a pu s'inscrire et écrire « en ligne » avant notre « hors ligne » :
        // on rétablit l'état qu'elle a écrit.
        if ctx.hub.is_online(&agent_id) {
            session.set_status(MachineStatus::Online, None).await;
        } else if end != SessionEnd::Shutdown {
            // Arrêt du serveur : l'agent poursuit ses exécutions et peut en rapporter la fin à sa
            // reconnexion ; à défaut, l'échéance du planificateur les clôt.
            session.fail_inflight_commands().await;
        }
    }
}

impl Session<'_> {
    /// Boucle de la connexion. Ne lit une trame de l'agent qu'avec une place réservée dans la file
    /// de l'enregistreur : elle n'attend donc jamais la base.
    async fn serve<S>(
        &self,
        ws: &mut WebSocketStream<S>,
        registration: &mut Registration,
        writes: mpsc::Sender<Write>,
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
        let mut slot = None;
        loop {
            let dead_at = last_frame + config.dead_after();
            tokio::select! {
                () = self.ctx.shutdown.cancelled() => return SessionEnd::Shutdown,
                () = registration.replaced.cancelled() => return SessionEnd::Replaced,
                () = registration.revoked.cancelled() => return SessionEnd::Revoked,
                reserved = writes.reserve(), if slot.is_none() => {
                    // L'enregistreur vit aussi longtemps que cette boucle : la file reste ouverte.
                    let Ok(reserved) = reserved else {
                        return SessionEnd::ConnectionLost("enregistreur arrêté".into());
                    };
                    slot = Some(reserved);
                    // Le compte du silence repart : le temps passé sans lire (file pleine) n'est
                    // pas un silence de l'agent. Sans attente, c'est l'instant de la trame lue.
                    last_frame = Instant::now();
                }
                () = tokio::time::sleep_until(dead_at), if slot.is_some() => {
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
                frame = ws.next(), if slot.is_some() => {
                    let frame = match frame {
                        None => return SessionEnd::ConnectionLost("fin du flux".into()),
                        Some(Err(error)) => return SessionEnd::ConnectionLost(error.to_string()),
                        Some(Ok(frame)) => frame,
                    };
                    last_frame = Instant::now();
                    match frame {
                        Message::Text(text) => match codec::decode::<AgentMessage>(text.as_str()) {
                            Ok(AgentMessage::Pong { .. }) => {
                                if last_refresh.elapsed() >= LAST_SEEN_REFRESH
                                    && let Some(reserved) = slot.take()
                                {
                                    last_refresh = Instant::now();
                                    reserved.send(Write::Status(MachineStatus::Online, None));
                                }
                            }
                            Ok(message) => {
                                if let Some(reserved) = slot.take() {
                                    reserved.send(Write::Message(message));
                                }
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

    /// Clôt en échec les exécutions de commandes encore en vol de la machine.
    async fn fail_inflight_commands(&self) {
        match self
            .ctx
            .db
            .fail_inflight_commands(&self.scope, self.machine)
            .await
        {
            Ok(0) => {}
            Ok(closed) => tracing::info!(
                agent_id = %self.agent,
                closed,
                "exécutions en vol closes en échec à la fin de la session"
            ),
            Err(error) => tracing::warn!(
                agent_id = %self.agent,
                %error,
                "exécutions en vol non closes à la fin de la session"
            ),
        }
    }

    /// Enregistreur de la session : applique les écritures dans l'ordre jusqu'à la fermeture de
    /// la file, puis rend la main une fois la file vidée.
    async fn record(&self, mut queued: mpsc::Receiver<Write>, pending: &hub::PendingMap) {
        while let Some(write) = queued.recv().await {
            match write {
                Write::Status(status, version) => self.set_status(status, version.as_deref()).await,
                Write::Message(message) => self.on_message(message, pending).await,
            }
        }
    }

    /// Enregistre ce qui doit survivre, remet une réponse attendue, puis diffuse.
    async fn on_message(&self, message: AgentMessage, pending: &hub::PendingMap) {
        self.persist(&message).await;
        hub::deliver_reply(pending, &message);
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
                if let Err(error) = db.record_audit(&self.scope, event).await {
                    tracing::warn!(agent_id = %self.agent, %error, "état de mise à jour non audité");
                }
                // Campagne de mise à jour (mécanisme 7) : avant la diffusion, comme les
                // résultats de déploiement.
                (
                    "état de mise à jour",
                    db.record_agent_update_status(
                        &self.scope,
                        self.machine,
                        status,
                        OffsetDateTime::now_utc(),
                    )
                    .await
                    .map(|_| ()),
                )
            }
            // Résultats de déploiement : enregistrés ici, avant la diffusion, pour qu'un abonné en
            // retard (planificateur) n'en perde aucun.
            AgentMessage::PackageProgress { .. }
            | AgentMessage::PackageResult(_)
            | AgentMessage::WindowsUpdatesInstalled(_) => (
                "résultat de déploiement",
                self.record_deployment(message).await,
            ),
            AgentMessage::Error { correlation, error } => {
                tracing::warn!(
                    agent_id = %self.agent,
                    ?correlation,
                    code = ?error.code,
                    message = %error.message,
                    "erreur rapportée par l'agent"
                );
                match correlation {
                    Correlation::Deployment(_) => (
                        "refus de déploiement",
                        self.record_deployment(message).await,
                    ),
                    Correlation::Update(version) => (
                        "refus de mise à jour",
                        db.record_agent_update_error(
                            &self.scope,
                            self.machine,
                            version,
                            error,
                            OffsetDateTime::now_utc(),
                        )
                        .await
                        .map(|_| ()),
                    ),
                    _ => return,
                }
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

    /// Enregistre un message de déploiement (étape, résultat, refus) avec la garde de l'agent.
    async fn record_deployment(&self, message: &AgentMessage) -> rmm_server_core::Result<()> {
        let recorded = self
            .ctx
            .db
            .record_agent_deployment_message(
                &self.scope,
                self.machine,
                self.agent,
                message,
                OffsetDateTime::now_utc(),
            )
            .await?;
        if let Some(status) = recorded {
            tracing::debug!(agent_id = %self.agent, status = status.as_str(), "résultat de déploiement enregistré");
        }
        Ok(())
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
