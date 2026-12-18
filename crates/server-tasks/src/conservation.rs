//! Purges de conservation de rmm-server (issue #234), lancées par le [`crate::Scheduler`] au
//! démarrage puis toutes les heures, ou à la demande par `rmm-server purge-retention`.
//!
//! Un passage :
//! 1. **historique** plus vieux que `RMM_AUDIT_RETENTION_DAYS` ([`HISTORY_RULES`]) ;
//! 2. **organisations résiliées** dont l'échéance (`purge_due_at`) est passée : toutes leurs données
//!    du parc, une organisation par transaction, puis leurs fichiers de paquets que plus rien ne
//!    cite. La console supprime ensuite l'organisation et ses comptes (schéma `auth`, ADR 0031).
//!
//! Idempotent : relancé, un passage ne trouve plus rien. Un échec (une organisation, une règle) est
//! journalisé et n'arrête pas les autres ; ce qui n'a pas été fait l'est au passage suivant.
//!
//! Journalisé dans l'audit de l'instance : chaque passage qui supprime (ou, en mode test, qui
//! supprimerait) quelque chose écrit une entrée `instance.retention.purge` (acteur
//! `system:retention`, compteurs par type, organisations traitées) ; chaque organisation supprimée,
//! une entrée `organization.data_purged` dans la même transaction que la suppression.
//!
//! Mode test (`RMM_RETENTION_DRY_RUN=true`, ou `rmm-server purge-retention --dry-run`) : mêmes
//! prédicats, lignes comptées, rien n'est supprimé.
//!
//! [`HISTORY_RULES`]: rmm_server_core::repo::retention::HISTORY_RULES

use std::collections::BTreeMap;

use rmm_server_core::repo::retention::{
    PurgeMode, RETENTION_ACTOR, RETENTION_PURGE_ACTION, counts_json,
};
use rmm_server_core::store::{PackageStore, sha256_hex};
use rmm_server_core::{Actor, AuditEvent, Database, Outcome};
use serde_json::json;
use time::OffsetDateTime;

/// Bilan d'un passage.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConservationReport {
    pub mode: PurgeMode,
    /// Historique : lignes supprimées (ou à supprimer) par règle.
    pub history: BTreeMap<&'static str, u64>,
    /// Organisations dont les données du parc ont été supprimées (ou le seraient).
    pub organizations: Vec<String>,
    /// Lignes des organisations résiliées, par table.
    pub organization_rows: BTreeMap<&'static str, u64>,
    /// Fichiers de paquets retirés du dépôt (plus cités par personne).
    pub package_files_removed: u64,
    /// Étapes en échec (reprises au passage suivant).
    pub errors: u64,
}

impl ConservationReport {
    /// Ce passage a-t-il supprimé (ou, en mode test, trouvé) quelque chose ?
    pub fn is_empty(&self) -> bool {
        self.history.values().all(|n| *n == 0)
            && self.organizations.is_empty()
            && self.package_files_removed == 0
    }

    pub fn history_count(&self, kind: &str) -> u64 {
        self.history.get(kind).copied().unwrap_or(0)
    }
}

/// Réglages d'un passage.
#[derive(Debug, Clone)]
pub struct Conservation {
    /// Rétention de l'historique, en jours (`RMM_AUDIT_RETENTION_DAYS`).
    pub retention_days: u32,
    pub mode: PurgeMode,
    /// Dépôt des fichiers de paquets ; absent, les fichiers orphelins restent sur le disque.
    pub store: Option<PackageStore>,
}

impl Conservation {
    /// Un passage complet à `now`. Ne rend une erreur que si le bilan ne peut pas être journalisé.
    pub async fn run(
        &self,
        db: &Database,
        now: OffsetDateTime,
    ) -> Result<ConservationReport, rmm_server_core::Error> {
        let mut report = ConservationReport {
            mode: self.mode,
            ..ConservationReport::default()
        };

        match db.purge_history(self.retention_days, self.mode).await {
            Ok(history) => report.history = history.counts,
            Err(error) => {
                report.errors += 1;
                tracing::warn!(%error, "purge de l'historique en échec");
            }
        }

        let due = match db.ended_organizations_due(now).await {
            Ok(due) => due,
            Err(error) => {
                report.errors += 1;
                tracing::warn!(%error, "organisations résiliées illisibles");
                Vec::new()
            }
        };
        for org in due {
            match db.purge_ended_organization(&org, now, self.mode).await {
                Ok(Some(purge)) => {
                    for (table, rows) in &purge.counts {
                        *report.organization_rows.entry(table).or_insert(0) += rows;
                    }
                    report.organizations.push(purge.organization_id.clone());
                    if !self.mode.is_dry_run() {
                        report.package_files_removed +=
                            self.remove_orphans(db, &purge.package_files).await;
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    report.errors += 1;
                    tracing::warn!(
                        %error,
                        organization = org.as_str(),
                        "suppression des données d'une organisation résiliée en échec"
                    );
                }
            }
        }

        if !report.is_empty() {
            db.record_instance_audit(&Actor::System(RETENTION_ACTOR), None, audit_event(&report))
                .await?;
        }
        Ok(report)
    }

    /// Un passage à l'heure du système (commande `rmm-server purge-retention`).
    pub async fn run_now(
        &self,
        db: &Database,
    ) -> Result<ConservationReport, rmm_server_core::Error> {
        self.run(db, OffsetDateTime::now_utc()).await
    }

    /// Retire du dépôt les fichiers que plus rien ne cite, sous le verrou de leur contenu. Un échec
    /// est journalisé : le fichier reste, sans conséquence.
    async fn remove_orphans(&self, db: &Database, files: &[[u8; 32]]) -> u64 {
        let Some(store) = &self.store else {
            return 0;
        };
        let mut removed = 0;
        for sha256 in files {
            match db.remove_package_file_if_unused(store, sha256).await {
                Ok(true) => removed += 1,
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(%error, sha256 = %sha256_hex(sha256), "fichier de paquet non supprimé");
                }
            }
        }
        removed
    }
}

/// Entrée `instance.retention.purge` : compteurs et identifiants d'organisation seulement.
fn audit_event(report: &ConservationReport) -> AuditEvent {
    let event = AuditEvent::new(RETENTION_PURGE_ACTION)
        .target(
            "retention",
            if report.mode.is_dry_run() {
                "dry_run"
            } else {
                "apply"
            },
        )
        .details(json!({
            "dry_run": report.mode.is_dry_run(),
            "history": counts_json(&report.history),
            "organizations": report.organizations,
            "organization_rows": counts_json(&report.organization_rows),
            "package_files_removed": report.package_files_removed,
            "errors": report.errors,
        }));
    if report.errors > 0 {
        event.outcome(Outcome::Failure)
    } else {
        event
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_passage_sans_rien_a_faire_n_ecrit_rien_au_journal() {
        let mut report = ConservationReport::default();
        report.history.insert("audit_entries", 0);
        assert!(report.is_empty());
        report.history.insert("audit_entries", 3);
        assert!(!report.is_empty());
    }

    #[test]
    fn le_bilan_ne_porte_que_des_compteurs_et_des_identifiants() {
        let mut report = ConservationReport {
            mode: PurgeMode::DryRun,
            ..ConservationReport::default()
        };
        report.history.insert("command_jobs", 2);
        report.organizations.push("org-1".into());
        report.organization_rows.insert("machines", 5);
        let event = audit_event(&report);
        assert_eq!(event.action, RETENTION_PURGE_ACTION);
        assert_eq!(event.target_id.as_deref(), Some("dry_run"));
        assert_eq!(event.details["dry_run"], json!(true));
        assert_eq!(event.details["history"], json!({ "command_jobs": 2 }));
        assert_eq!(event.details["organizations"], json!(["org-1"]));
        assert_eq!(event.outcome, Outcome::Success);
        report.errors = 1;
        assert_eq!(audit_event(&report).outcome, Outcome::Failure);
    }
}
