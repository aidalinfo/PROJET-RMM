//! Bibliothèque de scripts (lot 2).

use axum::Json;
use axum::http::StatusCode;
use rmm_server_core::ScriptId;
use rmm_server_core::repo::scripts::{NewScript, ScriptUpdate};
use uuid::Uuid;

use crate::auth::{ApiJson, ApiPath, ApiQuery, Need, need};
use crate::dto::{NewScriptDto, PageQuery, ScriptDto, ScriptPageDto, ScriptPatchDto, page_request};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

/// Scripts de la bibliothèque (lisibles par qui peut exécuter).
#[utoipa::path(
    get,
    path = "/scripts",
    tag = "scripts",
    params(PageQuery),
    responses((status = 200, body = ScriptPageDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn list_scripts(
    Need(ctx, _): Need<need::RunCommands>,
    state: State,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<ScriptPageDto>, ApiError> {
    let page = state
        .db()
        .list_scripts(&ctx.scope, page_request(query.limit, query.offset))
        .await?;
    Ok(Json(ScriptPageDto::from_page(page)))
}

/// Ajoute un script (audité, avec l'empreinte de son corps).
#[utoipa::path(
    post,
    path = "/scripts",
    tag = "scripts",
    request_body = NewScriptDto,
    responses(
        (status = 201, body = ScriptDto),
        (status = 400, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn create_script(
    Need(ctx, _): Need<need::ManageScripts>,
    state: State,
    ApiJson(body): ApiJson<NewScriptDto>,
) -> Result<(StatusCode, Json<ScriptDto>), ApiError> {
    let script = state
        .db()
        .create_script(
            &ctx.scope,
            NewScript {
                name: body.name,
                description: body.description,
                shell: body.shell.into(),
                body: body.body,
                parameters: body.parameters.into_iter().map(Into::into).collect(),
            },
        )
        .await?;
    Ok((StatusCode::CREATED, Json(script.into())))
}

/// Détail d'un script.
#[utoipa::path(
    get,
    path = "/scripts/{id}",
    tag = "scripts",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = ScriptDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn get_script(
    Need(ctx, _): Need<need::RunCommands>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<ScriptDto>, ApiError> {
    let script = state.db().get_script(&ctx.scope, ScriptId(id)).await?;
    Ok(Json(script.into()))
}

/// Modifie un script (audité).
#[utoipa::path(
    patch,
    path = "/scripts/{id}",
    tag = "scripts",
    params(("id" = Uuid, Path)),
    request_body = ScriptPatchDto,
    responses((status = 200, body = ScriptDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn update_script(
    Need(ctx, _): Need<need::ManageScripts>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<ScriptPatchDto>,
) -> Result<Json<ScriptDto>, ApiError> {
    let update = ScriptUpdate {
        name: body.name,
        description: body.description,
        shell: body.shell.map(Into::into),
        body: body.body,
        parameters: body
            .parameters
            .map(|parameters| parameters.into_iter().map(Into::into).collect()),
    };
    let script = state
        .db()
        .update_script(&ctx.scope, ScriptId(id), update)
        .await?;
    Ok(Json(script.into()))
}

/// Supprime un script (audité).
#[utoipa::path(
    delete,
    path = "/scripts/{id}",
    tag = "scripts",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = ErrorBody))
)]
pub(crate) async fn delete_script(
    Need(ctx, _): Need<need::ManageScripts>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    state.db().delete_script(&ctx.scope, ScriptId(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
