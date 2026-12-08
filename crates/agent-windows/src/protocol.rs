//! Traduction entre les types de ce crate et ceux du protocole (`rmm-protocol`).
//!
//! Fonctions pures, testées sous Linux : la colle Windows (`agent-windows-host`) ne fait plus que
//! les appeler.

use chrono::{DateTime, Utc};
use rmm_protocol::eventlog::{
    EventCursor, EventLevel, EventLogFilter, EventLogName, EventLogPage, EventLogQuery,
    EventRecord as ProtocolRecord,
};
use rmm_protocol::messages::AgentErrorCode;
use time::OffsetDateTime;

use crate::eventlog::{
    Channel, EventFilter, EventLogError, EventPage, EventRecord, Level, PageRequest,
};

/// Requête du protocole impossible à traduire.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TranslationError {
    /// Identifiant d'événement hors de la plage Windows (16 bits).
    #[error("identifiant d'événement hors plage (0 à 65535) : {0}")]
    EventIdOutOfRange(u32),
    /// Date hors de la plage représentable.
    #[error("date hors plage dans {0}")]
    DateOutOfRange(&'static str),
    /// Nom de journal refusé.
    #[error(transparent)]
    EventLog(#[from] EventLogError),
}

impl TranslationError {
    /// Code d'erreur renvoyé au serveur.
    pub fn code(&self) -> AgentErrorCode {
        match self {
            Self::EventLog(error) => eventlog_error_code(error),
            Self::EventIdOutOfRange(_) | Self::DateOutOfRange(_) => AgentErrorCode::InvalidRequest,
        }
    }
}

/// Requête de page de journal du protocole → requête de ce crate. `query.page_size` est gardé tel
/// quel : la borne de l'agent s'applique ensuite par `PageLimits`.
pub fn page_request(query: &EventLogQuery) -> Result<PageRequest, TranslationError> {
    let channel = match &query.log {
        EventLogName::Application => Channel::Application,
        EventLogName::System => Channel::System,
        EventLogName::Security => Channel::Security,
        EventLogName::Setup => Channel::Setup,
        EventLogName::Channel(name) => Channel::parse(name)?,
    };
    Ok(PageRequest {
        channel,
        filter: event_filter(&query.filter)?,
        cursor: query.cursor.map(|cursor| cursor.before_record_id),
        page_size: query.page_size,
    })
}

fn event_filter(filter: &EventLogFilter) -> Result<EventFilter, TranslationError> {
    let event_ids = filter
        .event_ids
        .iter()
        .map(|&id| u16::try_from(id).map_err(|_| TranslationError::EventIdOutOfRange(id)))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(EventFilter {
        levels: filter
            .levels
            .iter()
            .map(|&level| level_from_protocol(level))
            .collect(),
        providers: filter.providers.clone(),
        event_ids,
        since: filter.since.map(|at| to_chrono(at, "since")).transpose()?,
        until: filter.until.map(|at| to_chrono(at, "until")).transpose()?,
    })
}

fn level_from_protocol(level: EventLevel) -> Level {
    match level {
        EventLevel::Critical => Level::Critical,
        EventLevel::Error => Level::Error,
        EventLevel::Warning => Level::Warning,
        EventLevel::Information => Level::Information,
        EventLevel::Verbose => Level::Verbose,
    }
}

fn level_to_protocol(level: Level) -> EventLevel {
    match level {
        Level::Critical => EventLevel::Critical,
        Level::Error => EventLevel::Error,
        Level::Warning => EventLevel::Warning,
        Level::Information => EventLevel::Information,
        Level::Verbose => EventLevel::Verbose,
    }
}

fn to_chrono(at: OffsetDateTime, field: &'static str) -> Result<DateTime<Utc>, TranslationError> {
    DateTime::<Utc>::from_timestamp(at.unix_timestamp(), at.nanosecond())
        .ok_or(TranslationError::DateOutOfRange(field))
}

fn to_time(at: DateTime<Utc>, field: &'static str) -> Result<OffsetDateTime, TranslationError> {
    let nanos =
        i128::from(at.timestamp()) * 1_000_000_000 + i128::from(at.timestamp_subsec_nanos());
    OffsetDateTime::from_unix_timestamp_nanos(nanos)
        .map_err(|_| TranslationError::DateOutOfRange(field))
}

/// Page lue par ce crate → page du protocole ; `page_size` est la taille réellement appliquée.
pub fn event_page(page: EventPage, page_size: u32) -> Result<EventLogPage, TranslationError> {
    let records = page
        .records
        .into_iter()
        .map(event_record)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(EventLogPage {
        records,
        next_cursor: page
            .next_cursor
            .map(|before_record_id| EventCursor { before_record_id }),
        page_size,
    })
}

/// Enregistrement : les champs numériques de Windows (`Task`, `Keywords`) sont rendus en texte,
/// comme dans le XML d'origine (`Keywords` en hexadécimal `0x…`). Le XML brut est gardé tel quel.
/// Un événement réduit (#104) garde ses marqueurs : la date d'un événement dont elle est illisible
/// (l'époque Unix) est signalée par `time_unknown`.
pub fn event_record(record: EventRecord) -> Result<ProtocolRecord, TranslationError> {
    Ok(ProtocolRecord {
        record_id: record.record_id,
        log: record.channel,
        provider: record.provider,
        event_id: u32::from(record.event_id),
        level: level_to_protocol(record.level),
        time_created: to_time(record.time_created, "time_created")?,
        computer: record.computer,
        user_sid: record.user_sid,
        task: Some(record.task.to_string()),
        keywords: Some(format!("0x{:x}", record.keywords)),
        message: record.message,
        raw_xml: record.raw_xml,
        reduced: record.reduced,
        time_unknown: record.time_unknown,
    })
}

/// Code d'erreur du protocole pour une erreur de lecture de journal.
pub fn eventlog_error_code(error: &EventLogError) -> AgentErrorCode {
    match error {
        EventLogError::InvalidChannel(_)
        | EventLogError::StandardChannel { .. }
        | EventLogError::InvalidFilter { .. }
        | EventLogError::InvalidPageSize(_)
        | EventLogError::InvalidQuery(_) => AgentErrorCode::InvalidRequest,
        // Journal absent ou désactivé : rien à lire sur ce poste, le message dit lequel des deux.
        EventLogError::ChannelNotFound(_)
        | EventLogError::ChannelDisabled(_)
        | EventLogError::DirectChannelEnabled(_) => AgentErrorCode::NotFound,
        EventLogError::AccessDenied(_) => AgentErrorCode::AccessDenied,
        EventLogError::Timeout => AgentErrorCode::Busy,
        EventLogError::InvalidXml(_)
        | EventLogError::InvalidField(_)
        | EventLogError::InvalidUtf16(_)
        | EventLogError::Win32 { .. } => AgentErrorCode::Internal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rmm_protocol::eventlog::EventLogFilter;

    fn query(log: EventLogName) -> EventLogQuery {
        EventLogQuery {
            log,
            filter: EventLogFilter::default(),
            page_size: 50,
            cursor: Some(EventCursor {
                before_record_id: 1234,
            }),
        }
    }

    #[test]
    fn la_requete_du_protocole_est_traduite_champ_par_champ() {
        let mut q = query(EventLogName::System);
        q.filter = EventLogFilter {
            levels: vec![EventLevel::Error, EventLevel::Critical],
            providers: vec!["Service Control Manager".into()],
            event_ids: vec![7036, 41],
            since: Some(time::macros::datetime!(2026-11-26 10:00:00.5 UTC)),
            until: None,
        };
        let request = page_request(&q).expect("traduction");
        assert_eq!(request.channel, Channel::System);
        assert_eq!(request.cursor, Some(1234));
        assert_eq!(request.page_size, 50);
        assert_eq!(request.filter.levels, vec![Level::Error, Level::Critical]);
        assert_eq!(request.filter.event_ids, vec![7036, 41]);
        assert_eq!(
            request.filter.providers,
            vec!["Service Control Manager".to_owned()]
        );
        let since = request.filter.since.expect("date");
        assert_eq!(since.timestamp(), 1_795_687_200);
        assert_eq!(since.timestamp_subsec_millis(), 500);
        assert_eq!(request.filter.until, None);
    }

    #[test]
    fn les_journaux_standard_et_applicatifs_sont_reconnus() {
        assert_eq!(
            page_request(&query(EventLogName::Security))
                .expect("ok")
                .channel,
            Channel::Security
        );
        let custom = EventLogName::Channel("Microsoft-Windows-PowerShell/Operational".into());
        assert_eq!(
            page_request(&query(custom)).expect("ok").channel,
            Channel::Other("Microsoft-Windows-PowerShell/Operational".into())
        );
        let error = page_request(&query(EventLogName::Channel("a]b".into()))).expect_err("refus");
        assert_eq!(error.code(), AgentErrorCode::InvalidRequest);
    }

    #[test]
    fn un_journal_standard_deguise_en_journal_libre_est_refuse_explicitement() {
        // E1 : sans ce refus, `Security` lu comme journal libre échapperait au droit distinct que le
        // serveur contrôle sur la variante dédiée.
        for name in ["security", " Security", "\u{17f}ecurity", "SYSTEM"] {
            let error = page_request(&query(EventLogName::Channel(name.into())))
                .expect_err("journal standard refusé");
            assert_eq!(error.code(), AgentErrorCode::InvalidRequest, "{name:?}");
            assert!(
                error.to_string().contains("journal standard"),
                "message explicite : {error}"
            );
        }
    }

    #[test]
    fn le_journal_des_evenements_transferes_se_demande_comme_journal_libre() {
        // Recette VM : ForwardedEvents n'a pas de variante dans le protocole ; le serveur l'envoie
        // en journal libre. Il était refusé comme « journal standard » : illisible.
        for name in ["ForwardedEvents", "Forwarded Events"] {
            let request = page_request(&query(EventLogName::Channel(name.into())))
                .expect("journal libre accepté");
            assert_eq!(request.channel.path(), "ForwardedEvents", "{name:?}");
        }
    }

    #[test]
    fn un_identifiant_d_evenement_sur_plus_de_16_bits_est_refuse() {
        let mut q = query(EventLogName::Application);
        q.filter.event_ids = vec![70_000];
        let error = page_request(&q).expect_err("refus");
        assert_eq!(error, TranslationError::EventIdOutOfRange(70_000));
        assert_eq!(error.code(), AgentErrorCode::InvalidRequest);
    }

    #[test]
    fn la_page_lue_devient_une_page_du_protocole() {
        let record = EventRecord {
            record_id: 99,
            channel: "System".into(),
            provider: "EventLog".into(),
            event_id: 6005,
            qualifiers: Some(32768),
            level: Level::Information,
            level_value: 4,
            time_created: DateTime::<Utc>::from_timestamp(1_795_687_200, 123_456_789)
                .expect("date"),
            computer: "PC-01".into(),
            user_sid: Some("S-1-5-18".into()),
            task: 0,
            keywords: 0x8080_0000_0000_0000,
            message: Some("Le service Journal d'événements a démarré.".into()),
            raw_xml: "<Event/>".into(),
            reduced: false,
            time_unknown: false,
        };
        let page = EventPage {
            records: vec![record],
            next_cursor: Some(99),
        };
        let translated = event_page(page, 50).expect("traduction");
        assert_eq!(translated.page_size, 50);
        assert_eq!(
            translated.next_cursor,
            Some(EventCursor {
                before_record_id: 99
            })
        );
        let record = &translated.records[0];
        assert_eq!(record.event_id, 6005);
        assert_eq!(record.level, EventLevel::Information);
        assert_eq!(record.log, "System");
        assert_eq!(record.keywords.as_deref(), Some("0x8080000000000000"));
        assert_eq!(record.task.as_deref(), Some("0"));
        assert_eq!(record.time_created.unix_timestamp(), 1_795_687_200);
        assert_eq!(record.time_created.nanosecond(), 123_456_789);
        assert_eq!(record.raw_xml, "<Event/>");
        assert!(!record.reduced);
        assert!(!record.time_unknown);
    }

    #[test]
    fn un_evenement_reduit_garde_ses_marqueurs_dans_le_protocole() {
        // Rendu comme sur le poste : XML refusé par l'analyseur, date illisible (#104).
        let xml = "<Event><System><Provider Name='Test'/><TimeCreated SystemTime='hier'/>\
                   <EventRecordID>12</EventRecordID></System>";
        let record = crate::eventlog::decode_event(Ok(xml.to_owned())).expect("réduit");
        let translated = event_record(record).expect("traduction");
        assert_eq!(translated.record_id, 12);
        assert_eq!(translated.provider, "Test");
        assert!(translated.reduced);
        assert!(translated.time_unknown);
        assert_eq!(translated.time_created, OffsetDateTime::UNIX_EPOCH);
        assert_eq!(translated.raw_xml, xml);

        // Encodé pour le serveur : les deux marqueurs sont là.
        let json = serde_json::to_value(&translated).expect("json");
        assert_eq!(json["reduced"], true);
        assert_eq!(json["time_unknown"], true);
    }

    #[test]
    fn les_erreurs_de_journal_ont_un_code_du_protocole() {
        assert_eq!(
            eventlog_error_code(&EventLogError::ChannelNotFound("X".into())),
            AgentErrorCode::NotFound
        );
        assert_eq!(
            eventlog_error_code(&EventLogError::AccessDenied("Security".into())),
            AgentErrorCode::AccessDenied
        );
        assert_eq!(
            eventlog_error_code(&EventLogError::InvalidPageSize(0)),
            AgentErrorCode::InvalidRequest
        );
        assert_eq!(
            eventlog_error_code(&EventLogError::Timeout),
            AgentErrorCode::Busy
        );
        // Journal désactivé : code « introuvable », message explicite pour le technicien.
        let disabled = EventLogError::ChannelDisabled("ForwardedEvents".into());
        assert_eq!(eventlog_error_code(&disabled), AgentErrorCode::NotFound);
        assert!(disabled.to_string().contains("désactivé"));
        assert_eq!(
            eventlog_error_code(&EventLogError::DirectChannelEnabled("X/Debug".into())),
            AgentErrorCode::NotFound
        );
    }
}
