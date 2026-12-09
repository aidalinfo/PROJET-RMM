//! Exécutions de commandes, mode « tâche ponctuelle » (lot 2, §4.3 mécanisme 6, annexe C.6).
//!
//! Un ordre porte son auteur, son shell, son contexte d'exécution **explicite** et le script exécuté ;
//! chaque machine visée a son résultat (statut, code de retour, durée, sortie bornée, troncature).
//! Une machine hors ligne ou désactivée est marquée `Offline` à la création de l'ordre : elle n'est
//! **pas** mise en file d'attente (lot 2 critère 5). Seuls les passages d'une tâche planifiée
//! attendent (`Queued`) le retour d'une machine, dans leur délai de rattrapage
//! ([`crate::repo::scheduled_tasks`]).

use std::collections::HashMap;

use rmm_protocol::command::{
    CommandFinished, CommandStatus, ExecContext, OutputStream, ParameterValue, ScriptParameter,
    Shell, check_parameters,
};
use rmm_protocol::handshake::AgentCapability;
use rmm_protocol::ids::JobId;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::audit::AuditEvent;
use crate::db::Database;
use crate::error::{Error, Result, unexpected};
use crate::ids::{MachineId, ScheduledTaskId, ScriptId};
use crate::page::{Page, PageRequest};
use crate::repo::machines::capability_name;
use crate::repo::scripts::{body_digest, check_script_body};
use crate::repo::{agent_key, context_str, parse_context, parse_shell, shell_str};
use crate::scope::{OrgId, OrgScope};

/// Plafond de sortie conservée par machine (stdout + stderr), quel que soit l'ordre.
pub const MAX_STORED_OUTPUT_BYTES: u64 = 1024 * 1024;
/// Nombre maximal de machines visées par un ordre.
pub const MAX_MACHINES_PER_JOB: usize = 1_000;
/// Volume de sortie (stdout + stderr) au-delà duquel une lecture de résultats s'arrête : une page de
/// `GET /executions/{id}/results` ou l'instantané du suivi en direct ne tient jamais plus en mémoire
/// (le premier résultat d'une page passe toujours, il est lui-même borné par
/// [`MAX_STORED_OUTPUT_BYTES`]).
pub const MAX_RESULTS_OUTPUT_BYTES: u64 = 8 * 1024 * 1024;
/// Délai maximal d'une exécution.
pub const MAX_TIMEOUT_SECS: u32 = 24 * 3600;
/// Motif d'une exécution close parce que la session de l'agent s'est terminée avant sa fin.
pub const SESSION_LOST_REASON: &str =
    "session de l'agent terminée avant la fin de l'exécution : résultat inconnu";
/// Motif d'une exécution refusée à une machine dont l'agent ne sait pas recevoir de paramètres : il
/// les ignorerait et lancerait le script sans eux (un `DRY_RUN` perdu agirait pour de bon).
pub const PARAMETERS_UNSUPPORTED_REASON: &str = "agent trop ancien pour recevoir des paramètres : mettez-le à jour, le script n'a pas été lancé";
/// Motif d'une exécution close parce qu'aucune fin n'est venue dans le délai, marge comprise.
pub const NO_RESULT_REASON: &str =
    "aucune fin d'exécution rapportée par l'agent dans le délai (marge comprise)";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultStatus {
    /// Passage d'une tâche planifiée pas encore envoyé : machine hors ligne ou fenêtre de
    /// maintenance fermée, dans le délai de rattrapage.
    Queued,
    Pending,
    Running,
    Completed,
    TimedOut,
    Cancelled,
    Failed,
    /// Machine hors ligne ou désactivée à la création de l'ordre : rien n'a été envoyé.
    Offline,
}

impl ResultStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::TimedOut => "timed_out",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
            Self::Offline => "offline",
        }
    }

    /// État d'une machine pour le bilan d'une exécution (#125), seule règle du serveur ; la console
    /// applique la même (`resultOutcome`, `apps/console/app/utils/execution-state.ts`), et la table
    /// `packages/shared/fixtures/result-outcomes.json` vérifie les deux.
    ///
    /// Une machine réussit si elle termine avec le code 0. Une machine en file (passage planifié pas
    /// encore envoyé), envoyée ou en cours compte « en cours », jamais en échec. Hors ligne au
    /// lancement est un état à part. Une machine annulée n'a pas échoué : elle est comptée à part
    /// (arbitrage de la designeuse, #125). Le reste (code non nul, délai dépassé, échec) échoue.
    pub fn outcome(self, exit_code: Option<i32>) -> ResultOutcome {
        match self {
            Self::Completed if exit_code == Some(0) => ResultOutcome::Succeeded,
            Self::Queued | Self::Pending | Self::Running => ResultOutcome::Active,
            Self::Offline => ResultOutcome::Offline,
            Self::Cancelled => ResultOutcome::Cancelled,
            Self::Completed | Self::TimedOut | Self::Failed => ResultOutcome::Failed,
        }
    }

    fn parse(value: &str) -> Result<Self> {
        match value {
            "queued" => Ok(Self::Queued),
            "pending" => Ok(Self::Pending),
            "running" => Ok(Self::Running),
            "completed" => Ok(Self::Completed),
            "timed_out" => Ok(Self::TimedOut),
            "cancelled" => Ok(Self::Cancelled),
            "failed" => Ok(Self::Failed),
            "offline" => Ok(Self::Offline),
            other => Err(unexpected("command_results.status", other)),
        }
    }
}

/// Paramètre d'un ordre à créer, avec sa valeur (#97, ADR 0029).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParameterInput {
    pub name: String,
    pub value: ParameterValue,
    /// Valeur secrète : envoyée aux agents, jamais conservée ni journalisée.
    pub secret: bool,
}

impl ParameterInput {
    /// Paramètre tel que conservé sur l'ordre : sans valeur s'il est secret.
    pub fn stored(&self) -> JobParameter {
        JobParameter {
            name: self.name.clone(),
            value: (!self.secret).then(|| self.value.expose().to_owned()),
            secret: self.secret,
        }
    }

    /// Paramètre tel qu'envoyé à l'agent.
    pub fn to_protocol(&self) -> ScriptParameter {
        ScriptParameter {
            name: self.name.clone(),
            value: self.value.clone(),
        }
    }
}

/// Paramètre d'un ordre, tel que conservé et journalisé : nom, et valeur seulement s'il n'est pas
/// secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobParameter {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default)]
    pub secret: bool,
}

/// État d'une machine dans le bilan d'une exécution ([`ResultStatus::outcome`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultOutcome {
    Succeeded,
    Failed,
    /// En file, envoyée ou en cours : pas encore fini.
    Active,
    Offline,
    /// Annulée : ni réussie ni en échec.
    Cancelled,
}

/// Bilan des machines d'un ordre ([`Database::command_result_counts`]), compté par
/// [`ResultStatus::outcome`]. Une machine réussit si elle termine avec le code 0 ; `failed` compte
/// les autres fins (code non nul, délai dépassé, échec), hors machines hors ligne et annulées
/// (`cancelled`) ; `active` compte celles qui n'ont pas fini (en file, envoyée, en cours) ; `queued`,
/// inclus dans `active`, celles en file : passage planifié qui partira au retour de la machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ResultCounts {
    pub total: u32,
    pub succeeded: u32,
    pub failed: u32,
    pub active: u32,
    pub offline: u32,
    pub queued: u32,
    /// Machines annulées, hors échecs.
    pub cancelled: u32,
}

impl ResultCounts {
    /// Ajoute `machines` machines au statut `status` (code de sortie `exit_code`).
    pub fn add(&mut self, status: ResultStatus, exit_code: Option<i32>, machines: u32) {
        self.total = self.total.saturating_add(machines);
        if status == ResultStatus::Queued {
            self.queued = self.queued.saturating_add(machines);
        }
        let slot = match status.outcome(exit_code) {
            ResultOutcome::Succeeded => &mut self.succeeded,
            ResultOutcome::Failed => &mut self.failed,
            ResultOutcome::Active => &mut self.active,
            ResultOutcome::Offline => &mut self.offline,
            ResultOutcome::Cancelled => &mut self.cancelled,
        };
        *slot = slot.saturating_add(machines);
    }
}

#[derive(Debug, Clone)]
pub struct NewCommandJob {
    pub shell: Shell,
    pub context: ExecContext,
    pub script: String,
    /// Paramètres (variables d'environnement du script).
    pub parameters: Vec<ParameterInput>,
    /// Script de la bibliothèque d'où vient `script` (provenance).
    pub script_id: Option<ScriptId>,
    pub timeout_secs: u32,
    /// Ramené à [`MAX_STORED_OUTPUT_BYTES`] au plus.
    pub max_output_bytes: u64,
    pub machines: Vec<MachineId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandJob {
    pub id: JobId,
    pub author: String,
    pub shell: Shell,
    pub context: ExecContext,
    pub script: String,
    /// Paramètres de l'ordre ; ceux qui sont secrets sans leur valeur.
    pub parameters: Vec<JobParameter>,
    pub script_id: Option<ScriptId>,
    pub timeout_secs: u32,
    pub max_output_bytes: u64,
    pub created_at: OffsetDateTime,
    /// Demande d'action d'un agent IA, validée par un humain, dont l'ordre est issu (ADR 0022).
    pub ai_action_request_id: Option<Uuid>,
    /// Tâche planifiée dont l'ordre est un passage (issue #98).
    pub scheduled_task_id: Option<ScheduledTaskId>,
}

/// Ordre créé : les machines à qui l'envoyer, celles signalées hors ligne, et celles dont l'agent ne
/// sait pas recevoir les paramètres de l'ordre (résultat en échec, [`PARAMETERS_UNSUPPORTED_REASON`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedJob {
    pub job: CommandJob,
    pub dispatch: Vec<MachineId>,
    pub offline: Vec<MachineId>,
    pub unsupported: Vec<MachineId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandResult {
    pub job_id: JobId,
    pub machine_id: MachineId,
    /// Nom d'hôte de la machine (même organisation), conservé si elle a été retirée du parc.
    pub hostname: Option<String>,
    /// La machine a été retirée du parc (ADR 0012) : le résultat reste son historique.
    pub machine_deleted: bool,
    pub status: ResultStatus,
    pub exit_code: Option<i32>,
    pub failure_reason: Option<String>,
    pub started_at: Option<OffsetDateTime>,
    pub finished_at: Option<OffsetDateTime>,
    pub duration_ms: Option<u64>,
    pub stdout: String,
    pub stderr: String,
    pub output_truncated: bool,
}

#[derive(sqlx::FromRow)]
struct JobRow {
    id: Uuid,
    author: String,
    shell: String,
    context: String,
    script: String,
    parameters: sqlx::types::Json<Vec<JobParameter>>,
    script_id: Option<Uuid>,
    timeout_secs: i32,
    max_output_bytes: i64,
    created_at: OffsetDateTime,
    ai_action_request_id: Option<Uuid>,
    scheduled_task_id: Option<Uuid>,
}

impl TryFrom<JobRow> for CommandJob {
    type Error = Error;

    fn try_from(row: JobRow) -> Result<Self> {
        Ok(Self {
            id: JobId(row.id),
            author: row.author,
            shell: parse_shell(&row.shell)?,
            context: parse_context(&row.context)?,
            script: row.script,
            parameters: row.parameters.0,
            script_id: row.script_id.map(ScriptId),
            timeout_secs: u32::try_from(row.timeout_secs).unwrap_or(0),
            max_output_bytes: u64::try_from(row.max_output_bytes).unwrap_or(0),
            created_at: row.created_at,
            ai_action_request_id: row.ai_action_request_id,
            scheduled_task_id: row.scheduled_task_id.map(ScheduledTaskId),
        })
    }
}

#[derive(sqlx::FromRow)]
struct ResultRow {
    job_id: Uuid,
    machine_id: Uuid,
    hostname: Option<String>,
    machine_deleted: bool,
    status: String,
    exit_code: Option<i32>,
    failure_reason: Option<String>,
    started_at: Option<OffsetDateTime>,
    finished_at: Option<OffsetDateTime>,
    duration_ms: Option<i64>,
    stdout: String,
    stderr: String,
    output_truncated: bool,
}

impl TryFrom<ResultRow> for CommandResult {
    type Error = Error;

    fn try_from(row: ResultRow) -> Result<Self> {
        Ok(Self {
            job_id: JobId(row.job_id),
            machine_id: MachineId(row.machine_id),
            hostname: row.hostname,
            machine_deleted: row.machine_deleted,
            status: ResultStatus::parse(&row.status)?,
            exit_code: row.exit_code,
            failure_reason: row.failure_reason,
            started_at: row.started_at,
            finished_at: row.finished_at,
            duration_ms: row.duration_ms.and_then(|d| u64::try_from(d).ok()),
            stdout: row.stdout,
            stderr: row.stderr,
            output_truncated: row.output_truncated,
        })
    }
}

const JOB_COLUMNS: &str = "id, author, shell, context, script, parameters, script_id, \
     timeout_secs, max_output_bytes, created_at, ai_action_request_id, scheduled_task_id";
const RESULT_COLUMNS: &str = "job_id, machine_id, \
     (SELECT m.hostname FROM rmm.machines m \
      WHERE m.organization_id = command_results.organization_id \
      AND m.id = command_results.machine_id) AS hostname, \
     coalesce((SELECT m.deleted_at IS NOT NULL FROM rmm.machines m \
      WHERE m.organization_id = command_results.organization_id \
      AND m.id = command_results.machine_id), false) AS machine_deleted, \
     status, exit_code, failure_reason, started_at, finished_at, duration_ms, stdout, stderr, \
     output_truncated";
/// Colonnes d'un résultat sans sa sortie (rendue vide) : de quoi filtrer et annuler sans charger
/// jusqu'à 1 Mio par machine.
const RESULT_STATE_COLUMNS: &str = "job_id, machine_id, \
     (SELECT m.hostname FROM rmm.machines m \
      WHERE m.organization_id = command_results.organization_id \
      AND m.id = command_results.machine_id) AS hostname, \
     coalesce((SELECT m.deleted_at IS NOT NULL FROM rmm.machines m \
      WHERE m.organization_id = command_results.organization_id \
      AND m.id = command_results.machine_id), false) AS machine_deleted, \
     status, exit_code, failure_reason, started_at, finished_at, duration_ms, \
     '' AS stdout, '' AS stderr, output_truncated";

/// Résultats de l'exécution `$2` de l'organisation `$1` (au plus `limit_clause`), chacun avec le
/// volume cumulé de sortie depuis le premier (`acc`), son rang (`rn`) et le nombre de lignes lues
/// (`fetched`). Le cumul se calcule dans PostgreSQL : seules les sorties retenues sortent de la base.
fn results_with_volume(limit_clause: &str) -> String {
    format!(
        "SELECT p.*, sum(p.output_bytes) OVER (ORDER BY p.machine_id) AS acc, \
         row_number() OVER (ORDER BY p.machine_id) AS rn, count(*) OVER () AS fetched FROM ( \
         SELECT {RESULT_COLUMNS}, \
         octet_length(stdout)::int8 + octet_length(stderr)::int8 AS output_bytes \
         FROM rmm.command_results WHERE organization_id = $1 AND job_id = $2 \
         ORDER BY machine_id {limit_clause}) p"
    )
}

#[derive(sqlx::FromRow)]
struct BoundedResultRow {
    #[sqlx(flatten)]
    row: ResultRow,
    fetched: i64,
}

/// Condition SQL : le paramètre `$n` (clé de l'agent, ou NULL) désigne la machine du résultat `r`.
/// Une machine retirée garde la clé de son agent : elle est exclue, sinon le même poste réenrôlé
/// (nouvelle machine, même clé) pourrait écrire dans l'historique de l'ancienne.
fn agent_guard(n: u8) -> String {
    format!(
        "(${n}::bytea IS NULL OR EXISTS (SELECT 1 FROM rmm.machines m \
         WHERE m.id = r.machine_id AND m.agent_id = ${n} AND m.deleted_at IS NULL))"
    )
}

/// Plus long préfixe de `text` d'au plus `max` octets, coupé sur une frontière de caractère.
fn prefix_within(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

impl Database {
    /// Crée un ordre sur une sélection de machines. Toutes doivent appartenir à l'organisation
    /// (sinon [`Error::NotFound`], rien n'est créé).
    pub async fn create_command_job(
        &self,
        scope: &OrgScope,
        request: NewCommandJob,
    ) -> Result<CreatedJob> {
        self.create_command_job_from(scope, request, None).await
    }

    /// [`Database::create_command_job`], avec l'origine de l'ordre : la demande d'action d'un agent
    /// IA validée dont il est issu (`None` : lancé depuis la console). L'origine est enregistrée sur
    /// l'ordre et dans l'audit `command.run`.
    pub async fn create_command_job_from(
        &self,
        scope: &OrgScope,
        request: NewCommandJob,
        ai_action_request_id: Option<Uuid>,
    ) -> Result<CreatedJob> {
        check_script_body(&request.script)?;
        let wire: Vec<ScriptParameter> = request
            .parameters
            .iter()
            .map(ParameterInput::to_protocol)
            .collect();
        check_parameters(&wire).map_err(|error| Error::Invalid(error.to_string()))?;
        let parameters: Vec<JobParameter> = request
            .parameters
            .iter()
            .map(ParameterInput::stored)
            .collect();
        let mut machines: Vec<Uuid> = request.machines.iter().map(|m| m.0).collect();
        machines.sort_unstable();
        machines.dedup();
        if machines.is_empty() || machines.len() > MAX_MACHINES_PER_JOB {
            return Err(Error::Invalid(format!(
                "de 1 à {MAX_MACHINES_PER_JOB} machines par ordre"
            )));
        }
        if request.timeout_secs == 0 || request.timeout_secs > MAX_TIMEOUT_SECS {
            return Err(Error::Invalid(format!(
                "délai : de 1 à {MAX_TIMEOUT_SECS} secondes"
            )));
        }
        let max_output = request.max_output_bytes.clamp(1, MAX_STORED_OUTPUT_BYTES);
        let mut tx = self.begin_write(scope).await?;
        if let Some(script) = request.script_id {
            let known: Option<i32> = sqlx::query_scalar(
                "SELECT 1 FROM rmm.scripts WHERE organization_id = $1 AND id = $2",
            )
            .bind(scope.org_id().as_str())
            .bind(script.0)
            .fetch_optional(tx.conn())
            .await?;
            if known.is_none() {
                return Err(Error::NotFound);
            }
        }
        // L'origine (colonne sans clé étrangère) est une demande de la même organisation : un ordre
        // de A ne se rattache pas à une demande de B (C2).
        if let Some(request) = ai_action_request_id {
            let known: Option<i32> = sqlx::query_scalar(
                "SELECT 1 FROM rmm.ai_action_request WHERE organization_id = $1 AND id = $2",
            )
            .bind(scope.org_id().as_str())
            .bind(request)
            .fetch_optional(tx.conn())
            .await?;
            if known.is_none() {
                return Err(Error::NotFound);
            }
        }
        let row: JobRow = sqlx::query_as(&format!(
            "INSERT INTO rmm.command_jobs (id, organization_id, author, shell, context, script, \
             script_id, timeout_secs, max_output_bytes, ai_action_request_id, parameters) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING {JOB_COLUMNS}"
        ))
        .bind(JobId::new_random().0)
        .bind(scope.org_id().as_str())
        .bind(scope.actor().id())
        .bind(shell_str(request.shell))
        .bind(context_str(request.context))
        .bind(&request.script)
        .bind(request.script_id.map(|s| s.0))
        .bind(i32::try_from(request.timeout_secs).unwrap_or(i32::MAX))
        .bind(i64::try_from(max_output).unwrap_or(i64::MAX))
        .bind(ai_action_request_id)
        .bind(sqlx::types::Json(&parameters))
        .fetch_one(tx.conn())
        .await?;
        let job = CommandJob::try_from(row)?;
        // Un ordre paramétré n'est jamais envoyé à un agent qui n'annonce pas la capacité : il
        // ignorerait les paramètres et lancerait le script sans eux.
        let required = (!parameters.is_empty())
            .then(|| capability_name(AgentCapability::CommandParameters))
            .flatten();
        let targets: Vec<(Uuid, String)> = sqlx::query_as(
            "INSERT INTO rmm.command_results (job_id, machine_id, organization_id, status, \
                                              failure_reason, finished_at) \
             SELECT $1, m.id, m.organization_id, t.status, \
                    CASE WHEN t.status = 'failed' THEN $5 END, \
                    CASE WHEN t.status = 'failed' THEN now() END \
             FROM rmm.machines m \
             CROSS JOIN LATERAL (SELECT CASE \
                 WHEN m.status <> 'online' OR m.disabled_at IS NOT NULL THEN 'offline' \
                 WHEN $4::text IS NOT NULL \
                      AND NOT ($4::text = ANY(coalesce(m.capabilities, '{}'))) THEN 'failed' \
                 ELSE 'pending' END AS status) t \
             WHERE m.organization_id = $2 AND m.id = ANY($3) AND m.deleted_at IS NULL \
             RETURNING machine_id, status",
        )
        .bind(job.id.0)
        .bind(scope.org_id().as_str())
        .bind(&machines)
        .bind(required)
        .bind(PARAMETERS_UNSUPPORTED_REASON)
        .fetch_all(tx.conn())
        .await?;
        if targets.len() != machines.len() {
            return Err(Error::NotFound);
        }
        let mut dispatch = Vec::new();
        let mut offline = Vec::new();
        let mut unsupported = Vec::new();
        for (machine, status) in targets {
            match status.as_str() {
                "pending" => dispatch.push(MachineId(machine)),
                "failed" => unsupported.push(MachineId(machine)),
                _ => offline.push(MachineId(machine)),
            }
        }
        dispatch.sort();
        offline.sort();
        unsupported.sort();
        tx.commit(
            AuditEvent::new("command.run")
                .target("command_job", job.id)
                .details(json!({
                    "shell": shell_str(job.shell),
                    "context": context_str(job.context),
                    "script_sha256": body_digest(&job.script),
                    // Texte intégral : le journal dit ce qui a été exécuté, quelle qu'en soit
                    // l'origine (console ou agent IA, spec MCP v2 §9).
                    "script": job.script,
                    "script_id": job.script_id,
                    // Noms, et valeurs des seuls paramètres non secrets.
                    "parameters": job.parameters,
                    "machines": dispatch.len() + offline.len() + unsupported.len(),
                    "offline": offline,
                    "parameters_unsupported": unsupported,
                    "ai_action_request_id": job.ai_action_request_id,
                })),
        )
        .await?;
        Ok(CreatedJob {
            job,
            dispatch,
            offline,
            unsupported,
        })
    }

    pub async fn get_command_job(&self, scope: &OrgScope, id: JobId) -> Result<CommandJob> {
        let row: JobRow = sqlx::query_as(&format!(
            "SELECT {JOB_COLUMNS} FROM rmm.command_jobs WHERE organization_id = $1 AND id = $2"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(self.pool())
        .await?
        .ok_or(Error::NotFound)?;
        row.try_into()
    }

    pub async fn list_command_jobs(
        &self,
        scope: &OrgScope,
        page: PageRequest,
    ) -> Result<Page<CommandJob>> {
        self.list_command_jobs_for(scope, None, page).await
    }

    /// Ordres de l'organisation, du plus récent au plus ancien ; avec `machine`, seulement ceux qui
    /// visent cette machine (une machine d'une autre organisation n'en vise aucun).
    pub async fn list_command_jobs_for(
        &self,
        scope: &OrgScope,
        machine: Option<MachineId>,
        page: PageRequest,
    ) -> Result<Page<CommandJob>> {
        self.list_command_jobs_filtered(scope, machine, None, page)
            .await
    }

    /// [`Database::list_command_jobs_for`], avec en plus, si `scheduled_task` est donnée, seulement
    /// les passages de cette tâche planifiée.
    pub async fn list_command_jobs_filtered(
        &self,
        scope: &OrgScope,
        machine: Option<MachineId>,
        scheduled_task: Option<ScheduledTaskId>,
        page: PageRequest,
    ) -> Result<Page<CommandJob>> {
        let rows: Vec<JobRow> = sqlx::query_as(&format!(
            "SELECT {JOB_COLUMNS} FROM rmm.command_jobs j WHERE organization_id = $1 \
             AND ($4::uuid IS NULL OR EXISTS (SELECT 1 FROM rmm.command_results r \
                  WHERE r.organization_id = j.organization_id AND r.job_id = j.id \
                  AND r.machine_id = $4)) \
             AND ($5::uuid IS NULL OR j.scheduled_task_id = $5) \
             ORDER BY created_at DESC, id LIMIT $2 OFFSET $3"
        ))
        .bind(scope.org_id().as_str())
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .bind(machine.map(|m| m.0))
        .bind(scheduled_task.map(|t| t.0))
        .fetch_all(self.pool())
        .await?;
        let jobs = rows
            .into_iter()
            .map(CommandJob::try_from)
            .collect::<Result<Vec<_>>>()?;
        Ok(page.into_page(jobs))
    }

    /// Bilan des machines de chaque ordre donné (colonne « Résultat » de la liste des exécutions,
    /// #125), par statut et sans sortie. Un ordre d'une autre organisation n'a pas de bilan : il est
    /// absent du résultat.
    pub async fn command_result_counts(
        &self,
        scope: &OrgScope,
        jobs: &[JobId],
    ) -> Result<HashMap<JobId, ResultCounts>> {
        if jobs.is_empty() {
            return Ok(HashMap::new());
        }
        let ids: Vec<Uuid> = jobs.iter().map(|j| j.0).collect();
        // Groupé par statut et code de sortie (seul compte « 0 ou non ») : l'état se calcule ensuite
        // par la règle unique, pas dans le SQL.
        let rows: Vec<(Uuid, String, bool, i64)> = sqlx::query_as(
            "SELECT job_id, status, COALESCE(exit_code = 0, false), COUNT(*) \
             FROM rmm.command_results WHERE organization_id = $1 AND job_id = ANY($2) \
             GROUP BY 1, 2, 3",
        )
        .bind(scope.org_id().as_str())
        .bind(&ids)
        .fetch_all(self.pool())
        .await?;
        let mut counts: HashMap<JobId, ResultCounts> = HashMap::new();
        for (job, status, exit_zero, machines) in rows {
            let status = ResultStatus::parse(&status)?;
            counts.entry(JobId(job)).or_default().add(
                status,
                exit_zero.then_some(0),
                u32::try_from(machines).unwrap_or(u32::MAX),
            );
        }
        Ok(counts)
    }

    /// Une page de résultats, sorties comprises. La page s'arrête aussi au volume
    /// [`MAX_RESULTS_OUTPUT_BYTES`] : elle peut porter moins de lignes que demandé, `next_offset`
    /// reprend alors juste après la dernière rendue.
    pub async fn list_command_results(
        &self,
        scope: &OrgScope,
        job: JobId,
        page: PageRequest,
    ) -> Result<Page<CommandResult>> {
        let rows: Vec<BoundedResultRow> = sqlx::query_as(&format!(
            "SELECT * FROM ({}) t WHERE t.acc <= $5 OR t.rn = 1 ORDER BY t.machine_id",
            results_with_volume("LIMIT $3 OFFSET $4")
        ))
        .bind(scope.org_id().as_str())
        .bind(job.0)
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .bind(i64::try_from(MAX_RESULTS_OUTPUT_BYTES).unwrap_or(i64::MAX))
        .fetch_all(self.pool())
        .await?;
        let fetched = rows
            .first()
            .map_or(0, |r| usize::try_from(r.fetched).unwrap_or(usize::MAX));
        let mut results = rows
            .into_iter()
            .map(|r| CommandResult::try_from(r.row))
            .collect::<Result<Vec<_>>>()?;
        if results.len() < fetched {
            // Page coupée par le volume : la suite reprend après la dernière ligne rendue.
            results.truncate(page.limit() as usize);
            let next = page.offset() + results.len() as u64;
            return Ok(Page {
                items: results,
                next_offset: Some(next),
            });
        }
        Ok(page.into_page(results))
    }

    /// État de chaque machine visée par l'exécution, **sans sa sortie** (rendue vide) : de quoi
    /// filtrer un flux ou annuler. Au plus [`MAX_MACHINES_PER_JOB`] lignes, quelques centaines
    /// d'octets chacune.
    pub async fn list_command_result_states(
        &self,
        scope: &OrgScope,
        job: JobId,
    ) -> Result<Vec<CommandResult>> {
        let rows: Vec<ResultRow> = sqlx::query_as(&format!(
            "SELECT {RESULT_STATE_COLUMNS} FROM rmm.command_results \
             WHERE organization_id = $1 AND job_id = $2 ORDER BY machine_id LIMIT $3"
        ))
        .bind(scope.org_id().as_str())
        .bind(job.0)
        .bind(i64::try_from(MAX_MACHINES_PER_JOB).unwrap_or(i64::MAX))
        .fetch_all(self.pool())
        .await?;
        rows.into_iter().map(CommandResult::try_from).collect()
    }

    /// Instantané du suivi en direct : l'état de chaque machine, et sa sortie tant que le cumul
    /// reste sous [`MAX_RESULTS_OUTPUT_BYTES`] ; au-delà, la sortie est rendue vide (le flux apporte
    /// la suite, la relecture finale par pages la rend entière).
    pub async fn command_results_snapshot(
        &self,
        scope: &OrgScope,
        job: JobId,
    ) -> Result<Vec<CommandResult>> {
        let rows: Vec<ResultRow> = sqlx::query_as(&format!(
            "SELECT t.job_id, t.machine_id, t.hostname, t.machine_deleted, t.status, t.exit_code, \
             t.failure_reason, t.started_at, t.finished_at, t.duration_ms, \
             CASE WHEN t.acc <= $4 OR t.rn = 1 THEN t.stdout ELSE '' END AS stdout, \
             CASE WHEN t.acc <= $4 OR t.rn = 1 THEN t.stderr ELSE '' END AS stderr, \
             t.output_truncated FROM ({}) t ORDER BY t.machine_id",
            results_with_volume("LIMIT $3")
        ))
        .bind(scope.org_id().as_str())
        .bind(job.0)
        .bind(i64::try_from(MAX_MACHINES_PER_JOB).unwrap_or(i64::MAX))
        .bind(i64::try_from(MAX_RESULTS_OUTPUT_BYTES).unwrap_or(i64::MAX))
        .fetch_all(self.pool())
        .await?;
        rows.into_iter().map(CommandResult::try_from).collect()
    }

    pub async fn get_command_result(
        &self,
        scope: &OrgScope,
        job: JobId,
        machine: MachineId,
    ) -> Result<CommandResult> {
        let row: ResultRow = sqlx::query_as(&format!(
            "SELECT {RESULT_COLUMNS} FROM rmm.command_results \
             WHERE organization_id = $1 AND job_id = $2 AND machine_id = $3"
        ))
        .bind(scope.org_id().as_str())
        .bind(job.0)
        .bind(machine.0)
        .fetch_optional(self.pool())
        .await?
        .ok_or(Error::NotFound)?;
        row.try_into()
    }

    /// L'ordre n'a pas pu être remis à l'agent (déconnecté entre la création de l'ordre et l'envoi) :
    /// le résultat encore `pending` passe `offline`. Rien n'est mis en file (lot 2 critère 5).
    pub async fn mark_command_offline(
        &self,
        scope: &OrgScope,
        job: JobId,
        machine: MachineId,
    ) -> Result<()> {
        let done = sqlx::query(
            "UPDATE rmm.command_results SET status = 'offline' \
             WHERE organization_id = $1 AND job_id = $2 AND machine_id = $3 AND status = 'pending'",
        )
        .bind(scope.org_id().as_str())
        .bind(job.0)
        .bind(machine.0)
        .execute(self.pool())
        .await?;
        if done.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// L'agent a démarré l'exécution.
    pub async fn mark_command_running(
        &self,
        scope: &OrgScope,
        job: JobId,
        machine: MachineId,
        started_at: OffsetDateTime,
    ) -> Result<()> {
        let done = sqlx::query(&format!(
            "UPDATE rmm.command_results r SET status = 'running', started_at = $4 \
             WHERE r.organization_id = $1 AND r.job_id = $2 AND r.machine_id = $3 \
             AND r.status = 'pending' AND {guard}",
            guard = agent_guard(5)
        ))
        .bind(scope.org_id().as_str())
        .bind(job.0)
        .bind(machine.0)
        .bind(started_at)
        .bind(agent_key(scope))
        .execute(self.pool())
        .await?;
        if done.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// Ajoute un morceau de sortie, dans la limite du plafond de l'ordre. Rend `true` si le morceau
    /// a été tronqué (ou jeté) : la sortie conservée est marquée tronquée.
    pub async fn append_command_output(
        &self,
        scope: &OrgScope,
        job: JobId,
        machine: MachineId,
        stream: OutputStream,
        data: &str,
    ) -> Result<bool> {
        let mut tx = self.pool().begin().await?;
        let current: Option<(i64, i64)> = sqlx::query_as(&format!(
            "SELECT octet_length(r.stdout)::bigint + octet_length(r.stderr)::bigint, \
                    j.max_output_bytes \
             FROM rmm.command_results r \
             JOIN rmm.command_jobs j ON j.organization_id = r.organization_id AND j.id = r.job_id \
             WHERE r.organization_id = $1 AND r.job_id = $2 AND r.machine_id = $3 \
             AND {guard} FOR UPDATE OF r",
            guard = agent_guard(4)
        ))
        .bind(scope.org_id().as_str())
        .bind(job.0)
        .bind(machine.0)
        .bind(agent_key(scope))
        .fetch_optional(&mut *tx)
        .await?;
        let (stored, cap) = current.ok_or(Error::NotFound)?;
        let remaining = usize::try_from(cap.saturating_sub(stored).max(0)).unwrap_or(0);
        let kept = prefix_within(data, remaining);
        let truncated = kept.len() < data.len();
        let column = match stream {
            OutputStream::Stdout => "stdout",
            OutputStream::Stderr => "stderr",
        };
        sqlx::query(&format!(
            "UPDATE rmm.command_results SET {column} = {column} || $4, \
             output_truncated = output_truncated OR $5 \
             WHERE organization_id = $1 AND job_id = $2 AND machine_id = $3"
        ))
        .bind(scope.org_id().as_str())
        .bind(job.0)
        .bind(machine.0)
        .bind(kept)
        .bind(truncated)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(truncated)
    }

    /// Fin d'exécution rapportée par l'agent.
    pub async fn finish_command(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        finished: &CommandFinished,
    ) -> Result<()> {
        let (status, exit_code, reason) = match &finished.status {
            CommandStatus::Completed { exit_code } => {
                (ResultStatus::Completed, Some(*exit_code), None)
            }
            CommandStatus::TimedOut => (ResultStatus::TimedOut, None, None),
            CommandStatus::Cancelled => (ResultStatus::Cancelled, None, None),
            CommandStatus::Failed { reason } => (ResultStatus::Failed, None, Some(reason.as_str())),
        };
        let done = sqlx::query(&format!(
            "UPDATE rmm.command_results r SET status = $5, exit_code = $6, failure_reason = $7, \
             started_at = $8, duration_ms = $9, finished_at = now(), \
             output_truncated = output_truncated OR $10 \
             WHERE r.organization_id = $1 AND r.job_id = $2 AND r.machine_id = $3 \
             AND r.status IN ('pending', 'running') AND {guard}",
            guard = agent_guard(4)
        ))
        .bind(scope.org_id().as_str())
        .bind(finished.job_id.0)
        .bind(machine.0)
        .bind(agent_key(scope))
        .bind(status.as_str())
        .bind(exit_code)
        .bind(reason)
        .bind(finished.started_at)
        .bind(i64::try_from(finished.duration_ms).unwrap_or(i64::MAX))
        .bind(finished.output_truncated)
        .execute(self.pool())
        .await?;
        if done.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// La session de l'agent de `machine` s'est terminée (sans session de remplacement) : ses
    /// exécutions encore `pending` ou `running` ne recevront plus de fin. Elles sont closes en
    /// échec ([`SESSION_LOST_REASON`]). Garde de l'agent si la portée est celle d'un agent. Rend
    /// leur nombre.
    pub async fn fail_inflight_commands(
        &self,
        scope: &OrgScope,
        machine: MachineId,
    ) -> Result<u32> {
        let done = sqlx::query(&format!(
            "UPDATE rmm.command_results r SET status = 'failed', failure_reason = $3, \
             finished_at = now() \
             WHERE r.organization_id = $1 AND r.machine_id = $2 \
             AND r.status IN ('pending', 'running') AND {guard}",
            guard = agent_guard(4)
        ))
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .bind(SESSION_LOST_REASON)
        .bind(agent_key(scope))
        .execute(self.pool())
        .await?;
        Ok(u32::try_from(done.rows_affected()).unwrap_or(u32::MAX))
    }

    /// Système (planificateur) : organisations qui ont des exécutions `pending` ou `running` dont
    /// le délai, augmenté de `grace_secs`, est dépassé à `now`. Ne rend que des organisations ;
    /// la clôture se fait ensuite avec une portée de chacune ([`Database::expire_overdue_commands`]).
    pub async fn scheduler_overdue_command_orgs(
        &self,
        now: OffsetDateTime,
        grace_secs: u32,
    ) -> Result<Vec<OrgId>> {
        let orgs: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT r.organization_id FROM rmm.command_results r \
             JOIN rmm.command_jobs j ON j.organization_id = r.organization_id AND j.id = r.job_id \
             WHERE r.status IN ('pending', 'running') \
             AND coalesce(r.dispatched_at, j.created_at) \
                 + make_interval(secs => (j.timeout_secs::bigint + $2)::float8) <= $1 \
             ORDER BY r.organization_id",
        )
        .bind(now)
        .bind(i64::from(grace_secs))
        .fetch_all(self.pool())
        .await?;
        orgs.into_iter().map(OrgId::new).collect()
    }

    /// Exécutions de l'organisation encore `pending` ou `running` alors que leur délai (compté depuis
    /// l'envoi pour un passage rattrapé, depuis la création sinon), augmenté
    /// de `grace_secs`, est dépassé à `now` (agent qui ne répond plus, fin perdue) : closes en
    /// échec ([`NO_RESULT_REASON`]). Rend leur nombre.
    pub async fn expire_overdue_commands(
        &self,
        scope: &OrgScope,
        now: OffsetDateTime,
        grace_secs: u32,
    ) -> Result<u32> {
        let done = sqlx::query(
            "UPDATE rmm.command_results r SET status = 'failed', failure_reason = $3, \
             finished_at = $2 \
             FROM rmm.command_jobs j \
             WHERE r.organization_id = $1 AND j.organization_id = r.organization_id \
             AND j.id = r.job_id AND r.status IN ('pending', 'running') \
             AND coalesce(r.dispatched_at, j.created_at) \
                 + make_interval(secs => (j.timeout_secs::bigint + $4)::float8) <= $2",
        )
        .bind(scope.org_id().as_str())
        .bind(now)
        .bind(NO_RESULT_REASON)
        .bind(i64::from(grace_secs))
        .execute(self.pool())
        .await?;
        Ok(u32::try_from(done.rows_affected()).unwrap_or(u32::MAX))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Table de cas commune avec la console (`resultOutcome`), #125.
    const OUTCOME_CASES: &str =
        include_str!("../../../../packages/shared/fixtures/result-outcomes.json");

    #[test]
    fn l_etat_d_une_machine_suit_la_table_commune_avec_la_console() {
        let table: serde_json::Value = serde_json::from_str(OUTCOME_CASES).expect("table");
        let cases = table["cases"].as_array().expect("cases");
        assert!(cases.len() >= 5);
        for case in cases {
            let label = case["label"].as_str().expect("label");
            let status = ResultStatus::parse(case["status"].as_str().expect("status"))
                .expect("statut connu");
            let exit_code = case["exit_code"]
                .as_i64()
                .map(|c| i32::try_from(c).expect("code"));
            let expected = match case["outcome"].as_str().expect("outcome") {
                "succeeded" => ResultOutcome::Succeeded,
                "failed" => ResultOutcome::Failed,
                "active" => ResultOutcome::Active,
                "offline" => ResultOutcome::Offline,
                "cancelled" => ResultOutcome::Cancelled,
                other => panic!("état inconnu : {other}"),
            };
            assert_eq!(status.outcome(exit_code), expected, "{label}");
        }
    }

    #[test]
    fn une_machine_en_file_ou_planifiee_compte_en_cours_jamais_en_echec() {
        let mut counts = ResultCounts::default();
        counts.add(ResultStatus::Completed, Some(0), 2);
        counts.add(ResultStatus::Completed, Some(1), 1);
        counts.add(ResultStatus::Queued, None, 3);
        counts.add(ResultStatus::Pending, None, 1);
        counts.add(ResultStatus::Offline, None, 1);
        counts.add(ResultStatus::Cancelled, None, 2);
        counts.add(ResultStatus::TimedOut, None, 1);
        assert_eq!(
            counts,
            ResultCounts {
                total: 11,
                succeeded: 2,
                failed: 2,
                active: 4,
                offline: 1,
                queued: 3,
                cancelled: 2,
            }
        );
    }

    #[test]
    fn un_parametre_secret_est_conserve_sans_sa_valeur() {
        let secret = ParameterInput {
            name: "WIFI_KEY".into(),
            value: ParameterValue::new("s3cr3t"),
            secret: true,
        };
        let public = ParameterInput {
            name: "DRY_RUN".into(),
            value: ParameterValue::new("1"),
            secret: false,
        };
        let stored = serde_json::to_value([secret.stored(), public.stored()]).expect("json");
        assert_eq!(
            stored,
            json!([
                {"name": "WIFI_KEY", "secret": true},
                {"name": "DRY_RUN", "value": "1", "secret": false}
            ])
        );
        assert!(!stored.to_string().contains("s3cr3t"));
        assert_eq!(secret.to_protocol().value.expose(), "s3cr3t");
        assert!(!format!("{secret:?}").contains("s3cr3t"));
    }

    #[test]
    fn la_troncature_respecte_les_caracteres() {
        assert_eq!(prefix_within("abc", 10), "abc");
        assert_eq!(prefix_within("abc", 2), "ab");
        assert_eq!(prefix_within("éé", 3), "é");
        assert_eq!(prefix_within("éé", 0), "");
    }
}
