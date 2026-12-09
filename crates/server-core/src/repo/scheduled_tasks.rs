//! Tâches planifiées (issue #98, ADR 0029) : un script de la bibliothèque lancé à intervalle
//! régulier sur un groupe ou une sélection de machines.
//!
//! Chaque passage crée une **exécution ordinaire** (`command_jobs`, `command_results`) : sortie,
//! code de retour et audit comme une exécution lancée à la main. La différence tient au rattrapage :
//!
//! - au passage, chaque machine visée reçoit un résultat `queued` (rien n'est encore envoyé) ;
//! - le planificateur envoie l'ordre aux machines jointes, fenêtre de maintenance ouverte s'il y en
//!   a une, et passe leur résultat `pending` ([`Database::claim_queued_command`]) ;
//! - une machine hors ligne reste `queued` jusqu'à la fin du délai de rattrapage, puis passe
//!   `offline` ([`Database::expire_queued_commands`]) ; le passage suivant de la même tâche clôt
//!   aussi les attentes du précédent (un script n'est jamais rattrapé deux fois de suite).
//!
//! Le délai d'exécution court de l'envoi (`dispatched_at`), pas du passage.
//!
//! Les machines visées sont résolues **à chaque passage** (le groupe d'aujourd'hui, pas celui de la
//! création) et le corps du script y est recopié. Un serveur arrêté au-delà du délai de rattrapage
//! ne rejoue pas les passages manqués : le prochain est calculé depuis l'instant présent.

use rmm_protocol::command::ExecContext;
use rmm_protocol::ids::{AgentId, JobId};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::audit::AuditEvent;
use crate::cron::{CronSchedule, time_zone};
use crate::db::Database;
use crate::error::{Error, Result, unexpected};
use crate::ids::{GroupId, MachineId, MaintenanceWindowId, ScheduledTaskId, ScriptId};
use crate::page::{Page, PageRequest};
use crate::repo::commands::{
    MAX_MACHINES_PER_JOB, MAX_STORED_OUTPUT_BYTES, MAX_TIMEOUT_SECS, PARAMETERS_UNSUPPORTED_REASON,
};
use crate::repo::scripts::{ParameterSpec, body_digest, scheduled_parameters};
use crate::repo::{clean_name, context_str, parse_context};
use crate::scope::{OrgId, OrgScope};

/// Délai de rattrapage maximal : une semaine.
pub const MAX_CATCHUP_MINUTES: u32 = 7 * 24 * 60;
/// Retard toléré au déclenchement d'un passage sans rattrapage (intervalle du planificateur,
/// redémarrage court) : au-delà, et au-delà du rattrapage, le passage est manqué.
pub const FIRE_TOLERANCE_MINUTES: i64 = 5;
/// Motif d'un passage resté en attente jusqu'à la fin de son délai de rattrapage.
pub const CATCHUP_EXPIRED_REASON: &str =
    "machine hors ligne pendant tout le délai de rattrapage : rien n'a été envoyé";
/// Motif d'un passage remplacé par le suivant avant d'avoir été envoyé.
pub const SUPERSEDED_REASON: &str =
    "passage suivant de la tâche planifiée arrivé avant l'envoi : rien n'a été envoyé";
/// Motif d'un passage en attente dont la tâche a été supprimée.
pub const TASK_DELETED_REASON: &str = "tâche planifiée supprimée avant l'envoi";
/// Motif d'une machine désactivée au passage.
pub const MACHINE_DISABLED_REASON: &str = "machine désactivée au passage de la tâche planifiée";

/// Machines visées par une tâche.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScheduledTargets {
    /// Les machines du groupe **au moment du passage**.
    Group(GroupId),
    Machines(Vec<MachineId>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledTask {
    pub id: ScheduledTaskId,
    pub name: String,
    pub script_id: ScriptId,
    pub script_name: String,
    pub targets: ScheduledTargets,
    pub context: ExecContext,
    pub cron: String,
    pub timezone: String,
    pub catchup_minutes: u32,
    pub timeout_secs: u32,
    pub maintenance_window_id: Option<MaintenanceWindowId>,
    pub enabled: bool,
    /// Prochain passage ; `None` quand la tâche est suspendue.
    pub next_run_at: Option<OffsetDateTime>,
    pub last_run_at: Option<OffsetDateTime>,
    pub created_by: String,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone)]
pub struct NewScheduledTask {
    pub name: String,
    pub script_id: ScriptId,
    pub targets: ScheduledTargets,
    pub context: ExecContext,
    pub cron: String,
    pub timezone: String,
    pub catchup_minutes: u32,
    pub timeout_secs: u32,
    pub maintenance_window_id: Option<MaintenanceWindowId>,
    pub enabled: bool,
}

/// Modification : seuls les champs renseignés changent. `maintenance_window_id: Some(None)` retire
/// la fenêtre.
#[derive(Debug, Clone, Default)]
pub struct ScheduledTaskUpdate {
    pub name: Option<String>,
    pub script_id: Option<ScriptId>,
    pub targets: Option<ScheduledTargets>,
    pub context: Option<ExecContext>,
    pub cron: Option<String>,
    pub timezone: Option<String>,
    pub catchup_minutes: Option<u32>,
    pub timeout_secs: Option<u32>,
    pub maintenance_window_id: Option<Option<MaintenanceWindowId>>,
    pub enabled: Option<bool>,
}

/// Issue d'un passage échu ([`Database::fire_scheduled_task`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FireOutcome {
    /// Exécution créée : `queued` machines en attente d'envoi.
    Fired { job_id: JobId, queued: u32 },
    /// Passage sauté (audité) : motif.
    Skipped(&'static str),
}

/// Passage en attente d'envoi à une machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedCommand {
    pub job_id: JobId,
    pub machine_id: MachineId,
    pub agent_id: AgentId,
    pub disabled: bool,
    /// Fenêtre de maintenance de la tâche (si elle existe encore).
    pub maintenance_window_id: Option<MaintenanceWindowId>,
    /// L'agent annonce `command_parameters` (#97) : il peut recevoir un ordre paramétré.
    pub supports_parameters: bool,
}

/// Passage en attente à partir de sa ligne en base.
fn queued_command(
    (job, machine, key, disabled_at, window, supports_parameters): QueuedRow,
) -> Result<QueuedCommand> {
    let key: [u8; 32] = key
        .as_slice()
        .try_into()
        .map_err(|_| unexpected("machines.public_key", "longueur ≠ 32"))?;
    Ok(QueuedCommand {
        job_id: JobId(job),
        machine_id: MachineId(machine),
        agent_id: AgentId::from_public_key(&key),
        disabled: disabled_at.is_some(),
        maintenance_window_id: window.map(MaintenanceWindowId),
        supports_parameters,
    })
}

/// Passage en attente lu en base : exécution, machine, clé publique de l'agent, désactivation,
/// fenêtre de la tâche, capacité `command_parameters` de l'agent.
type QueuedRow = (
    Uuid,
    Uuid,
    Vec<u8>,
    Option<OffsetDateTime>,
    Option<Uuid>,
    bool,
);

#[derive(sqlx::FromRow)]
struct TaskRow {
    id: Uuid,
    name: String,
    script_id: Uuid,
    script_name: String,
    target_group_id: Option<Uuid>,
    target_machine_ids: Vec<Uuid>,
    context: String,
    cron: String,
    timezone: String,
    catchup_minutes: i32,
    timeout_secs: i32,
    maintenance_window_id: Option<Uuid>,
    enabled: bool,
    next_run_at: Option<OffsetDateTime>,
    last_run_at: Option<OffsetDateTime>,
    created_by: String,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl TryFrom<TaskRow> for ScheduledTask {
    type Error = Error;

    fn try_from(row: TaskRow) -> Result<Self> {
        let targets = match row.target_group_id {
            Some(group) => ScheduledTargets::Group(GroupId(group)),
            None => ScheduledTargets::Machines(
                row.target_machine_ids.into_iter().map(MachineId).collect(),
            ),
        };
        Ok(Self {
            id: ScheduledTaskId(row.id),
            name: row.name,
            script_id: ScriptId(row.script_id),
            script_name: row.script_name,
            targets,
            context: parse_context(&row.context)?,
            cron: row.cron,
            timezone: row.timezone,
            catchup_minutes: u32::try_from(row.catchup_minutes).unwrap_or(0),
            timeout_secs: u32::try_from(row.timeout_secs).unwrap_or(0),
            maintenance_window_id: row.maintenance_window_id.map(MaintenanceWindowId),
            enabled: row.enabled,
            next_run_at: row.next_run_at,
            last_run_at: row.last_run_at,
            created_by: row.created_by,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

const TASK_COLUMNS: &str = "t.id, t.name, t.script_id, \
     (SELECT s.name FROM rmm.scripts s WHERE s.organization_id = t.organization_id \
      AND s.id = t.script_id) AS script_name, \
     t.target_group_id, t.target_machine_ids, t.context, t.cron, t.timezone, t.catchup_minutes, \
     t.timeout_secs, t.maintenance_window_id, t.enabled, t.next_run_at, t.last_run_at, \
     t.created_by, t.created_at, t.updated_at";

/// Règle validée d'une tâche : récurrence, délais, machines dédoublonnées.
struct Checked {
    name: String,
    machines: Vec<Uuid>,
    next_run_at: Option<OffsetDateTime>,
}

fn check(task: &NewScheduledTask, now: OffsetDateTime) -> Result<Checked> {
    let name = clean_name("nom de la tâche planifiée", &task.name)?;
    let schedule = CronSchedule::parse(&task.cron)?;
    let tz = time_zone(&task.timezone)?;
    let first = schedule.check_period(&tz, now)?;
    if task.catchup_minutes > MAX_CATCHUP_MINUTES {
        return Err(Error::Invalid(format!(
            "délai de rattrapage : de 0 à {MAX_CATCHUP_MINUTES} minutes"
        )));
    }
    if task.timeout_secs == 0 || task.timeout_secs > MAX_TIMEOUT_SECS {
        return Err(Error::Invalid(format!(
            "délai : de 1 à {MAX_TIMEOUT_SECS} secondes"
        )));
    }
    let machines = match &task.targets {
        ScheduledTargets::Group(_) => Vec::new(),
        ScheduledTargets::Machines(machines) => {
            let mut ids: Vec<Uuid> = machines.iter().map(|m| m.0).collect();
            ids.sort_unstable();
            ids.dedup();
            if ids.is_empty() || ids.len() > MAX_MACHINES_PER_JOB {
                return Err(Error::Invalid(format!(
                    "de 1 à {MAX_MACHINES_PER_JOB} machines par tâche"
                )));
            }
            ids
        }
    };
    Ok(Checked {
        name,
        machines,
        next_run_at: task.enabled.then_some(first),
    })
}

fn details(task: &ScheduledTask) -> serde_json::Value {
    let (group_id, machines) = match &task.targets {
        ScheduledTargets::Group(group) => (Some(group.0), 0),
        ScheduledTargets::Machines(machines) => (None, machines.len()),
    };
    json!({
        "name": task.name,
        "script_id": task.script_id,
        "group_id": group_id,
        "machines": machines,
        "context": context_str(task.context),
        "cron": task.cron,
        "timezone": task.timezone,
        "catchup_minutes": task.catchup_minutes,
        "timeout_secs": task.timeout_secs,
        "maintenance_window_id": task.maintenance_window_id,
        "enabled": task.enabled,
        "next_run_at": task.next_run_at,
    })
}

impl Database {
    /// Vérifie que le script, le groupe, la fenêtre et les machines (non retirées) appartiennent à
    /// l'organisation : sinon [`Error::NotFound`].
    async fn check_task_references(
        tx: &mut sqlx::PgConnection,
        scope: &OrgScope,
        task: &NewScheduledTask,
        machines: &[Uuid],
    ) -> Result<()> {
        let org = scope.org_id().as_str();
        let script: Option<sqlx::types::Json<Vec<ParameterSpec>>> = sqlx::query_scalar(
            "SELECT parameters FROM rmm.scripts WHERE organization_id = $1 AND id = $2",
        )
        .bind(org)
        .bind(task.script_id.0)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(parameters) = script else {
            return Err(Error::NotFound);
        };
        scheduled_parameters(&parameters.0).map_err(|reason| Error::Invalid(reason.to_owned()))?;
        if let ScheduledTargets::Group(group) = &task.targets {
            let found: Option<i32> = sqlx::query_scalar(
                "SELECT 1 FROM rmm.machine_groups WHERE organization_id = $1 AND id = $2",
            )
            .bind(org)
            .bind(group.0)
            .fetch_optional(&mut *tx)
            .await?;
            if found.is_none() {
                return Err(Error::NotFound);
            }
        }
        if let Some(window) = task.maintenance_window_id {
            let found: Option<i32> = sqlx::query_scalar(
                "SELECT 1 FROM rmm.maintenance_windows WHERE organization_id = $1 AND id = $2",
            )
            .bind(org)
            .bind(window.0)
            .fetch_optional(&mut *tx)
            .await?;
            if found.is_none() {
                return Err(Error::NotFound);
            }
        }
        if !machines.is_empty() {
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM rmm.machines WHERE organization_id = $1 AND id = ANY($2) \
                 AND deleted_at IS NULL",
            )
            .bind(org)
            .bind(machines)
            .fetch_one(&mut *tx)
            .await?;
            if usize::try_from(count).unwrap_or(0) != machines.len() {
                return Err(Error::NotFound);
            }
        }
        Ok(())
    }

    /// Crée une tâche planifiée (audité `scheduled_task.create`). `now` sert au calcul du premier
    /// passage.
    pub async fn create_scheduled_task(
        &self,
        scope: &OrgScope,
        task: NewScheduledTask,
        now: OffsetDateTime,
    ) -> Result<ScheduledTask> {
        let checked = check(&task, now)?;
        let mut tx = self.begin_write(scope).await?;
        Self::check_task_references(tx.conn(), scope, &task, &checked.machines).await?;
        let group = match &task.targets {
            ScheduledTargets::Group(group) => Some(group.0),
            ScheduledTargets::Machines(_) => None,
        };
        let id = ScheduledTaskId::new_random();
        sqlx::query(
            "INSERT INTO rmm.scheduled_tasks (id, organization_id, name, script_id, \
             target_group_id, target_machine_ids, context, cron, timezone, catchup_minutes, \
             timeout_secs, maintenance_window_id, enabled, next_run_at, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)",
        )
        .bind(id.0)
        .bind(scope.org_id().as_str())
        .bind(&checked.name)
        .bind(task.script_id.0)
        .bind(group)
        .bind(&checked.machines)
        .bind(context_str(task.context))
        .bind(task.cron.trim())
        .bind(&task.timezone)
        .bind(i32::try_from(task.catchup_minutes).unwrap_or(i32::MAX))
        .bind(i32::try_from(task.timeout_secs).unwrap_or(i32::MAX))
        .bind(task.maintenance_window_id.map(|w| w.0))
        .bind(task.enabled)
        .bind(checked.next_run_at)
        .bind(scope.actor().id())
        .execute(tx.conn())
        .await?;
        let created = Self::fetch_task(tx.conn(), scope, id, false).await?;
        tx.commit(
            AuditEvent::new("scheduled_task.create")
                .target("scheduled_task", id)
                .details(details(&created)),
        )
        .await?;
        Ok(created)
    }

    async fn fetch_task(
        conn: &mut sqlx::PgConnection,
        scope: &OrgScope,
        id: ScheduledTaskId,
        lock: bool,
    ) -> Result<ScheduledTask> {
        let row: TaskRow = sqlx::query_as(&format!(
            "SELECT {TASK_COLUMNS} FROM rmm.scheduled_tasks t \
             WHERE t.organization_id = $1 AND t.id = $2{}",
            if lock { " FOR UPDATE" } else { "" }
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(conn)
        .await?
        .ok_or(Error::NotFound)?;
        row.try_into()
    }

    pub async fn get_scheduled_task(
        &self,
        scope: &OrgScope,
        id: ScheduledTaskId,
    ) -> Result<ScheduledTask> {
        let mut conn = self.pool().acquire().await?;
        Self::fetch_task(&mut conn, scope, id, false).await
    }

    /// Tâches de l'organisation, par nom.
    pub async fn list_scheduled_tasks(
        &self,
        scope: &OrgScope,
        page: PageRequest,
    ) -> Result<Page<ScheduledTask>> {
        let rows: Vec<TaskRow> = sqlx::query_as(&format!(
            "SELECT {TASK_COLUMNS} FROM rmm.scheduled_tasks t WHERE t.organization_id = $1 \
             ORDER BY lower(t.name), t.id LIMIT $2 OFFSET $3"
        ))
        .bind(scope.org_id().as_str())
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .fetch_all(self.pool())
        .await?;
        let tasks = rows
            .into_iter()
            .map(ScheduledTask::try_from)
            .collect::<Result<Vec<_>>>()?;
        Ok(page.into_page(tasks))
    }

    /// Modifie une tâche (audité `scheduled_task.update`). Le prochain passage est recalculé depuis
    /// `now` (récurrence, fuseau ou activation ont pu changer).
    pub async fn update_scheduled_task(
        &self,
        scope: &OrgScope,
        id: ScheduledTaskId,
        update: ScheduledTaskUpdate,
        now: OffsetDateTime,
    ) -> Result<ScheduledTask> {
        let mut tx = self.begin_write(scope).await?;
        let current = Self::fetch_task(tx.conn(), scope, id, true).await?;
        let (was_enabled, old_cron, old_timezone, old_next) = (
            current.enabled,
            current.cron.clone(),
            current.timezone.clone(),
            current.next_run_at,
        );
        let task = NewScheduledTask {
            name: update.name.unwrap_or(current.name),
            script_id: update.script_id.unwrap_or(current.script_id),
            targets: update.targets.unwrap_or(current.targets),
            context: update.context.unwrap_or(current.context),
            cron: update.cron.unwrap_or(current.cron),
            timezone: update.timezone.unwrap_or(current.timezone),
            catchup_minutes: update.catchup_minutes.unwrap_or(current.catchup_minutes),
            timeout_secs: update.timeout_secs.unwrap_or(current.timeout_secs),
            maintenance_window_id: update
                .maintenance_window_id
                .unwrap_or(current.maintenance_window_id),
            enabled: update.enabled.unwrap_or(current.enabled),
        };
        let mut checked = check(&task, now)?;
        // Récurrence, fuseau et activation inchangés : le passage prévu reste (même échu et pas
        // encore déclenché), une simple retouche ne fait pas sauter de passage.
        if was_enabled
            && task.enabled
            && task.cron.trim() == old_cron
            && task.timezone == old_timezone
        {
            checked.next_run_at = old_next.or(checked.next_run_at);
        }
        Self::check_task_references(tx.conn(), scope, &task, &checked.machines).await?;
        let group = match &task.targets {
            ScheduledTargets::Group(group) => Some(group.0),
            ScheduledTargets::Machines(_) => None,
        };
        sqlx::query(
            "UPDATE rmm.scheduled_tasks SET name = $3, script_id = $4, target_group_id = $5, \
             target_machine_ids = $6, context = $7, cron = $8, timezone = $9, \
             catchup_minutes = $10, timeout_secs = $11, maintenance_window_id = $12, \
             enabled = $13, next_run_at = $14, updated_at = now() \
             WHERE organization_id = $1 AND id = $2",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(&checked.name)
        .bind(task.script_id.0)
        .bind(group)
        .bind(&checked.machines)
        .bind(context_str(task.context))
        .bind(task.cron.trim())
        .bind(&task.timezone)
        .bind(i32::try_from(task.catchup_minutes).unwrap_or(i32::MAX))
        .bind(i32::try_from(task.timeout_secs).unwrap_or(i32::MAX))
        .bind(task.maintenance_window_id.map(|w| w.0))
        .bind(task.enabled)
        .bind(checked.next_run_at)
        .execute(tx.conn())
        .await?;
        let updated = Self::fetch_task(tx.conn(), scope, id, false).await?;
        tx.commit(
            AuditEvent::new("scheduled_task.update")
                .target("scheduled_task", id)
                .details(details(&updated)),
        )
        .await?;
        Ok(updated)
    }

    /// Supprime une tâche (audité). Ses exécutions restent dans l'historique ; leurs machines encore
    /// en attente d'envoi sont closes ([`TASK_DELETED_REASON`]).
    pub async fn delete_scheduled_task(&self, scope: &OrgScope, id: ScheduledTaskId) -> Result<()> {
        let mut tx = self.begin_write(scope).await?;
        let done =
            sqlx::query("DELETE FROM rmm.scheduled_tasks WHERE organization_id = $1 AND id = $2")
                .bind(scope.org_id().as_str())
                .bind(id.0)
                .execute(tx.conn())
                .await?;
        if done.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        let closed = close_queued(tx.conn(), scope, id, TASK_DELETED_REASON).await?;
        tx.commit(
            AuditEvent::new("scheduled_task.delete")
                .target("scheduled_task", id)
                .details(json!({ "queued_closed": closed })),
        )
        .await
    }

    /// Système (planificateur) : tâches actives dont le passage est échu à `now`, toutes
    /// organisations, du plus ancien au plus récent.
    pub async fn scheduler_due_scheduled_tasks(
        &self,
        now: OffsetDateTime,
    ) -> Result<Vec<(OrgId, ScheduledTaskId)>> {
        let rows: Vec<(String, Uuid)> = sqlx::query_as(
            "SELECT organization_id, id FROM rmm.scheduled_tasks \
             WHERE next_run_at IS NOT NULL AND next_run_at <= $1 ORDER BY next_run_at, id",
        )
        .bind(now)
        .fetch_all(self.pool())
        .await?;
        rows.into_iter()
            .map(|(org, id)| Ok((OrgId::new(org)?, ScheduledTaskId(id))))
            .collect()
    }

    /// Déclenche le passage échu d'une tâche, **une seule fois** : la tâche est verrouillée et son
    /// prochain passage avancé dans la même transaction que la création de l'exécution. Un second
    /// appel concurrent (ou rejoué) trouve le passage déjà avancé et rend `Ok(None)`.
    ///
    /// Le passage est sauté (audité `scheduled_task.skip`) quand la fonctionnalité « scripts » de
    /// l'organisation est coupée, quand le passage a été manqué (serveur arrêté au-delà du délai de
    /// rattrapage) ou quand aucune machine n'est visée.
    pub async fn fire_scheduled_task(
        &self,
        scope: &OrgScope,
        id: ScheduledTaskId,
        now: OffsetDateTime,
    ) -> Result<Option<FireOutcome>> {
        let mut tx = self.begin_write(scope).await?;
        let task = match Self::fetch_task(tx.conn(), scope, id, true).await {
            Ok(task) => task,
            Err(Error::NotFound) => return Ok(None),
            Err(error) => return Err(error),
        };
        let Some(occurrence) = task.next_run_at.filter(|at| *at <= now) else {
            return Ok(None);
        };
        // Prochain passage depuis `now` : un arrêt prolongé ne rejoue pas les passages manqués.
        let next = CronSchedule::parse(&task.cron)?.next_after(&time_zone(&task.timezone)?, now)?;
        let (enabled, next) = match next {
            Some(next) => (true, Some(next)),
            None => (false, None),
        };
        sqlx::query(
            "UPDATE rmm.scheduled_tasks SET next_run_at = $3, enabled = $4, last_run_at = $5 \
             WHERE organization_id = $1 AND id = $2",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(next)
        .bind(enabled)
        .bind(occurrence)
        .execute(tx.conn())
        .await?;

        let skip = |reason: &'static str| {
            AuditEvent::new("scheduled_task.skip")
                .target("scheduled_task", id)
                .details(json!({ "occurrence": occurrence, "reason": reason }))
        };
        let scripts_enabled: Option<bool> =
            sqlx::query_scalar("SELECT scripts FROM rmm.org_features WHERE organization_id = $1")
                .bind(scope.org_id().as_str())
                .fetch_optional(tx.conn())
                .await?;
        if scripts_enabled == Some(false) {
            let reason = "fonctionnalité « scripts » coupée pour l'organisation";
            tx.commit(skip(reason)).await?;
            return Ok(Some(FireOutcome::Skipped(reason)));
        }
        let tolerance =
            time::Duration::minutes(i64::from(task.catchup_minutes).max(FIRE_TOLERANCE_MINUTES));
        if now - occurrence > tolerance {
            let reason = "passage manqué : serveur arrêté au-delà du délai de rattrapage";
            tx.commit(skip(reason)).await?;
            return Ok(Some(FireOutcome::Skipped(reason)));
        }

        // Un passage remplace les attentes du précédent.
        close_queued(tx.conn(), scope, id, SUPERSEDED_REASON).await?;

        let machines: Vec<(Uuid, bool)> = match &task.targets {
            ScheduledTargets::Group(group) => {
                sqlx::query_as(
                    "SELECT id, false FROM rmm.machines WHERE organization_id = $1 \
                     AND group_id = $2 AND disabled_at IS NULL AND deleted_at IS NULL ORDER BY id",
                )
                .bind(scope.org_id().as_str())
                .bind(group.0)
                .fetch_all(tx.conn())
                .await?
            }
            ScheduledTargets::Machines(machines) => {
                let ids: Vec<Uuid> = machines.iter().map(|m| m.0).collect();
                sqlx::query_as(
                    "SELECT id, disabled_at IS NOT NULL FROM rmm.machines \
                     WHERE organization_id = $1 AND id = ANY($2) AND deleted_at IS NULL ORDER BY id",
                )
                .bind(scope.org_id().as_str())
                .bind(&ids)
                .fetch_all(tx.conn())
                .await?
            }
        };
        if machines.is_empty() {
            let reason = "aucune machine active visée";
            tx.commit(skip(reason)).await?;
            return Ok(Some(FireOutcome::Skipped(reason)));
        }

        let (shell, body, declared): (String, String, sqlx::types::Json<Vec<ParameterSpec>>) =
            sqlx::query_as(
                "SELECT shell, body, parameters FROM rmm.scripts \
                 WHERE organization_id = $1 AND id = $2",
            )
            .bind(scope.org_id().as_str())
            .bind(task.script_id.0)
            .fetch_optional(tx.conn())
            .await?
            .ok_or(Error::NotFound)?;
        // Le script a pu changer depuis la planification (#97) : un secret ou un paramètre
        // obligatoire sans défaut fait sauter le passage.
        let parameters = match scheduled_parameters(&declared.0) {
            Ok(parameters) => parameters,
            Err(reason) => {
                tx.commit(skip(reason)).await?;
                return Ok(Some(FireOutcome::Skipped(reason)));
            }
        };
        // Compté depuis le déclenchement (au plus quelques minutes après le passage nominal) : un
        // délai nul sert encore, dans ce même tour, les machines en ligne.
        let catchup_until = now + time::Duration::minutes(i64::from(task.catchup_minutes));
        let job_id = JobId::new_random();
        sqlx::query(
            "INSERT INTO rmm.command_jobs (id, organization_id, author, shell, context, script, \
             script_id, timeout_secs, max_output_bytes, scheduled_task_id, catchup_until, \
             parameters) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
        )
        .bind(job_id.0)
        .bind(scope.org_id().as_str())
        .bind(scope.actor().id())
        .bind(&shell)
        .bind(context_str(task.context))
        .bind(&body)
        .bind(task.script_id.0)
        .bind(i32::try_from(task.timeout_secs).unwrap_or(i32::MAX))
        .bind(i64::try_from(MAX_STORED_OUTPUT_BYTES).unwrap_or(i64::MAX))
        .bind(id.0)
        .bind(catchup_until)
        .bind(sqlx::types::Json(&parameters))
        .execute(tx.conn())
        .await?;
        let active: Vec<Uuid> = machines.iter().filter(|m| !m.1).map(|m| m.0).collect();
        let disabled: Vec<Uuid> = machines.iter().filter(|m| m.1).map(|m| m.0).collect();
        sqlx::query(
            "INSERT INTO rmm.command_results (job_id, machine_id, organization_id, status) \
             SELECT $1, m, $2, 'queued' FROM unnest($3::uuid[]) AS m",
        )
        .bind(job_id.0)
        .bind(scope.org_id().as_str())
        .bind(&active)
        .execute(tx.conn())
        .await?;
        sqlx::query(
            "INSERT INTO rmm.command_results (job_id, machine_id, organization_id, status, \
             failure_reason, finished_at) \
             SELECT $1, m, $2, 'offline', $4, $5 FROM unnest($3::uuid[]) AS m",
        )
        .bind(job_id.0)
        .bind(scope.org_id().as_str())
        .bind(&disabled)
        .bind(MACHINE_DISABLED_REASON)
        .bind(now)
        .execute(tx.conn())
        .await?;
        let queued = u32::try_from(active.len()).unwrap_or(u32::MAX);
        tx.commit(
            AuditEvent::new("scheduled_task.run")
                .target("command_job", job_id)
                .details(json!({
                    "scheduled_task_id": id,
                    "name": task.name,
                    "occurrence": occurrence,
                    "catchup_until": catchup_until,
                    "shell": shell,
                    "context": context_str(task.context),
                    "script_id": task.script_id,
                    "script_sha256": body_digest(&body),
                    // Texte intégral, comme `command.run` : le journal dit ce qui a été exécuté.
                    "script": body,
                    "parameters": parameters,
                    "machines": machines.len(),
                    "queued": queued,
                    "disabled": disabled,
                })),
        )
        .await?;
        Ok(Some(FireOutcome::Fired { job_id, queued }))
    }

    /// Système (planificateur) : organisations qui ont des passages en attente d'envoi.
    pub async fn scheduler_queued_command_orgs(&self) -> Result<Vec<OrgId>> {
        let orgs: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT organization_id FROM rmm.command_results WHERE status = 'queued' \
             ORDER BY organization_id",
        )
        .fetch_all(self.pool())
        .await?;
        orgs.into_iter().map(OrgId::new).collect()
    }

    /// Passages de l'organisation en attente d'envoi, dans leur délai de rattrapage à `now`, sur
    /// des machines encore au parc.
    pub async fn queued_commands(
        &self,
        scope: &OrgScope,
        now: OffsetDateTime,
    ) -> Result<Vec<QueuedCommand>> {
        let rows: Vec<QueuedRow> = sqlx::query_as(
            "SELECT r.job_id, r.machine_id, m.public_key, m.disabled_at, \
                 t.maintenance_window_id, \
                 'command_parameters' = ANY(coalesce(m.capabilities, '{}')) \
                 FROM rmm.command_results r \
                 JOIN rmm.command_jobs j ON j.organization_id = r.organization_id \
                      AND j.id = r.job_id \
                 JOIN rmm.machines m ON m.organization_id = r.organization_id \
                      AND m.id = r.machine_id AND m.deleted_at IS NULL \
                 LEFT JOIN rmm.scheduled_tasks t ON t.organization_id = j.organization_id \
                      AND t.id = j.scheduled_task_id \
                 WHERE r.organization_id = $1 AND r.status = 'queued' AND j.catchup_until >= $2 \
                 ORDER BY j.created_at, r.job_id, r.machine_id",
        )
        .bind(scope.org_id().as_str())
        .bind(now)
        .fetch_all(self.pool())
        .await?;
        rows.into_iter().map(queued_command).collect()
    }

    /// Passages encore en attente d'envoi d'une exécution, sur des machines encore au parc : de
    /// quoi dire au technicien pourquoi chacun attend (machine hors ligne, désactivée, fenêtre de
    /// maintenance fermée). Une exécution d'une autre organisation n'a aucun passage.
    pub async fn job_queued_commands(
        &self,
        scope: &OrgScope,
        job: JobId,
    ) -> Result<Vec<QueuedCommand>> {
        let rows: Vec<QueuedRow> = sqlx::query_as(
            "SELECT r.job_id, r.machine_id, m.public_key, m.disabled_at, \
                 t.maintenance_window_id, \
                 'command_parameters' = ANY(coalesce(m.capabilities, '{}')) \
                 FROM rmm.command_results r \
                 JOIN rmm.command_jobs j ON j.organization_id = r.organization_id \
                      AND j.id = r.job_id \
                 JOIN rmm.machines m ON m.organization_id = r.organization_id \
                      AND m.id = r.machine_id AND m.deleted_at IS NULL \
                 LEFT JOIN rmm.scheduled_tasks t ON t.organization_id = j.organization_id \
                      AND t.id = j.scheduled_task_id \
                 WHERE r.organization_id = $1 AND r.job_id = $2 AND r.status = 'queued' \
                 ORDER BY r.machine_id",
        )
        .bind(scope.org_id().as_str())
        .bind(job.0)
        .fetch_all(self.pool())
        .await?;
        rows.into_iter().map(queued_command).collect()
    }

    /// Réserve un passage en attente pour l'envoyer : `queued` → `pending`, horodaté (le délai de
    /// l'exécution court de là). Rend `false` si un autre passage du planificateur l'a déjà pris,
    /// ou si le délai de rattrapage est passé.
    pub async fn claim_queued_command(
        &self,
        scope: &OrgScope,
        job: JobId,
        machine: MachineId,
        now: OffsetDateTime,
    ) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE rmm.command_results r SET status = 'pending', dispatched_at = $4 \
             FROM rmm.command_jobs j \
             WHERE r.organization_id = $1 AND r.job_id = $2 AND r.machine_id = $3 \
             AND r.status = 'queued' AND j.organization_id = r.organization_id \
             AND j.id = r.job_id AND j.catchup_until >= $4",
        )
        .bind(scope.org_id().as_str())
        .bind(job.0)
        .bind(machine.0)
        .bind(now)
        .execute(self.pool())
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Le passage paramétré ne peut pas partir vers cet agent, qui ignorerait les paramètres (#97) :
    /// résultat en échec ([`PARAMETERS_UNSUPPORTED_REASON`]) au lieu de l'envoyer. Rend `false` si
    /// le passage n'était plus en attente.
    pub async fn fail_queued_command_unsupported(
        &self,
        scope: &OrgScope,
        job: JobId,
        machine: MachineId,
        now: OffsetDateTime,
    ) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE rmm.command_results SET status = 'failed', failure_reason = $4, \
             finished_at = $5 \
             WHERE organization_id = $1 AND job_id = $2 AND machine_id = $3 AND status = 'queued'",
        )
        .bind(scope.org_id().as_str())
        .bind(job.0)
        .bind(machine.0)
        .bind(PARAMETERS_UNSUPPORTED_REASON)
        .bind(now)
        .execute(self.pool())
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// L'ordre réservé n'a pas pu être remis (agent déconnecté entre-temps) : le passage repart en
    /// attente, le délai de rattrapage court toujours.
    pub async fn requeue_command(
        &self,
        scope: &OrgScope,
        job: JobId,
        machine: MachineId,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE rmm.command_results SET status = 'queued', dispatched_at = NULL \
             WHERE organization_id = $1 AND job_id = $2 AND machine_id = $3 AND status = 'pending'",
        )
        .bind(scope.org_id().as_str())
        .bind(job.0)
        .bind(machine.0)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Annulation d'une exécution : ses passages encore en attente d'envoi sont clos `cancelled`
    /// (rien n'a été envoyé, aucun agent à prévenir). Rend leur nombre.
    pub async fn cancel_queued_commands(&self, scope: &OrgScope, job: JobId) -> Result<u32> {
        let done = sqlx::query(
            "UPDATE rmm.command_results SET status = 'cancelled', finished_at = now() \
             WHERE organization_id = $1 AND job_id = $2 AND status = 'queued'",
        )
        .bind(scope.org_id().as_str())
        .bind(job.0)
        .execute(self.pool())
        .await?;
        Ok(u32::try_from(done.rows_affected()).unwrap_or(u32::MAX))
    }

    /// Clôt `offline` ([`CATCHUP_EXPIRED_REASON`]) les passages de l'organisation encore en
    /// attente à la fin de leur délai de rattrapage, ou dont la machine a été retirée du parc. Rend
    /// leur nombre.
    pub async fn expire_queued_commands(
        &self,
        scope: &OrgScope,
        now: OffsetDateTime,
    ) -> Result<u32> {
        let done = sqlx::query(
            "UPDATE rmm.command_results r SET status = 'offline', failure_reason = $3, \
             finished_at = $2 \
             FROM rmm.command_jobs j \
             WHERE r.organization_id = $1 AND j.organization_id = r.organization_id \
             AND j.id = r.job_id AND r.status = 'queued' \
             AND (j.catchup_until IS NULL OR j.catchup_until <= $2 \
                  OR NOT EXISTS (SELECT 1 FROM rmm.machines m WHERE m.id = r.machine_id \
                                 AND m.organization_id = r.organization_id \
                                 AND m.deleted_at IS NULL))",
        )
        .bind(scope.org_id().as_str())
        .bind(now)
        .bind(CATCHUP_EXPIRED_REASON)
        .execute(self.pool())
        .await?;
        Ok(u32::try_from(done.rows_affected()).unwrap_or(u32::MAX))
    }
}

/// Clôt `offline` les passages encore en attente des exécutions de la tâche `task`.
async fn close_queued(
    conn: &mut sqlx::PgConnection,
    scope: &OrgScope,
    task: ScheduledTaskId,
    reason: &str,
) -> Result<u64> {
    let done = sqlx::query(
        "UPDATE rmm.command_results r SET status = 'offline', failure_reason = $3, \
         finished_at = now() \
         FROM rmm.command_jobs j \
         WHERE r.organization_id = $1 AND j.organization_id = r.organization_id \
         AND j.id = r.job_id AND j.scheduled_task_id = $2 AND r.status = 'queued'",
    )
    .bind(scope.org_id().as_str())
    .bind(task.0)
    .bind(reason)
    .execute(conn)
    .await?;
    Ok(done.rows_affected())
}
