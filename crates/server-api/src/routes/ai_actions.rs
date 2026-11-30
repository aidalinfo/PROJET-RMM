//! Demandes d'action des agents IA (MCP v2, ADR 0022) : lecture, validation et refus **dans la
//! console**.
//!
//! Deux canaux, deux pouvoirs : un agent IA ne fait que **proposer** (outil MCP
//! `execution_propose`) ; ces routes, seules à pouvoir faire exécuter une demande, n'acceptent que
//! le jeton de session de la console (audience `rmm-server` : un jeton MCP est refusé en 401 par la
//! chaîne d'authentification), soumis à la liste d'IP de l'organisation.
//!
//! Validation (spec §4.7), dans l'ordre :
//! 1. connexion de moins de 15 minutes (revendication `auth_time`), sinon 403 `reauth_required`,
//!    la demande reste en attente ;
//! 2. réservation atomique `pending` → `approving` par la personne pour qui l'agent agit (une autre
//!    personne : 403, la demande reste en attente ; déjà décidée ou expirée : 409) ;
//! 3. réglages relus (lecture **et** actions), machines revérifiées (toutes encore dans
//!    l'organisation), sinon la demande passe `refused` (`ai_actions_disabled`,
//!    `machines_changed`) et rien n'est exécuté ;
//! 4. exécution créée **et envoyée** par le chemin de `POST /executions`, avec le texte figé, la
//!    personne pour auteur et la demande pour origine ; la demande passe `approved`.

use axum::Json;
use rmm_server_core::OrgScope;
use rmm_server_core::repo::ai_actions::{
    AiActionFilter, AiActionKind, AiActionOutcome, AiActionRequest,
};
use rmm_server_core::repo::commands::{MAX_STORED_OUTPUT_BYTES, NewCommandJob};
use time::OffsetDateTime;
use uuid::Uuid;

use super::executions::launch_execution;
use crate::auth::{ApiJson, ApiPath, ApiQuery, Ctx, Need, need};
use crate::dto::page_request;
use crate::dto_ai_actions::{
    AiActionDto, AiActionListQuery, AiActionPageDto, RefuseAiActionDto, scope_user,
};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

/// Âge maximal de la connexion pour valider une demande : un onglet resté ouvert ne suffit pas.
pub const MAX_AUTH_AGE_SECS: i64 = 15 * 60;
/// Tolérance d'horloge sur `auth_time` (connexion annoncée dans le futur).
const AUTH_TIME_LEEWAY_SECS: i64 = 60;

/// Demande telle que la console l'affiche : machines dans leur état actuel.
pub(crate) async fn ai_action_dto(
    state: &ApiState,
    scope: &OrgScope,
    request: AiActionRequest,
) -> Result<AiActionDto, ApiError> {
    let machines = state
        .db()
        .ai_action_machines(scope, &request.machine_ids)
        .await?;
    Ok(AiActionDto::new(request, &machines, scope))
}

/// La connexion de la session est-elle assez récente pour valider ?
fn fresh_login(auth_time: Option<i64>, now: i64) -> bool {
    auth_time.is_some_and(|at| at <= now + AUTH_TIME_LEEWAY_SECS && now - at <= MAX_AUTH_AGE_SECS)
}

fn require_fresh_login(ctx: &Ctx) -> Result<(), ApiError> {
    if fresh_login(ctx.auth_time, OffsetDateTime::now_utc().unix_timestamp()) {
        return Ok(());
    }
    Err(ApiError::new(
        axum::http::StatusCode::FORBIDDEN,
        "reauth_required",
        "connexion de plus de 15 minutes : reconnectez-vous pour valider une action d'agent IA",
    ))
}

/// Demandes de l'organisation, des plus récentes aux plus anciennes ; `mine=true` : celles de
/// l'appelant seulement.
#[utoipa::path(
    get,
    path = "/ai-actions",
    tag = "actions des agents IA",
    params(AiActionListQuery),
    responses((status = 200, body = AiActionPageDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn list_ai_actions(
    Need(ctx, _): Need<need::RunCommands>,
    state: State,
    ApiQuery(query): ApiQuery<AiActionListQuery>,
) -> Result<Json<AiActionPageDto>, ApiError> {
    let filter = AiActionFilter {
        requested_by: query
            .mine
            .unwrap_or(false)
            .then(|| scope_user(&ctx.scope).unwrap_or_default().to_owned()),
        status: query.status.map(Into::into),
    };
    let page = state
        .db()
        .list_ai_action_requests(&ctx.scope, &filter, page_request(query.limit, query.offset))
        .await?;
    let mut items = Vec::with_capacity(page.items.len());
    for request in page.items {
        items.push(ai_action_dto(&state, &ctx.scope, request).await?);
    }
    Ok(Json(AiActionPageDto {
        items,
        next_offset: page.next_offset,
    }))
}

/// Une demande : tout ce qui sera exécuté si elle est validée.
#[utoipa::path(
    get,
    path = "/ai-actions/{id}",
    tag = "actions des agents IA",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = AiActionDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn get_ai_action(
    Need(ctx, _): Need<need::RunCommands>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<AiActionDto>, ApiError> {
    let request = state.db().get_ai_action_request(&ctx.scope, id).await?;
    Ok(Json(ai_action_dto(&state, &ctx.scope, request).await?))
}

/// Raison pour laquelle une demande réservée ne peut pas s'exécuter.
struct Refusal {
    code: &'static str,
    message: String,
}

impl Refusal {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// Étapes 3 et 4 de la validation, sur une demande réservée : réglages relus, machines
/// revérifiées, exécution créée et envoyée.
async fn execute_reserved(
    state: &ApiState,
    scope: &OrgScope,
    request: &AiActionRequest,
) -> Result<Uuid, Refusal> {
    let internal = |error: ApiError| Refusal::new("execution_failed", error.message().to_owned());
    let settings = state
        .db()
        .ai_access_settings(scope)
        .await
        .map_err(|error| internal(error.into()))?;
    if !settings.enabled || !settings.actions_enabled {
        return Err(Refusal::new(
            "ai_actions_disabled",
            "les actions des agents IA sont désactivées pour cette organisation",
        ));
    }
    let (AiActionKind::Execution, Some(shell), Some(context), Some(timeout), Some(script)) = (
        request.kind,
        request.shell,
        request.context,
        request.timeout_secs,
        request.script_body.clone(),
    ) else {
        return Err(Refusal::new(
            "unsupported",
            "ce type de demande ne peut pas être validé par ce serveur",
        ));
    };
    let current = state
        .db()
        .ai_action_machines(scope, &request.machine_ids)
        .await
        .map_err(|error| internal(error.into()))?;
    if current.len() != request.machine_ids.len() {
        return Err(Refusal::new(
            "machines_changed",
            "une machine de la demande a été retirée du parc ou a quitté l'organisation : rien \
             n'a été exécuté",
        ));
    }
    // Le texte exécuté est toujours le texte figé ; la provenance n'est gardée que si le script
    // existe encore dans la bibliothèque (l'exécution l'exige).
    let script_id = match request.script_id {
        Some(id) => match state.db().get_script(scope, id).await {
            Ok(stored) => Some(stored.id),
            Err(rmm_server_core::Error::NotFound) => None,
            Err(error) => return Err(internal(error.into())),
        },
        None => None,
    };
    let job = NewCommandJob {
        shell,
        context,
        script,
        script_id,
        timeout_secs: timeout,
        max_output_bytes: MAX_STORED_OUTPUT_BYTES,
        machines: request.machine_ids.clone(),
    };
    match launch_execution(state, scope, job, Some(request.id)).await {
        Ok(created) => Ok(created.execution.id),
        Err(error) if error.code() == "not_found" => Err(Refusal::new(
            "machines_changed",
            "une machine de la demande a changé entre-temps : rien n'a été exécuté",
        )),
        Err(error) => Err(internal(error)),
    }
}

/// Valide une demande et l'exécute (personne pour qui l'agent agit, connexion de moins de
/// 15 minutes). Ce qui est exécuté est exactement ce qui est affiché : texte figé, machines de la
/// demande.
#[utoipa::path(
    post,
    path = "/ai-actions/{id}/approve",
    tag = "actions des agents IA",
    params(("id" = Uuid, Path)),
    responses(
        (status = 200, body = AiActionDto),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn approve_ai_action(
    Need(ctx, _): Need<need::RunCommands>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<AiActionDto>, ApiError> {
    require_fresh_login(&ctx)?;
    let reserved = state.db().reserve_ai_action_request(&ctx.scope, id).await?;
    // Réservée : elle ne revient jamais en attente, elle finit approuvée ou refusée.
    let outcome = match execute_reserved(&state, &ctx.scope, &reserved).await {
        Ok(execution_id) => AiActionOutcome::Approved { execution_id },
        Err(refusal) => {
            state
                .db()
                .finish_ai_action_request(
                    &ctx.scope,
                    id,
                    AiActionOutcome::Refused {
                        code: refusal.code,
                        note: refusal.message.clone(),
                    },
                )
                .await?;
            return Err(ApiError::new(
                axum::http::StatusCode::CONFLICT,
                refusal.code,
                refusal.message,
            ));
        }
    };
    let finished = state
        .db()
        .finish_ai_action_request(&ctx.scope, id, outcome)
        .await?;
    Ok(Json(ai_action_dto(&state, &ctx.scope, finished).await?))
}

/// Refuse une demande (personne pour qui l'agent agit), avec un motif facultatif rendu à l'agent.
#[utoipa::path(
    post,
    path = "/ai-actions/{id}/refuse",
    tag = "actions des agents IA",
    params(("id" = Uuid, Path)),
    request_body = RefuseAiActionDto,
    responses(
        (status = 200, body = AiActionDto),
        (status = 400, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub(crate) async fn refuse_ai_action(
    Need(ctx, _): Need<need::RunCommands>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<RefuseAiActionDto>,
) -> Result<Json<AiActionDto>, ApiError> {
    let refused = state
        .db()
        .refuse_ai_action_request(&ctx.scope, id, body.note.as_deref())
        .await?;
    Ok(Json(ai_action_dto(&state, &ctx.scope, refused).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_connexion_doit_dater_de_moins_de_15_minutes() {
        let now = 1_800_000_000;
        assert!(fresh_login(Some(now), now));
        assert!(fresh_login(Some(now - MAX_AUTH_AGE_SECS), now));
        assert!(!fresh_login(Some(now - MAX_AUTH_AGE_SECS - 1), now));
        assert!(!fresh_login(None, now));
        // Connexion annoncée dans le futur au-delà de la tolérance : refusée.
        assert!(fresh_login(Some(now + 30), now));
        assert!(!fresh_login(Some(now + 3_600), now));
    }
}
