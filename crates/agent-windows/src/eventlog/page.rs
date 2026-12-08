//! Pagination côté agent (CDC lot 3, critère 3).
//!
//! Une requête ne lit jamais plus de `taille + 1` enregistrements : le dernier ne sert qu'à savoir
//! s'il reste une page. La lecture se fait du plus récent au plus ancien ; le curseur de la page
//! suivante est l'`EventRecordID` du dernier enregistrement rendu, et la page suivante demande
//! `EventRecordID < curseur` (voir [`super::build_query`]).

use super::{EventLogError, EventPage, EventRecord, PageLimits};

/// Source d'enregistrements déjà filtrés et triés du plus récent au plus ancien.
///
/// Sous Windows : un résultat d'`EvtQuery` lu par `EvtNext`. Dans les tests : une source simulée.
pub trait RecordSource {
    /// Rend au plus `max` enregistrements suivants ; une liste vide signifie la fin.
    fn next_batch(&mut self, max: usize) -> Result<Vec<EventRecord>, EventLogError>;
}

/// Taille de page effective : la taille demandée, ramenée au maximum configuré. Une taille (ou
/// un maximum) nulle est refusée.
pub fn effective_page_size(requested: u32, limits: &PageLimits) -> Result<u32, EventLogError> {
    if limits.max_page_size == 0 {
        return Err(EventLogError::InvalidPageSize(limits.max_page_size));
    }
    if requested == 0 {
        return Err(EventLogError::InvalidPageSize(requested));
    }
    Ok(requested.min(limits.max_page_size))
}

/// Lit une page de `page_size` enregistrements dans `source`, sans jamais lui en demander plus de
/// `page_size + 1` au total.
pub fn read_page_from<S: RecordSource>(
    source: &mut S,
    page_size: u32,
) -> Result<EventPage, EventLogError> {
    if page_size == 0 {
        return Err(EventLogError::InvalidPageSize(page_size));
    }
    let page_size =
        usize::try_from(page_size).map_err(|_| EventLogError::InvalidPageSize(page_size))?;
    let wanted = page_size.saturating_add(1);
    let mut records: Vec<EventRecord> = Vec::with_capacity(wanted);
    while records.len() < wanted {
        let remaining = wanted - records.len();
        let mut batch = source.next_batch(remaining)?;
        if batch.is_empty() {
            break;
        }
        // Une source qui rendrait plus que demandé ne doit pas faire déborder la page.
        batch.truncate(remaining);
        records.extend(batch);
    }
    let has_more = records.len() > page_size;
    records.truncate(page_size);
    let next_cursor = if has_more {
        records.last().map(|record| record.record_id)
    } else {
        None
    };
    Ok(EventPage {
        records,
        next_cursor,
    })
}

/// Explique un journal désactivé au lieu d'une page vide ou d'un échec Win32 opaque : quand la
/// lecture de `channel` échoue sans cause reconnue, ou que sa première page est vide, l'état du
/// journal est consulté (`enabled`, appelé seulement dans ces cas) ; désactivé, la lecture rend
/// [`EventLogError::ChannelDisabled`]. Une cause reconnue (journal introuvable, accès refusé…) ou
/// un état illisible (`None`) laisse le résultat tel quel.
pub fn explain_disabled(
    result: Result<EventPage, EventLogError>,
    first_page: bool,
    channel: &str,
    enabled: impl FnOnce() -> Option<bool>,
) -> Result<EventPage, EventLogError> {
    let unexplained = match &result {
        Ok(page) => first_page && page.records.is_empty(),
        Err(error) => matches!(error, EventLogError::Win32 { .. }),
    };
    if unexplained && enabled() == Some(false) {
        return Err(EventLogError::ChannelDisabled(channel.to_owned()));
    }
    result
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};

    use super::*;
    use crate::eventlog::{EventFilter, Level, build_query};

    fn record(record_id: u64) -> EventRecord {
        EventRecord {
            record_id,
            channel: "System".into(),
            provider: "Test".into(),
            event_id: 1,
            qualifiers: None,
            level: Level::Information,
            level_value: 4,
            time_created: Utc
                .with_ymd_and_hms(2026, 11, 26, 8, 0, 0)
                .single()
                .expect("date"),
            computer: "PC".into(),
            user_sid: None,
            task: 0,
            keywords: 0,
            message: None,
            raw_xml: String::new(),
            reduced: false,
            time_unknown: false,
        }
    }

    /// Journal simulé : `EventRecordID` de `newest` à 1, lus du plus récent au plus ancien, par
    /// lots de `chunk` au plus (comme `EvtNext`, qui peut rendre moins que demandé). Compte ce
    /// qui a été lu.
    struct FakeLog {
        next: u64,
        chunk: usize,
        delivered: usize,
        largest_request: usize,
    }

    impl FakeLog {
        fn new(newest: u64, cursor: Option<u64>, chunk: usize) -> Self {
            let next = match cursor {
                Some(cursor) => cursor.saturating_sub(1).min(newest),
                None => newest,
            };
            Self {
                next,
                chunk,
                delivered: 0,
                largest_request: 0,
            }
        }
    }

    impl RecordSource for FakeLog {
        fn next_batch(&mut self, max: usize) -> Result<Vec<EventRecord>, EventLogError> {
            self.largest_request = self.largest_request.max(max);
            let mut batch = Vec::new();
            while batch.len() < max.min(self.chunk) && self.next > 0 {
                batch.push(record(self.next));
                self.next -= 1;
            }
            self.delivered += batch.len();
            Ok(batch)
        }
    }

    fn empty() -> EventPage {
        EventPage {
            records: Vec::new(),
            next_cursor: None,
        }
    }

    #[test]
    fn un_journal_desactive_et_vide_est_signale() {
        assert_eq!(
            explain_disabled(Ok(empty()), true, "ForwardedEvents", || Some(false)),
            Err(EventLogError::ChannelDisabled("ForwardedEvents".into()))
        );
        let opaque = EventLogError::Win32 {
            call: "EvtQuery",
            code: 0x8007_0002,
            message: "Le fichier spécifié est introuvable.".into(),
        };
        assert_eq!(
            explain_disabled(Err(opaque.clone()), true, "ForwardedEvents", || Some(false)),
            Err(EventLogError::ChannelDisabled("ForwardedEvents".into()))
        );
        // Activé, ou état illisible : l'échec d'origine reste.
        assert_eq!(
            explain_disabled(Err(opaque.clone()), true, "ForwardedEvents", || Some(true)),
            Err(opaque.clone())
        );
        assert_eq!(
            explain_disabled(Err(opaque.clone()), true, "ForwardedEvents", || None),
            Err(opaque)
        );
    }

    #[test]
    fn un_journal_active_et_vide_rend_une_page_vide() {
        // Cas normal de ForwardedEvents sans abonnement : activé, vide. Pas une erreur.
        assert_eq!(
            explain_disabled(Ok(empty()), true, "ForwardedEvents", || Some(true)),
            Ok(empty())
        );
    }

    #[test]
    fn l_etat_du_journal_n_est_consulte_que_si_besoin() {
        let never = || -> Option<bool> { panic!("état consulté sans raison") };
        let page = EventPage {
            records: vec![record(7)],
            next_cursor: None,
        };
        assert_eq!(
            explain_disabled(Ok(page.clone()), true, "System", never),
            Ok(page)
        );
        // Page suivante vide : fin du journal, pas un journal désactivé.
        assert_eq!(
            explain_disabled(Ok(empty()), false, "System", never),
            Ok(empty())
        );
        for known in [
            EventLogError::ChannelNotFound("X".into()),
            EventLogError::AccessDenied("Security".into()),
            EventLogError::Timeout,
        ] {
            assert_eq!(
                explain_disabled(Err(known.clone()), true, "X", never),
                Err(known)
            );
        }
    }

    fn ids(page: &EventPage) -> Vec<u64> {
        page.records.iter().map(|r| r.record_id).collect()
    }

    #[test]
    fn jamais_plus_de_taille_plus_un_enregistrements_lus() {
        // Un journal Security de deux millions d'entrées : on ne lit que 51 enregistrements.
        let mut log = FakeLog::new(2_000_000, None, 1000);
        let page = read_page_from(&mut log, 50).expect("page");
        assert_eq!(page.records.len(), 50);
        assert_eq!(log.delivered, 51);
        assert_eq!(log.largest_request, 51);
        assert_eq!(page.records[0].record_id, 2_000_000);
        assert_eq!(page.next_cursor, Some(1_999_951));
    }

    #[test]
    fn lots_partiels_de_evtnext() {
        let mut log = FakeLog::new(100, None, 7);
        let page = read_page_from(&mut log, 20).expect("page");
        assert_eq!(page.records.len(), 20);
        assert_eq!(log.delivered, 21);
        assert_eq!(page.next_cursor, Some(81));
    }

    #[test]
    fn derniere_page_sans_curseur() {
        let mut log = FakeLog::new(5, None, 100);
        let page = read_page_from(&mut log, 5).expect("page");
        assert_eq!(ids(&page), vec![5, 4, 3, 2, 1]);
        assert_eq!(page.next_cursor, None);

        let mut empty = FakeLog::new(0, None, 100);
        let page = read_page_from(&mut empty, 5).expect("page");
        assert!(page.records.is_empty());
        assert_eq!(page.next_cursor, None);
    }

    #[test]
    fn parcours_complet_par_curseur_sans_trou_ni_doublon() {
        let mut seen = Vec::new();
        let mut cursor = None;
        let mut pages = 0;
        loop {
            // La requête de chaque page porte le curseur de la précédente.
            let query = build_query(&EventFilter::default(), cursor).expect("requête");
            match cursor {
                Some(c) => assert_eq!(query, format!("*[System[EventRecordID<{c}]]")),
                None => assert_eq!(query, "*"),
            }
            let mut log = FakeLog::new(23, cursor, 4);
            let page = read_page_from(&mut log, 10).expect("page");
            assert!(log.delivered <= 11);
            seen.extend(ids(&page));
            pages += 1;
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        assert_eq!(pages, 3);
        assert_eq!(seen, (1..=23).rev().collect::<Vec<_>>());
    }

    #[test]
    fn taille_de_page_bornee_par_le_maximum() {
        let limits = PageLimits::default();
        assert_eq!(effective_page_size(50, &limits), Ok(50));
        assert_eq!(effective_page_size(200, &limits), Ok(200));
        assert_eq!(effective_page_size(100_000, &limits), Ok(200));
        assert_eq!(
            effective_page_size(0, &limits),
            Err(EventLogError::InvalidPageSize(0))
        );
        let custom = PageLimits { max_page_size: 25 };
        assert_eq!(effective_page_size(100, &custom), Ok(25));
        let zero = PageLimits { max_page_size: 0 };
        assert!(effective_page_size(10, &zero).is_err());
    }

    #[test]
    fn la_taille_maximale_effective_limite_la_lecture() {
        let limits = PageLimits { max_page_size: 25 };
        let size = effective_page_size(1_000_000, &limits).expect("taille");
        let mut log = FakeLog::new(10_000, None, 10_000);
        let page = read_page_from(&mut log, size).expect("page");
        assert_eq!(page.records.len(), 25);
        assert_eq!(log.delivered, 26);
    }

    #[test]
    fn une_page_nulle_est_refusee() {
        let mut log = FakeLog::new(10, None, 10);
        assert_eq!(
            read_page_from(&mut log, 0),
            Err(EventLogError::InvalidPageSize(0))
        );
        assert_eq!(log.delivered, 0);
    }

    struct Greedy;

    impl RecordSource for Greedy {
        fn next_batch(&mut self, max: usize) -> Result<Vec<EventRecord>, EventLogError> {
            Ok((0..(max as u64 + 10)).map(|i| record(1000 - i)).collect())
        }
    }

    #[test]
    fn une_source_trop_genereuse_ne_deborde_pas() {
        let page = read_page_from(&mut Greedy, 3).expect("page");
        assert_eq!(ids(&page), vec![1000, 999, 998]);
        assert_eq!(page.next_cursor, Some(998));
    }

    /// Journal simulé qui rend du XML, décodé comme le fait l'agent Windows (`decode_event`) : les
    /// événements de `bad` sont illisibles (#104).
    struct RenderedLog {
        next: u64,
        bad: Vec<(u64, Bad)>,
    }

    #[derive(Clone, Copy)]
    enum Bad {
        /// Caractère de contrôle brut dans une donnée (`ReportEventW` d'un compte standard).
        Control,
        /// Référence numérique interdite par XML 1.0.
        Reference,
        /// XML refusé par l'analyseur, identifiant lisible.
        Broken,
        /// Rendu impossible : rien à relire.
        Unrendered,
    }

    impl RenderedLog {
        fn new(newest: u64, cursor: Option<u64>, bad: Vec<(u64, Bad)>) -> Self {
            let next = cursor.map_or(newest, |c| c.saturating_sub(1).min(newest));
            Self { next, bad }
        }
    }

    fn rendered(id: u64, bad: Option<Bad>) -> Result<String, EventLogError> {
        let data = match bad {
            Some(Bad::Control) => "a\u{1}b",
            Some(Bad::Reference) => "a&#x1B;[31mb",
            _ => "ok",
        };
        let xml = format!(
            "<Event><System><Provider Name='Test'/><EventID>1</EventID>\
             <TimeCreated SystemTime='2026-11-26T08:00:00Z'/><EventRecordID>{id}</EventRecordID>\
             </System><EventData><Data>{data}</Data></EventData></Event>"
        );
        match bad {
            Some(Bad::Broken) => Ok(xml.replace("</Event>", "")),
            Some(Bad::Unrendered) => Err(EventLogError::InvalidUtf16("EvtRender")),
            _ => Ok(xml),
        }
    }

    impl RecordSource for RenderedLog {
        fn next_batch(&mut self, max: usize) -> Result<Vec<EventRecord>, EventLogError> {
            let mut batch = Vec::new();
            let mut taken = 0;
            while taken < max && self.next > 0 {
                let id = self.next;
                self.next -= 1;
                taken += 1;
                let bad = self
                    .bad
                    .iter()
                    .find(|(b, _)| *b == id)
                    .map(|(_, kind)| *kind);
                batch.extend(crate::eventlog::decode_event(rendered(id, bad)));
            }
            Ok(batch)
        }
    }

    #[test]
    fn un_evenement_illisible_ne_retire_pas_les_autres_de_la_page() {
        let bad = vec![
            (9, Bad::Control),
            (8, Bad::Reference),
            (7, Bad::Broken),
            (6, Bad::Unrendered),
        ];
        let mut log = RenderedLog::new(10, None, bad.clone());
        let page = read_page_from(&mut log, 20).expect("page");
        // Seul l'événement impossible à rendre manque ; les illisibles sont là, dégradés au besoin.
        assert_eq!(ids(&page), vec![10, 9, 8, 7, 5, 4, 3, 2, 1]);
        assert_eq!(page.next_cursor, None);

        // Parcours par pages de 2 : le curseur dépasse chaque événement fautif, sans boucle.
        let mut seen = Vec::new();
        let mut cursor = None;
        for _ in 0..10 {
            let mut log = RenderedLog::new(10, cursor, bad.clone());
            let page = read_page_from(&mut log, 2).expect("page");
            seen.extend(ids(&page));
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        assert_eq!(seen, vec![10, 9, 8, 7, 5, 4, 3, 2, 1]);
    }

    #[test]
    fn un_journal_entierement_illisible_rend_une_page_vide() {
        let bad = (1..=5).map(|id| (id, Bad::Unrendered)).collect();
        let mut log = RenderedLog::new(5, None, bad);
        let page = read_page_from(&mut log, 2).expect("page");
        assert!(page.records.is_empty());
        assert_eq!(page.next_cursor, None);
    }

    struct Failing;

    impl RecordSource for Failing {
        fn next_batch(&mut self, _max: usize) -> Result<Vec<EventRecord>, EventLogError> {
            Err(EventLogError::AccessDenied("Security".into()))
        }
    }

    #[test]
    fn une_erreur_de_la_source_remonte() {
        assert_eq!(
            read_page_from(&mut Failing, 3),
            Err(EventLogError::AccessDenied("Security".into()))
        );
    }
}
