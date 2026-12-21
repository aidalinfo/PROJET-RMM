//! Contexte de la requête : utilisateur, organisation, rôle et capacités.

use axum::Json;
use rmm_server_core::{Actor, Capability, GlobalRole};

use crate::auth::{Need, need};
use crate::dto::{CapabilityDto, MeDto};
use crate::error::{ApiError, ErrorBody};

/// Contexte courant. La console s'en sert pour masquer les actions que le rôle ne permet pas.
#[utoipa::path(
    get,
    path = "/me",
    tag = "contexte",
    responses(
        (status = 200, body = MeDto),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody)
    )
)]
pub(crate) async fn get_me(
    Need(ctx, _): Need<need::Authenticated>,
) -> Result<Json<MeDto>, ApiError> {
    let user_id = match ctx.scope.actor() {
        Actor::User(user) => user.as_str().to_owned(),
        Actor::System(_) | Actor::Agent(_) => return Err(ApiError::internal()),
    };
    Ok(Json(MeDto {
        user_id,
        email: ctx.email,
        organization_id: ctx.scope.org_id().as_str().to_owned(),
        role: ctx.role.into(),
        capabilities: Capability::ALL
            .into_iter()
            .filter(|capability| ctx.scope.can(*capability))
            .map(CapabilityDto::from)
            .collect(),
        role_capabilities: Capability::ALL
            .into_iter()
            .filter(|capability| ctx.scope.can_by_role(*capability))
            .map(CapabilityDto::from)
            .collect(),
        client_ip: ctx.client_ip.to_string(),
        instance_admin: ctx.global_role == GlobalRole::Admin,
    }))
}
