//! Caches JWKS du processus (ADR 0040) : un vérificateur par destinataire de jetons (`api`, et `mcp`
//! quand le serveur MCP est monté), chacun avec son cache.
//!
//! `SIGHUP` les invalide **tous** : clés oubliées sur-le-champ, puis relues auprès de la console. C'est
//! le geste de révocation d'urgence (docs/exploitation/cles-de-jetons.md) ; ni les agents ni les
//! sessions du relais ne sont coupés. Le signal ne passe par aucun écouteur : il ne dépend pas de la
//! clé compromise.

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use rmm_server_auth::{AuthError, HttpJwksFetcher, JwksVerifier, VerifierConfig};
use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::config::ApiSettings;

/// Délai d'attente d'une lecture du JWKS.
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);

type ConsoleVerifier = JwksVerifier<HttpJwksFetcher>;

/// Vérificateurs du processus, par nom (étiquette `verifier` des métriques).
#[derive(Debug, Clone, Default)]
pub struct JwksCaches(Vec<(&'static str, Arc<ConsoleVerifier>)>);

impl JwksCaches {
    /// Construit et retient un vérificateur du JWKS de la console.
    pub(crate) fn add(
        &mut self,
        name: &'static str,
        settings: &ApiSettings,
        issuer: &str,
        audience: &str,
    ) -> Result<Arc<ConsoleVerifier>, AuthError> {
        let fetcher =
            HttpJwksFetcher::new(&settings.jwks_url, FETCH_TIMEOUT, settings.jwks_allow_http)?;
        let mut config = VerifierConfig::new(issuer, audience);
        config.max_stale_age = settings.jwks_max_stale;
        let verifier = Arc::new(JwksVerifier::new(fetcher, config));
        self.0.push((name, Arc::clone(&verifier)));
        Ok(verifier)
    }

    /// Invalide tous les caches à la fois : aucun n'attend la relecture d'un autre.
    async fn invalidate_all(self) {
        let mut tasks = JoinSet::new();
        for (name, verifier) in self.0 {
            tasks.spawn(async move { (name, verifier.invalidate().await) });
        }
        while let Some(done) = tasks.join_next().await {
            match done {
                Ok((verifier, Ok(()))) => {
                    tracing::info!(verifier, "JWKS relu après invalidation");
                }
                Ok((verifier, Err(error))) => tracing::error!(
                    verifier,
                    reason = error.kind(),
                    "JWKS non relu après invalidation : jetons refusés jusqu'à sa relecture"
                ),
                Err(error) => tracing::error!(%error, "invalidation du JWKS interrompue"),
            }
        }
    }

    /// Métriques au format texte de Prometheus : ni clé, ni `kid`, ni jeton.
    pub(crate) fn render(&self) -> String {
        let status: Vec<_> = self.0.iter().map(|(name, v)| (name, v.status())).collect();
        let mut out = String::new();
        if status.is_empty() {
            return out;
        }
        let mut gauge = |name: &str, help: &str, values: Vec<u64>| {
            out.push_str(&format!("# HELP {name} {help}\n# TYPE {name} gauge\n"));
            for ((verifier, _), value) in status.iter().zip(values) {
                out.push_str(&format!("{name}{{verifier=\"{verifier}\"}} {value}\n"));
            }
        };
        gauge(
            "rmm_jwks_last_success_timestamp_seconds",
            "Dernier rafraichissement reussi du JWKS (epoch), 0 si aucun.",
            status
                .iter()
                .map(|(_, s)| {
                    s.last_success_at
                        .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_secs())
                })
                .collect(),
        );
        gauge(
            "rmm_jwks_degraded",
            "1 si le dernier rafraichissement du JWKS a echoue.",
            status.iter().map(|(_, s)| u64::from(s.degraded)).collect(),
        );
        gauge(
            "rmm_jwks_usable",
            "1 si des cles assez recentes sont en cache.",
            status.iter().map(|(_, s)| u64::from(s.usable)).collect(),
        );
        let name = "rmm_jwks_refreshes_total";
        out.push_str(&format!(
            "# HELP {name} Rafraichissements du JWKS.\n# TYPE {name} counter\n"
        ));
        for (verifier, s) in &status {
            for (result, count) in [("ok", s.refreshes_ok), ("error", s.refreshes_failed)] {
                out.push_str(&format!(
                    "{name}{{verifier=\"{verifier}\",result=\"{result}\"}} {count}\n"
                ));
            }
        }
        out
    }
}

/// S'abonne à `SIGHUP`. À appeler tôt : sans abonnement, le signal arrêterait le processus.
pub(crate) fn hangup_signal() -> Option<Signal> {
    match signal(SignalKind::hangup()) {
        Ok(hangup) => Some(hangup),
        Err(error) => {
            tracing::error!(%error, "SIGHUP non surveillé : pas de révocation à chaud des clés");
            None
        }
    }
}

/// Invalide les caches à chaque `SIGHUP`, jusqu'à l'arrêt.
pub(crate) async fn invalidate_on_hangup(
    hangup: Option<Signal>,
    caches: JwksCaches,
    shutdown: CancellationToken,
) {
    let Some(mut hangup) = hangup else { return };
    // Une tâche par signal : un second signal n'attend pas une relecture lente du premier.
    let mut running = JoinSet::new();
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return,
            received = hangup.recv() => {
                if received.is_none() {
                    return;
                }
                tracing::warn!("SIGHUP reçu : clés de vérification des jetons oubliées, JWKS à relire");
                running.spawn(caches.clone().invalidate_all());
            }
            Some(_) = running.join_next(), if !running.is_empty() => {}
        }
    }
}
