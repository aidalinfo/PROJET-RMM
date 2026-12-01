//! Machines : liste filtrée (P4), détail, inventaire, logiciels, désactivation, groupe, demande
//! d'aide de l'utilisateur du poste (lot 13).

use axum::Json;
use axum::http::StatusCode;
use rmm_server_core::repo::help_requests::{HelpCloseReason, HelpRequestRecord};
use rmm_server_core::repo::machines::{Machine, MachineFilter};
use rmm_server_core::{GroupId, MachineId};
use uuid::Uuid;

use crate::auth::{ApiJson, ApiPath, ApiQuery, Need, need};
use crate::dto::{
    HelpRequestDto, InventoryDto, MachineDto, MachinePageDto, MachineQuery, MoveMachineDto,
    PageQuery, SoftwarePageDto, page_request,
};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

/// Refuse (`409 machine_disabled`) un ordre vers une machine désactivée : terminal, bureau
/// distant, journaux d'événements, Windows Update. Une exécution de commande la marque `offline`
/// à la création de l'ordre (lot 2 critère 5).
pub(crate) fn require_enabled(machine: &Machine) -> Result<(), ApiError> {
    if machine.disabled_at.is_some() {
        return Err(ApiError::machine_disabled());
    }
    Ok(())
}

/// Machines de l'organisation, filtrées et paginées, triées par nom d'hôte.
#[utoipa::path(
    get,
    path = "/machines",
    tag = "machines",
    params(MachineQuery),
    responses((status = 200, body = MachinePageDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn list_machines(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiQuery(query): ApiQuery<MachineQuery>,
) -> Result<Json<MachinePageDto>, ApiError> {
    let filter = MachineFilter {
        hostname_contains: query.q.filter(|q| !q.trim().is_empty()),
        group_id: query.group_id.map(GroupId),
        status: query.status.map(Into::into),
        os_family: query.os.map(Into::into),
        agent_version: query.agent_version,
        include_disabled: query.include_disabled.unwrap_or(false),
        help_requested: query.help_requested.unwrap_or(false),
    };
    let page = state
        .db()
        .list_machines(&ctx.scope, &filter, page_request(query.limit, query.offset))
        .await?;
    let total = state.db().count_machines(&ctx.scope, &filter).await?;
    let ids: Vec<MachineId> = page.items.iter().map(|m| m.id).collect();
    let mut help = state.db().open_help_requests(&ctx.scope, &ids).await?;
    Ok(Json(MachinePageDto {
        items: page
            .items
            .into_iter()
            .map(|machine| {
                let request = help.remove(&machine.id);
                with_help(machine, request)
            })
            .collect(),
        next_offset: page.next_offset,
        total,
    }))
}

/// Détail d'une machine.
#[utoipa::path(
    get,
    path = "/machines/{id}",
    tag = "machines",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = MachineDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn get_machine(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<MachineDto>, ApiError> {
    let machine = state.db().get_machine(&ctx.scope, MachineId(id)).await?;
    let request = state
        .db()
        .open_help_requests(&ctx.scope, &[machine.id])
        .await?
        .remove(&machine.id);
    Ok(Json(with_help(machine, request)))
}

/// Fiche de la machine avec sa demande d'aide ouverte.
fn with_help(machine: Machine, request: Option<HelpRequestRecord>) -> MachineDto {
    let mut dto = MachineDto::from(machine);
    dto.help_request = request.map(HelpRequestDto::from);
    dto
}

/// Clôt la demande d'aide ouverte de l'utilisateur du poste (audité). L'ouverture d'une prise en
/// main sur la machine la clôt aussi. `404` si aucune demande n'est ouverte.
#[utoipa::path(
    post,
    path = "/machines/{id}/help-request/close",
    tag = "machines",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody))
)]
pub(crate) async fn close_help_request(
    Need(ctx, _): Need<need::RemoteControl>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    let machine = state.db().get_machine(&ctx.scope, MachineId(id)).await?;
    state
        .db()
        .close_help_request(&ctx.scope, machine.id, HelpCloseReason::Operator)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Retire la machine du parc (audité) : suppression logique. Elle disparaît des listes et des
/// cibles, sa session est coupée, son agent est refusé comme un inconnu ; son historique
/// (exécutions, déploiements, campagnes, audit) reste lisible sous son nom d'hôte.
#[utoipa::path(
    delete,
    path = "/machines/{id}",
    tag = "machines",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = ErrorBody))
)]
pub(crate) async fn delete_machine(
    Need(ctx, _): Need<need::ManageMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    // Lue d'abord (organisation de la portée) : il faut l'agent pour couper sa session.
    let machine = state.db().get_machine(&ctx.scope, MachineId(id)).await?;
    state.db().delete_machine(&ctx.scope, machine.id).await?;
    cut_off(&ctx.scope, &state, &machine, "machine retirée du parc");
    Ok(StatusCode::NO_CONTENT)
}

/// Dernier inventaire complet.
#[utoipa::path(
    get,
    path = "/machines/{id}/inventory",
    tag = "machines",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = InventoryDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn get_inventory(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<InventoryDto>, ApiError> {
    let inventory = state.db().get_inventory(&ctx.scope, MachineId(id)).await?;
    Ok(Json(inventory.into()))
}

/// Logiciels installés sur la machine.
#[utoipa::path(
    get,
    path = "/machines/{id}/software",
    tag = "machines",
    params(("id" = Uuid, Path), PageQuery),
    responses((status = 200, body = SoftwarePageDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn list_machine_software(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<SoftwarePageDto>, ApiError> {
    // Machine d'une autre organisation : 404, et non une liste vide.
    let machine = state.db().get_machine(&ctx.scope, MachineId(id)).await?;
    let page = state
        .db()
        .list_machine_software(
            &ctx.scope,
            machine.id,
            page_request(query.limit, query.offset),
        )
        .await?;
    Ok(Json(SoftwarePageDto::from_page(page)))
}

/// Désactive la machine : son agent est refusé à sa prochaine connexion (audité).
#[utoipa::path(
    post,
    path = "/machines/{id}/disable",
    tag = "machines",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = MachineDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn disable_machine(
    Need(ctx, _): Need<need::ManageMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<MachineDto>, ApiError> {
    set_disabled(&ctx.scope, &state, MachineId(id), true).await
}

/// Réactive la machine (audité).
#[utoipa::path(
    post,
    path = "/machines/{id}/enable",
    tag = "machines",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = MachineDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn enable_machine(
    Need(ctx, _): Need<need::ManageMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<MachineDto>, ApiError> {
    set_disabled(&ctx.scope, &state, MachineId(id), false).await
}

async fn set_disabled(
    scope: &rmm_server_core::OrgScope,
    state: &ApiState,
    id: MachineId,
    disabled: bool,
) -> Result<Json<MachineDto>, ApiError> {
    state.db().set_machine_disabled(scope, id, disabled).await?;
    let machine = state.db().get_machine(scope, id).await?;
    if disabled {
        cut_off(scope, state, &machine, "machine désactivée");
    }
    Ok(Json(machine.into()))
}

/// Coupe tout ce qui relie la machine au serveur : sa session de contrôle (la poignée de main
/// refuse ensuite la reconnexion) **et** ses sessions du relais (terminal, bureau, fichiers), dont
/// la jambe agent est une connexion distincte qui survivrait sinon à la coupure.
///
/// Le relais d'abord : la fin de session porte ce motif, et non la perte de la jambe agent que la
/// coupure du canal de contrôle peut entraîner.
fn cut_off(scope: &rmm_server_core::OrgScope, state: &ApiState, machine: &Machine, reason: &str) {
    state
        .relay()
        .close_machine_sessions(scope.org_id(), machine.id, reason);
    state.hub().disconnect(&machine.agent_id);
}

/// Range la machine dans un autre groupe de l'organisation (audité).
#[utoipa::path(
    put,
    path = "/machines/{id}/group",
    tag = "machines",
    params(("id" = Uuid, Path)),
    request_body = MoveMachineDto,
    responses((status = 200, body = MachineDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn move_machine(
    Need(ctx, _): Need<need::ManageMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<MoveMachineDto>,
) -> Result<Json<MachineDto>, ApiError> {
    let id = MachineId(id);
    state
        .db()
        .move_machine_to_group(&ctx.scope, id, GroupId(body.group_id))
        .await?;
    let machine = state.db().get_machine(&ctx.scope, id).await?;
    Ok(Json(machine.into()))
}
