//! Erreurs de la couche d'accès aux données.

use crate::authz::Capability;

/// Erreur rendue par les fonctions du crate.
///
/// Une ressource d'une autre organisation donne [`Error::NotFound`], exactement comme une ressource
/// inexistante : rendre « interdit » confirmerait son existence (S7).
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("ressource introuvable")]
    NotFound,
    #[error("conflit : {0}")]
    Conflict(&'static str),
    #[error("donnée invalide : {0}")]
    Invalid(String),
    /// Machines désignées une à une dont le système ne convient pas au contenu déployé (paquet
    /// Windows sur Linux, `.rpm` sur Debian…) : le message les nomme.
    #[error("machines incompatibles : {0}")]
    IncompatibleTargets(String),
    /// L'état de la ressource interdit l'opération (demande déjà décidée, expirée, limite
    /// atteinte…) : `code` est l'identifiant stable rendu à l'appelant, `message` l'explique.
    #[error("refusé ({code}) : {message}")]
    Rejected { code: &'static str, message: String },
    /// Le rôle de l'acteur ne donne pas la capacité demandée (point de décision unique : [`crate::authz::decide`]).
    #[error("action refusée : capacité {0:?} non accordée")]
    Forbidden(Capability),
    /// Jeton absent, inconnu, expiré, épuisé ou révoqué : la cause n'est pas dite à l'appelant.
    #[error("enrôlement refusé")]
    EnrollmentRefused,
    /// Agent inconnu, ou machine désactivée.
    #[error("agent refusé")]
    AgentRefused,
    #[error("erreur de base de données")]
    Database(#[source] sqlx::Error),
    #[error("erreur de migration de la base")]
    Migration(#[from] sqlx::migrate::MigrateError),
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        if let sqlx::Error::RowNotFound = error {
            return Self::NotFound;
        }
        if let Some(db) = error.as_database_error() {
            match db.code().as_deref() {
                // unique_violation
                Some("23505") => return Self::Conflict("la ressource existe déjà"),
                // foreign_key_violation, restrict_violation (ON DELETE RESTRICT)
                Some("23503") | Some("23001") => {
                    return Self::Conflict("la ressource est encore référencée");
                }
                // check_violation, invalid_text_representation (ex. CIDR mal formé)
                Some("23514") | Some("22P02") => {
                    return Self::Invalid("valeur refusée par la base".into());
                }
                _ => {}
            }
        }
        crate::metrics::DB_ERRORS.inc(&[crate::metrics::db_error_kind(&error)]);
        Self::Database(error)
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// [`Error::Rejected`] de code `code`.
pub fn rejected(code: &'static str, message: impl Into<String>) -> Error {
    Error::Rejected {
        code,
        message: message.into(),
    }
}

/// Valeur lue en base qui ne correspond à aucune variante connue : la base et le code divergent.
pub(crate) fn unexpected(column: &str, value: &str) -> Error {
    Error::Invalid(format!(
        "valeur inattendue en base pour {column} : {value:?}"
    ))
}
