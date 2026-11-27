//! Liste d'IP de l'organisation (S14, lot 1) : CIDR validés, chaque modification auditée.

use axum::Json;
use axum::http::StatusCode;
use rmm_server_core::IpEntryId;
use rmm_server_core::ip::IpDecision;
use rmm_server_core::repo::ip_allowlist::{IpEntryUpdate, NewIpEntry};
use uuid::Uuid;

use crate::auth::{ApiJson, ApiPath, ApiQuery, Need, need};
use crate::dto::{
    IpAllowlistDto, IpEntryDto, IpEntryPatchDto, NewIpEntryDto, PageQuery, page_request,
};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

/// Entrées de la liste, et si elle restreint l'organisation.
#[utoipa::path(
    get,
    path = "/ip-allowlist",
    tag = "liste d'IP",
    params(PageQuery),
    responses((status = 200, body = IpAllowlistDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn list_ip_entries(
    Need(ctx, _): Need<need::ManageIpAllowlist>,
    state: State,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<IpAllowlistDto>, ApiError> {
    let page = state
        .db()
        .list_ip_entries(&ctx.scope, page_request(query.limit, query.offset))
        .await?;
    let decision = state
        .db()
        .check_operator_ip(&ctx.scope, ctx.client_ip)
        .await?;
    Ok(Json(IpAllowlistDto {
        items: page.items.into_iter().map(IpEntryDto::from).collect(),
        next_offset: page.next_offset,
        restricted: decision != IpDecision::Unrestricted,
        client_ip: ctx.client_ip.to_string(),
    }))
}

/// Ajoute une entrée (CIDR validé strictement, audité ; `0.0.0.0/0` est signalé dans l'audit).
#[utoipa::path(
    post,
    path = "/ip-allowlist",
    tag = "liste d'IP",
    request_body = NewIpEntryDto,
    responses(
        (status = 201, body = IpEntryDto),
        (status = 400, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn create_ip_entry(
    Need(ctx, _): Need<need::ManageIpAllowlist>,
    state: State,
    ApiJson(body): ApiJson<NewIpEntryDto>,
) -> Result<(StatusCode, Json<IpEntryDto>), ApiError> {
    let entry = state
        .db()
        .add_ip_entry(
            &ctx.scope,
            NewIpEntry {
                cidr: body.cidr,
                label: body.label,
                expires_at: body.expires_at,
            },
        )
        .await?;
    Ok((StatusCode::CREATED, Json(entry.into())))
}

/// Détail d'une entrée.
#[utoipa::path(
    get,
    path = "/ip-allowlist/{id}",
    tag = "liste d'IP",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = IpEntryDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn get_ip_entry(
    Need(ctx, _): Need<need::ManageIpAllowlist>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<IpEntryDto>, ApiError> {
    let entry = state.db().get_ip_entry(&ctx.scope, IpEntryId(id)).await?;
    Ok(Json(entry.into()))
}

/// Modifie le CIDR, le libellé ou l'expiration d'une entrée (audité, avec l'ancien CIDR).
#[utoipa::path(
    patch,
    path = "/ip-allowlist/{id}",
    tag = "liste d'IP",
    params(("id" = Uuid, Path)),
    request_body = IpEntryPatchDto,
    responses(
        (status = 200, body = IpEntryDto),
        (status = 400, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn update_ip_entry(
    Need(ctx, _): Need<need::ManageIpAllowlist>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<IpEntryPatchDto>,
) -> Result<Json<IpEntryDto>, ApiError> {
    let expires_at = match (body.clear_expiration, body.expires_at) {
        (true, Some(_)) => {
            return Err(ApiError::invalid(
                "expires_at et clear_expiration sont exclusifs",
            ));
        }
        (true, None) => Some(None),
        (false, Some(at)) => Some(Some(at)),
        (false, None) => None,
    };
    let update = IpEntryUpdate {
        cidr: body.cidr,
        label: body.label,
        expires_at,
    };
    let entry = state
        .db()
        .update_ip_entry(&ctx.scope, IpEntryId(id), update)
        .await?;
    Ok(Json(entry.into()))
}

/// Supprime une entrée (audité nominativement, R11).
#[utoipa::path(
    delete,
    path = "/ip-allowlist/{id}",
    tag = "liste d'IP",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = ErrorBody))
)]
pub(crate) async fn delete_ip_entry(
    Need(ctx, _): Need<need::ManageIpAllowlist>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    state
        .db()
        .delete_ip_entry(&ctx.scope, IpEntryId(id))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
