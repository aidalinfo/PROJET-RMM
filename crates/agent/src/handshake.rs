//! Poignée de main applicative, côté agent (CDC annexe C.2 ; [`rmm_protocol::handshake`]).
//!
//! 1. `AgentHello` : empreinte du certificat **vu** et nonce de l'agent ;
//! 2. `ServerChallenge` : contrôlé par [`check_server_challenge`] contre l'épingle ;
//! 3. `AgentAuth` : clé publique, signature de la transcription, jeton au premier démarrage ;
//! 4. `ServerAuth` : la signature du serveur est vérifiée contre la clé enregistrée à l'enrôlement
//!    (ou, au premier contact, contre la clé présentée, qui est alors enregistrée).

use std::time::Duration;

use ed25519_dalek::SigningKey;
use futures_util::{SinkExt, StreamExt};
use rmm_protocol::PROTOCOL_VERSION;
use rmm_protocol::codec::{self, CodecError};
use rmm_protocol::handshake::{
    AgentAuth, AgentHello, AgentInfo, HandshakeError, NONCE_LEN, RejectReason, ServerAuth,
    ServerChallenge, Transcript, check_server_challenge,
};
use rmm_protocol::ids::AgentId;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio_tungstenite::tungstenite::{self, Message};

use crate::config::ConfigError;
use crate::keystore::KeyStoreError;
use crate::tls::WsStream;

/// Échec d'une tentative de connexion. Aucune variante ne porte de secret.
#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    #[error("URL du serveur invalide : {0}")]
    InvalidUrl(String),
    #[error("connexion TCP impossible : {0}")]
    Tcp(std::io::Error),
    /// Certificat différent de l'épingle, TLS < 1.3, ou poignée de main TLS interrompue.
    #[error("poignée de main TLS refusée : {0}")]
    Tls(std::io::Error),
    #[error("le serveur n'a présenté aucun certificat")]
    NoPeerCertificate,
    #[error("WebSocket : {0}")]
    WebSocket(Box<tungstenite::Error>),
    #[error("délai dépassé : {0}")]
    Timeout(&'static str),
    #[error("trame de poignée de main illisible : {0}")]
    Codec(#[from] CodecError),
    #[error("poignée de main refusée par l'agent : {0}")]
    Handshake(#[from] HandshakeError),
    /// Le serveur présente une clé d'identité différente de celle enregistrée à l'enrôlement.
    #[error("clé d'identité du serveur différente de celle enregistrée à l'enrôlement")]
    ServerKeyMismatch,
    #[error("le serveur attribue à l'agent une identité qui n'est pas la sienne")]
    AgentIdMismatch,
    #[error("connexion refusée par le serveur : {0:?}")]
    Rejected(RejectReason),
    #[error("connexion fermée pendant la poignée de main")]
    Closed,
    #[error("trame inattendue pendant la poignée de main")]
    UnexpectedFrame,
    #[error("aléa du système indisponible : {0}")]
    Random(String),
    #[error(transparent)]
    KeyStore(#[from] KeyStoreError),
    #[error(transparent)]
    Config(#[from] ConfigError),
}

/// Ce que l'agent apporte à la poignée de main.
pub struct HandshakeParams<'a> {
    /// Empreinte du certificat présenté pendant la poignée de main TLS.
    pub seen_certificate: [u8; 32],
    /// Empreinte épinglée par l'installeur.
    pub pinned_certificate: [u8; 32],
    pub agent_key: &'a SigningKey,
    /// Clé du serveur enregistrée à l'enrôlement, absente avant le premier enrôlement réussi.
    pub known_server_key: Option<[u8; 32]>,
    pub enrollment_token: Option<&'a str>,
    pub info: AgentInfo,
    pub timeout: Duration,
}

/// Résultat d'une poignée de main acceptée et vérifiée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Accepted {
    pub agent_id: AgentId,
    pub server_public_key: [u8; 32],
    pub heartbeat: Duration,
}

/// Joue la poignée de main sur un WebSocket ouvert.
pub async fn perform(
    ws: &mut WsStream,
    params: HandshakeParams<'_>,
) -> Result<Accepted, ConnectError> {
    tokio::time::timeout(params.timeout, exchange(ws, &params))
        .await
        .map_err(|_| ConnectError::Timeout("poignée de main applicative"))?
}

async fn exchange(
    ws: &mut WsStream,
    params: &HandshakeParams<'_>,
) -> Result<Accepted, ConnectError> {
    let mut agent_nonce = [0u8; NONCE_LEN];
    getrandom::fill(&mut agent_nonce).map_err(|error| ConnectError::Random(error.to_string()))?;
    send(
        ws,
        &AgentHello {
            protocol_version: PROTOCOL_VERSION,
            server_certificate_sha256: params.seen_certificate,
            agent_nonce,
        },
    )
    .await?;

    let challenge: ServerChallenge = receive(ws).await?;
    check_server_challenge(
        &challenge,
        &params.seen_certificate,
        Some(&params.pinned_certificate),
    )?;

    let agent_public_key = params.agent_key.verifying_key().to_bytes();
    let transcript = Transcript::new(
        PROTOCOL_VERSION,
        &params.seen_certificate,
        &agent_nonce,
        &challenge.server_nonce,
        &agent_public_key,
    );
    send(
        ws,
        &AgentAuth {
            agent_public_key,
            signature: transcript.sign_as_agent(params.agent_key),
            info: params.info.clone(),
            enrollment_token: params.enrollment_token.map(str::to_owned),
        },
    )
    .await?;

    match receive::<ServerAuth>(ws).await? {
        ServerAuth::Rejected { reason } => Err(ConnectError::Rejected(reason)),
        ServerAuth::Accepted {
            agent_id,
            server_public_key,
            signature,
            heartbeat_secs,
        } => {
            if let Some(known) = params.known_server_key
                && known != server_public_key
            {
                return Err(ConnectError::ServerKeyMismatch);
            }
            transcript.verify_server(&server_public_key, &signature)?;
            if agent_id != AgentId::from_public_key(&agent_public_key) {
                return Err(ConnectError::AgentIdMismatch);
            }
            Ok(Accepted {
                agent_id,
                server_public_key,
                heartbeat: Duration::from_secs(u64::from(heartbeat_secs.max(1))),
            })
        }
    }
}

async fn send<T: Serialize>(ws: &mut WsStream, message: &T) -> Result<(), ConnectError> {
    let text = codec::encode(message)?;
    ws.send(Message::text(text))
        .await
        .map_err(|error| ConnectError::WebSocket(Box::new(error)))
}

async fn receive<T: DeserializeOwned>(ws: &mut WsStream) -> Result<T, ConnectError> {
    loop {
        match ws.next().await {
            None => return Err(ConnectError::Closed),
            Some(Err(error)) => return Err(ConnectError::WebSocket(Box::new(error))),
            Some(Ok(Message::Text(text))) => return Ok(codec::decode(text.as_str())?),
            Some(Ok(Message::Close(_))) => return Err(ConnectError::Closed),
            Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_))) => {}
            Some(Ok(Message::Binary(_))) => return Err(ConnectError::UnexpectedFrame),
        }
    }
}
