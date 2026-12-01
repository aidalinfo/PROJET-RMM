//! Relais et canaux multiplexés (CDC §4.3 mécanismes 3 et 5 ; annexe C.3).
//!
//! Le serveur demande à l'agent, sur le canal de contrôle, d'ouvrir une jambe vers le relais
//! ([`RelayOpen`]). Le navigateur du technicien ouvre l'autre jambe depuis le plan opérateur, filtré
//! par IP (S14). Les deux jambes s'annoncent par un [`RelayHello`], puis échangent des trames binaires
//! [`RelayFrame`]. **L'agent initie toujours la connexion : aucun port entrant chez le client.**
//!
//! La numérotation des canaux est la nôtre et elle est versionnée par [`RELAY_PROTOCOL_VERSION`] ;
//! un numéro n'est jamais réattribué.

use serde::{Deserialize, Serialize};

use crate::command::{ExecContext, Shell};
use crate::ids::SessionId;

/// Version des trames du relais.
pub const RELAY_PROTOCOL_VERSION: u16 = 1;

/// Nature d'un canal du relais.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    Terminal,
    Desktop,
    Files,
}

impl ChannelKind {
    /// Numéro du canal, stable dans le temps.
    pub fn code(self) -> u16 {
        match self {
            Self::Terminal => 1,
            Self::Desktop => 2,
            Self::Files => 3,
        }
    }

    pub fn from_code(code: u16) -> Option<Self> {
        match code {
            1 => Some(Self::Terminal),
            2 => Some(Self::Desktop),
            3 => Some(Self::Files),
            _ => None,
        }
    }
}

/// Ordre donné à l'agent d'ouvrir sa jambe du relais.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayOpen {
    pub session_id: SessionId,
    pub kind: ChannelKind,
    /// URL de la jambe agent, sur l'écouteur agents.
    pub url: String,
    /// Jeton à usage unique, lié à la session et à la jambe agent.
    pub token: String,
}

/// Paramètres d'une session de terminal interactif (lot 2, mode B de l'annexe C.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalParams {
    pub shell: Shell,
    pub context: ExecContext,
    pub cols: u16,
    pub rows: u16,
    /// Technicien qui ouvre le terminal, affiché à l'utilisateur du poste (icône de la barre des
    /// menus macOS, ADR 0021). Ajout compatible : absent des ordres d'un serveur plus ancien.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub operator_name: String,
}

/// Consentement de l'utilisateur du poste avant une prise en main (S9, lot 4 critère 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsentMode {
    /// L'utilisateur doit accepter ; sans réponse ou en cas de refus, pas de session.
    Ask,
    /// L'utilisateur est prévenu, la session s'ouvre.
    Notify,
    /// Aucune interaction.
    None,
}

/// Paramètres d'une session de bureau distant (lot 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopParams {
    pub consent: ConsentMode,
    /// Nom du technicien affiché à l'utilisateur lors du consentement.
    pub operator_name: String,
    /// Le technicien demande à **voir seulement** (ADR 0020) : l'agent n'injecte aucune entrée et
    /// l'annonce à l'utilisateur. Absent des serveurs antérieurs : lu comme faux ; non écrit quand
    /// il est faux, l'ordre d'ouverture d'une session ordinaire ne change pas.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub view_only: bool,
}

/// Paramètres propres au canal, envoyés par le serveur avec l'ordre d'ouverture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChannelParams {
    Terminal(TerminalParams),
    Desktop(DesktopParams),
    Files,
}

impl ChannelParams {
    pub fn kind(&self) -> ChannelKind {
        match self {
            Self::Terminal(_) => ChannelKind::Terminal,
            Self::Desktop(_) => ChannelKind::Desktop,
            Self::Files => ChannelKind::Files,
        }
    }
}

/// Rôle d'une jambe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LegRole {
    Agent,
    /// Navigateur d'un technicien. Plusieurs spectateurs peuvent partager une session de bureau
    /// sans multiplier l'encodage côté agent (mécanisme 5).
    Viewer,
}

/// Première trame (texte JSON) de chaque jambe vers le relais.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayHello {
    pub relay_protocol_version: u16,
    pub session_id: SessionId,
    pub role: LegRole,
    pub token: String,
}

/// Trame binaire du relais : un octet de type, puis la charge utile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayFrame {
    /// Données du canal (octets du terminal, morceau de fichier, image encodée…).
    Data(Vec<u8>),
    /// Message de contrôle du canal, en JSON (redimensionnement, entrées, fin…).
    Control(Vec<u8>),
    /// Fin du canal, avec un motif lisible.
    Close(String),
}

const FRAME_DATA: u8 = 0;
const FRAME_CONTROL: u8 = 1;
const FRAME_CLOSE: u8 = 2;

impl RelayFrame {
    pub fn encode(&self) -> Vec<u8> {
        let (tag, payload) = match self {
            Self::Data(bytes) => (FRAME_DATA, bytes.as_slice()),
            Self::Control(bytes) => (FRAME_CONTROL, bytes.as_slice()),
            Self::Close(reason) => (FRAME_CLOSE, reason.as_bytes()),
        };
        let mut out = Vec::with_capacity(payload.len() + 1);
        out.push(tag);
        out.extend_from_slice(payload);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, RelayFrameError> {
        let (&tag, payload) = bytes.split_first().ok_or(RelayFrameError::Empty)?;
        match tag {
            FRAME_DATA => Ok(Self::Data(payload.to_vec())),
            FRAME_CONTROL => Ok(Self::Control(payload.to_vec())),
            FRAME_CLOSE => String::from_utf8(payload.to_vec())
                .map(Self::Close)
                .map_err(|_| RelayFrameError::InvalidUtf8),
            other => Err(RelayFrameError::UnknownType(other)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RelayFrameError {
    #[error("trame vide")]
    Empty,
    #[error("type de trame inconnu : {0}")]
    UnknownType(u8),
    #[error("motif de fermeture non UTF-8")]
    InvalidUtf8,
}

/// Messages de contrôle d'un terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TerminalControl {
    Resize {
        cols: u16,
        rows: u16,
    },
    /// Le processus du terminal s'est terminé.
    Exited {
        exit_code: Option<i32>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_numeros_de_canaux_sont_stables_et_reversibles() {
        for kind in [
            ChannelKind::Terminal,
            ChannelKind::Desktop,
            ChannelKind::Files,
        ] {
            assert_eq!(ChannelKind::from_code(kind.code()), Some(kind));
        }
        assert_eq!(ChannelKind::Terminal.code(), 1);
        assert_eq!(ChannelKind::Desktop.code(), 2);
        assert_eq!(ChannelKind::Files.code(), 3);
        assert_eq!(ChannelKind::from_code(0), None);
        assert_eq!(ChannelKind::from_code(99), None);
    }

    #[test]
    fn les_trames_binaires_font_l_aller_retour() {
        for frame in [
            RelayFrame::Data(vec![0, 1, 2, 255]),
            RelayFrame::Data(Vec::new()),
            RelayFrame::Control(br#"{"type":"resize","cols":120,"rows":40}"#.to_vec()),
            RelayFrame::Close("session terminée".into()),
        ] {
            assert_eq!(RelayFrame::decode(&frame.encode()), Ok(frame));
        }
    }

    #[test]
    fn une_trame_invalide_est_refusee() {
        assert_eq!(RelayFrame::decode(&[]), Err(RelayFrameError::Empty));
        assert_eq!(
            RelayFrame::decode(&[9, 1]),
            Err(RelayFrameError::UnknownType(9))
        );
        assert_eq!(
            RelayFrame::decode(&[2, 0xff]),
            Err(RelayFrameError::InvalidUtf8)
        );
    }

    #[test]
    fn les_parametres_donnent_leur_type_de_canal() {
        let params = ChannelParams::Terminal(TerminalParams {
            shell: Shell::PowerShell,
            context: ExecContext::System,
            cols: 120,
            rows: 40,
            operator_name: "tech@exemple.fr".into(),
        });
        assert_eq!(params.kind(), ChannelKind::Terminal);
        let json = serde_json::to_value(&params).expect("json");
        assert_eq!(json["kind"], "terminal");
        assert_eq!(json["context"], "system");
        assert_eq!(json["operator_name"], "tech@exemple.fr");
        assert_eq!(
            serde_json::from_value::<ChannelParams>(json).expect("lecture"),
            params
        );
        assert_eq!(ChannelParams::Files.kind(), ChannelKind::Files);
    }

    #[test]
    fn la_vue_seule_est_un_ajout_compatible() {
        // Ordre d'un serveur antérieur au champ : session ordinaire, avec la main.
        let json = serde_json::json!({
            "kind": "desktop", "consent": "ask", "operator_name": "tech@exemple.fr"
        });
        let ChannelParams::Desktop(params) =
            serde_json::from_value::<ChannelParams>(json.clone()).expect("lecture")
        else {
            panic!("paramètres de bureau attendus");
        };
        assert!(!params.view_only);
        // Une session ordinaire s'écrit comme avant : un agent antérieur la lit.
        assert_eq!(
            serde_json::to_value(ChannelParams::Desktop(params.clone())).expect("json"),
            json
        );
        let view_only = ChannelParams::Desktop(DesktopParams {
            view_only: true,
            ..params
        });
        let json = serde_json::to_value(&view_only).expect("json");
        assert_eq!(json["view_only"], true);
        assert_eq!(
            serde_json::from_value::<ChannelParams>(json).expect("lecture"),
            view_only
        );
    }

    #[test]
    fn un_terminal_sans_technicien_reste_lisible() {
        // Ordre d'un serveur antérieur au champ : nom vide, rien d'autre ne change.
        let json = serde_json::json!({
            "kind": "terminal", "shell": "bash", "context": "system", "cols": 80, "rows": 24
        });
        let ChannelParams::Terminal(params) =
            serde_json::from_value::<ChannelParams>(json).expect("lecture")
        else {
            panic!("terminal attendu");
        };
        assert_eq!(params.operator_name, "");
        let json = serde_json::to_value(ChannelParams::Terminal(params)).expect("json");
        assert!(json.get("operator_name").is_none(), "{json}");
    }

    #[test]
    fn le_controle_du_terminal_s_encode() {
        let json =
            serde_json::to_value(TerminalControl::Resize { cols: 80, rows: 24 }).expect("json");
        assert_eq!(
            json,
            serde_json::json!({"type": "resize", "cols": 80, "rows": 24})
        );
    }
}
