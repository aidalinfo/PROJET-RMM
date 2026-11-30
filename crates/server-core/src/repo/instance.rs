//! État de l'instance pour l'écran « Serveur » de la console (lot 11, maquette §3.9).
//!
//! Lecture **transverse aux organisations**, réservée à l'[`InstanceAuditor`] (administrateur de
//! l'instance, vérifié par la couche API) : aucune [`crate::OrgScope`] n'y mène. Elle ne rend que
//! des **agrégats** (comptes, tailles, versions) : ni identifiant, ni nom de machine, ni
//! organisation nommée. Ce n'est pas de la supervision (N1) : une photographie à la demande, sans
//! historique ni seuil d'alerte.
//!
//! Les sauvegardes sont faites sur l'hôte par `deploy/backup/sauvegarder.sh`, qui les déclare au
//! serveur (`rmm-server record-backup`) : elles entrent au journal de l'instance
//! (`instance.backup`), d'où l'écran lit la dernière. Sans déclaration, « aucune sauvegarde
//! enregistrée » : le serveur n'invente pas de date.

use serde_json::{Value, json};
use time::OffsetDateTime;

use crate::audit::{AuditEvent, InstanceAuditor};
use crate::db::Database;
use crate::error::{Error, Result};
use crate::scope::Actor;

/// Action du journal de l'instance qui enregistre une sauvegarde réussie.
pub const BACKUP_ACTION: &str = "instance.backup";

/// Nombre maximal de versions d'agent distinctes rendues (les plus répandues).
const MAX_AGENT_VERSIONS: i64 = 20;

/// Comptes des machines du parc (hors machines retirées).
#[derive(Debug, Clone, Default, PartialEq, Eq, sqlx::FromRow)]
pub struct MachineCounts {
    pub total: i64,
    /// En ligne et non désactivées.
    pub online: i64,
    pub disabled: i64,
    pub enrolled_last_24h: i64,
    pub seen_last_24h: i64,
    /// Organisations qui ont au moins une machine.
    pub organizations: i64,
}

/// Machines par famille de système (`None` : système pas encore annoncé).
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct OsCount {
    pub os_family: Option<String>,
    pub total: i64,
    pub online: i64,
}

/// Machines par version d'agent.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct AgentVersionCount {
    pub version: String,
    pub total: i64,
    pub online: i64,
}

/// Dernière version d'agent publiée (binaire actif) pour un système et une architecture.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct LatestRelease {
    pub os_family: String,
    pub arch: String,
    pub version: String,
    pub published_at: OffsetDateTime,
}

/// Travail en cours sur le parc.
#[derive(Debug, Clone, Default, PartialEq, Eq, sqlx::FromRow)]
pub struct Activity {
    /// Déploiements planifiés ou en cours.
    pub deployments_active: i64,
    pub campaigns_running: i64,
    /// Résultats d'exécution de commande en attente ou en cours.
    pub executions_running: i64,
    /// Ordres d'exécution créés dans les dernières 24 heures.
    pub executions_last_24h: i64,
}

/// Volume déclaré du dépôt des binaires (somme des tailles des versions actives ; un même fichier
/// partagé par empreinte est compté à chaque version).
#[derive(Debug, Clone, Default, PartialEq, Eq, sqlx::FromRow)]
pub struct StorageUsage {
    pub package_files: i64,
    pub package_bytes: i64,
    pub agent_release_files: i64,
    pub agent_release_bytes: i64,
}

/// Base PostgreSQL.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct DatabaseInfo {
    pub server_version: String,
    pub size_bytes: i64,
    pub migrations_applied: i64,
    pub last_migration_version: Option<i64>,
    pub last_migration_at: Option<OffsetDateTime>,
}

/// Dernière sauvegarde déclarée.
#[derive(Debug, Clone, PartialEq)]
pub struct BackupInfo {
    pub completed_at: OffsetDateTime,
    /// Détails déclarés par le script (`name`, `size_bytes`, `packages`, `server_version`).
    pub details: Value,
}

/// Photographie de l'instance.
#[derive(Debug, Clone, PartialEq)]
pub struct InstanceSnapshot {
    pub machines: MachineCounts,
    pub by_os: Vec<OsCount>,
    pub by_agent_version: Vec<AgentVersionCount>,
    pub latest_releases: Vec<LatestRelease>,
    /// Machines dont la version d'agent diffère de la dernière publiée pour leur système et leur
    /// architecture (les machines sans version publiée correspondante ne comptent pas).
    pub outdated_agents: i64,
    pub activity: Activity,
    pub storage: StorageUsage,
    pub database: DatabaseInfo,
    pub last_backup: Option<BackupInfo>,
    pub backups_last_30_days: i64,
}

/// Sauvegarde à enregistrer (déclarée par le script de sauvegarde, par la CLI du serveur).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupRecord {
    /// Nom du répertoire de la sauvegarde (`rmm-AAAAMMJJThhmmssZ`).
    pub name: String,
    pub size_bytes: Option<u64>,
    /// Nombre de fichiers du dépôt de paquets sauvegardés.
    pub packages: Option<u64>,
}

impl BackupRecord {
    /// Refuse un nom vide, trop long ou hors de `[A-Za-z0-9._:-]` (il est affiché par la console).
    pub fn validate(&self) -> Result<()> {
        let valid = !self.name.is_empty()
            && self.name.len() <= 100
            && self
                .name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b));
        if valid {
            Ok(())
        } else {
            Err(Error::Invalid(
                "nom de sauvegarde invalide : [A-Za-z0-9._:-], 100 caractères au plus".into(),
            ))
        }
    }
}

const LATEST_RELEASES: &str = "SELECT DISTINCT ON (os_family, arch) os_family, arch, version, published_at \
     FROM rmm.agent_releases WHERE retired_at IS NULL AND kind = 'binary' \
     ORDER BY os_family, arch, published_at DESC, id";

impl Database {
    /// Photographie de l'instance (administrateur de l'instance).
    pub async fn instance_snapshot(&self, _auditor: &InstanceAuditor) -> Result<InstanceSnapshot> {
        let machines: MachineCounts = sqlx::query_as(
            "SELECT count(*) AS total, \
             count(*) FILTER (WHERE status = 'online' AND disabled_at IS NULL) AS online, \
             count(*) FILTER (WHERE disabled_at IS NOT NULL) AS disabled, \
             count(*) FILTER (WHERE enrolled_at > now() - interval '24 hours') AS enrolled_last_24h, \
             count(*) FILTER (WHERE last_seen_at > now() - interval '24 hours') AS seen_last_24h, \
             count(DISTINCT organization_id) AS organizations \
             FROM rmm.machines WHERE deleted_at IS NULL",
        )
        .fetch_one(self.pool())
        .await?;
        let by_os: Vec<OsCount> = sqlx::query_as(
            "SELECT os_family, count(*) AS total, \
             count(*) FILTER (WHERE status = 'online' AND disabled_at IS NULL) AS online \
             FROM rmm.machines WHERE deleted_at IS NULL \
             GROUP BY os_family ORDER BY total DESC, os_family",
        )
        .fetch_all(self.pool())
        .await?;
        let by_agent_version: Vec<AgentVersionCount> = sqlx::query_as(
            "SELECT agent_version AS version, count(*) AS total, \
             count(*) FILTER (WHERE status = 'online' AND disabled_at IS NULL) AS online \
             FROM rmm.machines WHERE deleted_at IS NULL \
             GROUP BY agent_version ORDER BY total DESC, agent_version LIMIT $1",
        )
        .bind(MAX_AGENT_VERSIONS)
        .fetch_all(self.pool())
        .await?;
        let latest_releases: Vec<LatestRelease> = sqlx::query_as(LATEST_RELEASES)
            .fetch_all(self.pool())
            .await?;
        let outdated_agents: i64 = sqlx::query_scalar(&format!(
            "WITH latest AS ({LATEST_RELEASES}) SELECT count(*) FROM rmm.machines m \
             JOIN latest l ON l.os_family = m.os_family AND l.arch = m.arch \
             WHERE m.deleted_at IS NULL AND m.agent_version <> l.version"
        ))
        .fetch_one(self.pool())
        .await?;
        let activity: Activity = sqlx::query_as(
            "SELECT \
             (SELECT count(*) FROM rmm.deployments WHERE status IN ('scheduled', 'running')) \
               AS deployments_active, \
             (SELECT count(*) FROM rmm.agent_update_campaigns WHERE status = 'running') \
               AS campaigns_running, \
             (SELECT count(*) FROM rmm.command_results WHERE status IN ('pending', 'running')) \
               AS executions_running, \
             (SELECT count(*) FROM rmm.command_jobs WHERE created_at > now() - interval '24 hours') \
               AS executions_last_24h",
        )
        .fetch_one(self.pool())
        .await?;
        let storage: StorageUsage = sqlx::query_as(
            "SELECT \
             (SELECT count(*) FROM rmm.package_versions \
               WHERE retired_at IS NULL AND size_bytes IS NOT NULL) AS package_files, \
             (SELECT coalesce(sum(size_bytes), 0)::bigint FROM rmm.package_versions \
               WHERE retired_at IS NULL) AS package_bytes, \
             (SELECT count(*) FROM rmm.agent_releases WHERE retired_at IS NULL) \
               AS agent_release_files, \
             (SELECT coalesce(sum(size_bytes), 0)::bigint FROM rmm.agent_releases \
               WHERE retired_at IS NULL) AS agent_release_bytes",
        )
        .fetch_one(self.pool())
        .await?;
        let database: DatabaseInfo = sqlx::query_as(
            "SELECT current_setting('server_version') AS server_version, \
             pg_database_size(current_database())::bigint AS size_bytes, \
             (SELECT count(*) FROM rmm._sqlx_migrations WHERE success) AS migrations_applied, \
             (SELECT max(version) FROM rmm._sqlx_migrations WHERE success) \
               AS last_migration_version, \
             (SELECT max(installed_on) FROM rmm._sqlx_migrations WHERE success) \
               AS last_migration_at",
        )
        .fetch_one(self.pool())
        .await?;
        let last_backup: Option<(OffsetDateTime, Value)> = sqlx::query_as(
            "SELECT occurred_at, details FROM rmm.instance_audit_log \
             WHERE action = $1 AND outcome = 'success' \
             ORDER BY occurred_at DESC, id DESC LIMIT 1",
        )
        .bind(BACKUP_ACTION)
        .fetch_optional(self.pool())
        .await?;
        let backups_last_30_days: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM rmm.instance_audit_log \
             WHERE action = $1 AND outcome = 'success' \
             AND occurred_at > now() - interval '30 days'",
        )
        .bind(BACKUP_ACTION)
        .fetch_one(self.pool())
        .await?;
        Ok(InstanceSnapshot {
            machines,
            by_os,
            by_agent_version,
            latest_releases,
            outdated_agents,
            activity,
            storage,
            database,
            last_backup: last_backup.map(|(completed_at, details)| BackupInfo {
                completed_at,
                details,
            }),
            backups_last_30_days,
        })
    }

    /// Enregistre une sauvegarde réussie au journal de l'instance (`instance.backup`). Appelée par
    /// la CLI du serveur, exécutée sur l'hôte par le script de sauvegarde : jamais par le réseau.
    pub async fn record_backup(&self, record: &BackupRecord, server_version: &str) -> Result<()> {
        record.validate()?;
        self.record_instance_audit(
            &Actor::System("backup"),
            None,
            AuditEvent::new(BACKUP_ACTION)
                .target("backup", &record.name)
                .details(json!({
                    "name": record.name,
                    "size_bytes": record.size_bytes,
                    "packages": record.packages,
                    "server_version": server_version,
                })),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(name: &str) -> BackupRecord {
        BackupRecord {
            name: name.to_owned(),
            size_bytes: Some(1),
            packages: None,
        }
    }

    #[test]
    fn le_nom_d_une_sauvegarde_est_borne() {
        assert!(record("rmm-20261130T142058Z").validate().is_ok());
        assert!(record("rmm-2026-11-30T14:20:58Z.v2").validate().is_ok());
        for bad in ["", "a b", "../etc", "rmm-<script>", "é", &"x".repeat(101)] {
            assert!(record(bad).validate().is_err(), "{bad:?}");
        }
    }
}
