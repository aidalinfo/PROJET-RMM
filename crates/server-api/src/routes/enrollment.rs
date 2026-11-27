//! Jetons d'enrôlement (S5) et informations d'installation d'un agent.

use axum::Json;
use axum::http::StatusCode;
use rmm_server_core::repo::enrollment::NewEnrollmentToken;
use rmm_server_core::{EnrollmentTokenId, GroupId};
use time::Duration;
use uuid::Uuid;

use crate::auth::{ApiJson, ApiPath, ApiQuery, Need, need};
use crate::dto::{
    CreatedEnrollmentTokenDto, EnrollmentTokenDto, EnrollmentTokenPageDto, InstallInfoDto,
    NewEnrollmentTokenDto, PageQuery, page_request,
};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

fn install_info_dto(state: &ApiState) -> InstallInfoDto {
    InstallInfoDto {
        agent_url: state.config().agent_url.clone(),
        server_cert_fingerprint: state.config().server_cert_fingerprint.clone(),
    }
}

/// Jetons de l'organisation, du plus récent au plus ancien (sans leur secret).
#[utoipa::path(
    get,
    path = "/enrollment-tokens",
    tag = "enrôlement",
    params(PageQuery),
    responses((status = 200, body = EnrollmentTokenPageDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn list_tokens(
    Need(ctx, _): Need<need::ManageEnrollment>,
    state: State,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<EnrollmentTokenPageDto>, ApiError> {
    let page = state
        .db()
        .list_enrollment_tokens(&ctx.scope, page_request(query.limit, query.offset))
        .await?;
    Ok(Json(EnrollmentTokenPageDto::from_page(page)))
}

/// Crée un jeton d'enrôlement pour un groupe (audité). Le secret n'est rendu **qu'ici**.
#[utoipa::path(
    post,
    path = "/enrollment-tokens",
    tag = "enrôlement",
    request_body = NewEnrollmentTokenDto,
    responses(
        (status = 201, body = CreatedEnrollmentTokenDto),
        (status = 400, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn create_token(
    Need(ctx, _): Need<need::ManageEnrollment>,
    state: State,
    ApiJson(body): ApiJson<NewEnrollmentTokenDto>,
) -> Result<(StatusCode, Json<CreatedEnrollmentTokenDto>), ApiError> {
    let (token, secret) = state
        .db()
        .create_enrollment_token(
            &ctx.scope,
            NewEnrollmentToken {
                group_id: GroupId(body.group_id),
                label: body.label,
                valid_for: Duration::seconds(i64::from(body.valid_for_secs)),
                max_uses: body.max_uses,
            },
        )
        .await?;
    let created = CreatedEnrollmentTokenDto {
        token: token.into(),
        secret: secret.expose().to_owned(),
        install: install_info_dto(&state),
    };
    Ok((StatusCode::CREATED, Json(created)))
}

/// Détail d'un jeton (sans son secret).
#[utoipa::path(
    get,
    path = "/enrollment-tokens/{id}",
    tag = "enrôlement",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = EnrollmentTokenDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn get_token(
    Need(ctx, _): Need<need::ManageEnrollment>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<EnrollmentTokenDto>, ApiError> {
    let token = state
        .db()
        .get_enrollment_token(&ctx.scope, EnrollmentTokenId(id))
        .await?;
    Ok(Json(token.into()))
}

/// Révoque un jeton : il est refusé dès maintenant (audité).
#[utoipa::path(
    post,
    path = "/enrollment-tokens/{id}/revoke",
    tag = "enrôlement",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = EnrollmentTokenDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn revoke_token(
    Need(ctx, _): Need<need::ManageEnrollment>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<EnrollmentTokenDto>, ApiError> {
    let id = EnrollmentTokenId(id);
    state.db().revoke_enrollment_token(&ctx.scope, id).await?;
    let token = state.db().get_enrollment_token(&ctx.scope, id).await?;
    Ok(Json(token.into()))
}

/// Ce qu'il faut pour installer un agent : URL du plan agent et empreinte du certificat.
#[utoipa::path(
    get,
    path = "/enrollment/install-info",
    tag = "enrôlement",
    responses((status = 200, body = InstallInfoDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn get_install_info(
    Need(_ctx, _): Need<need::ManageEnrollment>,
    state: State,
) -> Json<InstallInfoDto> {
    Json(install_info_dto(&state))
}
