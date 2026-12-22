//! Usage facturable de l'organisation (ADR 0035 § 5, #109) : `GET /billing/usage`.
//!
//! Réservé à `ManageBilling` (propriétaire). N'existe qu'en mode hébergé (`RMM_HOSTING_MODE=hosted`) :
//! ailleurs, `404`. La réponse ne porte ni état de facturation, ni offre, ni montant.

use axum::Json;
use rmm_server_core::repo::usage::usage_day;
use time::{Duration, OffsetDateTime};

use crate::auth::{ApiQuery, Need, need};
use crate::dto_billing::{BillingUsageDto, BillingUsageQuery, DEFAULT_USAGE_DAYS, MAX_USAGE_DAYS};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

/// Appareils facturables de l'organisation : compte courant et relevés quotidiens. Mode hébergé
/// seulement (`404` en auto-hébergement).
#[utoipa::path(
    get,
    path = "/billing/usage",
    tag = "facturation",
    params(BillingUsageQuery),
    responses(
        (status = 200, body = BillingUsageDto),
        (status = 400, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn get_billing_usage(
    Need(ctx, _): Need<need::ManageBilling>,
    state: State,
    ApiQuery(query): ApiQuery<BillingUsageQuery>,
) -> Result<Json<BillingUsageDto>, ApiError> {
    if !state.config().hosting.is_hosted() {
        return Err(ApiError::not_found());
    }
    let days = query.days.unwrap_or(DEFAULT_USAGE_DAYS);
    if !(1..=MAX_USAGE_DAYS).contains(&days) {
        return Err(ApiError::invalid(format!(
            "days : de 1 à {MAX_USAGE_DAYS} jours"
        )));
    }
    if !state.db().device_usage_tracked(&ctx.scope).await? {
        return Ok(Json(BillingUsageDto {
            tracked: false,
            current: None,
            history: Vec::new(),
        }));
    }
    let today = usage_day(OffsetDateTime::now_utc());
    let from = today - Duration::days(i64::from(days) - 1);
    let current = state.db().billable_devices(&ctx.scope).await?;
    let history = state
        .db()
        .device_usage_history(&ctx.scope, from, today)
        .await?;
    Ok(Json(BillingUsageDto {
        tracked: true,
        current: Some(current.into()),
        history: history.into_iter().map(Into::into).collect(),
    }))
}
