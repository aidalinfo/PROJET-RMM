//! Jambe agent : adaptation du WebSocket tungstenite de l'écouteur agents aux messages du relais.
//!
//! La passerelle sert la jambe en deux temps (#158) : [`Relay::read_agent_hello`] lit le
//! `RelayHello` pendant que la connexion est encore tenue par ses bornes de pair anonyme (place en
//! attente d'admission, délai d'étape, budget de lecture), puis, une place de jambe prise,
//! [`Relay::pair_agent_leg`] consomme le jeton et [`Relay::serve_paired_agent_leg`] fait vivre la
//! jambe. [`Relay::serve_agent_leg`] enchaîne les trois, sans ces bornes.

use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use futures_util::{Sink, SinkExt, Stream, StreamExt, future};
use rmm_protocol::ids::SessionId;
use rmm_protocol::relay::{LegRole, RelayHello};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{Error, Message};

use crate::leg::{self, Incoming, Outgoing, Refusal};
use crate::{Relay, Session};

pub(crate) fn incoming(message: Message) -> Incoming {
    match message {
        Message::Text(text) => Incoming::Text(text.as_str().to_owned()),
        Message::Binary(bytes) => Incoming::Binary(bytes),
        Message::Close(_) => Incoming::Close,
        Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => Incoming::Other,
    }
}

pub(crate) fn outgoing(message: Outgoing) -> Message {
    match message {
        Outgoing::Binary(bytes) => Message::Binary(bytes),
        Outgoing::Close { code, reason } => Message::Close(Some(CloseFrame {
            code: CloseCode::from(code),
            reason: reason.into(),
        })),
    }
}

/// Le WebSocket vu comme une jambe du relais (messages [`Incoming`] et [`Outgoing`]).
fn adapt<W>(ws: W) -> impl Stream<Item = Result<Incoming, Error>> + Sink<Outgoing, Error = Error>
where
    W: Stream<Item = Result<Message, Error>> + Sink<Message, Error = Error>,
{
    ws.map(|message| message.map(incoming))
        .with(|message: Outgoing| future::ready(Ok::<Message, Error>(outgoing(message))))
}

/// `RelayHello` d'une jambe agent, lu et valable en forme (version, rôle, taille) ; son jeton n'est
/// pas encore vérifié ni consommé ([`Relay::pair_agent_leg`]).
pub struct AgentLegHello(RelayHello);

impl AgentLegHello {
    pub fn session_id(&self) -> SessionId {
        self.0.session_id
    }
}

impl fmt::Debug for AgentLegHello {
    // Le jeton n'apparaît jamais dans un journal.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AgentLegHello")
            .field("session_id", &self.0.session_id)
            .finish_non_exhaustive()
    }
}

/// Jambe agent appariée à sa session : le jeton à usage unique est consommé.
pub struct PairedAgentLeg {
    session: Arc<Session>,
    inbox: mpsc::Receiver<Bytes>,
}

impl fmt::Debug for PairedAgentLeg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairedAgentLeg")
            .field("session_id", &self.session.id)
            .finish_non_exhaustive()
    }
}

/// Jambe agent refusée (hello absent, illisible ou démesuré, jeton refusé) : à fermer par
/// [`AgentLegRefused::close`], qui journalise et compte le refus.
#[derive(Debug)]
pub struct AgentLegRefused(Refusal);

impl AgentLegRefused {
    pub fn reason(&self) -> &'static str {
        self.0.reason
    }

    /// Journalise le refus, le compte (`rmm_relay_legs_refused_total`) et ferme la jambe avec son
    /// motif. L'envoi de la fermeture peut attendre un pair qui ne lit pas : l'appelant le borne.
    pub async fn close<S>(self, ws: &mut WebSocketStream<S>, peer: IpAddr)
    where
        S: AsyncRead + AsyncWrite + Unpin + Send,
    {
        let mut socket = Box::pin(adapt(ws));
        crate::refuse_agent_leg(&mut socket, peer, self.0).await;
    }
}

impl Relay {
    /// Fait vivre une jambe agent arrivée sur l'écouteur agents (chemin
    /// [`crate::AGENT_LEG_PATH`]), TLS et WebSocket déjà établis par la passerelle : `RelayHello`
    /// dans [`crate::RelayConfig::hello_timeout`], appariement, puis vie de la jambe.
    pub async fn serve_agent_leg<S>(&self, ws: WebSocketStream<S>, peer: IpAddr)
    where
        S: AsyncRead + AsyncWrite + Unpin + Send,
    {
        self.run_agent_leg(Box::pin(adapt(ws)), peer).await;
    }

    /// Lit le `RelayHello` d'une jambe agent dans `timeout` (le plus court de ce délai et de
    /// [`crate::RelayConfig::hello_timeout`]). Rien n'est consommé : le jeton est vérifié par
    /// [`Relay::pair_agent_leg`]. Une trame qui suit le hello reste dans le WebSocket.
    pub async fn read_agent_hello<S>(
        &self,
        ws: &mut WebSocketStream<S>,
        timeout: Duration,
    ) -> Result<AgentLegHello, AgentLegRefused>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send,
    {
        let timeout = timeout.min(self.inner.config.hello_timeout);
        let mut socket = Box::pin(adapt(ws));
        leg::read_hello(&mut socket, timeout, LegRole::Agent)
            .await
            .map(AgentLegHello)
            .map_err(AgentLegRefused)
    }

    /// Apparie la jambe à sa session et **consomme** le jeton : synchrone, rien ne peut
    /// l'interrompre entre la consommation et le retour.
    pub fn pair_agent_leg(&self, hello: &AgentLegHello) -> Result<PairedAgentLeg, AgentLegRefused> {
        self.attach_agent(&hello.0)
            .map(|(session, inbox)| PairedAgentLeg { session, inbox })
            .map_err(AgentLegRefused)
    }

    /// Fait vivre une jambe appariée par [`Relay::pair_agent_leg`] jusqu'à sa fin.
    pub async fn serve_paired_agent_leg<S>(
        &self,
        ws: WebSocketStream<S>,
        leg: PairedAgentLeg,
        peer: IpAddr,
    ) where
        S: AsyncRead + AsyncWrite + Unpin + Send,
    {
        let PairedAgentLeg { session, inbox } = leg;
        self.run_paired_agent_leg(Box::pin(adapt(ws)), peer, session, inbox)
            .await;
    }
}
