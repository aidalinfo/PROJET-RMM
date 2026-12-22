//! Correctifs Windows en attente, par machine (lot 5 critère 4). Le relevé est demandé à l'agent
//! (`ListWindowsUpdates`) et conservé ; l'installation se déclenche par
//! `POST /windows-update-deployments`.

use std::time::Duration;

use axum::Json;
use rmm_protocol::ids::RequestId;
use rmm_protocol::messages::{AgentMessage, ServerMessage};
use rmm_server_core::hub::into_reply;
use rmm_server_core::repo::update_scans::scan_error_code;
use rmm_server_core::{DispatchError, MachineId};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::auth::{ApiPath, Need, need};
use crate::dto_lot5::PendingUpdatesDto;
use crate::error::{ApiError, ErrorBody};
use crate::routes::machines::require_enabled;
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

/// Délai accordé à l'agent pour une recherche Windows Update (elle peut prendre plusieurs minutes).
const SCAN_TIMEOUT: Duration = Duration::from_secs(300);

/// Correctifs en attente d'une machine, au dernier relevé (sans interroger l'agent).
#[utoipa::path(
    get,
    path = "/machines/{id}/windows-updates",
    tag = "windows-updates",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = PendingUpdatesDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn get_windows_updates(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<PendingUpdatesDto>, ApiError> {
    let pending = state
        .db()
        .pending_updates(&ctx.scope, MachineId(id))
        .await?;
    Ok(Json(pending.into()))
}

/// Interroge l'agent (recherche Windows Update, jusqu'à 5 minutes) et remplace le relevé des
/// correctifs en attente (audité). `409 machine_offline` si la machine n'est pas connectée.
#[utoipa::path(
    post,
    path = "/machines/{id}/windows-updates/refresh",
    tag = "windows-updates",
    params(("id" = Uuid, Path)),
    responses(
        (status = 200, body = PendingUpdatesDto),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody),
        (status = 502, body = ErrorBody),
        (status = 504, body = ErrorBody)
    )
)]
pub(crate) async fn refresh_windows_updates(
    Need(ctx, _): Need<need::InstallPatches>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<PendingUpdatesDto>, ApiError> {
    // La machine est lue dans l'organisation de la portée (C2) avant tout envoi.
    let machine = state.db().get_machine(&ctx.scope, MachineId(id)).await?;
    require_enabled(&machine)?;
    let request_id = RequestId::new_random();
    let order = ServerMessage::ListWindowsUpdates { request_id };
    // Pas de second relevé quotidien ni d'installation de correctifs pendant celui-ci (#346).
    state
        .db()
        .reserve_manual_update_scan(
            &ctx.scope,
            machine.id,
            request_id,
            OffsetDateTime::now_utc(),
        )
        .await?;
    let reply = state
        .hub()
        .request(&machine.agent_id, order, SCAN_TIMEOUT)
        .await
        .and_then(into_reply);
    match &reply {
        // Gardé pour la console, et repousse le prochain relevé quotidien.
        Err(DispatchError::Agent(error)) => {
            state
                .db()
                .fail_update_scan(
                    &ctx.scope,
                    machine.id,
                    request_id,
                    &scan_error_code(&error.message),
                    OffsetDateTime::now_utc(),
                )
                .await?;
        }
        // Recherche peut-être en cours sur l'agent : sa réponse, ou l'échéance, clôt la demande.
        Ok(_) | Err(DispatchError::Timeout | DispatchError::Disconnected) => {}
        // Rien n'est parti : la machine redevient due, sans échec.
        Err(DispatchError::Offline | DispatchError::QueueFull | DispatchError::NotARequest) => {
            state
                .db()
                .release_update_scan(&ctx.scope, machine.id, request_id)
                .await?;
        }
    }
    let reply = reply?;
    let AgentMessage::WindowsUpdates { updates, .. } = reply else {
        tracing::warn!(machine_id = %machine.id, "réponse inattendue à ListWindowsUpdates");
        return Err(ApiError::internal());
    };
    state
        .db()
        .store_pending_updates(&ctx.scope, machine.id, &updates, OffsetDateTime::now_utc())
        .await?;
    let pending = state.db().pending_updates(&ctx.scope, machine.id).await?;
    Ok(Json(pending.into()))
}
