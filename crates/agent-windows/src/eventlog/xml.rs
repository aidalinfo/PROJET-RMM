//! Analyse du XML d'un événement rendu par `EvtRender` (`EvtRenderEventXml`).
//!
//! Schéma : `http://schemas.microsoft.com/win/2004/08/events/event`. On ne lit que la partie
//! `System` ; le XML entier est gardé dans [`EventRecord::raw_xml`]. Les éléments sont reconnus
//! par leur nom local, sans dépendre du préfixe de l'espace de noms. `roxmltree` refuse les DTD :
//! aucune entité externe n'est résolue.

use chrono::{DateTime, Utc};
use roxmltree::{Document, Node};

use super::{EventLogError, EventRecord, Level};

/// Analyse le XML d'un événement. Le message formaté n'est pas dans ce XML : il est laissé à
/// `None` et renseigné à part (`EvtFormatMessage`).
pub fn parse_event_xml(xml: &str) -> Result<EventRecord, EventLogError> {
    let document = Document::parse(xml).map_err(|e| EventLogError::InvalidXml(e.to_string()))?;
    let event = document.root_element();
    if event.tag_name().name() != "Event" {
        return Err(EventLogError::InvalidField("Event"));
    }
    let system = child(event, "System").ok_or(EventLogError::InvalidField("System"))?;

    let provider = child(system, "Provider")
        .and_then(|node| node.attribute("Name"))
        .ok_or(EventLogError::InvalidField("Provider"))?
        .to_owned();

    let event_id_node = child(system, "EventID").ok_or(EventLogError::InvalidField("EventID"))?;
    let event_id = parse_number(text(event_id_node), "EventID")?;
    let qualifiers = event_id_node
        .attribute("Qualifiers")
        .map(|q| parse_number(q, "EventID/@Qualifiers"))
        .transpose()?;

    let level_value = optional_number(system, "Level")?.unwrap_or(0);
    let task = optional_number(system, "Task")?.unwrap_or(0);
    let keywords = match child(system, "Keywords").map(text) {
        Some(value) if !value.is_empty() => parse_hex_u64(value, "Keywords")?,
        _ => 0,
    };

    let time_created = child(system, "TimeCreated")
        .and_then(|node| node.attribute("SystemTime"))
        .ok_or(EventLogError::InvalidField("TimeCreated"))
        .and_then(|value| {
            DateTime::parse_from_rfc3339(value)
                .map(|time| time.with_timezone(&Utc))
                .map_err(|_| EventLogError::InvalidField("TimeCreated"))
        })?;

    let record_id = child(system, "EventRecordID")
        .ok_or(EventLogError::InvalidField("EventRecordID"))
        .and_then(|node| parse_number(text(node), "EventRecordID"))?;

    let channel = child(system, "Channel")
        .map(|node| text(node).to_owned())
        .unwrap_or_default();
    let computer = child(system, "Computer")
        .map(|node| text(node).to_owned())
        .unwrap_or_default();
    let user_sid = child(system, "Security")
        .and_then(|node| node.attribute("UserID"))
        .filter(|sid| !sid.is_empty())
        .map(str::to_owned);

    Ok(EventRecord {
        record_id,
        channel,
        provider,
        event_id,
        qualifiers,
        level: Level::from_raw(level_value),
        level_value,
        time_created,
        computer,
        user_sid,
        task,
        keywords,
        message: None,
        raw_xml: xml.to_owned(),
    })
}

fn child<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Option<Node<'a, 'input>> {
    node.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

fn text<'a>(node: Node<'a, '_>) -> &'a str {
    node.text().unwrap_or("").trim()
}

fn parse_number<T: std::str::FromStr>(
    value: &str,
    field: &'static str,
) -> Result<T, EventLogError> {
    value
        .trim()
        .parse()
        .map_err(|_| EventLogError::InvalidField(field))
}

fn optional_number<T: std::str::FromStr>(
    system: Node<'_, '_>,
    field: &'static str,
) -> Result<Option<T>, EventLogError> {
    match child(system, field).map(text) {
        Some(value) if !value.is_empty() => parse_number(value, field).map(Some),
        _ => Ok(None),
    }
}

fn parse_hex_u64(value: &str, field: &'static str) -> Result<u64, EventLogError> {
    let digits = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .ok_or(EventLogError::InvalidField(field))?;
    u64::from_str_radix(digits, 16).map_err(|_| EventLogError::InvalidField(field))
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Timelike};

    use super::*;

    /// Événement « classique » du journal System (Service Control Manager), avec `Qualifiers`
    /// et `EventSourceName`, sans `UserID`.
    const SYSTEM_7036: &str = r#"<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='Service Control Manager' Guid='{555908d1-a6d7-4695-8e1e-26931d2012f4}' EventSourceName='Service Control Manager'/><EventID Qualifiers='16384'>7036</EventID><Version>0</Version><Level>4</Level><Task>0</Task><Opcode>0</Opcode><Keywords>0x8080000000000000</Keywords><TimeCreated SystemTime='2026-11-26T08:15:42.1234567Z'/><EventRecordID>48213</EventRecordID><Correlation/><Execution ProcessID='812' ThreadID='9124'/><Channel>System</Channel><Computer>PC-COMPTA-01.ad.example.lan</Computer><Security/></System><EventData><Data Name='param1'>Windows Update</Data><Data Name='param2'>en cours d'exécution</Data><Binary>770075006100750073007600</Binary></EventData></Event>"#;

    /// Événement du journal System avec un `UserID` (Kernel-General, niveau Information).
    const SYSTEM_WITH_USER: &str = r#"<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='Microsoft-Windows-Kernel-General' Guid='{a68ca8b7-004f-d7b6-a698-07e2de0f1f5d}'/><EventID>1</EventID><Version>2</Version><Level>4</Level><Task>5</Task><Opcode>0</Opcode><Keywords>0x8000000000000010</Keywords><TimeCreated SystemTime='2026-11-26T07:59:59.9999999Z'/><EventRecordID>48100</EventRecordID><Correlation/><Execution ProcessID='4' ThreadID='8'/><Channel>System</Channel><Computer>PC-COMPTA-01</Computer><Security UserID='S-1-5-18'/></System><EventData><Data Name='NewTime'>2026-11-26T07:59:59.9990000Z</Data><Data Name='OldTime'>2026-11-26T08:00:00.0000000Z</Data><Data Name='Reason'>2</Data></EventData></Event>"#;

    /// Erreur du journal System (disque), niveau 2.
    const SYSTEM_ERROR: &str = r#"<Event xmlns="http://schemas.microsoft.com/win/2004/08/events/event">
  <System>
    <Provider Name="disk" />
    <EventID Qualifiers="49156">7</EventID>
    <Version>0</Version>
    <Level>2</Level>
    <Task>0</Task>
    <Opcode>0</Opcode>
    <Keywords>0x80000000000000</Keywords>
    <TimeCreated SystemTime="2026-11-25T23:01:02.5000000Z" />
    <EventRecordID>47001</EventRecordID>
    <Correlation />
    <Execution ProcessID="4" ThreadID="212" />
    <Channel>System</Channel>
    <Computer>PC-COMPTA-01</Computer>
    <Security />
  </System>
  <EventData>
    <Data>\Device\Harddisk1\DR1</Data>
  </EventData>
</Event>"#;

    /// Ouverture de session réussie (Security 4624) : niveau 0, `UserID` absent, mots-clés
    /// « Audit Success ».
    const SECURITY_4624: &str = r#"<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='Microsoft-Windows-Security-Auditing' Guid='{54849625-5478-4994-a5ba-3e3b0328c30d}'/><EventID>4624</EventID><Version>3</Version><Level>0</Level><Task>12544</Task><Opcode>0</Opcode><Keywords>0x8020000000000000</Keywords><TimeCreated SystemTime='2026-11-26T09:30:00.0000001Z'/><EventRecordID>1048576</EventRecordID><Correlation ActivityID='{f3a6c2d1-5e4b-0003-a1c2-a6f35e4bdb01}'/><Execution ProcessID='780' ThreadID='4236'/><Channel>Security</Channel><Computer>PC-COMPTA-01.ad.example.lan</Computer><Security/></System><EventData><Data Name='SubjectUserSid'>S-1-5-18</Data><Data Name='TargetUserName'>jdupont</Data><Data Name='LogonType'>2</Data><Data Name='IpAddress'>-</Data></EventData></Event>"#;

    /// Échec d'ouverture de session (Security 4625), sans élément `Level`, `Task` ni
    /// `Keywords` vide : les valeurs par défaut s'appliquent.
    const SECURITY_MINIMAL: &str = r#"<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='Microsoft-Windows-Security-Auditing'/><EventID>4625</EventID><Keywords></Keywords><TimeCreated SystemTime='2026-11-26T09:31:00.25Z'/><EventRecordID>1048577</EventRecordID><Channel>Security</Channel><Computer>PC-COMPTA-01</Computer><Security UserID=''/></System></Event>"#;

    #[test]
    fn evenement_system_classique_avec_qualifiers() {
        let record = parse_event_xml(SYSTEM_7036).expect("analyse");
        assert_eq!(record.record_id, 48213);
        assert_eq!(record.channel, "System");
        assert_eq!(record.provider, "Service Control Manager");
        assert_eq!(record.event_id, 7036);
        assert_eq!(record.qualifiers, Some(16384));
        assert_eq!(record.level, Level::Information);
        assert_eq!(record.level_value, 4);
        assert_eq!(record.task, 0);
        assert_eq!(record.keywords, 0x8080_0000_0000_0000);
        assert_eq!(record.computer, "PC-COMPTA-01.ad.example.lan");
        assert_eq!(record.user_sid, None);
        assert_eq!(record.message, None);
        assert_eq!(record.raw_xml, SYSTEM_7036);
        let expected = Utc
            .with_ymd_and_hms(2026, 11, 26, 8, 15, 42)
            .single()
            .expect("date")
            .with_nanosecond(123_456_700)
            .expect("nanos");
        assert_eq!(record.time_created, expected);
    }

    #[test]
    fn evenement_system_avec_user_id() {
        let record = parse_event_xml(SYSTEM_WITH_USER).expect("analyse");
        assert_eq!(record.user_sid.as_deref(), Some("S-1-5-18"));
        assert_eq!(record.provider, "Microsoft-Windows-Kernel-General");
        assert_eq!(record.event_id, 1);
        assert_eq!(record.qualifiers, None);
        assert_eq!(record.task, 5);
        assert_eq!(record.keywords, 0x8000_0000_0000_0010);
        assert_eq!(record.time_created.nanosecond(), 999_999_900);
    }

    #[test]
    fn evenement_d_erreur_indente_a_guillemets() {
        let record = parse_event_xml(SYSTEM_ERROR).expect("analyse");
        assert_eq!(record.level, Level::Error);
        assert_eq!(record.level_value, 2);
        assert_eq!(record.event_id, 7);
        assert_eq!(record.qualifiers, Some(49156));
        assert_eq!(record.provider, "disk");
        assert_eq!(record.record_id, 47001);
        assert_eq!(record.keywords, 0x0080_0000_0000_0000);
    }

    #[test]
    fn evenement_security_niveau_0_sans_user_id() {
        let record = parse_event_xml(SECURITY_4624).expect("analyse");
        assert_eq!(record.channel, "Security");
        assert_eq!(record.provider, "Microsoft-Windows-Security-Auditing");
        assert_eq!(record.event_id, 4624);
        assert_eq!(record.level_value, 0);
        assert_eq!(record.level, Level::Information);
        assert_eq!(record.task, 12544);
        assert_eq!(record.keywords, 0x8020_0000_0000_0000);
        assert_eq!(record.record_id, 1_048_576);
        assert_eq!(record.user_sid, None);
        assert_eq!(record.time_created.nanosecond(), 100);
    }

    #[test]
    fn champs_facultatifs_absents_ou_vides() {
        let record = parse_event_xml(SECURITY_MINIMAL).expect("analyse");
        assert_eq!(record.level_value, 0);
        assert_eq!(record.level, Level::Information);
        assert_eq!(record.task, 0);
        assert_eq!(record.keywords, 0);
        assert_eq!(record.user_sid, None);
        assert_eq!(record.time_created.nanosecond(), 250_000_000);
    }

    #[test]
    fn niveaux_de_0_a_5_depuis_le_xml() {
        for (raw, expected) in [
            (0, Level::Information),
            (1, Level::Critical),
            (2, Level::Error),
            (3, Level::Warning),
            (4, Level::Information),
            (5, Level::Verbose),
        ] {
            let xml = SYSTEM_7036.replace("<Level>4</Level>", &format!("<Level>{raw}</Level>"));
            let record = parse_event_xml(&xml).expect("analyse");
            assert_eq!(record.level, expected, "niveau {raw}");
            assert_eq!(record.level_value, raw);
        }
    }

    #[test]
    fn xml_invalide_ou_incomplet() {
        assert!(matches!(
            parse_event_xml("<Event>"),
            Err(EventLogError::InvalidXml(_))
        ));
        assert_eq!(
            parse_event_xml("<Other/>"),
            Err(EventLogError::InvalidField("Event"))
        );
        assert_eq!(
            parse_event_xml("<Event><EventData/></Event>"),
            Err(EventLogError::InvalidField("System"))
        );
        let no_record = SYSTEM_7036.replace("<EventRecordID>48213</EventRecordID>", "");
        assert_eq!(
            parse_event_xml(&no_record),
            Err(EventLogError::InvalidField("EventRecordID"))
        );
        let bad_time = SYSTEM_7036.replace("2026-11-26T08:15:42.1234567Z", "hier");
        assert_eq!(
            parse_event_xml(&bad_time),
            Err(EventLogError::InvalidField("TimeCreated"))
        );
        let bad_keywords = SYSTEM_7036.replace("0x8080000000000000", "8080");
        assert_eq!(
            parse_event_xml(&bad_keywords),
            Err(EventLogError::InvalidField("Keywords"))
        );
    }

    #[test]
    fn une_dtd_est_refusee() {
        let xml =
            r#"<!DOCTYPE Event [<!ENTITY x SYSTEM "file:///etc/passwd">]><Event><System/></Event>"#;
        assert!(matches!(
            parse_event_xml(xml),
            Err(EventLogError::InvalidXml(_))
        ));
    }

    #[test]
    fn l_enregistrement_se_serialise_en_json() {
        let record = parse_event_xml(SECURITY_4624).expect("analyse");
        let json = serde_json::to_value(&record).expect("json");
        assert_eq!(json["record_id"], 1_048_576);
        assert_eq!(json["level"], "Information");
        assert_eq!(json["time_created"], "2026-11-26T09:30:00.000000100Z");
        let back: EventRecord = serde_json::from_value(json).expect("relecture");
        assert_eq!(back, record);
    }
}
