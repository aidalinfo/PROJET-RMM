//! Demande d'aide de l'utilisateur du poste (lot 13, ADR 0020) : l'utilisateur d'un téléphone
//! touche « Demander de l'aide » sur l'accueil de l'application, ou « Pas encore » à la fin d'une
//! prise en main. L'agent l'envoie spontanément ([`crate::messages::AgentMessage::HelpRequest`]) ;
//! la console la montre sur la fiche et dans la liste des appareils.
//!
//! Compatibilité : un serveur antérieur lit ce message comme `Unknown` et l'ignore (la session
//! continue). L'agent qui sait l'envoyer l'annonce par
//! [`crate::handshake::AgentCapability::HelpRequest`].

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// Taille maximale du texte libre de l'utilisateur, en octets UTF-8.
pub const MAX_HELP_MESSAGE_BYTES: usize = 500;

/// Écran d'où vient la demande.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelpOrigin {
    /// Bouton « Demander de l'aide » de l'accueil (maquette 3b).
    Home,
    /// « Pas encore » sur le récapitulatif de fin de session (maquette 3f) : le problème n'est
    /// pas réglé.
    SessionEnd,
    /// Origine d'une version future.
    #[serde(other)]
    Other,
}

/// Demande d'aide envoyée par l'agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelpRequest {
    /// Instant de la demande sur le poste (indicatif : le serveur date la demande à réception).
    #[serde(with = "time::serde::rfc3339")]
    pub requested_at: OffsetDateTime,
    pub origin: HelpOrigin,
    /// Texte libre facultatif de l'utilisateur ([`clean_help_message`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Texte de demande d'aide refusé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HelpMessageError {
    #[error("message trop long (plus de {MAX_HELP_MESSAGE_BYTES} octets)")]
    TooLong,
    #[error("message avec des caractères de contrôle")]
    ControlCharacters,
}

/// Texte libre normalisé : espaces de bord retirés, vide → `None`. Refusé au-delà de
/// [`MAX_HELP_MESSAGE_BYTES`] octets ou avec un caractère de contrôle autre que le saut de ligne.
/// Appliqué par l'agent avant l'envoi **et** par le serveur à la réception.
pub fn clean_help_message(text: Option<&str>) -> Result<Option<String>, HelpMessageError> {
    let Some(text) = text.map(str::trim).filter(|text| !text.is_empty()) else {
        return Ok(None);
    };
    if text.len() > MAX_HELP_MESSAGE_BYTES {
        return Err(HelpMessageError::TooLong);
    }
    if text.chars().any(|c| c.is_control() && c != '\n') {
        return Err(HelpMessageError::ControlCharacters);
    }
    Ok(Some(text.to_owned()))
}

impl HelpRequest {
    /// Demande datée de `requested_at`, avec le texte validé par [`clean_help_message`].
    pub fn new(
        origin: HelpOrigin,
        message: Option<&str>,
        requested_at: OffsetDateTime,
    ) -> Result<Self, HelpMessageError> {
        Ok(Self {
            requested_at,
            origin,
            message: clean_help_message(message)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::AgentMessage;

    fn at() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_780_000_000).expect("date")
    }

    #[test]
    fn la_demande_fait_l_aller_retour_json() {
        let message = AgentMessage::HelpRequest(
            HelpRequest::new(HelpOrigin::SessionEnd, Some("  L'imprimante \n"), at())
                .expect("demande"),
        );
        let json = serde_json::to_value(&message).expect("json");
        assert_eq!(
            json,
            serde_json::json!({
                "type": "help_request",
                "requested_at": "2026-05-28T20:26:40Z",
                "origin": "session_end",
                "message": "L'imprimante",
            })
        );
        assert_eq!(
            serde_json::from_value::<AgentMessage>(json).expect("lecture"),
            message
        );

        // Sans texte : le champ est absent, et relu comme absent.
        let bare = AgentMessage::HelpRequest(
            HelpRequest::new(HelpOrigin::Home, Some("   "), at()).expect("demande"),
        );
        let json = serde_json::to_value(&bare).expect("json");
        assert_eq!(json["origin"], "home");
        assert!(json.get("message").is_none());
        assert_eq!(
            serde_json::from_value::<AgentMessage>(json).expect("lecture"),
            bare
        );
    }

    #[test]
    fn une_origine_future_reste_lisible() {
        let json = serde_json::json!({
            "type": "help_request",
            "requested_at": "2026-05-28T20:26:40Z",
            "origin": "origine_de_demain",
        });
        let AgentMessage::HelpRequest(request) =
            serde_json::from_value::<AgentMessage>(json).expect("lecture")
        else {
            panic!("demande d'aide attendue");
        };
        assert_eq!(request.origin, HelpOrigin::Other);
        assert_eq!(request.message, None);
    }

    #[test]
    fn le_texte_libre_est_borne() {
        let max = "é".repeat(MAX_HELP_MESSAGE_BYTES / 2);
        assert_eq!(max.len(), MAX_HELP_MESSAGE_BYTES);
        assert_eq!(clean_help_message(Some(&max)), Ok(Some(max.clone())));
        let over = format!("{max}a");
        assert_eq!(
            clean_help_message(Some(&over)),
            Err(HelpMessageError::TooLong)
        );
        // Les espaces de bord ne comptent pas.
        assert_eq!(
            clean_help_message(Some(&format!("  {max}  "))),
            Ok(Some(max))
        );
        assert_eq!(
            clean_help_message(Some("a\u{7}b")),
            Err(HelpMessageError::ControlCharacters)
        );
        assert_eq!(
            clean_help_message(Some("ligne 1\nligne 2")),
            Ok(Some("ligne 1\nligne 2".into()))
        );
        assert_eq!(clean_help_message(None), Ok(None));
        assert_eq!(clean_help_message(Some("\n \t")), Ok(None));
        assert!(HelpRequest::new(HelpOrigin::Home, Some(&over), at()).is_err());
    }
}
