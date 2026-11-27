//! Instance unique du serveur (N4) : un processus, deux écouteurs distincts (CDC §7.6, annexe C.1).
//!
//! - **Écouteur agents** (`RMM_AGENT_LISTEN`) : la passerelle `rmm-server-gateway`, TLS 1.3, ouvert
//!   à toute IP, chemin `/agent` seulement. Aucune route de la console.
//! - **Écouteur opérateur** (`RMM_OPERATOR_LISTEN`) : sondes de vivacité et de disponibilité (E5),
//!   et l'API de la console sous `/api/v1` ([`operator_router`]), **jambe spectateur du relais
//!   comprise** (terminal interactif). Placé derrière le proxy inverse qui applique la liste d'IP
//!   (S14) ; l'API l'applique une seconde fois. Il n'expose aucun point d'entrée agent.
//! - **Écouteur de la jambe agent du relais** (`RMM_RELAY_LISTEN`) : plan agent, ouvert à toute IP,
//!   TLS 1.3 avec le même certificat que l'écouteur agents (épinglé par les agents), chemin
//!   `/relay` seulement (`rmm-server-relay`).
//! - **Écouteur du dépôt des binaires** (`RMM_PACKAGES_LISTEN`) : plan agent, ouvert à toute IP,
//!   TLS 1.3 avec le même certificat, chemin `/packages/…` seulement, jeton lié à une installation
//!   (`rmm-server-tasks`, lot 5).
//!
//! Le **planificateur** des déploiements (`rmm-server-tasks`) tourne dans le même processus.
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
use rmm_server_api::{ApiConfig, ApiState, PackageRepository};
use rmm_server_auth::{HttpJwksFetcher, JwksVerifier, VerifierConfig};
use rmm_server_core::Database;
use rmm_server_core::store::PackageStore;
use rmm_server_gateway::{
    Gateway, IdentityFiles, ServerIdentity, TLS_CERT_FILE, TLS_KEY_FILE, bind_listener,
};
use rmm_server_relay::{Relay, RelayConfig};
use rmm_server_tasks::{ArtifactService, Scheduler, SystemClock, Throttle};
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
    #[error("relais : {0}")]
    Relay(#[from] rmm_server_relay::ConfigError),
    #[error("certificat de l'écouteur de la jambe agent : {0}")]
    RelayTls(#[from] rmm_server_relay::TlsError),
    #[error(
        "l'écouteur de la jambe agent ne présenterait pas le certificat épinglé par les agents"
    )]
    RelayCertificate,
    #[error("tâche de l'écouteur de la jambe agent interrompue")]
    RelayTask,
    #[error("dépôt des paquets ({path}) : {source}")]
    PackageStore {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("tâche du planificateur ou du dépôt des binaires interrompue")]
    TasksTask,
}

/// Fichiers PEM du certificat de l'écouteur agents (fourni ou généré dans le répertoire de
/// données), repris par l'écouteur de la jambe agent du relais.
fn agent_tls_files(identity: &IdentityFiles) -> (std::path::PathBuf, std::path::PathBuf) {
    match &identity.provided_tls {
        Some((cert, key)) => (cert.clone(), key.clone()),
        None => (
            identity.data_dir.join(TLS_CERT_FILE),
            identity.data_dir.join(TLS_KEY_FILE),
        ),
    }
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
    let gateway = Gateway::new(db.clone(), Arc::clone(&identity), config.gateway)?;

    // Relais : la jambe agent sur son écouteur du plan agent, avec le certificat épinglé.
    let relay_url = match &config.relay_public_url {
        Some(url) => url.clone(),
        None => {
            tracing::warn!(
                "RMM_RELAY_PUBLIC_URL et RMM_AGENT_PUBLIC_URL absents : les agents ne sauront pas \
                 joindre le relais (terminal interactif indisponible)"
            );
            rmm_server_relay::AGENT_LEG_PATH.to_owned()
        }
    };
    let relay = Relay::new(
        Arc::new(db.clone()),
        gateway.hub(),
        RelayConfig {
            agent_leg_url: relay_url,
            ..RelayConfig::default()
        },
    )?;
    let (cert_path, key_path) = agent_tls_files(&config.identity);
    if rmm_server_relay::leaf_fingerprint(&cert_path)? != identity.certificate_sha256() {
        return Err(RunError::RelayCertificate);
    }
    let relay_tls = rmm_server_relay::tls_from_pem_files(&cert_path, &key_path)?;
    // Même certificat pour le dépôt des binaires : l'agent l'épingle aussi.
    let packages_tls = rmm_server_relay::tls_from_pem_files(&cert_path, &key_path)?;
    let store =
        PackageStore::open(&config.packages.dir).map_err(|source| RunError::PackageStore {
            path: config.packages.dir.clone(),
            source,
        })?;
    if config.packages.public_url.is_none() {
        tracing::warn!(
            "RMM_PACKAGES_PUBLIC_URL et RMM_AGENT_PUBLIC_URL absents : les agents ne sauront pas \
             télécharger les paquets MSI et EXE (les déploiements winget et de correctifs restent \
             possibles)"
        );
    }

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
            Some(
                ApiState::new(
                    db.clone(),
                    Arc::new(verifier),
                    gateway.hub(),
                    config.core.trusted_proxies.clone(),
                    api_config,
                )
                .with_relay(relay.clone())
                .with_packages(PackageRepository {
                    store: store.clone(),
                    max_file_bytes: config.packages.max_file_bytes,
                    quota_bytes: config.packages.quota_bytes,
                }),
            )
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
    let relay_listener = bind_listener(config.relay_listen).map_err(|source| RunError::Listen {
        what: "jambe agent du relais",
        addr: config.relay_listen,
        source,
    })?;
    let relay_task = {
        let relay = relay.clone();
        let shutdown = shutdown.clone();
        tokio::spawn(async move {
            relay
                .serve_agent_listener(relay_listener, relay_tls, shutdown)
                .await;
        })
    };

    // Planificateur des déploiements et dépôt des binaires (lot 5).
    let clock = Arc::new(SystemClock);
    let scheduler = Arc::new(Scheduler::new(
        db.clone(),
        gateway.hub(),
        clock.clone(),
        config.scheduler.clone(),
    ));
    let scheduler_task = tokio::spawn(Arc::clone(&scheduler).run(shutdown.clone()));
    let packages_listener =
        bind_listener(config.packages_listen).map_err(|source| RunError::Listen {
            what: "dépôt des binaires",
            addr: config.packages_listen,
            source,
        })?;
    let artifacts = rmm_server_tasks::artifact_router(Arc::new(ArtifactService::new(
        db.clone(),
        store,
        Arc::new(Throttle::new(config.packages.download_rate)),
        clock,
    )));
    let packages_task = tokio::spawn(rmm_server_tasks::serve_tls(
        packages_listener,
        packages_tls,
        artifacts,
        shutdown.clone(),
    ));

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

    // L'écouteur agents ne s'arrête que sur `shutdown` ; l'écouteur opérateur et celui de la
    // jambe agent suivent (les sessions du relais reçoivent une fin propre).
    shutdown.cancel();
    match operator.await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => return Err(RunError::Operator(error)),
        Err(_) => return Err(RunError::OperatorTask),
    }
    if relay_task.await.is_err() {
        return Err(RunError::RelayTask);
    }
    if scheduler_task.await.is_err() || packages_task.await.is_err() {
        return Err(RunError::TasksTask);
    }
    tracing::info!("serveur arrêté");
    Ok(())
}
