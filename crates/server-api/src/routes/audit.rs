//! Journal d'audit de l'organisation (S8, cloisonné : C5).

use axum::Json;
use rmm_server_core::AuditFilter;

use crate::auth::{ApiQuery, Need, need};
use crate::dto::{AuditPageDto, AuditQuery, page_request, parse_time};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

/// Entrées du journal d'audit, du plus récent au plus ancien.
#[utoipa::path(
    get,
    path = "/audit",
    tag = "audit",
    params(AuditQuery),
    responses((status = 200, body = AuditPageDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn list_audit(
    Need(ctx, _): Need<need::ViewAudit>,
    state: axum::extract::State<ApiState>,
    ApiQuery(query): ApiQuery<AuditQuery>,
) -> Result<Json<AuditPageDto>, ApiError> {
    let filter = AuditFilter {
        action: query.action.filter(|a| !a.is_empty()),
        actor_id: query.actor_id,
        target_kind: query.target_kind,
        target_id: query.target_id,
        outcome: query.outcome.map(Into::into),
        since: parse_time("since", query.since.as_deref())?,
        until: parse_time("until", query.until.as_deref())?,
    };
    let page = state
        .db()
        .list_audit_filtered(&ctx.scope, &filter, page_request(query.limit, query.offset))
        .await?;
    Ok(Json(AuditPageDto::from_page(page)))
}
