//! Accès des agents IA (serveur MCP, ADR 0018 et 0022) : réglages par organisation, **désactivés par
//! défaut**.
//!
//! Trois réglages emboîtés (contraintes en base) : la **lecture** (`enabled`, ADR 0018), les
//! **actions** proposées par un agent et validées par un humain (`actions_enabled`, ADR 0022), qui
//! exigent la lecture, et le dépannage visuel (`desktop_enabled`, lot B), qui exige les actions.
//!
//! Une organisation où la lecture est désactivée n'est jamais lisible par le serveur MCP, quel que
//! soit le jeton présenté : le serveur relit les réglages ici à chaque appel d'outil et à chaque
//! validation (un désactivement n'attend pas l'expiration des jetons déjà émis). Les changer exige la
//! capacité `ManageAiAccess` (owner, admin), vérifiée par la couche API ; chaque changement est audité
//! (`ai_access.update`, ancien et nouveau triplet).
//!
//! Table `rmm.org_ai_access`, lue aussi par la console à l'émission des jetons (`enabled` seulement) :
//! l'absence de ligne vaut « tout désactivé ».

use serde_json::json;

use crate::audit::AuditEvent;
use crate::db::Database;
use crate::error::{Error, Result};
use crate::scope::OrgScope;

/// Réglages d'accès des agents IA d'une organisation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AiAccessSettings {
    /// Lecture du parc par le serveur MCP.
    pub enabled: bool,
    /// Propositions d'actions (validées par un humain dans la console) ; exige `enabled`.
    pub actions_enabled: bool,
    /// Dépannage visuel (lot B) ; exige `actions_enabled`.
    pub desktop_enabled: bool,
}

impl AiAccessSettings {
    /// Réglages cohérents, ou [`Error::Invalid`] : les actions exigent la lecture, le bureau exige
    /// les actions.
    pub fn validated(self) -> Result<Self> {
        if self.actions_enabled && !self.enabled {
            return Err(Error::Invalid(
                "les actions des agents IA exigent l'accès en lecture".into(),
            ));
        }
        if self.desktop_enabled && !self.actions_enabled {
            return Err(Error::Invalid(
                "le dépannage visuel exige les actions des agents IA".into(),
            ));
        }
        Ok(self)
    }

    fn audit(self) -> serde_json::Value {
        json!({
            "enabled": self.enabled,
            "actions_enabled": self.actions_enabled,
            "desktop_enabled": self.desktop_enabled,
        })
    }
}

type SettingsRow = (bool, bool, bool);

fn from_row(row: Option<SettingsRow>) -> AiAccessSettings {
    row.map(
        |(enabled, actions_enabled, desktop_enabled)| AiAccessSettings {
            enabled,
            actions_enabled,
            desktop_enabled,
        },
    )
    .unwrap_or_default()
}

impl Database {
    /// L'accès des agents IA en lecture est-il activé pour l'organisation de la portée ? Sans
    /// réglage : non.
    pub async fn ai_access(&self, scope: &OrgScope) -> Result<bool> {
        Ok(self.ai_access_settings(scope).await?.enabled)
    }

    /// Réglages d'accès des agents IA de l'organisation de la portée (tout désactivé sans ligne).
    pub async fn ai_access_settings(&self, scope: &OrgScope) -> Result<AiAccessSettings> {
        let row: Option<SettingsRow> = sqlx::query_as(
            "SELECT enabled, actions_enabled, desktop_enabled FROM rmm.org_ai_access \
             WHERE org_id = $1",
        )
        .bind(scope.org_id().as_str())
        .fetch_optional(self.pool())
        .await?;
        Ok(from_row(row))
    }

    /// Active ou désactive la lecture par les agents IA (audité). Désactiver la lecture désactive
    /// aussi les actions et le dépannage visuel ; l'activer ne change pas les autres réglages.
    pub async fn set_ai_access(&self, scope: &OrgScope, enabled: bool) -> Result<()> {
        let current = self.ai_access_settings(scope).await?;
        let settings = if enabled {
            AiAccessSettings { enabled, ..current }
        } else {
            AiAccessSettings::default()
        };
        self.set_ai_access_settings(scope, settings).await
    }

    /// Change les réglages d'accès des agents IA de l'organisation de la portée (audité, avec les
    /// valeurs précédentes). Des réglages incohérents sont refusés ([`Error::Invalid`]).
    pub async fn set_ai_access_settings(
        &self,
        scope: &OrgScope,
        settings: AiAccessSettings,
    ) -> Result<()> {
        let settings = settings.validated()?;
        let mut tx = self.begin_write(scope).await?;
        // Valeurs précédentes, verrouillées jusqu'à la fin de la transaction : l'audit dit ce qui a
        // changé.
        let previous: Option<SettingsRow> = sqlx::query_as(
            "SELECT enabled, actions_enabled, desktop_enabled FROM rmm.org_ai_access \
             WHERE org_id = $1 FOR UPDATE",
        )
        .bind(scope.org_id().as_str())
        .fetch_optional(tx.conn())
        .await?;
        let previous = from_row(previous);
        sqlx::query(
            "INSERT INTO rmm.org_ai_access \
             (org_id, enabled, actions_enabled, desktop_enabled, updated_at, updated_by) \
             VALUES ($1, $2, $3, $4, now(), $5) \
             ON CONFLICT (org_id) DO UPDATE SET enabled = EXCLUDED.enabled, \
             actions_enabled = EXCLUDED.actions_enabled, \
             desktop_enabled = EXCLUDED.desktop_enabled, \
             updated_at = EXCLUDED.updated_at, updated_by = EXCLUDED.updated_by",
        )
        .bind(scope.org_id().as_str())
        .bind(settings.enabled)
        .bind(settings.actions_enabled)
        .bind(settings.desktop_enabled)
        .bind(scope.actor().id())
        .execute(tx.conn())
        .await?;
        // `enabled` et `previous` (lecture seule) restent pour les lecteurs du journal de la v1 ;
        // `settings` et `previous_settings` portent le triplet.
        tx.commit(AuditEvent::new("ai_access.update").details(json!({
            "enabled": settings.enabled,
            "previous": previous.enabled,
            "settings": settings.audit(),
            "previous_settings": previous.audit(),
        })))
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_reglages_sont_emboites() {
        let ok = |enabled, actions_enabled, desktop_enabled| {
            AiAccessSettings {
                enabled,
                actions_enabled,
                desktop_enabled,
            }
            .validated()
            .is_ok()
        };
        assert!(ok(false, false, false));
        assert!(ok(true, false, false));
        assert!(ok(true, true, false));
        assert!(ok(true, true, true));
        assert!(!ok(false, true, false));
        assert!(!ok(true, false, true));
        assert!(!ok(false, false, true));
    }
}
