//! Analyse du XML d'un événement rendu par `EvtRender` (`EvtRenderEventXml`).
//!
//! Schéma : `http://schemas.microsoft.com/win/2004/08/events/event`. On ne lit que la partie
//! `System` ; le XML entier est gardé dans [`EventRecord::raw_xml`]. Les éléments sont reconnus
//! par leur nom local, sans dépendre du préfixe de l'espace de noms. `roxmltree` refuse les DTD :
//! aucune entité externe n'est résolue.
//!
//! Un événement illisible ne retire jamais les autres de la page (#104) : les caractères que XML 1.0
//! interdit (que `EvtRender` rend tels quels ou en référence numérique quand une chaîne d'événement
//! en contient) sont remplacés par U+FFFD avant l'analyse, et un événement que l'analyse refuse
//! quand même devient un enregistrement dégradé ([`decode_event`]).

use std::borrow::Cow;

use chrono::{DateTime, Utc};
use roxmltree::{Document, Node};

use super::{EventLogError, EventRecord, Level};

/// Analyse le XML d'un événement. Le message formaté n'est pas dans ce XML : il est laissé à
/// `None` et renseigné à part (`EvtFormatMessage`).
///
/// Les caractères interdits par XML 1.0 sont remplacés par U+FFFD pour l'analyse seulement :
/// [`EventRecord::raw_xml`] garde le XML tel que rendu.
pub fn parse_event_xml(xml: &str) -> Result<EventRecord, EventLogError> {
    let sanitized = sanitize_xml(xml);
    let document =
        Document::parse(&sanitized).map_err(|e| EventLogError::InvalidXml(e.to_string()))?;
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
        reduced: false,
        time_unknown: false,
    })
}

/// Enregistrement d'un événement rendu par `EvtRender`, sans jamais faire échouer la page.
///
/// - XML analysable : l'enregistrement complet ;
/// - XML refusé, mais dont l'`EventRecordID` se lit dans le texte brut : un enregistrement dégradé
///   (identifiant, fournisseur et date relevés quand ils se lisent, XML brut gardé), pour que la
///   console le montre et que le curseur le dépasse ;
/// - rendu impossible, ou identifiant illisible : `None`, l'événement est ignoré. La pagination
///   ([`super::read_page_from`]) continue avec les suivants, et le curseur d'une page, pris sur un
///   enregistrement rendu, dépasse les événements ignorés avant lui.
pub fn decode_event(rendered: Result<String, EventLogError>) -> Option<EventRecord> {
    let xml = match rendered {
        Ok(xml) => xml,
        Err(error) => {
            tracing::warn!(%error, "événement du journal impossible à rendre : ignoré");
            return None;
        }
    };
    match parse_event_xml(&xml) {
        Ok(record) => Some(record),
        Err(error) => {
            let degraded = degraded_record(xml);
            match &degraded {
                Some(record) => tracing::warn!(
                    %error,
                    record_id = record.record_id,
                    "événement du journal illisible : rendu dégradé"
                ),
                None => {
                    tracing::warn!(%error, "événement du journal illisible et sans identifiant : ignoré")
                }
            }
            degraded
        }
    }
}

/// Enregistrement dégradé, marqué [`EventRecord::reduced`] : identifiant relevé dans le texte brut
/// (obligatoire), fournisseur et date s'ils se lisent, le reste aux valeurs par défaut. Un
/// fournisseur illisible reste vide ; une date illisible vaut l'époque Unix et est marquée
/// [`EventRecord::time_unknown`], pour que la console ne l'affiche pas comme une date.
fn degraded_record(xml: String) -> Option<EventRecord> {
    let record_id = element_text(&xml, "EventRecordID")?.trim().parse().ok()?;
    let provider = attribute_after(&xml, "<Provider", "Name")
        .or_else(|| attribute_after(&xml, ":Provider", "Name"))
        .unwrap_or_default()
        .to_owned();
    let time_created = attribute_after(&xml, "TimeCreated", "SystemTime")
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .map(|time| time.with_timezone(&Utc));
    Some(EventRecord {
        record_id,
        channel: String::new(),
        provider,
        event_id: 0,
        qualifiers: None,
        level: Level::from_raw(0),
        level_value: 0,
        time_created: time_created.unwrap_or(DateTime::<Utc>::UNIX_EPOCH),
        computer: String::new(),
        user_sid: None,
        task: 0,
        keywords: 0,
        message: None,
        raw_xml: xml,
        reduced: true,
        time_unknown: time_created.is_none(),
    })
}

/// Texte du premier élément `name` (`<name>texte</…`), lu sans analyseur. Un `<` ou un `>` d'une
/// donnée d'événement est échappé par `EvtRender` : il ne peut pas imiter cette balise.
fn element_text<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let start = xml.find(&format!("{name}>"))? + name.len() + 1;
    let rest = &xml[start..];
    Some(&rest[..rest.find('<')?])
}

/// Valeur de l'attribut `attribute` dans la première balise qui suit `marker`, lue sans analyseur.
fn attribute_after<'a>(xml: &'a str, marker: &str, attribute: &str) -> Option<&'a str> {
    let tag = &xml[xml.find(marker)?..];
    let tag = &tag[..tag.find('>')?];
    let after = &tag[tag.find(&format!(" {attribute}="))? + attribute.len() + 2..];
    let quote = after.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    let value = &after[1..];
    Some(&value[..value.find(quote)?])
}

/// Caractère autorisé par XML 1.0 (production `Char`). Les demi-codets ne peuvent pas figurer
/// dans une `str`.
fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r') || (c >= ' ' && c != '\u{FFFE}' && c != '\u{FFFF}')
}

/// Remplace par U+FFFD les caractères interdits par XML 1.0, bruts ou en référence numérique
/// (`&#x1B;`, `&#27;`). Sans rien à remplacer, le XML est rendu tel quel, sans copie.
pub fn sanitize_xml(xml: &str) -> Cow<'_, str> {
    if xml.chars().all(is_xml_char) && !xml.contains("&#") {
        return Cow::Borrowed(xml);
    }
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(c) = rest.chars().next() {
        if c == '&'
            && let Some((reference, len)) = char_reference(rest)
        {
            match reference {
                Some(c) if is_xml_char(c) => out.push_str(&rest[..len]),
                _ => out.push('\u{FFFD}'),
            }
            rest = &rest[len..];
            continue;
        }
        out.push(if is_xml_char(c) { c } else { '\u{FFFD}' });
        rest = &rest[c.len_utf8()..];
    }
    Cow::Owned(out)
}

/// Référence numérique en tête de `text` (`&#…;` ou `&#x…;`) : le caractère désigné (`None` hors
/// d'Unicode ou demi-codet) et la longueur de la référence. `None` si `text` ne commence pas par
/// une référence numérique bien formée.
fn char_reference(text: &str) -> Option<(Option<char>, usize)> {
    let body = text.strip_prefix("&#")?;
    let end = body.find(';')?;
    let digits = &body[..end];
    let (digits, radix) = match digits.strip_prefix('x') {
        Some(hex) => (hex, 16),
        None => (digits, 10),
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    let value = u32::from_str_radix(digits, radix).ok();
    Some((value.and_then(char::from_u32), end + 3))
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

    /// #104 : une chaîne d'événement écrite par un compte standard (`ReportEventW` vers
    /// `Application`) avec un caractère de contrôle, rendu brut ou en référence par `EvtRender`.
    fn with_data(data: &str) -> String {
        SYSTEM_7036.replace("Windows Update", data)
    }

    #[test]
    fn un_caractere_de_controle_dans_une_donnee_ne_rend_pas_l_evenement_illisible() {
        for data in [
            "a&#x1B;[31mrouge",
            "a&#27;b",
            "a&#x1;b",
            "a\u{1}b",
            "a\u{1B}[0m",
            "a&#xFFFE;b",
            "a&#x110000;b",
        ] {
            let xml = with_data(data);
            let record = parse_event_xml(&xml).unwrap_or_else(|e| panic!("{data:?} : {e}"));
            assert_eq!(record.record_id, 48213, "{data:?}");
            assert_eq!(record.event_id, 7036);
            // Le XML brut reste tel que rendu.
            assert_eq!(record.raw_xml, xml);
        }
    }

    #[test]
    fn l_assainissement_ne_touche_que_les_caracteres_interdits() {
        assert!(matches!(sanitize_xml(SYSTEM_7036), Cow::Borrowed(_)));
        assert_eq!(sanitize_xml("a&#x1B;b\u{2}c"), "a\u{FFFD}b\u{FFFD}c");
        // Références autorisées, entités nommées et `&` isolés : inchangés.
        let kept = "&#x41;&#9;&#10;&#13;&#xE9;&amp;&lt;&#;&#x;&#zz;";
        assert_eq!(sanitize_xml(kept), kept);
        assert_eq!(sanitize_xml("\t\n\r é"), "\t\n\r é");
        assert_eq!(
            sanitize_xml("&#0;&#xD800;&#99999999999;"),
            "\u{FFFD}\u{FFFD}\u{FFFD}"
        );
    }

    #[test]
    fn un_evenement_refuse_devient_un_enregistrement_degrade() {
        // `System` mal formé (date illisible) : l'analyse échoue, l'enregistrement reste.
        let bad_time = SYSTEM_7036.replace("2026-11-26T08:15:42.1234567Z", "hier");
        let record = decode_event(Ok(bad_time.clone())).expect("dégradé");
        assert_eq!(record.record_id, 48213);
        assert_eq!(record.provider, "Service Control Manager");
        assert_eq!(record.time_created, DateTime::<Utc>::UNIX_EPOCH);
        assert_eq!(record.raw_xml, bad_time);
        // Marqué réduit, date inconnue : la console n'affiche pas l'époque Unix comme une date.
        assert!(record.reduced);
        assert!(record.time_unknown);

        // Attribut de date absent : même chose.
        let no_time = SYSTEM_7036.replace("SystemTime=", "Ignored=");
        let record = decode_event(Ok(no_time)).expect("dégradé");
        assert!(record.reduced);
        assert!(record.time_unknown);

        // XML refusé par l'analyseur (balise non fermée) : identifiant, fournisseur et date relevés.
        let broken = SYSTEM_ERROR.replace("</Event>", "");
        let record = decode_event(Ok(broken)).expect("dégradé");
        assert_eq!(record.record_id, 47001);
        assert_eq!(record.provider, "disk");
        assert_eq!(
            record.time_created.to_rfc3339(),
            "2026-11-25T23:01:02.500+00:00"
        );
        // Réduit, mais la date relevée est la vraie.
        assert!(record.reduced);
        assert!(!record.time_unknown);

        // Analysable : l'enregistrement complet, sans marqueur.
        let complete = decode_event(Ok(SYSTEM_7036.to_owned())).expect("complet");
        assert_eq!(Some(&complete), parse_event_xml(SYSTEM_7036).ok().as_ref());
        assert!(!complete.reduced);
        assert!(!complete.time_unknown);
    }

    #[test]
    fn un_evenement_sans_identifiant_lisible_ou_non_rendu_est_ignore() {
        assert_eq!(decode_event(Ok("<Event>".into())), None);
        let no_id = SYSTEM_7036.replace("<EventRecordID>48213</EventRecordID>", "");
        assert_eq!(decode_event(Ok(no_id)), None);
        assert_eq!(
            decode_event(Err(EventLogError::InvalidUtf16("EvtRender"))),
            None
        );
        // Une donnée qui imite la balise est échappée par EvtRender : elle n'est pas relevée.
        let fake = with_data("&lt;EventRecordID&gt;999999&lt;/EventRecordID&gt;")
            .replace("<EventRecordID>48213</EventRecordID>", "");
        assert_eq!(decode_event(Ok(fake)), None);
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
