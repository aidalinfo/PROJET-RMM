//! Registre des sessions d'agents établies : implémentation de [`AgentHub`].
//!
//! Le verrou du registre n'est tenu que le temps d'une insertion, d'un retrait ou d'une lecture
//! (quelques microsecondes), jamais pendant une écriture en base ni un envoi réseau : ce sont les
//! tâches des sessions qui écrivent et qui envoient (P1, P6).
//!
//! Une seule session par agent : une nouvelle connexion authentifiée remplace l'ancienne, qui est
//! fermée proprement. Chaque session porte un numéro de génération ; une session remplacée qui se
//! termine ne retire du registre, et ne marque hors ligne, que sa propre génération.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rmm_protocol::ids::{AgentId, RequestId};
use rmm_protocol::messages::{AgentMessage, ServerMessage};
use rmm_server_core::hub::{ReplyFuture, into_reply, reply_request_id, request_id};
use rmm_server_core::{AgentEvent, AgentHub, DispatchError, MachineId, OrgId, metrics};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio_util::sync::CancellationToken;

/// Capacité du flux diffusé aux abonnés ; un abonné en retard perd des messages (`Lagged`).
const EVENT_CAPACITY: usize = 4096;

/// Réponses attendues d'une session, par identifiant de requête. `None` quand la session est close :
/// une requête arrivée trop tard échoue tout de suite au lieu d'attendre son délai.
pub(crate) type PendingMap = Mutex<Option<HashMap<RequestId, oneshot::Sender<AgentMessage>>>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Un verrou empoisonné ne protège qu'une table : on continue avec son contenu.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone)]
struct SessionHandle {
    generation: u64,
    org: OrgId,
    machine: MachineId,
    outgoing: mpsc::Sender<ServerMessage>,
    pending: Arc<PendingMap>,
    replaced: CancellationToken,
    revoked: CancellationToken,
}

/// Requête en file : session, identifiant, attente de la réponse.
type Queued = (SessionHandle, RequestId, oneshot::Receiver<AgentMessage>);

/// Registre des agents connectés.
pub struct Hub {
    sessions: Mutex<HashMap<AgentId, SessionHandle>>,
    events: broadcast::Sender<AgentEvent>,
    next_generation: AtomicU64,
    queue: usize,
}

impl std::fmt::Debug for Hub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hub")
            .field("online", &self.online_count())
            .finish_non_exhaustive()
    }
}

/// Inscription d'une session dans le registre, tenue par la tâche de la session.
pub(crate) struct Registration {
    pub(crate) agent: AgentId,
    pub(crate) generation: u64,
    pub(crate) outgoing: mpsc::Receiver<ServerMessage>,
    pub(crate) pending: Arc<PendingMap>,
    /// Annulé quand une nouvelle session de l'agent remplace celle-ci.
    pub(crate) replaced: CancellationToken,
    /// Annulé quand la session est coupée parce que la machine a été désactivée ou supprimée
    /// ([`AgentHub::disconnect`]).
    pub(crate) revoked: CancellationToken,
}

impl Hub {
    /// `queue` : ordres en attente d'écriture par session.
    pub(crate) fn new(queue: usize) -> Self {
        let (events, _) = broadcast::channel(EVENT_CAPACITY);
        Self {
            sessions: Mutex::new(HashMap::new()),
            events,
            next_generation: AtomicU64::new(1),
            queue,
        }
    }

    /// Nombre d'agents connectés en ce moment.
    pub fn online_count(&self) -> usize {
        lock(&self.sessions).len()
    }

    /// Inscrit une session ; la précédente de cet agent, s'il y en a une, est priée de se fermer.
    pub(crate) fn register(&self, agent: AgentId, org: OrgId, machine: MachineId) -> Registration {
        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
        let (outgoing, receiver) = mpsc::channel(self.queue);
        let pending = Arc::new(Mutex::new(Some(HashMap::new())));
        let replaced = CancellationToken::new();
        let revoked = CancellationToken::new();
        let handle = SessionHandle {
            generation,
            org,
            machine,
            outgoing,
            pending: Arc::clone(&pending),
            replaced: replaced.clone(),
            revoked: revoked.clone(),
        };
        let previous = lock(&self.sessions).insert(agent, handle);
        if let Some(previous) = previous {
            tracing::info!(%agent, "nouvelle connexion de l'agent : l'ancienne session est remplacée");
            previous.replaced.cancel();
        }
        Registration {
            agent,
            generation,
            outgoing: receiver,
            pending,
            replaced,
            revoked,
        }
    }

    /// Retire la session `generation` de l'agent si c'est encore elle qui est inscrite. Rend `true`
    /// dans ce cas : l'agent n'a plus de session.
    pub(crate) fn unregister(&self, agent: &AgentId, generation: u64) -> bool {
        let mut sessions = lock(&self.sessions);
        match sessions.get(agent) {
            Some(handle) if handle.generation == generation => {
                sessions.remove(agent);
                true
            }
            _ => false,
        }
    }

    /// Diffuse un message reçu d'un agent à tous les abonnés.
    pub(crate) fn publish(&self, event: AgentEvent) {
        // Aucun abonné : rien à faire, le message est déjà en base s'il doit survivre.
        if self.events.send(event).is_err() {
            tracing::trace!("aucun abonné aux messages des agents");
        }
    }

    /// Organisation et machine de l'agent connecté.
    pub fn session_of(&self, agent: &AgentId) -> Option<(OrgId, MachineId)> {
        lock(&self.sessions)
            .get(agent)
            .map(|handle| (handle.org.clone(), handle.machine))
    }

    fn handle(&self, agent: &AgentId) -> Option<SessionHandle> {
        lock(&self.sessions).get(agent).cloned()
    }

    /// Met une requête en file et inscrit l'attente de sa réponse.
    fn enqueue_request(
        &self,
        agent: &AgentId,
        message: ServerMessage,
    ) -> Result<Queued, DispatchError> {
        let id = request_id(&message).ok_or(DispatchError::NotARequest)?;
        let handle = self.handle(agent).ok_or(DispatchError::Offline)?;
        let (sender, receiver) = oneshot::channel();
        match lock(&handle.pending).as_mut() {
            Some(map) => {
                map.insert(id, sender);
            }
            None => return Err(DispatchError::Disconnected),
        }
        if let Err(error) = handle.outgoing.try_send(message) {
            if let Some(map) = lock(&handle.pending).as_mut() {
                map.remove(&id);
            }
            return Err(queue_error(error));
        }
        Ok((handle, id, receiver))
    }
}

/// `rmm_agent_orders_total` : résultat de la remise en file d'un ordre.
fn count_order(mode: &str, error: Option<&DispatchError>) {
    let label = match error {
        None => "sent",
        Some(DispatchError::Offline) => "offline",
        // File pleine (`queue_error`) : l'agent ne lit plus assez vite ses ordres.
        Some(DispatchError::Timeout) => "queue_full",
        Some(DispatchError::Disconnected) => "disconnected",
        Some(DispatchError::NotARequest) => "invalid",
        Some(DispatchError::Agent(_)) => "agent_error",
    };
    metrics::AGENT_ORDERS.inc(&[mode, label]);
}

/// Remet une réponse à la requête qui l'attend. Rend `true` si quelqu'un l'attendait.
pub(crate) fn deliver_reply(pending: &PendingMap, message: &AgentMessage) -> bool {
    let Some(id) = reply_request_id(message) else {
        return false;
    };
    let waiter = lock(pending).as_mut().and_then(|map| map.remove(&id));
    match waiter {
        // Le demandeur a pu abandonner (délai dépassé) entre-temps : rien à faire.
        Some(waiter) => waiter.send(message.clone()).is_ok(),
        None => false,
    }
}

/// Une requête de la session attend-elle ce message ? (Sans le retirer de la table.)
pub(crate) fn is_awaited(pending: &PendingMap, message: &AgentMessage) -> bool {
    reply_request_id(message).is_some_and(|id| {
        lock(pending)
            .as_ref()
            .is_some_and(|map| map.contains_key(&id))
    })
}

/// Ferme la table des réponses attendues : les demandeurs reçoivent `Disconnected`.
pub(crate) fn close_pending(pending: &PendingMap) {
    lock(pending).take();
}

fn queue_error(error: mpsc::error::TrySendError<ServerMessage>) -> DispatchError {
    match error {
        // File pleine : l'agent ne lit plus assez vite ses ordres.
        mpsc::error::TrySendError::Full(_) => DispatchError::Timeout,
        mpsc::error::TrySendError::Closed(_) => DispatchError::Disconnected,
    }
}

impl AgentHub for Hub {
    fn is_online(&self, agent: &AgentId) -> bool {
        lock(&self.sessions).contains_key(agent)
    }

    fn send(&self, agent: &AgentId, message: ServerMessage) -> Result<(), DispatchError> {
        let result = self
            .handle(agent)
            .ok_or(DispatchError::Offline)
            .and_then(|handle| handle.outgoing.try_send(message).map_err(queue_error));
        count_order("send", result.as_ref().err());
        result
    }

    fn request(
        &self,
        agent: &AgentId,
        message: ServerMessage,
        timeout: Duration,
    ) -> ReplyFuture<'_> {
        let agent = *agent;
        Box::pin(async move {
            let queued = self.enqueue_request(&agent, message);
            count_order("request", queued.as_ref().err());
            let (handle, id, receiver) = queued?;
            let started = std::time::Instant::now();
            let (result, label) = match tokio::time::timeout(timeout, receiver).await {
                Ok(Ok(reply)) => {
                    let reply = into_reply(reply);
                    let label = if reply.is_ok() {
                        "reply"
                    } else {
                        "agent_error"
                    };
                    (reply, label)
                }
                Ok(Err(_)) => (Err(DispatchError::Disconnected), "disconnected"),
                Err(_) => {
                    if let Some(map) = lock(&handle.pending).as_mut() {
                        map.remove(&id);
                    }
                    (Err(DispatchError::Timeout), "timeout")
                }
            };
            metrics::AGENT_REQUEST_DURATION.observe(&[label], started.elapsed().as_secs_f64());
            result
        })
    }

    fn subscribe(&self) -> broadcast::Receiver<AgentEvent> {
        self.events.subscribe()
    }

    fn disconnect(&self, agent: &AgentId) -> bool {
        // La session reste inscrite jusqu'à sa fin : c'est elle qui se retire du registre et
        // marque la machine hors ligne.
        match self.handle(agent) {
            Some(handle) => {
                tracing::info!(%agent, "session de l'agent coupée : machine désactivée ou retirée");
                handle.revoked.cancel();
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use rmm_protocol::messages::{AgentError, AgentErrorCode, Correlation};

    use super::*;

    fn agent(n: u8) -> AgentId {
        AgentId::from_public_key(&[n; 32])
    }

    fn org() -> OrgId {
        OrgId::new("org_test").expect("org")
    }

    fn machine() -> MachineId {
        "6f0e2c4a-0d8b-4a63-9c2e-1d3f5b7a9c11"
            .parse()
            .expect("identifiant")
    }

    #[tokio::test]
    async fn un_agent_hors_ligne_ne_recoit_rien() {
        let hub = Hub::new(8);
        assert!(!hub.is_online(&agent(1)));
        assert_eq!(
            hub.send(&agent(1), ServerMessage::Ping { seq: 1 }),
            Err(DispatchError::Offline)
        );
        let request = ServerMessage::InventoryRequest {
            request_id: RequestId::new_random(),
        };
        assert_eq!(
            hub.request(&agent(1), request, Duration::from_secs(1))
                .await,
            Err(DispatchError::Offline)
        );
    }

    #[tokio::test]
    async fn une_nouvelle_session_remplace_l_ancienne() {
        let hub = Hub::new(8);
        let first = hub.register(agent(1), org(), machine());
        let second = hub.register(agent(1), org(), machine());
        assert!(first.replaced.is_cancelled());
        assert!(!second.replaced.is_cancelled());
        assert!(!hub.unregister(&agent(1), first.generation));
        assert!(hub.is_online(&agent(1)));
        assert!(hub.unregister(&agent(1), second.generation));
        assert!(!hub.is_online(&agent(1)));
    }

    #[tokio::test]
    async fn une_requete_recoit_sa_reponse_ou_l_erreur_correlee() {
        let hub = Arc::new(Hub::new(8));
        let mut session = hub.register(agent(1), org(), machine());
        let id = RequestId::new_random();
        let waiting = {
            let hub = Arc::clone(&hub);
            tokio::spawn(async move {
                hub.request(
                    &agent(1),
                    ServerMessage::InventoryRequest { request_id: id },
                    Duration::from_secs(5),
                )
                .await
            })
        };
        let sent = session.outgoing.recv().await.expect("ordre");
        assert_eq!(sent, ServerMessage::InventoryRequest { request_id: id });
        let error = AgentMessage::Error {
            correlation: Correlation::Request(id),
            error: AgentError {
                code: AgentErrorCode::Unsupported,
                message: "non".into(),
            },
        };
        assert!(deliver_reply(&session.pending, &error));
        let result = waiting.await.expect("tâche");
        assert!(
            matches!(result, Err(DispatchError::Agent(e)) if e.code == AgentErrorCode::Unsupported)
        );
    }

    #[tokio::test]
    async fn la_fin_de_session_libere_les_requetes_en_attente() {
        let hub = Arc::new(Hub::new(8));
        let session = hub.register(agent(1), org(), machine());
        let waiting = {
            let hub = Arc::clone(&hub);
            tokio::spawn(async move {
                hub.request(
                    &agent(1),
                    ServerMessage::InventoryRequest {
                        request_id: RequestId::new_random(),
                    },
                    Duration::from_secs(30),
                )
                .await
            })
        };
        // Laisse la requête s'inscrire avant la fermeture.
        tokio::time::sleep(Duration::from_millis(50)).await;
        close_pending(&session.pending);
        assert_eq!(
            waiting.await.expect("tâche"),
            Err(DispatchError::Disconnected)
        );
        assert_eq!(
            hub.request(
                &agent(1),
                ServerMessage::InventoryRequest {
                    request_id: RequestId::new_random()
                },
                Duration::from_secs(1)
            )
            .await,
            Err(DispatchError::Disconnected)
        );
    }

    #[tokio::test]
    async fn un_ordre_sans_identifiant_de_requete_est_refuse_et_le_delai_s_applique() {
        let hub = Hub::new(8);
        let _session = hub.register(agent(1), org(), machine());
        assert_eq!(
            hub.request(
                &agent(1),
                ServerMessage::Ping { seq: 1 },
                Duration::from_secs(1)
            )
            .await,
            Err(DispatchError::NotARequest)
        );
        let request = ServerMessage::InventoryRequest {
            request_id: RequestId::new_random(),
        };
        assert_eq!(
            hub.request(&agent(1), request, Duration::from_millis(20))
                .await,
            Err(DispatchError::Timeout)
        );
    }

    #[tokio::test]
    async fn couper_une_session_la_revoque_sans_toucher_aux_autres() {
        let hub = Hub::new(8);
        assert!(!hub.disconnect(&agent(1)), "aucune session à couper");
        let first = hub.register(agent(1), org(), machine());
        let other = hub.register(agent(2), org(), machine());
        assert!(hub.disconnect(&agent(1)));
        assert!(first.revoked.is_cancelled());
        assert!(!first.replaced.is_cancelled());
        assert!(!other.revoked.is_cancelled());
        // La session coupée se retire elle-même du registre à sa fin.
        assert!(hub.unregister(&agent(1), first.generation));
        assert!(!hub.is_online(&agent(1)));
        assert!(hub.is_online(&agent(2)));
    }

    #[tokio::test]
    async fn une_file_pleine_fait_echouer_l_envoi() {
        let hub = Hub::new(1);
        let _session = hub.register(agent(1), org(), machine());
        assert_eq!(hub.send(&agent(1), ServerMessage::Ping { seq: 1 }), Ok(()));
        assert_eq!(
            hub.send(&agent(1), ServerMessage::Ping { seq: 2 }),
            Err(DispatchError::Timeout)
        );
    }
}
