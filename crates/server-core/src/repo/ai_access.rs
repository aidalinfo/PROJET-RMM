//! Accès des agents IA (serveur MCP, ADR 0018) : réglage par organisation, **désactivé par défaut**.
//!
//! Une organisation où il est désactivé n'est jamais lisible par le serveur MCP, quel que soit le
//! jeton présenté : le serveur le relit ici à chaque appel d'outil (un désactivement n'attend pas
//! l'expiration des jetons déjà émis). Le changer exige la capacité `ManageAiAccess` (owner, admin),
//! vérifiée par la couche API ; chaque changement est audité (`ai_access.update`).
//!
//! Table `rmm.org_ai_access`, lue aussi par la console à l'émission des jetons : l'absence de ligne
//! vaut « désactivé ».

use serde_json::json;

use crate::audit::AuditEvent;
use crate::db::Database;
use crate::error::Result;
use crate::scope::OrgScope;

impl Database {
    /// L'accès des agents IA est-il activé pour l'organisation de la portée ? Sans réglage : non.
    pub async fn ai_access(&self, scope: &OrgScope) -> Result<bool> {
        let enabled: Option<bool> =
            sqlx::query_scalar("SELECT enabled FROM rmm.org_ai_access WHERE org_id = $1")
                .bind(scope.org_id().as_str())
                .fetch_optional(self.pool())
                .await?;
        Ok(enabled.unwrap_or(false))
    }

    /// Active ou désactive l'accès des agents IA pour l'organisation de la portée (audité, avec la
    /// valeur précédente).
    pub async fn set_ai_access(&self, scope: &OrgScope, enabled: bool) -> Result<()> {
        let mut tx = self.begin_write(scope).await?;
        // Valeur précédente, verrouillée jusqu'à la fin de la transaction : l'audit dit ce qui a
        // changé.
        let previous: Option<bool> = sqlx::query_scalar(
            "SELECT enabled FROM rmm.org_ai_access WHERE org_id = $1 FOR UPDATE",
        )
        .bind(scope.org_id().as_str())
        .fetch_optional(tx.conn())
        .await?;
        sqlx::query(
            "INSERT INTO rmm.org_ai_access (org_id, enabled, updated_at, updated_by) \
             VALUES ($1, $2, now(), $3) \
             ON CONFLICT (org_id) DO UPDATE SET enabled = EXCLUDED.enabled, \
             updated_at = EXCLUDED.updated_at, updated_by = EXCLUDED.updated_by",
        )
        .bind(scope.org_id().as_str())
        .bind(enabled)
        .bind(scope.actor().id())
        .execute(tx.conn())
        .await?;
        tx.commit(AuditEvent::new("ai_access.update").details(json!({
            "enabled": enabled,
            "previous": previous.unwrap_or(false),
        })))
        .await
    }
}
