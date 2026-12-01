//! Poignée de main applicative, côté serveur (CDC annexe C.2 ; [`rmm_protocol::handshake`]).
//!
//! 1. `AgentHello` : version et empreinte du certificat **vu** par l'agent ;
//! 2. `ServerChallenge` : empreinte de **notre** certificat et nonce frais du serveur ;
//! 3. `AgentAuth` : la signature de l'agent est vérifiée sur la transcription construite avec notre
//!    empreinte (un intermédiaire TLS la fait échouer) ; puis l'agent est reconnu par
//!    `lookup_agent`, ou enrôlé par son jeton ;
//! 4. `ServerAuth` : signature du serveur, ou refus. Le refus part d'ici ; l'acceptation est
//!    préparée ici mais envoyée par la session une fois inscrite au registre
//!    ([`Admitted::accepted`]) : un agent qui se sait accepté est déjà joignable par les ordres.
//!
//! Les refus ne disent que le motif grossier du protocole ([`RejectReason`]) ; le détail va au
//! journal du serveur, avec l'IP source. `AgentAuth` porte le jeton d'enrôlement : il n'est jamais
//! journalisé.

use std::net::IpAddr;

use futures_util::{SinkExt, StreamExt};
use rmm_protocol::PROTOCOL_VERSION;
use rmm_protocol::codec::{self, CodecError};
use rmm_protocol::handshake::{
    AgentAuth, AgentHello, AgentInfo, NONCE_LEN, RejectReason, ServerAuth, ServerChallenge,
    Transcript,
};
use rmm_protocol::ids::AgentId;
use rmm_server_core::repo::enrollment::{AgentLookup, AgentSession};
use rmm_server_core::{AuditEvent, Database, Outcome};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{self, Message};

use crate::identity::ServerIdentity;

/// Agent admis : identité vérifiée, machine et portée de son organisation.
pub(crate) struct Admitted {
    pub(crate) agent_id: AgentId,
    pub(crate) session: AgentSession,
    pub(crate) info: AgentInfo,
    /// `ServerAuth::Accepted` encodé, que la session envoie **après** son inscription au registre.
    /// Envoyé avant, il laissait une fenêtre où l'agent se croyait connecté alors que la
    /// passerelle le disait hors ligne (`machine_offline`) et ne pouvait lui remettre aucun ordre.
    pub(crate) accepted: String,
}

/// Échec d'une poignée de main.
#[derive(Debug, thiserror::Error)]
pub(crate) enum HandshakeFailure {
    #[error("agent refusé : {0:?}")]
    Rejected(RejectReason),
    #[error("connexion fermée pendant la poignée de main")]
    Closed,
    #[error("WebSocket : {0}")]
    WebSocket(Box<tungstenite::Error>),
    #[error("trame de poignée de main illisible : {0}")]
    Codec(#[from] CodecError),
    #[error("trame inattendue pendant la poignée de main")]
    UnexpectedFrame,
    #[error("aléa du système indisponible")]
    Random,
    #[error("base de données : {0}")]
    Database(rmm_server_core::Error),
}

/// Ce dont la poignée de main a besoin.
pub(crate) struct HandshakeContext<'a> {
    pub(crate) identity: &'a ServerIdentity,
    pub(crate) db: &'a Database,
    pub(crate) peer: IpAddr,
    pub(crate) heartbeat_secs: u32,
}

/// Joue la poignée de main sur un WebSocket ouvert. Un refus est envoyé à l'agent avant de rendre
/// [`HandshakeFailure::Rejected`] ; l'acceptation est rendue, pas envoyée ([`Admitted::accepted`]).
pub(crate) async fn perform<S>(
    ws: &mut WebSocketStream<S>,
    ctx: &HandshakeContext<'_>,
) -> Result<Admitted, HandshakeFailure>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let hello: AgentHello = match receive(ws).await {
        Err(HandshakeFailure::Codec(CodecError::UnsupportedVersion(version))) => {
            tracing::warn!(peer = %ctx.peer, version, "version de protocole non prise en charge");
            return reject(ws, RejectReason::UnsupportedVersion).await;
        }
        other => other?,
    };
    if hello.protocol_version != PROTOCOL_VERSION {
        tracing::warn!(
            peer = %ctx.peer,
            version = hello.protocol_version,
            "version de protocole non prise en charge"
        );
        return reject(ws, RejectReason::UnsupportedVersion).await;
    }
    let certificate = ctx.identity.certificate_sha256();
    let mut server_nonce = [0u8; NONCE_LEN];
    getrandom::fill(&mut server_nonce).map_err(|_| HandshakeFailure::Random)?;
    send(
        ws,
        &ServerChallenge {
            protocol_version: PROTOCOL_VERSION,
            server_certificate_sha256: certificate,
            server_nonce,
        },
    )
    .await?;

    let auth: AgentAuth = match receive(ws).await {
        // Annonce illisible : le plus souvent un agent plus récent que le serveur (famille de
        // système ou architecture inconnue). Un refus explicite, plutôt qu'une coupure muette que
        // l'agent prendrait pour une panne réseau et retenterait sans fin.
        Err(HandshakeFailure::Codec(CodecError::Json(error))) => {
            tracing::warn!(peer = %ctx.peer, %error, "annonce de l'agent illisible");
            return reject(ws, RejectReason::UnsupportedVersion).await;
        }
        other => other?,
    };
    if hello.server_certificate_sha256 != certificate {
        tracing::warn!(
            peer = %ctx.peer,
            "l'agent ne voit pas notre certificat : interception TLS probable"
        );
        return reject(ws, RejectReason::CertificateMismatch).await;
    }
    let transcript = Transcript::new(
        PROTOCOL_VERSION,
        &certificate,
        &hello.agent_nonce,
        &server_nonce,
        &auth.agent_public_key,
    );
    let Ok(agent_id) = transcript.verify_agent(&auth.agent_public_key, &auth.signature) else {
        tracing::warn!(peer = %ctx.peer, "signature d'agent invalide");
        return reject(ws, RejectReason::InvalidSignature).await;
    };
    let AgentAuth {
        agent_public_key,
        info,
        enrollment_token,
        ..
    } = auth;
    let admission = admit(
        ctx,
        agent_id,
        &agent_public_key,
        &info,
        enrollment_token.as_deref(),
    )
    .await?;
    let session = match admission {
        Ok(session) => session,
        Err(reason) => return reject(ws, reason).await,
    };
    let accepted = codec::encode(&ServerAuth::Accepted {
        agent_id,
        server_public_key: ctx.identity.server_public_key(),
        signature: transcript.sign_as_server(ctx.identity.signing_key()),
        heartbeat_secs: ctx.heartbeat_secs,
    })?;
    Ok(Admitted {
        agent_id,
        session,
        info,
        accepted,
    })
}

/// Reconnaît l'agent, ou l'enrôle par son jeton. Un agent connu n'utilise jamais le jeton qu'il
/// présenterait encore.
async fn admit(
    ctx: &HandshakeContext<'_>,
    agent_id: AgentId,
    public_key: &[u8; 32],
    info: &AgentInfo,
    token: Option<&str>,
) -> Result<Result<AgentSession, RejectReason>, HandshakeFailure> {
    let lookup = ctx
        .db
        .lookup_agent(agent_id)
        .await
        .map_err(HandshakeFailure::Database)?;
    match lookup {
        AgentLookup::Active(session) => Ok(Ok(session)),
        AgentLookup::Disabled(session) => {
            tracing::warn!(
                %agent_id,
                machine = %session.machine.id,
                peer = %ctx.peer,
                "machine désactivée : agent refusé"
            );
            let scope = session.scope.clone().with_source_ip(ctx.peer);
            let event = AuditEvent::new("agent.connect")
                .target("machine", session.machine.id)
                .outcome(Outcome::Denied)
                .details(json!({ "reason": "disabled", "hostname": info.hostname }));
            if let Err(error) = ctx.db.record_audit(&scope, event).await {
                tracing::warn!(%agent_id, %error, "audit du refus impossible");
            }
            Ok(Err(RejectReason::AgentDisabled))
        }
        AgentLookup::Unknown => {
            let Some(token) = token else {
                tracing::warn!(%agent_id, peer = %ctx.peer, "agent inconnu sans jeton d'enrôlement");
                return Ok(Err(RejectReason::EnrollmentRefused));
            };
            match ctx
                .db
                .enroll_agent_from(token, public_key, info, Some(ctx.peer))
                .await
            {
                Ok(session) => {
                    tracing::info!(
                        %agent_id,
                        machine = %session.machine.id,
                        org = %session.scope.org_id(),
                        peer = %ctx.peer,
                        hostname = %info.hostname,
                        "agent enrôlé"
                    );
                    Ok(Ok(session))
                }
                Err(error) if is_refusal(&error) => {
                    tracing::warn!(%agent_id, peer = %ctx.peer, %error, "enrôlement refusé");
                    Ok(Err(RejectReason::EnrollmentRefused))
                }
                Err(error) => Err(HandshakeFailure::Database(error)),
            }
        }
    }
}

/// Refus d'enrôlement : jeton refusé, agent enrôlé entre-temps, ou description refusée par la base.
fn is_refusal(error: &rmm_server_core::Error) -> bool {
    matches!(
        error,
        rmm_server_core::Error::EnrollmentRefused
            | rmm_server_core::Error::Conflict(_)
            | rmm_server_core::Error::Invalid(_)
    )
}

async fn reject<S, T>(
    ws: &mut WebSocketStream<S>,
    reason: RejectReason,
) -> Result<T, HandshakeFailure>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    send(ws, &ServerAuth::Rejected { reason }).await?;
    Err(HandshakeFailure::Rejected(reason))
}

async fn send<S, T>(ws: &mut WebSocketStream<S>, message: &T) -> Result<(), HandshakeFailure>
where
    S: AsyncRead + AsyncWrite + Unpin,
    T: Serialize,
{
    let text = codec::encode(message)?;
    ws.send(Message::text(text))
        .await
        .map_err(|error| HandshakeFailure::WebSocket(Box::new(error)))
}

async fn receive<S, T>(ws: &mut WebSocketStream<S>) -> Result<T, HandshakeFailure>
where
    S: AsyncRead + AsyncWrite + Unpin,
    T: DeserializeOwned,
{
    loop {
        match ws.next().await {
            None | Some(Ok(Message::Close(_))) => return Err(HandshakeFailure::Closed),
            Some(Err(error)) => return Err(HandshakeFailure::WebSocket(Box::new(error))),
            Some(Ok(Message::Text(text))) => return Ok(codec::decode(text.as_str())?),
            Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_))) => {}
            Some(Ok(Message::Binary(_))) => return Err(HandshakeFailure::UnexpectedFrame),
        }
    }
}
