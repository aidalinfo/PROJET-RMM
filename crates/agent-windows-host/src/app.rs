//! Commandes du binaire : service, premier plan, installation, désinstallation.

use std::fs::OpenOptions;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use rmm_agent::download::Downloader;
use rmm_agent::tls::PinnedConnector;
use rmm_agent::{Agent, AgentConfig, config, update};
use rmm_agent_windows::install::{self, Command, USAGE};
use rmm_agent_windows::keystore::ensure_private_dir;
use rmm_agent_windows::service::{self, StopSignal};
use tokio_util::sync::CancellationToken;

use crate::keystore::DpapiKeyStore;
use crate::platform::WindowsPlatform;

/// Journal du service : `C:\ProgramData\rmm\logs\agent.log` (le service n'a pas de console).
const LOG_DIR: &str = "logs";
const LOG_FILE: &str = "agent.log";
/// Journal du processus assistant du bureau distant.
const HELPER_LOG_FILE: &str = "desktop-helper.log";
/// Journal d'un nouvel agent en période d'essai (lancé par l'ancien, sans console).
const PROBATION_LOG_FILE: &str = "agent-probation.log";
/// Journal du gardien du retour arrière (service `rmm-agent-recovery`).
const RECOVERY_LOG_FILE: &str = "agent-recovery.log";
/// Au-delà, le journal est renommé en `agent.log.1` au démarrage du service.
const LOG_ROTATE_BYTES: u64 = 10 * 1024 * 1024;

pub fn main() -> ExitCode {
    let command = match install::parse_args(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("{error}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match command {
        Command::Help => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Command::Licences => print_licences(),
        Command::Service => {
            init_file_logging();
            // Binaire de recette seulement (feature `recette`, absente des binaires livrés).
            #[cfg(feature = "recette")]
            crate::recette::fail_under_scm();
            // Après une mise à jour, les licences installées à côté du binaire (versionné dans le même
            // dossier) sont rafraîchies ; jamais fatal.
            match std::env::current_exe() {
                Ok(exe) => {
                    if let Some(dir) = exe.parent() {
                        rmm_agent::licences::refresh_and_log(&install::licences_dir(dir));
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "chemin du binaire illisible : licences installées non rafraîchies");
                }
            }
            let body: service::ServiceBody = Box::new(|stop| {
                let restart = run_agent(config::default_config_path(), Stop::Service(stop), true)?;
                if restart {
                    // Code non nul : le gestionnaire de services relance le service, sur le binaire
                    // qu'il désigne désormais (nouveau après une bascule, ancien après un retour).
                    return Err("redémarrage demandé par la mise à jour de l'agent".into());
                }
                Ok(())
            });
            match service::run_dispatcher(body) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    tracing::error!(%error, "mode service impossible");
                    eprintln!(
                        "mode service impossible : {error} (ce mode est réservé au gestionnaire de services)"
                    );
                    ExitCode::FAILURE
                }
            }
        }
        Command::Recover => {
            init_file_logging_to(RECOVERY_LOG_FILE);
            let body: service::ServiceBody = Box::new(crate::recovery::run);
            match service::run_recovery_dispatcher(body) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    tracing::error!(%error, "gardien du retour arrière impossible");
                    eprintln!(
                        "gardien du retour arrière impossible : {error} (ce mode est réservé au gestionnaire de services)"
                    );
                    ExitCode::FAILURE
                }
            }
        }
        Command::Run { config } => {
            // Nouvel agent en période d'essai : pas de console, journal dans un fichier.
            if update::probation_marker_from_env().is_some() {
                init_file_logging_to(PROBATION_LOG_FILE);
            } else {
                init_console_logging();
            }
            let path = config.unwrap_or_else(config::default_config_path);
            match run_agent(path, Stop::CtrlC, false) {
                Ok(_) => ExitCode::SUCCESS,
                Err(error) => {
                    tracing::error!(%error, "arrêt sur erreur");
                    ExitCode::FAILURE
                }
            }
        }
        Command::Install(options) => {
            init_console_logging();
            let licences = rmm_agent::licences::files_with_marker();
            match install::install(&options, &licences) {
                Ok(path) => {
                    println!(
                        "agent installé ({}) ; service « {} » démarré",
                        path.display(),
                        service::SERVICE_NAME
                    );
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("installation impossible : {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Command::DesktopHelper { pipe } => {
            init_file_logging_to(HELPER_LOG_FILE);
            match rmm_agent_windows::desktop::run_helper(&pipe) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    tracing::error!(%error, "assistant de bureau en échec");
                    ExitCode::FAILURE
                }
            }
        }
        // Icône des sessions, dans la session de l'utilisateur et sous son compte : journal sur la
        // sortie d'erreur, relayé par le service dans le sien (le répertoire de l'agent n'est pas
        // accessible à l'utilisateur).
        Command::TrayHelper => {
            tracing_subscriber::fmt()
                .with_env_filter(env_filter())
                .with_writer(std::io::stderr)
                .with_ansi(false)
                .init();
            match rmm_agent_windows::tray::run_helper() {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    tracing::error!(%error, "icône des sessions en échec");
                    ExitCode::FAILURE
                }
            }
        }
        Command::Uninstall { purge } => {
            init_console_logging();
            match install::uninstall(purge) {
                Ok(uninstalled) => {
                    for line in uninstalled.report(purge) {
                        println!("{line}");
                    }
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("désinstallation impossible : {error}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

/// Affiche la licence, les notices et le code source correspondant (issue #257) : sans droits ni
/// connexion, sans journal.
fn print_licences() -> ExitCode {
    use std::io::Write;
    let mut stdout = std::io::stdout().lock();
    match stdout
        .write_all(rmm_agent::licences::full_text().as_bytes())
        .and_then(|()| stdout.flush())
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("écriture sur la sortie standard impossible : {error}");
            ExitCode::FAILURE
        }
    }
}

/// Origine de la demande d'arrêt.
enum Stop {
    Service(StopSignal),
    CtrlC,
}

/// Lance l'agent jusqu'à la demande d'arrêt. `Err` : erreur fatale (configuration, clés…), que le
/// SCM traite comme un échec (relance). `self_update` : auto-mise à jour active (mode service
/// seulement : elle change le binaire du service). Rend `true` si une mise à jour demande un
/// redémarrage.
fn run_agent(config_path: PathBuf, stop: Stop, self_update: bool) -> Result<bool, String> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("démarrage du moteur asynchrone impossible : {error}"))?;
    runtime.block_on(async move {
        // Configuration par défaut (`C:\ProgramData\rmm\agent.toml`) : le répertoire est vérifié
        // (propriétaire SYSTEM ou administrateurs, pas de jonction) avant de lire quoi que ce soit.
        if config_path == config::default_config_path()
            && let Some(dir) = config_path.parent()
        {
            ensure_private_dir(dir).map_err(|error| error.to_string())?;
        }
        let config = AgentConfig::load(&config_path).map_err(|error| error.to_string())?;
        let key_store = Arc::new(DpapiKeyStore::new(config.state_dir()));
        // Téléchargements des paquets : même certificat épinglé que le canal de contrôle (S3).
        let connector = PinnedConnector::new(
            config.server_certificate_sha256,
            config.connection.connect_timeout(),
        )
        .map_err(|error| format!("configuration TLS : {error}"))?;
        let downloader = Downloader::new(connector, config.server_url.clone());
        let updater = if self_update {
            Some(crate::update::updater(
                config.state_dir(),
                &config_path,
                downloader.clone(),
            )?)
        } else {
            None
        };
        let platform =
            Arc::new(WindowsPlatform::new(downloader).map_err(|error| error.to_string())?);
        let mut agent = Agent::new(config_path, config, key_store, platform)
            .map_err(|error| error.to_string())?
            .with_probation_marker(update::probation_marker_from_env());
        if let Some(updater) = updater {
            agent = agent.with_updater(updater);
        }
        let restart = agent.restart_flag();
        let shutdown = CancellationToken::new();
        let token = shutdown.clone();
        match stop {
            Stop::Service(signal) => {
                std::thread::spawn(move || {
                    signal.wait();
                    tracing::info!("arrêt demandé par le gestionnaire de services");
                    token.cancel();
                });
            }
            Stop::CtrlC => {
                tokio::spawn(async move {
                    if let Err(error) = tokio::signal::ctrl_c().await {
                        tracing::error!(%error, "surveillance de Ctrl+C impossible");
                        return;
                    }
                    tracing::info!("Ctrl+C reçu");
                    token.cancel();
                });
            }
        }
        // Icône des sessions dans la session de l'utilisateur (ADR 0024) : arrêtée avec l'agent.
        let tray_stop = shutdown.child_token();
        let tray = tokio::spawn(rmm_agent::tray::run(
            Arc::new(crate::tray::WindowsTray),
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
    })
}

fn env_filter() -> tracing_subscriber::EnvFilter {
    tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"))
}

/// Journal des commandes lancées à la main : sur la sortie d'erreur (la sortie standard garde le
/// bilan de la commande), en couleurs seulement dans un terminal (pas de codes ANSI dans un
/// fichier, un tube ou un script de déploiement).
fn init_console_logging() {
    tracing_subscriber::fmt()
        .with_env_filter(env_filter())
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .init();
}

/// Journal dans un fichier du répertoire de l'agent (ACL héritée : `SYSTEM` et administrateurs).
/// Le répertoire `logs` passe par la même vérification que les autres ([`ensure_private_dir`] :
/// jamais une jonction ni un répertoire d'un autre propriétaire). Si elle échoue ou si le fichier
/// ne peut pas être ouvert, le service tourne sans journal plutôt que de s'arrêter (et refuse
/// ensuite de démarrer si c'est `C:\ProgramData\rmm` lui-même qui est en cause, voir
/// [`run_agent`]).
fn init_file_logging() {
    init_file_logging_to(LOG_FILE);
}

/// Journal dans `logs\<name>` du répertoire de l'agent.
fn init_file_logging_to(name: &str) {
    let dir = Path::new(rmm_agent_windows::DATA_DIR).join(LOG_DIR);
    let path = dir.join(name);
    let checked = ensure_private_dir(&dir).map_err(std::io::Error::other);
    let opened = checked.and_then(|()| {
        if std::fs::metadata(&path).is_ok_and(|meta| meta.len() > LOG_ROTATE_BYTES) {
            std::fs::rename(&path, dir.join(format!("{name}.1")))?;
        }
        OpenOptions::new().create(true).append(true).open(&path)
    });
    match opened {
        Ok(file) => tracing_subscriber::fmt()
            .with_env_filter(env_filter())
            .with_ansi(false)
            .with_writer(Mutex::new(file))
            .init(),
        Err(_) => tracing_subscriber::fmt()
            .with_env_filter(env_filter())
            .with_ansi(false)
            .with_writer(std::io::sink)
            .init(),
    }
}
