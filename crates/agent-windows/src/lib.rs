//! Implémentation Windows de l'agent.
//!
//! Pour l'instant : la lecture des journaux d'événements (CDC lot 3), par l'API `EvtQuery` du
//! crate `windows` (décision D1, `docs/adr/0001-journaux-evenements-evtquery.md`).
//!
//! La partie portable (requête XPath, analyse du XML rendu, pagination) compile et se teste sur
//! Linux ; seul l'appel au système est derrière `#[cfg(windows)]`.

pub mod eventlog;
