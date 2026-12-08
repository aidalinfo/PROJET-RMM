//! Bureau distant (lot 4 ; CDC §4.3 mécanismes 3 et 5 ; §7.1 S8, S9, S14 ; §7.6 ; annexe C.3).
//!
//! - `POST /machines/{id}/desktop-sessions` : ouvre une session de bureau, ou **rejoint** celle
//!   déjà ouverte sur la machine (un seul encodage côté agent, quel que soit le nombre de
//!   techniciens : mécanisme 5). Le choix « rejoindre ou ouvrir » est **atomique** dans le relais
//!   ([`rmm_server_relay::Relay::open_or_join_session`]) : deux techniciens simultanés obtiennent
//!   la même session (un seul dialogue de consentement, un seul encodage). Le mode de consentement
//!   (S9) est celui du **groupe** de la machine et part avec l'ordre d'ouverture, avec le nom du
//!   technicien affiché à l'utilisateur. Machine hors ligne : 409 `machine_offline`, rien en file
//!   d'attente. Relais saturé, ou plafond de sessions de l'organisation atteint : 503 `relay_busy`.
//!   **Vue seule** (`?view_only=true`, ADR 0020) : même droit (`remote_control` ; la vue seule
//!   restreint la prise en main, elle n'ajoute rien) ; l'ordre part avec `view_only`, l'ouverture
//!   l'enregistre dans le détail de `desktop.open`, et le relais écarte toute entrée des
//!   spectateurs. **Téléphone Android** : le consentement est toujours demandé (`ask`), quel que
//!   soit le mode du groupe (le système l'impose à chaque session).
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
use rmm_protocol::handshake::OsFamily;
use rmm_protocol::ids::SessionId;
use rmm_protocol::relay::{ChannelKind, ChannelParams, ConsentMode, DesktopParams};
use rmm_server_core::repo::groups::ConsentMode as GroupConsent;
use rmm_server_core::repo::help_requests::HelpCloseReason;
use rmm_server_core::{MachineId, OrgScope};
use rmm_server_relay::Opened;
use uuid::Uuid;

use super::terminal::{relay_error, require_session, serve_viewer, viewer_access};
use crate::auth::{ApiPath, ApiQuery, Need, need};
use crate::dto::{ConsentModeDto, DesktopSessionDto, OpenDesktopQuery, ViewerAccessDto};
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

/// Consentement demandé pour une machine : celui du groupe, sauf sur un téléphone Android où il est
/// toujours demandé (ADR 0020 : le système impose l'accord de l'utilisateur à chaque session).
pub(crate) fn desktop_consent(os: Option<OsFamily>, group: GroupConsent) -> GroupConsent {
    match os {
        Some(OsFamily::Android) => GroupConsent::Prompt,
        Some(OsFamily::Windows | OsFamily::Linux | OsFamily::Macos) | None => group,
    }
}

/// Ouvre (ou rejoint) la session de bureau distant d'une machine.
#[utoipa::path(
    post,
    path = "/machines/{id}/desktop-sessions",
    tag = "desktop",
    params(("id" = Uuid, Path, description = "Machine"), OpenDesktopQuery),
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
    ApiQuery(query): ApiQuery<OpenDesktopQuery>,
) -> Result<(StatusCode, Json<DesktopSessionDto>), ApiError> {
    // Issue #49 : pas d'action depuis la console pendant qu'un agent IA tient un poste.
    crate::ai_desktop::refuse_while_ai_session(&state, &ctx, Some(MachineId(id))).await?;
    let machine = state.db().get_machine(&ctx.scope, MachineId(id)).await?;
    require_enabled(&machine)?;
    let group = state.db().get_group(&ctx.scope, machine.group_id).await?;
    let consent = desktop_consent(machine.os_family, group.consent_mode);
    let params = ChannelParams::Desktop(DesktopParams {
        consent: consent_for_agent(consent),
        operator_name: ctx.email.clone(),
        view_only: query.view_only.unwrap_or(false),
    });
    let opened = state
        .relay()
        .open_or_join_session(&ctx.scope, machine.id, machine.agent_id, params)
        .await
        .map_err(relay_error)?;
    let (grant, joined) = match opened {
        Opened::New(grant) => (grant, false),
        Opened::Joined(grant) => (grant, true),
    };
    take_help_request(&ctx.scope, &state, machine.id).await;
    let view_only = grant.view_only;
    let session = DesktopSessionDto {
        session_id: grant.session_id.0,
        machine_id: machine.id.0,
        consent_mode: ConsentModeDto::from(consent),
        joined,
        view_only,
        viewer: viewer_access(grant, RESOURCE),
    };
    Ok((StatusCode::CREATED, Json(session)))
}

/// Une prise en main s'ouvre : la demande d'aide ouverte de l'utilisateur du poste est prise en
/// charge (close, motif `session`, auditée). Sans demande, rien ; une erreur de la base ne fait
/// pas échouer l'ouverture de la session.
async fn take_help_request(scope: &OrgScope, state: &ApiState, machine: MachineId) {
    match state
        .db()
        .close_help_request(scope, machine, HelpCloseReason::Session)
        .await
    {
        Ok(_) | Err(rmm_server_core::Error::NotFound) => {}
        Err(error) => {
            tracing::warn!(%machine, %error, "demande d'aide non close à l'ouverture de la session");
        }
    }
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
    // Issue #49 : pas d'action depuis la console pendant qu'un agent IA tient un poste.
    crate::ai_desktop::refuse_while_ai_session(&state, &ctx, None).await?;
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
    need: Need<need::RemoteControl>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, ApiError> {
    let session_id = SessionId(id);
    require_session(&state, &need.0.scope, session_id, ChannelKind::Desktop)?;
    serve_viewer(&state, need, session_id, upgrade).await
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

    #[test]
    fn un_telephone_android_demande_toujours_le_consentement() {
        for group in [
            GroupConsent::Prompt,
            GroupConsent::Notify,
            GroupConsent::None,
        ] {
            assert_eq!(
                desktop_consent(Some(OsFamily::Android), group),
                GroupConsent::Prompt
            );
            assert_eq!(desktop_consent(Some(OsFamily::Windows), group), group);
            assert_eq!(desktop_consent(None, group), group);
        }
    }
}
