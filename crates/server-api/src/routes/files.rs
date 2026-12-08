//! Transfert de fichiers (lot 6 ; CDC §4.3 mécanisme 3, §7.1 S7, S8, S14 ;
//! `docs/adr/0008-transfert-de-fichiers.md`). Capacité exigée : `TransferFiles`.
//!
//! - `GET /machines/{id}/files?path=` : liste d'un répertoire du poste (sans chemin : les racines),
//!   demandée à l'agent sur son canal de contrôle ;
//! - `POST /machines/{id}/files/directories` : crée un répertoire (audité `file.mkdir`) ;
//! - `POST /machines/{id}/files/delete` : supprime un fichier ou un répertoire vide (audité
//!   `file.delete`) ;
//! - `POST /machines/{id}/file-transfers` : ouvre un transfert (envoi vers le poste ou récupération
//!   depuis le poste) ; le relais envoie `StartFileTransfer` à l'agent et rend le jeton de l'unique
//!   spectateur ; la fin est auditée `file.upload` ou `file.download` (chemin, taille, empreinte,
//!   statut, durée) ;
//! - `GET /file-transfers/{id}/viewer` : **jambe spectateur** du transfert (WebSocket), derrière la
//!   même chaîne que le reste de l'API (jeton, organisation, liste d'IP, capacité).
//!
//! Les chemins sont vérifiés ici avec les règles lexicales du protocole, selon le système de la
//! machine, avant tout envoi ; l'agent les revérifie et y ajoute ce qui demande le disque. Une
//! machine ou une session d'une autre organisation est introuvable (404), jamais interdite (C3).
//! L'opération porte toujours le contexte `system` (seul pris en charge, ADR 0008).

use axum::Json;
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::http::StatusCode;
use axum::response::Response;
use rmm_protocol::command::ExecContext;
use rmm_protocol::files::path::PathFlavor;
use rmm_protocol::files::{FileDigest, FilesRequest, FilesResponse, TransferDirection};
use rmm_protocol::handshake::OsFamily;
use rmm_protocol::ids::{RequestId, SessionId, TransferId};
use rmm_protocol::messages::{AgentMessage, ServerMessage};
use rmm_protocol::relay::ChannelKind;
use rmm_server_core::hub::into_reply;
use rmm_server_core::repo::machines::Machine;
use rmm_server_core::{AuditEvent, MachineId, Outcome};
use rmm_server_relay::TransferSpec;
use serde_json::json;
use uuid::Uuid;

use super::terminal::{relay_error, require_session, serve_viewer, viewer_access};
use crate::auth::{ApiJson, ApiPath, ApiQuery, Ctx, Need, need};
use crate::dto_files::{
    FilePathDto, FileTransferSessionDto, FilesResultDto, ListFilesQuery, NewFileTransferDto,
};
use crate::error::{ApiError, ErrorBody};
use crate::routes::machines::require_enabled;
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

const RESOURCE: &str = "file-transfers";

/// Syntaxe des chemins de la machine (Windows ou Unix).
fn flavor(machine: &Machine) -> PathFlavor {
    match machine.os_family {
        Some(OsFamily::Windows) => PathFlavor::Windows,
        // Linux, macOS ; Android aussi (chemins Unix), bien que son agent n'annonce pas la
        // capacité `files` et refuse ce canal (ADR 0020).
        _ => PathFlavor::Unix,
    }
}

fn check_path(machine: &Machine, path: &str) -> Result<(), ApiError> {
    flavor(machine)
        .check_absolute(path)
        .map_err(|error| ApiError::new(StatusCode::BAD_REQUEST, "invalid_path", error.to_string()))
}

/// Demande une opération courte à l'agent et rend sa réponse.
async fn ask(
    state: &ApiState,
    machine: &Machine,
    request: FilesRequest,
) -> Result<FilesResponse, ApiError> {
    let order = ServerMessage::FilesRequest {
        request_id: RequestId::new_random(),
        context: ExecContext::System,
        request,
    };
    let timeout = state.config().agent_request_timeout;
    let reply = into_reply(
        state
            .hub()
            .request(&machine.agent_id, order, timeout)
            .await?,
    )?;
    match reply {
        AgentMessage::FilesResponse { response, .. } => Ok(response),
        _ => Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "agent_unexpected_reply",
            "réponse inattendue de l'agent",
        )),
    }
}

/// Lit la machine dans l'organisation et vérifie qu'elle est active.
async fn machine_of(state: &ApiState, ctx: &Ctx, id: Uuid) -> Result<Machine, ApiError> {
    let machine = state.db().get_machine(&ctx.scope, MachineId(id)).await?;
    require_enabled(&machine)?;
    Ok(machine)
}

/// Contenu d'un répertoire du poste (sans chemin : les racines).
#[utoipa::path(
    get,
    path = "/machines/{id}/files",
    tag = "files",
    params(("id" = Uuid, Path, description = "Machine"), ListFilesQuery),
    responses(
        (status = 200, body = FilesResultDto, description = "liste, ou refus de l'agent (`failed`)"),
        (status = 400, body = ErrorBody, description = "chemin refusé (`invalid_path`)"),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody, description = "machine hors ligne (`machine_offline`)"),
        (status = 504, body = ErrorBody, description = "pas de réponse de l'agent (`agent_timeout`)")
    )
)]
pub(crate) async fn list_files(
    Need(ctx, _): Need<need::TransferFiles>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<ListFilesQuery>,
) -> Result<Json<FilesResultDto>, ApiError> {
    let machine = machine_of(&state, &ctx, id).await?;
    if let Some(path) = &query.path {
        check_path(&machine, path)?;
    }
    let path = query.path.clone();
    // Le parcours d'un poste en contexte SYSTEM est tracé (#29), qu'il aboutisse ou non.
    let request = FilesRequest::List { path: query.path };
    let result = ask_audited(&state, &ctx, &machine, "file.list", path, request).await?;
    Ok(Json(result.into()))
}

/// Envoie l'ordre à l'agent, attend sa réponse et écrit l'entrée d'audit de l'opération et de son
/// issue, **dans une tâche détachée** (#7). Si le client ferme la connexion pendant l'attente, hyper
/// abandonne le gestionnaire HTTP, pas cette tâche : l'ordre parti a toujours son entrée d'audit.
/// L'échec de l'audit fait échouer la requête (pas d'action sans trace ; l'action est faite).
async fn ask_audited(
    state: &ApiState,
    ctx: &Ctx,
    machine: &Machine,
    action: &'static str,
    path: Option<String>,
    request: FilesRequest,
) -> Result<FilesResponse, ApiError> {
    let state = state.clone();
    let scope = ctx.scope.clone();
    let machine = machine.clone();
    let exchange = tokio::spawn(async move {
        // Audité aussi quand l'échange échoue : l'ordre a pu partir et être exécuté sans que la
        // réponse revienne (délai dépassé, connexion perdue).
        let result = ask(&state, &machine, request).await;
        let mut event = files_event(action, &machine, path.as_deref(), &result);
        if action == "file.list" {
            let entries = match &result {
                Ok(FilesResponse::Listing(listing)) => Some(listing.entries.len()),
                _ => None,
            };
            event.details["entries"] = json!(entries);
        }
        state.db().record_audit(&scope, event).await?;
        result
    });
    exchange.await.map_err(|error| {
        tracing::error!(%error, action, "échange de fichiers interrompu");
        ApiError::internal()
    })?
}

/// Entrée d'audit d'une opération de fichiers et de son issue : refus de l'agent (`error`), ou
/// échec de l'échange (`reason` : `agent_timeout`, `machine_offline`…) dont l'effet sur le poste
/// est alors inconnu.
fn files_event(
    action: &'static str,
    machine: &Machine,
    path: Option<&str>,
    result: &Result<FilesResponse, ApiError>,
) -> AuditEvent {
    let (outcome, error, reason) = match result {
        Ok(FilesResponse::Failed(error)) => (Outcome::Failure, Some(error.message.clone()), None),
        Ok(_) => (Outcome::Success, None, None),
        Err(error) => (Outcome::Failure, None, Some(error.code())),
    };
    AuditEvent::new(action)
        .target("machine", machine.id)
        .outcome(outcome)
        .details(json!({
            "machine_id": machine.id,
            "path": path,
            "context": "system",
            "error": error,
            "reason": reason,
        }))
}

/// Opération qui modifie le poste : envoyée à l'agent, auditée avec son issue.
async fn modify(
    state: &ApiState,
    ctx: &Ctx,
    machine: &Machine,
    action: &'static str,
    path: String,
    request: FilesRequest,
) -> Result<FilesResultDto, ApiError> {
    check_path(machine, &path)?;
    let result = ask_audited(state, ctx, machine, action, Some(path), request).await?;
    Ok(result.into())
}

/// Crée un répertoire sur le poste (son parent doit exister).
#[utoipa::path(
    post,
    path = "/machines/{id}/files/directories",
    tag = "files",
    params(("id" = Uuid, Path, description = "Machine")),
    request_body = FilePathDto,
    responses(
        (status = 200, body = FilesResultDto, description = "créé, ou refus de l'agent (`failed`)"),
        (status = 400, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody, description = "machine hors ligne (`machine_offline`)")
    )
)]
pub(crate) async fn create_directory(
    Need(ctx, _): Need<need::TransferFiles>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<FilePathDto>,
) -> Result<Json<FilesResultDto>, ApiError> {
    // Issue #49 : pas d'action depuis la console pendant qu'un agent IA tient un poste.
    crate::ai_desktop::refuse_while_ai_session(&state, &ctx, None).await?;
    let machine = machine_of(&state, &ctx, id).await?;
    let request = FilesRequest::CreateDirectory {
        path: body.path.clone(),
    };
    let result = modify(&state, &ctx, &machine, "file.mkdir", body.path, request).await?;
    Ok(Json(result))
}

/// Supprime un fichier ou un répertoire **vide** du poste (jamais récursivement, jamais un lien).
#[utoipa::path(
    post,
    path = "/machines/{id}/files/delete",
    tag = "files",
    params(("id" = Uuid, Path, description = "Machine")),
    request_body = FilePathDto,
    responses(
        (status = 200, body = FilesResultDto, description = "supprimé, ou refus de l'agent (`failed`)"),
        (status = 400, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody, description = "machine hors ligne (`machine_offline`)")
    )
)]
pub(crate) async fn delete_file(
    Need(ctx, _): Need<need::TransferFiles>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<FilePathDto>,
) -> Result<Json<FilesResultDto>, ApiError> {
    // Issue #49 : pas d'action depuis la console pendant qu'un agent IA tient un poste.
    crate::ai_desktop::refuse_while_ai_session(&state, &ctx, None).await?;
    let machine = machine_of(&state, &ctx, id).await?;
    let request = FilesRequest::Delete {
        path: body.path.clone(),
    };
    let result = modify(&state, &ctx, &machine, "file.delete", body.path, request).await?;
    Ok(Json(result))
}

fn parse_sha256(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (index, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(index * 2..index * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

/// Ouvre un transfert de fichier (envoi vers le poste ou récupération depuis le poste), ou en
/// reprend un sous le même `transfer_id`.
#[utoipa::path(
    post,
    path = "/machines/{id}/file-transfers",
    tag = "files",
    params(("id" = Uuid, Path, description = "Machine")),
    request_body = NewFileTransferDto,
    responses(
        (status = 201, body = FileTransferSessionDto),
        (status = 400, body = ErrorBody, description = "chemin, taille ou empreinte invalides"),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody, description = "machine hors ligne (`machine_offline`)"),
        (status = 413, body = ErrorBody, description = "fichier au-delà du plafond (`too_large`)"),
        (status = 503, body = ErrorBody, description = "relais saturé (`relay_busy`)")
    )
)]
pub(crate) async fn open_file_transfer(
    Need(ctx, _): Need<need::TransferFiles>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<NewFileTransferDto>,
) -> Result<(StatusCode, Json<FileTransferSessionDto>), ApiError> {
    // Issue #49 : pas d'action depuis la console pendant qu'un agent IA tient un poste.
    crate::ai_desktop::refuse_while_ai_session(&state, &ctx, None).await?;
    let machine = machine_of(&state, &ctx, id).await?;
    check_path(&machine, &body.path)?;
    let max_bytes = state.config().max_file_transfer_bytes;
    let too_large = || {
        ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            format!("fichier au-delà du plafond de {max_bytes} octets"),
        )
    };
    let direction: TransferDirection = body.direction.into();
    let expected = match direction {
        TransferDirection::ToAgent => {
            let size = body
                .size
                .ok_or_else(|| ApiError::invalid("size : obligatoire pour un envoi"))?;
            if size > max_bytes {
                return Err(too_large());
            }
            let sha256 = body
                .sha256
                .as_deref()
                .and_then(parse_sha256)
                .ok_or_else(|| ApiError::invalid("sha256 : 64 caractères hexadécimaux"))?;
            if body.resume_from > size {
                return Err(ApiError::invalid("resume_from : au plus la taille"));
            }
            Some(FileDigest { size, sha256 })
        }
        TransferDirection::FromAgent => None,
    };
    let spec = TransferSpec {
        transfer_id: body
            .transfer_id
            .map_or_else(TransferId::new_random, TransferId),
        direction,
        remote_path: body.path.clone(),
        expected,
        resume_from: body.resume_from,
        overwrite: body.overwrite,
        operator_name: ctx.email.clone(),
    };
    let transfer_id = spec.transfer_id;
    let grant = state
        .relay()
        .open_transfer(&ctx.scope, machine.id, machine.agent_id, spec)
        .await
        .map_err(relay_error)?;
    let session = FileTransferSessionDto {
        transfer_id: transfer_id.0,
        session_id: grant.session_id.0,
        machine_id: machine.id.0,
        direction: body.direction,
        path: body.path,
        max_bytes,
        viewer: viewer_access(grant, RESOURCE),
    };
    Ok((StatusCode::CREATED, Json(session)))
}

/// Jambe spectateur d'un transfert : WebSocket (sous-protocole `rmm.relay.v1`, jeton Better Auth
/// en sous-protocole `rmm.bearer.<jeton>`), puis `RelayHello` de rôle `viewer`.
#[utoipa::path(
    get,
    path = "/file-transfers/{id}/viewer",
    tag = "files",
    params(("id" = Uuid, Path, description = "Session du transfert")),
    responses(
        (status = 101, description = "WebSocket ouvert : trames binaires du relais"),
        (status = 400, body = ErrorBody, description = "pas une ouverture de WebSocket (`websocket_required`)"),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn file_transfer_viewer(
    need: Need<need::TransferFiles>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, ApiError> {
    let session_id = SessionId(id);
    require_session(&state, &need.0.scope, session_id, ChannelKind::Files)?;
    serve_viewer(&state, need, session_id, upgrade).await
}

#[cfg(test)]
mod tests {
    use crate::dto_files::TransferDirectionDto;

    use super::*;

    #[test]
    fn une_empreinte_se_lit_en_hexadecimal() {
        let hex = "ab".repeat(32);
        assert_eq!(parse_sha256(&hex), Some([0xab; 32]));
        assert_eq!(parse_sha256(&"AB".repeat(32)), Some([0xab; 32]));
        assert_eq!(parse_sha256("ab"), None);
        assert_eq!(parse_sha256(&"zz".repeat(32)), None);
        assert_eq!(parse_sha256(&"é".repeat(32)), None);
    }

    #[test]
    fn les_directions_se_traduisent() {
        assert_eq!(
            TransferDirection::from(TransferDirectionDto::ToAgent),
            TransferDirection::ToAgent
        );
        assert_eq!(
            TransferDirection::from(TransferDirectionDto::FromAgent),
            TransferDirection::FromAgent
        );
    }
}
