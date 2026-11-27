//! Listes d'IP du plan opérateur, par organisation (S14, §7.6, R11). Toute modification est auditée.

use std::net::IpAddr;

use ipnet::IpNet;
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::audit::AuditEvent;
use crate::db::Database;
use crate::error::{Error, Result, unexpected};
use crate::ids::IpEntryId;
use crate::ip::{AllowEntry, IpDecision, evaluate_allowlist, is_catch_all, parse_cidr};
use crate::page::{Page, PageRequest};
use crate::repo::clean_name;
use crate::scope::OrgScope;

/// Nombre maximal d'entrées par organisation (la liste est chargée en entier pour décider).
pub const MAX_ENTRIES_PER_ORG: i64 = 1_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IpEntry {
    pub id: IpEntryId,
    pub cidr: IpNet,
    pub label: String,
    pub expires_at: Option<OffsetDateTime>,
    pub created_by: String,
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone)]
pub struct NewIpEntry {
    /// CIDR (`10.0.0.0/24`, `2001:db8::/32`) ou adresse seule. Bits d'hôte non nuls refusés.
    pub cidr: String,
    pub label: String,
    pub expires_at: Option<OffsetDateTime>,
}

/// Modification : seuls les champs renseignés changent. `expires_at: Some(None)` retire l'expiration.
#[derive(Debug, Clone, Default)]
pub struct IpEntryUpdate {
    /// Nouveau CIDR, validé comme à l'ajout (bits d'hôte non nuls refusés) ; audité avec l'ancien.
    pub cidr: Option<String>,
    pub label: Option<String>,
    pub expires_at: Option<Option<OffsetDateTime>>,
}

#[derive(sqlx::FromRow)]
struct EntryRow {
    id: Uuid,
    cidr: String,
    label: String,
    expires_at: Option<OffsetDateTime>,
    created_by: String,
    created_at: OffsetDateTime,
}

impl TryFrom<EntryRow> for IpEntry {
    type Error = Error;

    fn try_from(row: EntryRow) -> Result<Self> {
        Ok(Self {
            id: IpEntryId(row.id),
            cidr: parse_cidr(&row.cidr)
                .map_err(|_| unexpected("ip_allowlist_entries.cidr", &row.cidr))?,
            label: row.label,
            expires_at: row.expires_at,
            created_by: row.created_by,
            created_at: row.created_at,
        })
    }
}

const COLUMNS: &str = "id, cidr::text AS cidr, label, expires_at, created_by, created_at";

impl Database {
    pub async fn add_ip_entry(&self, scope: &OrgScope, entry: NewIpEntry) -> Result<IpEntry> {
        let cidr = parse_cidr(&entry.cidr).map_err(|e| Error::Invalid(e.to_string()))?;
        let label = clean_name("libellé de l'entrée", &entry.label)?;
        let mut tx = self.begin_write(scope).await?;
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM rmm.ip_allowlist_entries WHERE organization_id = $1",
        )
        .bind(scope.org_id().as_str())
        .fetch_one(tx.conn())
        .await?;
        if count >= MAX_ENTRIES_PER_ORG {
            return Err(Error::Invalid(format!(
                "au plus {MAX_ENTRIES_PER_ORG} entrées par organisation"
            )));
        }
        let row: EntryRow = sqlx::query_as(&format!(
            "INSERT INTO rmm.ip_allowlist_entries \
             (id, organization_id, cidr, label, expires_at, created_by) \
             VALUES ($1, $2, $3::cidr, $4, $5, $6) RETURNING {COLUMNS}"
        ))
        .bind(IpEntryId::new_random().0)
        .bind(scope.org_id().as_str())
        .bind(cidr.to_string())
        .bind(&label)
        .bind(entry.expires_at)
        .bind(scope.actor().id())
        .fetch_one(tx.conn())
        .await?;
        let created = IpEntry::try_from(row)?;
        tx.commit(
            AuditEvent::new("ip_allowlist.add")
                .target("ip_entry", created.id)
                .details(json!({
                    "cidr": created.cidr.to_string(),
                    "label": created.label,
                    "expires_at": created.expires_at.map(OffsetDateTime::unix_timestamp),
                    // R11 : une entrée qui ouvre tout laisse une trace nominative et visible.
                    "catch_all": is_catch_all(&created.cidr),
                })),
        )
        .await?;
        Ok(created)
    }

    pub async fn get_ip_entry(&self, scope: &OrgScope, id: IpEntryId) -> Result<IpEntry> {
        let row: EntryRow = sqlx::query_as(&format!(
            "SELECT {COLUMNS} FROM rmm.ip_allowlist_entries WHERE organization_id = $1 AND id = $2"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(self.pool())
        .await?
        .ok_or(Error::NotFound)?;
        row.try_into()
    }

    pub async fn list_ip_entries(
        &self,
        scope: &OrgScope,
        page: PageRequest,
    ) -> Result<Page<IpEntry>> {
        let rows: Vec<EntryRow> = sqlx::query_as(&format!(
            "SELECT {COLUMNS} FROM rmm.ip_allowlist_entries WHERE organization_id = $1 \
             ORDER BY cidr, id LIMIT $2 OFFSET $3"
        ))
        .bind(scope.org_id().as_str())
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .fetch_all(self.pool())
        .await?;
        let entries = rows
            .into_iter()
            .map(IpEntry::try_from)
            .collect::<Result<Vec<_>>>()?;
        Ok(page.into_page(entries))
    }

    pub async fn update_ip_entry(
        &self,
        scope: &OrgScope,
        id: IpEntryId,
        update: IpEntryUpdate,
    ) -> Result<IpEntry> {
        let label = update
            .label
            .as_deref()
            .map(|l| clean_name("libellé de l'entrée", l))
            .transpose()?;
        let cidr = update
            .cidr
            .as_deref()
            .map(|c| parse_cidr(c).map_err(|e| Error::Invalid(e.to_string())))
            .transpose()?;
        let mut tx = self.begin_write(scope).await?;
        // Ancien CIDR, verrouillé jusqu'à la fin de la transaction : l'audit dit ce qui a changé.
        let previous: String = sqlx::query_scalar(
            "SELECT cidr::text FROM rmm.ip_allowlist_entries \
             WHERE organization_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(tx.conn())
        .await?
        .ok_or(Error::NotFound)?;
        let row: EntryRow = sqlx::query_as(&format!(
            "UPDATE rmm.ip_allowlist_entries SET label = coalesce($3, label), \
             expires_at = CASE WHEN $4 THEN $5 ELSE expires_at END, \
             cidr = coalesce($6::cidr, cidr) \
             WHERE organization_id = $1 AND id = $2 RETURNING {COLUMNS}"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(label.as_deref())
        .bind(update.expires_at.is_some())
        .bind(update.expires_at.flatten())
        .bind(cidr.map(|c| c.to_string()))
        .fetch_optional(tx.conn())
        .await?
        .ok_or(Error::NotFound)?;
        let entry = IpEntry::try_from(row)?;
        let mut details = json!({
            "cidr": entry.cidr.to_string(),
            "label": entry.label,
            "expires_at": entry.expires_at.map(OffsetDateTime::unix_timestamp),
        });
        if previous != entry.cidr.to_string() {
            details["previous_cidr"] = json!(previous);
            // R11 : une entrée qui ouvre tout laisse une trace nominative et visible.
            details["catch_all"] = json!(is_catch_all(&entry.cidr));
        }
        tx.commit(
            AuditEvent::new("ip_allowlist.update")
                .target("ip_entry", id)
                .details(details),
        )
        .await?;
        Ok(entry)
    }

    pub async fn delete_ip_entry(&self, scope: &OrgScope, id: IpEntryId) -> Result<()> {
        let mut tx = self.begin_write(scope).await?;
        let removed: Option<String> = sqlx::query_scalar(
            "DELETE FROM rmm.ip_allowlist_entries WHERE organization_id = $1 AND id = $2 \
             RETURNING cidr::text",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(tx.conn())
        .await?;
        let cidr = removed.ok_or(Error::NotFound)?;
        tx.commit(
            AuditEvent::new("ip_allowlist.delete")
                .target("ip_entry", id)
                .details(json!({ "cidr": cidr })),
        )
        .await
    }

    /// Décide si `ip` (établie par [`crate::ip::client_ip`]) peut atteindre le plan opérateur de
    /// l'organisation de la portée. Voir [`crate::ip`] pour la règle de la liste vide.
    pub async fn check_operator_ip(&self, scope: &OrgScope, ip: IpAddr) -> Result<IpDecision> {
        let rows: Vec<(String, Option<OffsetDateTime>)> = sqlx::query_as(
            "SELECT cidr::text, expires_at FROM rmm.ip_allowlist_entries WHERE organization_id = $1",
        )
        .bind(scope.org_id().as_str())
        .fetch_all(self.pool())
        .await?;
        let entries = rows
            .into_iter()
            .map(|(cidr, expires_at)| {
                parse_cidr(&cidr)
                    .map(|cidr| AllowEntry { cidr, expires_at })
                    .map_err(|_| unexpected("ip_allowlist_entries.cidr", &cidr))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(evaluate_allowlist(&entries, ip, OffsetDateTime::now_utc()))
    }
}
