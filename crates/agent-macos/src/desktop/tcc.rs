//! Autorisations TCC exigées par le bureau distant, et le refus rendu au technicien quand elles
//! manquent (au lieu d'un écran noir ou d'entrées perdues sans explication).
//!
//! Les deux autorisations sont accordées au **binaire de l'agent**
//! (`/Library/Application Support/rmm-agent/bin/rmm-agent`), seul chemin stable : l'assistant est ce
//! même binaire. Signé par le certificat interne (ADR 0017), il garde ses autorisations d'une
//! version à l'autre.

use rmm_protocol::messages::DisplayFailure;

/// État des autorisations du processus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Permissions {
    /// « Enregistrement de l'écran et de l'audio du système ».
    pub screen_recording: bool,
    /// « Accessibilité » (clavier et souris).
    pub accessibility: bool,
}

/// Autorisation manquante, dans l'ordre où elles sont vérifiées.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    ScreenRecording,
    Accessibility,
}

impl Missing {
    /// Cause rendue au technicien (`display_unavailable (<cause>)`).
    pub fn cause(self) -> DisplayFailure {
        match self {
            Self::ScreenRecording => DisplayFailure::ScreenRecordingDenied,
            Self::Accessibility => DisplayFailure::AccessibilityDenied,
        }
    }

    /// Détail (journal d'audit) : quoi accorder, à quel binaire, où.
    pub fn detail(self, binary: &str) -> String {
        let (name, pane) = match self {
            Self::ScreenRecording => (
                "Enregistrement de l'écran",
                "Enregistrement de l'écran et de l'audio du système",
            ),
            Self::Accessibility => ("Accessibilité", "Accessibilité"),
        };
        format!(
            "autorisation « {name} » manquante sur le poste pour {binary} : Réglages Système → \
             Confidentialité et sécurité → {pane} → activer rmm-agent (ou « + » puis ⇧⌘G et ce \
             chemin)"
        )
    }
}

/// Première autorisation manquante (`None` : tout est accordé). L'écran d'abord : sans lui, rien
/// n'est visible ; sans l'accessibilité, l'écran le serait mais clavier et souris seraient perdus
/// sans explication — refusé aussi, avec sa cause.
pub fn first_missing(permissions: Permissions) -> Option<Missing> {
    if !permissions.screen_recording {
        Some(Missing::ScreenRecording)
    } else if !permissions.accessibility {
        Some(Missing::Accessibility)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_ecran_est_verifie_avant_le_clavier() {
        let none = Permissions {
            screen_recording: false,
            accessibility: false,
        };
        assert_eq!(first_missing(none), Some(Missing::ScreenRecording));
        let screen_only = Permissions {
            screen_recording: true,
            accessibility: false,
        };
        assert_eq!(first_missing(screen_only), Some(Missing::Accessibility));
        let all = Permissions {
            screen_recording: true,
            accessibility: true,
        };
        assert_eq!(first_missing(all), None);
    }

    #[test]
    fn la_cause_et_le_detail_disent_quoi_faire() {
        assert_eq!(
            Missing::ScreenRecording.cause(),
            DisplayFailure::ScreenRecordingDenied
        );
        assert_eq!(
            Missing::Accessibility.cause(),
            DisplayFailure::AccessibilityDenied
        );
        let detail = Missing::ScreenRecording.detail(crate::BINARY_PATH);
        assert!(detail.contains("« Enregistrement de l'écran » manquante"));
        assert!(detail.contains("/Library/Application Support/rmm-agent/bin/rmm-agent"));
        assert!(
            Missing::Accessibility
                .detail("x")
                .contains("→ Accessibilité")
        );
    }
}
