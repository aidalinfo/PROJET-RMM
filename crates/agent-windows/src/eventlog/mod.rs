//! Lecture des journaux d'événements Windows (CDC lot 3).
//!
//! Découpage :
//! - [`query`] construit la requête XPath à partir d'un [`EventFilter`] et d'un curseur ;
//! - [`xml`] analyse le XML rendu par `EvtRender` (`EvtRenderEventXml`) vers un [`EventRecord`] ;
//! - [`page`] applique la pagination côté agent (jamais plus de `taille + 1` enregistrements lus,
//!   ni une page plus grosse que la trame de contrôle) ;
//! - `native` (Windows seulement) appelle `EvtQuery`, `EvtNext`, `EvtRender` et `EvtFormatMessage`.
//!
//! Les types publics de ce module sont propres à l'agent Windows : l'agent les traduira vers ceux
//! du crate `rmm-protocol`.

mod error;
#[cfg(windows)]
mod native;
pub mod page;
pub mod query;
mod types;
pub mod xml;

pub use error::EventLogError;
#[cfg(windows)]
pub use native::read_page;
pub use page::{RecordSource, effective_page_size, explain_disabled, read_page_from};
pub use query::build_query;
pub use types::{
    Channel, DEFAULT_MAX_PAGE_SIZE, EventFilter, EventPage, EventRecord, Level, PageLimits,
    PageRequest,
};
pub use xml::{decode_event, parse_event_xml};
