//! Construction de la requête XPath passée à `EvtQuery`.
//!
//! La requête suit la forme produite par l'Observateur d'événements :
//! `*[System[(Level=1 or Level=2) and Provider[@Name='X'] and (EventID=7036) and
//! TimeCreated[@SystemTime>='…' and @SystemTime<='…'] and EventRecordID<n]]`.
//!
//! Seuls les noms de fournisseurs sont des chaînes libres : ils passent par [`xpath_literal`],
//! qui les enferme dans un littéral XPath sans échappement possible (XPath 1.0 n'en a pas) et
//! refuse ce qui ne peut pas l'être. Les autres valeurs sont des nombres ou des dates formatées
//! ici.

use chrono::{DateTime, SecondsFormat, Utc};

use super::{EventFilter, EventLogError};

/// Nombre maximal de valeurs (fournisseurs + identifiants) dans un filtre.
///
/// Le dialecte XPath du journal d'événements limite la complexité d'une requête ; la borne exacte
/// est à mesurer sur une vraie machine (ADR 0001). 20 valeurs, plus 6 niveaux bruts, 2 bornes de
/// date et le curseur, restent sous 32 expressions.
pub const MAX_FILTER_VALUES: usize = 20;

/// Longueur maximale d'un nom de fournisseur.
const MAX_PROVIDER_LEN: usize = 256;

/// Construit la requête XPath d'un filtre ; `cursor` restreint aux enregistrements strictement
/// plus anciens (`EventRecordID < cursor`).
pub fn build_query(filter: &EventFilter, cursor: Option<u64>) -> Result<String, EventLogError> {
    if filter.providers.len() + filter.event_ids.len() > MAX_FILTER_VALUES {
        return Err(EventLogError::InvalidFilter {
            field: "providers/event_ids",
            reason: "trop de valeurs pour une requête",
        });
    }

    let mut clauses: Vec<String> = Vec::new();

    let mut levels: Vec<u8> = filter
        .levels
        .iter()
        .flat_map(|level| level.raw_values().iter().copied())
        .collect();
    levels.sort_unstable();
    levels.dedup();
    if !levels.is_empty() {
        let terms: Vec<String> = levels.iter().map(|v| format!("Level={v}")).collect();
        clauses.push(format!("({})", terms.join(" or ")));
    }

    if !filter.providers.is_empty() {
        let mut terms = Vec::with_capacity(filter.providers.len());
        for provider in &filter.providers {
            validate_provider(provider)?;
            terms.push(format!("@Name={}", xpath_literal(provider)?));
        }
        clauses.push(format!("Provider[{}]", terms.join(" or ")));
    }

    if !filter.event_ids.is_empty() {
        let mut ids = filter.event_ids.clone();
        ids.sort_unstable();
        ids.dedup();
        let terms: Vec<String> = ids.iter().map(|id| format!("EventID={id}")).collect();
        clauses.push(format!("({})", terms.join(" or ")));
    }

    if let (Some(since), Some(until)) = (filter.since, filter.until)
        && since > until
    {
        return Err(EventLogError::InvalidFilter {
            field: "since/until",
            reason: "la borne basse est après la borne haute",
        });
    }
    let mut bounds = Vec::new();
    if let Some(since) = filter.since {
        bounds.push(format!("@SystemTime>='{}'", format_time(since)));
    }
    if let Some(until) = filter.until {
        bounds.push(format!("@SystemTime<='{}'", format_time(until)));
    }
    if !bounds.is_empty() {
        clauses.push(format!("TimeCreated[{}]", bounds.join(" and ")));
    }

    if let Some(cursor) = cursor {
        clauses.push(format!("EventRecordID<{cursor}"));
    }

    if clauses.is_empty() {
        Ok("*".to_owned())
    } else {
        Ok(format!("*[System[{}]]", clauses.join(" and ")))
    }
}

/// Date au format attendu par `TimeCreated/@SystemTime` (UTC, millisecondes, comme
/// l'Observateur d'événements).
fn format_time(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn validate_provider(provider: &str) -> Result<(), EventLogError> {
    if provider.is_empty() || provider.chars().count() > MAX_PROVIDER_LEN {
        return Err(EventLogError::InvalidFilter {
            field: "providers",
            reason: "nom de fournisseur vide ou trop long",
        });
    }
    if provider.chars().any(char::is_control) {
        return Err(EventLogError::InvalidFilter {
            field: "providers",
            reason: "caractère de contrôle dans un nom de fournisseur",
        });
    }
    Ok(())
}

/// Enferme une valeur dans un littéral XPath 1.0.
///
/// XPath 1.0 n'a pas d'échappement dans un littéral : on prend l'apostrophe comme délimiteur si
/// la valeur n'en contient pas, sinon le guillemet ; une valeur qui contient les deux est refusée
/// (le recours à `concat()` n'est pas garanti par le dialecte du journal d'événements). Dans un
/// littéral, les crochets, `@`, `=` ou `or` ne sont que du texte : rien ne peut sortir du
/// littéral.
pub fn xpath_literal(value: &str) -> Result<String, EventLogError> {
    if !value.contains('\'') {
        Ok(format!("'{value}'"))
    } else if !value.contains('"') {
        Ok(format!("\"{value}\""))
    } else {
        Err(EventLogError::InvalidFilter {
            field: "providers",
            reason: "un nom ne peut pas contenir à la fois ' et \"",
        })
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;
    use crate::eventlog::Level;

    fn at(h: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 26, h, 0, 0)
            .single()
            .expect("date")
    }

    #[test]
    fn un_filtre_vide_selectionne_tout() {
        assert_eq!(build_query(&EventFilter::default(), None), Ok("*".into()));
    }

    #[test]
    fn filtre_par_niveaux_information_inclut_log_always() {
        let filter = EventFilter {
            levels: vec![
                Level::Information,
                Level::Critical,
                Level::Error,
                Level::Error,
            ],
            ..Default::default()
        };
        assert_eq!(
            build_query(&filter, None),
            Ok("*[System[(Level=0 or Level=1 or Level=2 or Level=4)]]".into())
        );
    }

    #[test]
    fn filtre_par_chaque_niveau() {
        for (level, expected) in [
            (Level::Critical, "*[System[(Level=1)]]"),
            (Level::Error, "*[System[(Level=2)]]"),
            (Level::Warning, "*[System[(Level=3)]]"),
            (Level::Information, "*[System[(Level=0 or Level=4)]]"),
            (Level::Verbose, "*[System[(Level=5)]]"),
        ] {
            let filter = EventFilter {
                levels: vec![level],
                ..Default::default()
            };
            assert_eq!(build_query(&filter, None), Ok(expected.into()));
        }
    }

    #[test]
    fn filtre_par_fournisseurs() {
        let filter = EventFilter {
            providers: vec![
                "Service Control Manager".into(),
                "Microsoft-Windows-Kernel-General".into(),
            ],
            ..Default::default()
        };
        assert_eq!(
            build_query(&filter, None),
            Ok("*[System[Provider[@Name='Service Control Manager' or \
                @Name='Microsoft-Windows-Kernel-General']]]"
                .into())
        );
    }

    #[test]
    fn filtre_par_identifiants() {
        let filter = EventFilter {
            event_ids: vec![7036, 4624, 7036],
            ..Default::default()
        };
        assert_eq!(
            build_query(&filter, None),
            Ok("*[System[(EventID=4624 or EventID=7036)]]".into())
        );
    }

    #[test]
    fn filtre_par_plage_de_dates() {
        let since = EventFilter {
            since: Some(at(8)),
            ..Default::default()
        };
        assert_eq!(
            build_query(&since, None),
            Ok("*[System[TimeCreated[@SystemTime>='2026-11-26T08:00:00.000Z']]]".into())
        );
        let until = EventFilter {
            until: Some(at(9)),
            ..Default::default()
        };
        assert_eq!(
            build_query(&until, None),
            Ok("*[System[TimeCreated[@SystemTime<='2026-11-26T09:00:00.000Z']]]".into())
        );
        let both = EventFilter {
            since: Some(at(8)),
            until: Some(at(9)),
            ..Default::default()
        };
        assert_eq!(
            build_query(&both, None),
            Ok(
                "*[System[TimeCreated[@SystemTime>='2026-11-26T08:00:00.000Z' and \
                @SystemTime<='2026-11-26T09:00:00.000Z']]]"
                    .into()
            )
        );
    }

    #[test]
    fn une_plage_inversee_est_refusee() {
        let filter = EventFilter {
            since: Some(at(9)),
            until: Some(at(8)),
            ..Default::default()
        };
        assert!(matches!(
            build_query(&filter, None),
            Err(EventLogError::InvalidFilter { .. })
        ));
    }

    #[test]
    fn le_curseur_seul_restreint_aux_plus_anciens() {
        assert_eq!(
            build_query(&EventFilter::default(), Some(12345)),
            Ok("*[System[EventRecordID<12345]]".into())
        );
    }

    #[test]
    fn toutes_les_clauses_combinees() {
        let filter = EventFilter {
            levels: vec![Level::Error],
            providers: vec!["Disk".into()],
            event_ids: vec![7],
            since: Some(at(8)),
            until: Some(at(9)),
        };
        assert_eq!(
            build_query(&filter, Some(99)),
            Ok(
                "*[System[(Level=2) and Provider[@Name='Disk'] and (EventID=7) and \
                TimeCreated[@SystemTime>='2026-11-26T08:00:00.000Z' and \
                @SystemTime<='2026-11-26T09:00:00.000Z'] and EventRecordID<99]]"
                    .into()
            )
        );
    }

    #[test]
    fn un_fournisseur_avec_apostrophe_est_mis_entre_guillemets() {
        let filter = EventFilter {
            providers: vec!["O'Brien Tools".into()],
            ..Default::default()
        };
        assert_eq!(
            build_query(&filter, None),
            Ok("*[System[Provider[@Name=\"O'Brien Tools\"]]]".into())
        );
    }

    #[test]
    fn une_tentative_d_injection_reste_dans_le_litteral() {
        // Sans apostrophe : la valeur entière reste entre apostrophes, crochets compris.
        let filter = EventFilter {
            providers: vec!["x] or 1=1 or Provider[@Name=\"y".into()],
            ..Default::default()
        };
        assert_eq!(
            build_query(&filter, None),
            Ok("*[System[Provider[@Name='x] or 1=1 or Provider[@Name=\"y']]]".into())
        );
    }

    #[test]
    fn une_valeur_avec_les_deux_quotes_est_refusee() {
        let filter = EventFilter {
            providers: vec!["x' or @Name=\"y".into()],
            ..Default::default()
        };
        assert!(matches!(
            build_query(&filter, None),
            Err(EventLogError::InvalidFilter {
                field: "providers",
                ..
            })
        ));
    }

    #[test]
    fn un_fournisseur_vide_trop_long_ou_avec_controle_est_refuse() {
        for provider in [
            String::new(),
            "a".repeat(257),
            "a\u{0}b".into(),
            "a\nb".into(),
        ] {
            let filter = EventFilter {
                providers: vec![provider.clone()],
                ..Default::default()
            };
            assert!(
                matches!(
                    build_query(&filter, None),
                    Err(EventLogError::InvalidFilter { .. })
                ),
                "{provider:?}"
            );
        }
    }

    #[test]
    fn le_litteral_choisit_son_delimiteur() {
        assert_eq!(xpath_literal("abc"), Ok("'abc'".into()));
        assert_eq!(xpath_literal("a[b]c"), Ok("'a[b]c'".into()));
        assert_eq!(xpath_literal("a\"b"), Ok("'a\"b'".into()));
        assert_eq!(xpath_literal("a'b"), Ok("\"a'b\"".into()));
        assert!(xpath_literal("a'\"b").is_err());
    }

    #[test]
    fn trop_de_valeurs_sont_refusees() {
        let filter = EventFilter {
            providers: (0..10).map(|i| format!("P{i}")).collect(),
            event_ids: (0..11).collect(),
            ..Default::default()
        };
        assert!(matches!(
            build_query(&filter, None),
            Err(EventLogError::InvalidFilter { .. })
        ));
        let at_limit = EventFilter {
            providers: (0..10).map(|i| format!("P{i}")).collect(),
            event_ids: (0..10).collect(),
            ..Default::default()
        };
        assert!(build_query(&at_limit, None).is_ok());
    }
}
