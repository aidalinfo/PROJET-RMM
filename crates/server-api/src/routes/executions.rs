//! Exécutions de scripts sur une sélection de machines (lot 2, annexe C.6, mode « tâche
//! ponctuelle »).
//!
//! - Le contexte d'exécution est **obligatoire** dans la requête (lot 2 critère 4).
//! - Une machine hors ligne est signalée et **pas** mise en file (lot 2 critère 5) : marquée hors
//!   ligne à la création si la base la voit hors ligne, ou dès que la passerelle refuse l'envoi.
//! - Le suivi en direct est un flux SSE alimenté par [`rmm_server_core::AgentHub::subscribe`],
//!   **filtré par organisation**, par exécution et par machine visée.

use std::collections::{HashMap, HashSet};
use std::convert::Infallible;
use std::time::Duration;

use axum::Json;
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use rmm_protocol::command::{CommandStatus, ParameterValue, RunCommand, ScriptParameter, Shell};
use rmm_protocol::ids::JobId;
use rmm_protocol::messages::{AgentMessage, ServerMessage};
use rmm_server_core::repo::commands::{
    MAX_STORED_OUTPUT_BYTES, NewCommandJob, ParameterInput, ResultStatus,
};
use rmm_server_core::repo::scripts::ParameterSpec;
use rmm_server_core::{
    AgentEvent, AuditEvent, MachineId, MaintenanceWindowId, OrgId, OrgScope, Outcome,
    ScheduledTaskId, ScriptId,
};
use serde_json::json;
use time::OffsetDateTime;
use tokio::sync::{broadcast, mpsc};
use tokio_stream::wrappers::ReceiverStream;
use uuid::Uuid;

use crate::auth::{ApiJson, ApiPath, ApiQuery, Need, need};
use crate::dto::{
    CancelledExecutionDto, CreatedExecutionDto, ExecutionDto, ExecutionEventDto,
    ExecutionListQuery, ExecutionPageDto, ExecutionParameterDto, ExecutionResultDto,
    ExecutionResultPageDto, NewExecutionDto, PageQuery, ResultStatusDto, ShellDto,
    WaitingReasonDto, page_request,
};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

type State = axum::extract::State<ApiState>;

/// Événements du suivi en direct en attente d'écriture vers le client, par flux.
const SSE_QUEUE: usize = 64;
/// Délai accordé au client pour lire un événement (#112) : au-delà, le flux est fermé (la console
/// se reconnecte et reçoit un `snapshot`) et l'abonnement aux messages des agents est rendu, au lieu
/// de retenir indéfiniment ce qu'ils diffusent.
const SSE_SEND_TIMEOUT: Duration = Duration::from_secs(10);
/// Morceau de sortie relayé en direct, au plus, en octets (#112). Les agents lisent la sortie par
/// morceaux de 8 Kio (au plus 24 Kio une fois décodés en UTF-8) : seul un agent modifié dépasse
/// cette borne. La sortie enregistrée n'est pas touchée ; un flux retient ainsi au plus
/// `SSE_QUEUE × MAX_LIVE_OUTPUT_BYTES` (4 Mio).
const MAX_LIVE_OUTPUT_BYTES: usize = 64 * 1024;

/// Exécutions de l'organisation, de la plus récente à la plus ancienne.
#[utoipa::path(
    get,
    path = "/executions",
    tag = "exécutions",
    params(ExecutionListQuery),
    responses((status = 200, body = ExecutionPageDto), (status = 403, body = ErrorBody))
)]
pub(crate) async fn list_executions(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiQuery(query): ApiQuery<ExecutionListQuery>,
) -> Result<Json<ExecutionPageDto>, ApiError> {
    let page = state
        .db()
        .list_command_jobs_filtered(
            &ctx.scope,
            query.machine_id.map(MachineId),
            query.scheduled_task_id.map(ScheduledTaskId),
            page_request(query.limit, query.offset),
        )
        .await?;
    let ids: Vec<JobId> = page.items.iter().map(|j| j.id).collect();
    let counts = state.db().command_result_counts(&ctx.scope, &ids).await?;
    let mut dto = ExecutionPageDto::from_page(page);
    for item in &mut dto.items {
        item.results = counts.get(&JobId(item.id)).copied().map(Into::into);
    }
    Ok(Json(dto))
}

/// Lance un script sur une sélection de machines (audité : auteur, shell, contexte, empreinte du
/// script, machines hors ligne).
#[utoipa::path(
    post,
    path = "/executions",
    tag = "exécutions",
    request_body = NewExecutionDto,
    responses(
        (status = 201, body = CreatedExecutionDto),
        (status = 400, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 422, body = ErrorBody)
    )
)]
pub(crate) async fn create_execution(
    Need(ctx, _): Need<need::RunCommands>,
    state: State,
    ApiJson(body): ApiJson<NewExecutionDto>,
) -> Result<(StatusCode, Json<CreatedExecutionDto>), ApiError> {
    // Issue #49 : pas d'action depuis la console pendant qu'un agent IA tient un poste.
    crate::ai_desktop::refuse_while_ai_session(&state, &ctx, None).await?;
    let resolved =
        resolve_script(&state, &ctx.scope, body.shell, body.script, body.script_id).await?;
    let parameters = resolve_parameters(&resolved, body.parameters)?;
    let request = NewCommandJob {
        shell: resolved.shell,
        context: body.context.into(),
        script: resolved.body,
        parameters,
        script_id: resolved.script_id,
        timeout_secs: body.timeout_secs,
        max_output_bytes: body.max_output_bytes.unwrap_or(MAX_STORED_OUTPUT_BYTES),
        machines: body.machine_ids.into_iter().map(MachineId).collect(),
    };
    let created = launch_execution(&state, &ctx.scope, request, None).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

/// Script résolu d'une exécution demandée.
#[derive(Debug, Clone)]
pub(crate) struct ResolvedScript {
    pub shell: Shell,
    /// Texte à exécuter.
    pub body: String,
    /// Provenance : script de la bibliothèque.
    pub script_id: Option<ScriptId>,
    /// Paramètres déclarés par le script de la bibliothèque (aucun pour un script en clair).
    pub declared: Vec<ParameterSpec>,
}

/// Script d'une exécution demandée, partagé par `POST /executions` et la proposition d'un agent IA
/// (`execution_propose`) : en clair (`script` + `shell`), ou pris dans la bibliothèque
/// (`script_id` ; `shell`, s'il est donné, doit être celui du script).
pub(crate) async fn resolve_script(
    state: &ApiState,
    scope: &OrgScope,
    shell: Option<ShellDto>,
    script: Option<String>,
    script_id: Option<Uuid>,
) -> Result<ResolvedScript, ApiError> {
    match (script_id, script) {
        (Some(_), Some(_)) => Err(ApiError::invalid("script et script_id sont exclusifs")),
        (None, None) => Err(ApiError::invalid("script ou script_id attendu")),
        (None, Some(script)) => {
            let shell =
                shell.ok_or_else(|| ApiError::invalid("shell attendu avec un script en clair"))?;
            Ok(ResolvedScript {
                shell: shell.into(),
                body: script,
                script_id: None,
                declared: Vec::new(),
            })
        }
        (Some(id), None) => {
            let stored = state.db().get_script(scope, ScriptId(id)).await?;
            if shell.is_some_and(|shell| stored.shell != Shell::from(shell)) {
                return Err(ApiError::invalid("shell différent de celui du script"));
            }
            Ok(ResolvedScript {
                shell: stored.shell,
                body: stored.body,
                script_id: Some(stored.id),
                declared: stored.parameters,
            })
        }
    }
}

/// Paramètres d'une exécution (#97, ADR 0029).
///
/// - Script de la bibliothèque : seuls ses paramètres déclarés sont admis ; un paramètre absent
///   prend sa valeur par défaut, et sans elle la demande est refusée. Le caractère secret vient de
///   la déclaration (ou de la demande).
/// - Script en clair : les paramètres donnés, secrets si la demande le dit.
///
/// Noms et valeurs sont vérifiés à la création de l'ordre (règles du protocole).
pub(crate) fn resolve_parameters(
    script: &ResolvedScript,
    given: Vec<ExecutionParameterDto>,
) -> Result<Vec<ParameterInput>, ApiError> {
    let mut seen = HashSet::new();
    for parameter in &given {
        if !seen.insert(parameter.name.as_str()) {
            return Err(ApiError::invalid(format!(
                "paramètre « {} » donné deux fois",
                parameter.name
            )));
        }
    }
    if script.script_id.is_none() {
        return Ok(given
            .into_iter()
            .map(|parameter| ParameterInput {
                name: parameter.name,
                value: ParameterValue::new(parameter.value),
                secret: parameter.secret,
            })
            .collect());
    }
    if let Some(unknown) = given.iter().find(|parameter| {
        !script
            .declared
            .iter()
            .any(|spec| spec.name == parameter.name)
    }) {
        return Err(ApiError::invalid(format!(
            "paramètre « {} » inconnu de ce script",
            unknown.name
        )));
    }
    let mut given = given;
    script
        .declared
        .iter()
        .map(|spec| {
            let supplied = given
                .iter()
                .position(|parameter| parameter.name == spec.name)
                .map(|at| given.swap_remove(at));
            let (value, secret) = match (supplied, &spec.default) {
                (Some(parameter), _) => (parameter.value, spec.secret || parameter.secret),
                (None, Some(default)) => (default.clone(), spec.secret),
                (None, None) => {
                    return Err(ApiError::invalid(format!(
                        "paramètre « {} » obligatoire",
                        spec.name
                    )));
                }
            };
            Ok(ParameterInput {
                name: spec.name.clone(),
                value: ParameterValue::new(value),
                secret,
            })
        })
        .collect()
}

/// Crée l'exécution **et l'envoie** aux agents : ordre `RunCommand` aux machines en ligne,
/// machines devenues injoignables marquées hors ligne (audit `command.undeliverable`). Chemin
/// unique de `POST /executions` et de la validation d'une demande d'agent IA (`origin` : la
/// demande, enregistrée sur l'exécution et dans l'audit `command.run`).
pub(crate) async fn launch_execution(
    state: &ApiState,
    scope: &OrgScope,
    request: NewCommandJob,
    origin: Option<Uuid>,
) -> Result<CreatedExecutionDto, ApiError> {
    let parameters = request.parameters.clone();
    let created = state
        .db()
        .create_command_job_from(scope, request, origin)
        .await?;
    let job = created.job;
    // Valeurs en clair, secrets compris : elles ne vivent qu'ici, le temps de l'envoi.
    let wire: Vec<ScriptParameter> = parameters.iter().map(ParameterInput::to_protocol).collect();
    let mut dispatched = Vec::new();
    let mut offline = created.offline;
    let mut undeliverable = Vec::new();
    for machine_id in created.dispatch {
        let machine = state.db().get_machine(scope, machine_id).await?;
        let order = ServerMessage::RunCommand(RunCommand {
            job_id: job.id,
            shell: job.shell,
            context: job.context,
            script: job.script.clone(),
            timeout_secs: job.timeout_secs,
            max_output_bytes: job.max_output_bytes,
            parameters: wire.clone(),
        });
        match state.hub().send(&machine.agent_id, order) {
            Ok(()) => dispatched.push(machine_id),
            Err(error) => {
                // Déconnectée depuis : signalée hors ligne, rien en file.
                tracing::info!(%machine_id, %error, "ordre non remis");
                state
                    .db()
                    .mark_command_offline(scope, job.id, machine_id)
                    .await?;
                undeliverable.push(machine_id);
            }
        }
    }
    if !undeliverable.is_empty() {
        state
            .db()
            .record_audit(
                scope,
                AuditEvent::new("command.undeliverable")
                    .target("command_job", job.id)
                    .outcome(Outcome::Failure)
                    .details(json!({ "offline": undeliverable })),
            )
            .await?;
        offline.extend(undeliverable);
        offline.sort();
    }
    Ok(CreatedExecutionDto {
        execution: job.into(),
        dispatched: dispatched.into_iter().map(|m| m.0).collect(),
        offline: offline.into_iter().map(|m| m.0).collect(),
        unsupported: created.unsupported.into_iter().map(|m| m.0).collect(),
    })
}

/// Détail d'une exécution (auteur, shell, contexte, script).
#[utoipa::path(
    get,
    path = "/executions/{id}",
    tag = "exécutions",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = ExecutionDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn get_execution(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<ExecutionDto>, ApiError> {
    let job = state.db().get_command_job(&ctx.scope, JobId(id)).await?;
    Ok(Json(job.into()))
}

/// Résultat par machine : statut, code de retour, durée, sortie.
#[utoipa::path(
    get,
    path = "/executions/{id}/results",
    tag = "exécutions",
    params(("id" = Uuid, Path), PageQuery),
    responses((status = 200, body = ExecutionResultPageDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn list_execution_results(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<ExecutionResultPageDto>, ApiError> {
    let job = state.db().get_command_job(&ctx.scope, JobId(id)).await?;
    let page = state
        .db()
        .list_command_results(&ctx.scope, job.id, page_request(query.limit, query.offset))
        .await?;
    let mut page = ExecutionResultPageDto::from_page(page);
    with_waiting_reasons(&state, &ctx.scope, job.id, &mut page.items).await?;
    Ok(Json(page))
}

/// Renseigne le motif d'attente des passages planifiés pas encore envoyés (`queued`), par la règle
/// du planificateur : machine désactivée, agent déconnecté, fenêtre de maintenance de la tâche
/// fermée ; sinon l'ordre part au prochain tour. Une machine retirée du parc garde un motif vide.
async fn with_waiting_reasons(
    state: &ApiState,
    scope: &OrgScope,
    job: JobId,
    results: &mut [ExecutionResultDto],
) -> Result<(), ApiError> {
    if !results.iter().any(|r| r.status == ResultStatusDto::Queued) {
        return Ok(());
    }
    let now = OffsetDateTime::now_utc();
    let mut windows: HashMap<MaintenanceWindowId, bool> = HashMap::new();
    let mut reasons: HashMap<Uuid, WaitingReasonDto> = HashMap::new();
    for queued in state.db().job_queued_commands(scope, job).await? {
        let reason = if queued.disabled {
            WaitingReasonDto::Disabled
        } else if !state.hub().is_online(&queued.agent_id) {
            WaitingReasonDto::Offline
        } else if let Some(window) = queued.maintenance_window_id {
            let open = match windows.get(&window) {
                Some(open) => *open,
                None => {
                    let open = match state.db().get_maintenance_window(scope, window).await {
                        Ok(found) => found.rule.open_at(now)?.is_some(),
                        // Fenêtre retirée entre-temps : plus de contrainte.
                        Err(rmm_server_core::Error::NotFound) => true,
                        Err(error) => return Err(error.into()),
                    };
                    windows.insert(window, open);
                    open
                }
            };
            if open {
                WaitingReasonDto::Dispatching
            } else {
                WaitingReasonDto::MaintenanceWindow
            }
        } else {
            WaitingReasonDto::Dispatching
        };
        reasons.insert(queued.machine_id.0, reason);
    }
    for result in results
        .iter_mut()
        .filter(|r| r.status == ResultStatusDto::Queued)
    {
        result.waiting_reason = reasons.get(&result.machine_id).copied();
    }
    Ok(())
}

/// Plus rien à attendre de l'agent pour ce résultat. Un passage planifié en attente (`Queued`)
/// n'a rien en cours chez l'agent : le suivi en direct ne l'attend pas (son envoi éventuel, des
/// heures plus tard, se lit dans le détail de l'exécution).
fn is_terminal(status: ResultStatus) -> bool {
    !matches!(status, ResultStatus::Pending | ResultStatus::Running)
}

/// Suivi en direct d'une exécution (Server-Sent Events). Événements `snapshot`, `output`,
/// `finished`, `lagged`, puis `end` quand toutes les machines ont terminé.
///
/// Le flux ne porte que les messages des agents de l'organisation du jeton, pour cette exécution
/// et ses machines.
#[utoipa::path(
    get,
    path = "/executions/{id}/events",
    tag = "exécutions",
    params(("id" = Uuid, Path)),
    responses(
        (status = 200, content_type = "text/event-stream", body = ExecutionEventDto),
        (status = 404, body = ErrorBody)
    )
)]
pub(crate) async fn execution_events(
    Need(ctx, _): Need<need::ViewMachines>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Response, ApiError> {
    let job = state.db().get_command_job(&ctx.scope, JobId(id)).await?;
    // Abonné avant de lire l'état : rien ne se perd entre les deux (un doublon est possible, la
    // console garde le dernier état par machine).
    let events = state.hub().subscribe();
    // Sorties bornées en volume (#93) : au-delà, le flux apporte la suite et la console relit les
    // résultats par pages à la fin.
    let results = state
        .db()
        .command_results_snapshot(&ctx.scope, job.id)
        .await?;
    let filter = StreamFilter {
        org: ctx.scope.org_id().clone(),
        job: job.id,
        targets: results.iter().map(|r| r.machine_id).collect(),
        remaining: results
            .iter()
            .filter(|r| !is_terminal(r.status))
            .map(|r| r.machine_id)
            .collect(),
    };
    let mut results: Vec<ExecutionResultDto> =
        results.into_iter().map(ExecutionResultDto::from).collect();
    with_waiting_reasons(&state, &ctx.scope, job.id, &mut results).await?;
    let snapshot = ExecutionEventDto::Snapshot { results };
    let (tx, rx) = mpsc::channel(SSE_QUEUE);
    tokio::spawn(relay(events, filter, snapshot, tx, SSE_SEND_TIMEOUT));
    let stream = ReceiverStream::new(rx);
    Ok(Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response())
}

/// Ce que le flux d'une exécution laisse passer.
struct StreamFilter {
    org: OrgId,
    job: JobId,
    targets: HashSet<MachineId>,
    remaining: HashSet<MachineId>,
}

impl StreamFilter {
    /// Traduit un message d'agent en événement du flux, s'il concerne cette exécution.
    fn accept(&mut self, event: AgentEvent) -> Option<ExecutionEventDto> {
        if event.org != self.org || !self.targets.contains(&event.machine) {
            return None;
        }
        match event.message {
            AgentMessage::CommandOutput(mut output) if output.job_id == self.job => {
                truncate_live_output(&mut output.data);
                Some(ExecutionEventDto::Output {
                    machine_id: event.machine.0,
                    seq: output.seq,
                    stream: output.stream.into(),
                    data: output.data,
                })
            }
            AgentMessage::CommandFinished(finished) if finished.job_id == self.job => {
                self.remaining.remove(&event.machine);
                let (status, exit_code, failure_reason) = match finished.status {
                    CommandStatus::Completed { exit_code } => {
                        (ResultStatusDto::Completed, Some(exit_code), None)
                    }
                    CommandStatus::TimedOut => (ResultStatusDto::TimedOut, None, None),
                    CommandStatus::Cancelled => (ResultStatusDto::Cancelled, None, None),
                    CommandStatus::Failed { reason } => {
                        (ResultStatusDto::Failed, None, Some(reason))
                    }
                };
                Some(ExecutionEventDto::Finished {
                    machine_id: event.machine.0,
                    status,
                    exit_code,
                    failure_reason,
                    duration_ms: finished.duration_ms,
                    output_truncated: finished.output_truncated,
                })
            }
            _ => None,
        }
    }

    fn done(&self) -> bool {
        self.remaining.is_empty()
    }
}

/// Ramène un morceau de sortie relayé en direct à [`MAX_LIVE_OUTPUT_BYTES`], sur une frontière de
/// caractère.
fn truncate_live_output(data: &mut String) {
    if data.len() <= MAX_LIVE_OUTPUT_BYTES {
        return;
    }
    let mut end = MAX_LIVE_OUTPUT_BYTES;
    while !data.is_char_boundary(end) {
        end -= 1;
    }
    data.truncate(end);
}

fn sse_event(event: &ExecutionEventDto) -> Event {
    match Event::default().event(event.name()).json_data(event) {
        Ok(sse) => sse,
        Err(error) => {
            tracing::error!(%error, "événement SSE non sérialisable");
            Event::default().event("error")
        }
    }
}

/// Relaie les messages des agents vers le flux SSE jusqu'à la fin de l'exécution, la fermeture de
/// la passerelle ou le départ du client.
///
/// Chaque événement est remis sous `send_timeout` (#112) : un client qui ne lit plus ferme le flux
/// au lieu de bloquer cette tâche, dont l'abonnement retiendrait sinon tout ce que les agents
/// diffusent.
async fn relay(
    mut events: broadcast::Receiver<AgentEvent>,
    mut filter: StreamFilter,
    snapshot: ExecutionEventDto,
    tx: mpsc::Sender<Result<Event, Infallible>>,
    send_timeout: Duration,
) {
    if tx
        .send_timeout(Ok(sse_event(&snapshot)), send_timeout)
        .await
        .is_err()
    {
        return;
    }
    while !filter.done() {
        let event = match events.recv().await {
            Ok(event) => match filter.accept(event) {
                Some(event) => event,
                None => continue,
            },
            Err(broadcast::error::RecvError::Lagged(missed)) => {
                ExecutionEventDto::Lagged { missed }
            }
            Err(broadcast::error::RecvError::Closed) => return,
        };
        if let Err(error) = tx.send_timeout(Ok(sse_event(&event)), send_timeout).await {
            if matches!(error, mpsc::error::SendTimeoutError::Timeout(_)) {
                tracing::debug!("client du suivi en direct qui ne lit plus : flux fermé");
            }
            return;
        }
    }
    if tx
        .send_timeout(Ok(sse_event(&ExecutionEventDto::End)), send_timeout)
        .await
        .is_err()
    {
        tracing::debug!("client parti avant la fin du flux");
    }
}

/// Interrompt l'exécution sur les machines où elle n'est pas terminée : l'agent termine le
/// processus et ses enfants (audité).
#[utoipa::path(
    post,
    path = "/executions/{id}/cancel",
    tag = "exécutions",
    params(("id" = Uuid, Path)),
    responses((status = 202, body = CancelledExecutionDto), (status = 404, body = ErrorBody))
)]
pub(crate) async fn cancel_execution(
    Need(ctx, _): Need<need::StopCommands>,
    state: State,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<(StatusCode, Json<CancelledExecutionDto>), ApiError> {
    let job = state.db().get_command_job(&ctx.scope, JobId(id)).await?;
    // Passages planifiés pas encore envoyés : clos sans agent à prévenir.
    let dequeued = state
        .db()
        .cancel_queued_commands(&ctx.scope, job.id)
        .await?;
    // L'état suffit pour annuler : pas de sortie chargée (#93).
    let results = state
        .db()
        .list_command_result_states(&ctx.scope, job.id)
        .await?;
    let mut notified = Vec::new();
    let mut unreachable = Vec::new();
    for result in results.iter().filter(|r| !is_terminal(r.status)) {
        let machine = state
            .db()
            .get_machine(&ctx.scope, result.machine_id)
            .await?;
        let order = ServerMessage::CancelCommand { job_id: job.id };
        match state.hub().send(&machine.agent_id, order) {
            Ok(()) => notified.push(result.machine_id),
            Err(error) => {
                tracing::info!(machine_id = %result.machine_id, %error, "annulation non remise");
                unreachable.push(result.machine_id);
            }
        }
    }
    state
        .db()
        .record_audit(
            &ctx.scope,
            AuditEvent::new("command.cancel")
                .target("command_job", job.id)
                .details(json!({
                    "notified": notified,
                    "unreachable": unreachable,
                    "dequeued": dequeued,
                    "ai_action_request_id": job.ai_action_request_id,
                })),
        )
        .await?;
    let body = CancelledExecutionDto {
        notified: notified.into_iter().map(|m| m.0).collect(),
    };
    Ok((StatusCode::ACCEPTED, Json(body)))
}

#[cfg(test)]
mod tests {
    use rmm_protocol::command::{CommandOutput, OutputStream};
    use rmm_protocol::ids::AgentId;

    use super::*;

    fn machine() -> MachineId {
        MachineId(
            "6f0e2c4a-0d8b-4a63-9c2e-1d3f5b7a9c11"
                .parse()
                .expect("uuid"),
        )
    }

    fn output(job: JobId, seq: u64, data: String) -> AgentEvent {
        AgentEvent {
            org: OrgId::new("org_a").expect("org"),
            machine: machine(),
            agent: AgentId::from_public_key(&[3; 32]),
            message: AgentMessage::CommandOutput(CommandOutput {
                job_id: job,
                seq,
                stream: OutputStream::Stdout,
                data,
            }),
        }
    }

    fn filter(job: JobId) -> StreamFilter {
        StreamFilter {
            org: OrgId::new("org_a").expect("org"),
            job,
            targets: [machine()].into_iter().collect(),
            remaining: [machine()].into_iter().collect(),
        }
    }

    /// #112 : un client qui ne lit plus ferme son flux dans le délai ; son abonnement aux messages
    /// des agents est rendu, il ne retient plus ce qu'ils diffusent.
    #[tokio::test]
    async fn un_client_qui_ne_lit_plus_ferme_son_flux_et_rend_son_abonnement() {
        let job = JobId::new_random();
        let (events, receiver) = broadcast::channel(16);
        // File d'une place, jamais lue : le client ne lit plus.
        let (tx, rx) = mpsc::channel(1);
        let task = tokio::spawn(relay(
            receiver,
            filter(job),
            ExecutionEventDto::Snapshot { results: vec![] },
            tx,
            Duration::from_millis(100),
        ));
        for seq in 0..3 {
            events
                .send(output(job, seq, "sortie".into()))
                .expect("abonné");
        }
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("flux fermé dans le délai")
            .expect("tâche");
        assert_eq!(events.receiver_count(), 0, "abonnement rendu");
        drop(rx);
    }

    /// #112 : un morceau de sortie démesuré (agent modifié) est ramené à la borne du direct, sur une
    /// frontière de caractère.
    #[test]
    fn un_morceau_de_sortie_demesure_est_borne_dans_le_direct() {
        let job = JobId::new_random();
        let huge = "é".repeat(MAX_LIVE_OUTPUT_BYTES);
        let Some(ExecutionEventDto::Output { data, .. }) = filter(job).accept(output(job, 0, huge))
        else {
            panic!("sortie attendue");
        };
        assert!(data.len() <= MAX_LIVE_OUTPUT_BYTES);
        assert!(data.len() > MAX_LIVE_OUTPUT_BYTES - 4);
        assert!(data.chars().all(|c| c == 'é'));
        let Some(ExecutionEventDto::Output { data, .. }) =
            filter(job).accept(output(job, 1, "court".into()))
        else {
            panic!("sortie attendue");
        };
        assert_eq!(data, "court");
    }
}
