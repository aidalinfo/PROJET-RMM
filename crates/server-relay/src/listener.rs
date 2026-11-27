//! Écouteur de la jambe agent : plan **agent**, ouvert à toute IP (§7.6), TLS 1.3 avec le **même
//! certificat** que l'écouteur agents de la passerelle (l'agent l'épingle, S3), WebSocket sur
//! [`AGENT_LEG_PATH`] seulement.
//!
//! Une connexion n'est rien tant qu'elle n'a pas présenté un jeton de jambe valable : le nombre de
//! connexions simultanées est borné, et chaque étape (TLS, WebSocket, `RelayHello`) a son délai.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_util::sync::CancellationToken;

use crate::{AGENT_LEG_PATH, Relay};

/// Délai de TLS et de l'ouverture WebSocket réunis.
const ESTABLISH_TIMEOUT: Duration = Duration::from_secs(15);
/// Pause après une erreur d'acceptation, pour ne pas boucler à vide.
const ACCEPT_ERROR_PAUSE: Duration = Duration::from_millis(100);
/// Délai accordé aux jambes pour se fermer proprement à l'arrêt.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);
/// Connexions en cours d'établissement ou d'appariement, en plus d'une par session ouverte.
const SPARE_CONNECTIONS: usize = 64;

/// Certificat de l'écouteur illisible ou incohérent.
#[derive(Debug, thiserror::Error)]
pub enum TlsError {
    #[error("{path} : {reason}")]
    File { path: String, reason: String },
    #[error("configuration TLS : {0}")]
    Tls(#[from] rustls::Error),
}

/// Configuration TLS de l'écouteur de la jambe agent, à partir des mêmes fichiers PEM que
/// l'écouteur agents (chaîne, la feuille en premier ; clé privée). TLS 1.3 seul, fournisseur
/// `ring`.
pub fn tls_from_pem_files(certificate: &Path, key: &Path) -> Result<TlsAcceptor, TlsError> {
    let file_error = |path: &Path, reason: String| TlsError::File {
        path: path.display().to_string(),
        reason,
    };
    let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(certificate)
        .map_err(|error| file_error(certificate, error.to_string()))?
        .collect::<Result<_, _>>()
        .map_err(|error| file_error(certificate, error.to_string()))?;
    if chain.is_empty() {
        return Err(file_error(certificate, "aucun certificat".into()));
    }
    let key =
        PrivateKeyDer::from_pem_file(key).map_err(|error| file_error(key, error.to_string()))?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(chain, key)?;
    Ok(TlsAcceptor::from(Arc::new(config)))
}

/// Empreinte SHA-256 de la feuille d'un fichier de certificat PEM, pour vérifier que l'écouteur de
/// la jambe agent présente bien le certificat épinglé par les agents.
pub fn leaf_fingerprint(certificate: &Path) -> Result<[u8; 32], TlsError> {
    let leaf = CertificateDer::pem_file_iter(certificate)
        .map_err(|error| TlsError::File {
            path: certificate.display().to_string(),
            reason: error.to_string(),
        })?
        .next()
        .ok_or_else(|| TlsError::File {
            path: certificate.display().to_string(),
            reason: "aucun certificat".into(),
        })?
        .map_err(|error| TlsError::File {
            path: certificate.display().to_string(),
            reason: error.to_string(),
        })?;
    Ok(rmm_protocol::handshake::certificate_fingerprint(
        leaf.as_ref(),
    ))
}

impl Relay {
    /// Accepte les jambes agent jusqu'à l'annulation de `shutdown`, puis ferme les sessions.
    pub async fn serve_agent_listener(
        &self,
        listener: TcpListener,
        tls: TlsAcceptor,
        shutdown: CancellationToken,
    ) {
        match listener.local_addr() {
            Ok(addr) => {
                tracing::info!(%addr, path = AGENT_LEG_PATH, "écouteur de la jambe agent ouvert")
            }
            Err(error) => {
                tracing::warn!(%error, "adresse de l'écouteur de la jambe agent inconnue")
            }
        }
        let slots = Arc::new(Semaphore::new(
            self.config().max_sessions + SPARE_CONNECTIONS,
        ));
        let mut tasks = JoinSet::new();
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                Some(joined) = tasks.join_next(), if !tasks.is_empty() => {
                    if let Err(error) = joined
                        && error.is_panic()
                    {
                        tracing::error!(%error, "jambe agent en panique");
                    }
                }
                accepted = listener.accept() => match accepted {
                    Ok((tcp, peer)) => {
                        let Ok(permit) = Arc::clone(&slots).try_acquire_owned() else {
                            tracing::warn!(%peer, "trop de connexions sur l'écouteur de la jambe agent");
                            continue;
                        };
                        let relay = self.clone();
                        let tls = tls.clone();
                        let shutdown = shutdown.clone();
                        tasks.spawn(async move {
                            tokio::select! {
                                () = shutdown.cancelled() => {}
                                () = relay.agent_connection(tcp, peer, tls) => {}
                            }
                            drop(permit);
                        });
                    }
                    Err(error) => {
                        tracing::warn!(%error, "connexion de jambe agent non acceptée");
                        tokio::time::sleep(ACCEPT_ERROR_PAUSE).await;
                    }
                },
            }
        }
        drop(listener);
        self.close_all("arrêt du serveur");
        let drained = tokio::time::timeout(SHUTDOWN_GRACE, async {
            while tasks.join_next().await.is_some() {}
        })
        .await;
        if drained.is_err() {
            tasks.abort_all();
        }
    }

    async fn agent_connection(&self, tcp: TcpStream, peer: SocketAddr, tls: TlsAcceptor) {
        let peer = peer.ip().to_canonical();
        if let Err(error) = tcp.set_nodelay(true) {
            tracing::debug!(%peer, %error, "TCP_NODELAY non appliqué");
        }
        let established = tokio::time::timeout(ESTABLISH_TIMEOUT, async {
            let tls = tls.accept(tcp).await.map_err(|error| error.to_string())?;
            // Signature imposée par tungstenite (`Callback`).
            #[allow(clippy::result_large_err)]
            let check_path = |request: &Request, response: Response| {
                if request.uri().path() == AGENT_LEG_PATH {
                    Ok(response)
                } else {
                    let mut refusal = ErrorResponse::new(None);
                    *refusal.status_mut() = StatusCode::NOT_FOUND;
                    Err(refusal)
                }
            };
            tokio_tungstenite::accept_hdr_async_with_config(
                tls,
                check_path,
                Some(websocket_config()),
            )
            .await
            .map_err(|error| error.to_string())
        })
        .await;
        match established {
            Ok(Ok(ws)) => self.serve_agent_leg(ws, peer).await,
            Ok(Err(error)) => tracing::debug!(%peer, %error, "jambe agent non établie"),
            Err(_) => tracing::debug!(%peer, "délai d'établissement de la jambe agent dépassé"),
        }
    }
}

/// Limites WebSocket alignées sur le protocole : un message démesuré est refusé à la réception.
pub(crate) fn websocket_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(rmm_protocol::MAX_WEBSOCKET_MESSAGE_BYTES))
        .max_frame_size(Some(rmm_protocol::MAX_WEBSOCKET_MESSAGE_BYTES))
}
