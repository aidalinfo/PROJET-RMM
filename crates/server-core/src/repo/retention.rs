//! Rétention de l'historique d'exécution (issue #92, S8) : exécutions de commandes et déploiements
//! **terminés**, avec leurs résultats, cibles et journaux, supprimés passé la rétention de l'audit
//! (`RMM_AUDIT_RETENTION_DAYS`, décision du commanditaire du 2026-12-07). Toute table alimentée par
//! une action répétable a ainsi une borne dans le temps. L'audit `command.run` garde le script et
//! son empreinte jusqu'à sa propre purge, sous la même rétention.
//!
//! Maintenance système, toutes organisations : appelée par le planificateur seulement.

use crate::db::Database;
use crate::error::Result;

/// Lignes supprimées par lot : une purge de rattrapage ne tient pas de verrous longtemps.
const BATCH: i64 = 1000;

/// Bilan de [`Database::purge_history_older_than`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HistoryPurge {
    /// Exécutions supprimées, avec leurs résultats (sorties comprises).
    pub command_jobs: u64,
    /// Déploiements supprimés, avec leurs cibles et leur journal.
    pub deployments: u64,
}

impl Database {
    /// Supprime les exécutions créées il y a plus de `retention_days` jours dont aucune machine
    /// n'est encore en attente ni en cours, et les déploiements achevés ou annulés depuis plus de
    /// `retention_days` jours sans installation encore en cours. Les résultats, cibles et journaux
    /// suivent par cascade.
    pub async fn purge_history_older_than(&self, retention_days: u32) -> Result<HistoryPurge> {
        let days = i32::try_from(retention_days).unwrap_or(i32::MAX);
        let command_jobs = self
            .delete_in_batches(
                "DELETE FROM rmm.command_jobs WHERE (organization_id, id) IN ( \
                   SELECT j.organization_id, j.id FROM rmm.command_jobs j \
                   WHERE j.created_at < now() - make_interval(days => $1) \
                   AND NOT EXISTS (SELECT 1 FROM rmm.command_results r \
                     WHERE r.organization_id = j.organization_id AND r.job_id = j.id \
                     AND r.status IN ('queued', 'pending', 'running')) \
                   LIMIT $2)",
                days,
            )
            .await?;
        let deployments = self
            .delete_in_batches(
                "DELETE FROM rmm.deployments WHERE (organization_id, id) IN ( \
                   SELECT d.organization_id, d.id FROM rmm.deployments d \
                   WHERE d.status IN ('completed', 'cancelled') \
                   AND coalesce(d.finished_at, d.created_at) < now() - make_interval(days => $1) \
                   AND NOT EXISTS (SELECT 1 FROM rmm.deployment_targets t \
                     WHERE t.organization_id = d.organization_id AND t.deployment_id = d.id \
                     AND t.status = 'running') \
                   LIMIT $2)",
                days,
            )
            .await?;
        tracing::info!(
            retention_days,
            command_jobs,
            deployments,
            "purge de l'historique d'exécution"
        );
        Ok(HistoryPurge {
            command_jobs,
            deployments,
        })
    }

    /// Rejoue `statement` (paramètres : jours, taille du lot) jusqu'à ce qu'un lot soit incomplet.
    async fn delete_in_batches(&self, statement: &str, days: i32) -> Result<u64> {
        let mut deleted = 0;
        loop {
            let done = sqlx::query(statement)
                .bind(days)
                .bind(BATCH)
                .execute(self.pool())
                .await?
                .rows_affected();
            deleted += done;
            if done < u64::try_from(BATCH).unwrap_or(u64::MAX) {
                return Ok(deleted);
            }
        }
    }
}
