//! État de l'instance pour l'écran « Serveur » de la console (lot 11, maquette §3.9).
//!
//! Lecture seule, réservée à l'**administrateur de l'instance** (rôle global) : tout rôle
//! d'organisation, propriétaire compris, reçoit 403 (refus audité dans son organisation). La
//! réponse ne contient que des agrégats de l'instance. Ce n'est pas de la supervision (N1) : ni
//! historique, ni seuil, ni alerte ; la collecte continue reste à Prometheus
//! (docs/exploitation/observabilite.md).

use axum::Json;
use rmm_server_core::{Database, InstanceAuditor, metrics};
use time::OffsetDateTime;

use crate::auth::{Need, need};
use crate::dto_instance::{
    ActivityDto, AgentPlaneDto, BackupDto, DatabaseDto, InstanceStatusDto, ServerInfoDto,
    SessionsDto, StorageDto,
};
use crate::error::{ApiError, ErrorBody};
use crate::state::ApiState;

fn int(value: impl TryInto<i64>) -> i64 {
    value.try_into().unwrap_or(i64::MAX)
}

/// État de l'instance : version et disponibilité du serveur, certificat du plan agent, parc,
/// sessions, activité, dépôt des binaires, base de données et dernière sauvegarde.
#[utoipa::path(
    get,
    path = "/instance/status",
    tag = "instance",
    responses(
        (status = 200, body = InstanceStatusDto),
        (status = 403, body = ErrorBody)
    )
)]
pub(crate) async fn get_instance_status(
    Need(ctx, _): Need<need::Authenticated>,
    state: axum::extract::State<ApiState>,
) -> Result<Json<InstanceStatusDto>, ApiError> {
    ctx.require_instance_admin(&state).await?;
    let auditor = InstanceAuditor::from_verified_global_role(ctx.global_role)
        .ok_or_else(ApiError::forbidden)?;
    let snapshot = state.db().instance_snapshot(&auditor).await?;
    let config = state.config();
    let now = OffsetDateTime::now_utc();
    let started_at = config.started_at.map(OffsetDateTime::from);
    let (pool_open, pool_idle, pool_max) = state.db().pool_stats();
    let packages = state.packages();
    Ok(Json(InstanceStatusDto {
        generated_at: now,
        server: ServerInfoDto {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            started_at,
            uptime_seconds: started_at.map(|started| (now - started).whole_seconds().max(0)),
            metrics_enabled: config.metrics_enabled,
        },
        agent_plane: AgentPlaneDto {
            url: config.agent_url.clone(),
            certificate_sha256: config.server_cert_fingerprint.clone(),
            certificate_not_before: config.server_cert_validity.map(|v| v.not_before),
            certificate_not_after: config.server_cert_validity.map(|v| v.not_after),
            certificate_provided: config.server_cert_provided,
            agents_connected: metrics::AGENTS_CONNECTED.total(),
        },
        machines: snapshot.machines.into(),
        machines_by_os: snapshot.by_os.into_iter().map(Into::into).collect(),
        agent_versions: snapshot
            .by_agent_version
            .into_iter()
            .map(Into::into)
            .collect(),
        latest_agent_releases: snapshot
            .latest_releases
            .into_iter()
            .map(Into::into)
            .collect(),
        outdated_agents: snapshot.outdated_agents,
        sessions: SessionsDto {
            terminal: metrics::RELAY_SESSIONS_ACTIVE.get(&["terminal"]),
            desktop: metrics::RELAY_SESSIONS_ACTIVE.get(&["desktop"]),
            files: metrics::RELAY_SESSIONS_ACTIVE.get(&["files"]),
            viewers: metrics::RELAY_VIEWERS_ACTIVE.total(),
        },
        activity: ActivityDto {
            deployments_active: snapshot.activity.deployments_active,
            installs_running: metrics::DEPLOY_INSTALLS_RUNNING.get(&[]),
            campaigns_running: snapshot.activity.campaigns_running,
            executions_running: snapshot.activity.executions_running,
            executions_last_24h: snapshot.activity.executions_last_24h,
        },
        storage: StorageDto {
            configured: packages.is_some(),
            max_file_bytes: packages.map(|p| p.max_file_bytes),
            org_quota_bytes: packages.map(|p| p.quota_bytes),
            package_files: snapshot.storage.package_files,
            package_bytes: snapshot.storage.package_bytes,
            agent_release_files: snapshot.storage.agent_release_files,
            agent_release_bytes: snapshot.storage.agent_release_bytes,
        },
        database: DatabaseDto {
            server_version: snapshot.database.server_version,
            size_bytes: snapshot.database.size_bytes,
            migrations_applied: snapshot.database.migrations_applied,
            migrations_embedded: int(Database::embedded_migration_versions().len()),
            last_migration_version: snapshot.database.last_migration_version,
            last_migration_at: snapshot.database.last_migration_at,
            pool_open: int(pool_open),
            pool_idle: int(pool_idle),
            pool_max: int(pool_max),
        },
        backup: BackupDto {
            last: snapshot.last_backup.map(Into::into),
            last_30_days: snapshot.backups_last_30_days,
        },
    }))
}
