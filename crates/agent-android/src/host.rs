//! Ce que le cœur Rust demande à l'application Java (sens Rust → Java).
//!
//! Un seul canal : [`Host::send`] avec un [`HostEvent`], sérialisé en JSON et remis à
//! `Native.onEvent(String)` côté Java (`crate::bridge`), qui le traite sur le fil principal. Les tests
//! utilisent un hôte simulé qui enregistre les événements.
//!
//! Le texte saisi par le technicien et ses messages passent par ce canal : il n'est **jamais
//! journalisé** (`Debug` de [`HostEvent`] non utilisé dans les journaux).

use rmm_protocol::desktop::MobileAction;
use serde::Serialize;

use crate::gesture::{Action, EditKey, Gesture};

/// État de la liaison avec le serveur, affiché sur l'écran d'accueil (3b).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkState {
    Connecting,
    Online,
    Offline,
    /// Premier enrôlement réussi.
    Enrolled,
    /// L'agent ne peut pas démarrer (configuration, clés) : `detail` dit pourquoi.
    Failed,
    Stopped,
}

/// Qui a mis fin à la session (récapitulatif 3f).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    /// Le technicien (ou le serveur) a fermé la session.
    Technician,
    /// L'utilisateur a arrêté depuis la bulle ou la notification.
    User,
    /// Android a arrêté le partage d'écran (icône de diffusion, projection révoquée…).
    Capture,
    /// Le téléphone a été verrouillé (ou son écran éteint) : la session est coupée (ADR 0020).
    Locked,
}

/// Événement remis à l'application Java.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HostEvent {
    Status {
        state: LinkState,
        #[serde(skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    /// Demande de prise en main : afficher l'écran 3c (plein écran, même verrouillé).
    SessionRequest {
        request: u64,
        operator: String,
        view_only: bool,
        timeout_secs: u64,
    },
    /// La demande n'attend plus de réponse (délai dépassé, technicien parti) : fermer l'écran 3c ou
    /// abandonner le dialogue de capture.
    SessionCancelled { request: u64 },
    /// Capture en cours, session ouverte : bordure et bulle (3e).
    SessionStarted { request: u64, view_only: bool },
    /// Fin de session : arrêter la capture, retirer les superpositions, récapitulatif (3f).
    SessionEnded { request: u64, reason: EndReason },
    /// Le contrôle a été mis en pause ou repris (rafraîchir la bulle).
    Paused { paused: bool },
    /// Geste à rejouer par le service d'accessibilité : points en fraction de l'écran.
    Gesture {
        points: Vec<[f32; 2]>,
        duration_ms: u64,
    },
    /// Action système (`performGlobalAction`).
    Global { action: MobileAction },
    /// Texte à insérer dans le champ qui a le focus.
    Text { text: String },
    /// Touche d'édition à rejouer dans le champ qui a le focus.
    Key { key: EditKey },
    /// Message du technicien, affiché dans la bulle.
    OperatorMessage { text: String },
    /// Le technicien demande l'activation du service d'accessibilité : afficher l'écran qui y mène.
    AccessibilityRequested,
    /// APK vérifié à installer par `PackageInstaller` (confirmation de l'utilisateur).
    Install { version: String, path: String },
}

impl HostEvent {
    /// Événement d'une action du technicien.
    pub fn from_action(action: Action) -> Self {
        match action {
            Action::Gesture(Gesture { points, duration }) => Self::Gesture {
                points: points.iter().map(|p| [p.x, p.y]).collect(),
                duration_ms: u64::try_from(duration.as_millis()).unwrap_or(u64::MAX),
            },
            Action::Global(action) => Self::Global { action },
            Action::Text(text) => Self::Text { text },
            Action::Key(key) => Self::Key { key },
        }
    }

    /// JSON remis à Java.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }
}

/// L'application Java, vue du cœur.
pub trait Host: Send + Sync + 'static {
    fn send(&self, event: HostEvent);
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::gesture::Point;

    #[test]
    fn les_evenements_ont_la_forme_attendue_par_java() {
        let json = |event: HostEvent| -> serde_json::Value {
            serde_json::from_str(&event.to_json().expect("json")).expect("relecture")
        };
        assert_eq!(
            json(HostEvent::SessionRequest {
                request: 3,
                operator: "Lucie Martin".into(),
                view_only: true,
                timeout_secs: 30
            }),
            serde_json::json!({"type": "session_request", "request": 3, "operator": "Lucie Martin", "view_only": true, "timeout_secs": 30})
        );
        assert_eq!(
            json(HostEvent::from_action(Action::Gesture(Gesture {
                points: vec![Point { x: 0.5, y: 0.25 }],
                duration: Duration::from_millis(60),
            }))),
            serde_json::json!({"type": "gesture", "points": [[0.5, 0.25]], "duration_ms": 60})
        );
        assert_eq!(
            json(HostEvent::from_action(Action::Global(
                MobileAction::Recents
            ))),
            serde_json::json!({"type": "global", "action": "recents"})
        );
        assert_eq!(
            json(HostEvent::from_action(Action::Key(EditKey::Backspace))),
            serde_json::json!({"type": "key", "key": "backspace"})
        );
        assert_eq!(
            json(HostEvent::Status {
                state: LinkState::Online,
                detail: None
            }),
            serde_json::json!({"type": "status", "state": "online"})
        );
        assert_eq!(
            json(HostEvent::SessionEnded {
                request: 1,
                reason: EndReason::Capture
            }),
            serde_json::json!({"type": "session_ended", "request": 1, "reason": "capture"})
        );
        assert_eq!(
            json(HostEvent::SessionEnded {
                request: 2,
                reason: EndReason::Locked
            }),
            serde_json::json!({"type": "session_ended", "request": 2, "reason": "locked"})
        );
        assert_eq!(
            json(HostEvent::AccessibilityRequested),
            serde_json::json!({"type": "accessibility_requested"})
        );
    }
}
