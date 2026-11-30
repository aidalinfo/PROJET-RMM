//! Enregistrement du contenu des sessions terminal (ADR 0024).
//!
//! Le relais voit en clair les trames d'un terminal : la sortie de l'agent (ce qui s'affiche), les
//! entrées des spectateurs (ce qui est tapé) et leurs redimensionnements. Pour chaque session
//! `Terminal` d'une organisation où le réglage est actif (activé par défaut), il les enregistre,
//! **sans jamais ralentir la session** :
//!
//! - chemin chaud ([`Recorder::capture`]) : un `try_send` dans une file bornée (en trames et en
//!   octets), jamais d'attente ; file pleine, la trame n'est pas enregistrée, l'enregistrement est
//!   marqué tronqué et l'événement `terminal.recording.degraded` est journalisé une fois ;
//! - une tâche d'écriture par session ([`Recorder::spawn`]) décode les trames, les encode en
//!   événements (format ci-dessous), et écrit un lot toutes les 2 s ou dès 64 Kio
//!   ([`RecordingLimits`]). Base en échec : le lot est perdu, l'enregistrement marqué tronqué, la
//!   session continue ;
//! - plafond de sortie par session (20 Mio par défaut) : au-delà, la sortie n'est plus enregistrée
//!   (marquée tronquée), les entrées continuent de l'être.
//!
//! # Format d'un lot
//!
//! Des lignes JSON (une par événement, terminées par `\n`), dans le style d'asciicast v2 :
//! `[t, code, données…]`, où `t` est le temps **en millisecondes depuis l'ouverture** de la session
//! (entier) et les octets du terminal sont en base64 (la sortie d'un terminal n'est pas de l'UTF-8
//! garanti ; xterm.js les rejoue tels quels) :
//!
//! | code | ligne | sens |
//! |------|-------|------|
//! | `o`  | `[t, "o", "<base64>"]` | sortie de l'agent (ce qui s'affiche) |
//! | `i`  | `[t, "i", "<base64>", "<utilisateur>"]` | entrée tapée par un spectateur |
//! | `r`  | `[t, "r", "<colonnes>x<lignes>"]` | redimensionnement demandé par un spectateur |
//! | `x`  | `[t, "x", <code de sortie ou null>]` | fin du processus du terminal |
//! | `m`  | `[t, "m", "<motif>"]` | repère : `output_limit` (plafond atteint), `dropped` (contenu perdu) |
//!
//! La lecture (`GET /terminal-recordings/{id}/events`) concatène les lots dans l'ordre, derrière
//! une ligne d'en-tête.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bytes::Bytes;
use rmm_protocol::ids::SessionId;
use rmm_protocol::relay::{RelayFrame, TerminalControl, TerminalParams};
use rmm_server_core::repo::terminal_recordings::{NewTerminalRecording, RecordingProgress};
use rmm_server_core::{AuditEvent, Database, MachineId, OrgScope, Outcome};
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::config::RecordingLimits;
use crate::{AuditSink, lock};

type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = rmm_server_core::Result<T>> + Send + 'a>>;

/// Stockage des enregistrements. [`Database`] l'implémente ; les tests du relais utilisent un
/// stockage en mémoire.
pub trait RecordingStore: Send + Sync + 'static {
    /// Le réglage de l'organisation de la portée est-il actif ?
    fn recording_enabled<'a>(&'a self, scope: &'a OrgScope) -> StoreFuture<'a, bool>;

    /// Ouvre l'enregistrement, au nom de l'acteur de la portée.
    fn create_recording<'a>(
        &'a self,
        scope: &'a OrgScope,
        recording: &'a NewTerminalRecording,
    ) -> StoreFuture<'a, ()>;

    /// Ajoute un lot et met les compteurs à jour.
    fn append_chunk<'a>(
        &'a self,
        scope: &'a OrgScope,
        id: SessionId,
        seq: u32,
        data: &'a [u8],
        progress: RecordingProgress,
    ) -> StoreFuture<'a, ()>;

    /// Clôt l'enregistrement.
    fn close_recording<'a>(
        &'a self,
        scope: &'a OrgScope,
        id: SessionId,
        progress: RecordingProgress,
    ) -> StoreFuture<'a, ()>;
}

impl RecordingStore for Database {
    fn recording_enabled<'a>(&'a self, scope: &'a OrgScope) -> StoreFuture<'a, bool> {
        Box::pin(self.terminal_recording_enabled(scope))
    }

    fn create_recording<'a>(
        &'a self,
        scope: &'a OrgScope,
        recording: &'a NewTerminalRecording,
    ) -> StoreFuture<'a, ()> {
        Box::pin(self.create_terminal_recording(scope, recording))
    }

    fn append_chunk<'a>(
        &'a self,
        scope: &'a OrgScope,
        id: SessionId,
        seq: u32,
        data: &'a [u8],
        progress: RecordingProgress,
    ) -> StoreFuture<'a, ()> {
        Box::pin(self.append_terminal_recording_chunk(scope, id.0, seq, data, progress))
    }

    fn close_recording<'a>(
        &'a self,
        scope: &'a OrgScope,
        id: SessionId,
        progress: RecordingProgress,
    ) -> StoreFuture<'a, ()> {
        Box::pin(self.close_terminal_recording(scope, id.0, progress))
    }
}

/// Jambe d'où vient une trame enregistrée.
#[derive(Debug, Clone)]
pub(crate) enum Source {
    Agent,
    /// Spectateur, par l'identifiant de l'utilisateur.
    Viewer(Arc<str>),
}

/// Trame capturée, en attente d'écriture.
struct Captured {
    at_ms: u64,
    source: Source,
    frame: Bytes,
}

/// Enregistreur d'une session terminal : la file vers la tâche d'écriture et son état.
pub(crate) struct Recorder {
    tx: mpsc::Sender<Captured>,
    rx: Mutex<Option<mpsc::Receiver<Captured>>>,
    queued_bytes: Arc<AtomicUsize>,
    max_queued_bytes: usize,
    /// Du contenu a été perdu (file pleine) : lu par la tâche d'écriture.
    dropped: Arc<AtomicBool>,
    started: Instant,
    /// Demande à la tâche d'écriture de finir (dernier lot, clôture).
    stop: CancellationToken,
    /// Fin de la tâche d'écriture ; présent une fois la tâche lancée.
    done: Mutex<Option<oneshot::Receiver<()>>>,
    /// `terminal.recording.degraded` déjà journalisé (une fois par session).
    degraded: Arc<AtomicBool>,
    /// De quoi journaliser la dégradation ; présent une fois la tâche lancée.
    alarm: Mutex<Option<Alarm>>,
}

/// Journalisation de `terminal.recording.degraded`.
#[derive(Clone)]
struct Alarm {
    audit: Arc<dyn AuditSink>,
    scope: OrgScope,
    session_id: SessionId,
    machine: MachineId,
}

impl Alarm {
    async fn raise(&self, reason: &'static str) {
        let event = AuditEvent::new("terminal.recording.degraded")
            .target("machine", self.machine)
            .outcome(Outcome::Failure)
            .details(json!({
                "session_id": self.session_id,
                "recording_id": self.session_id,
                "machine_id": self.machine,
                "reason": reason,
            }));
        if let Err(error) = self.audit.record(&self.scope, event).await {
            tracing::error!(?error, "dégradation de l'enregistrement non journalisée");
        }
    }
}

/// Ce que la tâche d'écriture sait de la session.
pub(crate) struct RecordingContext {
    pub session_id: SessionId,
    pub machine: MachineId,
    /// Portée de celui qui a ouvert la session : l'enregistrement est à son nom.
    pub opener: OrgScope,
    pub opened_at: OffsetDateTime,
    pub params: TerminalParams,
    pub limits: RecordingLimits,
    pub store: Arc<dyn RecordingStore>,
    pub audit: Arc<dyn AuditSink>,
}

impl Recorder {
    pub(crate) fn new(limits: &RecordingLimits, started: Instant) -> Self {
        let (tx, rx) = mpsc::channel(limits.queue_frames);
        Self {
            tx,
            rx: Mutex::new(Some(rx)),
            queued_bytes: Arc::new(AtomicUsize::new(0)),
            max_queued_bytes: limits.queue_bytes,
            dropped: Arc::new(AtomicBool::new(false)),
            started,
            stop: CancellationToken::new(),
            done: Mutex::new(None),
            degraded: Arc::new(AtomicBool::new(false)),
            alarm: Mutex::new(None),
        }
    }

    /// Chemin chaud : met la trame en file sans jamais attendre. File pleine (en trames ou en
    /// octets) : la trame n'est pas enregistrée, l'enregistrement sera marqué tronqué.
    pub(crate) fn capture(&self, source: Source, frame: &Bytes) {
        if self.stop.is_cancelled() {
            return;
        }
        let len = frame.len();
        let queued = self.queued_bytes.fetch_add(len, Ordering::AcqRel) + len;
        if queued > self.max_queued_bytes {
            self.queued_bytes.fetch_sub(len, Ordering::AcqRel);
            self.lost();
            return;
        }
        let at_ms = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let captured = Captured {
            at_ms,
            source,
            frame: frame.clone(),
        };
        if let Err(error) = self.tx.try_send(captured) {
            let len = error.into_inner().frame.len();
            self.queued_bytes.fetch_sub(len, Ordering::AcqRel);
            self.lost();
        }
    }

    /// Une trame n'a pas pu être mise en file : l'enregistrement sera tronqué, et la dégradation
    /// est journalisée tout de suite, depuis une tâche à part (la tâche d'écriture peut être
    /// bloquée par la base, et la jambe n'attend pas).
    fn lost(&self) {
        self.dropped.store(true, Ordering::Release);
        if self.degraded.swap(true, Ordering::AcqRel) {
            return;
        }
        match lock(&self.alarm).clone() {
            Some(alarm) => {
                tokio::spawn(async move { alarm.raise("queue_full").await });
            }
            // Tâche d'écriture pas encore lancée : elle journalisera la perte à son premier lot.
            None => self.degraded.store(false, Ordering::Release),
        }
    }

    /// Lance la tâche d'écriture (une seule fois) : elle ouvre l'enregistrement, puis écrit les lots
    /// jusqu'à [`Recorder::finish`].
    pub(crate) fn spawn(&self, context: RecordingContext) {
        let Some(rx) = lock(&self.rx).take() else {
            return;
        };
        let (done_tx, done_rx) = oneshot::channel();
        *lock(&self.done) = Some(done_rx);
        let alarm = Alarm {
            audit: Arc::clone(&context.audit),
            scope: OrgScope::system_for(context.opener.org_id().clone(), "relay"),
            session_id: context.session_id,
            machine: context.machine,
        };
        *lock(&self.alarm) = Some(alarm.clone());
        let writer = Writer {
            alarm,
            degraded: Arc::clone(&self.degraded),
            rx,
            queued_bytes: Arc::clone(&self.queued_bytes),
            dropped: Arc::clone(&self.dropped),
            stop: self.stop.clone(),
            started: self.started,
            context,
            buffer: Vec::new(),
            seq: 0,
            progress: RecordingProgress::default(),
            output_capped: false,
            dropped_marked: false,
            created: false,
        };
        tokio::spawn(async move {
            writer.run().await;
            if done_tx.send(()).is_err() {
                tracing::debug!("fin de l'enregistrement attendue par personne");
            }
        });
    }

    /// L'enregistrement a-t-il commencé (tâche d'écriture lancée) ?
    pub(crate) fn is_running(&self) -> bool {
        lock(&self.done).is_some()
    }

    /// Fin de session : la tâche écrit son dernier lot et clôt l'enregistrement ; attendue au plus
    /// `timeout` (la fin de session n'attend pas une base en panne).
    pub(crate) async fn finish(&self, timeout: std::time::Duration) {
        self.stop.cancel();
        let done = lock(&self.done).take();
        if let Some(done) = done
            && tokio::time::timeout(timeout, done).await.is_err()
        {
            tracing::warn!("enregistrement du terminal non clos dans le délai");
        }
    }
}

/// Tâche d'écriture d'un enregistrement.
struct Writer {
    alarm: Alarm,
    /// Partagé avec le chemin chaud : `terminal.recording.degraded` déjà journalisé.
    degraded: Arc<AtomicBool>,
    rx: mpsc::Receiver<Captured>,
    queued_bytes: Arc<AtomicUsize>,
    dropped: Arc<AtomicBool>,
    stop: CancellationToken,
    started: Instant,
    context: RecordingContext,
    /// Lot en cours (lignes JSON).
    buffer: Vec<u8>,
    seq: u32,
    progress: RecordingProgress,
    output_capped: bool,
    dropped_marked: bool,
    /// L'enregistrement existe en base.
    created: bool,
}

impl Writer {
    async fn run(mut self) {
        let recording = NewTerminalRecording {
            id: self.context.session_id.0,
            machine_id: self.context.machine,
            opened_at: self.context.opened_at,
            shell: self.context.params.shell,
            context: self.context.params.context,
            cols: self.context.params.cols,
            rows: self.context.params.rows,
        };
        match self
            .context
            .store
            .create_recording(&self.context.opener, &recording)
            .await
        {
            Ok(()) => self.created = true,
            Err(error) => {
                tracing::error!(session_id = %self.context.session_id, %error, "enregistrement du terminal non ouvert");
                self.progress.truncated = true;
                self.degrade("create_failed").await;
            }
        }
        let mut tick = tokio::time::interval(self.context.limits.flush_interval);
        tick.tick().await;
        loop {
            tokio::select! {
                biased;
                () = self.stop.cancelled() => break,
                captured = self.rx.recv() => match captured {
                    Some(captured) => {
                        self.take(captured);
                        if self.buffer.len() >= self.context.limits.flush_bytes {
                            self.flush().await;
                        }
                    }
                    None => break,
                },
                _ = tick.tick() => self.flush().await,
            }
        }
        // Ce qui était déjà en file passe avant la clôture.
        while let Ok(captured) = self.rx.try_recv() {
            self.take(captured);
        }
        self.flush().await;
        if self.created
            && let Err(error) = self
                .context
                .store
                .close_recording(&self.context.opener, self.context.session_id, self.progress)
                .await
        {
            tracing::error!(session_id = %self.context.session_id, %error, "enregistrement du terminal non clos");
        }
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// Décode une trame capturée et l'ajoute au lot.
    fn take(&mut self, captured: Captured) {
        self.queued_bytes
            .fetch_sub(captured.frame.len(), Ordering::AcqRel);
        self.mark_dropped();
        let Captured {
            at_ms,
            source,
            frame,
        } = captured;
        let Some((&tag, payload)) = frame.split_first() else {
            return;
        };
        match (tag, &source) {
            (FRAME_DATA, Source::Agent) => self.output(at_ms, payload),
            (FRAME_DATA, Source::Viewer(user)) => {
                self.progress.bytes_in = self.progress.bytes_in.saturating_add(len64(payload));
                let line = json!([at_ms, "i", STANDARD.encode(payload), user.as_ref()]);
                self.push(&line);
            }
            (FRAME_CONTROL, _) => {
                let Ok(RelayFrame::Control(json)) = RelayFrame::decode(&frame) else {
                    return;
                };
                match (serde_json::from_slice::<TerminalControl>(&json), &source) {
                    (Ok(TerminalControl::Resize { cols, rows }), Source::Viewer(_)) => {
                        self.push(&json!([at_ms, "r", format!("{cols}x{rows}")]));
                    }
                    (Ok(TerminalControl::Exited { exit_code }), Source::Agent) => {
                        self.push(&json!([at_ms, "x", exit_code]));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// Sortie de l'agent, dans la limite du plafond de la session.
    fn output(&mut self, at_ms: u64, payload: &[u8]) {
        if self.output_capped {
            return;
        }
        let max = self.context.limits.max_output_bytes;
        let room =
            usize::try_from(max.saturating_sub(self.progress.bytes_out)).unwrap_or(usize::MAX);
        let kept = &payload[..payload.len().min(room)];
        if !kept.is_empty() {
            self.progress.bytes_out = self.progress.bytes_out.saturating_add(len64(kept));
            self.push(&json!([at_ms, "o", STANDARD.encode(kept)]));
        }
        if kept.len() < payload.len() {
            self.output_capped = true;
            self.progress.truncated = true;
            self.push(&json!([at_ms, "m", "output_limit"]));
            tracing::info!(session_id = %self.context.session_id, "plafond de l'enregistrement du terminal atteint");
        }
    }

    /// Repère `dropped` à la première perte de contenu (file pleine).
    fn mark_dropped(&mut self) {
        if !self.dropped_marked && self.dropped.load(Ordering::Acquire) {
            self.dropped_marked = true;
            self.progress.truncated = true;
            let at = self.now_ms();
            self.push(&json!([at, "m", "dropped"]));
        }
    }

    fn push(&mut self, line: &Value) {
        match serde_json::to_writer(&mut self.buffer, line) {
            Ok(()) => self.buffer.push(b'\n'),
            Err(error) => tracing::warn!(%error, "événement du terminal non encodé"),
        }
    }

    /// Écrit le lot en cours. Une perte de contenu signalée par la file est journalisée ici (une
    /// fois) ; un échec de la base aussi, et le lot est abandonné.
    async fn flush(&mut self) {
        self.mark_dropped();
        if self.dropped_marked {
            self.degrade("queue_full").await;
        }
        if self.buffer.is_empty() || !self.created {
            self.buffer.clear();
            return;
        }
        let data = std::mem::take(&mut self.buffer);
        let seq = self.seq;
        self.seq = self.seq.saturating_add(1);
        let written = self
            .context
            .store
            .append_chunk(
                &self.context.opener,
                self.context.session_id,
                seq,
                &data,
                self.progress,
            )
            .await;
        if let Err(error) = written {
            tracing::error!(session_id = %self.context.session_id, %error, "lot de l'enregistrement du terminal perdu");
            self.progress.truncated = true;
            self.degrade("database_error").await;
        }
    }

    /// Journalise `terminal.recording.degraded`, une fois par session.
    async fn degrade(&self, reason: &'static str) {
        if self.degraded.swap(true, Ordering::AcqRel) {
            return;
        }
        self.alarm.raise(reason).await;
    }
}

const FRAME_DATA: u8 = 0;
const FRAME_CONTROL: u8 = 1;

fn len64(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).unwrap_or(u64::MAX)
}
