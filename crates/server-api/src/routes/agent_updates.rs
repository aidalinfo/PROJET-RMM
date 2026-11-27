//! Auto-mise à jour des agents (CDC §4.3 mécanisme 7, S6 ; ADR 0007).
//!
//! - **Versions publiées** : catalogue de l'instance. Tout membre qui voit le parc peut les lister ;
//!   les publier et les retirer est réservé à l'**administrateur de l'instance** (rôle global
//!   `admin` de Better Auth, `403` audité sinon). Le binaire est envoyé en flux ; le serveur en
//!   calcule taille et SHA-256, que l'agent vérifiera avant toute bascule.
//! - **Campagnes** : par organisation. Les voir : `view_machines` ; les créer et les annuler :
//!   `manage_machines`. Une campagne d'une autre organisation est introuvable (`404`).

use axum::Json;
use axum::body::Body;
use axum::http::StatusCode;
use futures_util::StreamExt;
use rmm_server_core::repo::agent_updates::{CampaignTargets, NewAgentRelease, NewCampaign};
use rmm_server_core::store::{StoreError, sha256_hex};
use rmm_server_core::{AgentReleaseId, GroupId, MachineId, UpdateCampaignId};
use uuid::Uuid;

use crate::auth::{ApiJson, ApiPath, ApiQuery, Need, need};
use crate::dto::{PageQuery, page_request};
use crate::dto_agent_updates::{
    AgentReleaseDto, AgentReleaseFileBody, AgentReleaseListDto, AgentReleaseListQuery,
    CampaignDetailDto, CampaignDto, CampaignPageDto, NewCampaignDto, PublishAgentReleaseQuery,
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
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| ApiError::invalid("envoi du fichier interrompu"))?;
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
                file_name: query.file_name,
                notes: query.notes,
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
