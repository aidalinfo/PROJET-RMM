//! Jambe agent : adaptation du WebSocket tungstenite de l'écouteur agents aux messages du relais.

use std::net::IpAddr;

use futures_util::{SinkExt, StreamExt, future};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{Error, Message};

use crate::Relay;
use crate::leg::{Incoming, Outgoing};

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

impl Relay {
    /// Fait vivre une jambe agent arrivée sur l'écouteur agents (chemin
    /// [`crate::AGENT_LEG_PATH`]), TLS et WebSocket déjà établis par la passerelle.
    pub async fn serve_agent_leg<S>(&self, ws: WebSocketStream<S>, peer: IpAddr)
    where
        S: AsyncRead + AsyncWrite + Unpin + Send,
    {
        let socket = ws
            .map(|message| message.map(incoming))
            .with(|message: Outgoing| future::ready(Ok::<Message, Error>(outgoing(message))));
        self.run_agent_leg(Box::pin(socket), peer).await;
    }
}
