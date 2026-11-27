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

    /// Le système a refusé la requête XPath.
    #[error("requête refusée par le système : {0}")]
    InvalidQuery(String),

    /// `EvtNext` n'a rien rendu dans le délai imparti.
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
