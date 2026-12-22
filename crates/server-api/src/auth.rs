//! Chaîne de chaque requête (CDC annexe C.7), dans l'ordre :
//!
//! 1. IP du client par [`client_ip`] : `X-Forwarded-For` n'est lu que derrière un proxy déclaré de
//!    confiance ;
//! 2. jeton `Authorization: Bearer` vérifié localement (401 sinon). Pour l'ouverture d'un
//!    WebSocket depuis un navigateur, qui ne peut pas poser cet en-tête, le jeton peut venir du
//!    sous-protocole offert `rmm.bearer.<jeton>` (seulement sur une demande `Upgrade: websocket`) ;
//! 3. organisation active exigée (C1, 403 sinon) et rôle connu ;
//! 4. [`OrgScope::from_verified_claims`], avec l'IP source (journalisée par l'audit) ;
//! 5. liste d'IP de l'organisation (S14, 403 `ip_not_allowed`, refus audité), puis interrupteurs des
//!    fonctionnalités de l'organisation, posés sur la portée (ADR 0026) ; enfin, pendant une
//!    session de dépannage visuel d'un agent IA pour la personne, toute requête autre qu'une
//!    lecture est refusée (409 `ai_session_open`, issue #49, refus audité
//!    `auth.ai_session.denied`), sauf arrêter, refuser, annuler ;
//! 6. capacité exigée par la route ([`Need`], 403 `forbidden`, ou 403 `feature_disabled` si le rôle
//!    la donne mais que l'organisation a coupé la fonctionnalité ; refus audité) — **avant** la
//!    lecture du corps, pour qu'un rôle refusé reçoive 403 quel que soit ce qu'il envoie ;
//! 7. couche d'accès aux données, qui filtre par l'organisation de la portée (404 pour une ressource
//!    d'une autre organisation, jamais 403).

use std::marker::PhantomData;
use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequest, FromRequestParts, Request};
use axum::http::header::{AUTHORIZATION, SEC_WEBSOCKET_PROTOCOL, UPGRADE};
use axum::http::request::Parts;
use axum::http::{Extensions, HeaderMap, StatusCode};
use rmm_server_core::ip::client_ip;
use rmm_server_core::{
    AuditEvent, Capability, GlobalRole, OrgId, OrgRole, OrgScope, Outcome, UserId,
};
use serde::de::DeserializeOwned;
use serde_json::json;

use crate::error::ApiError;
use crate::state::ApiState;

/// Requête authentifiée, dans une organisation, depuis une IP autorisée.
#[derive(Debug, Clone)]
pub struct Ctx {
    pub scope: OrgScope,
    pub role: OrgRole,
    /// Rôle global (plugin `admin` de Better Auth) : ne donne aucun droit dans l'organisation,
    /// seulement sur les ressources de l'instance (versions d'agent publiées).
    pub global_role: GlobalRole,
    pub email: String,
    pub client_ip: IpAddr,
    /// Connexion de la session de la console, secondes Unix (revendication `auth_time`). Toujours
    /// absente pour un appel du serveur MCP : un jeton MCP ne peut pas valider une action.
    pub auth_time: Option<i64>,
    /// Expiration du jeton présenté, secondes Unix (`exp`) : échéance de l'autorisation d'une
    /// jambe spectateur du relais (#99). Absente pour un appel du serveur MCP.
    pub token_expires_at: Option<i64>,
    /// Route HTTP de la requête, posée par l'extracteur [`Need`] : méthode et gabarit de chemin,
    /// repris par l'audit d'un refus (`auth.ai_session.denied`, issue #49). Absente pour un appel
    /// du serveur MCP, que `mcp.tool_call` inscrit déjà au journal.
    pub route: Option<RequestRoute>,
}

/// Méthode et gabarit de chemin d'une requête HTTP, tels que les a reconnus le routeur
/// (`/api/v1/scripts/{id}` en production) : jamais l'URI reçue, dont le texte vient du client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestRoute {
    pub method: String,
    pub path: String,
}

impl RequestRoute {
    /// Route de la requête. Hors d'une route reconnue (impossible derrière le routeur), le chemin
    /// est vide plutôt que l'URI reçue.
    pub(crate) fn of(parts: &Parts) -> Self {
        Self {
            method: parts.method.as_str().to_owned(),
            path: parts
                .extensions
                .get::<axum::extract::MatchedPath>()
                .map_or_else(String::new, |matched| matched.as_str().to_owned()),
        }
    }
}

impl Ctx {
    /// Exige une capacité ; un refus est audité. Refusée par un interrupteur de l'organisation, la
    /// capacité donne `feature_disabled` (la console le dit autrement qu'un refus du rôle).
    pub async fn require(&self, state: &ApiState, capability: Capability) -> Result<(), ApiError> {
        if self.scope.can(capability) {
            return Ok(());
        }
        let feature = self.scope.disabled_feature(capability);
        let mut details = json!({ "capability": crate::dto::CapabilityDto::from(capability) });
        if let Some(feature) = feature {
            details["feature"] = json!(feature.as_str());
        }
        audit_denial(
            state,
            &self.scope,
            AuditEvent::new("authz.denied")
                .outcome(Outcome::Denied)
                .details(details),
        )
        .await;
        Err(match feature {
            Some(_) => ApiError::feature_disabled(),
            None => ApiError::forbidden(),
        })
    }

    /// Exige une capacité **au rôle seul**, interrupteur de l'organisation ignoré
    /// ([`OrgScope::can_by_role`]) : pour arrêter ce qui tourne déjà (#57). Un refus est audité.
    pub async fn require_role(
        &self,
        state: &ApiState,
        capability: Capability,
    ) -> Result<(), ApiError> {
        if self.scope.can_by_role(capability) {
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

    /// Exige l'administration de l'instance (ressources hors organisation : versions d'agent
    /// publiées) ; un refus est audité dans l'organisation active.
    pub async fn require_instance_admin(&self, state: &ApiState) -> Result<(), ApiError> {
        if self.global_role == GlobalRole::Admin {
            return Ok(());
        }
        audit_denial(
            state,
            &self.scope,
            AuditEvent::new("authz.denied")
                .outcome(Outcome::Denied)
                .details(json!({ "capability": "instance_admin" })),
        )
        .await;
        Err(ApiError::forbidden())
    }
}

/// Enregistre un refus. Un échec d'écriture est journalisé, et la requête reste refusée.
///
/// Écriture bornée par (organisation, acteur, action) et par fenêtre (#31,
/// [`crate::denials`]) : au-delà de la limite, les refus sont comptés, pas écrits ; une entrée
/// `audit.denials_throttled` l'annonce, puis en donne le compte à la fenêtre suivante.
pub(crate) async fn audit_denial(state: &ApiState, scope: &OrgScope, event: AuditEvent) {
    let action = event.action;
    let decision = state.denials().check(
        scope.org_id().as_str(),
        &scope.actor().id(),
        action,
        std::time::Instant::now(),
    );
    let window = crate::denials::WINDOW.as_secs();
    if decision.suppressed_before > 0 {
        let summary = AuditEvent::new("audit.denials_throttled")
            .outcome(Outcome::Denied)
            .details(json!({
                "phase": "summary",
                "action": action,
                "suppressed": decision.suppressed_before,
                "window_secs": window,
            }));
        write_denial(state, scope, summary).await;
    }
    if decision.record {
        write_denial(state, scope, event).await;
    }
    if decision.throttle_started {
        let start = AuditEvent::new("audit.denials_throttled")
            .outcome(Outcome::Denied)
            .details(json!({
                "phase": "start",
                "action": action,
                "limit": crate::denials::LIMIT,
                "window_secs": window,
            }));
        write_denial(state, scope, start).await;
    }
}

async fn write_denial(state: &ApiState, scope: &OrgScope, event: AuditEvent) {
    if let Err(error) = state.db().record_audit(scope, event).await {
        tracing::error!(?error, "refus non enregistré dans le journal d'audit");
    }
}

/// Ce qu'exige une route, en plus d'être authentifié.
pub trait Requirement: Send + Sync + 'static {
    const CAPABILITY: Option<Capability>;
    /// La capacité s'exige au rôle seul, sans l'interrupteur de l'organisation (#57).
    const ROLE_ONLY: bool = false;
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
        OpenTerminal => Some(Capability::OpenTerminal);
        RemoteControl => Some(Capability::RemoteControl);
        ManageScripts => Some(Capability::ManageScripts);
        ReadEventLogs => Some(Capability::ReadEventLogs);
        ManageEnrollment => Some(Capability::ManageEnrollment);
        ManageIpAllowlist => Some(Capability::ManageIpAllowlist);
        ViewAudit => Some(Capability::ViewAudit);
        ManagePackages => Some(Capability::ManagePackages);
        InstallPatches => Some(Capability::InstallPatches);
        TransferFiles => Some(Capability::TransferFiles);
        ManageBilling => Some(Capability::ManageBilling);
        ManageAiAccess => Some(Capability::ManageAiAccess);
        ManageTerminalRecording => Some(Capability::ManageTerminalRecording);
        ManageDownloadPage => Some(Capability::ManageDownloadPage);
        ManageFeatures => Some(Capability::ManageFeatures);
    }

    /// `RunCommands` au **rôle seul**, interrupteur `scripts` ignoré : suivre et arrêter ce qui
    /// tourne déjà (annuler une exécution, lire et arrêter les demandes d'agents IA). Couper une
    /// fonctionnalité n'empêche jamais d'arrêter (#57).
    #[derive(Debug)]
    pub struct StopCommands;

    impl Requirement for StopCommands {
        const CAPABILITY: Option<Capability> = Some(Capability::RunCommands);
        const ROLE_ONLY: bool = true;
    }
}

/// Extracteur : requête authentifiée qui a la capacité exigée par `R`.
///
/// Les gestionnaires le déstructurent (`Need(ctx, _)`), mais nul ne peut en fabriquer un hors de ce
/// module : le second champ, [`Checked`], n'a pas de constructeur public. Les seuls chemins sont
/// l'extracteur et [`Need::checked`], qui exigent tous deux la capacité de `R`.
#[derive(Debug)]
pub struct Need<R>(pub Ctx, pub Checked<R>);

/// Preuve que la capacité de `R` a été exigée. Champ privé : ne se construit que dans ce module.
#[derive(Debug)]
pub struct Checked<R>(PhantomData<R>);

impl<R: Requirement> Need<R> {
    /// Exige la capacité de `R` pour un contexte déjà établi (serveur MCP), puis rend le `Need` à
    /// passer au gestionnaire. Un refus est audité (`authz.denied`), comme dans l'extracteur.
    pub(crate) async fn checked(ctx: Ctx, state: &ApiState) -> Result<Self, ApiError> {
        match R::CAPABILITY {
            Some(capability) if R::ROLE_ONLY => ctx.require_role(state, capability).await?,
            Some(capability) => ctx.require(state, capability).await?,
            None => {}
        }
        Ok(Self(ctx, Checked(PhantomData)))
    }
}

impl Need<need::RunCommands> {
    /// `RunCommands` exigé avec l'interrupteur vaut a fortiori au rôle seul.
    pub(crate) fn into_stop(self) -> Need<need::StopCommands> {
        Need(self.0, Checked(PhantomData))
    }
}

impl<R: Requirement> FromRequestParts<ApiState> for Need<R> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &ApiState) -> Result<Self, ApiError> {
        let mut ctx = authenticate(parts, state).await?;
        ctx.route = Some(RequestRoute::of(parts));
        // Issue #49 : pendant une session de dépannage visuel d'un agent IA pour la personne, sa
        // console ne fait que lire (sauf arrêter, refuser, annuler). Avant la capacité : la
        // réponse ne dépend pas du rôle, et le refus est audité seul (jamais `authz.denied` en plus).
        crate::ai_desktop::refuse_console_write(parts, state, &ctx).await?;
        Self::checked(ctx, state).await
    }
}

/// IP du client (étape 1 de la chaîne) : l'adresse du pair, ou `X-Forwarded-For` derrière un proxy
/// déclaré de confiance. Sans adresse du pair (serveur lancé sans `ConnectInfo`), la requête est
/// refusée : la liste d'IP ne peut pas être appliquée. Partagée avec le serveur MCP.
pub(crate) fn request_ip(
    extensions: &Extensions,
    headers: &HeaderMap,
    state: &ApiState,
) -> Result<IpAddr, ApiError> {
    let peer = extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip())
        .ok_or_else(|| {
            tracing::error!(
                "adresse du pair absente : servir avec into_make_service_with_connect_info"
            );
            ApiError::internal()
        })?;
    let forwarded: Vec<&str> = headers
        .get_all("x-forwarded-for")
        .iter()
        .map(|value| value.to_str())
        .collect::<Result<_, _>>()
        .map_err(|_| ApiError::invalid("en-tête X-Forwarded-For illisible"))?;
    client_ip(peer, &forwarded, state.trusted_proxies())
        .map_err(|_| ApiError::invalid("en-tête X-Forwarded-For illisible"))
}

/// Refus d'une organisation résiliée (issue #234) : fermée à ses membres dès la fin de contrat,
/// jeton déjà émis compris.
pub(crate) fn organization_closed() -> ApiError {
    ApiError::new(
        StatusCode::FORBIDDEN,
        "organization_closed",
        "organisation résiliée : son accès est fermé",
    )
}

/// Pose sur la portée les interrupteurs de son organisation, relus en base (ADR 0026), après avoir
/// vérifié qu'elle n'est pas résiliée (403 `organization_closed`, issue #234). Partagée avec le
/// serveur MCP.
pub(crate) async fn with_org_features(
    state: &ApiState,
    scope: OrgScope,
) -> Result<OrgScope, ApiError> {
    if state.db().organization_closed(scope.org_id()).await? {
        return Err(organization_closed());
    }
    let features = state.db().org_features(&scope).await?;
    Ok(scope.with_features(features))
}

/// Portée d'un membre (étapes 3 et 4 de la chaîne), à partir de revendications **déjà vérifiées** :
/// rôle connu (403 `unknown_role` sinon), identifiants valides. Partagée avec le serveur MCP.
pub(crate) fn member_scope(
    org_id: &str,
    user_id: &str,
    org_role: &str,
    ip: IpAddr,
) -> Result<(OrgScope, OrgRole), ApiError> {
    let role = OrgRole::from_better_auth(org_role).map_err(|_| {
        ApiError::new(
            StatusCode::FORBIDDEN,
            "unknown_role",
            "rôle d'organisation inconnu",
        )
    })?;
    let org_id = OrgId::new(org_id).map_err(|_| ApiError::unauthenticated())?;
    let user = UserId::new(user_id).map_err(|_| ApiError::unauthenticated())?;
    let scope = OrgScope::from_verified_claims(org_id, user, role).with_source_ip(ip);
    Ok((scope, role))
}

async fn authenticate(parts: &Parts, state: &ApiState) -> Result<Ctx, ApiError> {
    // 1. IP du client.
    let ip = request_ip(&parts.extensions, &parts.headers, state)?;

    // 2. Jeton.
    let token = bearer_token(parts).ok_or_else(ApiError::unauthenticated)?;
    authenticate_token(state, &token, ip).await
}

/// Étapes 2 à 5 de la chaîne pour un jeton déjà extrait et l'IP du client : vérification du jeton,
/// organisation active, portée, liste d'IP, interrupteurs. Sert aussi à revérifier le technicien
/// d'une jambe spectateur du relais avec le jeton neuf qu'il présente (#99).
pub(crate) async fn authenticate_token(
    state: &ApiState,
    token: &str,
    ip: IpAddr,
) -> Result<Ctx, ApiError> {
    let claims = state.verifier().verify(token).await.map_err(|error| {
        tracing::debug!(reason = error.kind(), "jeton refusé");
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

    // 4. Portée.
    let (scope, role) = member_scope(org.org_id.as_str(), &org.user_id, &org.org_role, ip)?;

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
    let scope = with_org_features(state, scope).await?;

    Ok(Ctx {
        scope,
        role,
        global_role: GlobalRole::from_better_auth(claims.user_role.as_deref()),
        email: claims.email,
        client_ip: ip,
        auth_time: claims.auth_time,
        token_expires_at: Some(claims.expires_at),
        route: None,
    })
}

/// Préfixe du sous-protocole WebSocket qui porte le jeton d'un navigateur.
pub const BEARER_SUBPROTOCOL_PREFIX: &str = "rmm.bearer.";

/// Jeton de la requête : `Authorization: Bearer`, ou, pour l'ouverture d'un WebSocket seulement, le
/// sous-protocole offert `rmm.bearer.<jeton>` (un navigateur ne peut pas poser d'en-tête
/// `Authorization` sur un WebSocket). Le jeton n'est jamais lu dans l'URL : elle finit dans les
/// journaux des proxys.
fn bearer_token(parts: &Parts) -> Option<String> {
    if parts.headers.contains_key(AUTHORIZATION) {
        return authorization_bearer(&parts.headers);
    }
    let upgrade = parts
        .headers
        .get(UPGRADE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case("websocket"));
    if !upgrade {
        return None;
    }
    parts
        .headers
        .get_all(SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .find_map(|protocol| protocol.trim().strip_prefix(BEARER_SUBPROTOCOL_PREFIX))
        .and_then(non_empty)
}

fn non_empty(token: &str) -> Option<String> {
    let token = token.trim();
    (!token.is_empty()).then(|| token.to_owned())
}

/// Jeton de l'en-tête `Authorization: Bearer` seul (le serveur MCP n'en accepte pas d'autre).
pub(crate) fn authorization_bearer(headers: &HeaderMap) -> Option<String> {
    headers
        .get(AUTHORIZATION)?
        .to_str()
        .ok()
        .and_then(|value| value.strip_prefix("Bearer "))
        .and_then(non_empty)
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

#[cfg(test)]
mod tests {
    use axum::http::Request;

    use super::*;

    fn parts(headers: &[(&str, &str)]) -> Parts {
        let mut request = Request::builder().uri("/x");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request.body(()).expect("requête").into_parts().0
    }

    #[test]
    fn le_jeton_vient_de_l_en_tete_ou_du_sous_protocole_d_un_websocket() {
        assert_eq!(
            bearer_token(&parts(&[("authorization", "Bearer abc")])).as_deref(),
            Some("abc")
        );
        assert_eq!(
            bearer_token(&parts(&[("authorization", "Basic abc")])),
            None
        );
        assert_eq!(bearer_token(&parts(&[("authorization", "Bearer  ")])), None);

        let websocket = [
            ("upgrade", "websocket"),
            (
                "sec-websocket-protocol",
                "rmm.relay.v1, rmm.bearer.e30.e30.c2ln",
            ),
        ];
        assert_eq!(
            bearer_token(&parts(&websocket)).as_deref(),
            Some("e30.e30.c2ln")
        );
        // Hors ouverture de WebSocket, le sous-protocole n'est pas lu.
        assert_eq!(
            bearer_token(&parts(&[(
                "sec-websocket-protocol",
                "rmm.bearer.e30.e30.c2ln"
            )])),
            None
        );
        // L'en-tête Authorization, s'il est là, prime (et seul lui compte).
        let both = [
            ("authorization", "Basic x"),
            ("upgrade", "websocket"),
            ("sec-websocket-protocol", "rmm.bearer.e30.e30.c2ln"),
        ];
        assert_eq!(bearer_token(&parts(&both)), None);
        assert_eq!(
            bearer_token(&parts(&[
                ("upgrade", "websocket"),
                ("sec-websocket-protocol", "rmm.relay.v1")
            ])),
            None
        );
    }
}
