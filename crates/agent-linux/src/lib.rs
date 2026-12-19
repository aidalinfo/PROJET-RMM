//! Couche système Linux de l'agent (lot 9, CDC §6.2 et §9.3).
//!
//! Ce crate ne sait rien du protocole de connexion : il décrit le poste et agit dessus. La colle avec
//! le cœur portable (`rmm_agent::Platform`) est dans `crates/agent/src/linux.rs`.
//!
//! - [`inventory`] : inventaire complet du lot 1 (distribution, noyau, matériel, disques, interfaces,
//!   utilisateurs connectés, démarrage, paquets installés dpkg ou rpm) ;
//! - [`package`] : installation d'un paquet `.deb` (`apt-get`) ou `.rpm` (`dnf`) téléchargé, taille et
//!   SHA-256 vérifiées **avant** toute exécution, délai, journal borné ;
//! - [`install`] : ligne de commande du binaire (`install`, `uninstall`, `run`…), configuration
//!   écrite par l'installeur, service systemd ;
//! - [`desktop`] : bureau distant des sessions X11 (capture, injection, consentement, assistant) ;
//! - [`session`] : utilisateur connecté à la console (session active de `seat0` selon
//!   `systemd-logind`), son compte, ses groupes et l'environnement de sa session (contexte
//!   `LoggedOnUser` des commandes et du terminal) ;
//! - [`tray`] : icône des sessions de techniciens dans la zone de notification
//!   (StatusNotifierItem, assistant sous le compte de l'utilisateur) ;
//! - [`fsutil`] : répertoires privés à root et écritures atomiques 0600 (clé de l'agent sous
//!   [`STATE_DIR`]).
//!
//! Distributions supportées : voir `docs/exploitation/agent-linux.md`.

// Les tests peuvent `expect` (lint `expect_used` du workspace). Dispense portée par chaque crate
// (et non par un `clippy.toml`, que les chaînes de construction des binaires ne copient pas).
#![cfg_attr(test, allow(clippy::expect_used))]
#![cfg(target_os = "linux")]

pub mod desktop;
pub mod fsutil;
pub mod install;
pub mod inventory;
pub mod os_release;
pub mod package;
pub mod session;
pub mod tray;

/// Répertoire de la configuration (0700, root).
pub const CONFIG_DIR: &str = "/etc/rmm-agent";
/// Configuration écrite par `rmm-agent install` (0600, root). Même valeur que
/// `rmm_agent::config::DEFAULT_CONFIG_PATH_UNIX`.
pub const CONFIG_PATH: &str = "/etc/rmm-agent/agent.toml";
/// Identité de l'agent : clé Ed25519 (`agent.key`, 0600) et clé publique du serveur (0700, root).
/// Même valeur que `rmm_agent::config::DEFAULT_STATE_DIR_UNIX`.
pub const STATE_DIR: &str = "/var/lib/rmm-agent";
/// Paquets téléchargés en attente d'installation (0755 : `apt-get` les relit sous le compte `_apt`).
/// Chaque fichier est supprimé après l'installation.
pub const PACKAGE_CACHE_DIR: &str = "/var/cache/rmm-agent/packages";
/// Unité systemd livrée par les paquets.
pub const UNIT_NAME: &str = "rmm-agent.service";
/// Dossier de la licence, des notices et du code source correspondant (issue #257) : celui où les
/// paquets .deb et .rpm les posent ; `install` y recrée ce qui manque (binaire nu).
pub const LICENCES_DIR: &str = "/usr/share/doc/rmm-agent";

/// Binaire livré par les paquets.
pub const BINARY_PATH: &str = "/usr/bin/rmm-agent";
