//! Observabilité de l'instance (E3, E4) : écouteur des métriques Prometheus et mesure des requêtes
//! de l'écouteur opérateur.
//!
//! **Où sont servies les métriques.** Sur un troisième écouteur, `RMM_METRICS_LISTEN`, désactivé par
//! défaut, qui ne sert que `GET /metrics` en HTTP simple. Ni l'écouteur agents (ouvert à toute IP)
//! ni l'écouteur opérateur (publié par le proxy inverse, CDC §7.6) ne les servent : l'écouteur des
//! métriques se lie à une adresse interne (réseau du conteneur, adresse privée) et n'est routé par
//! aucun proxy. Les métriques ne portent aucune donnée d'organisation ni personnelle, mais elles
//! décrivent l'activité du parc : elles ne se publient pas.

use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::extract::{MatchedPath, Request, State};
use axum::http::{Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use rmm_server_core::{Database, metrics};

use crate::jwks::JwksCaches;

/// Seul chemin de l'écouteur des métriques.
pub const METRICS_PATH: &str = "/metrics";
/// Étiquette `route` d'une requête qui ne correspond à aucune route (jamais le chemin reçu).
pub const UNMATCHED_ROUTE: &str = "unmatched";
const CONTENT_TYPE: &str = "text/plain; version=0.0.4; charset=utf-8";
/// Tops d'horloge par seconde de `/proc/self/stat` (`USER_HZ`, 100 sur Linux x86_64 et arm64).
const CLOCK_TICKS: f64 = 100.0;

static STARTED_AT: OnceLock<f64> = OnceLock::new();

/// Note l'heure de démarrage du processus et la version (`process_start_time_seconds`,
/// `rmm_build_info`). Idempotent.
pub fn mark_started() {
    STARTED_AT.get_or_init(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0)
    });
    metrics::BUILD_INFO.set(&[env!("CARGO_PKG_VERSION")], 1);
}

/// Routes de l'écouteur des métriques : `GET /metrics`, rien d'autre.
pub fn metrics_router(db: Database, jwks: JwksCaches) -> Router {
    Router::new()
        .route(METRICS_PATH, get(scrape))
        .with_state((db, jwks))
}

async fn scrape(State((db, jwks)): State<(Database, JwksCaches)>) -> Response {
    let (size, idle, max) = db.pool_stats();
    let idle = i64::try_from(idle).unwrap_or(i64::MAX);
    metrics::DB_POOL_CONNECTIONS.set(&["idle"], idle);
    metrics::DB_POOL_CONNECTIONS.set(&["in_use"], i64::from(size).saturating_sub(idle).max(0));
    metrics::DB_POOL_MAX_CONNECTIONS.set(&[], i64::from(max));
    let mut body = metrics::render();
    body.push_str(&jwks.render());
    body.push_str(&process_metrics());
    ([(header::CONTENT_TYPE, CONTENT_TYPE)], body).into_response()
}

/// Méthode HTTP en étiquette bornée.
fn method_label(method: &Method) -> &'static str {
    match *method {
        Method::GET => "GET",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::PATCH => "PATCH",
        Method::DELETE => "DELETE",
        Method::HEAD => "HEAD",
        Method::OPTIONS => "OPTIONS",
        _ => "other",
    }
}

/// Intergiciel de l'écouteur opérateur : durée, route **regroupée** (le gabarit de la route,
/// `/api/v1/machines/{machine_id}`, jamais le chemin reçu qui porte des identifiants) et code de
/// chaque requête, en métrique et au journal. Rien d'autre de la requête n'est lu : ni en-têtes (le
/// jeton), ni chaîne de requête.
pub async fn track_requests(request: Request, next: Next) -> Response {
    let method = method_label(request.method());
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or(UNMATCHED_ROUTE, MatchedPath::as_str)
        .to_owned();
    let started = Instant::now();
    let response = next.run(request).await;
    let elapsed = started.elapsed();
    let status = response.status();
    metrics::API_REQUEST_DURATION
        .observe(&[method, &route, status.as_str()], elapsed.as_secs_f64());
    let duration_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
    if status.is_server_error() {
        tracing::warn!(
            method,
            route = route.as_str(),
            status = status.as_u16(),
            duration_ms,
            "requête de l'écouteur opérateur en erreur"
        );
    } else {
        tracing::debug!(
            method,
            route = route.as_str(),
            status = status.as_u16(),
            duration_ms,
            "requête de l'écouteur opérateur"
        );
    }
    response
}

/// Métriques standard du processus (noms usuels de Prometheus), lues dans `/proc` sous Linux ;
/// vide ailleurs.
fn process_metrics() -> String {
    let mut out = String::new();
    if let Some(started) = STARTED_AT.get() {
        out.push_str(&format!(
            "# HELP process_start_time_seconds Heure de demarrage du processus (epoch).\n\
             # TYPE process_start_time_seconds gauge\nprocess_start_time_seconds {started}\n"
        ));
    }
    if let Some(cpu) = cpu_seconds() {
        out.push_str(&format!(
            "# HELP process_cpu_seconds_total Temps CPU utilisateur et systeme consomme.\n\
             # TYPE process_cpu_seconds_total counter\nprocess_cpu_seconds_total {cpu}\n"
        ));
    }
    if let Some(rss) = resident_bytes() {
        out.push_str(&format!(
            "# HELP process_resident_memory_bytes Memoire residente.\n\
             # TYPE process_resident_memory_bytes gauge\nprocess_resident_memory_bytes {rss}\n"
        ));
    }
    if let Ok(entries) = std::fs::read_dir("/proc/self/fd") {
        let fds = entries.count();
        out.push_str(&format!(
            "# HELP process_open_fds Descripteurs de fichiers ouverts.\n\
             # TYPE process_open_fds gauge\nprocess_open_fds {fds}\n"
        ));
    }
    out
}

/// `utime + stime` de `/proc/self/stat`, en secondes.
fn cpu_seconds() -> Option<f64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    // Le nom du programme, entre parenthèses, peut contenir des espaces : on lit après.
    let (_, rest) = stat.rsplit_once(')')?;
    let fields: Vec<&str> = rest.split_whitespace().collect();
    // Après `)` : champ 3 (état) à l'indice 0 ; utime et stime sont les champs 14 et 15.
    let utime: f64 = fields.get(11)?.parse().ok()?;
    let stime: f64 = fields.get(12)?.parse().ok()?;
    Some((utime + stime) / CLOCK_TICKS)
}

/// `VmRSS` de `/proc/self/status`, en octets.
fn resident_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmRSS:"))?;
    let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kib.saturating_mul(1024))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_methodes_inconnues_sont_regroupees() {
        assert_eq!(method_label(&Method::GET), "GET");
        let custom = Method::from_bytes(b"PROPFIND").expect("méthode");
        assert_eq!(method_label(&custom), "other");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn les_metriques_du_processus_se_lisent_sous_linux() {
        mark_started();
        let out = process_metrics();
        for name in [
            "process_start_time_seconds ",
            "process_cpu_seconds_total ",
            "process_resident_memory_bytes ",
            "process_open_fds ",
        ] {
            assert!(out.lines().any(|l| l.starts_with(name)), "{name} : {out}");
        }
    }
}
