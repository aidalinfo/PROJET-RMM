//! Bureau distant Linux, sessions X11 et Wayland GNOME / KDE Plasma (lot 9 ; CDC §4.3 mécanisme 5,
//! §7.1 S9 ; décisions : `docs/adr/0010-bureau-distant-x11.md`,
//! `docs/adr/0025-bureau-distant-wayland.md`).
//!
//! Le service (root) reçoit l'ouverture d'un bureau ; il lit la session de la console
//! ([`crate::session`]) : personne ou écran de connexion → `no_interactive_session` ; session
//! Wayland d'un autre compositeur que GNOME ou KDE Plasma → `wayland_session` ; sinon consentement
//! ([`consent`], dialogue affiché sous le compte de l'utilisateur), puis lancement de l'**assistant**
//! ([`helper`], `rmm-agent desktop-helper`) sous le compte et avec l'environnement de l'utilisateur.
//! L'assistant capture, encode (tuiles JPEG de `rmm-desktop`) et injecte ; il parle au service par
//! ses tubes standard :
//!
//! - X11 : [`x11`] (`GetImage`, RandR, XTEST), [`input`], [`keymap`] ;
//! - Wayland : [`wayland`] (assemblage des écrans, entrées), [`mutter`] (GNOME), [`kwin`] (KDE),
//!   [`pipewire`] (images des écrans, bibliothèque chargée à l'exécution).
//!
//! Tout ce qui se calcule sans affichage (touches, entrées, consentement, écrans, formats d'image,
//! paramètres PipeWire, choix du compositeur) est testé sans affichage ; la capture et l'injection
//! réelles demandent un serveur X ou un compositeur.

pub mod consent;
pub mod helper;
pub mod input;
pub mod keymap;
pub mod kwin;
pub mod mutter;
pub mod pipewire;
pub mod wayland;
pub mod x11;

/// Sous-commande du binaire qui lance l'assistant de bureau.
pub const HELPER_COMMAND: &str = "desktop-helper";
