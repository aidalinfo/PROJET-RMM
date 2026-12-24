//! Erreurs de la lecture des journaux.

/// Erreur de la lecture d'un journal d'événements.
///
/// Portable : aucune variante ne contient de type du crate `windows`, pour que l'erreur compile et
/// se sérialise aussi sur Linux. Les codes Win32 non reconnus sont gardés tels quels (`Win32`).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EventLogError {
    /// Nom de journal vide, trop long ou contenant un caractère interdit.
    #[error("nom de journal invalide : {0:?}")]
    InvalidChannel(String),

    /// Nom libre qui désigne un journal standard (casse, blancs ou pliages Unicode près) : ce
    /// journal se demande par sa variante dédiée, que le serveur contrôle.
    #[error("journal standard {standard} demandé comme journal libre ({name:?})")]
    StandardChannel {
        /// Nom reçu.
        name: String,
        /// Journal standard désigné.
        standard: &'static str,
    },

    /// Valeur de filtre refusée avant d'atteindre le système (jamais injectée dans l'XPath).
    #[error("filtre invalide ({field}) : {reason}")]
    InvalidFilter {
        /// Champ du filtre en cause.
        field: &'static str,
        /// Raison du refus.
        reason: &'static str,
    },

    /// Taille de page nulle.
    #[error("taille de page invalide : {0}")]
    InvalidPageSize(u32),

    /// XML d'événement mal formé.
    #[error("XML d'événement invalide : {0}")]
    InvalidXml(String),

    /// Champ obligatoire absent ou illisible dans le XML d'un événement.
    #[error("champ « {0} » absent ou invalide dans l'événement")]
    InvalidField(&'static str),

    /// Le journal demandé n'existe pas sur ce poste.
    #[error("journal introuvable : {0}")]
    ChannelNotFound(String),

    /// Le compte de l'agent n'a pas le droit de lire ce journal.
    #[error("accès refusé au journal {0}")]
    AccessDenied(String),

    /// Le journal existe mais est désactivé sur ce poste (`wevtutil gl <journal>` : `enabled:
    /// false`) : rien n'y est écrit. Signalé au lieu d'une page vide ou d'un échec Win32 opaque.
    #[error(
        "journal {0} désactivé sur ce poste : aucun événement n'y est écrit \
         (activation par un administrateur : wevtutil sl \"{0}\" /e:true)"
    )]
    ChannelDisabled(String),

    /// Journal analytique ou de débogage **activé** : Windows n'en permet la lecture qu'une fois
    /// désactivé (`ERROR_EVT_INVALID_OPERATION_OVER_ENABLED_DIRECT_CHANNEL`).
    #[error(
        "journal {0} analytique ou de débogage en cours d'écriture : lisible seulement une fois \
         désactivé (wevtutil sl \"{0}\" /e:false)"
    )]
    DirectChannelEnabled(String),

    /// Le système a refusé la requête XPath.
    #[error("requête refusée par le système : {0}")]
    InvalidQuery(String),

    /// `EvtNext` n'a rien rendu dans le délai imparti, ou aucun événement lisible n'a été trouvé avant
    /// l'échéance de la page.
    #[error("délai dépassé pendant la lecture du journal")]
    Timeout,

    /// Texte rendu par le système qui n'est pas de l'UTF-16 valide.
    #[error("texte UTF-16 invalide rendu par {0}")]
    InvalidUtf16(&'static str),

    /// Autre échec d'un appel Win32.
    #[error("échec de {call} : HRESULT {code:#010x} ({message})")]
    Win32 {
        /// Fonction appelée.
        call: &'static str,
        /// HRESULT renvoyé.
        code: u32,
        /// Message système associé.
        message: String,
    },
}

/// Codes Win32 traduits par [`EventLogError::from_win32`]. Portables (testés sous Linux) ; leurs
/// valeurs sont vérifiées à la compilation contre le crate `windows` dans `native`.
pub mod win32 {
    pub const ACCESS_DENIED: u32 = 5;
    pub const TIMEOUT: u32 = 1460;
    pub const EVT_INVALID_CHANNEL_PATH: u32 = 15000;
    pub const EVT_INVALID_QUERY: u32 = 15001;
    pub const EVT_CHANNEL_NOT_FOUND: u32 = 15007;
    pub const EVT_INVALID_OPERATION_OVER_ENABLED_DIRECT_CHANNEL: u32 = 15022;
}

impl EventLogError {
    /// Traduit l'échec d'un appel Win32 (`call`, portant sur `subject` : journal ou fournisseur)
    /// en erreur typée. `win32` : code Win32 si le HRESULT en porte un. Un code non reconnu est
    /// gardé tel quel (`Win32`), avec le message système.
    pub fn from_win32(
        call: &'static str,
        subject: &str,
        win32: Option<u32>,
        hresult: u32,
        message: String,
    ) -> Self {
        match win32 {
            Some(win32::EVT_CHANNEL_NOT_FOUND | win32::EVT_INVALID_CHANNEL_PATH) => {
                Self::ChannelNotFound(subject.to_owned())
            }
            Some(win32::ACCESS_DENIED) => Self::AccessDenied(subject.to_owned()),
            Some(win32::EVT_INVALID_QUERY) => Self::InvalidQuery(subject.to_owned()),
            Some(win32::TIMEOUT) => Self::Timeout,
            Some(win32::EVT_INVALID_OPERATION_OVER_ENABLED_DIRECT_CHANNEL) => {
                Self::DirectChannelEnabled(subject.to_owned())
            }
            _ => Self::Win32 {
                call,
                code: hresult,
                message,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// HRESULT d'un code Win32 (`HRESULT_FROM_WIN32`).
    fn hresult(code: u32) -> u32 {
        0x8007_0000 | (code & 0xffff)
    }

    fn translate(code: u32) -> EventLogError {
        EventLogError::from_win32(
            "EvtQuery",
            "ForwardedEvents",
            Some(code),
            hresult(code),
            "message système".into(),
        )
    }

    #[test]
    fn les_codes_win32_connus_deviennent_des_erreurs_typees() {
        assert_eq!(
            translate(win32::EVT_CHANNEL_NOT_FOUND),
            EventLogError::ChannelNotFound("ForwardedEvents".into())
        );
        assert_eq!(
            translate(win32::EVT_INVALID_CHANNEL_PATH),
            EventLogError::ChannelNotFound("ForwardedEvents".into())
        );
        assert_eq!(
            translate(win32::ACCESS_DENIED),
            EventLogError::AccessDenied("ForwardedEvents".into())
        );
        assert_eq!(
            translate(win32::EVT_INVALID_QUERY),
            EventLogError::InvalidQuery("ForwardedEvents".into())
        );
        assert_eq!(translate(win32::TIMEOUT), EventLogError::Timeout);
        assert_eq!(
            translate(win32::EVT_INVALID_OPERATION_OVER_ENABLED_DIRECT_CHANNEL),
            EventLogError::DirectChannelEnabled("ForwardedEvents".into())
        );
    }

    #[test]
    fn un_code_inconnu_garde_son_hresult_et_son_message() {
        let error = translate(1234);
        assert_eq!(
            error,
            EventLogError::Win32 {
                call: "EvtQuery",
                code: 0x8007_04d2,
                message: "message système".into(),
            }
        );
        assert_eq!(
            error.to_string(),
            "échec de EvtQuery : HRESULT 0x800704d2 (message système)"
        );
        // HRESULT sans code Win32 (erreur COM) : gardé aussi.
        let error = EventLogError::from_win32("EvtNext", "System", None, 0x8000_4005, "x".into());
        assert!(matches!(
            error,
            EventLogError::Win32 {
                code: 0x8000_4005,
                ..
            }
        ));
    }

    #[test]
    fn un_journal_desactive_est_explique_avec_la_marche_a_suivre() {
        let message = EventLogError::ChannelDisabled("ForwardedEvents".into()).to_string();
        assert!(
            message.contains("journal ForwardedEvents désactivé"),
            "{message}"
        );
        assert!(
            message.contains(r#"wevtutil sl "ForwardedEvents" /e:true"#),
            "{message}"
        );
        let message =
            EventLogError::DirectChannelEnabled("Microsoft-Windows-X/Debug".into()).to_string();
        assert!(message.contains("/e:false"), "{message}");
    }
}
