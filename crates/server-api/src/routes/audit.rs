//! Journal d'audit de l'organisation (S8, cloisonné : C5) et journal de l'instance (actions de
//! compte et d'instance, hors organisation ; ADR 0011).

use axum::Json;
use rmm_server_core::{AuditFilter, InstanceAuditor};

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
    let filter = audit_filter(&query)?;
    let page = state
        .db()
        .list_audit_filtered(&ctx.scope, &filter, page_request(query.limit, query.offset))
        .await?;
    Ok(Json(AuditPageDto::from_page(page)))
}

/// Journal de l'**instance** : actions de compte (connexion, double authentification, mot de
/// passe) et d'administration de l'instance, sans organisation. Réservé à l'administrateur de
/// l'instance (rôle global) ; tout rôle d'organisation, propriétaire compris, reçoit 403 (refus
/// audité dans son organisation).
#[utoipa::path(
    get,
    path = "/instance/audit",
    tag = "audit",
    params(AuditQuery),
    responses((status = 200, body = AuditPageDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn list_instance_audit(
    Need(ctx, _): Need<need::Authenticated>,
    state: axum::extract::State<ApiState>,
    ApiQuery(query): ApiQuery<AuditQuery>,
) -> Result<Json<AuditPageDto>, ApiError> {
    ctx.require_instance_admin(&state).await?;
    let auditor = InstanceAuditor::from_verified_global_role(ctx.global_role)
        .ok_or_else(ApiError::forbidden)?;
    let filter = audit_filter(&query)?;
    let page = state
        .db()
        .list_instance_audit(&auditor, &filter, page_request(query.limit, query.offset))
        .await?;
    Ok(Json(AuditPageDto::from_page(page)))
}

fn audit_filter(query: &AuditQuery) -> Result<AuditFilter, ApiError> {
    Ok(AuditFilter {
        action: query.action.clone().filter(|a| !a.is_empty()),
        actor_id: query.actor_id.clone(),
        target_kind: query.target_kind.clone(),
        target_id: query.target_id.clone(),
        outcome: query.outcome.map(Into::into),
        since: parse_time("since", query.since.as_deref())?,
        until: parse_time("until", query.until.as_deref())?,
        via: query.via.clone().filter(|v| !v.is_empty()),
    })
}
