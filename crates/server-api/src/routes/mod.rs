//! Points d'entrée, par ressource. Chaque gestionnaire prend d'abord [`crate::auth::Need`] (chaîne
//! de l'annexe C.7 et capacité exigée), puis ses paramètres et son corps.

pub(crate) mod agent_updates;
pub(crate) mod ai_access;
pub(crate) mod ai_actions;
pub(crate) mod audit;
pub(crate) mod billing;
pub(crate) mod deployments;
pub(crate) mod desktop;
pub(crate) mod download_pages;
pub(crate) mod enrollment;
pub(crate) mod eventlogs;
pub(crate) mod executions;
pub(crate) mod features;
pub(crate) mod files;
pub(crate) mod groups;
pub(crate) mod instance;
pub(crate) mod ip_allowlist;
pub(crate) mod machines;
pub(crate) mod maintenance;
pub(crate) mod me;
pub(crate) mod packages;
pub(crate) mod scheduled_tasks;
pub(crate) mod scripts;
pub(crate) mod software;
pub(crate) mod terminal;
pub(crate) mod terminal_recordings;
pub(crate) mod windows_updates;
