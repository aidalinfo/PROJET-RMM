//! Bureau distant macOS (lot 10, phase 2 ; CDC §4.3 mécanisme 5, §7.1 S8 et S9 ; décisions :
//! `docs/adr/0019-bureau-distant-macos.md`).
//!
//! Le démon (root, domaine `system` de launchd) ne peut pas capturer la session graphique (Aqua)
//! de l'utilisateur. Il reçoit l'ouverture d'un bureau, lit l'utilisateur de la console
//! ([`crate::session`] : fenêtre de connexion ou personne → `no_interactive_session`), demande le
//! consentement ([`consent`] : `osascript` dans la session de l'utilisateur), puis lance
//! l'**assistant** (`rmm-agent desktop-helper`, [`helper`]) dans cette session et sous ce compte
//! (`launchctl asuser <uid> sudo -n -H -u <nom>`), relié à lui par ses tubes standard comme sous
//! Linux.
//!
//! L'assistant charge les frameworks d'Apple **à l'exécution** ([`ffi`] : `dlopen`, `dlsym`,
//! runtime Objective-C) — la chaîne de construction n'a pas le SDK et refuse tout binaire qui lie un
//! framework —, vérifie les autorisations TCC ([`tcc`]), capture par ScreenCaptureKit
//! ([`capture`]), encode en tuiles JPEG (`rmm-desktop`), injecte par CoreGraphics ([`inject`],
//! [`input`], [`keymap`]) et relaie le presse-papiers texte ([`clipboard`]).
//!
//! Tout ce module compile sous Linux : la logique (touches, entrées, écrans, consentement,
//! autorisations, blocs, chargement avec un chargeur simulé, compte rendu de démarrage sans
//! frameworks) est testée dans `seve test` ; les appels réels à macOS sont analysés par clippy pour
//! les cibles Apple dans la chaîne de construction (`build/agent-macos/`) et recettés sur un Mac.

pub mod capture;
pub mod clipboard;
pub mod consent;
pub mod cpu;
pub mod ffi;
pub mod geometry;
pub mod helper;
pub mod inject;
pub mod input;
pub mod keymap;
pub mod peer;
pub mod tcc;

/// Sous-commande du binaire qui lance l'assistant de bureau.
pub const HELPER_COMMAND: &str = "desktop-helper";
