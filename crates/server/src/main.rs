//! `rmm-server` : instance unique du serveur.
//!
//! ```text
//! rmm-server [serve]          démarre le serveur (configuration par variables d'environnement)
//! rmm-server cert-fingerprint affiche l'empreinte SHA-256 du certificat de l'écouteur agents
//! ```

use std::process::ExitCode;

use rmm_server::config::{self, AppConfig};
use rmm_server_gateway::ServerIdentity;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::EnvFilter;

const USAGE: &str = "usage : rmm-server [serve | cert-fingerprint]

  serve             démarre le serveur (défaut) ; configuration par variables d'environnement
  cert-fingerprint  affiche l'empreinte SHA-256 du certificat de l'écouteur agents, à donner aux
                    installeurs (le certificat et la clé d'identité sont créés s'ils manquent)
";

fn main() -> ExitCode {
    let command = std::env::args().nth(1);
    match command.as_deref() {
        None | Some("serve") => serve(),
        Some("cert-fingerprint") => cert_fingerprint(),
        Some("-h" | "--help" | "help") => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("commande inconnue : {other}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn cert_fingerprint() -> ExitCode {
    let files = match config::identity_from_lookup(&|name: &str| std::env::var(name).ok()) {
        Ok(files) => files,
        Err(error) => {
            eprintln!("configuration invalide : {error}");
            return ExitCode::FAILURE;
        }
    };
    match ServerIdentity::load_or_create(&files) {
        Ok(identity) => {
            println!("{}", identity.certificate_fingerprint_hex());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("matériel cryptographique : {error}");
            ExitCode::FAILURE
        }
    }
}

fn serve() -> ExitCode {
    let config = match AppConfig::from_env() {
        Ok(config) => config,
        Err(error) => {
            eprintln!("configuration invalide : {error}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(error) = init_logging(&config.log) {
        eprintln!("RMM_LOG invalide : {error}");
        return ExitCode::FAILURE;
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(%error, "démarrage du moteur asynchrone impossible");
            return ExitCode::FAILURE;
        }
    };
    runtime.block_on(async {
        let shutdown = CancellationToken::new();
        tokio::spawn(stop_on_signal(shutdown.clone()));
        match rmm_server::run(config, shutdown).await {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                tracing::error!(%error, "arrêt du serveur sur erreur");
                ExitCode::FAILURE
            }
        }
    })
}

/// Journaux structurés JSON sur la sortie standard (E4), niveau selon `RMM_LOG`.
fn init_logging(filter: &str) -> Result<(), String> {
    let filter = EnvFilter::try_new(filter).map_err(|error| error.to_string())?;
    tracing_subscriber::fmt()
        .json()
        .with_current_span(false)
        .with_span_list(false)
        .with_env_filter(filter)
        .try_init()
        .map_err(|error| error.to_string())
}

/// Annule `shutdown` à la réception de SIGTERM ou SIGINT.
async fn stop_on_signal(shutdown: CancellationToken) {
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                tracing::warn!(%error, "SIGTERM non surveillé");
                std::future::pending::<()>().await;
            }
        }
    };
    tokio::select! {
        result = tokio::signal::ctrl_c() => {
            if let Err(error) = result {
                tracing::warn!(%error, "SIGINT non surveillé");
                std::future::pending::<()>().await;
            }
        }
        () = terminate => {}
    }
    tracing::info!("signal d'arrêt reçu : arrêt propre");
    shutdown.cancel();
}
