//! Binaire `rmm-agent` de Linux et de macOS : assemble le cœur portable (`rmm_agent`) et la couche
//! système (`rmm_agent_linux`, ou `rmm_agent_macos` compilé pour macOS).
//!
//! ```text
//! rmm-agent install --server-url <wss://…> --pin <sha256> --enrollment-token-file <fichier|-> [--no-start]
//! rmm-agent uninstall [--purge]
//! rmm-agent run [--config <chemin>]
//! rmm-agent inventory
//! rmm-agent licences
//! rmm-agent install-package --file <paquet> --sha256 <empreinte>
//! ```
//!
//! Sous macOS, `install` copie aussi le binaire et charge le démon launchd (pas de gestionnaire de
//! paquets), et le paquet de `install-package` est un `.pkg`.
//!
//! Le binaire Windows est `rmm-agent-windows` (`crates/agent-windows-host`), livré sous le nom
//! `rmm-agent.exe`. Sur un autre système, ce binaire sort en erreur.

// Les tests peuvent `expect` (lint `expect_used` du workspace). Dispense portée par chaque crate
// (et non par un `clippy.toml`, que les chaînes de construction des binaires ne copient pas).
#![cfg_attr(test, allow(clippy::expect_used))]

/// Affiche la licence, les notices et le code source correspondant embarqués (issue #257) : sans
/// droits, sans connexion, sans journal ; la sortie standard rompue (`| head`) n'est pas une panique.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn print_licences() -> Result<(), String> {
    use std::io::Write;
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(rmm_agent::licences::full_text().as_bytes())
        .and_then(|()| stdout.flush())
        .map_err(|error| format!("écriture sur la sortie standard impossible : {error}"))
}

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
    use rmm_agent::{Agent, AgentConfig, FileKeyStore, config, platform, update};
    use rmm_agent_linux::UNIT_NAME;
    use rmm_agent_linux::install::{self, Command, Layout, ServiceState, Systemd, USAGE};
    use rmm_agent_linux::os_release::OsRelease;
    use rmm_protocol::package::InstallStatus;
    use tokio_util::sync::CancellationToken;

    /// Délai laissé aux fils de fond à l'arrêt du moteur asynchrone.
    const RUNTIME_SHUTDOWN: std::time::Duration = std::time::Duration::from_secs(5);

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
            Command::Licences => crate::print_licences(),
            Command::InstallPackage { file, sha256 } => install_package(&file, &sha256),
            // Assistant de bureau X11 : sortie standard réservée aux trames pour le service.
            Command::DesktopHelper => {
                rmm_agent_linux::desktop::helper::run_helper(std::io::stdin(), std::io::stdout())
                    .map_err(|error| error.to_string())
            }
            // Icône des sessions, sous le compte de l'utilisateur (ADR 0023) : entrée et sortie
            // standard réservées au service, journal sur la sortie d'erreur.
            Command::TrayHelper => {
                rmm_agent_linux::tray::helper::run_helper(std::io::stdin(), std::io::stdout())
            }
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
        let licences = rmm_agent::licences::files_with_marker();
        let state = install::require_root("install")
            .and_then(|()| install::install(options, &Layout::system(), &Systemd, &licences))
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

    /// Fait tourner l'agent, puis redémarre sur le binaire de démarrage si une mise à jour l'a
    /// demandé (bascule faite, ou retour arrière).
    fn run(config_path: PathBuf) -> Result<(), String> {
        // Après une mise à jour du binaire, les licences installées par `install` sont rafraîchies ;
        // jamais fatal (le service démarre quoi qu'il arrive).
        rmm_agent::licences::refresh_and_log(Path::new(rmm_agent_linux::LICENCES_DIR));
        let boot = std::env::current_exe()
            .map_err(|error| format!("chemin du binaire en cours illisible : {error}"))?;
        if run_agent(config_path, &boot)? {
            return Err(update::exec_boot(&boot).to_string());
        }
        Ok(())
    }

    fn run_agent(config_path: PathBuf, boot: &Path) -> Result<bool, String> {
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
        let result = runtime.block_on(async move {
            let config = AgentConfig::load(&config_path).map_err(|error| error.to_string())?;
            // L'identité (S4) vit dans un répertoire 0700 au compte du service : un répertoire
            // préparé par un autre compte, ou un lien symbolique, est refusé.
            let state_dir = config.state_dir();
            rmm_agent_linux::fsutil::ensure_owned_dir(&state_dir, 0o700)
                .map_err(|error| error.to_string())?;
            let key_store = Arc::new(FileKeyStore::new(state_dir.clone()));
            // Paquets du lot 5 : téléchargés avec le même certificat épinglé que le canal de
            // contrôle.
            let connector = PinnedConnector::new(
                config.server_certificate_sha256,
                config.connection.connect_timeout(),
            )
            .map_err(|error| format!("configuration TLS : {error}"))?;
            let downloader = Downloader::new(connector, config.server_url.clone());
            let platform = LinuxPlatform::new()
                .map_err(|error| error.to_string())?
                .with_downloader(downloader.clone());
            // Auto-mise à jour (mécanisme 7) : bascule à côté du binaire lancé par systemd.
            let updater =
                update::unix_updater(state_dir, &config_path, downloader, boot.to_owned());
            let agent = Agent::new(config_path, config, key_store, Arc::new(platform))
                .map_err(|error| error.to_string())?
                .with_probation_marker(update::probation_marker_from_env())
                .with_updater(updater);
            let restart = agent.restart_flag();

            let shutdown = CancellationToken::new();
            let signal_token = shutdown.clone();
            tokio::spawn(async move {
                wait_for_signal().await;
                tracing::info!("signal d'arrêt reçu");
                signal_token.cancel();
            });
            // Icône des sessions (ADR 0023) : arrêtée avec l'agent, y compris avant un redémarrage
            // sur une mise à jour.
            let tray_stop = shutdown.child_token();
            let tray = tokio::spawn(rmm_agent::tray::run(
                Arc::new(rmm_agent::linux_tray::LinuxTray::new()),
                agent.activity(),
                agent.connection(),
                tray_stop.clone(),
            ));
            agent.run(shutdown).await;
            tray_stop.cancel();
            if let Err(error) = tray.await {
                tracing::debug!(%error, "icône des sessions interrompue");
            }
            Ok(restart.is_requested())
        });
        // Fils de fond éventuels (lectures bloquantes) : ne pas retarder le redémarrage.
        runtime.shutdown_timeout(RUNTIME_SHUTDOWN);
        result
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
    use rmm_agent::{Agent, AgentConfig, FileKeyStore, platform, update};
    use rmm_agent_macos::install::{self, Command, Layout, ServiceState, USAGE};
    use rmm_agent_macos::launchd::Launchd;
    use rmm_agent_macos::logfile::RotatingLog;
    use rmm_agent_macos::{LAUNCHD_LABEL, LOG_DIR_ENV};
    use rmm_protocol::package::InstallStatus;
    use tokio_util::sync::CancellationToken;

    /// Délai laissé aux fils de fond à l'arrêt du moteur asynchrone.
    const RUNTIME_SHUTDOWN: std::time::Duration = std::time::Duration::from_secs(5);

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
            Command::Licences => crate::print_licences(),
            Command::InstallPackage { file, sha256 } => install_package(&file, &sha256),
            // Assistant de bureau distant, dans la session de l'utilisateur : sortie standard
            // réservée aux trames pour le démon, journal sur la sortie d'erreur.
            Command::DesktopHelper => {
                rmm_agent_macos::desktop::helper::run_helper(std::io::stdin(), std::io::stdout())
                    .map_err(|error| error.to_string())
            }
            // Icône de la barre des menus, dans la session de l'utilisateur (ADR 0021) : entrée et
            // sortie standard réservées au démon, journal sur la sortie d'erreur.
            Command::MenubarHelper => {
                rmm_agent_macos::menubar::helper::run_helper(std::io::stdin(), std::io::stdout())
            }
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
        let licences = rmm_agent::licences::files_with_marker();
        let state = install::require_root("install")
            .and_then(|()| install::install(options, &Layout::system(), &exe, &Launchd, &licences))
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

    /// Fait tourner l'agent, puis redémarre sur le binaire de démarrage si une mise à jour l'a
    /// demandé (bascule faite, ou retour arrière).
    fn run(config_path: PathBuf) -> Result<(), String> {
        // Après une mise à jour du binaire, les licences installées par `install` sont rafraîchies ;
        // jamais fatal (le service démarre quoi qu'il arrive).
        rmm_agent::licences::refresh_and_log(Path::new(rmm_agent_macos::LICENCES_DIR));
        let boot = std::env::current_exe()
            .map_err(|error| format!("chemin du binaire en cours illisible : {error}"))?;
        if run_agent(config_path, &boot)? {
            return Err(update::exec_boot(&boot).to_string());
        }
        Ok(())
    }

    fn run_agent(config_path: PathBuf, boot: &Path) -> Result<bool, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|error| format!("démarrage du moteur asynchrone impossible : {error}"))?;
        let result = runtime.block_on(async move {
            let config = AgentConfig::load(&config_path).map_err(|error| error.to_string())?;
            // L'identité (S4) vit dans un répertoire 0700 au compte du service : un répertoire
            // préparé par un autre compte, ou un lien symbolique, est refusé.
            let state_dir = config.state_dir();
            rmm_agent_macos::fsutil::ensure_owned_dir(&state_dir, 0o700)
                .map_err(|error| error.to_string())?;
            repair_helper_access();
            let key_store = Arc::new(FileKeyStore::new(state_dir.clone()));
            // Paquets du lot 5 : téléchargés avec le même certificat épinglé que le canal de
            // contrôle.
            let connector = PinnedConnector::new(
                config.server_certificate_sha256,
                config.connection.connect_timeout(),
            )
            .map_err(|error| format!("configuration TLS : {error}"))?;
            let downloader = Downloader::new(connector, config.server_url.clone());
            let platform = MacosPlatform::new()
                .map_err(|error| error.to_string())?
                .with_downloader(downloader.clone());
            // Auto-mise à jour (mécanisme 7) : bascule à côté du binaire lancé par launchd.
            let updater =
                update::unix_updater(state_dir, &config_path, downloader, boot.to_owned());
            let agent = Agent::new(config_path, config, key_store, Arc::new(platform))
                .map_err(|error| error.to_string())?
                .with_probation_marker(update::probation_marker_from_env())
                .with_updater(updater);
            let restart = agent.restart_flag();

            let shutdown = CancellationToken::new();
            let signal_token = shutdown.clone();
            tokio::spawn(async move {
                wait_for_signal().await;
                tracing::info!("signal d'arrêt reçu");
                signal_token.cancel();
            });
            // Icône de la barre des menus (ADR 0021) : arrêtée avec l'agent, y compris avant un
            // redémarrage sur une mise à jour.
            let menubar_stop = shutdown.child_token();
            let menubar = tokio::spawn(rmm_agent::tray::run(
                Arc::new(rmm_agent::macos_menubar::MacosTray),
                agent.activity(),
                agent.connection(),
                menubar_stop.clone(),
            ));
            agent.run(shutdown).await;
            menubar_stop.cancel();
            if let Err(error) = menubar.await {
                tracing::debug!(%error, "icône de la barre des menus interrompue");
            }
            Ok(restart.is_requested())
        });
        // Fils de fond éventuels (lectures bloquantes) : ne pas retarder le redémarrage.
        runtime.shutdown_timeout(RUNTIME_SHUTDOWN);
        result
    }

    /// Postes installés en 0.2.0 et avant (recette M2) : le répertoire de l'agent et `bin/` étaient
    /// en 0700, l'assistant de bureau (compte de l'utilisateur) ne pouvait pas exécuter le binaire.
    /// Le démon (root) ajoute les bits manquants à chaque démarrage, donc aussi après une mise à
    /// jour (qui redémarre par `run`), et le journalise quand il change quelque chose. Jamais
    /// bloquant : seul le bureau distant en dépend.
    fn repair_helper_access() {
        match Layout::system().repair_helper_access() {
            Ok(widened) => {
                for change in widened {
                    tracing::info!(
                        path = %change.path.display(),
                        before = %format!("{:04o}", change.before),
                        after = %format!("{:04o}", change.after),
                        "droits corrigés : binaire de l'agent exécutable par l'utilisateur de la console (assistant de bureau)"
                    );
                }
            }
            Err(error) => tracing::warn!(
                %error,
                "droits du répertoire de l'agent non corrigés : le bureau distant sera refusé (helper_launch_failed)"
            ),
        }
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
