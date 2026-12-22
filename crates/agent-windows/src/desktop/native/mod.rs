//! Partie Windows du bureau distant : lancement de l'assistant par le service ([`service`]),
//! assistant ([`helper`]) et ses briques : bureau d'entrée ([`input_desktop`]), capture
//! ([`capture`]), encodeur Media Foundation ([`encoder`]), injection ([`inject`]), presse-papiers
//! ([`clipboard`]), charge CPU ([`cpu`]), relevé d'une capture noire ([`probe`]).

mod capture;
mod clipboard;
mod cpu;
mod encoder;
mod helper;
mod inject;
mod input_desktop;
mod probe;
mod service;

pub use helper::run_helper;
pub use service::{DesktopHost, apply_consent, console_now, open_host};
