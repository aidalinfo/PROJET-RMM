//! Socle des services serveur : configuration, base PostgreSQL cloisonnée par organisation,
//! autorisations, audit, IP source du plan opérateur.
//!
//! Chemin d'une requête (CDC annexe C.7) : la couche API établit l'IP du client
//! ([`ip::client_ip`]), vérifie le jeton (crate `rmm-server-auth`), construit une [`OrgScope`]
//! ([`OrgScope::from_verified_claims`]), contrôle la liste d'IP ([`Database::check_operator_ip`]) et
//! le droit ([`OrgScope::require`], point de décision unique [`authz::decide`]), puis appelle la
//! couche d'accès aux données, qui **exige** la portée et filtre par son organisation (C1, C2).
//!
//! Décisions : `docs/adr/0003-acces-base-de-donnees.md` (sqlx) et
//! `docs/adr/0004-cloisonnement-multi-organisations.md` (base unique, filtrage applicatif).

// Les tests peuvent `expect` (lint `expect_used` du workspace). Dispense portée par chaque crate
// (et non par un `clippy.toml`, que les chaînes de construction des binaires ne copient pas).
#![cfg_attr(test, allow(clippy::expect_used))]

pub mod audit;
pub mod authz;
pub mod config;
pub mod cron;
pub mod db;
pub mod error;
pub mod features;
pub mod hosting;
pub mod hub;
pub mod ids;
pub mod ip;
pub mod metrics;
pub mod page;
pub mod password;
pub mod repo;
pub mod scope;
pub mod store;

#[cfg(test)]
mod db_tests;

pub use audit::{
    AuditEntry, AuditEvent, AuditFilter, InstanceAuditEntry, InstanceAuditor, Outcome,
};
pub use authz::{Capability, Decision, decide};
pub use config::{ConfigError, DatabaseConfig, ServerConfig};
pub use db::Database;
pub use error::{Error, Result};
pub use features::{OrgFeature, OrgFeatures};
pub use hosting::HostingMode;
pub use hub::{AgentEvent, AgentHub, DispatchError};
pub use ids::{
    AgentDownloadLinkId, AgentReleaseId, EnrollmentTokenId, GroupId, IpEntryId, MachineId,
    MaintenanceWindowId, PackageId, PackageVersionId, ScheduledTaskId, ScriptId, UpdateCampaignId,
};
pub use page::{Page, PageRequest};
pub use scope::{Actor, Channel, GlobalRole, OrgId, OrgRole, OrgScope, UserId};
