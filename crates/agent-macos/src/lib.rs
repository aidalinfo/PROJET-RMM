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
//! - [`menubar`] : icône de la barre des menus qui montre à l'utilisateur les sessions des
//!   techniciens et lui permet d'y mettre fin (ADR 0021).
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
pub mod menubar;
pub mod package;
pub mod session;

/// Répertoire de l'agent (root, [`AGENT_DIR_MODE`]) : configuration et, en dessous, identité,
/// paquets et binaire.
pub const AGENT_DIR: &str = "/Library/Application Support/rmm-agent";
/// Droits de [`AGENT_DIR`] : 0711, **traversée seule** pour les autres comptes (pas de listage).
/// L'assistant de bureau tourne sous le compte de l'utilisateur de la console et exécute
/// [`BINARY_PATH`] : sans le bit `x`, `sudo -u` échoue (« Permission denied », recette M2). Ce
/// qu'il contient reste fermé : `agent.toml` 0600, `state/` et `packages/` 0700.
pub const AGENT_DIR_MODE: u32 = 0o711;
/// Droits du répertoire du binaire (`bin/`, root) et du binaire lui-même : 0755, lisibles et
/// exécutables par tous, modifiables par root seul.
pub const BINARY_DIR_MODE: u32 = 0o755;
/// Configuration écrite par `rmm-agent install` (0600, root).
pub const CONFIG_PATH: &str = "/Library/Application Support/rmm-agent/agent.toml";
/// Identité de l'agent : clé Ed25519 (`agent.key`, 0600) et clé publique du serveur (0700, root).
pub const STATE_DIR: &str = "/Library/Application Support/rmm-agent/state";
/// Paquets téléchargés en attente d'installation (0700, root : `installer` tourne en root). Chaque
/// fichier est supprimé après l'installation.
pub const PACKAGE_CACHE_DIR: &str = "/Library/Application Support/rmm-agent/packages";
/// Binaire installé (copié là par `rmm-agent install`, 0755 root, dans `bin/` 0755). Dans le
/// répertoire de l'agent, modifiable par root seul : pas sous `/usr/local/bin` ni
/// `/usr/local/libexec`, que Homebrew (Intel) laisse au compte de l'administrateur, qui pourrait
/// alors remplacer un binaire exécuté en root. Les autorisations TCC (Enregistrement de l'écran,
/// Accessibilité) sont attachées à ce chemin : il ne change pas d'une version à l'autre.
pub const BINARY_PATH: &str = "/Library/Application Support/rmm-agent/bin/rmm-agent";
/// Dossier de la licence, des notices et du code source correspondant (issue #257), écrit par
/// `install` (0755, fichiers 0644) et supprimé par `uninstall`.
pub const LICENCES_DIR: &str = "/Library/Application Support/rmm-agent/licences";
/// Étiquette du démon launchd.
pub const LAUNCHD_LABEL: &str = "fr.aidalinfo.rmm-agent";
/// Définition du démon launchd (0644, root:wheel).
pub const LAUNCHD_PLIST_PATH: &str = "/Library/LaunchDaemons/fr.aidalinfo.rmm-agent.plist";
/// Journaux du démon (0755, root), voir [`logfile`].
pub const LOG_DIR: &str = "/Library/Logs/rmm-agent";
/// Variable d'environnement posée par le plist : le démon écrit son journal dans ce répertoire
/// plutôt que sur la sortie d'erreur.
pub const LOG_DIR_ENV: &str = "RMM_AGENT_LOG_DIR";
