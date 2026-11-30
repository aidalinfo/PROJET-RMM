//! Accès des agents IA (serveur MCP, ADR 0018) : réglage de l'organisation, désactivé par défaut.
//! Lu par tout membre, changé par owner et admin (audité `ai_access.update`).

use axum::Json;

use crate::auth::{ApiJson, Need, need};
use crate::dto::AiAccessDto;
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

/// L'organisation est-elle ouverte aux agents IA (serveur MCP) ?
#[utoipa::path(
    get,
    path = "/ai-access",
    tag = "accès des agents IA",
    responses((status = 200, body = AiAccessDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn get_ai_access(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
) -> Result<Json<AiAccessDto>, ApiError> {
    let enabled = state.db().ai_access(&ctx.scope).await?;
    Ok(Json(AiAccessDto { enabled }))
}

/// Ouvre ou ferme l'organisation aux agents IA (audité). Fermée, elle n'est plus lisible par le
/// serveur MCP dès l'appel suivant, quels que soient les jetons déjà émis.
#[utoipa::path(
    put,
    path = "/ai-access",
    tag = "accès des agents IA",
    request_body = AiAccessDto,
    responses(
        (status = 200, body = AiAccessDto),
        (status = 400, body = ErrorBody),
        (status = 403, body = ErrorBody)
    )
)]
pub(crate) async fn set_ai_access(
    Need(ctx, _): Need<need::ManageAiAccess>,
    state: State,
    ApiJson(body): ApiJson<AiAccessDto>,
) -> Result<Json<AiAccessDto>, ApiError> {
    state.db().set_ai_access(&ctx.scope, body.enabled).await?;
    Ok(Json(body))
}
