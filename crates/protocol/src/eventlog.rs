//! Journaux d'événements Windows (lot 3, CDC §6.2).
//!
//! **La pagination est faite côté agent** (lot 3, critère 3) : une requête ne transfère jamais plus
//! de [`EventLogQuery::page_size`] enregistrements, et l'agent borne lui-même cette taille à son
//! maximum configuré, plafonné par [`MAX_PAGE_SIZE`]. Un journal Security peut contenir des millions
//! d'entrées : sans ce garde-fou, la fonction serait un déni de service sur son propre parc.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// Plafond absolu d'une page, quelle que soit la configuration.
pub const MAX_PAGE_SIZE: u32 = 1000;

/// Taille de page par défaut de l'agent.
pub const DEFAULT_PAGE_SIZE: u32 = 200;

/// Journal à lire.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "name", rename_all = "snake_case")]
pub enum EventLogName {
    Application,
    System,
    /// Droit distinct des autres journaux côté console (lot 3, critère 5).
    Security,
    Setup,
    /// Canal applicatif, ex. `Microsoft-Windows-PowerShell/Operational`. Validé par l'agent.
    Channel(String),
}

impl EventLogName {
    /// Nom du canal Windows.
    pub fn channel(&self) -> &str {
        match self {
            Self::Application => "Application",
            Self::System => "System",
            Self::Security => "Security",
            Self::Setup => "Setup",
            Self::Channel(name) => name,
        }
    }
}

/// Niveau d'un événement. `LogAlways` (0) est rendu en `Information`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventLevel {
    Critical,
    Error,
    Warning,
    Information,
    Verbose,
}

impl EventLevel {
    /// Niveau à partir de la valeur numérique Windows (`System/Level`).
    pub fn from_windows(level: u8) -> Self {
        match level {
            1 => Self::Critical,
            2 => Self::Error,
            3 => Self::Warning,
            5 => Self::Verbose,
            _ => Self::Information,
        }
    }

    /// Valeur numérique Windows ; `Information` vaut 4 (les événements `LogAlways` (0) sont
    /// sélectionnés avec lui par l'agent).
    pub fn to_windows(self) -> u8 {
        match self {
            Self::Critical => 1,
            Self::Error => 2,
            Self::Warning => 3,
            Self::Information => 4,
            Self::Verbose => 5,
        }
    }
}

/// Filtre. Un champ vide ne filtre pas.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventLogFilter {
    #[serde(default)]
    pub levels: Vec<EventLevel>,
    /// Fournisseurs (`System/Provider/@Name`).
    #[serde(default)]
    pub providers: Vec<String>,
    #[serde(default)]
    pub event_ids: Vec<u32>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub since: Option<OffsetDateTime>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub until: Option<OffsetDateTime>,
}

/// Position dans un journal lu du plus récent au plus ancien : la page suivante commence
/// strictement avant `before_record_id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventCursor {
    pub before_record_id: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventLogQuery {
    pub log: EventLogName,
    #[serde(default)]
    pub filter: EventLogFilter,
    pub page_size: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<EventCursor>,
}

impl EventLogQuery {
    /// Taille de page effective : celle demandée, bornée par le maximum de l'agent et par
    /// [`MAX_PAGE_SIZE`], et au moins 1.
    pub fn effective_page_size(&self, agent_max: u32) -> u32 {
        self.page_size.clamp(1, agent_max.clamp(1, MAX_PAGE_SIZE))
    }
}

/// Un événement, avec ses champs d'origine (lot 3, critère 4 : l'export garde les champs d'origine).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventRecord {
    pub record_id: u64,
    pub log: String,
    pub provider: String,
    pub event_id: u32,
    pub level: EventLevel,
    #[serde(with = "time::serde::rfc3339")]
    pub time_created: OffsetDateTime,
    pub computer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_sid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keywords: Option<String>,
    /// Message formaté par les métadonnées de l'éditeur, s'il en a.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// XML de l'événement tel que rendu par Windows, sauf mention de troncature : l'agent coupe un
    /// événement trop volumineux et l'indique dans le texte (#151).
    pub raw_xml: String,
    /// Événement que l'agent n'a pas su analyser, renvoyé en version réduite (#104) : seuls
    /// l'identifiant, le fournisseur et la date (si elle se lit) sont relevés dans le XML brut, les
    /// autres champs valent leur valeur par défaut. Facultatif : absent (faux) chez un agent qui ne
    /// le connaît pas, dont les événements sont tous complets.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reduced: bool,
    /// Date illisible : `time_created` vaut alors l'époque Unix et ne signifie rien. Ne se pose que
    /// sur un événement réduit. Facultatif, comme `reduced`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub time_unknown: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventLogPage {
    pub records: Vec<EventRecord>,
    /// Absent quand il n'y a plus rien après cette page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<EventCursor>,
    /// Taille de page réellement appliquée par l'agent.
    pub page_size: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(page_size: u32) -> EventLogQuery {
        EventLogQuery {
            log: EventLogName::System,
            filter: EventLogFilter::default(),
            page_size,
            cursor: None,
        }
    }

    #[test]
    fn la_taille_de_page_est_bornee_par_l_agent_et_par_le_plafond() {
        assert_eq!(query(50).effective_page_size(200), 50);
        assert_eq!(query(5_000).effective_page_size(200), 200);
        assert_eq!(query(5_000).effective_page_size(100_000), MAX_PAGE_SIZE);
        assert_eq!(query(0).effective_page_size(200), 1);
        assert_eq!(query(10).effective_page_size(0), 1);
    }

    #[test]
    fn les_niveaux_windows_se_convertissent() {
        assert_eq!(EventLevel::from_windows(0), EventLevel::Information);
        assert_eq!(EventLevel::from_windows(1), EventLevel::Critical);
        assert_eq!(EventLevel::from_windows(2), EventLevel::Error);
        assert_eq!(EventLevel::from_windows(3), EventLevel::Warning);
        assert_eq!(EventLevel::from_windows(4), EventLevel::Information);
        assert_eq!(EventLevel::from_windows(5), EventLevel::Verbose);
        for level in [
            EventLevel::Critical,
            EventLevel::Error,
            EventLevel::Warning,
            EventLevel::Information,
            EventLevel::Verbose,
        ] {
            assert_eq!(EventLevel::from_windows(level.to_windows()), level);
        }
    }

    #[test]
    fn les_noms_de_journaux_s_encodent_et_donnent_leur_canal() {
        let json = serde_json::to_value(EventLogName::Security).expect("json");
        assert_eq!(json, serde_json::json!({"kind": "security"}));
        let custom = EventLogName::Channel("Microsoft-Windows-PowerShell/Operational".into());
        let json = serde_json::to_value(&custom).expect("json");
        assert_eq!(
            json,
            serde_json::json!({"kind": "channel", "name": "Microsoft-Windows-PowerShell/Operational"})
        );
        assert_eq!(custom.channel(), "Microsoft-Windows-PowerShell/Operational");
        assert_eq!(EventLogName::Application.channel(), "Application");
    }

    fn record_json() -> serde_json::Value {
        serde_json::json!({
            "record_id": 7,
            "log": "Application",
            "provider": "Test",
            "event_id": 0,
            "level": "information",
            "time_created": "1970-01-01T00:00:00Z",
            "computer": "",
            "raw_xml": "<Event>"
        })
    }

    #[test]
    fn un_evenement_sans_marqueur_d_un_agent_ancien_est_complet() {
        let record: EventRecord = serde_json::from_value(record_json()).expect("lecture");
        assert!(!record.reduced);
        assert!(!record.time_unknown);
        // Un événement complet s'encode comme avant : pas de marqueur, rien de nouveau à lire pour un
        // serveur qui ne les connaît pas.
        let json = serde_json::to_value(&record).expect("json");
        assert_eq!(json, record_json());
    }

    #[test]
    fn les_marqueurs_d_un_evenement_reduit_font_l_aller_retour() {
        let mut json = record_json();
        json["reduced"] = true.into();
        json["time_unknown"] = true.into();
        let record: EventRecord = serde_json::from_value(json.clone()).expect("lecture");
        assert!(record.reduced);
        assert!(record.time_unknown);
        assert_eq!(serde_json::to_value(&record).expect("json"), json);

        // Date relevée dans le XML brut : seul `reduced` est encodé.
        let record = EventRecord {
            time_unknown: false,
            ..record
        };
        let json = serde_json::to_value(&record).expect("json");
        assert_eq!(json["reduced"], true);
        assert!(json.get("time_unknown").is_none());
    }

    #[test]
    fn une_requete_minimale_se_lit_avec_un_filtre_vide() {
        let json = serde_json::json!({"log": {"kind": "system"}, "page_size": 50});
        let parsed: EventLogQuery = serde_json::from_value(json).expect("lecture");
        assert_eq!(parsed, query(50));
    }
}
