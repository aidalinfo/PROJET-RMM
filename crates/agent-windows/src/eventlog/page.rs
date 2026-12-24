//! Pagination côté agent (CDC lot 3, critère 3).
//!
//! Une requête ne lit jamais plus de `taille + 1` enregistrements : le dernier ne sert qu'à savoir
//! s'il reste une page. La lecture se fait du plus récent au plus ancien ; le curseur de la page
//! suivante est l'`EventRecordID` du dernier enregistrement rendu, et la page suivante demande
//! `EventRecordID < curseur` (voir [`super::build_query`]).
//!
//! Une page est aussi bornée en octets encodés ([`PAGE_BUDGET_BYTES`], #151) : au-delà, elle s'arrête
//! plus tôt et son curseur permet de continuer. Un événement qui dépasse seul ce budget est tronqué,
//! avec une marque visible ([`TRUNCATION_MARK`]) : il ne bloque jamais la lecture du journal.

use std::time::{Duration, Instant};

use rmm_protocol::MAX_CONTROL_FRAME_BYTES;

use super::{EventLogError, EventPage, EventRecord, PageLimits};

/// Budget d'une page, en octets une fois encodée en JSON : 1 Mio, le quart de la trame de contrôle.
/// Bien en dessous de la trame, parce qu'un envoi qui dépasse son délai (30 s) coupe la session du
/// poste : une page de 1 Mio passe encore sur une liaison montante d'environ 0,3 Mbit/s. Le serveur,
/// lui, attend sa réponse 30 s lecture comprise : après une lecture de [`READ_DEADLINE`], il faut
/// environ 0,6 Mbit/s.
pub const PAGE_BUDGET_BYTES: usize = MAX_CONTROL_FRAME_BYTES / 4;

/// Événements demandés à la source en une fois. Un lot est rendu en entier avant que la page ne
/// s'arrête : un petit lot évite de rendre des événements volumineux pour les jeter et les relire à
/// la page suivante.
pub const MAX_BATCH_EVENTS: usize = 16;

/// Durée au-delà de laquelle une page ne demande plus de lot. Une longue suite d'événements illisibles
/// se parcourt sans rien rendre : sans échéance, la lecture dépasserait le délai du serveur (30 s) et
/// retarderait l'arrêt du service, que rien n'interrompt.
pub const READ_DEADLINE: Duration = Duration::from_secs(15);

/// Marque d'un événement tronqué : en tête de son message (la passerelle ne garde que le début d'un
/// long message, et la console en montre la première ligne) et à la coupure de son XML brut. Dans le
/// texte plutôt que dans un champ du protocole : elle se voit aussi avec un serveur plus ancien et
/// dans les exports ; bilingue, l'agent ne connaît pas la langue de la console.
pub const TRUNCATION_MARK: &str = "[événement tronqué par l'agent · event truncated by the agent]";

/// Forfait par enregistrement : noms des champs, nombres, date, ponctuation du JSON.
const RECORD_OVERHEAD_BYTES: usize = 512;

/// Part du message et du XML brut (chacun) d'un événement tronqué ; la réserve couvre les marques,
/// le forfait et les champs courts.
const TRUNCATED_TEXT_BYTES: usize = PAGE_BUDGET_BYTES / 2 - 8 * 1024;

/// Part de chaque champ court (journal, source, ordinateur, SID) d'un événement tronqué.
const TRUNCATED_FIELD_BYTES: usize = 1024;

/// Source d'enregistrements déjà filtrés et triés du plus récent au plus ancien.
///
/// Sous Windows : un résultat d'`EvtQuery` lu par `EvtNext`. Dans les tests : une source simulée.
pub trait RecordSource {
    /// Lit au plus `max` événements suivants ; `None` signifie la fin du journal. Les événements
    /// illisibles sont omis : une liste plus courte, ou même vide, n'est pas la fin.
    fn next_batch(&mut self, max: usize) -> Result<Option<Vec<EventRecord>>, EventLogError>;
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

/// Taille d'un caractère dans une chaîne JSON encodée par `serde_json`.
fn encoded_char_len(c: char) -> usize {
    match c {
        '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
        c if c < ' ' => 6,
        c => c.len_utf8(),
    }
}

fn encoded_text_len(text: &str) -> usize {
    text.chars().map(encoded_char_len).sum()
}

/// Taille d'un enregistrement une fois encodé pour le serveur (majorant).
fn encoded_record_len(record: &EventRecord) -> usize {
    let optional = |text: &Option<String>| text.as_deref().map_or(0, encoded_text_len);
    RECORD_OVERHEAD_BYTES
        + encoded_text_len(&record.channel)
        + encoded_text_len(&record.provider)
        + encoded_text_len(&record.computer)
        + encoded_text_len(&record.raw_xml)
        + optional(&record.user_sid)
        + optional(&record.message)
}

/// Coupe `text` à `max` octets encodés, entre deux caractères. Rend vrai s'il a été coupé.
fn clip(text: &mut String, max: usize) -> bool {
    let mut used = 0;
    let cut = text.char_indices().find_map(|(at, c)| {
        used += encoded_char_len(c);
        (used > max).then_some(at)
    });
    if let Some(at) = cut {
        text.truncate(at);
        text.shrink_to_fit();
    }
    cut.is_some()
}

/// Ramène un enregistrement sous [`PAGE_BUDGET_BYTES`] et le marque ([`TRUNCATION_MARK`]).
fn truncate_record(record: &mut EventRecord) {
    for field in [
        Some(&mut record.channel),
        Some(&mut record.provider),
        Some(&mut record.computer),
        record.user_sid.as_mut(),
    ]
    .into_iter()
    .flatten()
    {
        clip(field, TRUNCATED_FIELD_BYTES);
    }
    if clip(&mut record.raw_xml, TRUNCATED_TEXT_BYTES) {
        record.raw_xml.push_str(TRUNCATION_MARK);
    }
    record.message = Some(match record.message.take() {
        Some(mut message) => {
            clip(&mut message, TRUNCATED_TEXT_BYTES);
            format!("{TRUNCATION_MARK} {message}")
        }
        None => TRUNCATION_MARK.to_owned(),
    });
}

/// Lit une page de `page_size` enregistrements au plus dans `source`, sans jamais lui en demander
/// plus de `page_size + 1` au total. La page s'arrête avant l'enregistrement qui la ferait dépasser
/// [`PAGE_BUDGET_BYTES`], après [`READ_DEADLINE`], ou quand la source dépasse son propre délai
/// ([`EventLogError::Timeout`]) ; `next_cursor` désigne alors le dernier enregistrement inclus. Rien
/// à rendre à ce moment : [`EventLogError::Timeout`].
pub fn read_page_from<S: RecordSource>(
    source: &mut S,
    page_size: u32,
) -> Result<EventPage, EventLogError> {
    let start = Instant::now();
    read_page_until(source, page_size, || start.elapsed() >= READ_DEADLINE)
}

/// [`read_page_from`] avec une échéance fournie : `expired` est consulté entre deux lots.
fn read_page_until<S: RecordSource>(
    source: &mut S,
    page_size: u32,
    mut expired: impl FnMut() -> bool,
) -> Result<EventPage, EventLogError> {
    if page_size == 0 {
        return Err(EventLogError::InvalidPageSize(page_size));
    }
    let page_size =
        usize::try_from(page_size).map_err(|_| EventLogError::InvalidPageSize(page_size))?;
    let wanted = page_size.saturating_add(1);
    let mut records: Vec<EventRecord> = Vec::new();
    let mut bytes = 0usize;
    let mut has_more = false;
    while !has_more {
        let max = (wanted - records.len()).min(MAX_BATCH_EVENTS);
        let batch = match source.next_batch(max) {
            Ok(Some(batch)) => batch,
            Ok(None) => break,
            // Délai propre à la source (`EvtNext`, filtre rare sur un gros journal) : ce qui est
            // déjà lu est rendu, avec son curseur.
            Err(EventLogError::Timeout) if !records.is_empty() => {
                has_more = true;
                break;
            }
            Err(error) => return Err(error),
        };
        for mut record in batch {
            if records.len() == page_size {
                has_more = true;
                break;
            }
            let mut size = encoded_record_len(&record);
            if records.is_empty() {
                // Le premier est toujours rendu : sans lui, le curseur n'avancerait pas.
                if size > PAGE_BUDGET_BYTES {
                    tracing::warn!(
                        record_id = record.record_id,
                        size,
                        "événement du journal trop volumineux : tronqué"
                    );
                    truncate_record(&mut record);
                    size = encoded_record_len(&record);
                }
            } else if bytes + size > PAGE_BUDGET_BYTES {
                has_more = true;
                break;
            }
            bytes += size;
            records.push(record);
        }
        if !has_more && expired() {
            if records.is_empty() {
                // Sans enregistrement, pas de curseur : une page vide passerait pour la fin.
                return Err(EventLogError::Timeout);
            }
            has_more = true;
        }
    }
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
        fn next_batch(&mut self, max: usize) -> Result<Option<Vec<EventRecord>>, EventLogError> {
            self.largest_request = self.largest_request.max(max);
            if self.next == 0 {
                return Ok(None);
            }
            let mut batch = Vec::new();
            while batch.len() < max.min(self.chunk) && self.next > 0 {
                batch.push(record(self.next));
                self.next -= 1;
            }
            self.delivered += batch.len();
            Ok(Some(batch))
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
        assert_eq!(log.largest_request, MAX_BATCH_EVENTS);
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
        fn next_batch(&mut self, max: usize) -> Result<Option<Vec<EventRecord>>, EventLogError> {
            Ok(Some(
                (0..(max as u64 + 10)).map(|i| record(1000 - i)).collect(),
            ))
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
        fn next_batch(&mut self, max: usize) -> Result<Option<Vec<EventRecord>>, EventLogError> {
            if self.next == 0 {
                return Ok(None);
            }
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
            Ok(Some(batch))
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

    #[test]
    fn des_lots_entierement_illisibles_ne_passent_pas_pour_la_fin_du_journal() {
        // Les 40 événements les plus récents sont illisibles : plusieurs lots de suite sans rien à rendre.
        let bad = (11..=50).map(|id| (id, Bad::Unrendered)).collect();
        let mut log = RenderedLog::new(50, None, bad);
        let page = read_page_from(&mut log, 5).expect("page");
        assert_eq!(ids(&page), vec![10, 9, 8, 7, 6]);
        assert_eq!(page.next_cursor, Some(6));
    }

    /// Échéance atteinte à la `n`-ième consultation, sans attente réelle.
    fn expires_after(n: usize) -> impl FnMut() -> bool {
        let mut asked = 0;
        move || {
            asked += 1;
            asked >= n
        }
    }

    #[test]
    fn a_l_echeance_une_page_commencee_est_rendue_avec_son_curseur() {
        // Dix événements lisibles, puis mille illisibles, puis d'autres lisibles.
        let bad: Vec<_> = (1_001..=2_000).map(|id| (id, Bad::Unrendered)).collect();
        // Page pleine (seul l'événement « +1 » manque), puis page partielle.
        for (page_size, expected) in [(10, 10), (50, 10)] {
            let mut log = RenderedLog::new(2_010, None, bad.clone());
            let page = read_page_until(&mut log, page_size, expires_after(4)).expect("page");
            assert_eq!(page.records.len(), expected);
            assert_eq!(page.next_cursor, Some(2_001), "la suite reste accessible");
            assert!(log.next > 1_900, "arrêt à l'échéance : {}", log.next);
        }
    }

    #[test]
    fn a_l_echeance_sans_rien_de_lisible_la_lecture_echoue_au_lieu_de_finir() {
        let bad = (1..=1_000).map(|id| (id, Bad::Unrendered)).collect();
        let mut log = RenderedLog::new(1_000, None, bad);
        assert_eq!(
            read_page_until(&mut log, 50, expires_after(3)),
            Err(EventLogError::Timeout)
        );
        assert_eq!(log.next, 1_000 - 3 * MAX_BATCH_EVENTS as u64);
    }

    #[test]
    fn une_page_pleine_en_octets_ne_lit_pas_loin_au_dela() {
        let mut log = SizedLog {
            next: 1_000,
            make: |id| EventRecord {
                raw_xml: "x".repeat(200_000),
                ..record(id)
            },
        };
        let page = read_page_from(&mut log, 200).expect("page");
        assert_eq!(page.records.len(), 5);
        assert_eq!(log.next, 1_000 - MAX_BATCH_EVENTS as u64, "un seul lot lu");
    }

    struct Failing;

    impl RecordSource for Failing {
        fn next_batch(&mut self, _max: usize) -> Result<Option<Vec<EventRecord>>, EventLogError> {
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

    /// Journal qui rend `readable` événements puis échoue avec `error`, comme `EvtNext`.
    struct Stuck {
        log: FakeLog,
        readable: usize,
        error: EventLogError,
    }

    impl RecordSource for Stuck {
        fn next_batch(&mut self, max: usize) -> Result<Option<Vec<EventRecord>>, EventLogError> {
            let left = self.readable - self.log.delivered;
            if left == 0 {
                return Err(self.error.clone());
            }
            self.log.next_batch(max.min(left))
        }
    }

    fn stuck(readable: usize, error: EventLogError) -> Stuck {
        Stuck {
            log: FakeLog::new(100, None, 4),
            readable,
            error,
        }
    }

    #[test]
    fn un_delai_de_la_source_en_cours_de_page_rend_ce_qui_est_lu() {
        let page = read_page_from(&mut stuck(6, EventLogError::Timeout), 50).expect("page");
        assert_eq!(ids(&page), vec![100, 99, 98, 97, 96, 95]);
        assert_eq!(page.next_cursor, Some(95), "la suite reste accessible");
    }

    #[test]
    fn un_delai_sans_rien_de_lu_ou_une_autre_erreur_fait_echouer_la_page() {
        assert_eq!(
            read_page_from(&mut stuck(0, EventLogError::Timeout), 50),
            Err(EventLogError::Timeout)
        );
        let denied = EventLogError::AccessDenied("Security".into());
        assert_eq!(
            read_page_from(&mut stuck(6, denied.clone()), 50),
            Err(denied)
        );
    }

    /// Journal simulé dont chaque événement vient d'une fonction de son identifiant.
    struct SizedLog<F> {
        next: u64,
        make: F,
    }

    impl<F: Fn(u64) -> EventRecord> RecordSource for SizedLog<F> {
        fn next_batch(&mut self, max: usize) -> Result<Option<Vec<EventRecord>>, EventLogError> {
            if self.next == 0 {
                return Ok(None);
            }
            let mut batch = Vec::new();
            while batch.len() < max && self.next > 0 {
                batch.push((self.make)(self.next));
                self.next -= 1;
            }
            Ok(Some(batch))
        }
    }

    /// Lit la page qui suit `cursor` et vérifie que la réponse de l'agent s'encode.
    fn encodable_page(
        newest: u64,
        cursor: Option<u64>,
        page_size: u32,
        make: impl Fn(u64) -> EventRecord,
    ) -> EventPage {
        let next = cursor.map_or(newest, |c| c.saturating_sub(1).min(newest));
        let page = read_page_from(&mut SizedLog { next, make }, page_size).expect("page");
        let reply = rmm_protocol::messages::AgentMessage::EventLogPage {
            request_id: rmm_protocol::ids::RequestId::new_random(),
            page: crate::protocol::event_page(page.clone(), page_size).expect("traduction"),
        };
        rmm_protocol::codec::encode(&reply).expect("la page tient dans une trame de contrôle");
        page
    }

    #[test]
    fn une_page_volumineuse_s_arrete_avant_la_trame_et_reprend_sans_perte() {
        // #151 : 50 événements de 200 Ko, soit 10 Mo demandés en une page. Guillemets et caractères
        // de contrôle : la taille qui compte est celle du JSON, pas celle du texte.
        for text in [
            "x".repeat(200_000),
            "\"".repeat(100_000),
            "\u{1}".repeat(33_000),
        ] {
            let make = |id| EventRecord {
                raw_xml: text.clone(),
                ..record(id)
            };
            let mut seen = Vec::new();
            let mut cursor = None;
            loop {
                let page = encodable_page(50, cursor, 50, make);
                assert!(!page.records.is_empty());
                assert!(page.records.len() < 50, "page bornée en octets");
                assert!(page.records.iter().all(|r| r.raw_xml == text), "intacts");
                seen.extend(ids(&page));
                match page.next_cursor {
                    Some(next) => {
                        assert_eq!(Some(&next), seen.last());
                        cursor = Some(next);
                    }
                    None => break,
                }
            }
            assert_eq!(seen, (1..=50).rev().collect::<Vec<_>>());
        }
    }

    #[test]
    fn un_evenement_trop_gros_est_tronque_avec_une_marque_et_n_arrete_pas_la_lecture() {
        // Le deuxième événement dépasse seul la trame, dans tous ses champs.
        let make = |id| {
            if id != 2 {
                return record(id);
            }
            let huge = "é\"".repeat(1_700_000);
            EventRecord {
                provider: huge.clone(),
                message: Some(huge.clone()),
                raw_xml: huge,
                ..record(id)
            }
        };
        let first = encodable_page(3, None, 50, make);
        assert_eq!(ids(&first), vec![3]);
        assert_eq!(first.next_cursor, Some(3));

        let second = encodable_page(3, first.next_cursor, 50, make);
        assert_eq!(second.records[0].record_id, 2);
        let message = second.records[0].message.as_deref().expect("message");
        assert!(message.starts_with(&format!("{TRUNCATION_MARK} é")));
        assert!(second.records[0].raw_xml.starts_with('é'));
        assert!(second.records[0].raw_xml.ends_with(TRUNCATION_MARK));

        let mut seen = ids(&second);
        let mut cursor = second.next_cursor;
        while let Some(before) = cursor {
            let page = encodable_page(3, Some(before), 50, make);
            seen.extend(ids(&page));
            cursor = page.next_cursor;
        }
        assert_eq!(seen, vec![2, 1]);
    }

    #[test]
    fn un_evenement_trop_gros_sans_message_porte_quand_meme_la_marque() {
        let page = encodable_page(1, None, 1, |id| EventRecord {
            raw_xml: "x".repeat(5 * 1024 * 1024),
            ..record(id)
        });
        assert_eq!(page.records[0].message.as_deref(), Some(TRUNCATION_MARK));
        assert_eq!(page.next_cursor, None);
    }

    #[test]
    fn la_taille_calculee_majore_celle_du_json() {
        let text: String = (0u32..0x500)
            .filter_map(char::from_u32)
            .chain(['€', '\u{1F600}'])
            .collect();
        let json = serde_json::to_string(&text).expect("json");
        assert_eq!(encoded_text_len(&text), json.len() - 2);

        let full = EventRecord {
            record_id: u64::MAX,
            event_id: u16::MAX,
            task: u16::MAX,
            keywords: u64::MAX,
            user_sid: Some(text.clone()),
            message: Some(text.clone()),
            raw_xml: text,
            reduced: true,
            time_unknown: true,
            ..record(1)
        };
        let size = encoded_record_len(&full);
        let record = crate::protocol::event_record(full).expect("traduction");
        assert!(serde_json::to_string(&record).expect("json").len() <= size);
    }
}
