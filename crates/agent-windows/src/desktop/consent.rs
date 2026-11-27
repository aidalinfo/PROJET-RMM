//! Consentement de l'utilisateur du poste avant une prise en main (S9, lot 4 critère 7), selon le
//! mode du groupe de la machine :
//!
//! - `ask` : une boîte de dialogue (Oui / Non) s'affiche dans la session de la console ; un refus, ou
//!   aucune réponse dans le délai, refuse la session (`ChannelRefused` : `consent_denied`,
//!   `consent_timeout`) ;
//! - `notify` : l'utilisateur est prévenu (message sans attente), la session s'ouvre ;
//! - `none` : aucune interaction.
//!
//! **Personne n'est connecté** (écran de connexion) : il n'y a personne à qui demander, la session
//! s'ouvre — c'est ce qui permet d'intervenir sur le bureau de connexion (critère 3). Le serveur a
//! journalisé l'ouverture avec le mode du groupe et le technicien.
//!
//! La boîte de dialogue est affichée par le service lui-même (`WTSSendMessageW`, dans la session de
//! la console), sans processus de plus ; ce module décide quoi afficher et interprète la réponse.
//! Portable.

use rmm_protocol::messages::ChannelRefusal;
use rmm_protocol::relay::ConsentMode;

/// Délai laissé à l'utilisateur pour répondre. Il reste sous le délai de raccordement de l'agent
/// au relais (`RelayConfig::agent_attach_timeout`, 30 s) : la jambe agent ne s'ouvre qu'après la
/// réponse, et un silence doit arriver comme `consent_timeout`, pas comme un agent absent.
pub const ASK_TIMEOUT_SECS: u32 = 20;

/// Réponses de `WTSSendMessageW` (`IDYES`, `IDNO`, `IDTIMEOUT`).
pub const ID_YES: i32 = 6;
pub const ID_NO: i32 = 7;
pub const ID_TIMEOUT: i32 = 32000;

/// Titre des messages affichés à l'utilisateur.
pub const TITLE: &str = "Assistance à distance / Remote assistance";

/// Ce qu'il faut faire avant d'ouvrir la session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsentStep {
    Proceed,
    /// Prévenir, sans attendre.
    Notify {
        message: String,
    },
    /// Demander, et attendre la réponse au plus [`ASK_TIMEOUT_SECS`].
    Ask {
        message: String,
    },
}

/// Nom du technicien tel qu'affiché : caractères de contrôle retirés, 80 caractères au plus.
pub fn display_name(operator: &str) -> String {
    let cleaned: String = operator
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    if cleaned.trim().is_empty() {
        "un technicien / a technician".to_owned()
    } else {
        cleaned
    }
}

/// Étape de consentement pour le mode `mode`, le technicien `operator`, et selon qu'un utilisateur
/// est connecté à la console.
pub fn plan(mode: ConsentMode, operator: &str, user_logged_on: bool) -> ConsentStep {
    let name = display_name(operator);
    match mode {
        ConsentMode::None => ConsentStep::Proceed,
        _ if !user_logged_on => ConsentStep::Proceed,
        ConsentMode::Notify => ConsentStep::Notify {
            message: format!(
                "{name} prend la main sur ce poste à distance.\n\n\
                 {name} is now remotely controlling this computer."
            ),
        },
        ConsentMode::Ask => ConsentStep::Ask {
            message: format!(
                "{name} demande à prendre la main sur ce poste à distance. Acceptez-vous ?\n\n\
                 {name} requests remote control of this computer. Do you accept?"
            ),
        },
    }
}

/// Réponse de la boîte de dialogue → ouverture ou refus.
pub fn outcome(response: i32) -> Result<(), ChannelRefusal> {
    match response {
        ID_YES => Ok(()),
        ID_TIMEOUT => Err(ChannelRefusal::ConsentTimeout),
        _ => Err(ChannelRefusal::ConsentDenied),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_trois_modes_du_groupe() {
        assert_eq!(plan(ConsentMode::None, "tech", true), ConsentStep::Proceed);
        let ConsentStep::Notify { message } = plan(ConsentMode::Notify, "tech@exemple.fr", true)
        else {
            panic!("notification attendue");
        };
        assert!(message.contains("tech@exemple.fr prend la main"));
        let ConsentStep::Ask { message } = plan(ConsentMode::Ask, "tech@exemple.fr", true) else {
            panic!("demande attendue");
        };
        assert!(message.contains("Acceptez-vous ?") && message.contains("Do you accept?"));
    }

    #[test]
    fn sans_utilisateur_connecte_la_session_s_ouvre() {
        assert_eq!(plan(ConsentMode::Ask, "tech", false), ConsentStep::Proceed);
        assert_eq!(
            plan(ConsentMode::Notify, "tech", false),
            ConsentStep::Proceed
        );
    }

    #[test]
    fn refus_et_silence_refusent_la_session() {
        assert_eq!(outcome(ID_YES), Ok(()));
        assert_eq!(outcome(ID_NO), Err(ChannelRefusal::ConsentDenied));
        assert_eq!(outcome(ID_TIMEOUT), Err(ChannelRefusal::ConsentTimeout));
        // Fermeture de la boîte ou réponse inattendue : refus.
        assert_eq!(outcome(0), Err(ChannelRefusal::ConsentDenied));
    }

    #[test]
    fn le_nom_affiche_est_nettoye() {
        assert_eq!(display_name("tech\u{7}\n@x"), "tech@x");
        assert_eq!(display_name(&"a".repeat(200)).len(), 80);
        assert_eq!(display_name("\n"), "un technicien / a technician");
    }
}
