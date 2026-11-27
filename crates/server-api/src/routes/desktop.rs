//! Bureau distant (lot 4 ; CDC §4.3 mécanismes 3 et 5 ; §7.1 S8, S9, S14 ; §7.6 ; annexe C.3).
//!
//! - `POST /machines/{id}/desktop-sessions` : ouvre une session de bureau, ou **rejoint** celle
//!   déjà ouverte sur la machine (un seul encodage côté agent, quel que soit le nombre de
//!   techniciens : mécanisme 5). Le mode de consentement (S9) est celui du **groupe** de la machine
//!   et part avec l'ordre d'ouverture, avec le nom du technicien affiché à l'utilisateur. Machine
//!   hors ligne : 409 `machine_offline`, rien en file d'attente.
//! - `POST /desktop-sessions/{id}/viewers` : un jeton pour un spectateur de plus.
//! - `GET /desktop-sessions/{id}/viewer` : **jambe spectateur** du relais (WebSocket), derrière la
//!   même chaîne que le reste de l'API : jeton, organisation, liste d'IP de l'organisation (S14),
//!   capacité `RemoteControl`. **La jambe spectateur appartient au plan opérateur** (lot 4
//!   critère 8).
//!
//! Audit (S8, lot 4 critère 6) : `desktop.open` (qui, machine, consentement, IP), `desktop.join`
//! (chaque spectateur), `desktop.close` (durée `duration_ms`, ouverture, fermeture, motif). Une
//! session d'une autre organisation, ou d'une autre nature, est introuvable (404).

use axum::Json;
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::http::StatusCode;
use axum::response::Response;
use rmm_protocol::ids::SessionId;
use rmm_protocol::relay::{ChannelKind, ChannelParams, ConsentMode, DesktopParams};
use rmm_server_core::MachineId;
use rmm_server_core::repo::groups::ConsentMode as GroupConsent;
use uuid::Uuid;

use super::terminal::{relay_error, require_session, serve_viewer, viewer_access};
use crate::auth::{ApiPath, Need, need};
use crate::dto::{DesktopSessionDto, ViewerAccessDto};
use crate::error::{ApiError, ErrorBody};
use crate::routes::machines::require_enabled;
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

const RESOURCE: &str = "desktop-sessions";

/// Consentement du groupe (S9) traduit pour l'agent : « demander » devient `ask`.
pub(crate) fn consent_for_agent(mode: GroupConsent) -> ConsentMode {
    match mode {
        GroupConsent::Prompt => ConsentMode::Ask,
        GroupConsent::Notify => ConsentMode::Notify,
        GroupConsent::None => ConsentMode::None,
    }
}

/// Ouvre (ou rejoint) la session de bureau distant d'une machine.
#[utoipa::path(
    post,
    path = "/machines/{id}/desktop-sessions",
    tag = "desktop",
    params(("id" = Uuid, Path, description = "Machine")),
    responses(
        (status = 201, body = DesktopSessionDto),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody, description = "machine hors ligne (`machine_offline`)"),
        (status = 503, body = ErrorBody, description = "relais saturé (`relay_busy`)")
    )
)]
pub(crate) async fn open_desktop_session(
    Need(ctx, _): Need<need::RemoteControl>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<(StatusCode, Json<DesktopSessionDto>), ApiError> {
    let machine = state.db().get_machine(&ctx.scope, MachineId(id)).await?;
    require_enabled(&machine)?;
    let group = state.db().get_group(&ctx.scope, machine.group_id).await?;
    let relay = state.relay();
    let open = relay.find_open_session(ctx.scope.org_id(), machine.id, ChannelKind::Desktop);
    let (grant, joined) = match open {
        Some(session_id) => match relay.grant_viewer(&ctx.scope, session_id) {
            Ok(grant) => (grant, true),
            // Fermée entre-temps : on en ouvre une nouvelle.
            Err(_) => (
                open_new(&state, &ctx, &machine, group.consent_mode).await?,
                false,
            ),
        },
        None => (
            open_new(&state, &ctx, &machine, group.consent_mode).await?,
            false,
        ),
    };
    let session = DesktopSessionDto {
        session_id: grant.session_id.0,
        machine_id: machine.id.0,
        consent_mode: group.consent_mode.into(),
        joined,
        viewer: viewer_access(grant, RESOURCE),
    };
    Ok((StatusCode::CREATED, Json(session)))
}

async fn open_new(
    state: &ApiState,
    ctx: &crate::auth::Ctx,
    machine: &rmm_server_core::repo::machines::Machine,
    consent: GroupConsent,
) -> Result<rmm_server_relay::ViewerGrant, ApiError> {
    let params = ChannelParams::Desktop(DesktopParams {
        consent: consent_for_agent(consent),
        operator_name: ctx.email.clone(),
    });
    state
        .relay()
        .open_session(&ctx.scope, machine.id, machine.agent_id, params)
        .await
        .map_err(relay_error)
}

/// Jeton pour un spectateur de plus sur une session de bureau ouverte.
#[utoipa::path(
    post,
    path = "/desktop-sessions/{id}/viewers",
    tag = "desktop",
    params(("id" = Uuid, Path, description = "Session")),
    responses(
        (status = 201, body = ViewerAccessDto),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn add_desktop_viewer(
    Need(ctx, _): Need<need::RemoteControl>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<(StatusCode, Json<ViewerAccessDto>), ApiError> {
    require_session(&state, &ctx.scope, SessionId(id), ChannelKind::Desktop)?;
    let grant = state
        .relay()
        .grant_viewer(&ctx.scope, SessionId(id))
        .map_err(relay_error)?;
    let access = viewer_access(grant, RESOURCE);
    Ok((StatusCode::CREATED, Json(access)))
}

/// Jambe spectateur d'une session de bureau : WebSocket (sous-protocole `rmm.relay.v1`, jeton
/// Better Auth en sous-protocole `rmm.bearer.<jeton>`), puis `RelayHello` de rôle `viewer`.
#[utoipa::path(
    get,
    path = "/desktop-sessions/{id}/viewer",
    tag = "desktop",
    params(("id" = Uuid, Path, description = "Session")),
    responses(
        (status = 101, description = "WebSocket ouvert : trames binaires du relais"),
        (status = 400, body = ErrorBody, description = "pas une ouverture de WebSocket (`websocket_required`)"),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn desktop_viewer(
    Need(ctx, _): Need<need::RemoteControl>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, ApiError> {
    let session_id = SessionId(id);
    require_session(&state, &ctx.scope, session_id, ChannelKind::Desktop)?;
    serve_viewer(&state, ctx.scope, session_id, upgrade)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_consentement_du_groupe_est_traduit_pour_l_agent() {
        assert_eq!(consent_for_agent(GroupConsent::Prompt), ConsentMode::Ask);
        assert_eq!(consent_for_agent(GroupConsent::Notify), ConsentMode::Notify);
        assert_eq!(consent_for_agent(GroupConsent::None), ConsentMode::None);
    }
}
