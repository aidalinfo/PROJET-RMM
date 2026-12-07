//! Enregistrement du contenu des sessions terminal (ADR 0024).
//!
//! - `GET /terminal-recording` (tout membre : le bandeau « Session enregistrée » de la console) et
//!   `PUT /terminal-recording` (owner, admin : `ManageTerminalRecording`, audité
//!   `terminal_recording.update`) : réglage de l'organisation, activé par défaut.
//! - `GET /terminal-recordings`, `GET /terminal-recordings/{id}` : métadonnées (`ViewAudit`).
//! - `GET /terminal-recordings/{id}/events` : contenu complet (`ViewAudit`), **chaque lecture
//!   journalisée** (`terminal.recording.read`) avant d'être servie.
//!
//! Un enregistrement d'une autre organisation est introuvable (404), jamais interdit (C3).

use axum::Json;
use axum::body::{Body, Bytes};
use axum::http::HeaderValue;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use rmm_server_core::repo::terminal_recordings::{TerminalRecording, TerminalRecordingFilter};
use rmm_server_core::{AuditEvent, Database, OrgScope};
use serde_json::json;
use uuid::Uuid;

use crate::auth::{ApiJson, ApiPath, ApiQuery, Need, need};
use crate::dto::{ExecContextDto, ShellDto, page_request, parse_time};
use crate::dto_terminal_recordings::{
    TerminalRecordingDto, TerminalRecordingPageDto, TerminalRecordingQuery,
    TerminalRecordingSettingsDto,
};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

/// Type du flux d'événements : lignes JSON (en-tête, puis un événement par ligne).
const EVENTS_CONTENT_TYPE: &str = "application/x-ndjson";

/// Réglage d'enregistrement des sessions terminal de l'organisation (activé par défaut).
#[utoipa::path(
    get,
    path = "/terminal-recording",
    tag = "enregistrement des terminaux",
    responses(
        (status = 200, body = TerminalRecordingSettingsDto),
        (status = 403, body = ErrorBody)
    )
)]
pub(crate) async fn get_terminal_recording_settings(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
) -> Result<Json<TerminalRecordingSettingsDto>, ApiError> {
    let enabled = state.db().terminal_recording_enabled(&ctx.scope).await?;
    Ok(Json(TerminalRecordingSettingsDto { enabled }))
}

/// Active ou coupe l'enregistrement des sessions terminal de l'organisation (audité). S'applique
/// aux sessions ouvertes ensuite.
#[utoipa::path(
    put,
    path = "/terminal-recording",
    tag = "enregistrement des terminaux",
    request_body = TerminalRecordingSettingsDto,
    responses(
        (status = 200, body = TerminalRecordingSettingsDto),
        (status = 400, body = ErrorBody),
        (status = 403, body = ErrorBody)
    )
)]
pub(crate) async fn set_terminal_recording_settings(
    Need(ctx, _): Need<need::ManageTerminalRecording>,
    state: State,
    ApiJson(body): ApiJson<TerminalRecordingSettingsDto>,
) -> Result<Json<TerminalRecordingSettingsDto>, ApiError> {
    state
        .db()
        .set_terminal_recording_enabled(&ctx.scope, body.enabled)
        .await?;
    Ok(Json(body))
}

/// Enregistrements des sessions terminal, du plus récent au plus ancien.
#[utoipa::path(
    get,
    path = "/terminal-recordings",
    tag = "enregistrement des terminaux",
    params(TerminalRecordingQuery),
    responses(
        (status = 200, body = TerminalRecordingPageDto),
        (status = 400, body = ErrorBody),
        (status = 403, body = ErrorBody)
    )
)]
pub(crate) async fn list_terminal_recordings(
    Need(ctx, _): Need<need::ViewAudit>,
    state: State,
    ApiQuery(query): ApiQuery<TerminalRecordingQuery>,
) -> Result<Json<TerminalRecordingPageDto>, ApiError> {
    let filter = TerminalRecordingFilter {
        machine_id: query.machine_id.map(rmm_server_core::MachineId),
        opened_by: query.user_id.clone().filter(|u| !u.is_empty()),
        since: parse_time("since", query.since.as_deref())?,
        until: parse_time("until", query.until.as_deref())?,
    };
    let page = state
        .db()
        .list_terminal_recordings(&ctx.scope, &filter, page_request(query.limit, query.offset))
        .await?;
    Ok(Json(TerminalRecordingPageDto {
        items: page.items.into_iter().map(Into::into).collect(),
        next_offset: page.next_offset,
    }))
}

/// Métadonnées d'un enregistrement.
#[utoipa::path(
    get,
    path = "/terminal-recordings/{id}",
    tag = "enregistrement des terminaux",
    params(("id" = Uuid, Path, description = "Enregistrement (identifiant de la session)")),
    responses(
        (status = 200, body = TerminalRecordingDto),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn get_terminal_recording(
    Need(ctx, _): Need<need::ViewAudit>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<TerminalRecordingDto>, ApiError> {
    let recording = state.db().get_terminal_recording(&ctx.scope, id).await?;
    Ok(Json(recording.into()))
}

/// Contenu complet d'un enregistrement, en lignes JSON : une ligne d'en-tête (taille initiale,
/// unité de temps, encodage), puis les événements dans l'ordre (`[t_ms, "o"|"i"|"r"|"x"|"m", …]`,
/// format de l'ADR 0024). Chaque lecture est journalisée (`terminal.recording.read`).
#[utoipa::path(
    get,
    path = "/terminal-recordings/{id}/events",
    tag = "enregistrement des terminaux",
    params(("id" = Uuid, Path, description = "Enregistrement (identifiant de la session)")),
    responses(
        (status = 200, description = "En-tête puis événements, une ligne JSON chacun", content(
            (String = "application/x-ndjson")
        )),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn terminal_recording_events(
    Need(ctx, _): Need<need::ViewAudit>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Response, ApiError> {
    let recording = state.db().get_terminal_recording(&ctx.scope, id).await?;
    // Pas de lecture sans trace : l'audit précède le contenu.
    state
        .db()
        .record_audit(
            &ctx.scope,
            AuditEvent::new("terminal.recording.read")
                .target("terminal_recording", id)
                .details(json!({
                    "recording_id": id,
                    "session_id": id,
                    "machine_id": recording.machine_id,
                    "opened_by": recording.opened_by,
                })),
        )
        .await?;
    // Servi en flux, un lot à la fois : la relecture ne tient jamais l'enregistrement entier en
    // mémoire (#51). Le délai de requête de 60 s ne couvre que la préparation de la réponse, pas
    // l'envoi du corps ; la taille d'un enregistrement est bornée par le relais (ADR 0024).
    let header = header_line(&recording)?;
    let chunks = chunk_stream(state.db().clone(), ctx.scope.clone(), id);
    let body = futures_util::stream::iter([Ok(Bytes::from(header))]).chain(chunks);
    Ok((
        [
            (CONTENT_TYPE, HeaderValue::from_static(EVENTS_CONTENT_TYPE)),
            (CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        Body::from_stream(body),
    )
        .into_response())
}

/// Lots de l'enregistrement `id`, lus un à un dans l'ordre. Une erreur de base en cours de route
/// interrompt le corps (le client voit une réponse incomplète) et reste dans le journal du serveur.
fn chunk_stream(
    db: Database,
    scope: OrgScope,
    id: Uuid,
) -> impl futures_util::Stream<Item = std::io::Result<Bytes>> {
    futures_util::stream::try_unfold(None, move |after: Option<u32>| {
        let db = db.clone();
        let scope = scope.clone();
        async move {
            match db.next_terminal_recording_chunk(&scope, id, after).await {
                Ok(Some((seq, data))) => Ok(Some((Bytes::from(data), Some(seq)))),
                Ok(None) => Ok(None),
                Err(error) => {
                    tracing::error!(recording_id = %id, %error, "lot de l'enregistrement non lu");
                    Err(std::io::Error::other("lot de l'enregistrement non lu"))
                }
            }
        }
    })
}

/// Première ligne du flux : de quoi rejouer (taille initiale, unité de temps, encodage).
fn header_line(recording: &TerminalRecording) -> Result<Vec<u8>, ApiError> {
    let shell: ShellDto = recording.shell.into();
    let context: ExecContextDto = recording.context.into();
    let header = json!({
        "format": "rmm-terminal-recording",
        "version": 1,
        "time_unit": "ms",
        "data_encoding": "base64",
        "id": recording.id,
        "machine_id": recording.machine_id,
        "opened_by": recording.opened_by,
        "opened_at": recording.opened_at.unix_timestamp(),
        "closed_at": recording.closed_at.map(|t| t.unix_timestamp()),
        "shell": shell,
        "context": context,
        "width": recording.cols,
        "height": recording.rows,
        "truncated": recording.truncated,
    });
    let mut line = serde_json::to_vec(&header).map_err(|error| {
        tracing::error!(%error, "en-tête de l'enregistrement non encodé");
        ApiError::internal()
    })?;
    line.push(b'\n');
    Ok(line)
}
