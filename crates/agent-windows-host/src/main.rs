//! `rmm-agent.exe` : agent Windows (service `SYSTEM`, installeur, exécution au premier plan).
//!
//! ```text
//! rmm-agent.exe install --server-url <wss://…> --pin <sha256> --enrollment-token-file <fichier|->
//! rmm-agent.exe uninstall [--purge]
//! rmm-agent.exe run [--config <chemin>]
//! rmm-agent.exe service
//! rmm-agent.exe recover        (gardien du retour arrière après une mise à jour)
//! rmm-agent.exe tray-helper    (icône des sessions, lancée par le service dans la session)
//! ```
//!
//! Toute la logique est dans `rmm-agent` (protocole, connexion, répartition) et dans
//! `rmm-agent-windows` (système) ; ce binaire les assemble.

// Les tests peuvent `expect` (lint `expect_used` du workspace). Dispense portée par chaque crate
// (et non par un `clippy.toml`, que les chaînes de construction des binaires ne copient pas).
#![cfg_attr(test, allow(clippy::expect_used))]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod keystore;
#[cfg(windows)]
mod platform;
#[cfg(all(windows, feature = "recette"))]
mod recette;
#[cfg(windows)]
mod recovery;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod update;
// Ressource VERSIONINFO : compilée et liée par `build.rs` ; ici pour ses tests seulement (sous Linux).
#[cfg(test)]
mod versioninfo;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    app::main()
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!(
        "rmm-agent-windows : binaire réservé à Windows (l'agent des autres systèmes est rmm-agent)"
    );
    std::process::ExitCode::FAILURE
}
