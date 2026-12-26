//! Auto-mise à jour des agents (CDC §4.3 mécanisme 7, S6 ; ADR 0007).
//!
//! - **Versions publiées** : catalogue de l'instance. Tout membre qui voit le parc peut les lister ;
//!   les publier et les retirer est réservé à l'**administrateur de l'instance** (rôle global
//!   `admin` de Better Auth, `403` audité sinon). Le binaire est envoyé en flux ; le serveur en
//!   calcule taille et SHA-256, que l'agent vérifiera avant toute bascule.
//! - **Téléchargement d'un installeur** (ADR 0015) : toute version active, pour quiconque peut
//!   enrôler des machines (`manage_enrollment`) ; audité dans son organisation
//!   (`agent_release.download`). Pas de lien anonyme : la requête porte le jeton de la console.
//!   **Exception de l'APK Android** (lot 13, ADR 0020) : le téléphone n'a ni compte ni agent quand
//!   il télécharge l'application. Qui peut enrôler crée un **lien à durée limitée** sur une version
//!   Android (`agent_release.link`) ; `GET /agent-downloads/{jeton}` sert alors l'APK sans compte,
//!   hors liste d'IP de l'organisation (le téléphone n'est pas sur le réseau des techniciens), le
//!   jeton étant la seule autorisation ; chaque téléchargement est audité dans l'organisation du
//!   lien. Un jeton inconnu, expiré ou d'une version retirée donne `404`, sans dire pourquoi.
//! - **Campagnes** : par organisation. Les voir : `view_machines` ; les créer et les annuler :
//!   `manage_machines`. Une campagne d'une autre organisation est introuvable (`404`).

use std::io;

use axum::Json;
use axum::body::{Body, Bytes};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE, ETAG, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{Extensions, HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use futures_util::Stream;
use rmm_protocol::handshake::OsFamily;
use rmm_server_core::repo::agent_updates::AgentRelease;
use rmm_server_core::repo::agent_updates::{CampaignTargets, NewAgentRelease, NewCampaign};
use rmm_server_core::repo::download_links::{DEFAULT_MAX_DOWNLOADS, MAX_LINK_VALIDITY};
use rmm_server_core::store::{StoreError, sha256_hex};
use rmm_server_core::{AgentDownloadLinkId, AgentReleaseId, GroupId, MachineId, UpdateCampaignId};
use rmm_server_core::{AuditEvent, OrgScope};
use serde_json::json;
use tokio::io::AsyncReadExt;
use uuid::Uuid;

use crate::auth::{ApiJson, ApiPath, ApiQuery, Need, need, request_ip};
use crate::dto::{PageQuery, page_request};
use crate::dto_agent_updates::{
    AgentDownloadLinkDto, AgentReleaseDto, AgentReleaseFileBody, AgentReleaseListDto,
    AgentReleaseListQuery, CampaignDetailDto, CampaignDto, CampaignPageDto,
    NewAgentDownloadLinkDto, NewCampaignDto, PublishAgentReleaseQuery,
};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

fn repository_unavailable() -> ApiError {
    ApiError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "repository_unavailable",
        "dépôt des binaires non configuré sur ce serveur",
    )
}

/// Versions d'agent publiées, les plus récentes d'abord.
#[utoipa::path(
    get,
    path = "/agent-releases",
    tag = "agent-updates",
    params(AgentReleaseListQuery),
    responses((status = 200, body = AgentReleaseListDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn list_agent_releases(
    Need(_ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiQuery(query): ApiQuery<AgentReleaseListQuery>,
) -> Result<Json<AgentReleaseListDto>, ApiError> {
    let releases = state
        .db()
        .list_agent_releases(query.include_retired)
        .await?;
    Ok(Json(AgentReleaseListDto {
        items: releases.into_iter().map(Into::into).collect(),
    }))
}

/// Publie une version d'agent pour un système et une architecture (administrateur de l'instance,
/// audité : `agent_release.publish`). Le binaire est le corps, **en flux**
/// (`application/octet-stream`). `409` si cette version est déjà publiée pour ce système et cette
/// architecture ; `413` au-delà de la taille maximale d'un fichier du dépôt.
#[utoipa::path(
    put,
    path = "/agent-releases",
    tag = "agent-updates",
    params(PublishAgentReleaseQuery),
    request_body(content = AgentReleaseFileBody, content_type = "application/octet-stream"),
    responses(
        (status = 201, body = AgentReleaseDto),
        (status = 400, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 409, body = ErrorBody),
        (status = 413, body = ErrorBody),
        (status = 503, body = ErrorBody)
    )
)]
pub(crate) async fn publish_agent_release(
    Need(ctx, _): Need<need::Authenticated>,
    state: State,
    ApiQuery(query): ApiQuery<PublishAgentReleaseQuery>,
    body: Body,
) -> Result<(StatusCode, Json<AgentReleaseDto>), ApiError> {
    // Tout ce qui peut refuser la publication est vérifié avant de lire le corps.
    ctx.require_instance_admin(&state).await?;
    rmm_server_core::repo::agent_updates::check_version(&query.version)?;
    rmm_server_core::repo::packages::clean_file_name(&query.file_name)?;
    check_android_file_name(OsFamily::from(query.os_family), &query.file_name)?;
    rmm_server_core::repo::agent_updates::check_update_signature(
        query.signature.as_deref(),
        query.os_family.into(),
        query.kind.into(),
    )?;
    let repository = state.packages().ok_or_else(repository_unavailable)?;
    let limit = repository.max_file_bytes;
    let mut upload = repository
        .store
        .begin_upload(limit)
        .await
        .map_err(|error| {
            tracing::error!(%error, "dépôt des binaires : écriture impossible");
            ApiError::internal()
        })?;
    // Même délai d'inactivité et même échéance qu'un dépôt de paquet (#281).
    let mut stream = body.into_data_stream();
    let deadline = tokio::time::Instant::now() + repository.uploads.max_duration;
    while let Some(chunk) =
        crate::routes::packages::next_chunk(&mut stream, &repository.uploads, deadline).await?
    {
        match upload.write(&chunk).await {
            Ok(()) => {}
            Err(StoreError::TooLarge { limit }) => {
                return Err(ApiError::new(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "too_large",
                    format!("fichier trop volumineux : {limit} octets au plus"),
                ));
            }
            Err(error) => {
                tracing::error!(%error, "dépôt des binaires : écriture impossible");
                return Err(ApiError::internal());
            }
        }
    }
    let sealed = match upload.seal().await {
        Ok(sealed) => sealed,
        Err(StoreError::Empty) => return Err(ApiError::invalid("fichier vide")),
        Err(error) => {
            tracing::error!(%error, "dépôt des binaires : écriture impossible");
            return Err(ApiError::internal());
        }
    };
    // La version est enregistrée (sous le verrou du contenu) avant que le fichier soit rangé :
    // une suppression d'orphelin concurrente du même contenu ne peut pas emporter un fichier cité.
    let release = state
        .db()
        .publish_agent_release(
            &ctx.scope,
            NewAgentRelease {
                version: query.version,
                os_family: query.os_family.into(),
                arch: query.arch.into(),
                kind: query.kind.into(),
                file_name: query.file_name,
                notes: query.notes,
                update_signature: query.signature,
            },
            sealed.file(),
        )
        .await?;
    if let Err(error) = sealed.place().await {
        tracing::error!(%error, release = %release.id, "dépôt des binaires : version enregistrée mais fichier non rangé");
        return Err(ApiError::internal());
    }
    Ok((StatusCode::CREATED, Json(release.into())))
}

/// Taille des morceaux lus et envoyés.
const CHUNK: usize = 64 * 1024;

/// Type MIME d'un APK : le navigateur du téléphone propose de l'installer.
pub(crate) const APK_CONTENT_TYPE: &str = "application/vnd.android.package-archive";
/// Validité par défaut d'un lien de téléchargement de l'APK.
const DEFAULT_LINK_SECS: u32 = 24 * 3600;

/// Android n'installe qu'un fichier `.apk` : un autre nom est refusé à la publication.
fn check_android_file_name(os: OsFamily, file_name: &str) -> Result<(), ApiError> {
    if os == OsFamily::Android && !file_name.to_ascii_lowercase().ends_with(".apk") {
        return Err(ApiError::invalid(
            "version Android : le fichier publié doit être un APK (.apk)",
        ));
    }
    Ok(())
}

/// Type du fichier servi : APK pour Android, flux d'octets sinon.
fn release_content_type(release: &AgentRelease) -> &'static str {
    match release.os_family {
        OsFamily::Android => APK_CONTENT_TYPE,
        OsFamily::Windows | OsFamily::Linux | OsFamily::Macos => "application/octet-stream",
    }
}

/// Nom de fichier sûr pour `Content-Disposition` : lettres, chiffres, `.`, `-`, `_`, `+` ; un nom
/// qui en perdrait tout devient `rmm-agent`.
fn attachment_name(file_name: &str) -> String {
    let cleaned: String = file_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.chars().any(|c| c.is_ascii_alphanumeric()) {
        cleaned
    } else {
        "rmm-agent".to_owned()
    }
}

/// Lit `size` octets de `file`, par morceaux. Un fichier plus court que prévu est une erreur (le
/// téléchargement est coupé, jamais complété par un contenu tronqué).
fn file_stream(file: tokio::fs::File, size: u64) -> impl Stream<Item = io::Result<Bytes>> {
    futures_util::stream::try_unfold((file, size), |(mut file, remaining)| async move {
        if remaining == 0 {
            return Ok(None);
        }
        let want = usize::try_from(remaining).map_or(CHUNK, |r| r.min(CHUNK));
        let mut buffer = vec![0_u8; want];
        let read = file.read(&mut buffer).await?;
        if read == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "fichier du dépôt plus court que prévu",
            ));
        }
        buffer.truncate(read);
        let left = remaining.saturating_sub(u64::try_from(read).unwrap_or(remaining));
        Ok(Some((Bytes::from(buffer), (file, left))))
    })
}

/// Télécharge le fichier d'une version publiée **active** : l'installeur de l'agent (ADR 0015).
/// Réservé à qui peut enrôler des machines (`manage_enrollment`), audité dans son organisation
/// (`agent_release.download`). `404` si la version n'existe pas ou a été retirée. Le corps est le
/// fichier tel que publié ; son SHA-256 est celui de la liste des versions (et l'`ETag`).
#[utoipa::path(
    get,
    path = "/agent-releases/{id}/file",
    tag = "agent-updates",
    params(("id" = Uuid, Path)),
    responses(
        (status = 200, content_type = "application/octet-stream", body = AgentReleaseFileBody),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 503, body = ErrorBody)
    )
)]
pub(crate) async fn download_agent_release(
    Need(ctx, _): Need<need::ManageEnrollment>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Response, ApiError> {
    // Dépôt absent : 503 avant toute lecture du catalogue.
    state.packages().ok_or_else(repository_unavailable)?;
    let release = state
        .db()
        .get_active_agent_release(AgentReleaseId(id))
        .await?;
    serve_release(&state, &ctx.scope, &release, None).await
}

/// Sert le fichier d'une version active, après l'avoir audité (`agent_release.download`) dans
/// l'organisation de `scope` (`link` : lien sans compte par lequel il est demandé).
async fn serve_release(
    state: &ApiState,
    scope: &OrgScope,
    release: &AgentRelease,
    link: Option<Uuid>,
) -> Result<Response, ApiError> {
    let repository = state.packages().ok_or_else(repository_unavailable)?;
    let path = repository.store.path_of(&release.sha256);
    let file = tokio::fs::File::open(&path).await.map_err(|error| {
        tracing::error!(%error, release = %release.id, "binaire d'agent absent du dépôt");
        ApiError::internal()
    })?;
    match file.metadata().await {
        Ok(meta) if meta.len() == release.size => {}
        Ok(_) | Err(_) => {
            tracing::error!(release = %release.id, "binaire d'agent altéré dans le dépôt (taille)");
            return Err(ApiError::internal());
        }
    }
    let sha256 = sha256_hex(&release.sha256);
    let mut details = json!({
        "version": release.version,
        "os_family": crate::dto::OsFamilyDto::from(release.os_family),
        "arch": crate::dto::ArchDto::from(release.arch),
        "kind": release.kind.as_str(),
        "file_name": release.file_name,
        "sha256": sha256,
    });
    if let Some(link) = link {
        details["link_id"] = json!(link);
    }
    state
        .db()
        .record_audit(
            scope,
            AuditEvent::new("agent_release.download")
                .target("agent_release", release.id)
                .details(details),
        )
        .await?;
    let disposition = HeaderValue::from_str(&format!(
        "attachment; filename=\"{}\"",
        attachment_name(&release.file_name)
    ))
    .map_err(|_| ApiError::internal())?;
    let etag = HeaderValue::from_str(&format!("\"{sha256}\"")).map_err(|_| ApiError::internal())?;
    let mut response = Response::new(Body::from_stream(file_stream(file, release.size)));
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static(release_content_type(release)),
    );
    headers.insert(CONTENT_DISPOSITION, disposition);
    headers.insert(CONTENT_LENGTH, HeaderValue::from(release.size));
    headers.insert(ETAG, etag);
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Ok(response)
}

/// Crée un lien de téléchargement **sans compte** de l'APK d'une version Android active (lot 13,
/// ADR 0020), valable 24 heures par défaut (7 jours au plus). Réservé à qui peut enrôler des
/// machines (`manage_enrollment`), audité (`agent_release.link`). `400` si la version n'est pas un
/// APK Android ; `404` si elle n'existe pas ou a été retirée. Le secret n'est rendu qu'ici.
#[utoipa::path(
    post,
    path = "/agent-releases/{id}/download-links",
    tag = "agent-updates",
    params(("id" = Uuid, Path)),
    request_body = NewAgentDownloadLinkDto,
    responses(
        (status = 201, body = AgentDownloadLinkDto),
        (status = 400, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn create_download_link(
    Need(ctx, _): Need<need::ManageEnrollment>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<NewAgentDownloadLinkDto>,
) -> Result<(StatusCode, Json<AgentDownloadLinkDto>), ApiError> {
    let secs = body.valid_for_secs.unwrap_or(DEFAULT_LINK_SECS);
    let valid_for = time::Duration::seconds(i64::from(secs));
    if valid_for > MAX_LINK_VALIDITY {
        return Err(ApiError::invalid(
            "durée de validité du lien : de 1 s à 7 jours",
        ));
    }
    let max_downloads = body.max_downloads.unwrap_or(DEFAULT_MAX_DOWNLOADS);
    let (link, secret) = state
        .db()
        .create_agent_download_link(&ctx.scope, AgentReleaseId(id), valid_for, max_downloads)
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(AgentDownloadLinkDto {
            id: link.id.0,
            release_id: link.release_id.0,
            path: format!("/api/v1/agent-downloads/{}", secret.expose()),
            expires_at: link.expires_at,
            max_downloads: link.max_downloads,
        }),
    ))
}

/// Révoque un lien de téléchargement sans compte de l'organisation (#59) : il ne sert plus rien,
/// aussitôt. Réservé à qui peut enrôler des machines (`manage_enrollment`), audité
/// (`agent_release.link_revoke`). `404` pour un lien inconnu ou d'une autre organisation.
#[utoipa::path(
    post,
    path = "/agent-download-links/{id}/revoke",
    tag = "agent-updates",
    params(("id" = Uuid, Path)),
    responses(
        (status = 204),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn revoke_download_link(
    Need(ctx, _): Need<need::ManageEnrollment>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    state
        .db()
        .revoke_agent_download_link(&ctx.scope, AgentDownloadLinkId(id))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Télécharge l'APK par un lien **sans compte** (lot 13, ADR 0020) : pas de jeton de la console,
/// pas de liste d'IP (le téléphone n'est pas sur le réseau des techniciens) ; le secret du lien est
/// la seule autorisation. Audité dans l'organisation du lien (`agent_release.download`, avec
/// `link_id` et l'adresse du téléphone), au plus autant de fois que le plafond du lien. `404` si le
/// lien est inconnu, expiré, révoqué, épuisé, ou sa version retirée, sans dire pourquoi.
#[utoipa::path(
    get,
    path = "/agent-downloads/{token}",
    tag = "agent-updates",
    params(("token" = String, Path, description = "Secret du lien (`rmm_apk_…`)")),
    security(()),
    responses(
        (status = 200, content_type = "application/vnd.android.package-archive", body = AgentReleaseFileBody),
        (status = 404, body = ErrorBody),
        (status = 503, body = ErrorBody)
    )
)]
pub(crate) async fn download_by_link(
    state: State,
    extensions: Extensions,
    headers: HeaderMap,
    ApiPath(token): ApiPath<String>,
) -> Result<Response, ApiError> {
    let ip = request_ip(&extensions, &headers, &state)?;
    let link = state.db().resolve_agent_download_link(&token).await?;
    let scope = OrgScope::system_for(link.org.clone(), "agent_download_link").with_source_ip(ip);
    serve_release(&state, &scope, &link.release, Some(link.id.0)).await
}

/// Retire une version (administrateur de l'instance, audité : `agent_release.retire`). **Toujours
/// possible** (retrait d'urgence) : les machines qui attendent ou reçoivent ce binaire sont closes
/// `cancelled` dans **toutes** les organisations (le catalogue est celui de l'instance), et son
/// téléchargement est refusé dès le retrait. Une machine déjà en période d'essai peut encore
/// basculer : sa version annoncée fait foi.
#[utoipa::path(
    delete,
    path = "/agent-releases/{id}",
    tag = "agent-updates",
    params(("id" = Uuid, Path)),
    responses(
        (status = 204),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn retire_agent_release(
    Need(ctx, _): Need<need::Authenticated>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    ctx.require_instance_admin(&state).await?;
    let sha256 = state
        .db()
        .retire_agent_release(&ctx.scope, AgentReleaseId(id))
        .await?;
    if let Some(repository) = state.packages()
        && let Err(error) = state
            .db()
            .remove_package_file_if_unused(&repository.store, &sha256)
            .await
    {
        tracing::warn!(%error, sha256 = %sha256_hex(&sha256), "binaire d'agent non supprimé");
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Campagnes de mise à jour de l'organisation, de la plus récente à la plus ancienne.
#[utoipa::path(
    get,
    path = "/agent-update-campaigns",
    tag = "agent-updates",
    params(PageQuery),
    responses((status = 200, body = CampaignPageDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn list_campaigns(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<CampaignPageDto>, ApiError> {
    let page = state
        .db()
        .list_agent_update_campaigns(&ctx.scope, page_request(query.limit, query.offset))
        .await?;
    Ok(Json(CampaignPageDto {
        items: page.items.into_iter().map(Into::into).collect(),
        next_offset: page.next_offset,
    }))
}

/// Lance une campagne de mise à jour sur des machines ou un groupe (audité :
/// `agent_update.campaign.create`). Le planificateur l'envoie par lots ; il l'arrête si la part de
/// refus et de retours arrière dépasse le seuil, et la fait expirer à son échéance (`deadline_hours`,
/// 7 jours par défaut) : les machines non terminées sont alors closes.
#[utoipa::path(
    post,
    path = "/agent-update-campaigns",
    tag = "agent-updates",
    request_body = NewCampaignDto,
    responses(
        (status = 201, body = CampaignDto),
        (status = 400, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn create_campaign(
    Need(ctx, _): Need<need::ManageMachines>,
    state: State,
    ApiJson(body): ApiJson<NewCampaignDto>,
) -> Result<(StatusCode, Json<CampaignDto>), ApiError> {
    let targets = match (body.machine_ids, body.group_id) {
        (Some(machines), None) => {
            CampaignTargets::Machines(machines.into_iter().map(MachineId).collect())
        }
        (None, Some(group)) => CampaignTargets::Group(GroupId(group)),
        _ => {
            return Err(ApiError::invalid(
                "cible : machine_ids ou group_id, l'un des deux exactement",
            ));
        }
    };
    let campaign = state
        .db()
        .create_agent_update_campaign(
            &ctx.scope,
            NewCampaign {
                name: body.name,
                version: body.version,
                targets,
                batch_size: body.batch_size,
                failure_threshold_percent: body.failure_threshold_percent,
                rollback_after_secs: body.rollback_after_secs,
                deadline_hours: body.deadline_hours,
            },
        )
        .await?;
    Ok((StatusCode::CREATED, Json(campaign.into())))
}

/// Une campagne et l'état de chacune de ses machines.
#[utoipa::path(
    get,
    path = "/agent-update-campaigns/{id}",
    tag = "agent-updates",
    params(("id" = Uuid, Path)),
    responses(
        (status = 200, body = CampaignDetailDto),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn get_campaign(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<CampaignDetailDto>, ApiError> {
    let id = UpdateCampaignId(id);
    let campaign = state.db().get_agent_update_campaign(&ctx.scope, id).await?;
    let targets = state.db().list_agent_update_targets(&ctx.scope, id).await?;
    Ok(Json(CampaignDetailDto {
        campaign: campaign.into(),
        targets: targets.into_iter().map(Into::into).collect(),
    }))
}

/// Annule une campagne en cours (audité : `agent_update.campaign.cancel`). Les machines en
/// attente sont closes ; celles dont la mise à jour est en cours vont à leur terme.
#[utoipa::path(
    post,
    path = "/agent-update-campaigns/{id}/cancel",
    tag = "agent-updates",
    params(("id" = Uuid, Path)),
    responses(
        (status = 200, body = CampaignDto),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn cancel_campaign(
    Need(ctx, _): Need<need::ManageMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<CampaignDto>, ApiError> {
    let campaign = state
        .db()
        .cancel_agent_update_campaign(&ctx.scope, UpdateCampaignId(id))
        .await?;
    Ok(Json(campaign.into()))
}

#[cfg(test)]
mod tests {
    use super::{OsFamily, attachment_name, check_android_file_name};

    #[test]
    fn une_version_android_doit_etre_un_apk() {
        assert!(check_android_file_name(OsFamily::Android, "rmm-agent-0.4.0.apk").is_ok());
        assert!(check_android_file_name(OsFamily::Android, "RMM.APK").is_ok());
        assert!(check_android_file_name(OsFamily::Android, "rmm-agent").is_err());
        assert!(check_android_file_name(OsFamily::Windows, "rmm-agent.exe").is_ok());
    }

    #[test]
    fn le_nom_du_fichier_telecharge_est_sur() {
        assert_eq!(
            attachment_name("rmm-agent_0.2.0-1_amd64.deb"),
            "rmm-agent_0.2.0-1_amd64.deb"
        );
        assert_eq!(attachment_name("rmm-agent.exe"), "rmm-agent.exe");
        assert_eq!(attachment_name("a\"b;c.exe"), "a_b_c.exe");
        assert_eq!(attachment_name("ééé"), "rmm-agent");
    }
}
