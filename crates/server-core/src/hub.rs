//! Contrat entre la passerelle des agents (`server-gateway`, qui tient les connexions) et les
//! services qui leur donnent des ordres (`server-api`, `server-tasks`, `server-relay`).
//!
//! La passerelle implémente [`AgentHub`] ; les autres services ne voient que ce trait. Ils n'y
//! accèdent qu'avec l'[`AgentId`] d'une machine **lue au travers d'une [`crate::OrgScope`]** : le
//! cloisonnement est fait avant l'envoi, par la couche d'accès aux données (C1, C2).

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use rmm_protocol::ids::{AgentId, RequestId};
use rmm_protocol::messages::{AgentError, AgentMessage, Correlation, ServerMessage};
use tokio::sync::broadcast;

use crate::ids::MachineId;
use crate::scope::OrgId;

/// Message reçu d'un agent, avec la machine et l'organisation auxquelles il appartient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentEvent {
    pub org: OrgId,
    pub machine: MachineId,
    pub agent: AgentId,
    pub message: AgentMessage,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DispatchError {
    /// L'agent n'est pas connecté. Rien n'est mis en file d'attente (lot 2, critère 5).
    #[error("machine hors ligne")]
    Offline,
    #[error("pas de réponse de l'agent dans le délai")]
    Timeout,
    /// File d'envoi de l'agent pleine : l'ordre n'est **pas parti**, contrairement à
    /// [`Self::Timeout`]. Même texte : pour l'utilisateur, l'agent ne répond pas (la console le
    /// traduit d'après ce texte).
    #[error("pas de réponse de l'agent dans le délai")]
    QueueFull,
    /// La connexion s'est fermée avant la réponse.
    #[error("connexion de l'agent fermée avant la réponse")]
    Disconnected,
    /// L'ordre n'attend pas de réponse identifiée (pas de `request_id`) : utiliser `send`.
    #[error("cet ordre ne porte pas d'identifiant de requête")]
    NotARequest,
    /// L'agent a répondu par une erreur.
    #[error("erreur de l'agent : {}", .0.message)]
    Agent(AgentError),
}

/// Réponse future d'un agent.
pub type ReplyFuture<'a> =
    Pin<Box<dyn Future<Output = Result<AgentMessage, DispatchError>> + Send + 'a>>;

pub trait AgentHub: Send + Sync + 'static {
    /// L'agent a-t-il une session établie en ce moment ?
    fn is_online(&self, agent: &AgentId) -> bool;

    /// Envoie un ordre sans attendre de réponse (exécution de commande, annulation, ouverture de
    /// canal…). Les résultats arrivent ensuite par [`AgentHub::subscribe`].
    fn send(&self, agent: &AgentId, message: ServerMessage) -> Result<(), DispatchError>;

    /// Envoie un ordre qui porte un `request_id` et attend la réponse qui lui correspond
    /// ([`reply_request_id`]) ou une erreur corrélée à ce `request_id`, dans le délai donné.
    fn request(
        &self,
        agent: &AgentId,
        message: ServerMessage,
        timeout: Duration,
    ) -> ReplyFuture<'_>;

    /// Flux de tous les messages reçus des agents. Un abonné qui prend du retard perd des
    /// messages (`RecvError::Lagged`) : les résultats qui doivent survivre sont aussi enregistrés
    /// en base par la passerelle.
    fn subscribe(&self) -> broadcast::Receiver<AgentEvent>;

    /// Coupe la session en cours de l'agent, s'il en a une (machine désactivée ou supprimée) :
    /// la connexion est fermée et la machine passe hors ligne ; sa reconnexion est refusée par la
    /// poignée de main tant que la machine est désactivée ou inconnue. Rend `true` si une session
    /// a été priée de se fermer. Par défaut (passerelle qui ne tient pas de session) : rien.
    fn disconnect(&self, _agent: &AgentId) -> bool {
        false
    }
}

/// Identifiant de requête d'un ordre qui attend une réponse identifiée.
pub fn request_id(message: &ServerMessage) -> Option<RequestId> {
    match message {
        ServerMessage::InventoryRequest { request_id }
        | ServerMessage::EventLogQuery { request_id, .. }
        | ServerMessage::ListWindowsUpdates { request_id }
        | ServerMessage::FilesRequest { request_id, .. } => Some(*request_id),
        _ => None,
    }
}

/// Identifiant de requête auquel répond un message d'agent, erreurs comprises.
pub fn reply_request_id(message: &AgentMessage) -> Option<RequestId> {
    match message {
        AgentMessage::Inventory { request_id, .. } => *request_id,
        AgentMessage::EventLogPage { request_id, .. }
        | AgentMessage::WindowsUpdates { request_id, .. }
        | AgentMessage::FilesResponse { request_id, .. } => Some(*request_id),
        AgentMessage::Error {
            correlation: Correlation::Request(request_id),
            ..
        } => Some(*request_id),
        _ => None,
    }
}

/// Transforme une réponse d'agent en résultat : une erreur corrélée devient
/// [`DispatchError::Agent`].
pub fn into_reply(message: AgentMessage) -> Result<AgentMessage, DispatchError> {
    match message {
        AgentMessage::Error { error, .. } => Err(DispatchError::Agent(error)),
        other => Ok(other),
    }
}

#[cfg(test)]
mod tests {
    use rmm_protocol::eventlog::{EventLogFilter, EventLogName, EventLogPage, EventLogQuery};
    use rmm_protocol::ids::JobId;
    use rmm_protocol::messages::AgentErrorCode;

    use super::*;

    fn query(request_id: RequestId) -> ServerMessage {
        ServerMessage::EventLogQuery {
            request_id,
            query: EventLogQuery {
                log: EventLogName::System,
                filter: EventLogFilter::default(),
                page_size: 50,
                cursor: None,
            },
        }
    }

    #[test]
    fn les_ordres_a_reponse_portent_leur_identifiant() {
        let id = RequestId::new_random();
        assert_eq!(request_id(&query(id)), Some(id));
        assert_eq!(
            request_id(&ServerMessage::InventoryRequest { request_id: id }),
            Some(id)
        );
        assert_eq!(
            request_id(&ServerMessage::ListWindowsUpdates { request_id: id }),
            Some(id)
        );
        assert_eq!(request_id(&ServerMessage::Ping { seq: 1 }), None);
        assert_eq!(
            request_id(&ServerMessage::CancelCommand {
                job_id: JobId::new_random()
            }),
            None
        );
    }

    #[test]
    fn une_reponse_et_une_erreur_se_rattachent_a_leur_requete() {
        let id = RequestId::new_random();
        let page = AgentMessage::EventLogPage {
            request_id: id,
            page: EventLogPage {
                records: Vec::new(),
                next_cursor: None,
                page_size: 50,
            },
        };
        assert_eq!(reply_request_id(&page), Some(id));
        assert!(into_reply(page).is_ok());

        let error = AgentMessage::Error {
            correlation: Correlation::Request(id),
            error: AgentError {
                code: AgentErrorCode::AccessDenied,
                message: "refusé".into(),
            },
        };
        assert_eq!(reply_request_id(&error), Some(id));
        assert!(
            matches!(into_reply(error), Err(DispatchError::Agent(e)) if e.code == AgentErrorCode::AccessDenied)
        );

        let unrelated = AgentMessage::Error {
            correlation: Correlation::Job(JobId::new_random()),
            error: AgentError {
                code: AgentErrorCode::Internal,
                message: "x".into(),
            },
        };
        assert_eq!(reply_request_id(&unrelated), None);
        assert_eq!(reply_request_id(&AgentMessage::Pong { seq: 3 }), None);
    }
}
