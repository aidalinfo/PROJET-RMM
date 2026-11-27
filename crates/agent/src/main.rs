//! Binaire `rmm-agent` de Linux et de macOS : assemble le cœur portable (`rmm_agent`) et la couche
//! système (`rmm_agent_linux`, ou `rmm_agent_macos` compilé pour macOS).
//!
//! ```text
//! rmm-agent install --server-url <wss://…> --pin <sha256> --enrollment-token-file <fichier|-> [--no-start]
//! rmm-agent uninstall [--purge]
//! rmm-agent run [--config <chemin>]
//! rmm-agent inventory
//! rmm-agent install-package --file <paquet> --sha256 <empreinte>
//! ```
//!
//! Sous macOS, `install` copie aussi le binaire et charge le démon launchd (pas de gestionnaire de
//! paquets), et le paquet de `install-package` est un `.pkg`.
//!
//! Le binaire Windows est `rmm-agent-windows` (`crates/agent-windows-host`), livré sous le nom
//! `rmm-agent.exe`. Sur un autre système, ce binaire sort en erreur.

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    linux_cli::main()
}

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    macos_cli::main()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() -> std::process::ExitCode {
    eprintln!(
        "rmm-agent : binaire réservé à Linux et macOS (l'agent Windows est rmm-agent-windows)"
    );
    std::process::ExitCode::FAILURE
}

#[cfg(target_os = "linux")]
mod linux_cli {
    use std::io::IsTerminal;
    use std::path::{Path, PathBuf};
    use std::process::ExitCode;
    use std::sync::Arc;

    use rmm_agent::download::Downloader;
    use rmm_agent::linux::LinuxPlatform;
    use rmm_agent::tls::PinnedConnector;
    use rmm_agent::{Agent, AgentConfig, FileKeyStore, config, platform};
    use rmm_agent_linux::UNIT_NAME;
    use rmm_agent_linux::install::{self, Command, Layout, ServiceState, Systemd, USAGE};
    use rmm_agent_linux::os_release::OsRelease;
    use rmm_protocol::package::InstallStatus;
    use tokio_util::sync::CancellationToken;

    pub fn main() -> ExitCode {
        let command = match install::parse_args(std::env::args().skip(1)) {
            Ok(command) => command,
            Err(error) => {
                eprintln!("{error}\n\n{USAGE}");
                return ExitCode::from(2);
            }
        };
        // Journal sur la sortie d'erreur (journald sous systemd) : la sortie standard reste aux
        // résultats (`inventory`).
        tracing_subscriber::fmt()
            .with_env_filter(
                tracing_subscriber::EnvFilter::try_from_default_env()
                    .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
            )
            .with_writer(std::io::stderr)
            .with_ansi(std::io::stderr().is_terminal())
            .init();

        let result = match command {
            Command::Help => {
                println!("{USAGE}");
                Ok(())
            }
            Command::Run { config } => run(config.unwrap_or_else(config::default_config_path)),
            Command::Install(options) => install_agent(&options),
            Command::Uninstall { purge } => uninstall_agent(purge),
            Command::Inventory => inventory(),
            Command::InstallPackage { file, sha256 } => install_package(&file, &sha256),
        };
        match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        }
    }

    fn install_agent(options: &install::InstallOptions) -> Result<(), String> {
        let state = install::require_root("install")
            .and_then(|()| install::install(options, &Layout::system(), &Systemd))
            .map_err(|error| format!("installation impossible : {error}"))?;
        match state {
            ServiceState::Started => {
                println!("agent installé ; service {UNIT_NAME} activé et démarré");
            }
            ServiceState::NotStarted => {
                println!(
                    "agent configuré ; service non démarré : systemctl enable --now {UNIT_NAME}"
                );
            }
            ServiceState::NoSystemd => {
                println!("agent configuré ; systemd absent : lancez « rmm-agent run » autrement");
            }
        }
        Ok(())
    }

    fn uninstall_agent(purge: bool) -> Result<(), String> {
        install::require_root("uninstall")
            .and_then(|()| install::uninstall(purge, &Layout::system(), &Systemd))
            .map_err(|error| format!("désinstallation impossible : {error}"))?;
        if purge {
            println!("agent désinstallé, identité supprimée");
        } else {
            println!("agent désinstallé (identité gardée : --purge pour la supprimer)");
        }
        Ok(())
    }

    fn run(config_path: PathBuf) -> Result<(), String> {
        let release = OsRelease::read();
        if !release.is_supported() {
            tracing::warn!(
                distribution = %release.pretty_name(),
                "distribution non supportée (voir docs/exploitation/agent-linux.md)"
            );
        }
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|error| format!("démarrage du moteur asynchrone impossible : {error}"))?;
        runtime.block_on(async move {
            let config = AgentConfig::load(&config_path).map_err(|error| error.to_string())?;
            // L'identité (S4) vit dans un répertoire 0700 au compte du service : un répertoire
            // préparé par un autre compte, ou un lien symbolique, est refusé.
            let state_dir = config.state_dir();
            rmm_agent_linux::fsutil::ensure_owned_dir(&state_dir, 0o700)
                .map_err(|error| error.to_string())?;
            let key_store = Arc::new(FileKeyStore::new(state_dir));
            // Paquets du lot 5 : téléchargés avec le même certificat épinglé que le canal de
            // contrôle.
            let connector = PinnedConnector::new(
                config.server_certificate_sha256,
                config.connection.connect_timeout(),
            )
            .map_err(|error| format!("configuration TLS : {error}"))?;
            let platform = LinuxPlatform::new()
                .map_err(|error| error.to_string())?
                .with_downloader(Downloader::new(connector, config.server_url.clone()));
            let agent = Agent::new(config_path, config, key_store, Arc::new(platform))
                .map_err(|error| error.to_string())?;

            let shutdown = CancellationToken::new();
            let signal_token = shutdown.clone();
            tokio::spawn(async move {
                wait_for_signal().await;
                tracing::info!("signal d'arrêt reçu");
                signal_token.cancel();
            });
            agent.run(shutdown).await;
            Ok(())
        })
    }

    fn inventory() -> Result<(), String> {
        let arch = platform::current_arch().ok_or("architecture inconnue du protocole")?;
        let inventory =
            rmm_agent_linux::inventory::collect(arch).map_err(|error| error.to_string())?;
        let json = serde_json::to_string_pretty(&inventory).map_err(|error| error.to_string())?;
        println!("{json}");
        Ok(())
    }

    fn install_package(file: &Path, sha256: &str) -> Result<(), String> {
        install::require_root("install-package").map_err(|error| error.to_string())?;
        let outcome = install::install_local_package(file, sha256)
            .map_err(|error| format!("installation du paquet impossible : {error}"))?;
        println!("{}", outcome.log_tail);
        println!(
            "état : {:?} ; code de retour : {:?} ; durée : {} ms",
            outcome.status,
            outcome.exit_code,
            outcome.duration.as_millis()
        );
        match outcome.status {
            InstallStatus::Succeeded { .. } => Ok(()),
            _ => Err("échec de l'installation du paquet".into()),
        }
    }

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

    fn log_signal_error(result: std::io::Result<()>) {
        if let Err(error) = result {
            tracing::error!(%error, "surveillance de Ctrl+C impossible");
        }
    }
}

#[cfg(target_os = "macos")]
mod macos_cli {
    use std::io::IsTerminal;
    use std::path::{Path, PathBuf};
    use std::process::ExitCode;
    use std::sync::{Arc, Mutex};

    use rmm_agent::download::Downloader;
    use rmm_agent::macos::MacosPlatform;
    use rmm_agent::tls::PinnedConnector;
    use rmm_agent::{Agent, AgentConfig, FileKeyStore, platform};
    use rmm_agent_macos::install::{self, Command, Layout, ServiceState, USAGE};
    use rmm_agent_macos::launchd::Launchd;
    use rmm_agent_macos::logfile::RotatingLog;
    use rmm_agent_macos::{LAUNCHD_LABEL, LOG_DIR_ENV};
    use rmm_protocol::package::InstallStatus;
    use tokio_util::sync::CancellationToken;

    pub fn main() -> ExitCode {
        let command = match install::parse_args(std::env::args().skip(1)) {
            Ok(command) => command,
            Err(error) => {
                eprintln!("{error}\n\n{USAGE}");
                return ExitCode::from(2);
            }
        };
        // Sous launchd (`run`, variable posée par le plist), journal dans un fichier borné ;
        // sinon sur la sortie d'erreur : la sortie standard reste aux résultats (`inventory`).
        let log_dir = match &command {
            Command::Run { .. } => std::env::var_os(LOG_DIR_ENV).map(PathBuf::from),
            _ => None,
        };
        init_logging(log_dir.as_deref());

        let result = match command {
            Command::Help => {
                println!("{USAGE}");
                Ok(())
            }
            Command::Run { config } => {
                run(config.unwrap_or_else(|| PathBuf::from(rmm_agent_macos::CONFIG_PATH)))
            }
            Command::Install(options) => install_agent(&options),
            Command::Uninstall { purge } => uninstall_agent(purge),
            Command::Inventory => inventory(),
            Command::InstallPackage { file, sha256 } => install_package(&file, &sha256),
        };
        match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                tracing::error!(%error, "arrêt sur erreur");
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        }
    }

    fn filter() -> tracing_subscriber::EnvFilter {
        tracing_subscriber::EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"))
    }

    fn init_logging(log_dir: Option<&Path>) {
        if let Some(dir) = log_dir {
            match RotatingLog::open(dir) {
                Ok(log) => {
                    tracing_subscriber::fmt()
                        .with_env_filter(filter())
                        .with_writer(Mutex::new(log))
                        .with_ansi(false)
                        .init();
                    return;
                }
                Err(error) => {
                    // Va dans `StandardErrorPath` du plist.
                    eprintln!("journal {} impossible : {error}", dir.display());
                }
            }
        }
        tracing_subscriber::fmt()
            .with_env_filter(filter())
            .with_writer(std::io::stderr)
            .with_ansi(std::io::stderr().is_terminal())
            .init();
    }

    fn install_agent(options: &install::InstallOptions) -> Result<(), String> {
        let exe = std::env::current_exe()
            .map_err(|error| format!("chemin du binaire en cours illisible : {error}"))?;
        let state = install::require_root("install")
            .and_then(|()| install::install(options, &Layout::system(), &exe, &Launchd))
            .map_err(|error| format!("installation impossible : {error}"))?;
        match state {
            ServiceState::Started => {
                println!("agent installé ; démon launchd {LAUNCHD_LABEL} chargé et démarré");
            }
            ServiceState::NotStarted => {
                println!(
                    "agent configuré ; démon non chargé : \
                     launchctl bootstrap system {}",
                    rmm_agent_macos::LAUNCHD_PLIST_PATH
                );
            }
            ServiceState::NoLaunchd => {
                println!("agent configuré ; launchd absent : lancez « rmm-agent run » autrement");
            }
        }
        Ok(())
    }

    fn uninstall_agent(purge: bool) -> Result<(), String> {
        install::require_root("uninstall")
            .and_then(|()| install::uninstall(purge, &Layout::system(), &Launchd))
            .map_err(|error| format!("désinstallation impossible : {error}"))?;
        if purge {
            println!("agent désinstallé, identité et journaux supprimés");
        } else {
            println!("agent désinstallé (identité gardée : --purge pour la supprimer)");
        }
        Ok(())
    }

    fn run(config_path: PathBuf) -> Result<(), String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|error| format!("démarrage du moteur asynchrone impossible : {error}"))?;
        runtime.block_on(async move {
            let config = AgentConfig::load(&config_path).map_err(|error| error.to_string())?;
            // L'identité (S4) vit dans un répertoire 0700 au compte du service : un répertoire
            // préparé par un autre compte, ou un lien symbolique, est refusé.
            let state_dir = config.state_dir();
            rmm_agent_macos::fsutil::ensure_owned_dir(&state_dir, 0o700)
                .map_err(|error| error.to_string())?;
            let key_store = Arc::new(FileKeyStore::new(state_dir));
            // Paquets du lot 5 : téléchargés avec le même certificat épinglé que le canal de
            // contrôle.
            let connector = PinnedConnector::new(
                config.server_certificate_sha256,
                config.connection.connect_timeout(),
            )
            .map_err(|error| format!("configuration TLS : {error}"))?;
            let platform = MacosPlatform::new()
                .map_err(|error| error.to_string())?
                .with_downloader(Downloader::new(connector, config.server_url.clone()));
            let agent = Agent::new(config_path, config, key_store, Arc::new(platform))
                .map_err(|error| error.to_string())?;

            let shutdown = CancellationToken::new();
            let signal_token = shutdown.clone();
            tokio::spawn(async move {
                wait_for_signal().await;
                tracing::info!("signal d'arrêt reçu");
                signal_token.cancel();
            });
            agent.run(shutdown).await;
            Ok(())
        })
    }

    fn inventory() -> Result<(), String> {
        let arch = platform::current_arch().ok_or("architecture inconnue du protocole")?;
        let inventory =
            rmm_agent_macos::inventory::collect(arch).map_err(|error| error.to_string())?;
        let json = serde_json::to_string_pretty(&inventory).map_err(|error| error.to_string())?;
        println!("{json}");
        Ok(())
    }

    fn install_package(file: &Path, sha256: &str) -> Result<(), String> {
        install::require_root("install-package").map_err(|error| error.to_string())?;
        let outcome = install::install_local_package(file, sha256)
            .map_err(|error| format!("installation du paquet impossible : {error}"))?;
        println!("{}", outcome.log_tail);
        println!(
            "état : {:?} ; code de retour : {:?} ; durée : {} ms",
            outcome.status,
            outcome.exit_code,
            outcome.duration.as_millis()
        );
        match outcome.status {
            InstallStatus::Succeeded { .. } => Ok(()),
            _ => Err("échec de l'installation du paquet".into()),
        }
    }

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

    fn log_signal_error(result: std::io::Result<()>) {
        if let Err(error) = result {
            tracing::error!(%error, "surveillance de Ctrl+C impossible");
        }
    }
}
