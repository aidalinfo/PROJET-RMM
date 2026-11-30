//! Événements clavier, souris et molette postés par CoreGraphics (`CGEventPost` au niveau HID,
//! comme un périphérique) : exige l'autorisation « Accessibilité ».

use super::api::{CFRef, CGPoint, CoreFoundation, CoreGraphics};
use super::{LoadError, Loader};
use crate::desktop::input::{MacEvent, event_type};
use crate::desktop::keymap::flags;

/// `kCGEventSourceStateHIDSystemState`.
const SOURCE_HID_SYSTEM_STATE: i32 = 1;
/// `kCGHIDEventTap`.
const HID_EVENT_TAP: u32 = 0;
/// `kCGScrollEventUnitLine`.
const SCROLL_UNIT_LINE: u32 = 1;
/// `kCGMouseEventClickState`.
const FIELD_CLICK_STATE: u32 = 1;
/// Modificateurs que l'agent pose lui-même ; les autres drapeaux (pavé numérique, Fn, Verr. Maj)
/// restent ceux que CoreGraphics a calculés.
const OWN_FLAGS: u64 = flags::SHIFT | flags::CONTROL | flags::OPTION | flags::COMMAND;

/// Drapeaux d'un événement : ceux du système, modificateurs remplacés par `ours`.
pub fn merge_flags(system: u64, ours: u64) -> u64 {
    (system & !OWN_FLAGS) | (ours & OWN_FLAGS)
}

/// Source d'événements de l'assistant.
pub struct EventPoster {
    cg: CoreGraphics,
    cf: CoreFoundation,
    source: CFRef,
}

// SAFETY: la source d'événements est un objet CoreFoundation possédé, utilisé par un seul fil à la
// fois (`&self` sur le fil des entrées) ; CoreGraphics accepte des événements de tout fil.
unsafe impl Send for EventPoster {}

impl std::fmt::Debug for EventPoster {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventPoster").finish_non_exhaustive()
    }
}

impl EventPoster {
    pub fn load(loader: &mut dyn Loader) -> Result<Self, LoadError> {
        let cg = CoreGraphics::load(loader)?;
        let cf = CoreFoundation::load(loader)?;
        // SAFETY: `CGEventSourceCreate(kCGEventSourceStateHIDSystemState)` rend une source
        // possédée (libérée dans `drop`) ou NULL.
        let source = unsafe { (cg.event_source_create)(SOURCE_HID_SYSTEM_STATE) };
        if !source.is_null() {
            // Pas de mise en sourdine des événements locaux après un événement posté (0,25 s par
            // défaut) : l'utilisateur du poste garde la main en même temps que le technicien.
            // SAFETY: `source` est une source vivante.
            unsafe { (cg.event_source_set_local_events_suppression_interval)(source, 0.0) };
        }
        Ok(Self { cg, cf, source })
    }

    /// Poste `event`.
    pub fn post(&self, event: &MacEvent) -> Result<(), String> {
        let cg = &self.cg;
        let (created, ours) = match *event {
            MacEvent::Key {
                keycode,
                down,
                event,
                flags,
            } => {
                // SAFETY: source vivante (ou NULL, admis) ; rend un événement possédé ou NULL.
                let created =
                    unsafe { (cg.event_create_keyboard_event)(self.source, keycode, down) };
                if !created.is_null() && event == event_type::FLAGS_CHANGED {
                    // SAFETY: `created` est un événement vivant.
                    unsafe { (cg.event_set_type)(created, event_type::FLAGS_CHANGED) };
                }
                (created, flags)
            }
            MacEvent::Mouse {
                event,
                x,
                y,
                button,
                clicks,
                flags,
            } => {
                // SAFETY: idem ; `CGPoint` passé par valeur.
                let created = unsafe {
                    (cg.event_create_mouse_event)(self.source, event, CGPoint { x, y }, button)
                };
                if !created.is_null() && clicks > 0 {
                    // SAFETY: `created` est un événement vivant.
                    unsafe {
                        (cg.event_set_integer_value_field)(created, FIELD_CLICK_STATE, clicks)
                    };
                }
                (created, flags)
            }
            MacEvent::Scroll {
                vertical,
                horizontal,
                flags,
            } => {
                // SAFETY: idem ; deux axes, en lignes.
                let created = unsafe {
                    (cg.event_create_scroll_wheel_event2)(
                        self.source,
                        SCROLL_UNIT_LINE,
                        2,
                        vertical,
                        horizontal,
                        0,
                    )
                };
                (created, flags)
            }
        };
        if created.is_null() {
            return Err("CoreGraphics n'a pas créé l'événement".to_owned());
        }
        // SAFETY: `created` est un événement vivant et possédé, posté puis libéré une fois.
        unsafe {
            let system = (cg.event_get_flags)(created);
            (cg.event_set_flags)(created, merge_flags(system, ours));
            (cg.event_post)(HID_EVENT_TAP, created);
            (self.cf.release)(created.cast_const());
        }
        Ok(())
    }
}

impl Drop for EventPoster {
    fn drop(&mut self) {
        if !self.source.is_null() {
            // SAFETY: libération unique de la source créée dans `load`.
            unsafe { (self.cf.release)(self.source.cast_const()) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_modificateurs_de_l_agent_remplacent_ceux_du_systeme() {
        let numeric_pad = 0x0020_0000;
        // Le système a posé « pavé numérique » et un Maj fantôme : Maj retiré, Commande posée.
        assert_eq!(
            merge_flags(numeric_pad | flags::SHIFT, flags::COMMAND),
            numeric_pad | flags::COMMAND
        );
        assert_eq!(merge_flags(0, 0), 0);
    }
}
