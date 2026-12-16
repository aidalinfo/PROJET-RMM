//! Diffusion du flux de l'agent aux spectateurs d'une session (terminal, bureau), bornée en
//! trames **et en octets** (#112).
//!
//! Chaque spectateur a sa propre file. La jambe agent y dépose chaque trame (un [`Bytes`] partagé :
//! l'agent n'a envoyé qu'une fois, la trame n'est pas copiée) et, quand une file dépasserait ses
//! bornes, **la vide elle-même** : la mémoire est rendue tout de suite, sans attendre le spectateur
//! en retard, même s'il est bloqué dans une écriture vers un navigateur qui ne lit plus. Le
//! spectateur l'apprend à sa prochaine lecture ([`Received::Lagged`]) : le bureau repart de la
//! prochaine image clé, le terminal est coupé.
//!
//! Une session retient ainsi au plus `max_bytes` de trames en attente (les files partagent les mêmes
//! trames), plus la trame que chaque spectateur est en train d'écrire.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use tokio::sync::Notify;

use crate::lock;

/// Files des spectateurs d'une session.
pub(crate) struct Fanout {
    queues: Mutex<Vec<Arc<ViewerQueue>>>,
    max_frames: usize,
    max_bytes: usize,
}

/// File d'un spectateur.
struct ViewerQueue {
    state: Mutex<QueueState>,
    ready: Notify,
}

#[derive(Default)]
struct QueueState {
    frames: VecDeque<Bytes>,
    bytes: usize,
    /// Des trames ont été jetées depuis la dernière lecture.
    lagged: bool,
}

/// Ce que lit un spectateur.
pub(crate) enum Received {
    Frame(Bytes),
    /// Spectateur en retard : sa file a été vidée, des trames lui ont échappé.
    Lagged,
}

impl Fanout {
    pub(crate) fn new(max_frames: usize, max_bytes: usize) -> Self {
        Self {
            queues: Mutex::new(Vec::new()),
            max_frames: max_frames.max(1),
            max_bytes,
        }
    }

    /// Dépose une trame de l'agent dans la file de chaque spectateur ; `false` s'il n'y en a aucun
    /// (la trame est perdue, comme un écran que personne ne regarde).
    pub(crate) fn send(&self, frame: &Bytes) -> bool {
        let queues = lock(&self.queues);
        for queue in queues.iter() {
            queue.push(frame.clone(), self.max_frames, self.max_bytes);
        }
        !queues.is_empty()
    }

    /// Inscrit un spectateur : il reçoit les trames déposées à partir de maintenant.
    pub(crate) fn subscribe(self: &Arc<Self>) -> Subscription {
        let queue = Arc::new(ViewerQueue {
            state: Mutex::new(QueueState::default()),
            ready: Notify::new(),
        });
        lock(&self.queues).push(Arc::clone(&queue));
        Subscription {
            fanout: Arc::clone(self),
            queue,
        }
    }

    /// Octets en attente dans la file la plus chargée (les files partagent les mêmes trames).
    #[cfg(test)]
    pub(crate) fn queued_bytes(&self) -> usize {
        lock(&self.queues)
            .iter()
            .map(|queue| lock(&queue.state).bytes)
            .max()
            .unwrap_or(0)
    }
}

impl ViewerQueue {
    fn push(&self, frame: Bytes, max_frames: usize, max_bytes: usize) {
        {
            let mut state = lock(&self.state);
            if state.frames.len() >= max_frames
                || state.bytes.saturating_add(frame.len()) > max_bytes
            {
                // Spectateur trop en retard : son arriéré est rendu tout de suite.
                state.frames.clear();
                state.bytes = 0;
                state.lagged = true;
            }
            state.bytes = state.bytes.saturating_add(frame.len());
            state.frames.push_back(frame);
        }
        self.ready.notify_one();
    }

    fn take(&self) -> Option<Received> {
        let mut state = lock(&self.state);
        if state.lagged {
            state.lagged = false;
            return Some(Received::Lagged);
        }
        let frame = state.frames.pop_front()?;
        state.bytes = state.bytes.saturating_sub(frame.len());
        Some(Received::Frame(frame))
    }
}

/// Inscription d'un spectateur ; le désinscrit (et rend sa file) quand elle est lâchée.
pub(crate) struct Subscription {
    fanout: Arc<Fanout>,
    queue: Arc<ViewerQueue>,
}

impl Subscription {
    /// Prochaine trame, ou le signal d'un retard. Annulable sans perte : rien n'est retiré de la
    /// file avant d'être rendu.
    pub(crate) async fn recv(&self) -> Received {
        loop {
            if let Some(received) = self.queue.take() {
                return received;
            }
            self.queue.ready.notified().await;
        }
    }

    /// Prochaine trame déjà en file, sans attendre ; `None` aussi après un retard.
    pub(crate) fn try_recv(&self) -> Option<Bytes> {
        match self.queue.take()? {
            Received::Frame(frame) => Some(frame),
            Received::Lagged => None,
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        lock(&self.fanout.queues).retain(|queue| !Arc::ptr_eq(queue, &self.queue));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(len: usize) -> Bytes {
        Bytes::from(vec![0u8; len])
    }

    #[tokio::test]
    async fn une_file_qui_deborde_en_octets_est_videe_par_le_producteur() {
        let fanout = Arc::new(Fanout::new(1024, 10));
        let slow = fanout.subscribe();
        let fast = fanout.subscribe();
        for _ in 0..4 {
            assert!(fanout.send(&frame(3)));
            assert!(matches!(fast.recv().await, Received::Frame(_)));
        }
        // Le spectateur lent n'a rien lu : 4 × 3 octets dépasseraient 10, sa file a été vidée.
        assert!(fanout.queued_bytes() <= 10);
        assert!(matches!(slow.recv().await, Received::Lagged));
        assert!(matches!(slow.recv().await, Received::Frame(_)));
        assert!(slow.try_recv().is_none());
    }

    #[tokio::test]
    async fn une_file_qui_deborde_en_trames_est_videe_par_le_producteur() {
        let fanout = Arc::new(Fanout::new(2, 1 << 20));
        let slow = fanout.subscribe();
        for _ in 0..5 {
            fanout.send(&frame(1));
        }
        assert!(matches!(slow.recv().await, Received::Lagged));
        assert!(matches!(slow.recv().await, Received::Frame(_)));
    }

    #[tokio::test]
    async fn un_spectateur_parti_n_est_plus_servi() {
        let fanout = Arc::new(Fanout::new(8, 1 << 20));
        assert!(!fanout.send(&frame(1)), "aucun spectateur");
        let viewer = fanout.subscribe();
        assert!(fanout.send(&frame(1)));
        drop(viewer);
        assert!(
            !fanout.send(&frame(1)),
            "file rendue au départ du spectateur"
        );
        assert_eq!(fanout.queued_bytes(), 0);
    }
}
