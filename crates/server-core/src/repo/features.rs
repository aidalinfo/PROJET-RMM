//! Interrupteurs des fonctionnalités de l'organisation (`rmm.org_features`, ADR 0026).
//!
//! **Tout activé par défaut** : l'absence de ligne vaut [`OrgFeatures::default`]. La couche API les
//! lit à chaque requête et les pose sur la portée ([`OrgScope::with_features`]) ; les changer exige
//! la capacité `ManageFeatures` (owner, admin), vérifiée par la couche API. Chaque changement est
//! audité (`org_features.update`, valeurs avant et après).
//!
//! Cloisonnement (C3) : lecture et écriture filtrent par l'organisation de la portée.

use serde_json::{Map, Value, json};

use crate::audit::AuditEvent;
use crate::db::Database;
use crate::error::Result;
use crate::features::{OrgFeature, OrgFeatures};
use crate::scope::OrgScope;

#[derive(sqlx::FromRow)]
struct FeaturesRow {
    remote_control: bool,
    terminal: bool,
    scripts: bool,
    files: bool,
    packages: bool,
    event_logs: bool,
}

impl From<FeaturesRow> for OrgFeatures {
    fn from(row: FeaturesRow) -> Self {
        Self {
            remote_control: row.remote_control,
            terminal: row.terminal,
            scripts: row.scripts,
            files: row.files,
            packages: row.packages,
            event_logs: row.event_logs,
        }
    }
}

const SELECT: &str = "SELECT remote_control, terminal, scripts, files, packages, event_logs \
     FROM rmm.org_features WHERE organization_id = $1";

/// Interrupteurs écrits dans le journal d'audit, par nom stable.
fn audit_value(features: &OrgFeatures) -> Value {
    let map: Map<String, Value> = OrgFeature::ALL
        .into_iter()
        .map(|feature| {
            (
                feature.as_str().to_owned(),
                json!(features.enabled(feature)),
            )
        })
        .collect();
    Value::Object(map)
}

impl Database {
    /// Interrupteurs de l'organisation de la portée. Sans réglage : tout activé.
    pub async fn org_features(&self, scope: &OrgScope) -> Result<OrgFeatures> {
        let row: Option<FeaturesRow> = sqlx::query_as(SELECT)
            .bind(scope.org_id().as_str())
            .fetch_optional(self.pool())
            .await?;
        Ok(row.map(OrgFeatures::from).unwrap_or_default())
    }

    /// Pose les interrupteurs de l'organisation (audité, avec les valeurs précédentes) et rend les
    /// précédents. S'appliquent dès la requête suivante.
    pub async fn set_org_features(
        &self,
        scope: &OrgScope,
        features: OrgFeatures,
    ) -> Result<OrgFeatures> {
        let mut tx = self.begin_write(scope).await?;
        let previous: Option<FeaturesRow> = sqlx::query_as(&format!("{SELECT} FOR UPDATE"))
            .bind(scope.org_id().as_str())
            .fetch_optional(tx.conn())
            .await?;
        let previous = previous.map(OrgFeatures::from).unwrap_or_default();
        sqlx::query(
            "INSERT INTO rmm.org_features (organization_id, remote_control, terminal, scripts, \
             files, packages, event_logs, updated_at, updated_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, now(), $8) \
             ON CONFLICT (organization_id) DO UPDATE SET \
             remote_control = EXCLUDED.remote_control, terminal = EXCLUDED.terminal, \
             scripts = EXCLUDED.scripts, files = EXCLUDED.files, packages = EXCLUDED.packages, \
             event_logs = EXCLUDED.event_logs, updated_at = EXCLUDED.updated_at, \
             updated_by = EXCLUDED.updated_by",
        )
        .bind(scope.org_id().as_str())
        .bind(features.remote_control)
        .bind(features.terminal)
        .bind(features.scripts)
        .bind(features.files)
        .bind(features.packages)
        .bind(features.event_logs)
        .bind(scope.actor().id())
        .execute(tx.conn())
        .await?;
        tx.commit(AuditEvent::new("org_features.update").details(json!({
            "features": audit_value(&features),
            "previous": audit_value(&previous),
        })))
        .await?;
        Ok(previous)
    }
}
