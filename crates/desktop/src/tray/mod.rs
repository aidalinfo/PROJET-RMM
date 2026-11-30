//! Icône des sessions de techniciens, commune aux trois agents (macOS : ADR 0021 ; Windows et
//! Linux : à suivre) : protocole entre le service et son **assistant** dans la session de
//! l'utilisateur, et contenu affiché ([`view`]), sans rien d'un système.
//!
//! Le service garde l'assistant vivant dans la session de l'utilisateur de la console et lui parle
//! par ses tubes standard :
//!
//! - entrée standard : l'état ([`MenuState`]), une ligne JSON à chaque changement ;
//! - sortie standard : les demandes de l'utilisateur ([`HelperRequest`]), une ligne JSON chacune ;
//! - sortie d'erreur : le journal de l'assistant.

pub mod view;

use rmm_protocol::ids::SessionId;
use rmm_protocol::relay::ChannelKind;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Longueur maximale d'une ligne du protocole, dans un sens comme dans l'autre (au-delà : ligne
/// refusée). Une ligne d'état tient seize sessions (plafond des canaux de l'agent) bien en deçà.
pub const MAX_LINE: usize = 64 * 1024;

/// Sessions ouvertes, envoyées par le démon à l'assistant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuState {
    pub sessions: Vec<MenuSession>,
    /// Canal de contrôle vers le serveur établi (absent : démon antérieur au champ, connecté).
    #[serde(default = "connected_by_default")]
    pub connected: bool,
    /// Poste et agent, affichés au pied du popover (absent : démon antérieur au champ).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<Device>,
}

impl Default for MenuState {
    fn default() -> Self {
        Self {
            sessions: Vec::new(),
            connected: true,
            device: None,
        }
    }
}

fn connected_by_default() -> bool {
    true
}

/// Le poste, vu par l'utilisateur.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    /// Nom du poste.
    pub name: String,
    /// Adresse IPv4 principale (absente : aucune interface active).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// Version de l'agent.
    pub agent_version: String,
}

/// Adresse IPv4 principale parmi `interfaces` : celle de l'interface `preferred` d'abord (`en0`,
/// l'interface principale d'un Mac), sinon la première adresse qui n'est ni de bouclage ni locale
/// au lien.
pub fn primary_address(
    interfaces: &[rmm_protocol::inventory::NetworkInterface],
    preferred: Option<&str>,
) -> Option<std::net::Ipv4Addr> {
    let usable = |interface: &rmm_protocol::inventory::NetworkInterface| {
        interface
            .addresses
            .iter()
            .filter_map(|address| match address {
                std::net::IpAddr::V4(v4) if !v4.is_loopback() && !v4.is_link_local() => Some(*v4),
                _ => None,
            })
            .next()
    };
    interfaces
        .iter()
        .find(|interface| Some(interface.name.as_str()) == preferred)
        .and_then(usable)
        .or_else(|| interfaces.iter().find_map(usable))
}

/// Une session de technicien.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuSession {
    pub session_id: SessionId,
    pub kind: ChannelKind,
    /// Technicien (vide : inconnu).
    pub operator: String,
    /// Heure d'ouverture, en secondes Unix.
    pub started_at: i64,
}

/// Demande de l'utilisateur, envoyée par l'assistant au démon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HelperRequest {
    /// Mettre fin à la session `session_id` (clic sur « Mettre fin à cette session »).
    EndSession { session_id: SessionId },
}

/// Ligne du protocole : JSON suivi d'un saut de ligne.
pub fn encode_line<T: Serialize>(value: &T) -> Result<Vec<u8>, serde_json::Error> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    Ok(line)
}

/// Lit une ligne du protocole ; `None` : trop longue ou illisible (ignorée par l'appelant).
pub fn decode_line<T: DeserializeOwned>(line: &[u8]) -> Option<T> {
    if line.len() > MAX_LINE {
        return None;
    }
    serde_json::from_slice(line.trim_ascii()).ok()
}

/// Langue des textes de l'icône.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Fr,
    En,
}

impl Lang {
    /// Langue préférée de l'utilisateur (`fr`, `fr-FR`, `fr_CA`… → français ; le reste, ou rien,
    /// → anglais).
    pub fn from_tag(tag: Option<&str>) -> Self {
        match tag {
            Some(tag) if tag.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("fr")) => Self::Fr,
            _ => Self::En,
        }
    }
}

#[cfg(test)]
mod state_tests {
    use super::*;
    use rmm_protocol::inventory::NetworkInterface;

    #[test]
    fn un_etat_d_un_demon_plus_ancien_reste_lisible() {
        let state: MenuState = decode_line(br#"{"sessions":[]}"#).expect("lisible");
        assert!(state.connected);
        assert_eq!(state.device, None);
        assert_eq!(state, MenuState::default());
    }

    #[test]
    fn l_adresse_principale_prefere_l_interface_principale() {
        let interface = |name: &str, addresses: &[&str]| NetworkInterface {
            name: name.into(),
            mac_address: None,
            addresses: addresses
                .iter()
                .map(|a| a.parse().expect("adresse"))
                .collect(),
        };
        let interfaces = vec![
            interface("lo0", &["127.0.0.1", "::1"]),
            interface("utun3", &["10.8.0.2"]),
            interface("en0", &["fe80::1", "169.254.3.4", "192.168.1.20"]),
        ];
        assert_eq!(
            primary_address(&interfaces, Some("en0")),
            Some("192.168.1.20".parse().expect("ipv4"))
        );
        assert_eq!(
            primary_address(&interfaces[..2], Some("en0")),
            Some("10.8.0.2".parse().expect("ipv4"))
        );
        assert_eq!(primary_address(&interfaces[..1], None), None);
    }
}
