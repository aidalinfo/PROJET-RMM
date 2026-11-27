//! Fenêtres de maintenance (lot 5 critère 3) : hebdomadaires, dans un fuseau horaire IANA explicite.

use axum::Json;
use axum::http::StatusCode;
use rmm_server_core::MaintenanceWindowId;
use rmm_server_core::repo::maintenance::{MaintenanceWindowUpdate, NewMaintenanceWindow};
use uuid::Uuid;

use crate::auth::{ApiJson, ApiPath, ApiQuery, Need, need};
use crate::dto::{PageQuery, page_request};
use crate::dto_lot5::{
    MaintenanceWindowDto, MaintenanceWindowPageDto, MaintenanceWindowPatchDto,
    NewMaintenanceWindowDto,
};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

/// Fenêtres de maintenance de l'organisation.
#[utoipa::path(
    get,
    path = "/maintenance-windows",
    tag = "deployments",
    params(PageQuery),
    responses((status = 200, body = MaintenanceWindowPageDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn list_maintenance_windows(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<MaintenanceWindowPageDto>, ApiError> {
    let page = state
        .db()
        .list_maintenance_windows(&ctx.scope, page_request(query.limit, query.offset))
        .await?;
    Ok(Json(MaintenanceWindowPageDto::from_page(page)))
}

/// Crée une fenêtre de maintenance (audité).
#[utoipa::path(
    post,
    path = "/maintenance-windows",
    tag = "deployments",
    request_body = NewMaintenanceWindowDto,
    responses(
        (status = 201, body = MaintenanceWindowDto),
        (status = 400, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn create_maintenance_window(
    Need(ctx, _): Need<need::ManagePackages>,
    state: State,
    ApiJson(body): ApiJson<NewMaintenanceWindowDto>,
) -> Result<(StatusCode, Json<MaintenanceWindowDto>), ApiError> {
    let rule = body.rule()?;
    let window = state
        .db()
        .create_maintenance_window(
            &ctx.scope,
            NewMaintenanceWindow {
                name: body.name,
                rule,
            },
        )
        .await?;
    Ok((StatusCode::CREATED, Json(window.into())))
}

/// Détail d'une fenêtre, avec sa prochaine ouverture.
#[utoipa::path(
    get,
    path = "/maintenance-windows/{id}",
    tag = "deployments",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = MaintenanceWindowDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn get_maintenance_window(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<MaintenanceWindowDto>, ApiError> {
    let window = state
        .db()
        .get_maintenance_window(&ctx.scope, MaintenanceWindowId(id))
        .await?;
    Ok(Json(window.into()))
}

/// Modifie une fenêtre (audité). Les déploiements qui s'y rattachent suivent la nouvelle règle.
#[utoipa::path(
    patch,
    path = "/maintenance-windows/{id}",
    tag = "deployments",
    params(("id" = Uuid, Path)),
    request_body = MaintenanceWindowPatchDto,
    responses(
        (status = 200, body = MaintenanceWindowDto),
        (status = 400, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn update_maintenance_window(
    Need(ctx, _): Need<need::ManagePackages>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<MaintenanceWindowPatchDto>,
) -> Result<Json<MaintenanceWindowDto>, ApiError> {
    let id = MaintenanceWindowId(id);
    let current = state.db().get_maintenance_window(&ctx.scope, id).await?;
    let rule = body.rule(&current.rule)?;
    let window = state
        .db()
        .update_maintenance_window(
            &ctx.scope,
            id,
            MaintenanceWindowUpdate {
                name: body.name,
                rule,
            },
        )
        .await?;
    Ok(Json(window.into()))
}

/// Supprime une fenêtre (audité ; `409` tant qu'un déploiement actif s'y rattache).
#[utoipa::path(
    delete,
    path = "/maintenance-windows/{id}",
    tag = "deployments",
    params(("id" = Uuid, Path)),
    responses(
        (status = 204),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn delete_maintenance_window(
    Need(ctx, _): Need<need::ManagePackages>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    state
        .db()
        .delete_maintenance_window(&ctx.scope, MaintenanceWindowId(id))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
