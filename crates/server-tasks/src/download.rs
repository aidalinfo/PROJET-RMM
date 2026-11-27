//! Dépôt des binaires servi aux agents (plan agent, CDC §7.6 : « téléchargement des binaires »).
//!
//! `GET /packages/{déploiement}/{machine}/{jeton}` : le jeton est celui que le planificateur a mis
//! dans l'`Artifact.url` de l'ordre `InstallPackage`. Il est aléatoire (256 bits), stocké haché, lié
//! à **une** cible (ce déploiement × cette machine), valable tant que l'installation est en cours et
//! au plus jusqu'à son échéance. Pas d'accès anonyme au dépôt : sans jeton valable, `403`, sans dire
//! pourquoi (inconnu, expiré, autre machine, installation finie).
//!
//! Reprise : en-tête `Range` (un intervalle ; `206 Partial Content`). Débit : un limiteur global
//! partagé par tous les téléchargements ([`Throttle`], P5).
//!
//! L'écouteur est TLS 1.3 avec **le certificat de l'écouteur agents** (épinglé par les agents) :
//! [`serve_tls`]. Il ne sert que ce chemin.

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::header::{
    ACCEPT_RANGES, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG, RANGE,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use bytes::Bytes;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use rmm_protocol::ids::DeploymentId;
use rmm_server_core::repo::deployments::download_token_hash;
use rmm_server_core::store::{PackageStore, sha256_hex};
use rmm_server_core::{Database, MachineId};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;

use crate::Clock;
use crate::throttle::Throttle;

/// Préfixe du seul chemin servi.
pub const ARTIFACT_PATH_PREFIX: &str = "/packages";
/// Taille des morceaux lus et envoyés.
const CHUNK: usize = 64 * 1024;
/// Délai accordé à la poignée de main TLS.
const TLS_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
/// Délai de lecture des en-têtes d'une requête.
const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(30);
/// Connexions servies à la fois.
const MAX_CONNECTIONS: usize = 512;

/// Ce dont le point d'entrée a besoin.
pub struct ArtifactService {
    db: Database,
    store: PackageStore,
    throttle: Arc<Throttle>,
    clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for ArtifactService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArtifactService")
            .field("store", &self.store)
            .field("rate", &self.throttle.rate())
            .finish_non_exhaustive()
    }
}

impl ArtifactService {
    pub fn new(
        db: Database,
        store: PackageStore,
        throttle: Arc<Throttle>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            db,
            store,
            throttle,
            clock,
        }
    }
}

/// Routeur du dépôt des binaires : un seul chemin.
pub fn artifact_router(service: Arc<ArtifactService>) -> Router {
    Router::new()
        .route("/packages/{deployment}/{machine}/{token}", get(download))
        .with_state(service)
}

fn refused() -> Response {
    (StatusCode::FORBIDDEN, "téléchargement refusé").into_response()
}

/// Un jeton présenté : base64url sans remplissage, longueur bornée.
fn plausible_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 128
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

async fn download(
    State(service): State<Arc<ArtifactService>>,
    Path((deployment, machine, token)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let (Ok(deployment), Ok(machine)) = (
        deployment.parse::<DeploymentId>(),
        machine.parse::<MachineId>(),
    ) else {
        return refused();
    };
    if !plausible_token(&token) {
        return refused();
    }
    let hash = download_token_hash(&token);
    let grant = match service
        .db
        .artifact_grant(deployment, machine, &hash, service.clock.now())
        .await
    {
        Ok(grant) => grant,
        Err(rmm_server_core::Error::NotFound) => {
            tracing::warn!(%deployment, %machine, "jeton de téléchargement refusé");
            return refused();
        }
        Err(error) => {
            tracing::error!(%error, "dépôt des binaires : base indisponible");
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let path = service.store.path_of(&grant.sha256);
    let mut file = match tokio::fs::File::open(&path).await {
        Ok(file) => file,
        Err(error) => {
            tracing::error!(%error, sha256 = %sha256_hex(&grant.sha256), "fichier de paquet absent du dépôt");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    match file.metadata().await {
        Ok(meta) if meta.len() == grant.size => {}
        Ok(_) | Err(_) => {
            tracing::error!(sha256 = %sha256_hex(&grant.sha256), "fichier de paquet altéré (taille)");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    }
    let size = grant.size;
    let range = match parse_range(headers.get(RANGE), size) {
        Ok(range) => range,
        Err(Unsatisfiable) => {
            let mut response = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
            if let Ok(value) = HeaderValue::from_str(&format!("bytes */{size}")) {
                response.headers_mut().insert(CONTENT_RANGE, value);
            }
            return response;
        }
    };
    let (start, end) = range.unwrap_or((0, size.saturating_sub(1)));
    if start > 0
        && let Err(error) = file.seek(io::SeekFrom::Start(start)).await
    {
        tracing::error!(%error, "lecture du fichier de paquet impossible");
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let length = end - start + 1;
    tracing::info!(
        deployment_id = %grant.deployment_id,
        machine_id = %grant.machine_id,
        start,
        length,
        "téléchargement d'un paquet"
    );
    let body = Body::from_stream(file_stream(file, length, Arc::clone(&service.throttle)));
    let mut response = Response::new(body);
    *response.status_mut() = if range.is_some() {
        StatusCode::PARTIAL_CONTENT
    } else {
        StatusCode::OK
    };
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    headers.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(CONTENT_LENGTH, HeaderValue::from(length));
    if let Ok(value) = HeaderValue::from_str(&format!("\"{}\"", sha256_hex(&grant.sha256))) {
        headers.insert(ETAG, value);
    }
    if range.is_some()
        && let Ok(value) = HeaderValue::from_str(&format!("bytes {start}-{end}/{size}"))
    {
        headers.insert(CONTENT_RANGE, value);
    }
    response
}

/// Intervalle demandé hors du fichier : `416`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsatisfiable;

/// Lit un en-tête `Range` sur un fichier de `size` octets. `Ok(None)` : fichier entier (pas
/// d'en-tête, en-tête illisible ou à plusieurs intervalles : la RFC 9110 permet de l'ignorer).
/// `Ok(Some((début, fin)))`, bornes incluses.
pub fn parse_range(
    value: Option<&HeaderValue>,
    size: u64,
) -> Result<Option<(u64, u64)>, Unsatisfiable> {
    let Some(text) = value.and_then(|v| v.to_str().ok()) else {
        return Ok(None);
    };
    let Some(spec) = text.trim().strip_prefix("bytes=") else {
        return Ok(None);
    };
    if spec.contains(',') {
        return Ok(None);
    }
    let Some((first, last)) = spec.trim().split_once('-') else {
        return Ok(None);
    };
    let (first, last) = (first.trim(), last.trim());
    if size == 0 {
        return Err(Unsatisfiable);
    }
    if first.is_empty() {
        // Suffixe : les `n` derniers octets.
        let Ok(n) = last.parse::<u64>() else {
            return Ok(None);
        };
        if n == 0 {
            return Err(Unsatisfiable);
        }
        return Ok(Some((size.saturating_sub(n), size - 1)));
    }
    let Ok(start) = first.parse::<u64>() else {
        return Ok(None);
    };
    let end = if last.is_empty() {
        size - 1
    } else {
        let Ok(end) = last.parse::<u64>() else {
            return Ok(None);
        };
        if end < start {
            return Ok(None);
        }
        end.min(size - 1)
    };
    if start >= size {
        return Err(Unsatisfiable);
    }
    Ok(Some((start, end)))
}

/// Flux de `remaining` octets du fichier, morceau par morceau, au débit permis.
fn file_stream(
    file: tokio::fs::File,
    remaining: u64,
    throttle: Arc<Throttle>,
) -> impl futures_util::Stream<Item = Result<Bytes, io::Error>> + Send + 'static {
    futures_util::stream::unfold(
        (file, remaining, throttle),
        |(mut file, remaining, throttle)| async move {
            if remaining == 0 {
                return None;
            }
            let want = usize::try_from(remaining.min(CHUNK as u64)).unwrap_or(CHUNK);
            let mut buffer = vec![0u8; want];
            match file.read(&mut buffer).await {
                Ok(0) => Some((
                    Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "fichier de paquet plus court que prévu",
                    )),
                    (file, 0, throttle),
                )),
                Ok(read) => {
                    buffer.truncate(read);
                    throttle.acquire(read).await;
                    let left = remaining.saturating_sub(u64::try_from(read).unwrap_or(remaining));
                    Some((Ok(Bytes::from(buffer)), (file, left, throttle)))
                }
                Err(error) => Some((Err(error), (file, 0, throttle))),
            }
        },
    )
}

/// Sert `router` en HTTP/1.1 sur TLS (`acceptor` : le certificat de l'écouteur agents) jusqu'à
/// l'annulation de `shutdown`. Les téléchargements en cours sont alors coupés : l'agent reprend
/// par `Range`.
pub async fn serve_tls(
    listener: TcpListener,
    acceptor: TlsAcceptor,
    router: Router,
    shutdown: CancellationToken,
) {
    match listener.local_addr() {
        Ok(addr) => {
            tracing::info!(%addr, path = ARTIFACT_PATH_PREFIX, "écouteur du dépôt des binaires ouvert");
        }
        Err(error) => {
            tracing::warn!(%error, "adresse de l'écouteur du dépôt des binaires inconnue")
        }
    }
    let limit = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    let mut tasks = JoinSet::new();
    loop {
        tokio::select! {
            () = shutdown.cancelled() => break,
            Some(_) = tasks.join_next(), if !tasks.is_empty() => {}
            accepted = listener.accept() => match accepted {
                Ok((stream, peer)) => {
                    let Ok(permit) = Arc::clone(&limit).try_acquire_owned() else {
                        tracing::warn!(%peer, "trop de connexions au dépôt des binaires : refusée");
                        continue;
                    };
                    let acceptor = acceptor.clone();
                    let router = router.clone();
                    let shutdown = shutdown.clone();
                    tasks.spawn(async move {
                        serve_connection(stream, peer, acceptor, router, shutdown).await;
                        drop(permit);
                    });
                }
                Err(error) => {
                    tracing::warn!(%error, "acceptation impossible sur l'écouteur du dépôt des binaires");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            },
        }
    }
    tasks.shutdown().await;
    tracing::info!("écouteur du dépôt des binaires fermé");
}

async fn serve_connection(
    stream: tokio::net::TcpStream,
    peer: SocketAddr,
    acceptor: TlsAcceptor,
    router: Router,
    shutdown: CancellationToken,
) {
    let tls = match tokio::time::timeout(TLS_HANDSHAKE_TIMEOUT, acceptor.accept(stream)).await {
        Ok(Ok(tls)) => tls,
        Ok(Err(error)) => {
            tracing::debug!(%peer, %error, "poignée de main TLS refusée (dépôt des binaires)");
            return;
        }
        Err(_) => {
            tracing::debug!(%peer, "poignée de main TLS trop lente (dépôt des binaires)");
            return;
        }
    };
    let mut builder = hyper::server::conn::http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .header_read_timeout(HEADER_READ_TIMEOUT);
    let connection = builder.serve_connection(TokioIo::new(tls), TowerToHyperService::new(router));
    tokio::select! {
        result = connection => {
            if let Err(error) = result {
                tracing::debug!(%peer, %error, "connexion au dépôt des binaires interrompue");
            }
        }
        () = shutdown.cancelled() => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(text: &str, size: u64) -> Result<Option<(u64, u64)>, Unsatisfiable> {
        let value = HeaderValue::from_str(text).expect("en-tête");
        parse_range(Some(&value), size)
    }

    #[test]
    fn les_intervalles_se_lisent_comme_la_rfc_9110() {
        assert_eq!(parse_range(None, 100), Ok(None));
        assert_eq!(range("bytes=0-9", 100), Ok(Some((0, 9))));
        assert_eq!(range("bytes=90-", 100), Ok(Some((90, 99))));
        assert_eq!(range("bytes=-10", 100), Ok(Some((90, 99))));
        assert_eq!(range("bytes=-500", 100), Ok(Some((0, 99))));
        assert_eq!(range("bytes=50-500", 100), Ok(Some((50, 99))));
        assert_eq!(range("bytes=100-", 100), Err(Unsatisfiable));
        assert_eq!(range("bytes=-0", 100), Err(Unsatisfiable));
        // Illisible ou à plusieurs intervalles : ignoré (fichier entier).
        assert_eq!(range("bytes=0-1,5-6", 100), Ok(None));
        assert_eq!(range("octets=0-1", 100), Ok(None));
        assert_eq!(range("bytes=9-3", 100), Ok(None));
        assert_eq!(range("bytes=a-b", 100), Ok(None));
    }

    #[test]
    fn un_jeton_mal_forme_est_refuse_avant_la_base() {
        assert!(plausible_token("abcDEF-_123"));
        assert!(!plausible_token(""));
        assert!(!plausible_token("a/b"));
        assert!(!plausible_token("a%2Fb"));
        assert!(!plausible_token(&"a".repeat(129)));
    }
}
