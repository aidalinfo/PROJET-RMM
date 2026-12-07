//! Passerelle des agents (CDC §4.3 mécanismes 1, 2, 3 et 6 ; annexes C.1 et C.2).
//!
//! L'écouteur **agents** est ouvert à toute IP (§7.6) et sert tout le plan agent, sur deux
//! chemins : `/agent`, le canal de contrôle (TLS 1.3, rustls, fournisseur `ring`, puis WebSocket,
//! puis la poignée de main applicative du protocole, [`rmm_protocol::handshake`]) ; `/relay`, la
//! jambe agent du relais des sessions interactives, confiée à `rmm-server-relay`
//! ([`Gateway::attach_relay`]) ; et, en HTTP simple, les téléchargements du plan agent sous un
//! préfixe rattaché ([`Gateway::attach_http`], `/packages/`). Aucun point d'entrée de la console
//! n'est servi ici (`404`).
//!
//! - [`ServerIdentity`] : certificat TLS (fourni ou généré et conservé au premier démarrage) et clé
//!   d'identité Ed25519 du serveur, à sauvegarder (B1, B2).
//! - [`Gateway`] : accepte les connexions, borne les poignées de main en parallèle, authentifie ou
//!   enrôle l'agent par `rmm-server-core`, puis fait vivre sa session.
//! - [`Hub`] : registre des sessions établies, implémentation de [`rmm_server_core::AgentHub`] que
//!   les autres services utilisent pour donner des ordres.
//!
//! Les messages qui doivent survivre (inventaire, sortie et fin de commandes, refus de canal, état
//! de mise à jour) sont enregistrés en base par la session elle-même, hors de tout verrou global,
//! avant d'être diffusés aux abonnés du [`Hub`].

// Les tests peuvent `expect` (lint `expect_used` du workspace). Dispense portée par chaque crate
// (et non par un `clippy.toml`, que les chaînes de construction des binaires ne copient pas).
#![cfg_attr(test, allow(clippy::expect_used))]

mod cert_validity;
mod config;
mod gateway;
mod handshake;
mod hub;
mod identity;
mod limits;
mod proxy_protocol;
mod rewind;
mod session;

pub use cert_validity::{Validity, certificate_validity};
pub use config::{ConfigError, GatewayConfig};
pub use gateway::{AGENT_PATH, Gateway, GatewayError, RELAY_PATH, bind_listener};
pub use hub::Hub;
pub use identity::{
    IdentityError, IdentityFiles, SERVER_KEY_FILE, ServerIdentity, TLS_CERT_FILE, TLS_KEY_FILE,
};
