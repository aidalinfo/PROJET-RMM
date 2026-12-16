//! Dépôt des binaires servi aux agents (plan agent, CDC §7.6 : « téléchargement des binaires »).
//!
//! `GET /packages/agent/{campagne}/{machine}/{jeton}` sert de même le binaire d'une mise à jour
//! d'agent (mécanisme 7), lié à une cible de campagne.
//!
//! `GET /packages/{déploiement}/{machine}/{jeton}` : le jeton est celui que le planificateur a mis
//! dans l'`Artifact.url` de l'ordre `InstallPackage`. Il est aléatoire (256 bits), stocké haché, lié
//! à **une** cible (ce déploiement × cette machine), valable tant que l'installation est en cours et
//! au plus jusqu'à son échéance. Pas d'accès anonyme au dépôt : sans jeton valable, `403`, sans dire
//! pourquoi (inconnu, expiré, autre machine, installation finie).
//!
//! Reprise : en-tête `Range` (un intervalle ; `206 Partial Content`). Débit et simultanéité :
//! [`Throttle`] (P5, #160) ; un permis est pris après la vérification du jeton, au plus quelques flux
//! par cible et un plafond par organisation (au-delà, `503` et `Retry-After`), et chaque
//! organisation active a sa part du débit global. Le permis est tenu par le flux du corps et rendu
//! à sa fin ou quand le client s'en va.
//!
//! Le routeur ([`artifact_router`]) est servi par l'écouteur agents (même certificat TLS, épinglé
//! par les agents) : il n'ouvre pas d'écouteur à lui.

use std::io;
use std::sync::Arc;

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
use rmm_protocol::ids::DeploymentId;
use rmm_server_core::repo::deployments::download_token_hash;
use rmm_server_core::store::{PackageStore, sha256_hex};
use rmm_server_core::{Database, MachineId, UpdateCampaignId, metrics};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::Clock;
use crate::throttle::{Admission, Busy, Throttle};

/// Préfixe du seul chemin servi.
pub const ARTIFACT_PATH_PREFIX: &str = "/packages";
/// Taille des morceaux lus et envoyés.
const CHUNK: usize = 64 * 1024;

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
        .route(
            "/packages/agent/{campaign}/{machine}/{token}",
            get(download_release),
        )
        .with_state(service)
}

fn refused() -> Response {
    (StatusCode::FORBIDDEN, "téléchargement refusé").into_response()
}

/// Attente conseillée à un agent refusé faute de place, en secondes.
const BUSY_RETRY_AFTER_SECS: u64 = 5;

/// Permis du flux, ou `None` (répondre [`busy`]) quand la cible ou l'organisation a déjà assez
/// de flux.
fn admit(service: &ArtifactService, org: &str, target: &str) -> Option<Admission> {
    match service.throttle.admit(org, target) {
        Ok(admission) => Some(admission),
        Err(refusal) => {
            let reason = match refusal {
                Busy::Target => "target",
                Busy::Organization => "organization",
            };
            tracing::warn!(
                org,
                reason,
                "téléchargements simultanés trop nombreux : refusé"
            );
            metrics::PACKAGE_DOWNLOADS.inc(&["busy"]);
            None
        }
    }
}

/// `503` avec `Retry-After` : l'agent réessaiera.
fn busy() -> Response {
    let mut response = (
        StatusCode::SERVICE_UNAVAILABLE,
        "téléchargements simultanés trop nombreux",
    )
        .into_response();
    response.headers_mut().insert(
        axum::http::header::RETRY_AFTER,
        HeaderValue::from(BUSY_RETRY_AFTER_SECS),
    );
    response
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
        metrics::PACKAGE_DOWNLOADS.inc(&["refused"]);
        return refused();
    };
    if !plausible_token(&token) {
        metrics::PACKAGE_DOWNLOADS.inc(&["refused"]);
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
            metrics::PACKAGE_DOWNLOADS.inc(&["refused"]);
            return refused();
        }
        Err(error) => {
            tracing::error!(%error, "dépôt des binaires : base indisponible");
            metrics::PACKAGE_DOWNLOADS.inc(&["error"]);
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    tracing::info!(
        deployment_id = %grant.deployment_id,
        machine_id = %grant.machine_id,
        "téléchargement d'un paquet"
    );
    let target = format!("deployment:{}:{}", grant.deployment_id, grant.machine_id);
    let Some(admission) = admit(&service, grant.org.as_str(), &target) else {
        return busy();
    };
    serve(&service, &grant.sha256, grant.size, &headers, admission).await
}

/// Binaire d'une mise à jour d'agent (mécanisme 7) : même discipline de jeton que les paquets,
/// lié à une cible de campagne (cette campagne × cette machine) tant que la mise à jour est en vol.
async fn download_release(
    State(service): State<Arc<ArtifactService>>,
    Path((campaign, machine, token)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let (Ok(campaign), Ok(machine)) = (
        campaign.parse::<UpdateCampaignId>(),
        machine.parse::<MachineId>(),
    ) else {
        metrics::PACKAGE_DOWNLOADS.inc(&["refused"]);
        return refused();
    };
    if !plausible_token(&token) {
        metrics::PACKAGE_DOWNLOADS.inc(&["refused"]);
        return refused();
    }
    let hash = download_token_hash(&token);
    let grant = match service
        .db
        .release_grant(campaign, machine, &hash, service.clock.now())
        .await
    {
        Ok(grant) => grant,
        Err(rmm_server_core::Error::NotFound) => {
            tracing::warn!(%campaign, %machine, "jeton de téléchargement d'agent refusé");
            metrics::PACKAGE_DOWNLOADS.inc(&["refused"]);
            return refused();
        }
        Err(error) => {
            tracing::error!(%error, "dépôt des binaires : base indisponible");
            metrics::PACKAGE_DOWNLOADS.inc(&["error"]);
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    tracing::info!(
        campaign_id = %campaign,
        machine_id = %machine,
        org = %grant.org,
        file = %grant.file_name,
        "téléchargement d'un binaire d'agent"
    );
    let target = format!("campaign:{campaign}:{machine}");
    let Some(admission) = admit(&service, grant.org.as_str(), &target) else {
        return busy();
    };
    serve(&service, &grant.sha256, grant.size, &headers, admission).await
}

/// Sert le fichier `sha256` (taille `size`) du dépôt, avec reprise (`Range`) et débit limité.
/// `admission` est tenu par le flux du corps jusqu'à sa fin.
async fn serve(
    service: &ArtifactService,
    sha256: &[u8; 32],
    size: u64,
    headers: &HeaderMap,
    admission: Admission,
) -> Response {
    let path = service.store.path_of(sha256);
    let mut file = match tokio::fs::File::open(&path).await {
        Ok(file) => file,
        Err(error) => {
            tracing::error!(%error, sha256 = %sha256_hex(sha256), "fichier de paquet absent du dépôt");
            metrics::PACKAGE_DOWNLOADS.inc(&["error"]);
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    match file.metadata().await {
        Ok(meta) if meta.len() == size => {}
        Ok(_) | Err(_) => {
            tracing::error!(sha256 = %sha256_hex(sha256), "fichier de paquet altéré (taille)");
            metrics::PACKAGE_DOWNLOADS.inc(&["error"]);
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    }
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
    tracing::info!(start, length, "téléchargement servi");
    metrics::PACKAGE_DOWNLOADS.inc(&["served"]);
    let body = Body::from_stream(file_stream(file, length, admission));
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
    if let Ok(value) = HeaderValue::from_str(&format!("\"{}\"", sha256_hex(sha256))) {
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

/// Flux de `remaining` octets du fichier, morceau par morceau, au débit permis. Le permis vit
/// autant que le flux : rendu à la fin, ou quand le client part et que le corps est abandonné.
fn file_stream(
    file: tokio::fs::File,
    remaining: u64,
    throttle: Admission,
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
                    metrics::PACKAGE_DOWNLOAD_BYTES.add(&[], read as u64);
                    let left = remaining.saturating_sub(u64::try_from(read).unwrap_or(remaining));
                    Some((Ok(Bytes::from(buffer)), (file, left, throttle)))
                }
                Err(error) => Some((Err(error), (file, 0, throttle))),
            }
        },
    )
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
