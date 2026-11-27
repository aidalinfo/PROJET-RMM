//! Chaîne de chaque requête (CDC annexe C.7), dans l'ordre :
//!
//! 1. IP du client par [`client_ip`] : `X-Forwarded-For` n'est lu que derrière un proxy déclaré de
//!    confiance ;
//! 2. jeton `Authorization: Bearer` vérifié localement (401 sinon) ;
//! 3. organisation active exigée (C1, 403 sinon) et rôle connu ;
//! 4. [`OrgScope::from_verified_claims`], avec l'IP source (journalisée par l'audit) ;
//! 5. liste d'IP de l'organisation (S14, 403 `ip_not_allowed`, refus audité) ;
//! 6. capacité exigée par la route ([`Need`], 403 `forbidden`, refus audité) — **avant** la lecture
//!    du corps, pour qu'un rôle refusé reçoive 403 quel que soit ce qu'il envoie ;
//! 7. couche d'accès aux données, qui filtre par l'organisation de la portée (404 pour une ressource
//!    d'une autre organisation, jamais 403).

use std::marker::PhantomData;
use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequest, FromRequestParts, Request};
use axum::http::StatusCode;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use rmm_server_core::ip::client_ip;
use rmm_server_core::{AuditEvent, Capability, OrgId, OrgRole, OrgScope, Outcome, UserId};
use serde::de::DeserializeOwned;
use serde_json::json;

use crate::error::ApiError;
use crate::state::ApiState;

/// Requête authentifiée, dans une organisation, depuis une IP autorisée.
#[derive(Debug, Clone)]
pub struct Ctx {
    pub scope: OrgScope,
    pub role: OrgRole,
    pub email: String,
    pub client_ip: IpAddr,
}

impl Ctx {
    /// Exige une capacité ; un refus est audité.
    pub async fn require(&self, state: &ApiState, capability: Capability) -> Result<(), ApiError> {
        if self.scope.can(capability) {
            return Ok(());
        }
        audit_denial(
            state,
            &self.scope,
            AuditEvent::new("authz.denied")
                .outcome(Outcome::Denied)
                .details(json!({ "capability": crate::dto::CapabilityDto::from(capability) })),
        )
        .await;
        Err(ApiError::forbidden())
    }
}

/// Enregistre un refus. Un échec d'écriture est journalisé, et la requête reste refusée.
pub(crate) async fn audit_denial(state: &ApiState, scope: &OrgScope, event: AuditEvent) {
    if let Err(error) = state.db().record_audit(scope, event).await {
        tracing::error!(?error, "refus non enregistré dans le journal d'audit");
    }
}

/// Ce qu'exige une route, en plus d'être authentifié.
pub trait Requirement: Send + Sync + 'static {
    const CAPABILITY: Option<Capability>;
}

/// Marqueurs de [`Requirement`], un par capacité utilisée par l'API.
pub mod need {
    use rmm_server_core::Capability;

    use super::Requirement;

    macro_rules! requirement {
        ($($(#[$meta:meta])* $name:ident => $capability:expr;)*) => {
            $(
                $(#[$meta])*
                #[derive(Debug)]
                pub struct $name;

                impl Requirement for $name {
                    const CAPABILITY: Option<Capability> = $capability;
                }
            )*
        };
    }

    requirement! {
        /// Authentifié, sans capacité particulière.
        Authenticated => None;
        ViewMachines => Some(Capability::ViewMachines);
        ManageMachines => Some(Capability::ManageMachines);
        RunCommands => Some(Capability::RunCommands);
        ManageScripts => Some(Capability::ManageScripts);
        ReadEventLogs => Some(Capability::ReadEventLogs);
        ManageEnrollment => Some(Capability::ManageEnrollment);
        ManageIpAllowlist => Some(Capability::ManageIpAllowlist);
        ViewAudit => Some(Capability::ViewAudit);
    }
}

/// Extracteur : requête authentifiée qui a la capacité exigée par `R`.
#[derive(Debug)]
pub struct Need<R>(pub Ctx, pub PhantomData<R>);

impl<R: Requirement> FromRequestParts<ApiState> for Need<R> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &ApiState) -> Result<Self, ApiError> {
        let ctx = authenticate(parts, state).await?;
        if let Some(capability) = R::CAPABILITY {
            ctx.require(state, capability).await?;
        }
        Ok(Self(ctx, PhantomData))
    }
}

async fn authenticate(parts: &Parts, state: &ApiState) -> Result<Ctx, ApiError> {
    // 1. IP du client. Sans adresse du pair (serveur lancé sans `ConnectInfo`), on refuse : la
    //    liste d'IP ne peut pas être appliquée.
    let peer = parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip())
        .ok_or_else(|| {
            tracing::error!(
                "adresse du pair absente : servir avec into_make_service_with_connect_info"
            );
            ApiError::internal()
        })?;
    let forwarded: Vec<&str> = parts
        .headers
        .get_all("x-forwarded-for")
        .iter()
        .map(|value| value.to_str())
        .collect::<Result<_, _>>()
        .map_err(|_| ApiError::invalid("en-tête X-Forwarded-For illisible"))?;
    let ip = client_ip(peer, &forwarded, state.trusted_proxies())
        .map_err(|_| ApiError::invalid("en-tête X-Forwarded-For illisible"))?;

    // 2. Jeton.
    let token = parts
        .headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .ok_or_else(ApiError::unauthenticated)?;
    let claims = state.verifier().verify(token).await.map_err(|error| {
        tracing::debug!(%error, "jeton refusé");
        ApiError::unauthenticated()
    })?;

    // 3. Organisation active et rôle (C1).
    let org = claims.require_org().map_err(|_| {
        ApiError::new(
            StatusCode::FORBIDDEN,
            "no_active_organization",
            "aucune organisation active : choisissez une organisation",
        )
    })?;
    let role = OrgRole::from_better_auth(&org.org_role).map_err(|_| {
        ApiError::new(
            StatusCode::FORBIDDEN,
            "unknown_role",
            "rôle d'organisation inconnu",
        )
    })?;
    let org_id = OrgId::new(org.org_id.as_str()).map_err(|_| ApiError::unauthenticated())?;
    let user = UserId::new(org.user_id).map_err(|_| ApiError::unauthenticated())?;

    // 4. Portée.
    let scope = OrgScope::from_verified_claims(org_id, user, role).with_source_ip(ip);

    // 5. Liste d'IP de l'organisation (S14).
    if !state.db().check_operator_ip(&scope, ip).await?.permits() {
        audit_denial(
            state,
            &scope,
            AuditEvent::new("operator_ip.denied").outcome(Outcome::Denied),
        )
        .await;
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "ip_not_allowed",
            "adresse IP non autorisée pour cette organisation",
        ));
    }

    Ok(Ctx {
        scope,
        role,
        email: claims.email,
        client_ip: ip,
    })
}

/// Corps JSON ; un corps illisible donne une erreur au format de l'API.
#[derive(Debug)]
pub struct ApiJson<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for ApiJson<T> {
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, ApiError> {
        axum::Json::<T>::from_request(req, state)
            .await
            .map(|axum::Json(value)| Self(value))
            .map_err(|rejection| {
                ApiError::new(rejection.status(), "invalid_body", rejection.body_text())
            })
    }
}

/// Paramètres de requête ; illisibles, ils donnent une erreur au format de l'API.
#[derive(Debug)]
pub struct ApiQuery<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequestParts<S> for ApiQuery<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        axum::extract::Query::<T>::from_request_parts(parts, state)
            .await
            .map(|axum::extract::Query(value)| Self(value))
            .map_err(|rejection| ApiError::invalid(rejection.body_text()))
    }
}

/// Paramètres de chemin ; illisibles (identifiant mal formé), ils donnent 400.
#[derive(Debug)]
pub struct ApiPath<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned + Send> FromRequestParts<S> for ApiPath<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        axum::extract::Path::<T>::from_request_parts(parts, state)
            .await
            .map(|axum::extract::Path(value)| Self(value))
            .map_err(|_| ApiError::invalid("identifiant mal formé"))
    }
}
