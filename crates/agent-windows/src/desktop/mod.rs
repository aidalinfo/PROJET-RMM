//! Bureau distant Windows (lot 4 ; CDC §4.3 mécanisme 5, §4.4, §7.1 S9, annexe C.3 ; décision :
//! `docs/adr/0006-bureau-distant-windows.md`).
//!
//! Le service tourne en `SYSTEM` dans la session 0, qui n'a pas d'écran. À l'ouverture d'une
//! session :
//!
//! 1. le service applique le **consentement** du groupe ([`consent`]) par une boîte de dialogue
//!    affichée dans la session de la console (`WTSSendMessageW`) ;
//! 2. il crée deux **tubes nommés** réservés à `SYSTEM` ([`pipe`]) et lance un **processus
//!    assistant** (`rmm-agent.exe desktop-helper --pipe …`) dans la session de la console active,
//!    avec **son propre jeton `SYSTEM`** dont seule la session a été changée
//!    (`DuplicateTokenEx` + `SetTokenInformation(TokenSessionId)`), sur `winsta0\default`, dans un
//!    objet de travail ;
//! 3. l'assistant **suit le bureau d'entrée** (`OpenInputDesktop`, `SetThreadDesktop`) : bureau de
//!    l'utilisateur, ou bureau sécurisé `Winlogon` (invite UAC, verrouillage, connexion), que seul
//!    `SYSTEM` peut lire et piloter ; il capture ([`pipeline`] : DXGI, GDI en repli), encode (H.264
//!    par Media Foundation, matériel puis logiciel, ou tuiles JPEG [`jpeg`]) et injecte les entrées
//!    ([`input`], [`keymap`], `SendInput`) ;
//! 4. le service relaie les trames entre les tubes et la jambe agent du relais
//!    (`rmm_agent::desktop::run_desktop`, dans `agent-windows-host`), et envoie lui-même
//!    Ctrl+Alt+Suppr (`SendSAS`).
//! 5. tant que la session dure, le service **observe la console** : un utilisateur qui ouvre sa
//!    session pendant une prise en main commencée à l'écran de connexion suspend images et entrées
//!    le temps de son consentement ([`consent::watch`]) ; un refus, un silence ou un changement de
//!    session de console ferment le bureau.
//!
//! Tout ce qui se calcule sans le système (tubes, touches, géométrie, pixels, débit, consentement,
//! chaîne de capture, JPEG) est portable et testé sous Linux ; la chaîne de capture elle-même
//! (géométrie, pixels, débit, JPEG, `Pipeline`) est dans `rmm-desktop`, partagée avec l'agent
//! Linux. Les appels au système sont dans `native` (Windows seulement), vérifié par les étapes
//! « Check Windows » de la CI.

pub mod consent;
pub mod dxgi_retry;
pub mod h264;
pub mod input;
pub mod keymap;
#[cfg(windows)]
mod native;
pub mod pipe;
pub mod route;

// Chaîne de capture portable, partagée avec l'agent Linux (`crates/desktop`).
pub use rmm_desktop::{geometry, jpeg, pipeline, pixels, rate};

#[cfg(windows)]
pub use native::{DesktopHost, apply_consent, console_now, open_host, run_helper};

/// Sous-commande du binaire qui lance le processus assistant.
pub const HELPER_COMMAND: &str = "desktop-helper";
