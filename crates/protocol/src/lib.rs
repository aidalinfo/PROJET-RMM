//! Types et protocole partagés entre l'agent et le serveur.
//!
//! Le transport est un WebSocket sur TLS 1.3, ouvert par l'agent (CDC §4.3, mécanisme 2). Sur ce
//! canal de contrôle, chaque trame texte porte une [`codec::Envelope`] JSON versionnée. Les flux
//! volumineux ou interactifs (terminal, bureau, fichiers) passent par un second WebSocket vers le
//! relais, dont les canaux sont numérotés dans [`relay::ChannelKind`] (CDC §4.3, mécanisme 3).
//!
//! Déroulé d'une connexion (CDC annexe C.2) :
//! 1. [`handshake::AgentHello`] — empreinte du certificat TLS vu par l'agent et nonce ;
//! 2. [`handshake::ServerChallenge`] — même empreinte et nonce du serveur ;
//! 3. [`handshake::AgentAuth`] — clé publique et signature de la transcription, jeton d'enrôlement
//!    au premier démarrage ;
//! 4. [`handshake::ServerAuth`] — signature du serveur et identité de l'agent, ou refus ;
//! 5. échange de [`messages::ServerMessage`] et [`messages::AgentMessage`].

// Les tests peuvent `expect` (lint `expect_used` du workspace). Dispense portée par chaque crate
// (et non par un `clippy.toml`, que les chaînes de construction des binaires ne copient pas).
#![cfg_attr(test, allow(clippy::expect_used))]

pub mod codec;
pub mod command;
pub mod desktop;
mod encoding;
pub mod enrollment;
pub mod eventlog;
pub mod files;
pub mod handshake;
pub mod help;
pub mod ids;
pub mod inventory;
pub mod messages;
pub mod package;
pub mod relay;
pub mod transition;
pub mod update;

/// Version du protocole agent ⇄ serveur. Versionnée dès le jalon 0 (CDC §4.3, mécanisme 3).
///
/// Elle change à chaque modification incompatible des trames. Un ajout de variante ou de champ
/// facultatif n'en est pas une : les deux côtés ignorent ce qu'ils ne connaissent pas là où c'est
/// sûr (voir [`messages`]).
pub const PROTOCOL_VERSION: u16 = 1;

/// Taille maximale d'une trame de contrôle encodée. Une trame plus grande est refusée au décodage,
/// avant toute analyse.
pub const MAX_CONTROL_FRAME_BYTES: usize = 4 * 1024 * 1024;

/// Taille maximale d'une trame du relais (image encodée, morceau de fichier).
pub const MAX_RELAY_FRAME_BYTES: usize = 8 * 1024 * 1024;

/// Taille maximale d'un message que les deux côtés acceptent au niveau WebSocket, sur le canal de
/// contrôle comme sur le relais. À passer à la configuration du WebSocket, pour qu'un message
/// démesuré soit refusé pendant la réception et non après.
pub const MAX_WEBSOCKET_MESSAGE_BYTES: usize = if MAX_RELAY_FRAME_BYTES > MAX_CONTROL_FRAME_BYTES {
    MAX_RELAY_FRAME_BYTES
} else {
    MAX_CONTROL_FRAME_BYTES
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_version_du_protocole_commence_a_un() {
        assert_eq!(PROTOCOL_VERSION, 1);
    }
}
