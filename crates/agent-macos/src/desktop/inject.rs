//! Injection des entrées des spectateurs sur un Mac : traduction ([`InputState`]) puis événements
//! CoreGraphics ([`EventPoster`]).

use std::time::Instant;

use rmm_desktop::DesktopError;
use rmm_desktop::geometry::CaptureArea;
use rmm_desktop::helper::Injector;
use rmm_protocol::desktop::DesktopControl;

use super::ffi::events::EventPoster;
use super::input::{InputState, MacEvent};

/// Injecteur du fil des entrées.
#[derive(Debug)]
pub struct MacInjector {
    state: InputState,
    poster: EventPoster,
}

impl MacInjector {
    pub fn new(poster: EventPoster) -> Self {
        Self {
            state: InputState::default(),
            poster,
        }
    }

    fn post_all(&self, events: &[MacEvent]) -> Result<(), DesktopError> {
        let mut first_error = None;
        for event in events {
            if let Err(message) = self.poster.post(event) {
                first_error.get_or_insert(message);
            }
        }
        match first_error {
            Some(message) => Err(DesktopError::other("CGEventPost", message)),
            None => Ok(()),
        }
    }
}

impl Injector for MacInjector {
    fn inject(&mut self, control: &DesktopControl, area: &CaptureArea) -> Result<(), DesktopError> {
        let events = self.state.translate(control, area, Instant::now());
        self.post_all(&events)
    }

    fn last_seq(&self) -> u32 {
        self.state.last_seq
    }

    fn release_all(&mut self) -> Result<(), DesktopError> {
        let events = self.state.release_all();
        self.post_all(&events)
    }
}
