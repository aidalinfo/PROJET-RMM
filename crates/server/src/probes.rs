//! Sondes de vivacité et de disponibilité (E5), servies par l'écouteur opérateur.
//!
//! - `/healthz` (vivacité) : le processus répond. Ne dépend de rien d'autre : un échec de la base ne
//!   doit pas faire redémarrer le conteneur en boucle.
//! - `/readyz` (disponibilité) : l'écouteur agents est ouvert, l'arrêt n'est pas engagé et la base
//!   répond. Un orchestrateur retire l'instance du trafic tant qu'elle n'est pas prête.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use rmm_server_core::Database;

/// Délai maximal de la vérification de la base par `/readyz`.
const DATABASE_CHECK_TIMEOUT: Duration = Duration::from_secs(2);

/// État observé par les sondes.
#[derive(Clone)]
pub struct Probes {
    inner: Arc<ProbeState>,
}

struct ProbeState {
    db: Database,
    agents_listening: AtomicBool,
}

impl std::fmt::Debug for Probes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Probes")
            .field(
                "agents_listening",
                &self.inner.agents_listening.load(Ordering::Relaxed),
            )
            .finish_non_exhaustive()
    }
}

impl Probes {
    pub fn new(db: Database) -> Self {
        Self {
            inner: Arc::new(ProbeState {
                db,
                agents_listening: AtomicBool::new(false),
            }),
        }
    }

    /// L'écouteur agents accepte des connexions (faux dès que l'arrêt est engagé).
    pub fn set_agents_listening(&self, listening: bool) {
        self.inner
            .agents_listening
            .store(listening, Ordering::Relaxed);
    }

    /// Routes des sondes.
    pub fn router(&self) -> Router {
        Router::new()
            .route("/healthz", get(liveness))
            .route("/readyz", get(readiness))
            .with_state(self.clone())
    }
}

async fn liveness() -> (StatusCode, &'static str) {
    (StatusCode::OK, "ok\n")
}

async fn readiness(State(probes): State<Probes>) -> (StatusCode, &'static str) {
    if !probes.inner.agents_listening.load(Ordering::Relaxed) {
        return (StatusCode::SERVICE_UNAVAILABLE, "écouteur agents fermé\n");
    }
    match tokio::time::timeout(DATABASE_CHECK_TIMEOUT, probes.inner.db.ping()).await {
        Ok(Ok(())) => (StatusCode::OK, "prêt\n"),
        Ok(Err(error)) => {
            tracing::warn!(%error, "sonde de disponibilité : la base ne répond pas");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "base de données indisponible\n",
            )
        }
        Err(_) => {
            tracing::warn!("sonde de disponibilité : la base ne répond pas dans le délai");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "base de données indisponible\n",
            )
        }
    }
}
