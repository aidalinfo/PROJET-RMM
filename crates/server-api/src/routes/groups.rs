//! Groupes de machines et mode de consentement (S9).

use axum::Json;
use axum::http::StatusCode;
use rmm_server_core::GroupId;
use rmm_server_core::repo::groups::GroupUpdate;
use uuid::Uuid;

use crate::auth::{ApiJson, ApiPath, ApiQuery, Need, need};
use crate::dto::{GroupDto, GroupPageDto, GroupPatchDto, NewGroupDto, PageQuery, page_request};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

/// Groupes de l'organisation, par nom.
#[utoipa::path(
    get,
    path = "/groups",
    tag = "groupes",
    params(PageQuery),
    responses((status = 200, body = GroupPageDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn list_groups(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<GroupPageDto>, ApiError> {
    let page = state
        .db()
        .list_groups(&ctx.scope, page_request(query.limit, query.offset))
        .await?;
    Ok(Json(GroupPageDto::from_page(page)))
}

/// Crée un groupe (audité).
#[utoipa::path(
    post,
    path = "/groups",
    tag = "groupes",
    request_body = NewGroupDto,
    responses(
        (status = 201, body = GroupDto),
        (status = 400, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn create_group(
    Need(ctx, _): Need<need::ManageMachines>,
    state: State,
    ApiJson(body): ApiJson<NewGroupDto>,
) -> Result<(StatusCode, Json<GroupDto>), ApiError> {
    let group = state
        .db()
        .create_group(&ctx.scope, &body.name, body.consent_mode.into())
        .await?;
    Ok((StatusCode::CREATED, Json(group.into())))
}

/// Détail d'un groupe.
#[utoipa::path(
    get,
    path = "/groups/{id}",
    tag = "groupes",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = GroupDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn get_group(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<GroupDto>, ApiError> {
    let group = state.db().get_group(&ctx.scope, GroupId(id)).await?;
    Ok(Json(group.into()))
}

/// Renomme un groupe ou change son mode de consentement (audité).
#[utoipa::path(
    patch,
    path = "/groups/{id}",
    tag = "groupes",
    params(("id" = Uuid, Path)),
    request_body = GroupPatchDto,
    responses((status = 200, body = GroupDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn update_group(
    Need(ctx, _): Need<need::ManageMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<GroupPatchDto>,
) -> Result<Json<GroupDto>, ApiError> {
    let update = GroupUpdate {
        name: body.name,
        consent_mode: body.consent_mode.map(Into::into),
    };
    let group = state
        .db()
        .update_group(&ctx.scope, GroupId(id), update)
        .await?;
    Ok(Json(group.into()))
}

/// Supprime un groupe vide (audité) ; un groupe qui contient des machines donne 409.
#[utoipa::path(
    delete,
    path = "/groups/{id}",
    tag = "groupes",
    params(("id" = Uuid, Path)),
    responses(
        (status = 204),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn delete_group(
    Need(ctx, _): Need<need::ManageMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    state.db().delete_group(&ctx.scope, GroupId(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
