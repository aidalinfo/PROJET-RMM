//! Page publique de téléchargement de l'agent Android, une par organisation (ADR 0027).
//!
//! - **Réglage** (`/download-page`) : lu et changé par owner et admin (`ManageDownloadPage`),
//!   audité. Le mot de passe est haché ici (schéma de Better Auth) et n'est jamais rendu.
//! - **Page publique** (`/download-pages/{identifiant}`) : sans compte, hors liste d'IP de
//!   l'organisation (le téléphone n'est pas sur le réseau des techniciens), comme
//!   `/agent-downloads/{jeton}`. Elle ne donne que l'APK courant, par un lien à durée limitée
//!   ([`LINK_VALIDITY`]) créé à chaque téléchargement et audité dans l'organisation de la page ;
//!   jamais un jeton d'enrôlement. Une page inconnue ou désactivée donne `404`, sans dire pourquoi.
//! - **Essais** : un mot de passe faux compte un essai (au plus 10 par quart d'heure et par page,
//!   réservés avant le calcul) ; au-delà, `429` avec `Retry-After`. Chaque essai faux est audité
//!   dans l'organisation de la page, avec l'adresse du visiteur, jamais avec le mot de passe. Le
//!   calcul scrypt (32 Mio) se fait hors du fil asynchrone, [`SCRYPT_SLOTS`] à la fois au plus.

use std::sync::LazyLock;

use axum::Json;
use axum::http::header::RETRY_AFTER;
use axum::http::{Extensions, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use rmm_server_core::password::{Password, verify_password};
use rmm_server_core::repo::download_links::DEFAULT_MAX_DOWNLOADS;
use rmm_server_core::repo::download_pages::{Attempt, MAX_ATTEMPTS, PasswordChange, PasswordHash};
use rmm_server_core::{AuditEvent, OrgScope, Outcome};
use serde_json::json;
use tokio::sync::Semaphore;

use crate::auth::{ApiJson, ApiPath, Need, need, request_ip};
use crate::dto_download_pages::{
    DownloadPageDto, DownloadPageUpdateDto, PublicApkDto, PublicDownloadDto, PublicDownloadPageDto,
    PublicDownloadRequestDto,
};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

/// Durée du lien créé par un téléchargement : le navigateur l'ouvre aussitôt.
const LINK_VALIDITY: time::Duration = time::Duration::minutes(10);
/// Calculs scrypt simultanés (32 Mio chacun).
const SCRYPT_SLOTS: usize = 4;
static SCRYPT: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(SCRYPT_SLOTS));

/// Exécute un calcul scrypt hors du fil asynchrone, dans la limite de [`SCRYPT_SLOTS`].
async fn scrypt_task<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    let _slot = SCRYPT.acquire().await.map_err(|_| ApiError::internal())?;
    tokio::task::spawn_blocking(work).await.map_err(|error| {
        tracing::error!(%error, "calcul du mot de passe interrompu");
        ApiError::internal()
    })
}

fn no_apk() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "no_apk",
        "aucun APK de l'agent Android n'est publié sur ce serveur",
    )
}

/// Réglage de la page de téléchargement de l'organisation.
#[utoipa::path(
    get,
    path = "/download-page",
    tag = "page de téléchargement",
    responses((status = 200, body = DownloadPageDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn get_download_page(
    Need(ctx, _): Need<need::ManageDownloadPage>,
    state: State,
) -> Result<Json<DownloadPageDto>, ApiError> {
    Ok(Json(state.db().download_page(&ctx.scope).await?.into()))
}

/// Active ou désactive la page, et définit, garde ou retire son mot de passe (audité
/// `download_page.update`, sans le mot de passe). La première fois, l'identifiant du lien est tiré
/// au sort.
#[utoipa::path(
    put,
    path = "/download-page",
    tag = "page de téléchargement",
    request_body = DownloadPageUpdateDto,
    responses(
        (status = 200, body = DownloadPageDto),
        (status = 400, body = ErrorBody),
        (status = 403, body = ErrorBody)
    )
)]
pub(crate) async fn set_download_page(
    Need(ctx, _): Need<need::ManageDownloadPage>,
    state: State,
    ApiJson(body): ApiJson<DownloadPageUpdateDto>,
) -> Result<Json<DownloadPageDto>, ApiError> {
    let change = match (body.password, body.remove_password) {
        (Some(_), true) => {
            return Err(ApiError::invalid(
                "mot de passe : le définir ou le retirer, pas les deux",
            ));
        }
        (Some(password), false) => {
            let password = Password::new(password)?;
            PasswordChange::Set(scrypt_task(move || PasswordHash::of(&password)).await??)
        }
        (None, true) => PasswordChange::Remove,
        (None, false) => PasswordChange::Keep,
    };
    let page = state
        .db()
        .update_download_page(&ctx.scope, body.enabled, change)
        .await?;
    Ok(Json(page.into()))
}

/// Tire au sort un nouvel identifiant de lien : l'ancien ne mène plus nulle part (audité
/// `download_page.regenerate`).
#[utoipa::path(
    post,
    path = "/download-page/regenerate",
    tag = "page de téléchargement",
    responses((status = 200, body = DownloadPageDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn regenerate_download_page(
    Need(ctx, _): Need<need::ManageDownloadPage>,
    state: State,
) -> Result<Json<DownloadPageDto>, ApiError> {
    Ok(Json(
        state
            .db()
            .regenerate_download_page(&ctx.scope)
            .await?
            .into(),
    ))
}

/// Page publique, **sans compte** : l'APK proposé, ou seulement qu'un mot de passe est demandé.
/// `404` si la page est inconnue ou désactivée, sans dire pourquoi.
#[utoipa::path(
    get,
    path = "/download-pages/{slug}",
    tag = "page de téléchargement",
    params(("slug" = String, Path, description = "Identifiant de la page")),
    security(()),
    responses(
        (status = 200, body = PublicDownloadPageDto),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn get_public_download_page(
    state: State,
    ApiPath(slug): ApiPath<String>,
) -> Result<Json<PublicDownloadPageDto>, ApiError> {
    let page = state.db().find_public_download_page(&slug).await?;
    let apk = if page.protected {
        None
    } else {
        state
            .db()
            .latest_android_release()
            .await?
            .as_ref()
            .map(PublicApkDto::from)
    };
    Ok(Json(PublicDownloadPageDto {
        password_required: page.protected,
        apk,
    }))
}

/// Téléchargement depuis la page publique, **sans compte** : vérifie le mot de passe si la page en
/// a un, puis crée un lien de 10 minutes sur l'APK courant (`/agent-downloads/…`, audité
/// `agent_release.link` dans l'organisation de la page). `401` sans mot de passe, `403` s'il est
/// faux (essai compté et audité), `429` quand les essais sont épuisés ; `404` si la page est
/// inconnue ou désactivée (`not_found`) ou si aucun APK n'est publié (`no_apk`).
#[utoipa::path(
    post,
    path = "/download-pages/{slug}/link",
    tag = "page de téléchargement",
    params(("slug" = String, Path, description = "Identifiant de la page")),
    request_body = PublicDownloadRequestDto,
    security(()),
    responses(
        (status = 201, body = PublicDownloadDto),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 429, body = ErrorBody)
    )
)]
pub(crate) async fn create_public_download(
    state: State,
    extensions: Extensions,
    headers: HeaderMap,
    ApiPath(slug): ApiPath<String>,
    ApiJson(body): ApiJson<PublicDownloadRequestDto>,
) -> Result<Response, ApiError> {
    let ip = request_ip(&extensions, &headers, &state)?;
    let page = state.db().find_public_download_page(&slug).await?;
    // Rien à servir : inutile de consommer un essai.
    let release = state
        .db()
        .latest_android_release()
        .await?
        .ok_or_else(no_apk)?;
    let scope = OrgScope::system_for(page.org.clone(), "download_page").with_source_ip(ip);
    if page.protected {
        let Some(presented) = body.password else {
            return Err(ApiError::new(
                StatusCode::UNAUTHORIZED,
                "password_required",
                "cette page demande un mot de passe",
            ));
        };
        match state.db().reserve_download_page_attempt(&slug).await? {
            Attempt::Locked { retry_after_secs } => {
                let mut response = ApiError::new(
                    StatusCode::TOO_MANY_REQUESTS,
                    "too_many_attempts",
                    "trop d'essais : réessayer plus tard",
                )
                .into_response();
                response
                    .headers_mut()
                    .insert(RETRY_AFTER, HeaderValue::from(retry_after_secs));
                return Ok(response);
            }
            Attempt::Reserved { hash, attempts, .. } => {
                let valid = match Password::presented(presented) {
                    Some(password) => {
                        scrypt_task(move || verify_password(&password, &hash)).await?
                    }
                    None => false,
                };
                if !valid {
                    state
                        .db()
                        .record_audit(
                            &scope,
                            AuditEvent::new("download_page.unlock_failed")
                                .outcome(Outcome::Denied)
                                .details(json!({
                                    "attempts": attempts,
                                    "locked": attempts >= MAX_ATTEMPTS,
                                })),
                        )
                        .await?;
                    return Err(ApiError::new(
                        StatusCode::FORBIDDEN,
                        "invalid_password",
                        "mot de passe incorrect",
                    ));
                }
                state.db().reset_download_page_attempts(&slug).await?;
            }
        }
    }
    let (link, secret) = state
        .db()
        .create_agent_download_link(&scope, release.id, LINK_VALIDITY, DEFAULT_MAX_DOWNLOADS)
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(PublicDownloadDto {
            apk: PublicApkDto::from(&release),
            path: format!("/api/v1/agent-downloads/{}", secret.expose()),
            expires_at: link.expires_at,
        }),
    )
        .into_response())
}
