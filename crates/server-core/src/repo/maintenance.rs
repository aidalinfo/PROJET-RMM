//! Fenêtres de maintenance (lot 5 critère 3) : hebdomadaires, dans un fuseau horaire IANA explicite.
//!
//! Une fenêtre s'ouvre les jours cochés à `start_minute` (heure locale du fuseau) et dure
//! `duration_minutes` (au plus 24 h ; elle peut passer minuit). Le calcul se fait dans le fuseau de
//! la fenêtre, changements d'heure compris (base de fuseaux embarquée : l'image conteneur peut ne
//! pas en avoir).

use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::audit::AuditEvent;
use crate::db::Database;
use crate::error::{Error, Result};
use crate::ids::MaintenanceWindowId;
use crate::page::{Page, PageRequest};
use crate::repo::clean_name;
use crate::scope::OrgScope;

/// Durée maximale d'une fenêtre.
pub const MAX_DURATION_MINUTES: u32 = 24 * 60;

/// Type de l'événement inscrit au journal d'un déploiement dont la fenêtre a été supprimée.
pub const WINDOW_DELETED_EVENT: &str = "window_deleted";

/// Jours de la semaine, du lundi (0) au dimanche (6).
pub const DAY_NAMES: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

/// Règle horaire d'une fenêtre, sans identité (sert aussi à valider une saisie).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowRule {
    /// Fuseau IANA (`Europe/Paris`).
    pub timezone: String,
    /// Bit 0 = lundi … bit 6 = dimanche.
    pub days_mask: u8,
    /// Minute de la journée locale (0 à 1439).
    pub start_minute: u32,
    pub duration_minutes: u32,
}

/// Ouverture d'une fenêtre : `[start, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opening {
    pub start: OffsetDateTime,
    pub end: OffsetDateTime,
}

fn to_jiff(at: OffsetDateTime) -> Result<Timestamp> {
    Timestamp::from_nanosecond(at.unix_timestamp_nanos())
        .map_err(|_| Error::Invalid("date hors des bornes du calcul de fuseau".into()))
}

fn from_jiff(at: Timestamp) -> Result<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp_nanos(at.as_nanosecond())
        .map_err(|_| Error::Invalid("date hors des bornes du calcul de fuseau".into()))
}

fn weekday_index(day: Weekday) -> u8 {
    u8::try_from(day.to_monday_zero_offset()).unwrap_or(0)
}

impl WindowRule {
    /// Vérifie la règle : fuseau connu, au moins un jour, horaires dans leurs bornes.
    pub fn validate(&self) -> Result<TimeZone> {
        if self.days_mask == 0 || self.days_mask > 0x7f {
            return Err(Error::Invalid(
                "fenêtre de maintenance : au moins un jour de la semaine".into(),
            ));
        }
        if self.start_minute >= 24 * 60 {
            return Err(Error::Invalid(
                "fenêtre de maintenance : début entre 00:00 et 23:59".into(),
            ));
        }
        if self.duration_minutes == 0 || self.duration_minutes > MAX_DURATION_MINUTES {
            return Err(Error::Invalid(format!(
                "fenêtre de maintenance : durée de 1 à {MAX_DURATION_MINUTES} minutes"
            )));
        }
        TimeZone::get(&self.timezone)
            .map_err(|_| Error::Invalid(format!("fuseau horaire inconnu : {:?}", self.timezone)))
    }

    /// Ouverture qui commence le jour local `day`, si ce jour est coché.
    fn opening_on(&self, tz: &TimeZone, day: Date) -> Result<Option<Opening>> {
        if self.days_mask & (1 << weekday_index(day.weekday())) == 0 {
            return Ok(None);
        }
        let hour = i8::try_from(self.start_minute / 60).unwrap_or(0);
        let minute = i8::try_from(self.start_minute % 60).unwrap_or(0);
        // Heure locale inexistante (passage à l'heure d'été) : résolution « compatible », le début
        // glisse après le saut.
        let start: Zoned = day
            .at(hour, minute, 0, 0)
            .to_zoned(tz.clone())
            .map_err(|_| Error::Invalid("heure locale impossible à résoudre".into()))?;
        let start = from_jiff(start.timestamp())?;
        let end = start + time::Duration::minutes(i64::from(self.duration_minutes));
        Ok(Some(Opening { start, end }))
    }

    /// Ouverture en cours à l'instant `at`, s'il y en a une.
    pub fn open_at(&self, at: OffsetDateTime) -> Result<Option<Opening>> {
        let tz = self.validate()?;
        let local = to_jiff(at)?.to_zoned(tz.clone());
        let today = local.date();
        // Une fenêtre d'au plus 24 h ouverte maintenant a commencé aujourd'hui ou hier (heure locale).
        let yesterday = today
            .yesterday()
            .map_err(|_| Error::Invalid("date hors des bornes".into()))?;
        for day in [yesterday, today] {
            if let Some(opening) = self.opening_on(&tz, day)?
                && opening.start <= at
                && at < opening.end
            {
                return Ok(Some(opening));
            }
        }
        Ok(None)
    }

    /// Prochaine ouverture qui commence après `at` (dans les 8 jours).
    pub fn next_opening_after(&self, at: OffsetDateTime) -> Result<Option<Opening>> {
        let tz = self.validate()?;
        let mut day = to_jiff(at)?.to_zoned(tz.clone()).date();
        for _ in 0..9 {
            if let Some(opening) = self.opening_on(&tz, day)?
                && opening.start > at
            {
                return Ok(Some(opening));
            }
            day = day
                .tomorrow()
                .map_err(|_| Error::Invalid("date hors des bornes".into()))?;
        }
        Ok(None)
    }

    /// Jours cochés, par leur nom anglais (`monday`…).
    pub fn day_names(&self) -> Vec<&'static str> {
        DAY_NAMES
            .iter()
            .enumerate()
            .filter(|(i, _)| self.days_mask & (1 << i) != 0)
            .map(|(_, name)| *name)
            .collect()
    }

    /// Masque des jours depuis leurs noms (`monday`…). Un nom inconnu est refusé.
    pub fn mask_from_names<S: AsRef<str>>(names: &[S]) -> Result<u8> {
        let mut mask = 0u8;
        for name in names {
            let index = DAY_NAMES
                .iter()
                .position(|d| *d == name.as_ref())
                .ok_or_else(|| Error::Invalid(format!("jour inconnu : {:?}", name.as_ref())))?;
            mask |= 1 << index;
        }
        Ok(mask)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaintenanceWindow {
    pub id: MaintenanceWindowId,
    pub name: String,
    pub rule: WindowRule,
    pub created_by: String,
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone)]
pub struct NewMaintenanceWindow {
    pub name: String,
    pub rule: WindowRule,
}

#[derive(Debug, Clone, Default)]
pub struct MaintenanceWindowUpdate {
    pub name: Option<String>,
    pub rule: Option<WindowRule>,
}

#[derive(sqlx::FromRow)]
struct WindowRow {
    id: Uuid,
    name: String,
    timezone: String,
    days_mask: i16,
    start_minute: i32,
    duration_minutes: i32,
    created_by: String,
    created_at: OffsetDateTime,
}

impl From<WindowRow> for MaintenanceWindow {
    fn from(row: WindowRow) -> Self {
        Self {
            id: MaintenanceWindowId(row.id),
            name: row.name,
            rule: WindowRule {
                timezone: row.timezone,
                days_mask: u8::try_from(row.days_mask).unwrap_or(0),
                start_minute: u32::try_from(row.start_minute).unwrap_or(0),
                duration_minutes: u32::try_from(row.duration_minutes).unwrap_or(0),
            },
            created_by: row.created_by,
            created_at: row.created_at,
        }
    }
}

const WINDOW_COLUMNS: &str =
    "id, name, timezone, days_mask, start_minute, duration_minutes, created_by, created_at";

fn rule_details(name: &str, rule: &WindowRule) -> serde_json::Value {
    json!({
        "name": name,
        "timezone": rule.timezone,
        "days": rule.day_names(),
        "start_minute": rule.start_minute,
        "duration_minutes": rule.duration_minutes,
    })
}

impl Database {
    pub async fn create_maintenance_window(
        &self,
        scope: &OrgScope,
        request: NewMaintenanceWindow,
    ) -> Result<MaintenanceWindow> {
        let name = clean_name("nom de la fenêtre", &request.name)?;
        request.rule.validate()?;
        let mut tx = self.begin_write(scope).await?;
        let row: WindowRow = sqlx::query_as(&format!(
            "INSERT INTO rmm.maintenance_windows (id, organization_id, name, timezone, days_mask, \
             start_minute, duration_minutes, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING {WINDOW_COLUMNS}"
        ))
        .bind(MaintenanceWindowId::new_random().0)
        .bind(scope.org_id().as_str())
        .bind(&name)
        .bind(&request.rule.timezone)
        .bind(i16::from(request.rule.days_mask))
        .bind(i32::try_from(request.rule.start_minute).unwrap_or(0))
        .bind(i32::try_from(request.rule.duration_minutes).unwrap_or(0))
        .bind(scope.actor().id())
        .fetch_one(tx.conn())
        .await?;
        let window = MaintenanceWindow::from(row);
        tx.commit(
            AuditEvent::new("maintenance_window.create")
                .target("maintenance_window", window.id)
                .details(rule_details(&window.name, &window.rule)),
        )
        .await?;
        Ok(window)
    }

    pub async fn get_maintenance_window(
        &self,
        scope: &OrgScope,
        id: MaintenanceWindowId,
    ) -> Result<MaintenanceWindow> {
        let row: WindowRow = sqlx::query_as(&format!(
            "SELECT {WINDOW_COLUMNS} FROM rmm.maintenance_windows \
             WHERE organization_id = $1 AND id = $2"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(self.pool())
        .await?
        .ok_or(Error::NotFound)?;
        Ok(row.into())
    }

    pub async fn list_maintenance_windows(
        &self,
        scope: &OrgScope,
        page: PageRequest,
    ) -> Result<Page<MaintenanceWindow>> {
        let rows: Vec<WindowRow> = sqlx::query_as(&format!(
            "SELECT {WINDOW_COLUMNS} FROM rmm.maintenance_windows WHERE organization_id = $1 \
             ORDER BY lower(name), id LIMIT $2 OFFSET $3"
        ))
        .bind(scope.org_id().as_str())
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .fetch_all(self.pool())
        .await?;
        Ok(page.into_page(rows.into_iter().map(Into::into).collect()))
    }

    pub async fn update_maintenance_window(
        &self,
        scope: &OrgScope,
        id: MaintenanceWindowId,
        update: MaintenanceWindowUpdate,
    ) -> Result<MaintenanceWindow> {
        let name = update
            .name
            .as_deref()
            .map(|n| clean_name("nom de la fenêtre", n))
            .transpose()?;
        if let Some(rule) = &update.rule {
            rule.validate()?;
        }
        let rule = update.rule.as_ref();
        let mut tx = self.begin_write(scope).await?;
        let row: WindowRow = sqlx::query_as(&format!(
            "UPDATE rmm.maintenance_windows SET name = COALESCE($3, name), \
             timezone = COALESCE($4, timezone), days_mask = COALESCE($5, days_mask), \
             start_minute = COALESCE($6, start_minute), \
             duration_minutes = COALESCE($7, duration_minutes) \
             WHERE organization_id = $1 AND id = $2 RETURNING {WINDOW_COLUMNS}"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(name.as_deref())
        .bind(rule.map(|r| r.timezone.as_str()))
        .bind(rule.map(|r| i16::from(r.days_mask)))
        .bind(rule.map(|r| i32::try_from(r.start_minute).unwrap_or(0)))
        .bind(rule.map(|r| i32::try_from(r.duration_minutes).unwrap_or(0)))
        .fetch_optional(tx.conn())
        .await?
        .ok_or(Error::NotFound)?;
        let window = MaintenanceWindow::from(row);
        tx.commit(
            AuditEvent::new("maintenance_window.update")
                .target("maintenance_window", window.id)
                .details(rule_details(&window.name, &window.rule)),
        )
        .await?;
        Ok(window)
    }

    /// Supprime une fenêtre. Refusé ([`Error::Conflict`]) tant qu'un déploiement **actif** s'y
    /// rattache ; les déploiements terminés la perdent (ils gardent le reste de leur historique).
    /// Chacun reçoit dans son journal un événement [`WINDOW_DELETED_EVENT`] : sa relance est
    /// ensuite refusée ([`Database::retry_deployment`]), elle partirait sinon hors de toute
    /// fenêtre.
    pub async fn delete_maintenance_window(
        &self,
        scope: &OrgScope,
        id: MaintenanceWindowId,
    ) -> Result<()> {
        let mut tx = self.begin_write(scope).await?;
        let active: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM rmm.deployments WHERE organization_id = $1 \
             AND maintenance_window_id = $2 AND status IN ('scheduled', 'running') LIMIT 1",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(tx.conn())
        .await?;
        if active.is_some() {
            return Err(Error::Conflict(
                "un déploiement actif utilise cette fenêtre de maintenance",
            ));
        }
        sqlx::query(
            "INSERT INTO rmm.deployment_events \
             (organization_id, deployment_id, occurred_at, kind, message) \
             SELECT organization_id, id, now(), $3, $4 FROM rmm.deployments \
             WHERE organization_id = $1 AND maintenance_window_id = $2",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(WINDOW_DELETED_EVENT)
        .bind("fenêtre de maintenance supprimée : le déploiement ne peut plus être relancé")
        .execute(tx.conn())
        .await?;
        sqlx::query(
            "UPDATE rmm.deployments SET maintenance_window_id = NULL \
             WHERE organization_id = $1 AND maintenance_window_id = $2",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .execute(tx.conn())
        .await?;
        let done = sqlx::query(
            "DELETE FROM rmm.maintenance_windows WHERE organization_id = $1 AND id = $2",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .execute(tx.conn())
        .await?;
        if done.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        tx.commit(AuditEvent::new("maintenance_window.delete").target("maintenance_window", id))
            .await
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    fn paris_22h_4h() -> WindowRule {
        WindowRule {
            timezone: "Europe/Paris".into(),
            days_mask: 0x7f,
            start_minute: 22 * 60,
            duration_minutes: 4 * 60,
        }
    }

    #[test]
    fn une_fenetre_de_22_h_n_est_pas_ouverte_a_14_h() {
        let rule = paris_22h_4h();
        // 14 h à Paris (hiver, UTC+1) = 13 h UTC.
        assert_eq!(
            rule.open_at(datetime!(2026-12-01 13:00 UTC))
                .expect("calcul"),
            None
        );
        // 22 h 30 à Paris = 21 h 30 UTC : ouverte, jusqu'à 2 h (1 h UTC le lendemain).
        let opening = rule
            .open_at(datetime!(2026-12-01 21:30 UTC))
            .expect("calcul")
            .expect("ouverte");
        assert_eq!(opening.start, datetime!(2026-12-01 21:00 UTC));
        assert_eq!(opening.end, datetime!(2026-12-02 01:00 UTC));
        // 1 h 30 à Paris le lendemain : encore la fenêtre de la veille (passage de minuit).
        assert!(
            rule.open_at(datetime!(2026-12-02 00:30 UTC))
                .expect("calcul")
                .is_some()
        );
        // 2 h à Paris : close.
        assert_eq!(
            rule.open_at(datetime!(2026-12-02 01:00 UTC))
                .expect("calcul"),
            None
        );
    }

    #[test]
    fn le_fuseau_suit_l_heure_d_ete() {
        let rule = paris_22h_4h();
        // Été (UTC+2) : 22 h à Paris = 20 h UTC.
        let opening = rule
            .open_at(datetime!(2026-07-01 20:15 UTC))
            .expect("calcul")
            .expect("ouverte");
        assert_eq!(opening.start, datetime!(2026-07-01 20:00 UTC));
        // Le même instant UTC dans un autre fuseau n'est pas dans la fenêtre.
        let tokyo = WindowRule {
            timezone: "Asia/Tokyo".into(),
            ..rule
        };
        assert_eq!(
            tokyo
                .open_at(datetime!(2026-07-01 20:15 UTC))
                .expect("calcul"),
            None
        );
    }

    #[test]
    fn seuls_les_jours_coches_ouvrent() {
        // Samedi et dimanche seulement, 9 h – 12 h, UTC.
        let rule = WindowRule {
            timezone: "UTC".into(),
            days_mask: WindowRule::mask_from_names(&["saturday", "sunday"]).expect("jours"),
            start_minute: 9 * 60,
            duration_minutes: 180,
        };
        assert_eq!(rule.day_names(), vec!["saturday", "sunday"]);
        // 2026-12-04 est un vendredi.
        assert_eq!(
            rule.open_at(datetime!(2026-12-04 10:00 UTC))
                .expect("calcul"),
            None
        );
        assert!(
            rule.open_at(datetime!(2026-12-05 10:00 UTC))
                .expect("calcul")
                .is_some()
        );
        let next = rule
            .next_opening_after(datetime!(2026-12-04 10:00 UTC))
            .expect("calcul")
            .expect("prochaine");
        assert_eq!(next.start, datetime!(2026-12-05 09:00 UTC));
    }

    #[test]
    fn une_regle_invalide_est_refusee() {
        let base = paris_22h_4h();
        for rule in [
            WindowRule {
                timezone: "Europe/Atlantide".into(),
                ..base.clone()
            },
            WindowRule {
                days_mask: 0,
                ..base.clone()
            },
            WindowRule {
                start_minute: 1440,
                ..base.clone()
            },
            WindowRule {
                duration_minutes: 0,
                ..base.clone()
            },
            WindowRule {
                duration_minutes: 1441,
                ..base.clone()
            },
        ] {
            assert!(rule.validate().is_err(), "{rule:?}");
        }
        assert!(WindowRule::mask_from_names(&["lundi"]).is_err());
    }
}
