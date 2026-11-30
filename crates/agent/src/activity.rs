//! Sessions de techniciens ouvertes sur le poste (terminal, bureau, transfert de fichiers), tenues
//! pour l'utilisateur du poste : l'icône de la barre des menus macOS les affiche et lui permet d'y
//! mettre fin (ADR 0021).
//!
//! Le répartiteur inscrit chaque canal du relais à son ouverture et le retire à sa fin (garde
//! [`ActivityGuard`]) ; chaque changement publie la liste à jour ([`Activity::subscribe`]). Une fin
//! demandée par l'utilisateur ([`Activity::close_by_user`]) marque l'origine du canal **puis**
//! annule son jeton : le motif remis au relais, donc audité, le dit (« fermée par l'utilisateur du
//! poste »).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use rmm_protocol::ids::SessionId;
use rmm_protocol::relay::ChannelKind;
use time::OffsetDateTime;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::platform::CloseOrigin;

/// Session ouverte par un technicien, telle que montrée à l'utilisateur du poste.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveSession {
    pub session_id: SessionId,
    pub kind: ChannelKind,
    /// Technicien (vide : ordre d'un serveur antérieur au champ).
    pub operator: String,
    pub started_at: OffsetDateTime,
}

struct Entry {
    session: ActiveSession,
    cancel: CancellationToken,
    origin: CloseOrigin,
}

struct Inner {
    entries: Mutex<HashMap<SessionId, Entry>>,
    published: watch::Sender<Vec<ActiveSession>>,
}

/// Registre des sessions ouvertes, partagé entre le répartiteur et ce qui les montre.
#[derive(Clone)]
pub struct Activity {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Activity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Activity")
            .field("sessions", &self.sessions().len())
            .finish()
    }
}

impl Default for Activity {
    fn default() -> Self {
        Self::new()
    }
}

impl Activity {
    pub fn new() -> Self {
        let (published, _) = watch::channel(Vec::new());
        Self {
            inner: Arc::new(Inner {
                entries: Mutex::default(),
                published,
            }),
        }
    }

    /// Liste des sessions ouvertes, notifiée à chaque ouverture et à chaque fin.
    pub fn subscribe(&self) -> watch::Receiver<Vec<ActiveSession>> {
        self.inner.published.subscribe()
    }

    /// Sessions ouvertes, de la plus ancienne à la plus récente.
    pub fn sessions(&self) -> Vec<ActiveSession> {
        self.inner.published.borrow().clone()
    }

    /// Inscrit une session ; elle est retirée quand la garde rendue est lâchée.
    pub(crate) fn begin(
        &self,
        session: ActiveSession,
        cancel: CancellationToken,
        origin: CloseOrigin,
    ) -> ActivityGuard {
        let session_id = session.session_id;
        let mut entries = self.entries();
        entries.insert(
            session_id,
            Entry {
                session,
                cancel,
                origin,
            },
        );
        self.publish(&entries);
        ActivityGuard {
            activity: self.clone(),
            session_id,
        }
    }

    /// Met fin à `session_id` à la demande de l'utilisateur du poste. `false` : session inconnue
    /// ou déjà finie.
    pub fn close_by_user(&self, session_id: SessionId) -> bool {
        let entries = self.entries();
        let Some(entry) = entries.get(&session_id) else {
            return false;
        };
        // L'origine d'abord : le canal lit le motif dès que son jeton est annulé.
        entry.origin.set_by_user();
        entry.cancel.cancel();
        true
    }

    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<SessionId, Entry>> {
        self.inner
            .entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn publish(&self, entries: &HashMap<SessionId, Entry>) {
        let mut sessions: Vec<ActiveSession> = entries
            .values()
            .map(|entry| entry.session.clone())
            .collect();
        sessions.sort_by_key(|session| (session.started_at, session.session_id));
        self.inner.published.send_replace(sessions);
    }
}

/// Retire sa session du registre quand elle est lâchée (fin du canal, quelle qu'elle soit).
pub(crate) struct ActivityGuard {
    activity: Activity,
    session_id: SessionId,
}

impl Drop for ActivityGuard {
    fn drop(&mut self) {
        let mut entries = self.activity.entries();
        if entries.remove(&self.session_id).is_some() {
            self.activity.publish(&entries);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(kind: ChannelKind, operator: &str, at: i64) -> ActiveSession {
        ActiveSession {
            session_id: SessionId::new_random(),
            kind,
            operator: operator.into(),
            started_at: OffsetDateTime::from_unix_timestamp(at).expect("date"),
        }
    }

    #[test]
    fn les_sessions_sont_publiees_a_l_ouverture_et_retirees_a_la_fin() {
        let activity = Activity::new();
        let mut updates = activity.subscribe();
        let terminal = session(ChannelKind::Terminal, "alice@exemple.fr", 200);
        let desktop = session(ChannelKind::Desktop, "bob@exemple.fr", 100);

        let first = activity.begin(
            terminal.clone(),
            CancellationToken::new(),
            CloseOrigin::default(),
        );
        assert!(updates.has_changed().expect("registre vivant"));
        let second = activity.begin(
            desktop.clone(),
            CancellationToken::new(),
            CloseOrigin::default(),
        );
        // Triées par heure d'ouverture.
        assert_eq!(
            *updates.borrow_and_update(),
            vec![desktop.clone(), terminal.clone()]
        );

        drop(first);
        assert_eq!(*updates.borrow_and_update(), vec![desktop]);
        drop(second);
        assert!(activity.sessions().is_empty());
    }

    #[test]
    fn l_utilisateur_met_fin_a_une_session_et_le_motif_le_dit() {
        let activity = Activity::new();
        let cancel = CancellationToken::new();
        let origin = CloseOrigin::default();
        let terminal = session(ChannelKind::Terminal, "alice@exemple.fr", 1);
        let id = terminal.session_id;
        let _guard = activity.begin(terminal, cancel.clone(), origin.clone());

        assert_eq!(origin.reason(), "fermée par le serveur");
        assert!(activity.close_by_user(id));
        assert!(cancel.is_cancelled());
        assert!(origin.by_user());
        assert_eq!(origin.reason(), "fermée par l'utilisateur du poste");

        // Session inconnue (déjà finie, ou identifiant forgé) : rien.
        assert!(!activity.close_by_user(SessionId::new_random()));
    }
}
