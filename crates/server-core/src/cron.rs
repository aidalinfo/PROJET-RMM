//! Récurrence des tâches planifiées (issue #98, ADR 0029) : expression cron à cinq champs, évaluée
//! dans un fuseau horaire IANA explicite.
//!
//! `minute heure jour-du-mois mois jour-de-la-semaine`, chaque champ étant `*`, une valeur, un
//! intervalle `a-b`, une liste `a,b`, avec un pas facultatif (`*/15`, `8-18/2`). Mois et jours
//! acceptent leurs noms anglais abrégés (`jan`, `mon`) ; dimanche vaut `0` ou `7`. Comme pour cron,
//! quand le jour du mois **et** le jour de la semaine sont restreints, un jour qui satisfait l'un ou
//! l'autre convient.
//!
//! Les heures sont locales au fuseau, changements d'heure compris : une heure qui n'existe pas
//! (passage à l'heure d'été) glisse après le saut, une heure qui existe deux fois (retour à l'heure
//! d'hiver) n'est servie qu'une fois, à sa première occurrence.

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use time::OffsetDateTime;

use crate::error::{Error, Result};

/// Écart minimal entre deux passages d'une tâche.
pub const MIN_INTERVAL_MINUTES: i64 = 5;

/// Jours parcourus au plus pour trouver le passage suivant (un 29 février peut attendre 8 ans).
const MAX_DAYS_AHEAD: u32 = 366 * 8 + 2;

const MONTH_NAMES: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
const DAY_NAMES: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

/// Expression cron analysée. Chaque champ est un ensemble de bits (bit `n` = valeur `n`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronSchedule {
    minutes: u64,
    hours: u32,
    days_of_month: u32,
    months: u16,
    /// Bit 0 = dimanche … bit 6 = samedi.
    days_of_week: u8,
    /// Le champ commence par `*` : il ne restreint rien (règle « l'un ou l'autre » de cron).
    any_day_of_month: bool,
    any_day_of_week: bool,
}

fn invalid(message: impl Into<String>) -> Error {
    Error::Invalid(format!("récurrence : {}", message.into()))
}

fn to_jiff(at: OffsetDateTime) -> Result<Timestamp> {
    Timestamp::from_nanosecond(at.unix_timestamp_nanos())
        .map_err(|_| Error::Invalid("date hors des bornes du calcul de fuseau".into()))
}

fn from_jiff(at: Timestamp) -> Result<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp_nanos(at.as_nanosecond())
        .map_err(|_| Error::Invalid("date hors des bornes du calcul de fuseau".into()))
}

/// Une valeur d'un champ : nombre, ou nom abrégé si le champ en a.
fn parse_value(text: &str, names: &[&str], offset: u32) -> Option<u32> {
    if let Ok(value) = text.parse::<u32>() {
        return Some(value);
    }
    let lower = text.to_ascii_lowercase();
    names
        .iter()
        .position(|name| *name == lower)
        .and_then(|index| u32::try_from(index).ok())
        .map(|index| index + offset)
}

/// Un champ, en ensemble de bits sur `min..=max`.
fn parse_field(
    field: &str,
    label: &str,
    min: u32,
    max: u32,
    names: &[&str],
    offset: u32,
) -> Result<u64> {
    let mut bits = 0u64;
    for item in field.split(',') {
        let (range, step) = match item.split_once('/') {
            Some((range, step)) => {
                let step: u32 = step
                    .parse()
                    .ok()
                    .filter(|s| *s > 0)
                    .ok_or_else(|| invalid(format!("{label} : pas invalide dans {item:?}")))?;
                (range, step)
            }
            None => (item, 1),
        };
        let (start, end) = if range == "*" {
            (min, max)
        } else if let Some((a, b)) = range.split_once('-') {
            let a = parse_value(a, names, offset);
            let b = parse_value(b, names, offset);
            match (a, b) {
                (Some(a), Some(b)) => (a, b),
                _ => return Err(invalid(format!("{label} : intervalle invalide {item:?}"))),
            }
        } else {
            let value = parse_value(range, names, offset)
                .ok_or_else(|| invalid(format!("{label} : valeur invalide {item:?}")))?;
            // `5/15` : de 5 à la fin, par pas de 15.
            if item.contains('/') {
                (value, max)
            } else {
                (value, value)
            }
        };
        if start < min || end > max || start > end {
            return Err(invalid(format!("{label} : {item:?} hors de {min} à {max}")));
        }
        let mut value = start;
        while value <= end {
            bits |= 1 << value;
            value += step;
        }
    }
    Ok(bits)
}

impl CronSchedule {
    /// Analyse une expression à cinq champs séparés par des espaces.
    pub fn parse(expression: &str) -> Result<Self> {
        let fields: Vec<&str> = expression.split_whitespace().collect();
        let [minute, hour, day_of_month, month, day_of_week] = fields.as_slice() else {
            return Err(invalid(
                "cinq champs attendus : minute heure jour-du-mois mois jour-de-la-semaine",
            ));
        };
        let minutes = parse_field(minute, "minute", 0, 59, &[], 0)?;
        let hours = parse_field(hour, "heure", 0, 23, &[], 0)?;
        let days_of_month = parse_field(day_of_month, "jour du mois", 1, 31, &[], 0)?;
        let months = parse_field(month, "mois", 1, 12, &MONTH_NAMES, 1)?;
        let mut days_of_week = parse_field(day_of_week, "jour de la semaine", 0, 7, &DAY_NAMES, 0)?;
        // 7 = dimanche.
        if days_of_week & (1 << 7) != 0 {
            days_of_week = (days_of_week | 1) & 0x7f;
        }
        Ok(Self {
            minutes,
            hours: u32::try_from(hours).unwrap_or(0),
            days_of_month: u32::try_from(days_of_month).unwrap_or(0),
            months: u16::try_from(months).unwrap_or(0),
            days_of_week: u8::try_from(days_of_week).unwrap_or(0),
            any_day_of_month: day_of_month.starts_with('*'),
            any_day_of_week: day_of_week.starts_with('*'),
        })
    }

    fn matches_day(&self, day: Date) -> bool {
        let month = u32::try_from(day.month()).unwrap_or(0);
        if self.months & (1 << month) == 0 {
            return false;
        }
        let dom = self.days_of_month & (1 << u32::try_from(day.day()).unwrap_or(0)) != 0;
        let dow = self.days_of_week & (1 << day.weekday().to_sunday_zero_offset()) != 0;
        match (self.any_day_of_month, self.any_day_of_week) {
            (true, true) => true,
            (true, false) => dow,
            (false, true) => dom,
            (false, false) => dom || dow,
        }
    }

    /// Premier passage strictement après `after`, dans le fuseau `tz`. `None` si l'expression ne
    /// désigne aucun jour réel (`0 0 31 2 *`).
    pub fn next_after(
        &self,
        tz: &TimeZone,
        after: OffsetDateTime,
    ) -> Result<Option<OffsetDateTime>> {
        let after_ts = to_jiff(after)?;
        let local = after_ts.to_zoned(tz.clone()).datetime();
        // Un changement d'heure décale l'heure locale de quelques heures au plus : une heure
        // locale antérieure à ce plancher tombe forcément avant `after`, inutile de la résoudre.
        let floor = local
            .checked_sub(jiff::SignedDuration::from_hours(3))
            .unwrap_or(local);
        let mut day = floor.date();
        for _ in 0..MAX_DAYS_AHEAD {
            if self.matches_day(day) {
                for hour in 0..24i8 {
                    if self.hours & (1 << hour) == 0 {
                        continue;
                    }
                    for minute in 0..60i8 {
                        if self.minutes & (1 << minute) == 0 {
                            continue;
                        }
                        let civil = day.at(hour, minute, 0, 0);
                        if civil < floor {
                            continue;
                        }
                        // Résolution « compatible » : une heure inexistante glisse après le saut,
                        // une heure ambiguë prend sa première occurrence.
                        let at = civil
                            .to_zoned(tz.clone())
                            .map_err(|_| invalid("heure locale impossible à résoudre"))?
                            .timestamp();
                        if at > after_ts {
                            return from_jiff(at).map(Some);
                        }
                    }
                }
            }
            day = match day.tomorrow() {
                Ok(next) => next,
                Err(_) => return Ok(None),
            };
        }
        Ok(None)
    }

    /// Vérifie qu'une tâche réglée ainsi passe bien, et jamais à moins de
    /// [`MIN_INTERVAL_MINUTES`] d'intervalle (sur ses passages de l'année qui suit `from`).
    pub fn check_period(&self, tz: &TimeZone, from: OffsetDateTime) -> Result<OffsetDateTime> {
        let first = self
            .next_after(tz, from)?
            .ok_or_else(|| invalid("l'expression ne désigne aucune date"))?;
        // Les écarts se répètent d'un jour à l'autre : deux jours de passages suffisent, plus les
        // changements d'heure qui ne réduisent jamais un écart sous celui de l'heure locale.
        let mut previous = first;
        let horizon = first + time::Duration::days(2);
        while let Some(next) = self.next_after(tz, previous)? {
            if next > horizon {
                break;
            }
            if next - previous < time::Duration::minutes(MIN_INTERVAL_MINUTES) {
                return Err(invalid(format!(
                    "au plus un passage toutes les {MIN_INTERVAL_MINUTES} minutes"
                )));
            }
            previous = next;
        }
        Ok(first)
    }
}

/// Fuseau IANA connu de la base embarquée.
pub fn time_zone(name: &str) -> Result<TimeZone> {
    TimeZone::get(name).map_err(|_| Error::Invalid(format!("fuseau horaire inconnu : {name:?}")))
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    fn next(expression: &str, tz: &str, after: OffsetDateTime) -> OffsetDateTime {
        CronSchedule::parse(expression)
            .expect("expression")
            .next_after(&time_zone(tz).expect("fuseau"), after)
            .expect("calcul")
            .expect("passage")
    }

    #[test]
    fn chaque_jour_a_3_h_dans_le_fuseau() {
        // Hiver à Paris (UTC+1) : 3 h locales = 2 h UTC.
        assert_eq!(
            next("0 3 * * *", "Europe/Paris", datetime!(2026-12-07 10:00 UTC)),
            datetime!(2026-12-08 02:00 UTC)
        );
        // Été (UTC+2) : 1 h UTC.
        assert_eq!(
            next("0 3 * * *", "Europe/Paris", datetime!(2026-07-01 00:00 UTC)),
            datetime!(2026-07-01 01:00 UTC)
        );
    }

    #[test]
    fn le_passage_suivant_est_strictement_apres() {
        assert_eq!(
            next("30 9 * * *", "UTC", datetime!(2026-12-07 09:30 UTC)),
            datetime!(2026-12-08 09:30 UTC)
        );
        assert_eq!(
            next("*/15 * * * *", "UTC", datetime!(2026-12-07 09:30:01 UTC)),
            datetime!(2026-12-07 09:45 UTC)
        );
    }

    #[test]
    fn listes_intervalles_pas_et_noms() {
        // Du lundi au vendredi, 8 h à 18 h toutes les 2 h ; 2026-12-05 est un samedi.
        assert_eq!(
            next(
                "0 8-18/2 * * mon-fri",
                "UTC",
                datetime!(2026-12-05 12:00 UTC)
            ),
            datetime!(2026-12-07 08:00 UTC)
        );
        assert_eq!(
            next("0 8-18/2 * * 1-5", "UTC", datetime!(2026-12-07 08:00 UTC)),
            datetime!(2026-12-07 10:00 UTC)
        );
        // Dimanche = 0 ou 7.
        assert_eq!(
            next("0 0 * * 7", "UTC", datetime!(2026-12-07 00:00 UTC)),
            next("0 0 * * sun", "UTC", datetime!(2026-12-07 00:00 UTC)),
        );
        assert_eq!(
            next("0 0 * * 0", "UTC", datetime!(2026-12-07 00:00 UTC)),
            datetime!(2026-12-13 00:00 UTC)
        );
        // Le 1er et le 15 de janvier.
        assert_eq!(
            next("0 0 1,15 jan *", "UTC", datetime!(2026-12-07 00:00 UTC)),
            datetime!(2027-01-01 00:00 UTC)
        );
    }

    #[test]
    fn jour_du_mois_ou_jour_de_la_semaine() {
        // Le 1er du mois OU le lundi (règle cron) : après le samedi 5, le lundi 7 vient avant le 1er.
        assert_eq!(
            next("0 0 1 * mon", "UTC", datetime!(2026-12-05 00:00 UTC)),
            datetime!(2026-12-07 00:00 UTC)
        );
        // Jour du mois seul restreint : le jour de la semaine ne compte pas.
        assert_eq!(
            next("0 0 1 * *", "UTC", datetime!(2026-12-05 00:00 UTC)),
            datetime!(2027-01-01 00:00 UTC)
        );
    }

    #[test]
    fn heure_inexistante_au_passage_a_l_heure_d_ete() {
        // 28 mars 2027 à Paris : 2 h → 3 h. 2 h 30 n'existe pas, le passage glisse à 3 h 30 (1 h 30 UTC).
        assert_eq!(
            next(
                "30 2 * * *",
                "Europe/Paris",
                datetime!(2027-03-27 12:00 UTC)
            ),
            datetime!(2027-03-28 01:30 UTC)
        );
        // Et le lendemain, à nouveau 2 h 30 locales (0 h 30 UTC), sans doublon.
        assert_eq!(
            next(
                "30 2 * * *",
                "Europe/Paris",
                datetime!(2027-03-28 01:30 UTC)
            ),
            datetime!(2027-03-29 00:30 UTC)
        );
    }

    #[test]
    fn heure_ambigue_au_retour_a_l_heure_d_hiver_servie_une_fois() {
        // 31 octobre 2027 à Paris : 3 h → 2 h. 2 h 30 existe deux fois ; seule la première compte
        // (0 h 30 UTC), le passage suivant est le lendemain (1 h 30 UTC).
        let first = next(
            "30 2 * * *",
            "Europe/Paris",
            datetime!(2027-10-30 12:00 UTC),
        );
        assert_eq!(first, datetime!(2027-10-31 00:30 UTC));
        assert_eq!(
            next("30 2 * * *", "Europe/Paris", first),
            datetime!(2027-11-01 01:30 UTC)
        );
    }

    #[test]
    fn une_date_impossible_ne_passe_jamais() {
        let schedule = CronSchedule::parse("0 0 31 2 *").expect("expression");
        let utc = time_zone("UTC").expect("fuseau");
        assert_eq!(
            schedule
                .next_after(&utc, datetime!(2026-12-07 00:00 UTC))
                .expect("calcul"),
            None
        );
        assert!(
            schedule
                .check_period(&utc, datetime!(2026-12-07 00:00 UTC))
                .is_err()
        );
        // Le 29 février finit par revenir.
        assert_eq!(
            next("0 0 29 2 *", "UTC", datetime!(2026-12-07 00:00 UTC)),
            datetime!(2028-02-29 00:00 UTC)
        );
    }

    #[test]
    fn une_periode_trop_courte_est_refusee() {
        let utc = time_zone("UTC").expect("fuseau");
        let from = datetime!(2026-12-07 00:00 UTC);
        for expression in ["* * * * *", "*/2 * * * *", "0,3 * * * *", "58,59 * * * *"] {
            assert!(
                CronSchedule::parse(expression)
                    .expect("expression")
                    .check_period(&utc, from)
                    .is_err(),
                "{expression}"
            );
        }
        for expression in ["*/5 * * * *", "0 3 * * *", "0 6 * * 1"] {
            assert!(
                CronSchedule::parse(expression)
                    .expect("expression")
                    .check_period(&utc, from)
                    .is_ok(),
                "{expression}"
            );
        }
    }

    #[test]
    fn une_expression_invalide_est_refusee() {
        for expression in [
            "",
            "0 3 * *",
            "0 3 * * * *",
            "60 * * * *",
            "0 24 * * *",
            "0 0 0 * *",
            "0 0 * 13 *",
            "0 0 * * 8",
            "*/0 * * * *",
            "5-1 * * * *",
            "a * * * *",
            "0 0 * foo *",
        ] {
            assert!(CronSchedule::parse(expression).is_err(), "{expression:?}");
        }
        assert!(time_zone("Europe/Atlantide").is_err());
    }
}
