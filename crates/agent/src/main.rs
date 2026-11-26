//! Binaire `rmm-agent` : exécution au premier plan.
//!
//! ```text
//! rmm-agent run [--config <chemin>]
//! ```
//!
//! Le mode service Windows est ajouté par `agent-windows`, qui réutilise la bibliothèque.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use rmm_agent::{Agent, AgentConfig, FileKeyStore, config};
use tokio_util::sync::CancellationToken;

const USAGE: &str = "usage : rmm-agent run [--config <chemin>]";

enum Cli {
    Run { config: PathBuf },
    Help,
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Cli, String> {
    let mut command = None;
    let mut config_path = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" | "help" => return Ok(Cli::Help),
            "--config" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--config attend un chemin".to_owned())?;
                config_path = Some(PathBuf::from(value));
            }
            "run" if command.is_none() => command = Some("run"),
            other => match other.strip_prefix("--config=") {
                Some(path) => config_path = Some(PathBuf::from(path)),
                None => return Err(format!("argument inconnu : {other}")),
            },
        }
    }
    match command {
        Some(_) => Ok(Cli::Run {
            config: config_path.unwrap_or_else(config::default_config_path),
        }),
        None => Err("commande attendue".to_owned()),
    }
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let config_path = match parse_args(std::env::args().skip(1)) {
        Ok(Cli::Run { config }) => config,
        Ok(Cli::Help) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("{error}\n{USAGE}");
            return ExitCode::from(2);
        }
    };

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
    match runtime.block_on(run(config_path)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "arrêt sur erreur");
            ExitCode::FAILURE
        }
    }
}

async fn run(config_path: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let config = AgentConfig::load(&config_path)?;
    let key_store = Arc::new(FileKeyStore::new(config.state_dir()));
    let platform = platform()?;
    let agent = Agent::new(config_path, config, key_store, platform)?;

    let shutdown = CancellationToken::new();
    let signal_token = shutdown.clone();
    tokio::spawn(async move {
        wait_for_signal().await;
        tracing::info!("signal d'arrêt reçu");
        signal_token.cancel();
    });
    agent.run(shutdown).await;
    Ok(())
}

#[cfg(target_os = "linux")]
fn platform() -> Result<Arc<dyn rmm_agent::Platform>, Box<dyn std::error::Error>> {
    Ok(Arc::new(rmm_agent::linux::LinuxPlatform::new()?))
}

#[cfg(not(target_os = "linux"))]
fn platform() -> Result<Arc<dyn rmm_agent::Platform>, Box<dyn std::error::Error>> {
    Err("aucune plateforme intégrée à ce binaire pour ce système".into())
}

#[cfg(unix)]
async fn wait_for_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    match signal(SignalKind::terminate()) {
        Ok(mut terminate) => {
            tokio::select! {
                result = tokio::signal::ctrl_c() => log_signal_error(result),
                _ = terminate.recv() => {}
            }
        }
        Err(error) => {
            tracing::warn!(%error, "SIGTERM non surveillé");
            log_signal_error(tokio::signal::ctrl_c().await);
        }
    }
}

#[cfg(not(unix))]
async fn wait_for_signal() {
    log_signal_error(tokio::signal::ctrl_c().await);
}

fn log_signal_error(result: std::io::Result<()>) {
    if let Err(error) = result {
        tracing::error!(%error, "surveillance de Ctrl+C impossible");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn run_prend_le_chemin_de_configuration() {
        match parse_args(args(&["run", "--config", "/tmp/a.toml"])) {
            Ok(Cli::Run { config }) => assert_eq!(config, PathBuf::from("/tmp/a.toml")),
            _ => panic!("run attendu"),
        }
        match parse_args(args(&["--config=/tmp/b.toml", "run"])) {
            Ok(Cli::Run { config }) => assert_eq!(config, PathBuf::from("/tmp/b.toml")),
            _ => panic!("run attendu"),
        }
        match parse_args(args(&["run"])) {
            Ok(Cli::Run { config }) => assert_eq!(config, config::default_config_path()),
            _ => panic!("run attendu"),
        }
    }

    #[test]
    fn les_arguments_invalides_sont_refuses() {
        assert!(parse_args(args(&[])).is_err());
        assert!(parse_args(args(&["run", "--config"])).is_err());
        assert!(parse_args(args(&["run", "--jeton", "x"])).is_err());
        assert!(matches!(parse_args(args(&["--help"])), Ok(Cli::Help)));
    }
}
