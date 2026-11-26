//! Bibliothèque de scripts réutilisables (lot 2).

use rmm_protocol::command::Shell;
use serde_json::json;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::audit::AuditEvent;
use crate::db::Database;
use crate::error::{Error, Result};
use crate::ids::ScriptId;
use crate::page::{Page, PageRequest};
use crate::repo::{clean_name, parse_shell, shell_str};
use crate::scope::OrgScope;

/// Taille maximale d'un script (corps), en octets.
pub const MAX_SCRIPT_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    pub id: ScriptId,
    pub name: String,
    pub description: String,
    pub shell: Shell,
    pub body: String,
    pub created_by: String,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone)]
pub struct NewScript {
    pub name: String,
    pub description: String,
    pub shell: Shell,
    pub body: String,
}

/// Modification : seuls les champs renseignés changent.
#[derive(Debug, Clone, Default)]
pub struct ScriptUpdate {
    pub name: Option<String>,
    pub description: Option<String>,
    pub shell: Option<Shell>,
    pub body: Option<String>,
}

#[derive(sqlx::FromRow)]
struct ScriptRow {
    id: Uuid,
    name: String,
    description: String,
    shell: String,
    body: String,
    created_by: String,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl TryFrom<ScriptRow> for Script {
    type Error = Error;

    fn try_from(row: ScriptRow) -> Result<Self> {
        Ok(Self {
            id: ScriptId(row.id),
            name: row.name,
            description: row.description,
            shell: parse_shell(&row.shell)?,
            body: row.body,
            created_by: row.created_by,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

const COLUMNS: &str = "id, name, description, shell, body, created_by, created_at, updated_at";

pub(crate) fn check_script_body(body: &str) -> Result<()> {
    if body.trim().is_empty() || body.len() > MAX_SCRIPT_BYTES {
        return Err(Error::Invalid(format!(
            "script : non vide et au plus {MAX_SCRIPT_BYTES} octets"
        )));
    }
    Ok(())
}

pub(crate) fn body_digest(body: &str) -> String {
    let digest = Sha256::digest(body.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

impl Database {
    pub async fn create_script(&self, scope: &OrgScope, script: NewScript) -> Result<Script> {
        let name = clean_name("nom du script", &script.name)?;
        check_script_body(&script.body)?;
        let mut tx = self.begin_write(scope).await?;
        let row: ScriptRow = sqlx::query_as(&format!(
            "INSERT INTO rmm.scripts (id, organization_id, name, description, shell, body, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING {COLUMNS}"
        ))
        .bind(ScriptId::new_random().0)
        .bind(scope.org_id().as_str())
        .bind(&name)
        .bind(&script.description)
        .bind(shell_str(script.shell))
        .bind(&script.body)
        .bind(scope.actor().id())
        .fetch_one(tx.conn())
        .await?;
        let created = Script::try_from(row)?;
        tx.commit(
            AuditEvent::new("script.create")
                .target("script", created.id)
                .details(json!({ "name": name, "sha256": body_digest(&script.body) })),
        )
        .await?;
        Ok(created)
    }

    pub async fn get_script(&self, scope: &OrgScope, id: ScriptId) -> Result<Script> {
        let row: ScriptRow = sqlx::query_as(&format!(
            "SELECT {COLUMNS} FROM rmm.scripts WHERE organization_id = $1 AND id = $2"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(self.pool())
        .await?
        .ok_or(Error::NotFound)?;
        row.try_into()
    }

    pub async fn list_scripts(&self, scope: &OrgScope, page: PageRequest) -> Result<Page<Script>> {
        let rows: Vec<ScriptRow> = sqlx::query_as(&format!(
            "SELECT {COLUMNS} FROM rmm.scripts WHERE organization_id = $1 \
             ORDER BY lower(name), id LIMIT $2 OFFSET $3"
        ))
        .bind(scope.org_id().as_str())
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .fetch_all(self.pool())
        .await?;
        let scripts = rows
            .into_iter()
            .map(Script::try_from)
            .collect::<Result<Vec<_>>>()?;
        Ok(page.into_page(scripts))
    }

    pub async fn update_script(
        &self,
        scope: &OrgScope,
        id: ScriptId,
        update: ScriptUpdate,
    ) -> Result<Script> {
        let name = update
            .name
            .as_deref()
            .map(|n| clean_name("nom du script", n))
            .transpose()?;
        if let Some(body) = &update.body {
            check_script_body(body)?;
        }
        let mut tx = self.begin_write(scope).await?;
        let row: ScriptRow = sqlx::query_as(&format!(
            "UPDATE rmm.scripts SET name = coalesce($3, name), \
             description = coalesce($4, description), shell = coalesce($5, shell), \
             body = coalesce($6, body), updated_at = now() \
             WHERE organization_id = $1 AND id = $2 RETURNING {COLUMNS}"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(name.as_deref())
        .bind(update.description.as_deref())
        .bind(update.shell.map(shell_str))
        .bind(update.body.as_deref())
        .fetch_optional(tx.conn())
        .await?
        .ok_or(Error::NotFound)?;
        let script = Script::try_from(row)?;
        tx.commit(
            AuditEvent::new("script.update")
                .target("script", id)
                .details(json!({ "name": script.name, "sha256": body_digest(&script.body) })),
        )
        .await?;
        Ok(script)
    }

    pub async fn delete_script(&self, scope: &OrgScope, id: ScriptId) -> Result<()> {
        let mut tx = self.begin_write(scope).await?;
        let done = sqlx::query("DELETE FROM rmm.scripts WHERE organization_id = $1 AND id = $2")
            .bind(scope.org_id().as_str())
            .bind(id.0)
            .execute(tx.conn())
            .await?;
        if done.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        tx.commit(AuditEvent::new("script.delete").target("script", id))
            .await
    }
}
