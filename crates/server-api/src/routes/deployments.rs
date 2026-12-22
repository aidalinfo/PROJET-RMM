//! Déploiements de paquets et de correctifs Windows (lot 5) : création, suivi par machine, journal
//! d'exécution, relance, annulation. L'exécution elle-même est l'affaire du planificateur
//! (`rmm-server-tasks`), qui démarre chaque déploiement dans sa fenêtre.
//!
//! Droits : `ManagePackages` pour un paquet, `InstallPatches` pour des correctifs. La relance et
//! l'annulation exigent celui du type du déploiement ; un rôle qui n'a aucun des deux est refusé
//! avant toute lecture.

use axum::Json;
use axum::http::StatusCode;
use rmm_protocol::ids::DeploymentId;
use rmm_protocol::messages::ServerMessage;
use rmm_server_core::repo::deployments::{
    DeploymentKind, DeploymentPayload, DeploymentTargets, NewDeployment,
};
use rmm_server_core::{
    AuditEvent, Capability, GroupId, MachineId, MaintenanceWindowId, Outcome, PackageVersionId,
};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::auth::{ApiJson, ApiPath, ApiQuery, Ctx, Need, audit_denial, need};
use crate::dto::{PageQuery, page_request, parse_time};
use crate::dto_lot5::{
    DeploymentDto, DeploymentEventPageDto, DeploymentPageDto, DeploymentTargetPageDto,
    NewDeploymentDto, NewUpdatesDeploymentDto, RetriedDeploymentDto, RetryQuery,
};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

fn targets(
    machine_ids: Option<Vec<Uuid>>,
    group_id: Option<Uuid>,
) -> Result<DeploymentTargets, ApiError> {
    match (machine_ids, group_id) {
        (Some(machines), None) => Ok(DeploymentTargets::Machines(
            machines.into_iter().map(MachineId).collect(),
        )),
        (None, Some(group)) => Ok(DeploymentTargets::Group(GroupId(group))),
        _ => Err(ApiError::invalid(
            "cible : machine_ids ou group_id, l'un des deux exactement",
        )),
    }
}

/// Le rôle a-t-il le droit de piloter des déploiements d'au moins un type ? Sinon `403` audité,
/// avant toute lecture.
async fn require_any_deploy(state: &ApiState, ctx: &Ctx) -> Result<(), ApiError> {
    if ctx.scope.can(Capability::ManagePackages) || ctx.scope.can(Capability::InstallPatches) {
        return Ok(());
    }
    audit_denial(
        state,
        &ctx.scope,
        AuditEvent::new("authz.denied")
            .outcome(Outcome::Denied)
            .details(json!({ "capability": "manage_packages|install_patches" })),
    )
    .await;
    Err(ApiError::forbidden())
}

fn capability_for(kind: DeploymentKind) -> Capability {
    match kind {
        DeploymentKind::Package => Capability::ManagePackages,
        DeploymentKind::WindowsUpdates => Capability::InstallPatches,
    }
}

/// Déploiements de l'organisation, du plus récent au plus ancien.
#[utoipa::path(
    get,
    path = "/deployments",
    tag = "deployments",
    params(PageQuery),
    responses((status = 200, body = DeploymentPageDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn list_deployments(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<DeploymentPageDto>, ApiError> {
    let page = state
        .db()
        .list_deployments(&ctx.scope, page_request(query.limit, query.offset))
        .await?;
    Ok(Json(DeploymentPageDto::from_page(page)))
}

/// Déploie une version de paquet sur des machines ou un groupe (audité). Le planificateur le
/// démarre à `start_at`, dans la fenêtre de maintenance s'il en a une. Système incompatible (paquet
/// Windows sur Linux, `.deb`/`.rpm` sur Windows, `.rpm` sur Debian ou Ubuntu, `.deb` sur Rocky,
/// AlmaLinux ou Fedora) : machine désignée, `400 incompatible_targets` ; machine d'un groupe, `not_applicable`.
#[utoipa::path(
    post,
    path = "/deployments",
    tag = "deployments",
    request_body = NewDeploymentDto,
    responses(
        (status = 201, body = DeploymentDto),
        (status = 400, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn create_deployment(
    Need(ctx, _): Need<need::ManagePackages>,
    state: State,
    ApiJson(body): ApiJson<NewDeploymentDto>,
) -> Result<(StatusCode, Json<DeploymentDto>), ApiError> {
    // Issue #49 : pas d'action depuis la console pendant qu'un agent IA tient un poste.
    crate::ai_desktop::refuse_while_ai_session(&state, &ctx, None).await?;
    let request = NewDeployment {
        name: body.name,
        payload: DeploymentPayload::Package(PackageVersionId(body.package_version_id)),
        targets: targets(body.machine_ids, body.group_id)?,
        start_at: body.start_at,
        expires_at: body.expires_at,
        maintenance_window: body.maintenance_window_id.map(MaintenanceWindowId),
        max_concurrency: body.max_concurrency,
        max_attempts: body.max_attempts,
        timeout_secs: body.timeout_secs,
    };
    let deployment = state
        .db()
        .create_deployment(&ctx.scope, request, OffsetDateTime::now_utc())
        .await?;
    Ok((StatusCode::CREATED, Json(deployment.into())))
}

/// Déclenche l'installation de correctifs Windows (lot 5 critère 4), sur des machines ou un
/// groupe, tout de suite ou dans une fenêtre (audité : `windows_updates.install`). Machine non
/// Windows : désignée, `400 incompatible_targets` ; dans un groupe, `not_applicable`.
#[utoipa::path(
    post,
    path = "/windows-update-deployments",
    tag = "deployments",
    request_body = NewUpdatesDeploymentDto,
    responses(
        (status = 201, body = DeploymentDto),
        (status = 400, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn create_updates_deployment(
    Need(ctx, _): Need<need::InstallPatches>,
    state: State,
    ApiJson(body): ApiJson<NewUpdatesDeploymentDto>,
) -> Result<(StatusCode, Json<DeploymentDto>), ApiError> {
    // Issue #49 : pas d'action depuis la console pendant qu'un agent IA tient un poste.
    crate::ai_desktop::refuse_while_ai_session(&state, &ctx, None).await?;
    let request = NewDeployment {
        name: body.name,
        payload: DeploymentPayload::WindowsUpdates(body.update_ids),
        targets: targets(body.machine_ids, body.group_id)?,
        start_at: body.start_at,
        expires_at: body.expires_at,
        maintenance_window: body.maintenance_window_id.map(MaintenanceWindowId),
        max_concurrency: body.max_concurrency,
        max_attempts: body.max_attempts,
        timeout_secs: body.timeout_secs,
    };
    let deployment = state
        .db()
        .create_deployment(&ctx.scope, request, OffsetDateTime::now_utc())
        .await?;
    Ok((StatusCode::CREATED, Json(deployment.into())))
}

/// Détail d'un déploiement, avec le décompte des machines par état.
#[utoipa::path(
    get,
    path = "/deployments/{id}",
    tag = "deployments",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = DeploymentDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn get_deployment(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<DeploymentDto>, ApiError> {
    let deployment = state
        .db()
        .get_deployment(&ctx.scope, DeploymentId(id))
        .await?;
    Ok(Json(deployment.into()))
}

/// État par machine (lot 5 critère 1) : état, code de retour, dates, fin du journal.
#[utoipa::path(
    get,
    path = "/deployments/{id}/targets",
    tag = "deployments",
    params(("id" = Uuid, Path), PageQuery),
    responses((status = 200, body = DeploymentTargetPageDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn list_deployment_targets(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<DeploymentTargetPageDto>, ApiError> {
    let page = state
        .db()
        .list_deployment_targets(
            &ctx.scope,
            DeploymentId(id),
            page_request(query.limit, query.offset),
        )
        .await?;
    Ok(Json(DeploymentTargetPageDto::from_page(page)))
}

/// Journal d'exécution du déploiement, dans l'ordre.
#[utoipa::path(
    get,
    path = "/deployments/{id}/events",
    tag = "deployments",
    params(("id" = Uuid, Path), PageQuery),
    responses((status = 200, body = DeploymentEventPageDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn list_deployment_events(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<DeploymentEventPageDto>, ApiError> {
    let page = state
        .db()
        .list_deployment_events(
            &ctx.scope,
            DeploymentId(id),
            page_request(query.limit, query.offset),
        )
        .await?;
    Ok(Json(DeploymentEventPageDto::from_page(page)))
}

/// Relance (lot 5 critère 2) : seules les machines en échec ou hors ligne repartent ; celles qui
/// ont réussi ne sont pas réinstallées (audité).
#[utoipa::path(
    post,
    path = "/deployments/{id}/retry",
    tag = "deployments",
    params(("id" = Uuid, Path), RetryQuery),
    responses(
        (status = 200, body = RetriedDeploymentDto),
        (status = 400, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn retry_deployment(
    Need(ctx, _): Need<need::Authenticated>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<RetryQuery>,
) -> Result<Json<RetriedDeploymentDto>, ApiError> {
    require_any_deploy(&state, &ctx).await?;
    let expires_at = parse_time("expires_at", query.expires_at.as_deref())?;
    let id = DeploymentId(id);
    let deployment = state.db().get_deployment(&ctx.scope, id).await?;
    ctx.require(&state, capability_for(deployment.kind)).await?;
    let retried = state
        .db()
        .retry_deployment(&ctx.scope, id, expires_at, OffsetDateTime::now_utc())
        .await?;
    let deployment = state.db().get_deployment(&ctx.scope, id).await?;
    Ok(Json(RetriedDeploymentDto {
        retried,
        deployment: deployment.into(),
    }))
}

/// Annule un déploiement actif : les machines en attente ne recevront rien, et l'arrêt des
/// installations de paquet en cours est demandé aux agents (audité). Un agent trop ancien, ou une
/// installation de correctifs Windows, va au bout, comme un gestionnaire de paquets Linux ou macOS
/// déjà lancé : le journal du déploiement le dit.
#[utoipa::path(
    post,
    path = "/deployments/{id}/cancel",
    tag = "deployments",
    params(("id" = Uuid, Path)),
    responses(
        (status = 200, body = DeploymentDto),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn cancel_deployment(
    Need(ctx, _): Need<need::Authenticated>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<DeploymentDto>, ApiError> {
    // Au rôle seul : couper « Paquets et correctifs » n'empêche pas d'arrêter un déploiement
    // programmé ou en cours (#57, ADR 0026).
    if !(ctx.scope.can_by_role(Capability::ManagePackages)
        || ctx.scope.can_by_role(Capability::InstallPatches))
    {
        audit_denial(
            &state,
            &ctx.scope,
            AuditEvent::new("authz.denied")
                .outcome(Outcome::Denied)
                .details(json!({ "capability": "manage_packages|install_patches" })),
        )
        .await;
        return Err(ApiError::forbidden());
    }
    let id = DeploymentId(id);
    let deployment = state.db().get_deployment(&ctx.scope, id).await?;
    ctx.require_role(&state, capability_for(deployment.kind))
        .await?;
    state
        .db()
        .cancel_deployment(&ctx.scope, id, OffsetDateTime::now_utc())
        .await?;
    // Un agent injoignable le recevra à un prochain passage du planificateur.
    for (machine_id, agent) in state.db().stoppable_targets(&ctx.scope, id).await? {
        let order = ServerMessage::CancelDeployment { deployment_id: id };
        if let Err(error) = state.hub().send(&agent, order) {
            tracing::info!(deployment_id = %id, %machine_id, %error, "arrêt d'installation non remis");
        }
    }
    let deployment = state.db().get_deployment(&ctx.scope, id).await?;
    Ok(Json(deployment.into()))
}
