//! Service HTTP de l'écouteur opérateur, avec ses délais.
//!
//! - **Lecture des en-têtes** : une connexion qui n'a pas transmis l'en-tête complet de sa requête
//!   dans [`OperatorLimits::header_read_timeout`] est fermée (connexions lentes qui retiendraient
//!   des ressources), comme sur l'écouteur agents.
//! - **Durée d'une requête** : une requête ordinaire (lecture du corps et traitement compris) qui
//!   dépasse [`OperatorLimits::request_timeout`] reçoit `408 request_timeout`. Les routes longues
//!   par nature en sont exclues ([`LONG_ROUTES`]) : WebSockets du relais (terminal, bureau,
//!   fichiers), flux SSE des exécutions, téléversements (paquets, versions d'agent), export des
//!   journaux, et la recherche Windows Update, qui attend l'agent jusqu'à 5 minutes avec son propre
//!   délai. Le téléchargement des paquets par les agents passe par l'écouteur agents.
//!
//! HTTP/1.1 seulement, comme avant (le proxy inverse parle HTTP/1.1 à l'amont) ; les mises à niveau
//! WebSocket sont prises en charge.

use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use axum::extract::{ConnectInfo, MatchedPath, Request, State};
use axum::http::header::CONTENT_TYPE;
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use hyper::body::Incoming;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use tower::ServiceExt as _;

/// Délais de l'écouteur opérateur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OperatorLimits {
    /// Délai pour recevoir l'en-tête complet d'une requête, appliqué par [`serve`]. Il court aussi
    /// entre deux requêtes d'une connexion persistante : une connexion inactive est fermée après
    /// ce délai.
    pub header_read_timeout: Duration,
    /// Durée maximale d'une requête hors routes longues. Appliquée par le routeur
    /// ([`with_request_timeout`], que pose `operator_router`), non par [`serve`].
    pub request_timeout: Duration,
}

impl Default for OperatorLimits {
    /// En-têtes en 30 s (comme l'écouteur agents) ; requête en 60 s, au-delà des 30 s accordées à
    /// un agent pour répondre à une requête de l'API.
    fn default() -> Self {
        Self {
            header_read_timeout: Duration::from_secs(30),
            request_timeout: Duration::from_secs(60),
        }
    }
}

/// Routes exclues du délai de requête : méthode (`None` : toutes) et gabarit complet de la route.
/// Le test `les_routes_longues_existent_dans_le_contrat` les compare au contrat de l'API.
pub const LONG_ROUTES: &[(Option<Method>, &str)] = &[
    // WebSockets du relais (jambe spectateur).
    (None, "/api/v1/terminal-sessions/{id}/viewer"),
    (None, "/api/v1/desktop-sessions/{id}/viewer"),
    (None, "/api/v1/file-transfers/{id}/viewer"),
    // Flux SSE.
    (None, "/api/v1/executions/{id}/events"),
    // Export (lecture complète d'un journal par l'agent, puis envoi) : borné par son propre délai
    // et son volume maximal (#114, `ApiConfig::export_timeout` et `export_max_bytes`).
    (None, "/api/v1/machines/{id}/event-logs/export"),
    // Téléversements en flux.
    (Some(Method::PUT), "/api/v1/package-versions/{id}/file"),
    (Some(Method::PUT), "/api/v1/agent-releases"),
    // Téléchargement de l'APK par un téléphone (lot 13), sur un réseau mobile parfois lent.
    (Some(Method::GET), "/api/v1/agent-downloads/{token}"),
    // Recherche Windows Update : jusqu'à 5 minutes, bornée par son propre délai.
    (None, "/api/v1/machines/{id}/windows-updates/refresh"),
];

/// Corps de la réponse `408`, au format des erreurs de l'API (`ErrorBody`).
const TIMEOUT_BODY: &str =
    r#"{"code":"request_timeout","message":"requête trop longue : abandonnée"}"#;

/// La requête suit-elle une route longue ?
fn is_long_route(method: &Method, route: &str) -> bool {
    LONG_ROUTES.iter().any(|(only, template)| {
        *template == route && only.as_ref().is_none_or(|only| only == method)
    })
}

/// Applique le délai de requête au routeur (sur les routes déjà déclarées : à appeler après
/// `nest`, pour que la route reconnue soit connue de l'intergiciel).
pub fn with_request_timeout(router: Router, timeout: Duration) -> Router {
    router.layer(axum::middleware::from_fn_with_state(
        timeout,
        limit_duration,
    ))
}

async fn limit_duration(State(timeout): State<Duration>, request: Request, next: Next) -> Response {
    let long = request
        .extensions()
        .get::<MatchedPath>()
        .is_some_and(|route| is_long_route(request.method(), route.as_str()));
    if long {
        return next.run(request).await;
    }
    match tokio::time::timeout(timeout, next.run(request)).await {
        Ok(response) => response,
        Err(_) => (
            StatusCode::REQUEST_TIMEOUT,
            [(CONTENT_TYPE, "application/json")],
            TIMEOUT_BODY,
        )
            .into_response(),
    }
}

/// Sert `router` sur `listener` jusqu'à l'annulation de `shutdown`, puis attend la fin des
/// connexions en cours (fermeture propre : les requêtes commencées se terminent). L'adresse du pair
/// est fournie aux routes comme [`ConnectInfo<SocketAddr>`].
pub async fn serve(
    listener: TcpListener,
    router: Router,
    limits: OperatorLimits,
    shutdown: CancellationToken,
) {
    let connections = TaskTracker::new();
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            () = shutdown.cancelled() => break,
        };
        match accepted {
            Ok((stream, peer)) => {
                connections.spawn(connection(
                    stream,
                    peer,
                    router.clone(),
                    limits,
                    shutdown.clone(),
                ));
            }
            Err(error) => {
                // Erreur passagère (descripteurs épuisés…) : on réessaie après une pause, comme
                // `axum::serve`.
                tracing::warn!(%error, "acceptation impossible sur l'écouteur opérateur");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
    connections.close();
    connections.wait().await;
}

/// Une connexion HTTP/1.1 jusqu'à sa fin ; à l'arrêt, fin propre après la requête en cours.
async fn connection(
    stream: TcpStream,
    peer: SocketAddr,
    router: Router,
    limits: OperatorLimits,
    shutdown: CancellationToken,
) {
    if let Err(error) = stream.set_nodelay(true) {
        tracing::debug!(%peer, %error, "TCP_NODELAY non appliqué");
    }
    let service = hyper::service::service_fn(move |mut request: hyper::Request<Incoming>| {
        request.extensions_mut().insert(ConnectInfo(peer));
        router.clone().oneshot(request)
    });
    let mut builder = hyper::server::conn::http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .header_read_timeout(limits.header_read_timeout);
    let connection = builder
        .serve_connection(TokioIo::new(stream), service)
        .with_upgrades();
    let mut connection = std::pin::pin!(connection);
    let finished = tokio::select! {
        result = connection.as_mut() => Some(result),
        () = shutdown.cancelled() => None,
    };
    let result = match finished {
        Some(result) => result,
        None => {
            connection.as_mut().graceful_shutdown();
            connection.await
        }
    };
    if let Err(error) = result {
        tracing::debug!(%peer, %error, "connexion de l'écouteur opérateur interrompue");
    }
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use axum::body::{Body, Bytes};
    use axum::routing::{any, get, post};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    const SHORT: OperatorLimits = OperatorLimits {
        header_read_timeout: Duration::from_millis(500),
        request_timeout: Duration::from_millis(500),
    };

    /// Routeur bouchon aux gabarits réels : un flux SSE infini (une trame toutes les 100 ms), une
    /// route ordinaire lente, une route rapide qui rend l'adresse du pair.
    fn router() -> Router {
        let events = get(|| async {
            let ticks = futures_util::stream::unfold(0u32, |n| async move {
                tokio::time::sleep(Duration::from_millis(100)).await;
                let frame = Bytes::from(format!("data: {n}\n\n"));
                Some((Ok::<_, Infallible>(frame), n + 1))
            });
            (
                [("content-type", "text/event-stream")],
                Body::from_stream(ticks),
            )
        });
        let api = Router::new()
            .route("/executions/{id}/events", events)
            .route(
                "/executions/{id}/cancel",
                post(|| async {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    "trop tard"
                }),
            )
            .route(
                "/me",
                any(|ConnectInfo(peer): ConnectInfo<SocketAddr>| async move { peer.to_string() }),
            );
        with_request_timeout(Router::new().nest("/api/v1", api), SHORT.request_timeout)
    }

    async fn start() -> (SocketAddr, CancellationToken, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("écouteur");
        let addr = listener.local_addr().expect("adresse");
        let shutdown = CancellationToken::new();
        let server = tokio::spawn(serve(listener, router(), SHORT, shutdown.clone()));
        (addr, shutdown, server)
    }

    /// Lit jusqu'à la fermeture par le serveur ; `None` si elle n'arrive pas dans `within`.
    async fn read_until_closed(stream: &mut TcpStream, within: Duration) -> Option<Vec<u8>> {
        let mut received = Vec::new();
        tokio::time::timeout(within, async {
            let mut buffer = [0u8; 1024];
            loop {
                match stream.read(&mut buffer).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => received.extend_from_slice(&buffer[..n]),
                }
            }
        })
        .await
        .ok()?;
        Some(received)
    }

    #[tokio::test]
    async fn une_connexion_lente_sur_les_en_tetes_est_coupee() {
        let (addr, shutdown, server) = start().await;
        let mut slow = TcpStream::connect(addr).await.expect("connexion");
        // En-tête commencé, jamais terminé.
        slow.write_all(b"GET /api/v1/me HTTP/1.1\r\nHost: console\r\n")
            .await
            .expect("envoi");
        let started = tokio::time::Instant::now();
        let received = read_until_closed(&mut slow, Duration::from_secs(5))
            .await
            .expect("connexion fermée par le serveur");
        let elapsed = started.elapsed();
        assert!(
            elapsed >= Duration::from_millis(400) && elapsed < Duration::from_secs(3),
            "fermée après {elapsed:?}"
        );
        // Aucune réponse 200 : la requête n'a jamais atteint une route.
        assert!(!String::from_utf8_lossy(&received).contains(" 200 "));

        // Une requête complète passe, avec l'adresse du pair.
        let mut ok = TcpStream::connect(addr).await.expect("connexion");
        ok.write_all(b"GET /api/v1/me HTTP/1.1\r\nHost: console\r\nConnection: close\r\n\r\n")
            .await
            .expect("envoi");
        let response = read_until_closed(&mut ok, Duration::from_secs(5))
            .await
            .expect("réponse");
        let response = String::from_utf8_lossy(&response);
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
        assert!(
            response.contains(&ok.local_addr().expect("adresse").to_string()),
            "{response}"
        );
        shutdown.cancel();
        tokio::time::timeout(Duration::from_secs(5), server)
            .await
            .expect("arrêt")
            .expect("tâche");
    }

    /// Lit une réponse complète (en-tête et corps de `Content-Length` octets) sans attendre la
    /// fermeture.
    async fn read_response(stream: &mut TcpStream) -> String {
        let mut received = Vec::new();
        let mut buffer = [0u8; 1024];
        loop {
            let text = String::from_utf8_lossy(&received).into_owned();
            if let Some((head, body)) = text.split_once("\r\n\r\n") {
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: "))
                    .and_then(|value| value.trim().parse::<usize>().ok())
                    .expect("content-length");
                if body.len() >= length {
                    return text;
                }
            }
            let n = tokio::time::timeout(Duration::from_secs(3), stream.read(&mut buffer))
                .await
                .expect("réponse")
                .expect("lecture");
            assert_ne!(n, 0, "connexion fermée avant la fin de la réponse");
            received.extend_from_slice(&buffer[..n]);
        }
    }

    /// Comportement de hyper, figé ici pour qu'une montée de version qui le change se voie : le
    /// délai des en-têtes court aussi entre deux requêtes d'une connexion persistante, qui est donc
    /// fermée après ce délai d'inactivité. Le proxy inverse doit fermer ses connexions inactives
    /// vers l'amont avant (docs/exploitation/serveur.md, section Réseau).
    #[tokio::test]
    async fn une_connexion_persistante_inactive_est_fermee_apres_le_delai_des_en_tetes() {
        let (addr, shutdown, _server) = start().await;
        let mut stream = TcpStream::connect(addr).await.expect("connexion");
        let request = b"GET /api/v1/me HTTP/1.1\r\nHost: console\r\n\r\n";
        stream.write_all(request).await.expect("envoi");
        assert!(read_response(&mut stream).await.starts_with("HTTP/1.1 200"));
        tokio::time::sleep(SHORT.header_read_timeout * 3).await;
        let mut buffer = [0u8; 64];
        let read = tokio::time::timeout(Duration::from_secs(1), stream.read(&mut buffer))
            .await
            .expect("fermeture déjà constatée");
        assert!(
            matches!(read, Ok(0) | Err(_)),
            "connexion inactive encore ouverte : {read:?}"
        );
        shutdown.cancel();
    }

    #[tokio::test]
    async fn une_requete_ordinaire_trop_longue_recoit_408() {
        let (addr, shutdown, _server) = start().await;
        let mut stream = TcpStream::connect(addr).await.expect("connexion");
        stream
            .write_all(
                b"POST /api/v1/executions/42/cancel HTTP/1.1\r\nHost: console\r\n\
                  Content-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await
            .expect("envoi");
        let response = read_until_closed(&mut stream, Duration::from_secs(3))
            .await
            .expect("réponse avant la fin du traitement");
        let response = String::from_utf8_lossy(&response);
        assert!(response.starts_with("HTTP/1.1 408"), "{response}");
        assert!(response.contains("request_timeout"), "{response}");
        shutdown.cancel();
    }

    #[tokio::test]
    async fn le_flux_sse_n_est_pas_coupe_par_le_delai_de_requete() {
        let (addr, shutdown, _server) = start().await;
        let mut stream = TcpStream::connect(addr).await.expect("connexion");
        stream
            .write_all(b"GET /api/v1/executions/42/events HTTP/1.1\r\nHost: console\r\n\r\n")
            .await
            .expect("envoi");
        // Quatre fois le délai de requête et le délai des en-têtes : le flux continue.
        let mut received = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        let mut buffer = [0u8; 1024];
        while tokio::time::Instant::now() < deadline {
            let n = tokio::time::timeout(Duration::from_secs(1), stream.read(&mut buffer))
                .await
                .expect("le flux émet encore")
                .expect("lecture");
            assert_ne!(n, 0, "flux SSE fermé par le serveur");
            received.extend_from_slice(&buffer[..n]);
        }
        let text = String::from_utf8_lossy(&received);
        assert!(text.starts_with("HTTP/1.1 200"), "{text}");
        assert!(
            text.contains("data: 10"),
            "trames au-delà du délai : {text}"
        );
        shutdown.cancel();
    }

    #[test]
    fn les_routes_longues_sont_reconnues_par_methode_et_gabarit() {
        assert!(is_long_route(
            &Method::GET,
            "/api/v1/executions/{id}/events"
        ));
        assert!(is_long_route(&Method::PUT, "/api/v1/agent-releases"));
        assert!(!is_long_route(&Method::GET, "/api/v1/agent-releases"));
        assert!(!is_long_route(&Method::GET, "/api/v1/machines/{id}"));
    }

    #[test]
    fn les_routes_longues_existent_dans_le_contrat() {
        let contract = rmm_server_api::openapi();
        for (method, template) in LONG_ROUTES {
            let path = template.strip_prefix("/api/v1").expect("préfixe /api/v1");
            let item = contract
                .paths
                .paths
                .get(path)
                .unwrap_or_else(|| panic!("{template} absent du contrat de l'API"));
            if let Some(method) = method {
                let declared = match *method {
                    Method::PUT => item.put.is_some(),
                    Method::POST => item.post.is_some(),
                    Method::GET => item.get.is_some(),
                    _ => false,
                };
                assert!(declared, "{method} {template} absent du contrat");
            }
        }
    }
}
