//! Types publics de la lecture des journaux : journal, niveau, filtre, page, enregistrement.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::EventLogError;

/// Taille de page maximale par défaut (CDC lot 3, critère 3).
pub const DEFAULT_MAX_PAGE_SIZE: u32 = 200;

/// Longueur maximale d'un nom de journal libre.
const MAX_CHANNEL_LEN: usize = 255;

/// Journal à lire.
///
/// Les quatre journaux standard, ou un journal applicatif nommé (par exemple
/// `Microsoft-Windows-PowerShell/Operational`), validé par [`Channel::other`] et revalidé à la
/// lecture.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Channel {
    /// Journal `Application`.
    Application,
    /// Journal `System`.
    System,
    /// Journal `Security` : son accès est un droit distinct (CDC lot 3, critère 5).
    Security,
    /// Journal `Setup`.
    Setup,
    /// Journal applicatif nommé.
    Other(String),
}

impl Channel {
    /// Construit un journal à partir de son nom ; les quatre noms standard (sans tenir compte de
    /// la casse) donnent la variante dédiée.
    pub fn parse(name: &str) -> Result<Self, EventLogError> {
        let standard = [Self::Application, Self::System, Self::Security, Self::Setup];
        match standard
            .into_iter()
            .find(|channel| channel.path().eq_ignore_ascii_case(name))
        {
            Some(channel) => Ok(channel),
            None => Self::other(name),
        }
    }

    /// Construit un journal applicatif nommé, après validation du nom.
    pub fn other(name: &str) -> Result<Self, EventLogError> {
        validate_channel_name(name)?;
        Ok(Self::Other(name.to_owned()))
    }

    /// Chemin du journal tel que l'attend `EvtQuery` (`EvtQueryChannelPath`).
    pub fn path(&self) -> &str {
        match self {
            Self::Application => "Application",
            Self::System => "System",
            Self::Security => "Security",
            Self::Setup => "Setup",
            Self::Other(name) => name,
        }
    }

    /// Revalide le nom (une variante `Other` peut venir d'une désérialisation).
    pub fn validate(&self) -> Result<(), EventLogError> {
        match self {
            Self::Other(name) => validate_channel_name(name),
            _ => Ok(()),
        }
    }

    /// Vrai pour le journal `Security`, dont la lecture exige un droit distinct côté serveur.
    pub fn is_security(&self) -> bool {
        matches!(self, Self::Security) || self.path().eq_ignore_ascii_case("Security")
    }
}

/// Un nom de journal : lettres, chiffres, espace, `-`, `_`, `.`, `/` ; ni vide, ni bordé d'espaces.
fn validate_channel_name(name: &str) -> Result<(), EventLogError> {
    let allowed = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '/');
    let valid = !name.is_empty()
        && name.chars().count() <= MAX_CHANNEL_LEN
        && name.trim() == name
        && !name.starts_with('/')
        && name.chars().all(allowed);
    if valid {
        Ok(())
    } else {
        Err(EventLogError::InvalidChannel(name.to_owned()))
    }
}

/// Niveau d'un événement.
///
/// Les valeurs brutes du système vont de 0 à 255 : 0 (`LogAlways`) est rendu comme
/// `Information`, ce que fait l'Observateur d'événements (c'est le niveau de la plupart des
/// événements du journal `Security`) ; au-delà de 5, les niveaux définis par un fournisseur sont
/// rendus comme `Verbose`. La valeur brute reste dans [`EventRecord::level_value`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Level {
    /// 1.
    Critical,
    /// 2.
    Error,
    /// 3.
    Warning,
    /// 4, et 0 (`LogAlways`).
    Information,
    /// 5, et les niveaux propres à un fournisseur.
    Verbose,
}

impl Level {
    /// Niveau à partir de la valeur brute du système.
    pub fn from_raw(value: u8) -> Self {
        match value {
            1 => Self::Critical,
            2 => Self::Error,
            3 => Self::Warning,
            0 | 4 => Self::Information,
            _ => Self::Verbose,
        }
    }

    /// Valeurs brutes à rechercher dans l'XPath pour ce niveau.
    pub fn raw_values(self) -> &'static [u8] {
        match self {
            Self::Critical => &[1],
            Self::Error => &[2],
            Self::Warning => &[3],
            Self::Information => &[0, 4],
            Self::Verbose => &[5],
        }
    }
}

/// Filtre d'une lecture. Les critères se combinent par « et » ; les valeurs d'une même liste
/// par « ou ». Un filtre vide sélectionne tout le journal.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventFilter {
    /// Niveaux retenus (vide : tous).
    #[serde(default)]
    pub levels: Vec<Level>,
    /// Noms de fournisseurs (`Provider/@Name`) retenus (vide : tous).
    #[serde(default)]
    pub providers: Vec<String>,
    /// Identifiants d'événement retenus (vide : tous).
    #[serde(default)]
    pub event_ids: Vec<u16>,
    /// Borne basse incluse de `TimeCreated`.
    #[serde(default)]
    pub since: Option<DateTime<Utc>>,
    /// Borne haute incluse de `TimeCreated`.
    #[serde(default)]
    pub until: Option<DateTime<Utc>>,
}

/// Demande d'une page d'événements, du plus récent au plus ancien.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRequest {
    /// Journal à lire.
    pub channel: Channel,
    /// Filtre.
    #[serde(default)]
    pub filter: EventFilter,
    /// Curseur rendu par la page précédente (`next_cursor`) ; absent pour la première page.
    #[serde(default)]
    pub cursor: Option<u64>,
    /// Taille de page demandée ; ramenée au maximum de [`PageLimits`].
    pub page_size: u32,
}

/// Bornes configurables de la lecture (CDC lot 3, critère 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageLimits {
    /// Nombre maximal d'enregistrements rendus par une requête.
    pub max_page_size: u32,
}

impl Default for PageLimits {
    fn default() -> Self {
        Self {
            max_page_size: DEFAULT_MAX_PAGE_SIZE,
        }
    }
}

/// Une page d'événements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventPage {
    /// Enregistrements, du plus récent au plus ancien.
    pub records: Vec<EventRecord>,
    /// Curseur de la page suivante ; absent s'il n'y en a pas.
    pub next_cursor: Option<u64>,
}

/// Un événement, tel que lu dans le XML rendu par `EvtRender`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventRecord {
    /// `System/EventRecordID` : croissant dans un journal, sert de curseur.
    pub record_id: u64,
    /// `System/Channel` : le journal de l'événement.
    pub channel: String,
    /// `System/Provider/@Name`.
    pub provider: String,
    /// `System/EventID`.
    pub event_id: u16,
    /// `System/EventID/@Qualifiers` (événements « classiques »).
    pub qualifiers: Option<u16>,
    /// Niveau, rendu selon [`Level::from_raw`].
    pub level: Level,
    /// `System/Level` brut (0 si absent).
    pub level_value: u8,
    /// `System/TimeCreated/@SystemTime`, en UTC.
    pub time_created: DateTime<Utc>,
    /// `System/Computer`.
    pub computer: String,
    /// `System/Security/@UserID` : SID de l'utilisateur, s'il est renseigné.
    pub user_sid: Option<String>,
    /// `System/Task` (0 si absent).
    pub task: u16,
    /// `System/Keywords` (0 si absent).
    pub keywords: u64,
    /// Message formaté par les métadonnées du fournisseur ; absent si le fournisseur n'en
    /// publie pas sur ce poste.
    pub message: Option<String>,
    /// XML brut rendu par le système (champs d'origine, pour l'export).
    pub raw_xml: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_niveaux_bruts_de_0_a_5_sont_rendus() {
        assert_eq!(Level::from_raw(0), Level::Information);
        assert_eq!(Level::from_raw(1), Level::Critical);
        assert_eq!(Level::from_raw(2), Level::Error);
        assert_eq!(Level::from_raw(3), Level::Warning);
        assert_eq!(Level::from_raw(4), Level::Information);
        assert_eq!(Level::from_raw(5), Level::Verbose);
        assert_eq!(Level::from_raw(16), Level::Verbose);
    }

    #[test]
    fn les_journaux_standard_sont_reconnus_sans_tenir_compte_de_la_casse() {
        assert_eq!(Channel::parse("system"), Ok(Channel::System));
        assert_eq!(Channel::parse("APPLICATION"), Ok(Channel::Application));
        assert_eq!(Channel::parse("Security"), Ok(Channel::Security));
        assert_eq!(Channel::parse("Setup"), Ok(Channel::Setup));
        assert_eq!(Channel::System.path(), "System");
    }

    #[test]
    fn un_journal_applicatif_valide_est_accepte() {
        let channel = Channel::parse("Microsoft-Windows-PowerShell/Operational");
        assert_eq!(
            channel,
            Ok(Channel::Other(
                "Microsoft-Windows-PowerShell/Operational".into()
            ))
        );
        assert!(Channel::parse("Windows PowerShell").is_ok());
        assert!(Channel::parse("Microsoft-Windows-Sysmon/Operational").is_ok());
    }

    #[test]
    fn un_nom_de_journal_douteux_est_refuse() {
        let long = "a".repeat(256);
        for name in [
            "",
            " System",
            "System ",
            "/System",
            "Sys'tem",
            "Sys\"tem",
            "Sys[tem]",
            "Sys*",
            "C:\\Windows\\System32\\winevt\\Logs\\System.evtx",
            "Sys\ntem",
            long.as_str(),
        ] {
            assert_eq!(
                Channel::parse(name),
                Err(EventLogError::InvalidChannel(name.to_owned())),
                "{name:?}"
            );
        }
    }

    #[test]
    fn un_journal_other_desserialise_est_revalide() {
        let channel: Channel = serde_json::from_str(r#"{"Other":"a]b"}"#).expect("json");
        assert!(channel.validate().is_err());
        assert!(Channel::Other("security".into()).is_security());
        assert!(Channel::Security.is_security());
        assert!(!Channel::System.is_security());
    }

    #[test]
    fn la_taille_de_page_maximale_par_defaut_est_200() {
        assert_eq!(PageLimits::default().max_page_size, 200);
    }
}
