//! Dépôt de paquets (lot 5) : paquets, versions, dépôt du fichier en flux, retrait logique.
//!
//! Le fichier d'une version MSI, EXE, `.deb` ou `.rpm` est reçu **en flux**
//! (`application/octet-stream`), haché au fil de l'eau : l'empreinte SHA-256 est celle que calcule
//! le serveur, jamais une valeur fournie.
//! La taille est bornée par fichier et par le quota de l'organisation.

use axum::Json;
use axum::body::Body;
use axum::http::StatusCode;
use futures_util::StreamExt;
use rmm_server_core::repo::packages::{
    NewPackage, NewPackageVersion, PackageUpdate, PackageVersionUpdate, clean_file_name,
};
use rmm_server_core::store::{StoreError, sha256_hex};
use rmm_server_core::{PackageId, PackageVersionId};
use uuid::Uuid;

use crate::auth::{ApiJson, ApiPath, ApiQuery, Need, need};
use crate::dto::page_request;
use crate::dto_lot5::{
    NewPackageDto, NewPackageVersionDto, PackageDetailDto, PackageDto, PackageFileBody,
    PackageFileQuery, PackageListQuery, PackagePageDto, PackagePatchDto, PackageVersionDto,
    PackageVersionUpdateDto,
};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

/// Supprime du disque les fichiers que plus rien ne cite (après un retrait), sous le verrou de
/// leur contenu (un dépôt concurrent du même contenu ne le perd pas). Un échec est journalisé : le
/// fichier reste, sans conséquence pour l'historique.
async fn remove_orphans(state: &ApiState, files: &[[u8; 32]]) {
    let Some(repository) = state.packages() else {
        return;
    };
    for sha256 in files {
        if let Err(error) = state
            .db()
            .remove_package_file_if_unused(&repository.store, sha256)
            .await
        {
            tracing::warn!(%error, sha256 = %sha256_hex(sha256), "fichier de paquet non supprimé");
        }
    }
}

/// Paquets du dépôt (les retirés sur demande).
#[utoipa::path(
    get,
    path = "/packages",
    tag = "packages",
    params(PackageListQuery),
    responses((status = 200, body = PackagePageDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn list_packages(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiQuery(query): ApiQuery<PackageListQuery>,
) -> Result<Json<PackagePageDto>, ApiError> {
    let page = state
        .db()
        .list_packages(
            &ctx.scope,
            query.include_retired.unwrap_or(false),
            page_request(query.limit, query.offset),
        )
        .await?;
    Ok(Json(PackagePageDto::from_page(page)))
}

/// Ajoute un paquet au dépôt (audité).
#[utoipa::path(
    post,
    path = "/packages",
    tag = "packages",
    request_body = NewPackageDto,
    responses(
        (status = 201, body = PackageDto),
        (status = 400, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn create_package(
    Need(ctx, _): Need<need::ManagePackages>,
    state: State,
    ApiJson(body): ApiJson<NewPackageDto>,
) -> Result<(StatusCode, Json<PackageDto>), ApiError> {
    let package = state
        .db()
        .create_package(
            &ctx.scope,
            NewPackage {
                name: body.name,
                description: body.description,
            },
        )
        .await?;
    Ok((StatusCode::CREATED, Json(package.into())))
}

/// Paquet et ses versions.
#[utoipa::path(
    get,
    path = "/packages/{id}",
    tag = "packages",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = PackageDetailDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn get_package(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<PackageDetailDto>, ApiError> {
    let package = state.db().get_package(&ctx.scope, PackageId(id)).await?;
    let versions = state
        .db()
        .list_package_versions(&ctx.scope, package.id, page_request(Some(200), None))
        .await?;
    Ok(Json(PackageDetailDto {
        package: package.into(),
        versions: versions.items.into_iter().map(Into::into).collect(),
    }))
}

/// Renomme ou redécrit un paquet encore au dépôt (audité).
#[utoipa::path(
    patch,
    path = "/packages/{id}",
    tag = "packages",
    params(("id" = Uuid, Path)),
    request_body = PackagePatchDto,
    responses(
        (status = 200, body = PackageDto),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn update_package(
    Need(ctx, _): Need<need::ManagePackages>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<PackagePatchDto>,
) -> Result<Json<PackageDto>, ApiError> {
    let package = state
        .db()
        .update_package(
            &ctx.scope,
            PackageId(id),
            PackageUpdate {
                name: body.name,
                description: body.description,
            },
        )
        .await?;
    Ok(Json(package.into()))
}

/// Retire un paquet et ses versions du dépôt (suppression **logique**, lot 5 critère 6) :
/// l'historique des déploiements garde nom, version et empreinte. Refusé (`409`) tant qu'un
/// déploiement actif l'utilise.
#[utoipa::path(
    delete,
    path = "/packages/{id}",
    tag = "packages",
    params(("id" = Uuid, Path)),
    responses(
        (status = 204),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn retire_package(
    Need(ctx, _): Need<need::ManagePackages>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    let files = state.db().retire_package(&ctx.scope, PackageId(id)).await?;
    remove_orphans(&state, &files).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Ajoute une version à un paquet (audité). MSI, EXE, `.deb`, `.rpm` : déposer ensuite le
/// fichier.
#[utoipa::path(
    post,
    path = "/packages/{id}/versions",
    tag = "packages",
    params(("id" = Uuid, Path)),
    request_body = NewPackageVersionDto,
    responses(
        (status = 201, body = PackageVersionDto),
        (status = 400, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn create_package_version(
    Need(ctx, _): Need<need::ManagePackages>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<NewPackageVersionDto>,
) -> Result<(StatusCode, Json<PackageVersionDto>), ApiError> {
    let version = state
        .db()
        .create_package_version(
            &ctx.scope,
            PackageId(id),
            NewPackageVersion {
                version: body.version,
                kind: body.kind.into(),
                install_args: body.install_args,
                success_exit_codes: body.success_exit_codes,
                timeout_secs: body.timeout_secs,
                winget_id: body.winget_id,
                winget_version: body.winget_version,
                winget_source: body.winget_source,
            },
        )
        .await?;
    Ok((StatusCode::CREATED, Json(version.into())))
}

/// Détail d'une version.
#[utoipa::path(
    get,
    path = "/package-versions/{id}",
    tag = "packages",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = PackageVersionDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn get_package_version(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<PackageVersionDto>, ApiError> {
    let version = state
        .db()
        .get_package_version(&ctx.scope, PackageVersionId(id))
        .await?;
    Ok(Json(version.into()))
}

/// Corrige une version encore au dépôt : arguments, codes de succès, délai, libellé, identifiant
/// winget (audité). Type et fichier inchangés. Refusé (`409`) tant qu'un déploiement actif
/// l'utilise.
#[utoipa::path(
    put,
    path = "/package-versions/{id}",
    tag = "packages",
    params(("id" = Uuid, Path)),
    request_body = PackageVersionUpdateDto,
    responses(
        (status = 200, body = PackageVersionDto),
        (status = 400, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn update_package_version(
    Need(ctx, _): Need<need::ManagePackages>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<PackageVersionUpdateDto>,
) -> Result<Json<PackageVersionDto>, ApiError> {
    let version = state
        .db()
        .update_package_version(
            &ctx.scope,
            PackageVersionId(id),
            PackageVersionUpdate {
                version: body.version,
                install_args: body.install_args,
                success_exit_codes: body.success_exit_codes,
                timeout_secs: body.timeout_secs,
                winget_id: body.winget_id,
                winget_version: body.winget_version,
                winget_source: body.winget_source,
            },
        )
        .await?;
    Ok(Json(version.into()))
}

/// Retire une version (suppression logique ; `409` si un déploiement actif l'utilise).
#[utoipa::path(
    delete,
    path = "/package-versions/{id}",
    tag = "packages",
    params(("id" = Uuid, Path)),
    responses(
        (status = 204),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn retire_package_version(
    Need(ctx, _): Need<need::ManagePackages>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    let file = state
        .db()
        .retire_package_version(&ctx.scope, PackageVersionId(id))
        .await?;
    if let Some(sha256) = file {
        remove_orphans(&state, &[sha256]).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

fn too_large(limit: u64) -> ApiError {
    ApiError::new(
        StatusCode::PAYLOAD_TOO_LARGE,
        "too_large",
        format!("fichier trop volumineux : {limit} octets au plus"),
    )
}

fn quota_exceeded() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "quota_exceeded",
        "quota du dépôt de paquets de l'organisation dépassé",
    )
}

/// Dépose le fichier d'une version MSI, EXE, `.deb` ou `.rpm`, **en flux**
/// (`application/octet-stream`). Le serveur calcule taille et SHA-256 ; la version devient
/// installable. Refusé : `413` au-delà de la
/// taille maximale, `409` si le quota est dépassé ou si la version a déjà son fichier.
#[utoipa::path(
    put,
    path = "/package-versions/{id}/file",
    tag = "packages",
    params(("id" = Uuid, Path), PackageFileQuery),
    request_body(content = PackageFileBody, content_type = "application/octet-stream"),
    responses(
        (status = 200, body = PackageVersionDto),
        (status = 400, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody),
        (status = 413, body = ErrorBody),
        (status = 503, body = ErrorBody)
    )
)]
pub(crate) async fn upload_package_file(
    Need(ctx, _): Need<need::ManagePackages>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<PackageFileQuery>,
    body: Body,
) -> Result<Json<PackageVersionDto>, ApiError> {
    let id = PackageVersionId(id);
    // Tout ce qui peut refuser le dépôt est vérifié avant de lire le corps.
    let version = state.db().get_package_version(&ctx.scope, id).await?;
    if version.retired_at.is_some() {
        return Err(ApiError::not_found());
    }
    if !version.kind.needs_file() {
        return Err(ApiError::invalid("une version winget n'a pas de fichier"));
    }
    if version.file.is_some() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "conflict",
            "cette version a déjà son fichier : créez une nouvelle version",
        ));
    }
    let file_name = clean_file_name(&query.file_name)?;
    let repository = state.packages().ok_or_else(|| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "repository_unavailable",
            "dépôt de paquets non configuré sur ce serveur",
        )
    })?;
    let used = state.db().package_bytes_used(&ctx.scope).await?;
    let remaining = repository.quota_bytes.saturating_sub(used);
    if remaining == 0 {
        return Err(quota_exceeded());
    }
    let limit = repository.max_file_bytes.min(remaining);
    let quota_bound = remaining < repository.max_file_bytes;
    let mut upload = repository
        .store
        .begin_upload(limit)
        .await
        .map_err(|error| {
            tracing::error!(%error, "dépôt de paquets : écriture impossible");
            ApiError::internal()
        })?;
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| ApiError::invalid("envoi du fichier interrompu"))?;
        match upload.write(&chunk).await {
            Ok(()) => {}
            Err(StoreError::TooLarge { limit }) if quota_bound => {
                tracing::info!(limit, "dépôt de paquet refusé : quota");
                return Err(quota_exceeded());
            }
            Err(StoreError::TooLarge { limit }) => return Err(too_large(limit)),
            Err(error) => {
                tracing::error!(%error, "dépôt de paquets : écriture impossible");
                return Err(ApiError::internal());
            }
        }
    }
    let sealed = match upload.seal().await {
        Ok(sealed) => sealed,
        Err(StoreError::Empty) => return Err(ApiError::invalid("fichier vide")),
        Err(error) => {
            tracing::error!(%error, "dépôt de paquets : écriture impossible");
            return Err(ApiError::internal());
        }
    };
    // La version est enregistrée (sous le verrou du contenu) avant que le fichier soit rangé : une
    // suppression d'orphelin concurrente du même contenu ne peut pas emporter un fichier cité.
    // Refusée, le fichier reçu n'est jamais rangé (le temporaire disparaît avec `sealed`).
    let version = match state
        .db()
        .attach_package_file(
            &ctx.scope,
            id,
            &file_name,
            sealed.file(),
            repository.quota_bytes,
        )
        .await
    {
        Ok(version) => version,
        Err(rmm_server_core::Error::Conflict("quota du dépôt de paquets dépassé")) => {
            return Err(quota_exceeded());
        }
        Err(other) => return Err(other.into()),
    };
    if let Err(error) = sealed.place().await {
        tracing::error!(%error, version = %id.0, "dépôt de paquets : fichier enregistré mais non rangé");
        return Err(ApiError::internal());
    }
    Ok(Json(version.into()))
}
