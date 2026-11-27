//! Consentement de l'utilisateur du poste avant une prise en main (S9, lot 4 critère 7), selon le
//! mode du groupe de la machine :
//!
//! - `ask` : une boîte de dialogue (Oui / Non) s'affiche dans la session de la console ; un refus, ou
//!   aucune réponse dans le délai, refuse la session (`ChannelRefused` : `consent_denied`,
//!   `consent_timeout`) ;
//! - `notify` : l'utilisateur est prévenu (message sans attente), la session s'ouvre ;
//! - `none` : aucune interaction et aucune interface sur le poste (ni dialogue, ni annonce du
//!   presse-papiers) : c'est le choix de l'administrateur du groupe, journalisé par le serveur.
//!
//! Le texte du dialogue et de la notification dit tout ce que le technicien obtient : l'écran, le
//! clavier et la souris, et **le presse-papiers**, relayé automatiquement dans les deux sens
//! (décision du commanditaire du 2026-11-27, ADR 0006).
//!
//! **Personne n'est connecté** (écran de connexion) : il n'y a personne à qui demander, la session
//! s'ouvre — c'est ce qui permet d'intervenir sur le bureau de connexion (critère 3). Le serveur a
//! journalisé l'ouverture avec le mode du groupe et le technicien. **Présence inconnue** (la
//! question au système a échoué) : traitée comme un utilisateur connecté, on demande.
//!
//! **Pendant la session**, le service surveille la console ([`watch`]) : si un utilisateur ouvre sa
//! session alors que la prise en main avait commencé sans personne, images et entrées sont
//! suspendues et le consentement est appliqué pour lui ; s'il refuse ou ne répond pas, la session
//! se ferme. Si la console passe à une autre session Windows, l'assistant (rattaché à l'ancienne)
//! ne peut pas la suivre : la session de bureau se ferme.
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

/// Ce qu'il faut faire avant d'ouvrir (ou de poursuivre) la session.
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

/// Présence d'un utilisateur sur la session de la console.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// Un utilisateur a ouvert sa session.
    LoggedOn,
    /// Personne : écran de connexion.
    Nobody,
    /// Le système n'a pas répondu : traité comme [`Presence::LoggedOn`] (on demande).
    Unknown,
}

impl Presence {
    /// Présence d'après le nom d'utilisateur de la session (`WTSUserName`) : `None` si la question
    /// a échoué, nom vide si personne n'est connecté.
    pub fn from_user_name(name: Option<&str>) -> Self {
        match name {
            None => Self::Unknown,
            Some(name) if name.trim().is_empty() => Self::Nobody,
            Some(_) => Self::LoggedOn,
        }
    }

    /// Quelqu'un peut être devant le poste : le consentement s'applique.
    pub fn needs_consent(self) -> bool {
        self != Self::Nobody
    }
}

/// La console vue par le service : session Windows active (`None` : aucune, ce qui arrive un
/// instant pendant une bascule de session) et présence d'un utilisateur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Console {
    pub session: Option<u32>,
    pub presence: Presence,
}

/// Ce que la surveillance de la console demande au service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transition {
    /// Rien n'a changé (ou état transitoire) : la référence reste la même.
    Keep,
    /// Changement sans conséquence (déconnexion, présence devenue inconnue après un
    /// consentement…) : l'observation devient la référence.
    Rebase,
    /// Un utilisateur est arrivé : suspendre images et entrées, appliquer cette étape ; s'il
    /// accepte (ou s'il est prévenu), reprendre avec l'observation pour référence, sinon fermer.
    Reconsent(ConsentStep),
    /// Fermer la session de bureau.
    Close(ChannelRefusal),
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

/// Étape de consentement pour le mode `mode`, le technicien `operator`, et selon la présence d'un
/// utilisateur sur la console.
pub fn plan(mode: ConsentMode, operator: &str, presence: Presence) -> ConsentStep {
    let name = display_name(operator);
    match mode {
        ConsentMode::None => ConsentStep::Proceed,
        _ if !presence.needs_consent() => ConsentStep::Proceed,
        ConsentMode::Notify => ConsentStep::Notify {
            message: format!(
                "{name} prend la main sur ce poste à distance : il voit votre écran, utilise \
                 votre clavier et votre souris, et le texte que vous copiez est partagé avec \
                 lui.\n\n\
                 {name} is now remotely controlling this computer: they can see your screen, use \
                 your keyboard and mouse, and text you copy is shared with them."
            ),
        },
        ConsentMode::Ask => ConsentStep::Ask {
            message: format!(
                "{name} demande à prendre la main sur ce poste à distance : il pourra voir votre \
                 écran, utiliser votre clavier et votre souris, et le texte que vous copiez sera \
                 partagé avec lui. Acceptez-vous ?\n\n\
                 {name} requests remote control of this computer: they will be able to see your \
                 screen, use your keyboard and mouse, and text you copy will be shared with \
                 them. Do you accept?"
            ),
        },
    }
}

/// Surveillance de la console pendant une session : compare l'observation `now` à la référence
/// `baseline` (l'état pour lequel le consentement a été appliqué en dernier).
///
/// - aucune session de console (`now.session` absente) : état transitoire, rien ne change ;
/// - autre session Windows que la référence : l'assistant ne peut pas la suivre, la session de
///   bureau se ferme (`no_interactive_session`), quel que soit le mode ;
/// - même session, personne → quelqu'un (ou présence inconnue), en mode `ask` ou `notify` :
///   nouveau consentement, pour cet utilisateur ;
/// - tout autre changement devient la nouvelle référence.
pub fn watch(mode: ConsentMode, operator: &str, baseline: Console, now: Console) -> Transition {
    let Some(session) = now.session else {
        return Transition::Keep;
    };
    if baseline.session != Some(session) {
        return Transition::Close(ChannelRefusal::NoInteractiveSession);
    }
    if now.presence == baseline.presence {
        return Transition::Keep;
    }
    let arrived = !baseline.presence.needs_consent() && now.presence.needs_consent();
    if !arrived {
        return Transition::Rebase;
    }
    match plan(mode, operator, now.presence) {
        ConsentStep::Proceed => Transition::Rebase,
        step => Transition::Reconsent(step),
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

    const ALL_MODES: [ConsentMode; 3] = [ConsentMode::Ask, ConsentMode::Notify, ConsentMode::None];

    fn console(session: Option<u32>, presence: Presence) -> Console {
        Console { session, presence }
    }

    fn message(step: ConsentStep) -> String {
        match step {
            ConsentStep::Ask { message } | ConsentStep::Notify { message } => message,
            ConsentStep::Proceed => panic!("message attendu"),
        }
    }

    #[test]
    fn les_trois_modes_du_groupe() {
        let none = plan(ConsentMode::None, "tech", Presence::LoggedOn);
        assert_eq!(none, ConsentStep::Proceed);
        let notify = plan(ConsentMode::Notify, "tech@exemple.fr", Presence::LoggedOn);
        assert!(matches!(notify, ConsentStep::Notify { .. }));
        assert!(message(notify).contains("tech@exemple.fr prend la main"));
        let ask = plan(ConsentMode::Ask, "tech@exemple.fr", Presence::LoggedOn);
        assert!(matches!(ask, ConsentStep::Ask { .. }));
        let ask = message(ask);
        assert!(ask.contains("Acceptez-vous ?") && ask.contains("Do you accept?"));
    }

    #[test]
    fn le_dialogue_et_la_notification_annoncent_le_presse_papiers() {
        for mode in [ConsentMode::Ask, ConsentMode::Notify] {
            let text = message(plan(mode, "tech", Presence::LoggedOn));
            for expected in [
                "votre écran",
                "votre clavier et votre souris",
                "le texte que vous copiez",
                "partagé avec lui",
                "your screen",
                "your keyboard and mouse",
                "text you copy",
                "shared with them",
            ] {
                assert!(text.contains(expected), "{mode:?} : « {expected} » absent");
            }
        }
    }

    #[test]
    fn sans_utilisateur_connecte_la_session_s_ouvre() {
        for mode in ALL_MODES {
            assert_eq!(plan(mode, "tech", Presence::Nobody), ConsentStep::Proceed);
        }
    }

    #[test]
    fn une_presence_inconnue_est_traitee_comme_un_utilisateur_connecte() {
        let ask = plan(ConsentMode::Ask, "tech", Presence::Unknown);
        assert!(matches!(ask, ConsentStep::Ask { .. }));
        let notify = plan(ConsentMode::Notify, "tech", Presence::Unknown);
        assert!(matches!(notify, ConsentStep::Notify { .. }));
        let none = plan(ConsentMode::None, "tech", Presence::Unknown);
        assert_eq!(none, ConsentStep::Proceed);
    }

    #[test]
    fn la_presence_se_deduit_du_nom_d_utilisateur() {
        assert_eq!(Presence::from_user_name(None), Presence::Unknown);
        assert_eq!(Presence::from_user_name(Some("")), Presence::Nobody);
        assert_eq!(Presence::from_user_name(Some("  ")), Presence::Nobody);
        assert_eq!(Presence::from_user_name(Some("alice")), Presence::LoggedOn);
    }

    #[test]
    fn un_utilisateur_qui_ouvre_sa_session_est_consulte() {
        let before = console(Some(1), Presence::Nobody);
        for presence in [Presence::LoggedOn, Presence::Unknown] {
            let now = console(Some(1), presence);
            let ask = watch(ConsentMode::Ask, "tech", before, now);
            assert!(matches!(
                ask,
                Transition::Reconsent(ConsentStep::Ask { .. })
            ));
            let notify = watch(ConsentMode::Notify, "tech", before, now);
            assert!(matches!(
                notify,
                Transition::Reconsent(ConsentStep::Notify { .. })
            ));
            // Mode `none` : aucune interface, la session continue.
            let none = watch(ConsentMode::None, "tech", before, now);
            assert_eq!(none, Transition::Rebase);
        }
    }

    #[test]
    fn sans_arrivee_d_un_utilisateur_rien_n_est_redemande() {
        let logged = console(Some(1), Presence::LoggedOn);
        let nobody = console(Some(1), Presence::Nobody);
        let unknown = console(Some(1), Presence::Unknown);
        for mode in ALL_MODES {
            assert_eq!(watch(mode, "tech", nobody, nobody), Transition::Keep);
            assert_eq!(watch(mode, "tech", logged, logged), Transition::Keep);
            // Déconnexion, ou présence devenue inconnue après un consentement : nouvelle
            // référence, sans dialogue.
            assert_eq!(watch(mode, "tech", logged, nobody), Transition::Rebase);
            assert_eq!(watch(mode, "tech", logged, unknown), Transition::Rebase);
            assert_eq!(watch(mode, "tech", unknown, logged), Transition::Rebase);
        }
        // Après une déconnexion, la connexion suivante est de nouveau consultée.
        let again = watch(ConsentMode::Ask, "tech", nobody, logged);
        assert!(matches!(
            again,
            Transition::Reconsent(ConsentStep::Ask { .. })
        ));
    }

    #[test]
    fn une_console_absente_un_instant_ne_change_rien() {
        let before = console(Some(1), Presence::Nobody);
        for presence in [Presence::Nobody, Presence::LoggedOn, Presence::Unknown] {
            let now = console(None, presence);
            assert_eq!(
                watch(ConsentMode::Ask, "tech", before, now),
                Transition::Keep
            );
        }
    }

    #[test]
    fn une_autre_session_de_console_ferme_le_bureau() {
        let before = console(Some(1), Presence::Nobody);
        for mode in ALL_MODES {
            for presence in [Presence::Nobody, Presence::LoggedOn, Presence::Unknown] {
                let now = console(Some(2), presence);
                assert_eq!(
                    watch(mode, "tech", before, now),
                    Transition::Close(ChannelRefusal::NoInteractiveSession)
                );
            }
        }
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
