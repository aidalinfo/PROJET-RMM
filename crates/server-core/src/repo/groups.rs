//! Groupes de machines, avec le mode de consentement à la prise en main (S9).

use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::audit::AuditEvent;
use crate::db::Database;
use crate::error::{Error, Result, unexpected};
use crate::ids::GroupId;
use crate::page::{Page, PageRequest};
use crate::repo::clean_name;
use crate::scope::OrgScope;

/// Consentement de l'utilisateur du poste avant une prise en main (S9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsentMode {
    /// L'utilisateur doit accepter.
    Prompt,
    /// L'utilisateur est prévenu, sans pouvoir refuser.
    Notify,
    /// Ni demande ni notification (postes sans utilisateur, serveurs).
    None,
}

impl ConsentMode {
    pub const ALL: [ConsentMode; 3] = [Self::Prompt, Self::Notify, Self::None];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Prompt => "prompt",
            Self::Notify => "notify",
            Self::None => "none",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        match value {
            "prompt" => Ok(Self::Prompt),
            "notify" => Ok(Self::Notify),
            "none" => Ok(Self::None),
            other => Err(unexpected("machine_groups.consent_mode", other)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineGroup {
    pub id: GroupId,
    pub name: String,
    pub consent_mode: ConsentMode,
    pub created_at: OffsetDateTime,
    /// Machines rangées dans le groupe, désactivées comprises.
    pub machine_count: u64,
}

#[derive(sqlx::FromRow)]
struct GroupRow {
    id: Uuid,
    name: String,
    consent_mode: String,
    created_at: OffsetDateTime,
    machine_count: i64,
}

impl TryFrom<GroupRow> for MachineGroup {
    type Error = Error;

    fn try_from(row: GroupRow) -> Result<Self> {
        Ok(Self {
            id: GroupId(row.id),
            name: row.name,
            consent_mode: ConsentMode::parse(&row.consent_mode)?,
            created_at: row.created_at,
            machine_count: u64::try_from(row.machine_count).unwrap_or(0),
        })
    }
}

/// Modification d'un groupe : seuls les champs renseignés changent.
#[derive(Debug, Clone, Default)]
pub struct GroupUpdate {
    pub name: Option<String>,
    pub consent_mode: Option<ConsentMode>,
}

/// Colonnes d'un groupe, avec le nombre de ses machines (même organisation : la clé étrangère
/// composite des machines l'impose).
const COLUMNS: &str = "id, name, consent_mode, created_at, \
     (SELECT count(*) FROM rmm.machines m \
      WHERE m.organization_id = machine_groups.organization_id \
      AND m.group_id = machine_groups.id AND m.deleted_at IS NULL) AS machine_count";

impl Database {
    pub async fn create_group(
        &self,
        scope: &OrgScope,
        name: &str,
        consent_mode: ConsentMode,
    ) -> Result<MachineGroup> {
        let name = clean_name("nom du groupe", name)?;
        let mut tx = self.begin_write(scope).await?;
        let row: GroupRow = sqlx::query_as(&format!(
            "INSERT INTO rmm.machine_groups (id, organization_id, name, consent_mode) \
             VALUES ($1, $2, $3, $4) RETURNING {COLUMNS}"
        ))
        .bind(GroupId::new_random().0)
        .bind(scope.org_id().as_str())
        .bind(&name)
        .bind(consent_mode.as_str())
        .fetch_one(tx.conn())
        .await?;
        let group = MachineGroup::try_from(row)?;
        tx.commit(
            AuditEvent::new("group.create")
                .target("group", group.id)
                .details(json!({ "name": group.name, "consent_mode": consent_mode.as_str() })),
        )
        .await?;
        Ok(group)
    }

    pub async fn get_group(&self, scope: &OrgScope, id: GroupId) -> Result<MachineGroup> {
        let row: GroupRow = sqlx::query_as(&format!(
            "SELECT {COLUMNS} FROM rmm.machine_groups WHERE organization_id = $1 AND id = $2"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(self.pool())
        .await?
        .ok_or(Error::NotFound)?;
        row.try_into()
    }

    pub async fn list_groups(
        &self,
        scope: &OrgScope,
        page: PageRequest,
    ) -> Result<Page<MachineGroup>> {
        let rows: Vec<GroupRow> = sqlx::query_as(&format!(
            "SELECT {COLUMNS} FROM rmm.machine_groups WHERE organization_id = $1 \
             ORDER BY lower(name), id LIMIT $2 OFFSET $3"
        ))
        .bind(scope.org_id().as_str())
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .fetch_all(self.pool())
        .await?;
        let groups = rows
            .into_iter()
            .map(MachineGroup::try_from)
            .collect::<Result<Vec<_>>>()?;
        Ok(page.into_page(groups))
    }

    pub async fn update_group(
        &self,
        scope: &OrgScope,
        id: GroupId,
        update: GroupUpdate,
    ) -> Result<MachineGroup> {
        let name = update
            .name
            .as_deref()
            .map(|n| clean_name("nom du groupe", n))
            .transpose()?;
        let mut tx = self.begin_write(scope).await?;
        let row: GroupRow = sqlx::query_as(&format!(
            "UPDATE rmm.machine_groups SET name = coalesce($3, name), \
             consent_mode = coalesce($4, consent_mode) \
             WHERE organization_id = $1 AND id = $2 RETURNING {COLUMNS}"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(name.as_deref())
        .bind(update.consent_mode.map(ConsentMode::as_str))
        .fetch_optional(tx.conn())
        .await?
        .ok_or(Error::NotFound)?;
        let group = MachineGroup::try_from(row)?;
        tx.commit(
            AuditEvent::new("group.update")
                .target("group", id)
                .details(json!({
                    "name": name,
                    "consent_mode": update.consent_mode.map(ConsentMode::as_str),
                })),
        )
        .await?;
        Ok(group)
    }

    /// Supprime un groupe vide (ses jetons d'enrôlement partent avec lui). Un groupe qui contient
    /// encore des machines du parc est refusé ([`Error::Conflict`]) ; les machines retirées qui le
    /// citaient encore en sont détachées (ADR 0012).
    pub async fn delete_group(&self, scope: &OrgScope, id: GroupId) -> Result<()> {
        let mut tx = self.begin_write(scope).await?;
        sqlx::query(
            "UPDATE rmm.machines SET group_id = NULL WHERE organization_id = $1 AND group_id = $2 \
             AND deleted_at IS NOT NULL",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .execute(tx.conn())
        .await?;
        let done =
            sqlx::query("DELETE FROM rmm.machine_groups WHERE organization_id = $1 AND id = $2")
                .bind(scope.org_id().as_str())
                .bind(id.0)
                .execute(tx.conn())
                .await?;
        if done.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        tx.commit(AuditEvent::new("group.delete").target("group", id))
            .await
    }
}
