//! Relevé quotidien des correctifs Windows (issue #346) : échéances, demandes en cours et échecs,
//! par machine. Le relevé lui-même est enregistré par [`Database::store_pending_updates`], qui
//! efface la demande en cours et l'échec : un relevé manuel repousse donc l'échéance comme les autres.
//!
//! Cloisonnement (C3) : les fonctions `scheduler_*` sont des opérations système, toutes
//! organisations, qui rendent chaque machine avec la sienne ; toutes les autres filtrent par
//! l'organisation de la portée.
//!
//! Aucune écriture d'ici n'est auditée (comme la présence) : seul le relevé abouti l'est.

use std::collections::{HashMap, HashSet};

use rmm_protocol::ids::{AgentId, DeploymentId, RequestId};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::db::Database;
use crate::error::{Error, Result, unexpected};
use crate::ids::MachineId;
use crate::repo::agent_key;
use crate::scope::{OrgId, OrgScope};

/// Âge au-delà duquel un relevé abouti est refait.
pub const UPDATE_SCAN_PERIOD: time::Duration = time::Duration::hours(24);
/// Attente après un échec avant une nouvelle demande : quatre essais par jour au plus.
pub const UPDATE_SCAN_RETRY_DELAY: time::Duration = time::Duration::hours(6);
/// Au-delà, une demande sans réponse est un échec : l'agent cherche 15 minutes au plus, le reste
/// couvre le transport et une reconnexion.
pub const UPDATE_SCAN_ANSWER_DELAY: time::Duration = time::Duration::minutes(20);

/// Échec : aucune réponse de l'agent dans [`UPDATE_SCAN_ANSWER_DELAY`].
pub const SCAN_ERROR_TIMEOUT: &str = "timeout";
/// Échec : erreur de l'agent sans code Windows.
pub const SCAN_ERROR_AGENT: &str = "agent";

/// Machine à relever : active, sous Windows, capable, sans demande ni installation de correctifs en
/// cours, et dont ni le dernier relevé ni le dernier échec n'est récent. Comme pour un relevé manuel,
/// jamais dans une organisation résiliée ou qui a coupé « paquets et correctifs ». `$1` : relevés antérieurs à
/// cet instant échus ; `$2` : de même pour les échecs.
const DUE_SQL: &str = "m.deleted_at IS NULL AND m.disabled_at IS NULL AND m.os_family = 'windows' \
     AND 'windows_update' = ANY(coalesce(m.capabilities, '{}')) \
     AND m.updates_scan_requested_at IS NULL \
     AND (m.updates_scanned_at IS NULL OR m.updates_scanned_at <= $1) \
     AND (m.updates_scan_failed_at IS NULL OR m.updates_scan_failed_at <= $2) \
     AND NOT EXISTS (SELECT 1 FROM rmm.deployment_targets t \
         JOIN rmm.deployments d ON d.organization_id = t.organization_id AND d.id = t.deployment_id \
         WHERE t.organization_id = m.organization_id AND t.machine_id = m.id \
         AND t.status = 'running' AND d.kind = 'windows_updates') \
     AND NOT EXISTS (SELECT 1 FROM rmm.org_features f \
         WHERE f.organization_id = m.organization_id AND NOT f.packages) \
     AND NOT EXISTS (SELECT 1 FROM rmm.organization_contracts c \
         WHERE c.organization_id = m.organization_id)";

/// Machine dont le relevé est échu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueUpdateScan {
    pub org: OrgId,
    pub machine: MachineId,
    pub agent: AgentId,
}

/// Code court d'une erreur d'agent : le code Windows (`code 0x80240022`) si le message en porte un.
/// Le texte n'est pas gardé.
pub fn scan_error_code(message: &str) -> String {
    message
        .split("code 0x")
        .skip(1)
        .find_map(|rest| {
            let hex: String = rest
                .chars()
                .take_while(char::is_ascii_hexdigit)
                .take(9)
                .collect();
            (hex.len() == 8 && hex.chars().any(|c| c != '0'))
                .then(|| format!("0x{}", hex.to_ascii_uppercase()))
        })
        .unwrap_or_else(|| SCAN_ERROR_AGENT.to_owned())
}

impl Database {
    /// Système (planificateur) : machines dont le relevé est échu, toutes organisations, les jamais
    /// interrogées d'abord puis les plus anciennes. Sans limite : c'est la passerelle qui sait
    /// lesquelles sont jointes, une limite ici laisserait les absentes masquer les autres.
    pub async fn scheduler_due_update_scans(
        &self,
        now: OffsetDateTime,
    ) -> Result<Vec<DueUpdateScan>> {
        let rows: Vec<(String, Uuid, Vec<u8>)> = sqlx::query_as(&format!(
            "SELECT m.organization_id, m.id, m.public_key FROM rmm.machines m WHERE {DUE_SQL} \
             ORDER BY GREATEST(m.updates_scanned_at, m.updates_scan_failed_at) NULLS FIRST, m.id"
        ))
        .bind(now - UPDATE_SCAN_PERIOD)
        .bind(now - UPDATE_SCAN_RETRY_DELAY)
        .fetch_all(self.pool())
        .await?;
        rows.into_iter()
            .map(|(org, machine, key)| {
                let key: [u8; 32] = key
                    .as_slice()
                    .try_into()
                    .map_err(|_| unexpected("machines.public_key", "longueur ≠ 32"))?;
                Ok(DueUpdateScan {
                    org: OrgId::new(org)?,
                    machine: MachineId(machine),
                    agent: AgentId::from_public_key(&key),
                })
            })
            .collect()
    }

    /// Système (planificateur) : relevés demandés et sans réponse, par organisation.
    pub async fn scheduler_running_update_scans(&self) -> Result<HashMap<OrgId, u64>> {
        let rows: Vec<(String, i64)> = sqlx::query_as(
            "SELECT organization_id, count(*) FROM rmm.machines \
             WHERE updates_scan_requested_at IS NOT NULL GROUP BY organization_id",
        )
        .fetch_all(self.pool())
        .await?;
        rows.into_iter()
            .map(|(org, count)| Ok((OrgId::new(org)?, u64::try_from(count).unwrap_or(0))))
            .collect()
    }

    /// Système (planificateur) : clôt en échec `timeout` les demandes restées sans réponse au-delà de
    /// [`UPDATE_SCAN_ANSWER_DELAY`], toutes organisations. Rend leur nombre, aucune donnée.
    pub async fn scheduler_expire_update_scans(&self, now: OffsetDateTime) -> Result<u64> {
        let done = sqlx::query(
            "UPDATE rmm.machines SET updates_scan_requested_at = NULL, \
             updates_scan_request_id = NULL, updates_scan_failed_at = $2, updates_scan_error = $3 \
             WHERE updates_scan_requested_at <= $1",
        )
        .bind(now - UPDATE_SCAN_ANSWER_DELAY)
        .bind(now)
        .bind(SCAN_ERROR_TIMEOUT)
        .execute(self.pool())
        .await?;
        Ok(done.rows_affected())
    }

    /// Réserve le relevé d'une machine avant l'envoi, si elle est toujours à relever. Rend `false`
    /// sinon (déjà demandée, relevée, désactivée ou en cours d'installation entre-temps).
    pub async fn claim_update_scan(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        request: RequestId,
        now: OffsetDateTime,
    ) -> Result<bool> {
        let done = sqlx::query(&format!(
            "UPDATE rmm.machines m SET updates_scan_requested_at = $3, updates_scan_request_id = $4 \
             WHERE m.organization_id = $5 AND m.id = $6 AND {DUE_SQL}"
        ))
        .bind(now - UPDATE_SCAN_PERIOD)
        .bind(now - UPDATE_SCAN_RETRY_DELAY)
        .bind(now)
        .bind(request.0)
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .execute(self.pool())
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Rend une demande qui n'est pas partie (agent déconnecté entre-temps) : la machine redevient
    /// due, sans échec.
    pub async fn release_update_scan(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        request: RequestId,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE rmm.machines SET updates_scan_requested_at = NULL, \
             updates_scan_request_id = NULL \
             WHERE organization_id = $1 AND id = $2 AND updates_scan_request_id = $3",
        )
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .bind(request.0)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Réserve un relevé demandé par un technicien, sans condition d'échéance : le planificateur
    /// n'en lance pas un second, et une installation de correctifs attend sa fin.
    pub async fn reserve_manual_update_scan(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        request: RequestId,
        now: OffsetDateTime,
    ) -> Result<()> {
        let done = sqlx::query(
            "UPDATE rmm.machines SET updates_scan_requested_at = $3, updates_scan_request_id = $4 \
             WHERE organization_id = $1 AND id = $2 AND deleted_at IS NULL",
        )
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .bind(now)
        .bind(request.0)
        .execute(self.pool())
        .await?;
        if done.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// Date de la demande `request` si c'est toujours celle en cours sur la machine : de quoi
    /// reconnaître une réponse arrivée dans une autre session de l'agent (garde de l'agent si la
    /// portée est la sienne).
    pub async fn update_scan_requested_at(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        request: RequestId,
    ) -> Result<Option<OffsetDateTime>> {
        let at = sqlx::query_scalar(
            "SELECT updates_scan_requested_at FROM rmm.machines \
             WHERE organization_id = $1 AND id = $2 AND updates_scan_request_id = $3 \
             AND deleted_at IS NULL AND updates_scan_requested_at IS NOT NULL \
             AND ($4::bytea IS NULL OR agent_id = $4)",
        )
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .bind(request.0)
        .bind(agent_key(scope))
        .fetch_optional(self.pool())
        .await?;
        Ok(at)
    }

    /// Une installation de correctifs vient de finir sur la machine : la recherche en cours, qui a
    /// pu commencer avant, est périmée. La demande est oubliée sans échec, la machine redevient due.
    /// `deployment` : seulement si ce déploiement est bien un déploiement de correctifs de cette
    /// machine (le refus d'un paquet ne dit rien des correctifs). Rend `true` s'il y a lieu
    /// d'écarter les recherches antérieures.
    pub async fn drop_outdated_update_scan(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        deployment: DeploymentId,
    ) -> Result<bool> {
        let concerned: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM rmm.deployment_targets t \
             JOIN rmm.deployments d ON d.organization_id = t.organization_id \
                  AND d.id = t.deployment_id \
             WHERE t.organization_id = $1 AND t.machine_id = $2 AND t.deployment_id = $3 \
             AND d.kind = 'windows_updates')",
        )
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .bind(deployment.0)
        .fetch_one(self.pool())
        .await?;
        if concerned {
            sqlx::query(
                "UPDATE rmm.machines SET updates_scan_requested_at = NULL, \
                 updates_scan_request_id = NULL \
                 WHERE organization_id = $1 AND id = $2 AND ($3::bytea IS NULL OR agent_id = $3)",
            )
            .bind(scope.org_id().as_str())
            .bind(machine.0)
            .bind(agent_key(scope))
            .execute(self.pool())
            .await?;
        }
        Ok(concerned)
    }

    /// Enregistre l'échec du relevé `request`, s'il est toujours celui en cours : l'erreur d'une
    /// autre requête de l'agent n'est pas la sienne. Rend `true` si l'échec a été enregistré.
    pub async fn fail_update_scan(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        request: RequestId,
        error: &str,
        now: OffsetDateTime,
    ) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE rmm.machines SET updates_scan_failed_at = $4, updates_scan_error = $5, \
             updates_scan_requested_at = NULL, updates_scan_request_id = NULL \
             WHERE organization_id = $1 AND id = $2 AND deleted_at IS NULL \
             AND updates_scan_request_id = $3",
        )
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .bind(request.0)
        .bind(now)
        .bind(error)
        .execute(self.pool())
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Machines de l'organisation dont un relevé, quotidien ou manuel, est en cours : une
    /// installation de correctifs y attend sa fin.
    pub async fn machines_scanning_updates(&self, scope: &OrgScope) -> Result<HashSet<MachineId>> {
        let ids: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM rmm.machines \
             WHERE organization_id = $1 AND updates_scan_requested_at IS NOT NULL",
        )
        .bind(scope.org_id().as_str())
        .fetch_all(self.pool())
        .await?;
        Ok(ids.into_iter().map(MachineId).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seul_le_code_windows_d_une_erreur_est_garde() {
        assert_eq!(
            scan_error_code("IUpdateSearcher::Search : refusé (code 0x8024402c) sur PC-42"),
            "0x8024402C"
        );
        for other in [
            "recherche des correctifs : délai dépassé",
            "code 0x00000000",
            "code 0x8024",
            "code 0x8024402C1",
            "",
        ] {
            assert_eq!(scan_error_code(other), SCAN_ERROR_AGENT, "{other}");
        }
    }
}
