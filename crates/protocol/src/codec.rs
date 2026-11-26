//! Encodage des trames du canal de contrôle : une enveloppe JSON versionnée par trame texte.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{MAX_CONTROL_FRAME_BYTES, PROTOCOL_VERSION};

/// Enveloppe de toute trame de contrôle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope<T> {
    /// Version du protocole de l'émetteur.
    pub v: u16,
    pub msg: T,
}

#[derive(Debug, thiserror::Error)]
pub enum CodecError {
    #[error("trame de {0} octets, au-delà du maximum de {MAX_CONTROL_FRAME_BYTES}")]
    TooLarge(usize),
    #[error("version de protocole {0} non prise en charge")]
    UnsupportedVersion(u16),
    #[error("trame illisible : {0}")]
    Json(#[from] serde_json::Error),
}

/// Encode un message dans une enveloppe à la version courante.
pub fn encode<T: Serialize>(msg: &T) -> Result<String, CodecError> {
    let text = serde_json::to_string(&Envelope {
        v: PROTOCOL_VERSION,
        msg,
    })?;
    if text.len() > MAX_CONTROL_FRAME_BYTES {
        return Err(CodecError::TooLarge(text.len()));
    }
    Ok(text)
}

/// Décode une trame : taille vérifiée **avant** l'analyse, puis version, puis message.
pub fn decode<T: DeserializeOwned>(text: &str) -> Result<T, CodecError> {
    if text.len() > MAX_CONTROL_FRAME_BYTES {
        return Err(CodecError::TooLarge(text.len()));
    }
    #[derive(Deserialize)]
    struct Version {
        v: u16,
    }
    let Version { v } = serde_json::from_str(text)?;
    if v != PROTOCOL_VERSION {
        return Err(CodecError::UnsupportedVersion(v));
    }
    let envelope: Envelope<T> = serde_json::from_str(text)?;
    Ok(envelope.msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handshake::{AgentHello, ServerAuth};
    use crate::messages::{AgentMessage, ServerMessage};

    #[test]
    fn un_message_fait_l_aller_retour_dans_son_enveloppe() {
        let text = encode(&ServerMessage::Ping { seq: 7 }).expect("encodage");
        assert_eq!(text, r#"{"v":1,"msg":{"type":"ping","seq":7}}"#);
        assert_eq!(
            decode::<ServerMessage>(&text).expect("décodage"),
            ServerMessage::Ping { seq: 7 }
        );
    }

    #[test]
    fn une_autre_version_est_refusee() {
        let text = r#"{"v":2,"msg":{"type":"pong","seq":1}}"#;
        assert!(matches!(
            decode::<AgentMessage>(text),
            Err(CodecError::UnsupportedVersion(2))
        ));
    }

    #[test]
    fn une_trame_trop_grande_est_refusee_avant_analyse() {
        let text = "x".repeat(MAX_CONTROL_FRAME_BYTES + 1);
        assert!(matches!(
            decode::<AgentMessage>(&text),
            Err(CodecError::TooLarge(_))
        ));
    }

    #[test]
    fn une_trame_illisible_est_une_erreur() {
        assert!(matches!(
            decode::<AgentMessage>("{"),
            Err(CodecError::Json(_))
        ));
        assert!(matches!(
            decode::<AgentHello>(r#"{"v":1,"msg":{}}"#),
            Err(CodecError::Json(_))
        ));
    }

    #[test]
    fn les_messages_de_poignee_de_main_passent_aussi_par_l_enveloppe() {
        let auth = ServerAuth::Rejected {
            reason: crate::handshake::RejectReason::AgentDisabled,
        };
        let text = encode(&auth).expect("encodage");
        assert_eq!(decode::<ServerAuth>(&text).expect("décodage"), auth);
    }
}
