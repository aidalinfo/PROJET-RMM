//! Tâches de fond du serveur (lots 5 et 9) : le **planificateur** des déploiements de paquets
//! (Windows et Linux) et de correctifs Windows, et le **dépôt des binaires** servi aux agents sur
//! le plan agent.
//!
//! La référence n'a pas de planificateur (CDC §4.3 mécanisme 11 : `taskmanager.js` est un stub
//! vide) : tout est écrit ici.
//!
//! - [`Scheduler`] : boucle qui démarre les déploiements dans leur fenêtre de maintenance (fuseau
//!   explicite), respecte la simultanéité par déploiement et un plafond global, envoie les ordres
//!   par l'[`rmm_server_core::AgentHub`], consomme les résultats et met l'état à jour. Tout l'état
//!   est en base : un redémarrage reprend sans double envoi. Horloge injectable ([`Clock`]).
//! - [`campaigns`] : déploiement progressif des mises à jour d'agent (mécanisme 7), dans le même
//!   passage que les déploiements : lots, arrêt automatique sur taux d'échecs.
//! - [`scheduled`] : tâches planifiées (issue #98), scripts de la bibliothèque lancés à intervalle
//!   régulier, rattrapage des machines hors ligne, dans le même passage.
//! - [`update_scans`] : relevé quotidien des correctifs Windows de tout le parc (issue #346), étalé
//!   et borné, sur son propre intervalle.
//! - [`conservation`] : purges de conservation (historique, organisations résiliées à l'échéance
//!   de leur fin de contrat, issue #234), au démarrage puis toutes les heures, mode test compris.
//! - [`download`] : `GET /packages/{déploiement}/{machine}/{jeton}`, routeur servi par l'écouteur
//!   agents (plan agent) ; jeton à durée courte lié à la cible, reprise (`Range`), débit et
//!   simultanéité limités par organisation et par cible ([`throttle::Throttle`], #160).

// Les tests peuvent `expect` (lint `expect_used` du workspace). Dispense portée par chaque crate
// (et non par un `clippy.toml`, que les chaînes de construction des binaires ne copient pas).
#![cfg_attr(test, allow(clippy::expect_used))]

pub mod campaigns;
pub mod conservation;
pub mod download;
pub mod scheduled;
pub mod scheduler;
pub mod throttle;
pub mod update_scans;

use std::sync::{Mutex, PoisonError};

use time::OffsetDateTime;

pub use conservation::{Conservation, ConservationReport};
pub use download::{ArtifactService, artifact_router};
pub use scheduler::{
    DEVICE_USAGE_PERIOD, RETENTION_PURGE_PERIOD, RetentionReport, Scheduler, SchedulerConfig,
    TickReport,
};
pub use throttle::{
    DEFAULT_MAX_DOWNLOADS_PER_ORG, MAX_DOWNLOADS_PER_ORG_LIMIT, MAX_DOWNLOADS_PER_TARGET, Throttle,
};
pub use update_scans::{UPDATE_SCANS_PERIOD, UpdateScanLimits, UpdateScanReport};

/// Horloge du planificateur : injectable, pour que les tests fixent « 14 h » ou « 22 h 30 ».
pub trait Clock: Send + Sync + 'static {
    fn now(&self) -> OffsetDateTime;
}

/// Horloge du système.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}

/// Horloge réglée à la main (tests, simulations).
#[derive(Debug)]
pub struct ManualClock {
    now: Mutex<OffsetDateTime>,
}

impl ManualClock {
    pub fn new(now: OffsetDateTime) -> Self {
        Self {
            now: Mutex::new(now),
        }
    }

    pub fn set(&self, now: OffsetDateTime) {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) = now;
    }

    pub fn advance(&self, by: time::Duration) {
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        *now += by;
    }
}

impl Clock for ManualClock {
    fn now(&self) -> OffsetDateTime {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
