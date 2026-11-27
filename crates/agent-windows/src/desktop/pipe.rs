//! Tubes nommés entre le service et le processus assistant : trames préfixées par leur longueur
//! (u32 petit-boutiste), chacune une trame encodée du relais (`RelayFrame`). **Deux tubes à sens
//! unique** : `…-c`, les contrôles des spectateurs (service → assistant) ; `…-i`, les images et les
//! contrôles de l'assistant (assistant → service). Un seul tube duplex, en E/S synchrones, sérialise
//! lectures et écritures sur le même objet fichier : une lecture en attente bloquerait l'envoi des
//! images. Portable, testé sous Linux.

use rmm_protocol::ids::SessionId;

pub use rmm_desktop::framing::{MAX_PIPE_FRAME, read_frame, write_frame};

/// Préfixe des tubes du bureau distant.
const PIPE_PREFIX: &str = r"\\.\pipe\rmm-desktop-";

/// Nom du tube d'une session : imprévisible (identifiant de session aléatoire) ; son ACL le réserve
/// de toute façon à `SYSTEM`.
pub fn pipe_name(session_id: SessionId) -> String {
    format!("{PIPE_PREFIX}{}", session_id.0.simple())
}

/// Tube des contrôles (service → assistant).
pub fn control_pipe(base: &str) -> String {
    format!("{base}-c")
}

/// Tube des images (assistant → service).
pub fn image_pipe(base: &str) -> String {
    format!("{base}-i")
}

/// Un nom de tube reçu en argument par l'assistant : uniquement un tube de bureau de l'agent.
pub fn valid_pipe_name(name: &str) -> bool {
    name.strip_prefix(PIPE_PREFIX)
        .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_nom_du_tube_est_propre_a_la_session_et_verifie() {
        let id = SessionId::new_random();
        let name = pipe_name(id);
        assert!(name.starts_with(r"\\.\pipe\rmm-desktop-"));
        assert!(valid_pipe_name(&name));
        assert!(!valid_pipe_name(r"\\.\pipe\autre"));
        assert!(!valid_pipe_name(&format!("{name}x")));
        assert!(!valid_pipe_name(r"\\.\pipe\rmm-desktop-..\..\x"));
        assert_eq!(control_pipe(&name), format!("{name}-c"));
        assert_eq!(image_pipe(&name), format!("{name}-i"));
    }
}
