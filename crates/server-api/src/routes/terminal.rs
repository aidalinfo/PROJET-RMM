//! Terminal interactif (lot 2, mode B de l'annexe C.6 ; CDC §4.3 mécanismes 3, 5 et 6 ; §7.6).
//!
//! - `POST /machines/{id}/terminal-sessions` : ouvre une session (shell, **contexte explicite**,
//!   taille). Le relais enregistre la session, l'ordre `OpenChannel` part vers l'agent, et la réponse
//!   donne au navigateur de quoi ouvrir la jambe spectateur. Machine hors ligne : 409
//!   `machine_offline`, rien en file d'attente (lot 2 critère 5).
//! - `POST /terminal-sessions/{id}/viewers` : un jeton pour un spectateur de plus (multiplexage).
//! - `GET /terminal-sessions/{id}/viewer` : **jambe spectateur** du relais (WebSocket). Elle passe
//!   par la même chaîne que le reste de l'API (jeton, organisation, liste d'IP, capacité) : **la
//!   jambe spectateur appartient au plan opérateur** (§7.6, S14, lot 4 critère 8).
//!
//! Une session d'une autre organisation est introuvable (404), jamais interdite (C3). Une session
//! d'une autre nature (bureau distant) l'est aussi par ces routes : elle exige une autre capacité
//! (`RemoteControl`, `routes::desktop`).

use axum::Json;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::http::StatusCode;
use axum::response::Response;
use futures_util::{SinkExt, StreamExt, future};
use rmm_protocol::ids::SessionId;
use rmm_protocol::relay::{ChannelKind, ChannelParams, RELAY_PROTOCOL_VERSION, TerminalParams};
use rmm_server_core::MachineId;
use rmm_server_relay::{Incoming, Outgoing, RelayError, VIEWER_SUBPROTOCOL, ViewerGrant};
use uuid::Uuid;

use crate::auth::{ApiJson, ApiPath, Need, Requirement, need};
use crate::dto::{NewTerminalSessionDto, TerminalSessionDto, ViewerAccessDto};
use crate::error::{ApiError, ErrorBody};
use crate::routes::machines::require_enabled;
use crate::state::ApiState;
use crate::viewer_lease::ApiViewerAuthority;

type State = axum::extract::State<ApiState>;

/// Taille maximale d'un terminal, en colonnes comme en lignes.
const MAX_TERMINAL_DIMENSION: u16 = 1000;

/// Accès d'un spectateur ; `resource` est le segment de la ressource dans le chemin
/// (`terminal-sessions`, `desktop-sessions`).
pub(crate) fn viewer_access(grant: ViewerGrant, resource: &str) -> ViewerAccessDto {
    // L'enregistrement ne concerne que le terminal (ADR 0024).
    let recorded = (resource == "terminal-sessions").then_some(grant.recorded);
    ViewerAccessDto {
        session_id: grant.session_id.0,
        token: grant.token.expose().to_owned(),
        expires_in_secs: grant.expires_in.as_secs(),
        path: format!("/api/v1/{resource}/{}/viewer", grant.session_id.0),
        subprotocol: VIEWER_SUBPROTOCOL.to_owned(),
        relay_protocol_version: RELAY_PROTOCOL_VERSION,
        recorded,
    }
}

/// Vérifie que la session existe dans l'organisation **et** qu'elle est de nature `kind` ; sinon
/// 404 (une capacité ne donne accès qu'aux sessions de sa nature).
pub(crate) fn require_session(
    state: &ApiState,
    scope: &rmm_server_core::OrgScope,
    session_id: SessionId,
    kind: ChannelKind,
) -> Result<(), ApiError> {
    match state.relay().status(scope.org_id(), session_id) {
        Some(status) if status.kind == kind => Ok(()),
        _ => Err(ApiError::not_found()),
    }
}

pub(crate) fn relay_error(error: RelayError) -> ApiError {
    match error {
        RelayError::NotFound => ApiError::not_found(),
        RelayError::Offline => ApiError::from(rmm_server_core::DispatchError::Offline),
        RelayError::Dispatch(error) => ApiError::from(error),
        RelayError::Busy => ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "relay_busy",
            "trop de sessions ouvertes : réessayez plus tard",
        ),
        RelayError::OrgBusy => ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "relay_busy",
            "trop de sessions ouvertes pour cette organisation : fermez-en une ou réessayez plus \
             tard",
        ),
        RelayError::AlreadyOpen => ApiError::new(
            StatusCode::CONFLICT,
            "desktop_in_use",
            "une session de bureau est déjà ouverte sur cette machine et l'agent IA ne la rejoint \
             pas : attendez sa fin, puis proposez une nouvelle session",
        ),
        RelayError::Random(_) | RelayError::Audit(_) => {
            tracing::error!(%error, "ouverture de session impossible");
            ApiError::internal()
        }
    }
}

/// Ouvre un terminal interactif sur une machine (audité : `terminal.open`, puis `terminal.join` et
/// `terminal.close` avec la durée).
#[utoipa::path(
    post,
    path = "/machines/{id}/terminal-sessions",
    tag = "terminal",
    params(("id" = Uuid, Path, description = "Machine")),
    request_body = NewTerminalSessionDto,
    responses(
        (status = 201, body = TerminalSessionDto),
        (status = 400, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody, description = "machine hors ligne (`machine_offline`)"),
        (status = 503, body = ErrorBody, description = "relais saturé (`relay_busy`)")
    )
)]
pub(crate) async fn open_terminal_session(
    Need(ctx, _): Need<need::OpenTerminal>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<NewTerminalSessionDto>,
) -> Result<(StatusCode, Json<TerminalSessionDto>), ApiError> {
    // Issue #49 : pas d'action depuis la console pendant qu'un agent IA tient un poste.
    crate::ai_desktop::refuse_while_ai_session(&state, &ctx, None).await?;
    let machine = state.db().get_machine(&ctx.scope, MachineId(id)).await?;
    require_enabled(&machine)?;
    for (name, value) in [("cols", body.cols), ("rows", body.rows)] {
        if !(1..=MAX_TERMINAL_DIMENSION).contains(&value) {
            return Err(ApiError::invalid(format!(
                "{name} : de 1 à {MAX_TERMINAL_DIMENSION}"
            )));
        }
    }
    let params = ChannelParams::Terminal(TerminalParams {
        shell: body.shell.into(),
        context: body.context.into(),
        cols: body.cols,
        rows: body.rows,
        operator_name: ctx.email.clone(),
    });
    let grant = state
        .relay()
        .open_session(&ctx.scope, machine.id, machine.agent_id, params)
        .await
        .map_err(relay_error)?;
    let recorded = grant.recorded;
    let session = TerminalSessionDto {
        recorded,
        session_id: grant.session_id.0,
        machine_id: machine.id.0,
        shell: body.shell,
        context: body.context,
        viewer: viewer_access(grant, "terminal-sessions"),
    };
    Ok((StatusCode::CREATED, Json(session)))
}

/// Jeton pour un spectateur de plus sur une session ouverte (plusieurs techniciens, un seul flux
/// côté agent).
#[utoipa::path(
    post,
    path = "/terminal-sessions/{id}/viewers",
    tag = "terminal",
    params(("id" = Uuid, Path, description = "Session")),
    responses(
        (status = 201, body = ViewerAccessDto),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn add_terminal_viewer(
    Need(ctx, _): Need<need::OpenTerminal>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<(StatusCode, Json<ViewerAccessDto>), ApiError> {
    // Issue #49 : pas d'action depuis la console pendant qu'un agent IA tient un poste.
    crate::ai_desktop::refuse_while_ai_session(&state, &ctx, None).await?;
    require_session(&state, &ctx.scope, SessionId(id), ChannelKind::Terminal)?;
    let grant = state
        .relay()
        .grant_viewer(&ctx.scope, SessionId(id))
        .map_err(relay_error)?;
    let access = viewer_access(grant, "terminal-sessions");
    Ok((StatusCode::CREATED, Json(access)))
}

/// Jambe spectateur du relais : WebSocket (sous-protocole `rmm.relay.v1`). Le navigateur offre aussi
/// le sous-protocole `rmm.bearer.<jeton>` (pas d'en-tête `Authorization` possible), puis envoie un
/// `RelayHello` de rôle `viewer` avec le jeton de `ViewerAccess`.
#[utoipa::path(
    get,
    path = "/terminal-sessions/{id}/viewer",
    tag = "terminal",
    params(("id" = Uuid, Path, description = "Session")),
    responses(
        (status = 101, description = "WebSocket ouvert : trames binaires du relais"),
        (status = 400, body = ErrorBody, description = "pas une ouverture de WebSocket (`websocket_required`)"),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn terminal_viewer(
    need: Need<need::OpenTerminal>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, ApiError> {
    let session_id = SessionId(id);
    require_session(&state, &need.0.scope, session_id, ChannelKind::Terminal)?;
    serve_viewer(&state, need, session_id, upgrade).await
}

/// Ouvre la jambe spectateur d'une session déjà vérifiée (organisation, nature, capacité `R`).
///
/// La jambe porte une autorisation qui expire avec le jeton présenté ; le navigateur la renouvelle
/// sur la jambe, et chaque jeton neuf repasse la chaîne de l'API avec la capacité `R`
/// ([`crate::viewer_lease`], #99).
pub(crate) async fn serve_viewer<R: Requirement>(
    state: &ApiState,
    Need(ctx, _): Need<R>,
    session_id: SessionId,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, ApiError> {
    let status = state
        .relay()
        .status(ctx.scope.org_id(), session_id)
        .ok_or_else(ApiError::not_found)?;
    // Inscrite avant le contrôle : une session d'agent IA qui s'ouvre entre les deux la coupe.
    let lease = ApiViewerAuthority::lease(state, &ctx, R::CAPABILITY, status.kind, status.machine);
    crate::ai_desktop::refuse_leg_while_ai_session(
        state,
        &ctx,
        session_id,
        status.kind,
        status.machine,
    )
    .await?;
    let scope = ctx.scope;
    let relay = state.relay().clone();
    let upgrade = upgrade.map_err(|_| {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "websocket_required",
            "ouverture de WebSocket attendue",
        )
    })?;
    Ok(upgrade
        .protocols([VIEWER_SUBPROTOCOL])
        .max_message_size(rmm_protocol::MAX_WEBSOCKET_MESSAGE_BYTES)
        .max_frame_size(rmm_protocol::MAX_WEBSOCKET_MESSAGE_BYTES)
        .on_upgrade(move |socket| async move {
            relay
                .serve_authorized_viewer_leg(scope, session_id, Box::pin(adapt(socket)), lease)
                .await;
        }))
}

/// Adapte le WebSocket d'axum aux messages du relais.
fn adapt(
    socket: WebSocket,
) -> impl futures_util::Stream<Item = Result<Incoming, axum::Error>>
+ futures_util::Sink<Outgoing, Error = axum::Error>
+ Send {
    socket
        .map(|message| {
            message.map(|message| match message {
                Message::Text(text) => Incoming::Text(text.as_str().to_owned()),
                Message::Binary(bytes) => Incoming::Binary(bytes),
                Message::Close(_) => Incoming::Close,
                Message::Ping(_) | Message::Pong(_) => Incoming::Other,
            })
        })
        .with(|message: Outgoing| {
            future::ready(Ok::<Message, axum::Error>(match message {
                Outgoing::Binary(bytes) => Message::Binary(bytes),
                Outgoing::Close { code, reason } => Message::Close(Some(CloseFrame {
                    code,
                    reason: reason.into(),
                })),
            }))
        })
}
