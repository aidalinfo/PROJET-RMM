//! Cœur portable de l'agent (CDC §4.3 mécanismes 1, 2, 3, 6, 7 et 9 ; §7.1 S1 à S6 et S11).
//!
//! L'agent ouvre **lui-même** une connexion WebSocket sur TLS 1.3 vers l'écouteur agents du serveur :
//! il n'écoute sur aucun port (S1). Il n'accepte que le certificat dont l'empreinte SHA-256 a été
//! épinglée par l'installeur (S3), joue la poignée de main applicative du protocole
//! ([`rmm_protocol::handshake`]) avec une clé Ed25519 générée sur le poste (S4), puis répartit les
//! ordres du serveur vers la [`Platform`] du système.
//!
//! Ce qui dépend du système passe par deux traits :
//! - [`KeyStore`] : stockage de la clé de l'agent et de la clé publique du serveur (fichier 0600 ici,
//!   DPAPI dans `agent-windows`) ;
//! - [`Platform`] : inventaire, exécution, journaux, correctifs, paquets, transferts, relais, mise à
//!   jour. Toute méthode non fournie répond « non pris en charge ».
//!
//! [`files`] liste, crée, supprime et transfère des fichiers par le relais (lot 6), pour les trois
//! systèmes.
//! [`download`] télécharge un fichier du serveur avec le même certificat épinglé (paquets du lot 5).
//! [`update`] met l'agent à jour avec période d'essai et retour arrière (mécanisme 7, S6) : la
//! logique est ici, commune aux trois systèmes ; chaque hôte fournit la bascule et le lanceur.
//!
//! Le point d'entrée est [`Agent`] : [`Agent::run`] se connecte, se reconnecte avec un repli
//! exponentiel plafonné et une gigue réelle, et s'arrête proprement quand on annule son jeton.

// Les tests peuvent `expect` (lint `expect_used` du workspace). Dispense portée par chaque crate
// (et non par un `clippy.toml`, que les chaînes de construction des binaires ne copient pas).
#![cfg_attr(test, allow(clippy::expect_used))]

pub mod activity;
pub mod agent;
pub mod backoff;
pub mod config;
pub mod desktop;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod desktop_helper;
mod dispatch;
pub mod download;
pub mod exec;
pub mod files;
mod fsutil;
pub mod handshake;
pub mod keystore;
pub mod licences;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "linux")]
pub mod linux_desktop;
#[cfg(target_os = "linux")]
pub mod linux_tray;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "macos")]
pub mod macos_desktop;
#[cfg(target_os = "macos")]
pub mod macos_menubar;
pub mod platform;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod proctree;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod pty;
pub mod relay;
pub mod source_ref;
pub mod tls;
pub mod tray;
pub mod update;

pub use agent::{Agent, AgentError, AgentEvent, Connection, RestartFlag, SessionEnd};
pub use config::AgentConfig;
pub use dispatch::{Outbox, OutboxClosed};
pub use handshake::ConnectError;
pub use keystore::{FileKeyStore, KeyStore, KeyStoreError};
pub use platform::{
    ChannelContext, CloseOrigin, CommandContext, Platform, PlatformError, SystemDescription,
};

/// Version de l'agent annoncée au serveur.
pub const AGENT_VERSION: &str = env!("CARGO_PKG_VERSION");
