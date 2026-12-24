//! Erreurs rendues par l'API : corps JSON stable `{ code, message }`, sans fuite d'information.
//!
//! Le `code` est un identifiant stable (la console s'en sert pour choisir son message traduit) ; le
//! `message` est une explication en français, destinée au journal du navigateur, jamais une erreur
//! interne (base, pile d'appels) : celles-ci sont journalisées côté serveur et rendues en `internal`.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use rmm_server_core::DispatchError;
use serde::Serialize;
use utoipa::ToSchema;

/// Corps d'une réponse d'erreur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct ErrorBody {
    /// Identifiant stable de l'erreur (`not_found`, `forbidden`, `ip_not_allowed`…).
    pub code: String,
    /// Explication lisible, sans donnée interne.
    pub message: String,
}

/// Erreur d'un point d'entrée.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{status} {code} : {message}")]
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }

    pub fn status(&self) -> StatusCode {
        self.status
    }

    pub fn code(&self) -> &'static str {
        self.code
    }

    /// Explication lisible, sans donnée interne.
    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn unauthenticated() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "jeton absent, invalide ou expiré",
        )
    }

    /// Refus d'un jeton. Clés de vérification indisponibles (console injoignable au-delà de la borne,
    /// ADR 0040) : 503, le jeton n'est pas en cause ; sinon 401.
    pub fn from_auth(error: &rmm_server_auth::AuthError) -> Self {
        if error.is_unavailable() {
            return Self::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "auth_unavailable",
                "vérification des jetons momentanément indisponible",
            );
        }
        Self::unauthenticated()
    }

    pub fn forbidden() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "action non autorisée pour ce rôle",
        )
    }

    /// Le rôle donne la capacité, mais l'organisation a coupé la fonctionnalité (ADR 0026).
    pub fn feature_disabled() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "feature_disabled",
            "fonctionnalité désactivée pour cette organisation",
        )
    }

    pub fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", "ressource introuvable")
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid", message)
    }

    /// Ordre vers une machine désactivée : refusé, rien n'est envoyé ni mis en file d'attente.
    pub fn machine_disabled() -> Self {
        Self::new(
            StatusCode::CONFLICT,
            "machine_disabled",
            "la machine est désactivée : aucun ordre ne lui est envoyé",
        )
    }

    pub fn internal() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "erreur interne du serveur",
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = ErrorBody {
            code: self.code.to_owned(),
            message: self.message,
        };
        (self.status, Json(body)).into_response()
    }
}

impl From<rmm_server_core::Error> for ApiError {
    fn from(error: rmm_server_core::Error) -> Self {
        use rmm_server_core::Error;
        match error {
            Error::NotFound => Self::not_found(),
            Error::Conflict(message) => Self::new(StatusCode::CONFLICT, "conflict", message),
            Error::Invalid(message) => Self::invalid(message),
            Error::IncompatibleTargets(message) => {
                Self::new(StatusCode::BAD_REQUEST, "incompatible_targets", message)
            }
            Error::Rejected { code, message } => Self::new(StatusCode::CONFLICT, code, message),
            Error::Forbidden(_) => Self::forbidden(),
            // Enrôlement, agent refusé, base, migrations : rien de cela ne concerne l'appelant.
            other => {
                tracing::error!(error = ?other, "erreur de la couche d'accès aux données");
                Self::internal()
            }
        }
    }
}

impl From<DispatchError> for ApiError {
    fn from(error: DispatchError) -> Self {
        match error {
            DispatchError::Offline => Self::new(
                StatusCode::CONFLICT,
                "machine_offline",
                "la machine est hors ligne : rien n'a été mis en file d'attente",
            ),
            DispatchError::Timeout | DispatchError::QueueFull => Self::new(
                StatusCode::GATEWAY_TIMEOUT,
                "agent_timeout",
                "l'agent n'a pas répondu dans le délai",
            ),
            DispatchError::Disconnected => Self::new(
                StatusCode::BAD_GATEWAY,
                "agent_disconnected",
                "l'agent s'est déconnecté avant de répondre",
            ),
            DispatchError::Agent(agent) => Self::new(
                StatusCode::BAD_GATEWAY,
                "agent_error",
                format!("l'agent a refusé la demande : {}", agent.message),
            ),
            DispatchError::NotARequest => {
                tracing::error!("ordre sans identifiant de requête envoyé comme requête");
                Self::internal()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rmm_protocol::messages::{AgentError, AgentErrorCode};
    use rmm_server_core::{Capability, Error};

    use super::*;

    #[test]
    fn les_erreurs_de_la_couche_de_donnees_ont_un_statut_stable() {
        let cases = [
            (Error::NotFound, StatusCode::NOT_FOUND, "not_found"),
            (Error::Conflict("x"), StatusCode::CONFLICT, "conflict"),
            (
                Error::Invalid("x".into()),
                StatusCode::BAD_REQUEST,
                "invalid",
            ),
            (
                Error::IncompatibleTargets("x".into()),
                StatusCode::BAD_REQUEST,
                "incompatible_targets",
            ),
            (
                Error::Rejected {
                    code: "expired",
                    message: "x".into(),
                },
                StatusCode::CONFLICT,
                "expired",
            ),
            (
                Error::Forbidden(Capability::ViewAudit),
                StatusCode::FORBIDDEN,
                "forbidden",
            ),
            (
                Error::AgentRefused,
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
            ),
        ];
        for (error, status, code) in cases {
            let api = ApiError::from(error);
            assert_eq!((api.status(), api.code()), (status, code));
        }
    }

    #[test]
    fn les_erreurs_d_envoi_aux_agents_sont_distinctes() {
        assert_eq!(
            ApiError::from(DispatchError::Offline).code(),
            "machine_offline"
        );
        assert_eq!(
            ApiError::from(DispatchError::Timeout).status(),
            StatusCode::GATEWAY_TIMEOUT
        );
        let agent = ApiError::from(DispatchError::Agent(AgentError {
            code: AgentErrorCode::AccessDenied,
            message: "refusé".into(),
        }));
        assert_eq!(agent.code(), "agent_error");
    }
}
