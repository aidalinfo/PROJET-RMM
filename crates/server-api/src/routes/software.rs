//! Recherche par logiciel installé : « quels postes ont tel logiciel, en telle version ».

use axum::Json;

use crate::auth::{ApiQuery, Need, need};
use crate::dto::{SoftwareMatchPageDto, SoftwareSearchQuery, page_request};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

/// Machines de l'organisation qui ont le logiciel `name` (en version `version` si donnée).
#[utoipa::path(
    get,
    path = "/software",
    tag = "machines",
    params(SoftwareSearchQuery),
    responses((status = 200, body = SoftwareMatchPageDto), (status = 400, body = ErrorBody))
)]
pub(crate) async fn search_software(
    Need(ctx, _): Need<need::ViewMachines>,
    state: axum::extract::State<ApiState>,
    ApiQuery(query): ApiQuery<SoftwareSearchQuery>,
) -> Result<Json<SoftwareMatchPageDto>, ApiError> {
    let name = query.name.trim();
    if name.is_empty() {
        return Err(ApiError::invalid("name : nom du logiciel attendu"));
    }
    let page = state
        .db()
        .find_machines_with_software(
            &ctx.scope,
            name,
            query.version.as_deref(),
            page_request(query.limit, query.offset),
        )
        .await?;
    Ok(Json(SoftwareMatchPageDto::from_page(page)))
}
