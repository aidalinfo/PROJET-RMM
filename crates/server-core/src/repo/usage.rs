//! Appareils facturables d'une organisation et leur relevé quotidien (ADR 0035 § 2.1 et § 5, #109).
//!
//! **Appareil facturable** : machine du parc ni supprimée ni désactivée, tous systèmes confondus. Un
//! poste réenrôlé avec la même identité ne compte qu'une fois : sa machine précédente est supprimée,
//! et l'index unique `machines_active_agent_id_idx` n'admet qu'une machine active par identité.
//!
//! **Mesure seulement.** Rien ici n'autorise ni ne refuse quoi que ce soit, et l'état de facturation
//! (`organization_billing.status`) n'est lu nulle part : seule compte l'existence de la ligne, qui
//! désigne les organisations du relevé.
//!
//! Cloisonnement (C3) : les lectures filtrent par l'organisation de la portée. Le relevé est une
//! opération système, toutes organisations, sans donnée rendue à l'appelant.

use std::collections::BTreeMap;

use sqlx::types::Json;
use time::{Date, OffsetDateTime, UtcOffset};

use crate::db::Database;
use crate::error::Result;
use crate::scope::OrgScope;

/// Ce qui rend une machine facturable. Équivaut à [`Database::count_machines`] sans filtre.
const BILLABLE_SQL: &str = "deleted_at IS NULL AND disabled_at IS NULL";

/// Système d'une machine dont l'agent ne l'a pas annoncé.
const UNKNOWN_OS: &str = "unknown";

/// Appareils facturables, au total et par système (`windows`, `linux`, `macos`, `android`…).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceUsage {
    pub devices: u64,
    pub by_os: BTreeMap<String, u64>,
}

/// Relevé d'un jour (UTC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailyDeviceUsage {
    pub day: Date,
    pub usage: DeviceUsage,
}

/// Jour UTC d'un instant : celui du relevé.
pub fn usage_day(now: OffsetDateTime) -> Date {
    now.to_offset(UtcOffset::UTC).date()
}

/// Ligne de `device_usage_daily` : jour, total, répartition par système.
type DailyRow = (Date, i32, Json<BTreeMap<String, u64>>);

fn unsigned(count: i64) -> u64 {
    u64::try_from(count).unwrap_or(0)
}

impl Database {
    /// Appareils facturables de l'organisation à cet instant. Rien n'est enregistré.
    pub async fn billable_devices(&self, scope: &OrgScope) -> Result<DeviceUsage> {
        let rows: Vec<(String, i64)> = sqlx::query_as(&format!(
            "SELECT coalesce(os_family, '{UNKNOWN_OS}'), count(*) FROM rmm.machines \
             WHERE organization_id = $1 AND {BILLABLE_SQL} GROUP BY 1"
        ))
        .bind(scope.org_id().as_str())
        .fetch_all(self.pool())
        .await?;
        let by_os: BTreeMap<String, u64> = rows
            .into_iter()
            .map(|(os, count)| (os, unsigned(count)))
            .collect();
        Ok(DeviceUsage {
            devices: by_os.values().sum(),
            by_os,
        })
    }

    /// L'organisation entre-t-elle dans le relevé ? Seulement si elle a une ligne de facturation :
    /// jamais l'organisation interne, ni une organisation créée par l'opérateur.
    pub async fn device_usage_tracked(&self, scope: &OrgScope) -> Result<bool> {
        let tracked: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM rmm.organization_billing WHERE organization_id = $1)",
        )
        .bind(scope.org_id().as_str())
        .fetch_one(self.pool())
        .await?;
        Ok(tracked)
    }

    /// Relevés de l'organisation du jour `from` au jour `to` compris, du plus ancien au plus récent.
    pub async fn device_usage_history(
        &self,
        scope: &OrgScope,
        from: Date,
        to: Date,
    ) -> Result<Vec<DailyDeviceUsage>> {
        let rows: Vec<DailyRow> = sqlx::query_as(
            "SELECT day, devices, by_os FROM rmm.device_usage_daily \
             WHERE organization_id = $1 AND day BETWEEN $2 AND $3 ORDER BY day",
        )
        .bind(scope.org_id().as_str())
        .bind(from)
        .bind(to)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .into_iter()
            .map(|(day, devices, Json(by_os))| DailyDeviceUsage {
                day,
                usage: DeviceUsage {
                    devices: unsigned(i64::from(devices)),
                    by_os,
                },
            })
            .collect())
    }

    /// Relevé du jour de `now` (UTC), pour toutes les organisations facturées. Rend le nombre de
    /// lignes écrites. Rejoué, il n'écrit rien : le premier relevé du jour reste.
    ///
    /// Un appareil ne compte qu'une fois par jour, même s'il change d'organisation ce jour-là :
    /// toutes les organisations sont relevées par une seule instruction, donc sur le même état de la
    /// base, et une organisation facturée depuis aujourd'hui n'entre dans le relevé que demain (elle
    /// compterait sinon, plus tard dans la journée, un appareil déjà relevé ailleurs).
    ///
    /// Lignes écrites par organisation croissante : deux relevés simultanés s'attendent, sans
    /// interblocage.
    ///
    /// Une organisation sans appareil a une ligne à zéro : un jour sans ligne est un jour sans relevé
    /// (serveur arrêté), pas un parc vide.
    pub async fn record_daily_device_usage(&self, now: OffsetDateTime) -> Result<u64> {
        let day = usage_day(now);
        let done = sqlx::query(&format!(
            "INSERT INTO rmm.device_usage_daily (organization_id, day, devices, by_os) \
             SELECT b.organization_id, $1, coalesce(sum(m.devices), 0)::integer, \
                    coalesce(jsonb_object_agg(m.os, m.devices) FILTER (WHERE m.os IS NOT NULL), \
                             '{{}}'::jsonb) \
             FROM rmm.organization_billing b \
             LEFT JOIN (SELECT organization_id, coalesce(os_family, '{UNKNOWN_OS}') AS os, \
                               count(*) AS devices \
                        FROM rmm.machines WHERE {BILLABLE_SQL} GROUP BY 1, 2) m \
               ON m.organization_id = b.organization_id \
             WHERE b.created_at < $2 \
             GROUP BY b.organization_id ORDER BY b.organization_id \
             ON CONFLICT (organization_id, day) DO NOTHING"
        ))
        .bind(day)
        .bind(day.midnight().assume_utc())
        .execute(self.pool())
        .await?;
        Ok(done.rows_affected())
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use time::macros::datetime;

    use super::*;

    #[test]
    fn le_jour_du_releve_est_en_utc() {
        assert_eq!(
            usage_day(datetime!(2027-01-01 00:30 +02:00)),
            time::macros::date!(2026 - 12 - 31)
        );
    }

    fn rust_sources(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("répertoire") {
            let path = entry.expect("entrée").path();
            if path.is_dir() {
                rust_sources(&path, found);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                found.push(path);
            }
        }
    }

    /// Garde N6 : l'état de facturation ne sert à aucune décision. La table n'est citée que par le
    /// relevé (existence de la ligne) et par la suppression de fin de contrat. Un nouvel usage demande
    /// une décision du commanditaire (ADR 0035 § 9, Q1), pas une exception ici.
    #[test]
    fn aucun_autre_code_ne_consulte_la_table_de_facturation() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut sources = Vec::new();
        for entry in std::fs::read_dir(crates).expect("crates") {
            let src = entry.expect("crate").path().join("src");
            if src.is_dir() {
                rust_sources(&src, &mut sources);
            }
        }
        assert!(sources.len() > 50, "sources introuvables");
        let mut users: Vec<String> = sources
            .iter()
            .filter(|path| {
                std::fs::read_to_string(path)
                    .expect("source")
                    .contains("organization_billing")
            })
            .map(|path| {
                path.file_name()
                    .expect("fichier")
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        users.sort();
        assert_eq!(users, ["retention.rs", "usage.rs"]);
    }
}
