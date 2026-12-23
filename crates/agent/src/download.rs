//! Téléchargement HTTPS épinglé (lot 5 ; CDC §4.3 mécanisme 8 ; S3).
//!
//! L'agent télécharge les paquets du dépôt sur l'écouteur agents du serveur, avec **le même
//! certificat épinglé** que le canal de contrôle ([`PinnedConnector`]) : aucune autorité de
//! certification n'est consultée, un proxy qui réémet des certificats fait échouer le
//! téléchargement. Une seule requête `GET` par appel, en HTTP/1.1, sans suivre de redirection.
//!
//! [`Downloader::open`] demande les octets à partir d'un décalage (`Range: bytes=N-`) : c'est ce qui
//! permet de **reprendre** un téléchargement interrompu. Le serveur peut ignorer la plage (réponse
//! `200`, l'appelant repart de zéro) ou l'honorer (`206`, l'appelant complète son fichier). Ce module
//! ne vérifie ni la taille ni l'empreinte : c'est l'appelant qui les connaît (plateforme), et qui
//! n'exécute rien avant de les avoir vérifiées.
//!
//! L'URL n'est jamais journalisée : elle peut porter un jeton d'accès dans sa requête (S11).

use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Empty};
use hyper::body::Incoming;
use hyper::client::conn::http1;
use hyper::header::{CONTENT_RANGE, HOST, RANGE, USER_AGENT};
use hyper::{Request, StatusCode, Uri};
use hyper_util::rt::TokioIo;
use tokio_util::sync::CancellationToken;

use crate::handshake::ConnectError;
use crate::tls::PinnedConnector;

/// Délai par défaut sans aucun octet reçu, au-delà duquel le téléchargement est déclaré bloqué.
pub const DEFAULT_READ_TIMEOUT: Duration = Duration::from_secs(60);

/// Échec d'un téléchargement. Le message ne contient jamais l'URL.
#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("URL de téléchargement invalide : {0}")]
    InvalidUrl(&'static str),
    #[error("connexion au serveur impossible : {0}")]
    Connect(#[from] ConnectError),
    #[error("échange HTTP interrompu : {0}")]
    Http(String),
    #[error("le serveur a répondu {0}")]
    Status(u16),
    #[error("réponse partielle incohérente : {0}")]
    BadRange(String),
    #[error("délai dépassé : {0}")]
    Timeout(&'static str),
}

/// Téléchargements épinglés vers le serveur.
#[derive(Debug, Clone)]
pub struct Downloader {
    connector: PinnedConnector,
    server_url: String,
    read_timeout: Duration,
}

/// Réponse en cours de lecture.
pub struct Download {
    start: u64,
    body: Incoming,
    read_timeout: Duration,
}

impl std::fmt::Debug for Download {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Download")
            .field("start", &self.start)
            .finish_non_exhaustive()
    }
}

impl Downloader {
    /// `server_url` : adresse du canal de contrôle (`wss://…`), contre laquelle se résout une URL de
    /// paquet relative (`/packages/…`).
    pub fn new(connector: PinnedConnector, server_url: impl Into<String>) -> Self {
        Self {
            connector,
            server_url: server_url.into(),
            read_timeout: DEFAULT_READ_TIMEOUT,
        }
    }

    /// Change le délai sans octet reçu (tests).
    pub fn with_read_timeout(mut self, read_timeout: Duration) -> Self {
        self.read_timeout = read_timeout;
        self
    }

    /// Demande `url` à partir de l'octet `offset` (`0` : tout le fichier). La réponse dit d'où
    /// partent les octets rendus ([`Download::start`]) : `offset` si le serveur a honoré la plage,
    /// `0` s'il renvoie tout le fichier.
    pub async fn open(&self, url: &str, offset: u64) -> Result<Download, DownloadError> {
        let url = resolve_url(url, &self.server_url)?;
        let uri: Uri = url
            .parse()
            .map_err(|_| DownloadError::InvalidUrl("URL illisible"))?;
        let host = uri.host().ok_or(DownloadError::InvalidUrl("hôte absent"))?;
        let port = uri.port_u16().unwrap_or(443);
        let authority = uri
            .authority()
            .ok_or(DownloadError::InvalidUrl("hôte absent"))?
            .as_str()
            .to_owned();
        let target = uri
            .path_and_query()
            .map_or("/", |path| path.as_str())
            .to_owned();

        let (tls, _seen) = self.connector.connect_tls(host, port).await?;
        let (mut sender, connection) = tokio::time::timeout(
            self.connector.timeout(),
            http1::handshake::<_, Empty<Bytes>>(TokioIo::new(tls)),
        )
        .await
        .map_err(|_| DownloadError::Timeout("ouverture HTTP"))?
        .map_err(|error| DownloadError::Http(error.to_string()))?;
        tokio::spawn(async move {
            if let Err(error) = connection.await {
                tracing::debug!(%error, "connexion de téléchargement close sur erreur");
            }
        });

        let mut request = Request::get(target)
            .header(HOST, authority)
            .header(USER_AGENT, concat!("rmm-agent/", env!("CARGO_PKG_VERSION")));
        if offset > 0 {
            request = request.header(RANGE, format!("bytes={offset}-"));
        }
        let request = request
            .body(Empty::new())
            .map_err(|error| DownloadError::Http(error.to_string()))?;
        let response = tokio::time::timeout(self.read_timeout, sender.send_request(request))
            .await
            .map_err(|_| DownloadError::Timeout("réponse du serveur"))?
            .map_err(|error| DownloadError::Http(error.to_string()))?;

        let start = match response.status() {
            StatusCode::OK => 0,
            StatusCode::PARTIAL_CONTENT => {
                let header = response
                    .headers()
                    .get(CONTENT_RANGE)
                    .and_then(|value| value.to_str().ok())
                    .ok_or_else(|| DownloadError::BadRange("Content-Range absent".into()))?;
                let start = content_range_start(header)?;
                if start != offset {
                    return Err(DownloadError::BadRange(format!(
                        "début {start} au lieu de {offset}"
                    )));
                }
                start
            }
            status => return Err(DownloadError::Status(status.as_u16())),
        };
        Ok(Download {
            start,
            body: response.into_body(),
            read_timeout: self.read_timeout,
        })
    }
}

impl Download {
    /// Position, dans le fichier, du premier octet rendu par [`Download::chunk`].
    pub fn start(&self) -> u64 {
        self.start
    }

    /// Morceau suivant ; `None` à la fin normale du corps. Une coupure avant la fin annoncée est une
    /// erreur ([`DownloadError::Http`]) : l'appelant reprend alors à partir de ce qu'il a reçu.
    pub async fn chunk(&mut self) -> Result<Option<Bytes>, DownloadError> {
        loop {
            let frame = tokio::time::timeout(self.read_timeout, self.body.frame())
                .await
                .map_err(|_| DownloadError::Timeout("aucun octet reçu"))?;
            match frame {
                None => return Ok(None),
                Some(Err(error)) => return Err(DownloadError::Http(error.to_string())),
                Some(Ok(frame)) => {
                    if let Ok(data) = frame.into_data()
                        && !data.is_empty()
                    {
                        return Ok(Some(data));
                    }
                }
            }
        }
    }
}

/// Résout l'URL d'un paquet : une URL `https://` est prise telle quelle (le certificat reste
/// épinglé : seul notre serveur peut répondre) ; un chemin seul (`/packages/…`) l'est contre
/// l'adresse du canal de contrôle (même hôte, même port).
pub fn resolve_url(url: &str, server_url: &str) -> Result<String, DownloadError> {
    if url
        .get(..8)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
    {
        return Ok(url.to_owned());
    }
    if !url.starts_with('/') || url.starts_with("//") {
        return Err(DownloadError::InvalidUrl(
            "https:// ou chemin absolu attendu",
        ));
    }
    let rest = server_url
        .get(..6)
        .filter(|scheme| scheme.eq_ignore_ascii_case("wss://"))
        .and_then(|_| server_url.get(6..))
        .ok_or(DownloadError::InvalidUrl("adresse du serveur sans wss://"))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() {
        return Err(DownloadError::InvalidUrl("adresse du serveur sans hôte"));
    }
    Ok(format!("https://{authority}{url}"))
}

/// Premier octet d'un en-tête `Content-Range: bytes <début>-<fin>/<total|*>`.
pub fn content_range_start(header: &str) -> Result<u64, DownloadError> {
    let bad = || DownloadError::BadRange("Content-Range illisible".into());
    let range = header.trim().strip_prefix("bytes ").ok_or_else(bad)?;
    let (span, _total) = range.split_once('/').ok_or_else(bad)?;
    let (start, end) = span.split_once('-').ok_or_else(bad)?;
    let start: u64 = start.trim().parse().map_err(|_| bad())?;
    let end: u64 = end.trim().parse().map_err(|_| bad())?;
    if end < start {
        return Err(bad());
    }
    Ok(start)
}

/// Attend `future` ou l'annulation (`None`) : un serveur muet ne retient pas l'arrêt jusqu'au délai de
/// lecture.
pub async fn unless_cancelled<T>(
    cancel: &CancellationToken,
    future: impl Future<Output = T>,
) -> Option<T> {
    tokio::select! {
        () = cancel.cancelled() => None,
        output = future => Some(output),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_url_relative_se_resout_contre_le_canal_de_controle() {
        assert_eq!(
            resolve_url("/packages/p1?jeton=x", "wss://agents.exemple.fr:8443/agent").ok(),
            Some("https://agents.exemple.fr:8443/packages/p1?jeton=x".to_owned())
        );
        assert_eq!(
            resolve_url("https://depot.exemple.fr/p/1", "wss://agents/agent").ok(),
            Some("https://depot.exemple.fr/p/1".to_owned())
        );
        for refused in ["http://agents/p", "p/1", "//autre/p", "ftp://x/p"] {
            assert!(
                resolve_url(refused, "wss://agents/agent").is_err(),
                "{refused}"
            );
        }
        assert!(resolve_url("/p", "ws://agents/agent").is_err());
        assert!(resolve_url("/p", "wss:///agent").is_err());
    }

    #[test]
    fn le_debut_de_plage_est_lu_et_les_plages_mal_formees_refusees() {
        assert_eq!(content_range_start("bytes 100-999/1000").ok(), Some(100));
        assert_eq!(content_range_start("bytes 0-0/*").ok(), Some(0));
        for bad in [
            "bytes 9-1/10",
            "octets 1-2/3",
            "bytes x-2/3",
            "bytes 1-2",
            "bytes */10",
        ] {
            assert!(content_range_start(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn le_message_d_erreur_ne_contient_pas_l_url() {
        let error = resolve_url("p?jeton=secret", "wss://agents/agent").expect_err("refus");
        assert!(!error.to_string().contains("secret"));
    }
}
