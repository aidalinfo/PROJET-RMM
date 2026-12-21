//! Dépôt de paquets (lot 5) : paquets, versions, dépôt du fichier en flux, retrait logique.
//!
//! Le fichier d'une version MSI, EXE, `.deb` ou `.rpm` est reçu **en flux**
//! (`application/octet-stream`), haché au fil de l'eau : l'empreinte SHA-256 est celle que calcule
//! le serveur, jamais une valeur fournie.
//! La taille est bornée par fichier et par le quota de l'organisation.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, PoisonError};

use axum::Json;
use axum::body::{Body, Bytes};
use axum::http::header::CONTENT_LENGTH;
use axum::http::{HeaderMap, StatusCode};
use futures_util::{Stream, StreamExt};
use rmm_server_core::repo::packages::{
    NewPackage, NewPackageVersion, PackageUpdate, PackageVersionUpdate, clean_file_name,
};
use rmm_server_core::store::{StoreError, sha256_hex};
use rmm_server_core::{OrgId, PackageId, PackageVersionId};
use tokio::time::Instant;
use uuid::Uuid;

use crate::auth::{ApiJson, ApiPath, ApiQuery, Need, need};
use crate::dto::page_request;
use crate::dto_lot5::{
    NewPackageDto, NewPackageVersionDto, PackageDetailDto, PackageDto, PackageFileBody,
    PackageFileQuery, PackageListQuery, PackagePageDto, PackagePatchDto, PackageVersionDto,
    PackageVersionUpdateDto,
};
use crate::error::{ApiError, ErrorBody};
use crate::state::{ApiState, UploadLimits};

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

/// Morceau suivant du corps d'un dépôt, sous un délai d'inactivité et une échéance (#281) : un envoi
/// muet ou trop lent est abandonné (`400 upload_timeout`) et son temporaire supprimé.
pub(crate) async fn next_chunk<S, E>(
    stream: &mut S,
    limits: &UploadLimits,
    deadline: Instant,
) -> Result<Option<Bytes>, ApiError>
where
    S: Stream<Item = Result<Bytes, E>> + Unpin,
{
    let wait = limits
        .idle_timeout
        .min(deadline.saturating_duration_since(Instant::now()));
    match tokio::time::timeout(wait, stream.next()).await {
        Ok(Some(Ok(chunk))) => Ok(Some(chunk)),
        Ok(Some(Err(_))) => Err(ApiError::invalid("envoi du fichier interrompu")),
        Ok(None) => Ok(None),
        Err(_) => Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "upload_timeout",
            "envoi du fichier abandonné : trop long ou interrompu",
        )),
    }
}

fn upload_refused(busy: UploadBusy) -> ApiError {
    match busy {
        UploadBusy::Quota => quota_exceeded(),
        UploadBusy::Version => ApiError::new(
            StatusCode::CONFLICT,
            "upload_in_progress",
            "un dépôt de fichier est déjà en cours pour cette version",
        ),
        UploadBusy::Organization | UploadBusy::Instance => ApiError::new(
            StatusCode::CONFLICT,
            "uploads_busy",
            "trop de dépôts de fichiers en cours : réessayez quand l'un d'eux sera terminé",
        ),
    }
}

/// Dépôts de fichiers de paquets en cours (#281) : octets réservés et nombre, par organisation et
/// pour l'instance. Sans eux, des dépôts parallèles tenus ouverts remplissaient `tmp/` du dépôt
/// commun au-delà du quota de l'organisation.
#[derive(Debug)]
pub(crate) struct UploadSlots {
    limits: UploadLimits,
    busy: Mutex<UploadsBusy>,
}

#[derive(Debug, Default)]
struct UploadsBusy {
    versions: HashSet<PackageVersionId>,
    /// Par organisation : nombre de dépôts en cours et octets réservés.
    orgs: HashMap<OrgId, (usize, u64)>,
}

/// Raison d'un refus de réservation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UploadBusy {
    /// Le quota, déduction faite des dépôts en cours, est atteint.
    Quota,
    /// Un dépôt est déjà en cours pour cette version.
    Version,
    /// L'organisation a déjà son nombre maximal de dépôts en cours.
    Organization,
    /// L'instance a déjà son nombre maximal de dépôts en cours.
    Instance,
}

impl UploadSlots {
    pub(crate) fn new(limits: UploadLimits) -> Self {
        Self {
            limits: UploadLimits {
                per_org: limits.per_org.max(1),
                total: limits.total.max(1),
                ..limits
            },
            busy: Mutex::default(),
        }
    }

    /// Ouvre un dépôt sur `version`, **avant** de lire ce que l'organisation occupe déjà : il retient
    /// la taille annoncée, ou `max_file` si elle est inconnue, et relève ce que les autres dépôts en
    /// cours de l'organisation ont retenu. [`UploadReservation::fit`] l'ajuste ensuite au quota.
    ///
    /// L'ordre compte : un dépôt qui se termine entre les deux est soit encore dans ce relevé, soit
    /// déjà dans la taille occupée lue après ; il n'est jamais oublié.
    pub(crate) fn hold(
        &self,
        org: &OrgId,
        version: PackageVersionId,
        announced: Option<u64>,
        max_file: u64,
    ) -> Result<UploadReservation<'_>, UploadBusy> {
        let bytes = announced.unwrap_or(max_file);
        let others = {
            let mut busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
            if busy.versions.contains(&version) {
                return Err(UploadBusy::Version);
            }
            let (count, reserved) = busy.orgs.get(org).copied().unwrap_or((0, 0));
            if busy.versions.len() >= self.limits.total {
                return Err(UploadBusy::Instance);
            }
            if count >= self.limits.per_org {
                return Err(UploadBusy::Organization);
            }
            busy.versions.insert(version);
            busy.orgs
                .insert(org.clone(), (count + 1, reserved.saturating_add(bytes)));
            reserved
        };
        // Le jeton n'est construit qu'une fois le verrou rendu (sa destruction le reprend).
        Ok(UploadReservation {
            slots: self,
            org: org.clone(),
            version,
            bytes,
            others,
            announced: announced.is_some(),
        })
    }
}

/// Réservation d'un dépôt en cours, rendue à sa destruction (fin, refus ou abandon du client).
pub(crate) struct UploadReservation<'a> {
    slots: &'a UploadSlots,
    org: OrgId,
    version: PackageVersionId,
    bytes: u64,
    /// Octets retenus par les autres dépôts de l'organisation à l'ouverture de celui-ci.
    others: u64,
    /// La taille retenue est celle annoncée par le client.
    announced: bool,
}

impl UploadReservation<'_> {
    /// Ajuste le dépôt à ce qui reste du quota une fois comptés les fichiers enregistrés (`used`,
    /// lu après [`UploadSlots::hold`]) et les autres dépôts : une taille annoncée doit y tenir
    /// entière ; une taille inconnue est ramenée à ce qui reste.
    pub(crate) fn fit(&mut self, used: u64, quota: u64) -> Result<(), UploadBusy> {
        let remaining = quota.saturating_sub(used).saturating_sub(self.others);
        if remaining == 0 || (self.announced && self.bytes > remaining) {
            return Err(UploadBusy::Quota);
        }
        if self.bytes > remaining {
            let excess = self.bytes - remaining;
            let mut busy = self
                .slots
                .busy
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some((_, reserved)) = busy.orgs.get_mut(&self.org) {
                *reserved = reserved.saturating_sub(excess);
            }
            self.bytes = remaining;
        }
        Ok(())
    }

    /// Taille au plus du fichier de ce dépôt.
    pub(crate) fn bytes(&self) -> u64 {
        self.bytes
    }
}

impl Drop for UploadReservation<'_> {
    fn drop(&mut self) {
        let mut busy = self
            .slots
            .busy
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        busy.versions.remove(&self.version);
        if let Some((count, reserved)) = busy.orgs.get_mut(&self.org) {
            *count = count.saturating_sub(1);
            *reserved = reserved.saturating_sub(self.bytes);
            if *count == 0 {
                busy.orgs.remove(&self.org);
            }
        }
    }
}

/// Taille du corps annoncée par la requête (`Content-Length`), si elle est lisible.
fn announced_size(headers: &HeaderMap) -> Option<u64> {
    headers.get(CONTENT_LENGTH)?.to_str().ok()?.parse().ok()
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
    headers: HeaderMap,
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
    let announced = announced_size(&headers);
    if announced.is_some_and(|size| size > repository.max_file_bytes) {
        return Err(too_large(repository.max_file_bytes));
    }
    // Les dépôts en cours de l'organisation comptent au quota (#281) : celui-ci retient sa taille
    // annoncée (#320), ou la taille au plus s'il n'en annonce pas, rendue à sa fin. Un second dépôt
    // sur la même version est refusé, ainsi qu'au-delà du nombre de dépôts simultanés de
    // l'organisation ou de l'instance.
    let mut reservation = state
        .uploads()
        .hold(ctx.scope.org_id(), id, announced, repository.max_file_bytes)
        .map_err(upload_refused)?;
    let used = state.db().package_bytes_used(&ctx.scope).await?;
    reservation
        .fit(used, repository.quota_bytes)
        .map_err(upload_refused)?;
    let limit = reservation.bytes();
    let quota_bound = limit < repository.max_file_bytes;
    let mut upload = repository
        .store
        .begin_upload(limit)
        .await
        .map_err(|error| {
            tracing::error!(%error, "dépôt de paquets : écriture impossible");
            ApiError::internal()
        })?;
    let mut stream = body.into_data_stream();
    let deadline = Instant::now() + repository.uploads.max_duration;
    while let Some(chunk) = next_chunk(&mut stream, &repository.uploads, deadline).await? {
        match upload.write(&chunk).await {
            Ok(()) => {}
            // La réservation est la taille annoncée : au-delà, l'annonce était fausse.
            Err(StoreError::TooLarge { .. }) if announced.is_some() => {
                return Err(ApiError::invalid(
                    "le fichier dépasse la taille annoncée par la requête",
                ));
            }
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

#[cfg(test)]
mod upload_tests {
    use std::time::Duration;

    use axum::http::HeaderValue;

    use super::*;

    /// #281 : octets réservés au quota, une seule réception par version, plafonds par organisation
    /// et pour l'instance ; tout est rendu à la destruction de la réservation.
    #[test]
    fn upload_reservations_count_against_quota_and_are_capped() {
        let slots = UploadSlots::new(UploadLimits {
            per_org: 2,
            total: 3,
            idle_timeout: Duration::from_secs(1),
            max_duration: Duration::from_secs(1),
        });
        let (a, b) = (
            OrgId::new("org-a").expect("org"),
            OrgId::new("org-b").expect("org"),
        );
        let version = || PackageVersionId(Uuid::new_v4());
        // Taille non annoncée : ouverture puis ajustement au quota.
        let reserve = |org: &OrgId, id, used, quota, max_file| {
            let mut reservation = slots.hold(org, id, None, max_file)?;
            reservation.fit(used, quota)?;
            Ok::<_, UploadBusy>(reservation)
        };
        let first = version();
        // Quota 100, fichier 64 au plus, 10 déjà enregistrés.
        let a1 = reserve(&a, first, 10, 100, 64).expect("premier dépôt");
        assert_eq!(a1.bytes(), 64);
        assert_eq!(
            reserve(&a, first, 10, 100, 64).err(),
            Some(UploadBusy::Version)
        );
        let a2 = reserve(&a, version(), 10, 100, 64).expect("second");
        assert_eq!(a2.bytes(), 26, "ce qui reste du quota");
        drop(a2);
        let a3 = reserve(&a, version(), 0, 1_000, 64).expect("quota large");
        assert_eq!(
            reserve(&a, version(), 0, 1_000, 64).err(),
            Some(UploadBusy::Organization)
        );
        let b1 = reserve(&b, version(), 0, 1_000, 64).expect("B");
        assert_eq!(
            reserve(&b, version(), 0, 1_000, 64).err(),
            Some(UploadBusy::Instance)
        );
        drop((a1, a3, b1));
        let busy = slots.busy.lock().unwrap_or_else(PoisonError::into_inner);
        assert!(busy.versions.is_empty() && busy.orgs.is_empty(), "{busy:?}");
    }

    fn slots() -> UploadSlots {
        UploadSlots::new(UploadLimits {
            per_org: 8,
            total: 8,
            idle_timeout: Duration::from_secs(1),
            max_duration: Duration::from_secs(1),
        })
    }

    /// #320 : une taille annoncée est retenue telle quelle, pas la taille au plus d'un fichier, et
    /// les dépôts simultanés ne dépassent jamais le quota.
    #[test]
    fn announced_sizes_are_reserved_and_never_exceed_the_quota() {
        let slots = slots();
        let org = OrgId::new("org-a").expect("org");
        let version = || PackageVersionId(Uuid::new_v4());
        let open = |announced, used| {
            let mut reservation = slots.hold(&org, version(), announced, 80)?;
            reservation.fit(used, 100)?;
            Ok::<_, UploadBusy>(reservation)
        };
        let first = open(Some(30), 10).expect("30");
        let second = open(Some(40), 10).expect("40 à côté de 30");
        assert_eq!((first.bytes(), second.bytes()), (30, 40));
        assert_eq!(open(Some(21), 10).err(), Some(UploadBusy::Quota));
        // Sans annonce : ramené à ce qui reste, puis plus rien.
        let third = open(None, 10).expect("reste");
        assert_eq!(third.bytes(), 20);
        assert_eq!(open(None, 10).err(), Some(UploadBusy::Quota));
        assert_eq!(open(Some(1), 10).err(), Some(UploadBusy::Quota));
        drop((first, second, third));
        let busy = slots.busy.lock().unwrap_or_else(PoisonError::into_inner);
        assert!(busy.orgs.is_empty(), "{busy:?}");
    }

    /// #320 : un dépôt enregistré puis terminé pendant qu'un autre lit la taille occupée reste
    /// compté par ce dernier.
    #[test]
    fn an_upload_finishing_meanwhile_is_still_counted() {
        let slots = slots();
        let org = OrgId::new("org-a").expect("org");
        let version = || PackageVersionId(Uuid::new_v4());
        let finishing = slots.hold(&org, version(), Some(60), 80).expect("premier");
        let mut next = slots.hold(&org, version(), Some(60), 80).expect("second");
        // La taille occupée a été lue avant l'enregistrement du premier (0), qui se termine ensuite.
        drop(finishing);
        assert_eq!(next.fit(0, 100).err(), Some(UploadBusy::Quota));
    }

    #[test]
    fn announced_size_reads_content_length() {
        let mut headers = HeaderMap::new();
        assert_eq!(announced_size(&headers), None);
        headers.insert(CONTENT_LENGTH, HeaderValue::from_static("42"));
        assert_eq!(announced_size(&headers), Some(42));
        headers.insert(CONTENT_LENGTH, HeaderValue::from_static("-1"));
        assert_eq!(announced_size(&headers), None);
    }
}
