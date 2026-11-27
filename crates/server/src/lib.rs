//! Instance unique du serveur (N4) : un processus, deux écouteurs distincts (CDC §7.6, annexe C.1).
//!
//! - **Écouteur agents** (`RMM_AGENT_LISTEN`) : la passerelle `rmm-server-gateway`, TLS 1.3, ouvert
//!   à toute IP, chemin `/agent` seulement. Aucune route de la console.
//! - **Écouteur opérateur** (`RMM_OPERATOR_LISTEN`) : sondes de vivacité et de disponibilité (E5),
//!   et l'API de la console quand elle sera branchée ([`operator_router`]). Placé derrière le proxy
//!   inverse qui applique la liste d'IP (S14). Il n'expose aucun point d'entrée agent.
//!
//! Démarrage : configuration (E1), connexion à la base et migrations (E2), remise hors ligne des
//! machines, matériel cryptographique, puis les deux écouteurs. Arrêt propre sur signal : la
//! disponibilité passe à faux, les sessions d'agents sont fermées proprement, puis le processus
//! rend la main.

pub mod config;
pub mod probes;

use std::sync::Arc;

use axum::Router;
use rmm_server_core::Database;
use rmm_server_gateway::{Gateway, Hub, ServerIdentity, bind_listener};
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
}

/// Routes de l'écouteur opérateur.
///
/// L'API de la console (`rmm-server-api`) se branche ici, avec le registre des agents (`hub`)
/// pour donner des ordres ; tant qu'elle n'est pas livrée, l'écouteur ne sert que les sondes.
pub fn operator_router(probes: &Probes, hub: Arc<Hub>) -> Router {
    tracing::debug!(
        agents = hub.online_count(),
        "écouteur opérateur : sondes seulement (API de la console non branchée)"
    );
    probes.router()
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
    tracing::info!(
        certificate_sha256 = %identity.certificate_fingerprint_hex(),
        "empreinte du certificat de l'écouteur agents (à donner aux installeurs)"
    );
    let gateway = Gateway::new(db.clone(), identity, config.gateway)?;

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
    let router = operator_router(&probes, gateway.hub());
    let operator = tokio::spawn(
        axum::serve(operator_listener, router)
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
