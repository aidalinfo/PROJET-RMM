//! Couche système Windows de l'agent (CDC lot 0 ; §4.3 mécanismes 6 et 8 ; §7.1 S1, S2, S4, S11).
//!
//! Modules :
//! - [`eventlog`] : journaux d'événements par `EvtQuery` (décision D1) ;
//! - [`inventory`] : inventaire du poste (registre, SMBIOS, API Win32), logiciels installés compris ;
//! - [`conpty`] : terminal interactif (pseudo-console ConPTY, PowerShell ou `cmd`) ;
//! - [`desktop`] : bureau distant (processus assistant dans la session de la console, capture,
//!   encodage H.264 ou JPEG, injection, consentement) ;
//! - [`exec`] : exécution PowerShell et `cmd` dans un objet de travail, en `SYSTEM` ou dans la
//!   session de l'utilisateur connecté ;
//! - [`files`] : contrôle, avant réécriture, du fichier temporaire d'un transfert repris (#11) ;
//! - [`system_dll`] : DLL système facultatives (`sas.dll`, `mfplat.dll`) chargées à la demande,
//!   jamais importées (l'agent doit démarrer sur Windows Server Core, issue #44) ;
//! - [`keystore`] : clé de l'agent protégée par DPAPI dans `C:\ProgramData\rmm` ;
//! - [`service`] : service Windows `LocalSystem` (démarrage automatique, redémarrage sur échec),
//!   installation et désinstallation ;
//! - [`install`] : ligne de commande de `rmm-agent.exe` et fichier `agent.toml` de l'installeur ;
//! - [`package`] : installation de paquets (MSI, EXE silencieux, winget), téléchargement vérifié
//!   (taille, SHA-256) avant toute exécution (lot 5) ;
//! - [`update`] : auto-mise à jour (bascule par le chemin du binaire du service, candidat dans un
//!   objet de travail) ;
//! - [`windows_update`] : correctifs Windows en attente et leur installation par l'API COM de Windows
//!   Update (lot 5) ;
//! - [`protocol`] : traduction entre les types de ce crate et ceux de `rmm-protocol` ;
//! - [`tray`] : icône des sessions de techniciens dans la zone de notification (flyout, états,
//!   notifications), dessinée par un assistant dans la session de l'utilisateur.
//!
//! Tout ce qui se calcule sans appel au système (analyse, lignes de commande, traductions) compile et
//! se teste sous Linux ; seuls les appels au système sont derrière `#[cfg(windows)]`. Ce crate reste
//! en Rust pur : la CI le vérifie pour les cibles MSVC sans compilateur C.

// Les tests peuvent `expect` (lint `expect_used` du workspace). Dispense portée par chaque crate
// (et non par un `clippy.toml`, que les chaînes de construction des binaires ne copient pas).
#![cfg_attr(test, allow(clippy::expect_used))]

#[cfg(windows)]
mod acl;
pub mod conpty;
pub mod desktop;
mod error;
pub mod eventlog;
pub mod exec;
pub mod files;
pub mod install;
pub mod inventory;
pub mod keystore;
pub mod package;
pub mod protocol;
pub mod sddl;
pub mod service;
pub mod system_dll;
pub mod tray;
pub mod update;
pub mod windows_update;
// Aides utilisées par le code Windows ; testées sous Linux.
#[cfg_attr(not(windows), allow(dead_code))]
mod wide;

pub use error::SystemError;

/// Répertoire des données de l'agent (configuration, clés), réservé à `SYSTEM` et aux
/// administrateurs.
pub const DATA_DIR: &str = r"C:\ProgramData\rmm";
/// Nom du répertoire d'installation du binaire, sous le dossier « Program Files » du système
/// (résolu par `FOLDERID_ProgramFiles`, pas supposé sur `C:`, #16 : voir
/// [`install::install_dir_in`]).
pub const INSTALL_DIR_NAME: &str = "rmm";
/// Nom du binaire installé.
pub const EXECUTABLE_NAME: &str = "rmm-agent.exe";
