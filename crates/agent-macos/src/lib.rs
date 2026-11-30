//! Couche système macOS de l'agent (lot 10, phase 1 ; CDC §6.2 et §9.3).
//!
//! Ce crate ne sait rien du protocole de connexion : il décrit le poste et agit dessus. La colle avec
//! le cœur portable (`rmm_agent::Platform`) est dans `crates/agent/src/macos.rs`.
//!
//! - [`inventory`] : inventaire complet du lot 1 (version de macOS et build, modèle, numéro de
//!   série, processeur, mémoire, disques, interfaces, utilisateurs connectés, démarrage,
//!   applications et paquets `pkgutil`) ;
//! - [`session`] : utilisateur de la console (`scutil`) et lancement d'un programme dans sa session
//!   (`launchctl asuser` puis `sudo -u`) ;
//! - [`package`] : installation d'un `.pkg` téléchargé (`installer -pkg … -target /`), taille et
//!   SHA-256 vérifiées **avant** toute exécution, délai, journal borné ;
//! - [`install`] : ligne de commande du binaire (`install`, `uninstall`, `run`…), configuration
//!   écrite par l'installeur, démon launchd ([`launchd`]) ;
//! - [`fsutil`] : répertoires privés à root et écritures atomiques 0600 ;
//! - [`logfile`] : journal du démon dans un fichier borné, avec rotation.
//!
//! Tout est en Unix portable : les analyseurs, le rendu du plist et l'installation sont testés sous
//! Linux sur des sorties de référence relevées sur un Mac (`tests/fixtures/`, provenance dans
//! `docs/exploitation/agent-macos.md` § 8).
//! - [`desktop`] : bureau distant (phase 2) : assistant dans la session de l'utilisateur,
//!   ScreenCaptureKit et CoreGraphics chargés à l'exécution, autorisations TCC, consentement.
//!
//! Versions supportées : `docs/exploitation/agent-macos.md`.

// Les tests peuvent `expect` (lint `expect_used` du workspace). Dispense portée par chaque crate
// (et non par un `clippy.toml`, que les chaînes de construction des binaires ne copient pas).
#![cfg_attr(test, allow(clippy::expect_used))]
#![cfg(unix)]

pub mod desktop;
pub mod fsutil;
pub mod install;
pub mod inventory;
pub mod launchd;
pub mod logfile;
pub mod package;
pub mod session;

/// Répertoire de l'agent (0700, root) : configuration et, en dessous, identité et paquets.
pub const AGENT_DIR: &str = "/Library/Application Support/rmm-agent";
/// Configuration écrite par `rmm-agent install` (0600, root).
pub const CONFIG_PATH: &str = "/Library/Application Support/rmm-agent/agent.toml";
/// Identité de l'agent : clé Ed25519 (`agent.key`, 0600) et clé publique du serveur (0700, root).
pub const STATE_DIR: &str = "/Library/Application Support/rmm-agent/state";
/// Paquets téléchargés en attente d'installation (0700, root : `installer` tourne en root). Chaque
/// fichier est supprimé après l'installation.
pub const PACKAGE_CACHE_DIR: &str = "/Library/Application Support/rmm-agent/packages";
/// Binaire installé (copié là par `rmm-agent install`). Dans le répertoire de l'agent, réservé à
/// root : pas sous `/usr/local/bin`, que Homebrew (Intel) laisse au compte de l'administrateur, qui
/// pourrait alors remplacer un binaire exécuté en root.
pub const BINARY_PATH: &str = "/Library/Application Support/rmm-agent/bin/rmm-agent";
/// Étiquette du démon launchd.
pub const LAUNCHD_LABEL: &str = "fr.aidalinfo.rmm-agent";
/// Définition du démon launchd (0644, root:wheel).
pub const LAUNCHD_PLIST_PATH: &str = "/Library/LaunchDaemons/fr.aidalinfo.rmm-agent.plist";
/// Journaux du démon (0755, root), voir [`logfile`].
pub const LOG_DIR: &str = "/Library/Logs/rmm-agent";
/// Variable d'environnement posée par le plist : le démon écrit son journal dans ce répertoire
/// plutôt que sur la sortie d'erreur.
pub const LOG_DIR_ENV: &str = "RMM_AGENT_LOG_DIR";
