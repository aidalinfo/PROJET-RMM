//! Tâches planifiées (issue #98, ADR 0029) : scripts de la bibliothèque lancés à intervalle
//! régulier.
//!
//! Un passage, dans le même tour que les déploiements, toutes organisations :
//!
//! 1. déclenche les tâches échues ([`Database::fire_scheduled_task`]) : une exécution ordinaire
//!    dont chaque machine est `queued`, prochain passage avancé dans la même transaction (jamais
//!    deux exécutions pour un même passage, même si deux tours se croisent) ;
//! 2. envoie l'ordre `RunCommand` aux machines en attente **jointes** (agent connecté, machine
//!    active), fenêtre de maintenance de la tâche ouverte s'il y en a une : le résultat passe
//!    `pending` avant l'envoi ([`Database::claim_queued_command`]) ; un envoi refusé le remet en
//!    attente ;
//! 3. clôt `offline` les attentes arrivées au bout du délai de rattrapage.
//!
//! La suite (sortie, fin, échéance du délai) est celle de toute exécution : enregistrée par la
//! passerelle, close par [`Database::expire_overdue_commands`].
//!
//! [`Database::fire_scheduled_task`]: rmm_server_core::Database::fire_scheduled_task
//! [`Database::claim_queued_command`]: rmm_server_core::Database::claim_queued_command
//! [`Database::expire_overdue_commands`]: rmm_server_core::Database::expire_overdue_commands

use std::collections::HashMap;

use rmm_protocol::command::{ParameterValue, RunCommand, ScriptParameter};
use rmm_protocol::messages::ServerMessage;
use rmm_server_core::repo::scheduled_tasks::{FireOutcome, QueuedCommand};
use rmm_server_core::{AgentHub, Database, Error, MaintenanceWindowId, OrgScope};
use time::OffsetDateTime;

/// Acteur des passages planifiés (auteur des exécutions : `system:scheduled_task`).
pub const ACTOR: &str = "scheduled_task";

/// Bilan d'un passage sur les tâches planifiées.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScheduledReport {
    /// Passages déclenchés (exécutions créées).
    pub fired: u32,
    /// Passages sautés (fonctionnalité coupée, passage manqué, aucune machine).
    pub skipped: u32,
    /// Ordres `RunCommand` remis.
    pub dispatched: u32,
    /// Ordres non remis (agent déconnecté entre-temps) : machines remises en attente.
    pub send_failed: u32,
    /// Attentes closes hors ligne à la fin du délai de rattrapage.
    pub expired: u32,
    /// Passages paramétrés refusés à un agent qui ne sait pas recevoir de paramètres (#97).
    pub unsupported: u32,
    /// Tâches ou organisations dont le passage a échoué (journalisé).
    pub errors: u32,
}

/// Un passage sur toutes les tâches planifiées.
pub async fn tick(
    db: &Database,
    hub: &dyn AgentHub,
    now: OffsetDateTime,
) -> Result<ScheduledReport, Error> {
    let mut report = ScheduledReport::default();
    for (org, id) in db.scheduler_due_scheduled_tasks(now).await? {
        let scope = OrgScope::system_for(org, ACTOR);
        match db.fire_scheduled_task(&scope, id, now).await {
            Ok(Some(FireOutcome::Fired { .. })) => report.fired += 1,
            Ok(Some(FireOutcome::Skipped(reason))) => {
                tracing::info!(scheduled_task_id = %id, reason, "passage planifié sauté");
                report.skipped += 1;
            }
            // Déjà déclenché par un tour concurrent.
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(scheduled_task_id = %id, %error, "passage planifié en échec");
                report.errors += 1;
            }
        }
    }
    for org in db.scheduler_queued_command_orgs().await? {
        let scope = OrgScope::system_for(org, ACTOR);
        if let Err(error) = dispatch_org(db, hub, &scope, now, &mut report).await {
            tracing::warn!(%error, "envoi des passages planifiés en échec");
            report.errors += 1;
        }
        match db.expire_queued_commands(&scope, now).await {
            Ok(expired) => report.expired += expired,
            Err(error) => {
                tracing::warn!(%error, "attentes des passages planifiés non closes");
                report.errors += 1;
            }
        }
    }
    Ok(report)
}

/// Envoie les passages en attente d'une organisation aux machines jointes.
async fn dispatch_org(
    db: &Database,
    hub: &dyn AgentHub,
    scope: &OrgScope,
    now: OffsetDateTime,
    report: &mut ScheduledReport,
) -> Result<(), Error> {
    let queued = db.queued_commands(scope, now).await?;
    let mut windows: HashMap<MaintenanceWindowId, bool> = HashMap::new();
    let mut orders: HashMap<rmm_protocol::ids::JobId, RunCommand> = HashMap::new();
    for QueuedCommand {
        job_id,
        machine_id,
        agent_id,
        disabled,
        maintenance_window_id,
        supports_parameters,
    } in queued
    {
        if disabled || !hub.is_online(&agent_id) {
            continue;
        }
        if let Some(window) = maintenance_window_id {
            let open = match windows.get(&window) {
                Some(open) => *open,
                None => {
                    let open = match db.get_maintenance_window(scope, window).await {
                        Ok(found) => found.rule.open_at(now)?.is_some(),
                        // Fenêtre retirée entre-temps : plus de contrainte.
                        Err(Error::NotFound) => true,
                        Err(error) => return Err(error),
                    };
                    windows.insert(window, open);
                    open
                }
            };
            if !open {
                continue;
            }
        }
        let order = match orders.get(&job_id) {
            Some(order) => order.clone(),
            None => {
                let job = db.get_command_job(scope, job_id).await?;
                let order = RunCommand {
                    job_id: job.id,
                    shell: job.shell,
                    context: job.context,
                    script: job.script,
                    timeout_secs: job.timeout_secs,
                    max_output_bytes: job.max_output_bytes,
                    // Valeurs par défaut du script, jamais secrètes (#97).
                    parameters: job
                        .parameters
                        .into_iter()
                        .filter_map(|parameter| {
                            parameter.value.map(|value| ScriptParameter {
                                name: parameter.name,
                                value: ParameterValue::new(value),
                            })
                        })
                        .collect(),
                };
                orders.insert(job_id, order.clone());
                order
            }
        };
        // Un agent qui ignorerait les paramètres ne reçoit pas l'ordre (#97) : résultat en échec.
        if !order.parameters.is_empty() && !supports_parameters {
            if db
                .fail_queued_command_unsupported(scope, job_id, machine_id, now)
                .await?
            {
                tracing::info!(%machine_id, "passage paramétré refusé : agent trop ancien");
                report.unsupported += 1;
            }
            continue;
        }
        if !db
            .claim_queued_command(scope, job_id, machine_id, now)
            .await?
        {
            continue;
        }
        match hub.send(&agent_id, ServerMessage::RunCommand(order)) {
            Ok(()) => report.dispatched += 1,
            Err(error) => {
                tracing::info!(%machine_id, %error, "passage planifié non remis : remis en attente");
                report.send_failed += 1;
                db.requeue_command(scope, job_id, machine_id).await?;
            }
        }
    }
    Ok(())
}
