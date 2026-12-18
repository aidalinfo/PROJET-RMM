//! `rmm-server` : instance unique du serveur.
//!
//! ```text
//! rmm-server [serve]          démarre le serveur (configuration par variables d'environnement)
//! rmm-server cert-fingerprint affiche l'empreinte SHA-256 du certificat de l'écouteur agents
//! rmm-server transfer-machine change une machine d'organisation (C4), voir `rmm_server::admin`
//! rmm-server record-backup    déclare une sauvegarde réussie (écran « Serveur » de la console)
//! rmm-server purge-retention  mode test des purges de conservation (`--dry-run`, rien n'est supprimé)
//! ```

// Les tests peuvent `expect` (lint `expect_used` du workspace). Dispense portée par chaque crate
// (et non par un `clippy.toml`, que les chaînes de construction des binaires ne copient pas).
#![cfg_attr(test, allow(clippy::expect_used))]

use std::process::ExitCode;

use rmm_server::admin::{self, AdminError};
use rmm_server::config::{self, AppConfig};
use rmm_server_core::{Database, ServerConfig};
use rmm_server_gateway::ServerIdentity;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::util::SubscriberInitExt;

const USAGE: &str =
    "usage : rmm-server [serve | cert-fingerprint | transfer-machine … | record-backup … | purge-retention …]

  serve             démarre le serveur (défaut) ; configuration par variables d'environnement
  cert-fingerprint  affiche l'empreinte SHA-256 du certificat de l'écouteur agents, à donner aux
                    installeurs (le certificat et la clé d'identité sont créés s'ils manquent)
  transfer-machine  change une machine d'organisation (C4) ; `rmm-server transfer-machine --help`
  record-backup     déclare une sauvegarde réussie (appelée par le script de sauvegarde) ;
                    `rmm-server record-backup --help`
  purge-retention   `--dry-run` : ce que les purges de conservation supprimeraient (historique,
                    organisations résiliées), sans rien supprimer ; `rmm-server purge-retention --help`
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("serve") => serve(),
        Some("cert-fingerprint") => cert_fingerprint(),
        Some("transfer-machine") => transfer_machine(&args[1..]),
        Some("record-backup") => record_backup(&args[1..]),
        Some("purge-retention") => purge_retention(&args[1..]),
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

/// `transfer-machine` : change une machine d'organisation, audité dans les deux organisations.
fn transfer_machine(args: &[String]) -> ExitCode {
    if args
        .iter()
        .any(|arg| matches!(arg.as_str(), "-h" | "--help"))
    {
        print!("{}", admin::TRANSFER_USAGE);
        return ExitCode::SUCCESS;
    }
    let request = match admin::parse_transfer_args(args) {
        Ok(request) => request,
        Err(error) => {
            eprintln!("{error}\n\n{}", admin::TRANSFER_USAGE);
            return ExitCode::from(2);
        }
    };
    let core = match ServerConfig::from_env() {
        Ok(core) => core,
        Err(error) => {
            eprintln!("configuration invalide : {error}");
            return ExitCode::FAILURE;
        }
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("démarrage du moteur asynchrone impossible : {error}");
            return ExitCode::FAILURE;
        }
    };
    let outcome = runtime.block_on(async {
        let db = Database::connect(&core.database).await?;
        admin::transfer_machine(&db, &request).await
    });
    match outcome {
        Ok(()) => {
            println!(
                "machine {} transférée de {} vers {} (groupe {}), toujours désactivée : \
                 réactivez-la depuis la console de l'organisation cible",
                request.machine, request.from, request.to, request.group
            );
            ExitCode::SUCCESS
        }
        Err(AdminError::Usage(reason)) => {
            eprintln!("{reason}\n\n{}", admin::TRANSFER_USAGE);
            ExitCode::from(2)
        }
        Err(error) => {
            eprintln!("transfert refusé : {error}");
            ExitCode::FAILURE
        }
    }
}

/// `record-backup` : déclare une sauvegarde réussie au journal de l'instance.
fn record_backup(args: &[String]) -> ExitCode {
    if args
        .iter()
        .any(|arg| matches!(arg.as_str(), "-h" | "--help"))
    {
        print!("{}", admin::BACKUP_USAGE);
        return ExitCode::SUCCESS;
    }
    let record = match admin::parse_backup_args(args) {
        Ok(record) => record,
        Err(error) => {
            eprintln!("{error}\n\n{}", admin::BACKUP_USAGE);
            return ExitCode::from(2);
        }
    };
    let core = match ServerConfig::from_env() {
        Ok(core) => core,
        Err(error) => {
            eprintln!("configuration invalide : {error}");
            return ExitCode::FAILURE;
        }
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("démarrage du moteur asynchrone impossible : {error}");
            return ExitCode::FAILURE;
        }
    };
    let outcome = runtime.block_on(async {
        let db = Database::connect(&core.database).await?;
        admin::record_backup(&db, &record).await
    });
    match outcome {
        Ok(()) => {
            println!("sauvegarde {} enregistrée", record.name);
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("enregistrement de la sauvegarde refusé : {error}");
            ExitCode::FAILURE
        }
    }
}

/// `purge-retention --dry-run` : mode test des purges de conservation (issue #234).
fn purge_retention(args: &[String]) -> ExitCode {
    if args
        .iter()
        .any(|arg| matches!(arg.as_str(), "-h" | "--help"))
    {
        print!("{}", admin::PURGE_USAGE);
        return ExitCode::SUCCESS;
    }
    if let Err(error) = admin::parse_purge_args(args) {
        eprintln!("{error}\n\n{}", admin::PURGE_USAGE);
        return ExitCode::from(2);
    }
    let core = match ServerConfig::from_env() {
        Ok(core) => core,
        Err(error) => {
            eprintln!("configuration invalide : {error}");
            return ExitCode::FAILURE;
        }
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("démarrage du moteur asynchrone impossible : {error}");
            return ExitCode::FAILURE;
        }
    };
    let outcome = runtime.block_on(async {
        let db = Database::connect(&core.database).await?;
        admin::purge_retention_dry_run(&db, &core).await
    });
    match outcome {
        Ok(summary) => {
            println!("{summary}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("purge de conservation impossible : {error}");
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
    rmm_server::logging::json_subscriber(filter, std::io::stdout)
        .map_err(|error| error.to_string())?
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
