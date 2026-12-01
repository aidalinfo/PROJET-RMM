//! Demande d'aide de l'utilisateur du téléphone (lot 13 ; [`rmm_protocol::help`]).
//!
//! Java appelle `Native.requestHelp(origin, text)` depuis l'accueil (3b) ou depuis « Pas encore »
//! à la fin d'une session (3f) ; le cœur envoie [`AgentMessage::HelpRequest`] par la file de
//! l'agent. **Hors connexion, rien n'est mis en file** : la file de l'agent n'est vidée qu'à la
//! connexion suivante, peut-être des heures plus tard, quand l'utilisateur ne l'attend plus.
//! L'application dit alors clairement que la demande n'est pas partie.

use std::sync::{Mutex, PoisonError};

use rmm_agent::Outbox;
use rmm_protocol::help::{HelpMessageError, HelpOrigin, HelpRequest};
use rmm_protocol::messages::AgentMessage;
use time::OffsetDateTime;
use tokio::sync::watch;

/// Codes d'origine passés par Java (`Native.HELP_FROM_*`).
pub fn origin_from_code(code: i32) -> Option<HelpOrigin> {
    match code {
        0 => Some(HelpOrigin::Home),
        1 => Some(HelpOrigin::SessionEnd),
        _ => None,
    }
}

/// Pourquoi la demande n'est pas partie. Son [`HelpError::code`] est rendu à Java, qui affiche le
/// message correspondant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HelpError {
    /// L'agent ne tourne pas (téléphone non enrôlé, service arrêté).
    #[error("agent arrêté")]
    NotRunning,
    /// L'agent tourne mais n'est pas relié au serveur.
    #[error("agent non relié au serveur")]
    Offline,
    /// Texte trop long ou illisible, ou origine inconnue.
    #[error("demande invalide")]
    Invalid,
}

impl HelpError {
    /// Code stable lu par Java.
    pub fn code(self) -> &'static str {
        match self {
            Self::NotRunning => "not_running",
            Self::Offline => "offline",
            Self::Invalid => "invalid",
        }
    }
}

impl From<HelpMessageError> for HelpError {
    fn from(_: HelpMessageError) -> Self {
        Self::Invalid
    }
}

/// File d'envoi de l'agent et état de sa liaison, branchés au démarrage de l'agent.
#[derive(Default)]
pub struct HelpLink {
    link: Mutex<Option<(Outbox, watch::Receiver<bool>)>>,
}

impl std::fmt::Debug for HelpLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HelpLink").finish_non_exhaustive()
    }
}

impl HelpLink {
    /// Branche la file d'envoi et l'état de connexion de l'agent (`Agent::outbox`,
    /// `Agent::connection`).
    pub fn attach(&self, outbox: Outbox, connected: watch::Receiver<bool>) {
        *self.link.lock().unwrap_or_else(PoisonError::into_inner) = Some((outbox, connected));
    }

    /// Envoie la demande si l'agent est relié au serveur.
    pub fn request(&self, origin: HelpOrigin, text: Option<&str>) -> Result<(), HelpError> {
        let request = HelpRequest::new(origin, text, OffsetDateTime::now_utc())?;
        let guard = self.link.lock().unwrap_or_else(PoisonError::into_inner);
        let Some((outbox, connected)) = guard.as_ref() else {
            return Err(HelpError::NotRunning);
        };
        if !*connected.borrow() {
            return Err(HelpError::Offline);
        }
        outbox
            .send(AgentMessage::HelpRequest(request))
            .map_err(|_| HelpError::NotRunning)?;
        tracing::info!(?origin, "demande d'aide envoyée");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use rmm_protocol::help::MAX_HELP_MESSAGE_BYTES;

    use super::*;

    #[test]
    fn sans_agent_rien_ne_part() {
        let link = HelpLink::default();
        assert_eq!(
            link.request(HelpOrigin::Home, None),
            Err(HelpError::NotRunning)
        );
        assert_eq!(HelpError::NotRunning.code(), "not_running");
    }

    #[test]
    fn hors_connexion_rien_n_est_mis_en_file() {
        let link = HelpLink::default();
        let (outbox, mut sent) = Outbox::channel();
        let (state, connected) = watch::channel(false);
        link.attach(outbox, connected);

        assert_eq!(
            link.request(HelpOrigin::Home, Some("Le Wi-Fi ne marche plus")),
            Err(HelpError::Offline)
        );
        assert!(sent.try_recv().is_err(), "rien en file hors connexion");

        state.send_replace(true);
        link.request(HelpOrigin::SessionEnd, Some("  Toujours pas de son  "))
            .expect("envoyée");
        let Ok(AgentMessage::HelpRequest(request)) = sent.try_recv() else {
            panic!("demande d'aide attendue");
        };
        assert_eq!(request.origin, HelpOrigin::SessionEnd);
        assert_eq!(request.message.as_deref(), Some("Toujours pas de son"));
    }

    #[test]
    fn un_texte_trop_long_est_refuse_avant_l_envoi() {
        let link = HelpLink::default();
        let (outbox, mut sent) = Outbox::channel();
        let (_state, connected) = watch::channel(true);
        link.attach(outbox, connected);
        let text = "x".repeat(MAX_HELP_MESSAGE_BYTES + 1);
        assert_eq!(
            link.request(HelpOrigin::Home, Some(&text)),
            Err(HelpError::Invalid)
        );
        assert!(sent.try_recv().is_err());
        assert_eq!(origin_from_code(0), Some(HelpOrigin::Home));
        assert_eq!(origin_from_code(1), Some(HelpOrigin::SessionEnd));
        assert_eq!(origin_from_code(7), None);
    }

    #[test]
    fn l_agent_arrete_ne_recoit_plus() {
        let link = HelpLink::default();
        let (outbox, sent) = Outbox::channel();
        let (_state, connected) = watch::channel(true);
        link.attach(outbox, connected);
        drop(sent);
        assert_eq!(
            link.request(HelpOrigin::Home, None),
            Err(HelpError::NotRunning)
        );
    }
}
