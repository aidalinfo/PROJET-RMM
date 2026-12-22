//! Correctifs Windows en attente, par machine (lot 5 critère 4) : dernier relevé rapporté par
//! l'agent (`ListWindowsUpdates`), remplacé en entier à chaque relevé.

use rmm_protocol::package::WindowsUpdate;
use serde_json::json;
use time::OffsetDateTime;

use crate::audit::AuditEvent;
use crate::db::Database;
use crate::error::{Error, Result};
use crate::ids::MachineId;
use crate::repo::agent_key;
use crate::scope::OrgScope;

/// Nombre maximal de correctifs conservés par relevé.
pub const MAX_UPDATES_PER_MACHINE: usize = 1_000;

/// Relevé des correctifs en attente d'une machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingUpdates {
    pub machine_id: MachineId,
    /// Date du relevé ; `None` si la machine n'a jamais été interrogée.
    pub collected_at: Option<OffsetDateTime>,
    /// Dernier échec depuis ce relevé : date et code court ([`crate::repo::update_scans`]).
    pub last_failure: Option<(OffsetDateTime, String)>,
    pub updates: Vec<WindowsUpdate>,
}

#[derive(sqlx::FromRow)]
struct UpdateRow {
    update_id: String,
    revision: i32,
    title: String,
    kb_article_ids: Vec<String>,
    classification: Option<String>,
    severity: Option<String>,
    size_bytes: Option<i64>,
    is_downloaded: bool,
    reboot_required: bool,
}

/// Date du dernier relevé, date et code du dernier échec depuis.
type ScanState = (
    Option<OffsetDateTime>,
    Option<OffsetDateTime>,
    Option<String>,
);

fn bounded(text: &str, max: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(max).collect()
}

impl Database {
    /// Remplace le relevé des correctifs en attente d'une machine de l'organisation. Un agent n'écrit
    /// que le relevé de sa propre machine. Efface la demande en cours et le dernier échec (issue #346).
    pub async fn store_pending_updates(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        updates: &[WindowsUpdate],
        collected_at: OffsetDateTime,
    ) -> Result<()> {
        self.replace_pending_updates(scope, machine, updates, collected_at, false)
            .await
            .map(|_| ())
    }

    /// Enregistre un relevé arrivé après l'abandon de sa demande, daté du début de celle-ci
    /// (`requested_at`) : il ne dit rien de ce qui s'est passé ensuite. Rend `false`, sans rien
    /// écrire, si un relevé plus récent que ce début existe déjà.
    pub async fn store_late_pending_updates(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        updates: &[WindowsUpdate],
        requested_at: OffsetDateTime,
    ) -> Result<bool> {
        self.replace_pending_updates(scope, machine, updates, requested_at, true)
            .await
    }

    async fn replace_pending_updates(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        updates: &[WindowsUpdate],
        collected_at: OffsetDateTime,
        keep_newer: bool,
    ) -> Result<bool> {
        if updates.len() > MAX_UPDATES_PER_MACHINE {
            return Err(Error::Invalid(format!(
                "{MAX_UPDATES_PER_MACHINE} correctifs au plus par relevé"
            )));
        }
        let mut tx = self.begin_write(scope).await?;
        // La ligne reste verrouillée jusqu'au commit : deux relevés simultanés passent l'un après l'autre.
        let scanned: Option<Option<OffsetDateTime>> = sqlx::query_scalar(
            "SELECT updates_scanned_at FROM rmm.machines WHERE organization_id = $1 AND id = $2 \
             AND deleted_at IS NULL AND ($3::bytea IS NULL OR agent_id = $3) FOR UPDATE",
        )
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .bind(agent_key(scope))
        .fetch_optional(tx.conn())
        .await?;
        let last_scan = scanned.ok_or(Error::NotFound)?;
        if keep_newer && last_scan.is_some_and(|last| last > collected_at) {
            return Ok(false);
        }
        sqlx::query(
            "UPDATE rmm.machines SET updates_scanned_at = $3, \
             updates_scan_requested_at = NULL, updates_scan_request_id = NULL, \
             updates_scan_failed_at = NULL, updates_scan_error = NULL \
             WHERE organization_id = $1 AND id = $2",
        )
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .bind(collected_at)
        .execute(tx.conn())
        .await?;
        sqlx::query(
            "DELETE FROM rmm.machine_pending_updates WHERE organization_id = $1 AND machine_id = $2",
        )
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .execute(tx.conn())
        .await?;
        let mut seen = std::collections::HashSet::new();
        for update in updates {
            let update_id = bounded(&update.update_id, 200);
            if update_id.is_empty() || !seen.insert(update_id.clone()) {
                continue;
            }
            sqlx::query(
                "INSERT INTO rmm.machine_pending_updates (machine_id, organization_id, update_id, \
                 revision, title, kb_article_ids, classification, severity, size_bytes, \
                 is_downloaded, reboot_required, collected_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
            )
            .bind(machine.0)
            .bind(scope.org_id().as_str())
            .bind(&update_id)
            .bind(i32::try_from(update.revision).unwrap_or(i32::MAX))
            .bind(bounded(&update.title, 1000))
            .bind(
                update
                    .kb_article_ids
                    .iter()
                    .take(32)
                    .map(|kb| bounded(kb, 50))
                    .collect::<Vec<_>>(),
            )
            .bind(update.classification.as_deref().map(|c| bounded(c, 200)))
            .bind(update.severity.as_deref().map(|s| bounded(s, 100)))
            .bind(update.size_bytes.and_then(|s| i64::try_from(s).ok()))
            .bind(update.is_downloaded)
            .bind(update.reboot_required)
            .bind(collected_at)
            .execute(tx.conn())
            .await?;
        }
        tx.commit(
            AuditEvent::new("windows_updates.scan")
                .target("machine", machine)
                .details(json!({ "pending": seen.len() })),
        )
        .await?;
        Ok(true)
    }

    /// Dernier relevé des correctifs en attente d'une machine de l'organisation.
    pub async fn pending_updates(
        &self,
        scope: &OrgScope,
        machine: MachineId,
    ) -> Result<PendingUpdates> {
        let state: Option<ScanState> = sqlx::query_as(
            "SELECT updates_scanned_at, updates_scan_failed_at, updates_scan_error \
             FROM rmm.machines WHERE organization_id = $1 AND id = $2 AND deleted_at IS NULL",
        )
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .fetch_optional(self.pool())
        .await?;
        let (collected_at, failed_at, failure) = state.ok_or(Error::NotFound)?;
        let rows: Vec<UpdateRow> = sqlx::query_as(
            "SELECT update_id, revision, title, kb_article_ids, classification, severity, \
             size_bytes, is_downloaded, reboot_required \
             FROM rmm.machine_pending_updates WHERE organization_id = $1 AND machine_id = $2 \
             ORDER BY title, update_id",
        )
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .fetch_all(self.pool())
        .await?;
        let updates = rows
            .into_iter()
            .map(|row| WindowsUpdate {
                update_id: row.update_id,
                revision: u32::try_from(row.revision).unwrap_or(0),
                title: row.title,
                kb_article_ids: row.kb_article_ids,
                classification: row.classification,
                severity: row.severity,
                size_bytes: row.size_bytes.and_then(|s| u64::try_from(s).ok()),
                is_downloaded: row.is_downloaded,
                reboot_required: row.reboot_required,
            })
            .collect();
        Ok(PendingUpdates {
            machine_id: machine,
            collected_at,
            last_failure: failed_at.zip(failure),
            updates,
        })
    }
}
