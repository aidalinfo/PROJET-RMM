//! Connexion TLS 1.3 épinglée (S3) et WebSocket par-dessus.
//!
//! Le vérificateur n'accepte que le certificat dont l'empreinte SHA-256 du DER de la feuille est celle
//! épinglée par l'installeur. Il ne consulte aucune autorité de certification : un proxy d'entreprise
//! qui réémet des certificats, même signés par une autorité installée sur le poste, fait échouer la
//! connexion. La signature TLS de la poignée de main reste vérifiée par rustls avec la clé du
//! certificat épinglé : présenter le certificat sans détenir sa clé ne suffit pas.

use std::sync::Arc;
use std::time::Duration;

use rmm_protocol::handshake::certificate_fingerprint;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, SignatureScheme};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::handshake::ConnectError;

/// Flux WebSocket de l'agent, sur TLS.
pub type WsStream = WebSocketStream<TlsStream<TcpStream>>;

/// Vérificateur de certificat par épinglage de l'empreinte SHA-256.
#[derive(Debug)]
pub struct PinnedCertVerifier {
    pin: [u8; 32],
    algorithms: WebPkiSupportedAlgorithms,
}

impl PinnedCertVerifier {
    pub fn new(pin: [u8; 32], provider: &CryptoProvider) -> Self {
        Self {
            pin,
            algorithms: provider.signature_verification_algorithms,
        }
    }
}

impl ServerCertVerifier for PinnedCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if certificate_fingerprint(end_entity.as_ref()) == self.pin {
            Ok(ServerCertVerified::assertion())
        } else {
            tracing::warn!(
                "certificat du serveur différent du certificat épinglé : connexion refusée \
                 (interception TLS probable)"
            );
            Err(rustls::Error::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General(
            "TLS 1.2 refusé : TLS 1.3 uniquement".into(),
        ))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

/// Configuration TLS du client : TLS 1.3 seul, fournisseur `ring`, certificat épinglé, pas de
/// certificat client (l'identité de l'agent est prouvée par la poignée de main applicative).
pub fn client_config(pin: [u8; 32]) -> Result<Arc<ClientConfig>, rustls::Error> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = Arc::new(PinnedCertVerifier::new(pin, &provider));
    let config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// Ouvre des WebSocket sortants vers le serveur avec le certificat épinglé. Sert au canal de
/// contrôle et, côté plateformes, aux jambes du relais.
#[derive(Clone)]
pub struct PinnedConnector {
    connector: TlsConnector,
    timeout: Duration,
}

impl std::fmt::Debug for PinnedConnector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PinnedConnector")
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl PinnedConnector {
    pub fn new(pin: [u8; 32], timeout: Duration) -> Result<Self, rustls::Error> {
        Ok(Self {
            connector: TlsConnector::from(client_config(pin)?),
            timeout,
        })
    }

    /// Se connecte à `url` (`wss://` seulement). Rend le flux et l'empreinte du certificat vu.
    pub async fn connect(&self, url: &str) -> Result<(WsStream, [u8; 32]), ConnectError> {
        let request = url
            .into_client_request()
            .map_err(|error| ConnectError::InvalidUrl(error.to_string()))?;
        let uri = request.uri();
        if uri.scheme_str() != Some("wss") {
            return Err(ConnectError::InvalidUrl("wss:// obligatoire".into()));
        }
        let host = uri
            .host()
            .ok_or_else(|| ConnectError::InvalidUrl("hôte absent".into()))?
            .to_owned();
        let port = uri.port_u16().unwrap_or(443);
        let (tls, seen) = self.connect_tls(&host, port).await?;

        let (ws, _response) = tokio::time::timeout(
            self.timeout,
            tokio_tungstenite::client_async_with_config(request, tls, Some(websocket_config())),
        )
        .await
        .map_err(|_| ConnectError::Timeout("ouverture WebSocket"))?
        .map_err(|error| ConnectError::WebSocket(Box::new(error)))?;
        Ok((ws, seen))
    }

    /// Ouvre une connexion TLS 1.3 épinglée vers `host:port` (crochets d'une IPv6 tolérés). Rend
    /// le flux et l'empreinte du certificat vu. Sert au WebSocket et aux téléchargements HTTPS.
    pub async fn connect_tls(
        &self,
        host: &str,
        port: u16,
    ) -> Result<(TlsStream<TcpStream>, [u8; 32]), ConnectError> {
        let host = host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_owned();
        let tcp = tokio::time::timeout(self.timeout, TcpStream::connect((host.as_str(), port)))
            .await
            .map_err(|_| ConnectError::Timeout("connexion TCP"))?
            .map_err(ConnectError::Tcp)?;
        tcp.set_nodelay(true).map_err(ConnectError::Tcp)?;

        let server_name = ServerName::try_from(host)
            .map_err(|error| ConnectError::InvalidUrl(error.to_string()))?;
        let tls = tokio::time::timeout(self.timeout, self.connector.connect(server_name, tcp))
            .await
            .map_err(|_| ConnectError::Timeout("poignée de main TLS"))?
            .map_err(ConnectError::Tls)?;
        let seen = tls
            .get_ref()
            .1
            .peer_certificates()
            .and_then(|chain| chain.first())
            .map(|certificate| certificate_fingerprint(certificate.as_ref()))
            .ok_or(ConnectError::NoPeerCertificate)?;
        Ok((tls, seen))
    }

    /// Délai d'établissement (TCP, TLS, WebSocket) de ce connecteur.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }
}

/// Limites WebSocket alignées sur le protocole : un message démesuré est refusé à la réception.
fn websocket_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(rmm_protocol::MAX_WEBSOCKET_MESSAGE_BYTES))
        .max_frame_size(Some(rmm_protocol::MAX_WEBSOCKET_MESSAGE_BYTES))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_verificateur_n_accepte_que_l_empreinte_epinglee() {
        let provider = rustls::crypto::ring::default_provider();
        let certificate = CertificateDer::from(b"certificat DER".to_vec());
        let pin = certificate_fingerprint(certificate.as_ref());
        let name = ServerName::try_from("localhost").expect("nom");

        let verifier = PinnedCertVerifier::new(pin, &provider);
        assert!(
            verifier
                .verify_server_cert(&certificate, &[], &name, &[], UnixTime::now())
                .is_ok()
        );

        let verifier = PinnedCertVerifier::new([0u8; 32], &provider);
        assert!(matches!(
            verifier.verify_server_cert(&certificate, &[], &name, &[], UnixTime::now()),
            Err(rustls::Error::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure
            ))
        ));
    }

    #[test]
    fn la_configuration_cliente_se_construit() {
        let config = client_config([1u8; 32]).expect("configuration");
        assert!(config.alpn_protocols.is_empty());
    }
}
