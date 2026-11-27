//! Bureau distant Linux, sessions X11 (lot 9 ; CDC §4.3 mécanisme 5, §7.1 S9 ; décisions :
//! `docs/adr/0010-bureau-distant-x11.md`, `docs/adr/0009-wayland-agent-linux.md`).
//!
//! Le service (root) reçoit l'ouverture d'un bureau ; il lit la session de la console
//! ([`crate::session`]) : personne ou écran de connexion → `no_interactive_session` ; session
//! **Wayland** → `wayland_session` (non pris en charge, ADR 0009) ; session X11 → consentement
//! ([`consent`], dialogue affiché sous le compte de l'utilisateur), puis lancement de l'**assistant**
//! ([`helper`], `rmm-agent desktop-helper`) sous le compte et avec l'environnement de l'utilisateur.
//! L'assistant capture ([`x11`] : `GetImage`, RandR), encode (tuiles JPEG de `rmm-desktop`) et
//! injecte ([`input`], [`keymap`] : XTEST) ; il parle au service par ses tubes standard.
//!
//! Tout ce qui se calcule sans serveur X (touches, entrées, consentement, écrans, format d'image)
//! est testé sans affichage ; la capture et l'injection réelles demandent un serveur X.

pub mod consent;
pub mod helper;
pub mod input;
pub mod keymap;
pub mod x11;

/// Sous-commande du binaire qui lance l'assistant de bureau.
pub const HELPER_COMMAND: &str = "desktop-helper";
