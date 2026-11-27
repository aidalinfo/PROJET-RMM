//! Instance unique du serveur (N4) : un processus, deux écouteurs distincts (CDC §7.6, annexe C.1).
//!
//! - **Écouteur agents** (`RMM_AGENT_LISTEN`) : la passerelle `rmm-server-gateway`, TLS 1.3, ouvert
//!   à toute IP, chemin `/agent` seulement. Aucune route de la console.
//! - **Écouteur opérateur** (`RMM_OPERATOR_LISTEN`) : sondes de vivacité et de disponibilité (E5),
//!   et l'API de la console sous `/api/v1` ([`operator_router`]). Placé derrière le proxy inverse
//!   qui applique la liste d'IP (S14) ; l'API l'applique une seconde fois. Il n'expose aucun point
//!   d'entrée agent.
//!
//! Démarrage : configuration (E1), connexion à la base et migrations (E2), remise hors ligne des
//! machines, matériel cryptographique, puis les deux écouteurs. Arrêt propre sur signal : la
//! disponibilité passe à faux, les sessions d'agents sont fermées proprement, puis le processus
//! rend la main.

pub mod config;
pub mod probes;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use rmm_server_api::{ApiConfig, ApiState};
use rmm_server_auth::{HttpJwksFetcher, JwksVerifier, VerifierConfig};
use rmm_server_core::Database;
use rmm_server_gateway::{Gateway, ServerIdentity, bind_listener};
use tokio_util::sync::CancellationToken;

use crate::config::AppConfig;
use crate::probes::Probes;

/// Démarrage impossible ou arrêt sur erreur.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("base de données : {0}")]
    Database(#[from] rmm_server_core::Error),
    #[error("matériel cryptographique : {0}")]
    Identity(#[from] rmm_server_gateway::IdentityError),
    #[error("passerelle : {0}")]
    Gateway(#[from] rmm_server_gateway::GatewayError),
    #[error("écouteur {what} ({addr}) : {source}")]
    Listen {
        what: &'static str,
        addr: std::net::SocketAddr,
        #[source]
        source: std::io::Error,
    },
    #[error("écouteur opérateur : {0}")]
    Operator(std::io::Error),
    #[error("tâche de l'écouteur opérateur interrompue")]
    OperatorTask,
    #[error("JWKS de la console : {0}")]
    Jwks(#[from] rmm_server_auth::AuthError),
}

/// Routes de l'écouteur opérateur : sondes, et l'API de la console sous `/api/v1` si elle est
/// configurée.
///
/// À servir avec `into_make_service_with_connect_info::<SocketAddr>()` : l'API lit l'adresse du
/// pair pour appliquer la liste d'IP de l'organisation (S14) et refuse toute requête sans elle.
pub fn operator_router(probes: &Probes, api: Option<ApiState>) -> Router {
    match api {
        Some(state) => probes
            .router()
            .nest("/api/v1", rmm_server_api::router(state)),
        None => probes.router(),
    }
}

/// Fait tourner l'instance jusqu'à l'annulation de `shutdown`.
pub async fn run(config: AppConfig, shutdown: CancellationToken) -> Result<(), RunError> {
    config.core.log_summary();
    let db = Database::connect(&config.core.database).await?;
    tracing::info!("base de données prête, migrations appliquées");
    let reset = db.mark_all_machines_offline().await?;
    tracing::info!(
        machines = reset,
        "états de connexion d'avant le démarrage effacés"
    );

    let identity = Arc::new(ServerIdentity::load_or_create(&config.identity)?);
    let fingerprint = identity.certificate_fingerprint_hex();
    tracing::info!(
        certificate_sha256 = %fingerprint,
        "empreinte du certificat de l'écouteur agents (à donner aux installeurs)"
    );
    let gateway = Gateway::new(db.clone(), identity, config.gateway)?;

    let api = match &config.api {
        Some(settings) => {
            let fetcher = HttpJwksFetcher::new(&settings.jwks_url, Duration::from_secs(10))?;
            let verifier = JwksVerifier::new(
                fetcher,
                VerifierConfig::new(&settings.issuer, &settings.audience),
            );
            let api_config = ApiConfig {
                agent_url: settings.agent_public_url.clone(),
                server_cert_fingerprint: Some(fingerprint),
                ..ApiConfig::default()
            };
            tracing::info!("API de la console montée sous /api/v1");
            Some(ApiState::new(
                db.clone(),
                Arc::new(verifier),
                gateway.hub(),
                config.core.trusted_proxies.clone(),
                api_config,
            ))
        }
        None => {
            tracing::warn!("RMM_CONSOLE_JWKS_URL absent : API de la console non montée");
            None
        }
    };

    let agent_listener = bind_listener(config.agent_listen).map_err(|source| RunError::Listen {
        what: "agents",
        addr: config.agent_listen,
        source,
    })?;
    let operator_listener =
        bind_listener(config.operator_listen).map_err(|source| RunError::Listen {
            what: "opérateur",
            addr: config.operator_listen,
            source,
        })?;
    tracing::info!(addr = %config.operator_listen, "écouteur opérateur ouvert");

    let probes = Probes::new(db);
    let router = operator_router(&probes, api);
    let operator = tokio::spawn(
        axum::serve(
            operator_listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(shutdown.clone().cancelled_owned())
        .into_future(),
    );

    probes.set_agents_listening(true);
    gateway.serve(agent_listener, shutdown.clone()).await;
    probes.set_agents_listening(false);

    // L'écouteur agents ne s'arrête que sur `shutdown` ; l'écouteur opérateur suit.
    shutdown.cancel();
    match operator.await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => return Err(RunError::Operator(error)),
        Err(_) => return Err(RunError::OperatorTask),
    }
    tracing::info!("serveur arrêté");
    Ok(())
}
