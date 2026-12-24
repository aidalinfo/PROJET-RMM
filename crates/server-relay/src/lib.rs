//! Relais des sessions interactives (CDC §4.3 mécanismes 3 et 5 ; §7.6 ; annexes C.3 et C.6).
//!
//! Une session a **deux jambes** qui aboutissent toutes deux ici :
//! - la jambe **agent**, ouverte par l'agent (jamais de port entrant chez le client, S1) sur le
//!   **plan agent**, chemin [`AGENT_LEG_PATH`], après un ordre `OpenChannel` reçu sur son canal de
//!   contrôle. Elle arrive sur l'**écouteur agents** de `rmm-server-gateway` (même TLS 1.3, même
//!   certificat épinglé), qui l'établit puis la confie à [`Relay::serve_agent_leg`] ;
//! - la jambe **spectateur**, ouverte par le navigateur sur l'**écouteur opérateur**, derrière la
//!   même chaîne que l'API : jeton Better Auth, organisation, liste d'IP de l'organisation (S14),
//!   capacité ([`Relay::serve_viewer_leg`], appelée par `rmm-server-api`). **La jambe spectateur
//!   appartient au plan opérateur.**
//!
//! Appariement : chaque jambe s'annonce par un `RelayHello` portant l'identifiant de session et un
//! jeton **à usage unique**, lié à la session et au rôle de la jambe, de durée courte, comparé en
//! temps constant ([`token`]).
//!
//! Multiplexage (mécanisme 5) : l'agent envoie **un seul** flux, diffusé à tous les spectateurs ;
//! les entrées des spectateurs sont fusionnées vers l'agent. Un spectateur lent est déconnecté
//! plutôt que de ralentir les autres. Limites : taille de trame (`MAX_RELAY_FRAME_BYTES`), débit
//! entrant de chaque jambe ([`RelayConfig`]).
//!
//! Bureau distant (lot 4) : à l'arrivée d'un spectateur, le relais demande une image clé à l'agent
//! (`request_keyframe`) et ne sert ce spectateur qu'à partir de la première image clé (un décodeur
//! H.264 ne sait rien faire d'une image delta sans sa référence). Un spectateur de bureau en retard
//! n'est pas déconnecté : il saute les images en retard et repart de l'image clé suivante, qu'il
//! demande. L'agent n'encode toujours qu'une fois. Les numéros des entrées et des `ping` sont
//! rattachés à leur jambe spectateur ([`numbering`]) : chaque spectateur ne voit, dans l'en-tête
//! des images et dans les `pong`, que ses propres numéros. L'agent n'annonce le bureau Windows
//! affiché (`desktop_changed` : bureau sécurisé de l'UAC, de l'écran de verrouillage…) qu'à son
//! **changement** : le relais garde la dernière annonce de la session et la rejoue à chaque
//! spectateur qui arrive, avant tout le reste, et à celui qui repart d'une image clé après avoir
//! pris du retard (défaut X2 de la recette).
//!
//! Dépannage visuel par un agent IA (ADR 0022) : un **spectateur interne** ([`ai_viewer`]), jambe
//! spectateur ordinaire reliée en mémoire, reconstitue l'image (H.264 décodé par OpenH264, tuiles
//! JPEG) pour les captures et envoie les entrées traduites de l'agent IA.
//!
//! Audit (S8) : ouverture (`terminal.open`), arrivée de chaque spectateur (`terminal.join`, en
//! échec fermé : sans trace, la jambe est refusée), départ de chaque spectateur (`terminal.leave`,
//! avec sa durée), refus, et fin (`terminal.close`, avec la durée et l'enregistrement).
//!
//! Enregistrement (ADR 0024) : le contenu de chaque session terminal (sortie, entrées et leurs
//! auteurs, redimensionnements) est enregistré par lots ([`recording`]) si le réglage de
//! l'organisation est actif (activé par défaut), sans jamais ralentir la session.
//!
//! Usage côté navigateur : `README.md` de ce crate.

// Les tests peuvent `expect` (lint `expect_used` du workspace). Dispense portée par chaque crate
// (et non par un `clippy.toml`, que les chaînes de construction des binaires ne copient pas).
#![cfg_attr(test, allow(clippy::expect_used))]

pub mod ai_viewer;
pub mod authority;
mod config;
mod fanout;
mod files;
mod leg;
mod limit;
mod numbering;
pub mod recording;
pub mod token;
mod transport;

use std::collections::HashMap;
use std::fmt::Display;
use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use rmm_protocol::desktop::{
    ConsentState, DesktopControl, peek_input_seq, peek_keyframe, set_input_seq,
};
use rmm_protocol::ids::{AgentId, SessionId};
use rmm_protocol::messages::{AgentMessage, ChannelRefusal, Correlation, ServerMessage};
use rmm_protocol::relay::{ChannelKind, ChannelParams, LegRole, RelayFrame, RelayHello, RelayOpen};
use rmm_server_core::{
    AgentEvent, AgentHub, AuditEvent, Database, DispatchError, MachineId, OrgId, OrgScope, Outcome,
    metrics,
};
use serde_json::json;
use time::OffsetDateTime;
use tokio::sync::{broadcast, mpsc};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

pub use ai_viewer::{AiViewer, AiViewerError, Screens};
pub use authority::{RenewalDenied, ViewerAuthority, ViewerLease};
pub use config::{
    AGENT_LEG_PATH, ConfigError, DEFAULT_IDLE_TIMEOUT, DEFAULT_MAX_SESSION_DURATION,
    MAX_SESSION_DURATION_LIMIT, RecordingLimits, RelayConfig, VIEWER_SUBPROTOCOL,
};
pub use files::TransferSpec;
pub use leg::{Incoming, Outgoing, close_code};
pub use recording::RecordingStore;
pub use token::{LegSecret, RandomUnavailable};
pub use transport::{AgentLegHello, AgentLegRefused, PairedAgentLeg};

use crate::fanout::{Fanout, Received, Subscription};
use crate::files::{TransferOutcome, TransferState};
use crate::leg::{Refusal, Verdict};
use crate::limit::{EventBucket, TokenBucket};
use crate::numbering::{SessionSeq, ViewerSeq};
use crate::recording::{Recorder, RecordingContext, Source};
use crate::token::Grant;

/// Étiquette d'une trame de données (premier octet d'une [`RelayFrame`] encodée).
const DATA_TAG: u8 = 0;
/// Étiquette d'une trame de contrôle (premier octet d'une [`RelayFrame`] encodée).
const CONTROL_TAG: u8 = 1;
/// Trames en attente vers l'agent (entrées fusionnées des spectateurs).
const AGENT_INBOX: usize = 256;
/// Période de surveillance des sessions (expirations).
const WATCH_PERIOD: Duration = Duration::from_millis(250);

/// Écriture d'un événement d'audit. [`Database`] l'implémente ; les tests du relais utilisent un
/// journal en mémoire.
pub trait AuditSink: Send + Sync + 'static {
    fn record<'a>(
        &'a self,
        scope: &'a OrgScope,
        event: AuditEvent,
    ) -> Pin<Box<dyn Future<Output = rmm_server_core::Result<()>> + Send + 'a>>;
}

impl AuditSink for Database {
    fn record<'a>(
        &'a self,
        scope: &'a OrgScope,
        event: AuditEvent,
    ) -> Pin<Box<dyn Future<Output = rmm_server_core::Result<()>> + Send + 'a>> {
        Box::pin(self.record_audit(scope, event))
    }
}

/// Échec d'une opération du relais demandée par l'API.
#[derive(Debug, thiserror::Error)]
pub enum RelayError {
    /// Session inconnue, terminée, ou d'une autre organisation (rendu 404 par l'API, jamais 403).
    #[error("session introuvable")]
    NotFound,
    /// L'agent n'est pas connecté : rien n'est mis en file d'attente (lot 2 critère 5).
    #[error("machine hors ligne")]
    Offline,
    #[error("trop de sessions ouvertes sur le relais")]
    Busy,
    /// Plafond de l'organisation atteint ([`RelayConfig::max_sessions_per_org`]).
    #[error("trop de sessions ouvertes pour cette organisation")]
    OrgBusy,
    /// Une session de même nature est déjà ouverte sur la machine ([`Relay::open_exclusive_session`]).
    #[error("une session est déjà ouverte sur la machine")]
    AlreadyOpen,
    #[error("ordre non remis à l'agent : {0}")]
    Dispatch(DispatchError),
    #[error(transparent)]
    Random(#[from] RandomUnavailable),
    /// L'ouverture n'a pas pu être journalisée : la session est refermée (pas d'action sans trace).
    #[error("journal d'audit : {0}")]
    Audit(rmm_server_core::Error),
}

/// Jeton d'une jambe spectateur, rendu au navigateur.
#[derive(Debug)]
pub struct ViewerGrant {
    pub session_id: SessionId,
    pub token: LegSecret,
    /// Le jeton doit être présenté avant ce délai.
    pub expires_in: Duration,
    /// Le contenu de la session est enregistré (terminal, ADR 0024).
    pub recorded: bool,
    /// Bureau en **vue seule** (ADR 0020) : le relais ne transmet à l'agent aucune entrée d'un
    /// spectateur. Une session rejointe garde le mode choisi à son ouverture.
    pub view_only: bool,
}

/// Ce que l'ouverture d'une session demande à l'agent.
enum Opening {
    /// `OpenChannel` : terminal, bureau.
    Channel(ChannelParams),
    /// `StartFileTransfer` : un transfert de fichier (lot 6).
    Transfer(TransferSpec),
}

impl Opening {
    fn kind(&self) -> ChannelKind {
        match self {
            Self::Channel(params) => params.kind(),
            Self::Transfer(_) => ChannelKind::Files,
        }
    }

    fn details(&self, machine: MachineId) -> serde_json::Value {
        match self {
            Self::Channel(params) => json!({ "machine_id": machine, "params": params }),
            Self::Transfer(spec) => json!({ "machine_id": machine, "transfer": spec.details() }),
        }
    }
}

/// Que faire si une session de même nature est déjà ouverte sur la machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IfOpen {
    /// En ouvrir une autre à côté (terminal, transfert).
    OpenAnother,
    /// La rejoindre ([`Relay::open_or_join_session`]).
    Join,
    /// Refuser, sans rien changer à celle qui est ouverte ([`Relay::open_exclusive_session`]).
    Refuse,
}

/// Issue de [`Relay::open_or_join_session`].
#[derive(Debug)]
pub enum Opened {
    /// Aucune session n'était ouverte : celle-ci l'est, l'ordre d'ouverture est parti vers l'agent.
    New(ViewerGrant),
    /// Une session était déjà ouverte sur la machine : jeton d'un spectateur de plus.
    Joined(ViewerGrant),
}

/// État observable d'une session (pour l'API et les tests).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionStatus {
    pub kind: ChannelKind,
    pub machine: MachineId,
    pub agent_attached: bool,
    pub viewers: usize,
    /// Le contenu de la session est enregistré (terminal, ADR 0024).
    pub recorded: bool,
}

/// Le relais. Clonable à faible coût.
#[derive(Clone)]
pub struct Relay {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Relay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Relay")
            .field("config", &self.inner.config)
            .field("sessions", &lock(&self.inner.sessions).len())
            .finish_non_exhaustive()
    }
}

struct Inner {
    audit: Arc<dyn AuditSink>,
    recordings: Arc<dyn recording::RecordingStore>,
    hub: Arc<dyn AgentHub>,
    config: RelayConfig,
    sessions: Mutex<HashMap<SessionId, Arc<Session>>>,
}

struct Session {
    id: SessionId,
    kind: ChannelKind,
    org: OrgId,
    machine: MachineId,
    agent: AgentId,
    /// Portée de celui qui a ouvert la session : l'ouverture et la fin sont journalisées à son nom.
    opener: OrgScope,
    opened_at: OffsetDateTime,
    started: Instant,
    /// Flux unique de l'agent, déposé dans la file bornée de chaque spectateur ([`fanout`], #112).
    to_viewers: Arc<Fanout>,
    /// Transfert de fichiers : flux de l'agent vers **le** spectateur, sans perte (file bornée),
    /// et l'extrémité de lecture que prend ce spectateur.
    to_single_viewer: Option<mpsc::Sender<Bytes>>,
    single_inbox: Mutex<Option<mpsc::Receiver<Bytes>>>,
    /// Transfert de fichiers porté par la session.
    transfer: Option<TransferState>,
    /// Entrées fusionnées des spectateurs.
    to_agent: mpsc::Sender<Bytes>,
    /// Bureau : numéros de session des entrées et des `ping`, attribués sous ce verrou avec leur
    /// mise en file vers l'agent ([`numbering`]).
    input_order: Mutex<SessionSeq>,
    /// Bureau : dernière trame `desktop_changed` de l'agent, rejouée à chaque spectateur qui
    /// arrive (l'agent ne l'émet qu'au changement de bureau).
    desktop_shown: Mutex<Option<Bytes>>,
    agent_inbox: Mutex<Option<mpsc::Receiver<Bytes>>>,
    /// Terminal : enregistrement du contenu (ADR 0024), si le réglage de l'organisation est actif.
    recording: Option<Recorder>,
    /// Bureau ouvert en vue seule (ADR 0020) : les entrées des spectateurs ne partent pas.
    view_only: bool,
    /// Bureau : dernier consentement rapporté par l'agent et seau d'audit `desktop.consent` (#113).
    consent_audit: Mutex<ConsentAudit>,
    state: Mutex<SessionState>,
    closed: CancellationToken,
}

/// Rafale d'entrées `desktop.consent` qu'un agent peut faire écrire par session, puis débit rendu
/// (une entrée par 10 s) : du même ordre que le seau d'audit de la passerelle (#4, #113).
const CONSENT_AUDIT_BURST: f64 = 30.0;
const CONSENT_AUDIT_RATE: f64 = 0.1;

/// Motif de fermeture d'une session dont l'agent dépasse le seau d'audit des consentements.
const CONSENT_FLOOD: &str = "trop de consentements de l'agent : session fermée";

/// Ce que le relais fait d'un contrôle `consent` de la jambe agent (#113).
#[derive(Debug, PartialEq, Eq)]
enum ConsentVerdict {
    /// Question (`asking`) ou répétition de l'état déjà rapporté : rien n'est journalisé.
    Skip,
    /// Transition vers `granted` ou `notified` : journalisée `desktop.consent`.
    Audit,
    /// Transition au-delà du seau d'audit de la session : la session est fermée.
    Exceeded,
}

/// Consentements rapportés par l'agent pendant une session de bureau. Le nombre d'entrées
/// d'audit qu'un agent fait écrire est borné par session : seule une **transition** d'état est
/// journalisée, et dans la limite d'un seau.
#[derive(Debug)]
struct ConsentAudit {
    /// Dernier état **vu** (`asking` compris) : une vraie re-demande (`asking` puis `granted`)
    /// reste journalisée, une répétition non.
    last: Option<ConsentState>,
    bucket: EventBucket,
}

impl ConsentAudit {
    fn new(now: Instant) -> Self {
        Self {
            last: None,
            bucket: EventBucket::new(CONSENT_AUDIT_BURST, CONSENT_AUDIT_RATE, now),
        }
    }

    fn admit(&mut self, state: ConsentState, now: Instant) -> ConsentVerdict {
        let previous = self.last.replace(state);
        if state == ConsentState::Asking || previous == Some(state) {
            ConsentVerdict::Skip
        } else if self.bucket.try_take(now) {
            ConsentVerdict::Audit
        } else {
            ConsentVerdict::Exceeded
        }
    }
}

struct SessionState {
    agent_grant: Option<Grant>,
    viewer_grants: Vec<Grant>,
    agent_attached: bool,
    viewers: usize,
    viewers_total: u32,
    no_viewer_since: Option<Instant>,
    /// Dernière saisie d'un spectateur (ou ouverture) : délai d'inactivité (#99).
    last_input: Instant,
    close_reason: Option<String>,
    /// Transfert dont la jambe agent s'est terminée **avant l'arrivée du spectateur** : motif de
    /// fin, appliqué quand le spectateur a reçu ce que l'agent lui a laissé (voir
    /// [`Session::end_agent_leg`]).
    agent_ended: Option<String>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Flux de l'agent vu par un spectateur : diffusion (terminal, bureau) ou file sans perte
/// (transfert).
enum Feed {
    Broadcast(Subscription),
    Single(mpsc::Receiver<Bytes>),
}

enum FeedError {
    /// Spectateur en retard : des trames diffusées lui ont échappé.
    Lagged,
    Closed,
}

impl Feed {
    async fn recv(&mut self) -> Result<Bytes, FeedError> {
        match self {
            Self::Broadcast(subscription) => match subscription.recv().await {
                Received::Frame(frame) => Ok(frame),
                Received::Lagged => Err(FeedError::Lagged),
            },
            Self::Single(receiver) => receiver.recv().await.ok_or(FeedError::Closed),
        }
    }

    fn try_recv(&mut self) -> Option<Bytes> {
        match self {
            Self::Broadcast(subscription) => subscription.try_recv(),
            Self::Single(receiver) => receiver.try_recv().ok(),
        }
    }
}

impl Session {
    /// Sens d'un transfert de fichiers ; `None` pour les autres sessions.
    fn direction(&self) -> Option<rmm_protocol::files::TransferDirection> {
        self.transfer
            .as_ref()
            .map(|transfer| transfer.spec.direction)
    }

    fn close(&self, reason: impl Into<String>) {
        {
            let mut state = lock(&self.state);
            if state.close_reason.is_none() {
                state.close_reason = Some(reason.into());
            }
        }
        self.closed.cancel();
    }

    /// Fin de la jambe agent (fermée par l'agent, perdue, ou `Close` reçu). Rend `true` si la
    /// session se ferme.
    ///
    /// Transfert dont le spectateur n'est pas encore arrivé : ce que l'agent a envoyé (`ready`, les
    /// données, `done` ou `failed`) l'attend dans la file sans perte ; fermer la session le rendrait
    /// introuvable (404) et perdrait ces trames. Un petit téléchargement ou un refus immédiat de
    /// l'agent finit ainsi souvent avant que le navigateur ait ouvert sa jambe. La session reste
    /// donc ouverte : le spectateur qui arrive reçoit la file puis la fin ([`Relay::serve_viewer_leg`]),
    /// et sans spectateur, l'expiration `viewer_grace` la ferme.
    fn end_agent_leg(&self, reason: impl Into<String>) -> bool {
        let reason = reason.into();
        if self.transfer.is_some() {
            let mut state = lock(&self.state);
            if state.viewers_total == 0 {
                if state.agent_ended.is_none() {
                    state.agent_ended = Some(reason);
                }
                return false;
            }
        }
        self.close(reason);
        true
    }

    fn close_reason(&self) -> String {
        lock(&self.state)
            .close_reason
            .clone()
            .unwrap_or_else(|| "session terminée".to_owned())
    }

    fn status(&self) -> SessionStatus {
        let state = lock(&self.state);
        SessionStatus {
            kind: self.kind,
            machine: self.machine,
            agent_attached: state.agent_attached,
            viewers: state.viewers,
            recorded: self.recording.is_some(),
        }
    }

    /// Motif d'expiration, s'il y a lieu.
    fn expiry(&self, config: &RelayConfig, now: Instant) -> Option<&'static str> {
        let mut state = lock(&self.state);
        state.viewer_grants.retain(|grant| !grant.expired(now));
        if !state.agent_attached && now - self.started >= config.agent_attach_timeout {
            return Some("l'agent n'a pas rejoint la session dans le délai");
        }
        if now - self.started >= config.max_session_duration {
            return Some(MAX_DURATION_REASON);
        }
        if self.transfer.is_none() && now - state.last_input >= config.idle_timeout {
            return Some(IDLE_REASON);
        }
        match state.no_viewer_since {
            Some(since) if state.viewers == 0 && now - since >= config.viewer_grace => {
                Some("aucun spectateur")
            }
            _ => None,
        }
    }

    /// Bureau : dernière annonce `desktop_changed` de l'agent, à rejouer à un spectateur.
    fn desktop_shown(&self) -> Option<Bytes> {
        lock(&self.desktop_shown).clone()
    }

    fn detach_viewer(&self) {
        metrics::RELAY_VIEWERS_ACTIVE.dec(&[kind_name(self.kind)]);
        let mut state = lock(&self.state);
        state.viewers = state.viewers.saturating_sub(1);
        if state.viewers == 0 {
            state.no_viewer_since = Some(Instant::now());
        }
    }
}

/// Noms d'actions d'audit d'une nature de session.
struct AuditActions {
    open: &'static str,
    join: &'static str,
    leave: &'static str,
    close: &'static str,
}

fn audit_actions(kind: ChannelKind) -> AuditActions {
    match kind {
        ChannelKind::Terminal => AuditActions {
            open: "terminal.open",
            join: "terminal.join",
            leave: "terminal.leave",
            close: "terminal.close",
        },
        ChannelKind::Desktop => AuditActions {
            open: "desktop.open",
            join: "desktop.join",
            leave: "desktop.leave",
            close: "desktop.close",
        },
        ChannelKind::Files => AuditActions {
            open: "files.open",
            join: "files.join",
            leave: "files.leave",
            close: "files.close",
        },
    }
}

/// Refuse une jambe agent : journal, compteur `rmm_relay_legs_refused_total`, puis fermeture avec
/// le motif du refus.
async fn refuse_agent_leg<S>(socket: &mut S, peer: IpAddr, refusal: Refusal)
where
    S: Sink<Outgoing> + Unpin,
    S::Error: Display,
{
    tracing::warn!(%peer, reason = refusal.reason, "jambe agent refusée");
    metrics::RELAY_LEGS_REFUSED.inc(&["agent"]);
    close_within(socket, refusal.code, refusal.reason).await;
}

fn kind_name(kind: ChannelKind) -> &'static str {
    match kind {
        ChannelKind::Terminal => "terminal",
        ChannelKind::Desktop => "desktop",
        ChannelKind::Files => "files",
    }
}

impl Relay {
    pub fn new(
        audit: Arc<dyn AuditSink>,
        recordings: Arc<dyn RecordingStore>,
        hub: Arc<dyn AgentHub>,
        config: RelayConfig,
    ) -> Result<Self, ConfigError> {
        config.validate()?;
        Ok(Self {
            inner: Arc::new(Inner {
                audit,
                recordings,
                hub,
                config,
                sessions: Mutex::new(HashMap::new()),
            }),
        })
    }

    /// Relais aux réglages par défaut (valides par construction : voir les tests de
    /// [`RelayConfig`]).
    pub fn with_default_config(
        audit: Arc<dyn AuditSink>,
        recordings: Arc<dyn RecordingStore>,
        hub: Arc<dyn AgentHub>,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                audit,
                recordings,
                hub,
                config: RelayConfig::default(),
                sessions: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn config(&self) -> &RelayConfig {
        &self.inner.config
    }

    async fn audit(&self, scope: &OrgScope, event: AuditEvent) -> rmm_server_core::Result<()> {
        self.inner.audit.record(scope, event).await
    }

    /// Journalise sans faire échouer l'appelant (refus, arrivée d'un spectateur, fin).
    async fn audit_logged(&self, scope: &OrgScope, event: AuditEvent) {
        let action = event.action;
        if let Err(error) = self.audit(scope, event).await {
            tracing::error!(?error, action, "événement du relais non journalisé");
        }
    }

    /// Ouvre une session vers la machine `machine` (agent `agent`), **déjà lue au travers de la
    /// portée** `scope` par l'appelant : la session appartient à l'organisation de la portée.
    ///
    /// Envoie `OpenChannel` à l'agent et rend le premier jeton spectateur. Machine hors ligne :
    /// [`RelayError::Offline`], rien n'est mis en file. Plafonds : [`RelayError::Busy`] (relais),
    /// [`RelayError::OrgBusy`] (organisation).
    pub async fn open_session(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        agent: AgentId,
        params: ChannelParams,
    ) -> Result<ViewerGrant, RelayError> {
        match self
            .open(
                scope,
                machine,
                agent,
                Opening::Channel(params),
                IfOpen::OpenAnother,
            )
            .await?
        {
            Opened::New(grant) | Opened::Joined(grant) => Ok(grant),
        }
    }

    /// Ouvre une session de **transfert de fichier** (lot 6) : envoie `StartFileTransfer` à l'agent
    /// et rend le jeton de l'unique spectateur. Mêmes refus et plafonds que
    /// [`Relay::open_session`].
    pub async fn open_transfer(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        agent: AgentId,
        spec: TransferSpec,
    ) -> Result<ViewerGrant, RelayError> {
        match self
            .open(
                scope,
                machine,
                agent,
                Opening::Transfer(spec),
                IfOpen::OpenAnother,
            )
            .await?
        {
            Opened::New(grant) | Opened::Joined(grant) => Ok(grant),
        }
    }

    /// **Une session par machine** pour cette nature (bureau : un seul encodage côté agent,
    /// mécanisme 5) : rejoint la session ouverte de même nature sur la machine dans l'organisation
    /// de `scope`, ou en ouvre une comme [`Relay::open_session`]. Atomique : la recherche et la
    /// réservation de la nouvelle session se font sous le même verrou, avant tout envoi à l'agent ;
    /// deux techniciens simultanés obtiennent la même session (un seul dialogue, un seul encodage).
    pub async fn open_or_join_session(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        agent: AgentId,
        params: ChannelParams,
    ) -> Result<Opened, RelayError> {
        self.open(
            scope,
            machine,
            agent,
            Opening::Channel(params),
            IfOpen::Join,
        )
        .await
    }

    /// Ouvre une session comme [`Relay::open_session`], seulement si aucune de même nature n'est
    /// ouverte sur la machine dans l'organisation de `scope` ; sinon [`RelayError::AlreadyOpen`] :
    /// la session ouverte est inchangée, aucun jeton n'est émis, rien n'est envoyé à l'agent.
    /// Atomique, comme [`Relay::open_or_join_session`].
    pub async fn open_exclusive_session(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        agent: AgentId,
        params: ChannelParams,
    ) -> Result<ViewerGrant, RelayError> {
        match self
            .open(
                scope,
                machine,
                agent,
                Opening::Channel(params),
                IfOpen::Refuse,
            )
            .await?
        {
            Opened::New(grant) | Opened::Joined(grant) => Ok(grant),
        }
    }

    async fn open(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        agent: AgentId,
        opening: Opening,
        if_open: IfOpen,
    ) -> Result<Opened, RelayError> {
        let kind = opening.kind();
        let actions = audit_actions(kind);
        let details = opening.details(machine);
        let target = |event: AuditEvent| event.target("machine", machine);

        if !self.inner.hub.is_online(&agent) {
            let mut refused = details.clone();
            refused["reason"] = json!("machine_offline");
            let event = target(AuditEvent::new(actions.open))
                .outcome(Outcome::Failure)
                .details(refused);
            self.audit_logged(scope, event).await;
            return Err(RelayError::Offline);
        }

        // Terminal : enregistrement du contenu si le réglage de l'organisation est actif. Réglage
        // illisible : la valeur par défaut (activé) s'applique (ADR 0024).
        let terminal_params = match &opening {
            Opening::Channel(ChannelParams::Terminal(params)) => Some(params.clone()),
            Opening::Channel(_) | Opening::Transfer(_) => None,
        };
        let record = match &terminal_params {
            Some(_) => match self.inner.recordings.recording_enabled(scope).await {
                Ok(enabled) => enabled,
                Err(error) => {
                    tracing::warn!(%error, "réglage d'enregistrement illisible : enregistrement actif");
                    true
                }
            },
            None => false,
        };

        let config = &self.inner.config;
        let now = Instant::now();
        let (agent_grant, agent_secret) = Grant::issue(now + config.token_ttl)?;
        let (viewer_grant, viewer_secret) = Grant::issue(now + config.token_ttl)?;
        let to_viewers = Arc::new(Fanout::new(
            config.viewer_backlog,
            config.viewer_backlog_bytes,
        ));
        let inbox_size = match kind {
            ChannelKind::Files => files::FILES_AGENT_INBOX,
            ChannelKind::Terminal | ChannelKind::Desktop => AGENT_INBOX,
        };
        let (to_agent, agent_inbox) = mpsc::channel(inbox_size);
        let (to_single_viewer, single_inbox) = match kind {
            ChannelKind::Files => {
                let (tx, rx) = mpsc::channel(files::FILES_BACKLOG);
                (Some(tx), Some(rx))
            }
            ChannelKind::Terminal | ChannelKind::Desktop => (None, None),
        };
        let view_only = matches!(
            &opening,
            Opening::Channel(ChannelParams::Desktop(params)) if params.view_only
        );
        let transfer = match &opening {
            Opening::Channel(_) => None,
            Opening::Transfer(spec) => Some(TransferState::new(spec.clone())),
        };
        let session = Arc::new(Session {
            id: SessionId::new_random(),
            kind,
            org: scope.org_id().clone(),
            machine,
            agent,
            opener: scope.clone(),
            opened_at: OffsetDateTime::now_utc(),
            started: now,
            to_viewers,
            to_single_viewer,
            single_inbox: Mutex::new(single_inbox),
            transfer,
            to_agent,
            input_order: Mutex::new(SessionSeq::default()),
            desktop_shown: Mutex::new(None),
            agent_inbox: Mutex::new(Some(agent_inbox)),
            recording: record.then(|| Recorder::new(&config.recording, now)),
            view_only,
            consent_audit: Mutex::new(ConsentAudit::new(now)),
            state: Mutex::new(SessionState {
                agent_grant: Some(agent_grant),
                viewer_grants: vec![viewer_grant],
                agent_attached: false,
                viewers: 0,
                viewers_total: 0,
                no_viewer_since: Some(now),
                last_input: now,
                close_reason: None,
                agent_ended: None,
            }),
            closed: CancellationToken::new(),
        });
        let session_id = session.id;
        // Jeton d'un spectateur de plus, si une session ouverte est rejointe.
        let (join_grant, join_secret) = Grant::issue(now + config.token_ttl)?;
        {
            // Trouver ou réserver, sous un seul verrou : aucun second appel ne peut s'intercaler.
            let mut sessions = lock(&self.inner.sessions);
            if if_open != IfOpen::OpenAnother
                && let Some(open) = sessions.values().find(|open| {
                    open.org == *scope.org_id()
                        && open.machine == machine
                        && open.kind == kind
                        && !open.closed.is_cancelled()
                })
            {
                if if_open == IfOpen::Refuse {
                    return Err(RelayError::AlreadyOpen);
                }
                lock(&open.state).viewer_grants.push(join_grant);
                return Ok(Opened::Joined(ViewerGrant {
                    session_id: open.id,
                    token: join_secret,
                    expires_in: config.token_ttl,
                    recorded: open.recording.is_some(),
                    view_only: open.view_only,
                }));
            }
            if sessions.len() >= config.max_sessions {
                return Err(RelayError::Busy);
            }
            let of_org = sessions
                .values()
                .filter(|open| open.org == *scope.org_id())
                .count();
            if of_org >= config.max_sessions_per_org {
                return Err(RelayError::OrgBusy);
            }
            sessions.insert(session_id, Arc::clone(&session));
        }
        metrics::RELAY_SESSIONS_ACTIVE.inc(&[kind_name(kind)]);
        // Abonné avant l'envoi : un refus immédiat de l'agent n'est pas manqué.
        let events = self.inner.hub.subscribe();

        let relay_open = RelayOpen {
            session_id,
            kind,
            url: config.agent_leg_url.clone(),
            token: agent_secret.into_string(),
        };
        let order = match opening {
            Opening::Channel(params) => ServerMessage::OpenChannel {
                relay: relay_open,
                params,
            },
            Opening::Transfer(spec) => ServerMessage::StartFileTransfer(spec.order(relay_open)),
        };
        if let Err(error) = self.inner.hub.send(&agent, order) {
            lock(&self.inner.sessions).remove(&session_id);
            metrics::RELAY_SESSIONS_ACTIVE.dec(&[kind_name(kind)]);
            let reason = match error {
                DispatchError::Offline => "machine_offline",
                _ => "dispatch_failed",
            };
            let event = target(AuditEvent::new(actions.open))
                .outcome(Outcome::Failure)
                .details(
                    json!({ "session_id": session_id, "machine_id": machine, "reason": reason }),
                );
            self.audit_logged(scope, event).await;
            return Err(match error {
                DispatchError::Offline => RelayError::Offline,
                other => RelayError::Dispatch(other),
            });
        }

        let mut opened = details;
        opened["session_id"] = json!(session_id);
        if terminal_params.is_some() {
            opened["recorded"] = json!(record);
        }
        let event = target(AuditEvent::new(actions.open)).details(opened);
        if let Err(error) = self.audit(scope, event).await {
            // Pas d'action sans trace : la session est refermée tout de suite.
            session.close("ouverture non journalisée");
            self.spawn_watch(session, events);
            return Err(RelayError::Audit(error));
        }
        tracing::info!(%session_id, %machine, kind = kind_name(kind), "session du relais ouverte");
        metrics::RELAY_SESSIONS_OPENED.inc(&[kind_name(kind)]);
        if let (Some(recorder), Some(params)) = (&session.recording, terminal_params) {
            recorder.spawn(RecordingContext {
                session_id,
                machine,
                opener: scope.clone(),
                opened_at: session.opened_at,
                params,
                limits: config.recording.clone(),
                store: Arc::clone(&self.inner.recordings),
                audit: Arc::clone(&self.inner.audit),
            });
        }
        let recorded = session.recording.is_some();
        self.spawn_watch(session, events);
        Ok(Opened::New(ViewerGrant {
            session_id,
            token: viewer_secret,
            expires_in: config.token_ttl,
            recorded,
            view_only,
        }))
    }

    /// Émet un jeton pour un spectateur de plus sur une session de l'organisation de `scope`.
    pub fn grant_viewer(
        &self,
        scope: &OrgScope,
        session_id: SessionId,
    ) -> Result<ViewerGrant, RelayError> {
        let session = self.find(scope.org_id(), session_id)?;
        let ttl = self.inner.config.token_ttl;
        let (grant, secret) = Grant::issue(Instant::now() + ttl)?;
        lock(&session.state).viewer_grants.push(grant);
        Ok(ViewerGrant {
            session_id,
            token: secret,
            expires_in: ttl,
            recorded: session.recording.is_some(),
            view_only: session.view_only,
        })
    }

    /// État d'une session de l'organisation `org`.
    pub fn status(&self, org: &OrgId, session_id: SessionId) -> Option<SessionStatus> {
        self.find(org, session_id)
            .ok()
            .map(|session| session.status())
    }

    /// Session ouverte de nature `kind` sur la machine `machine`, dans l'organisation `org` : un
    /// second technicien la rejoint au lieu d'en ouvrir une autre (un seul encodage côté agent).
    pub fn find_open_session(
        &self,
        org: &OrgId,
        machine: MachineId,
        kind: ChannelKind,
    ) -> Option<SessionId> {
        lock(&self.inner.sessions)
            .values()
            .find(|session| {
                session.org == *org
                    && session.machine == machine
                    && session.kind == kind
                    && !session.closed.is_cancelled()
            })
            .map(|session| session.id)
    }

    /// La session `session_id` existe-t-elle (ouverte ou en attente de ses jambes), pour la machine
    /// `machine` de l'organisation `org` ? La passerelle n'audite qu'à cette condition le refus de
    /// canal d'un agent (#4) : un agent ne fait pas écrire au journal des sessions inventées.
    pub fn has_session(&self, session_id: SessionId, org: &OrgId, machine: MachineId) -> bool {
        lock(&self.inner.sessions)
            .get(&session_id)
            .is_some_and(|session| session.org == *org && session.machine == machine)
    }

    /// Nombre de sessions ouvertes.
    pub fn session_count(&self) -> usize {
        lock(&self.inner.sessions).len()
    }

    /// Ferme toutes les sessions (arrêt du serveur) : chaque jambe reçoit une fin propre.
    pub fn close_all(&self, reason: &str) {
        let sessions: Vec<Arc<Session>> = lock(&self.inner.sessions).values().cloned().collect();
        for session in sessions {
            session.close(reason);
        }
    }

    /// Ferme toutes les sessions (terminal, bureau, fichiers) de la machine `machine` dans
    /// l'organisation `org` : machine désactivée ou retirée du parc. Couper le seul canal de
    /// contrôle ne suffit pas, la jambe agent du relais est une connexion à part. Chaque jambe
    /// reçoit une fin propre portant `reason`, et la fin de chaque session est journalisée. Rend le
    /// nombre de sessions fermées.
    pub fn close_machine_sessions(&self, org: &OrgId, machine: MachineId, reason: &str) -> usize {
        let sessions: Vec<Arc<Session>> = lock(&self.inner.sessions)
            .values()
            .filter(|session| {
                session.org == *org && session.machine == machine && !session.closed.is_cancelled()
            })
            .cloned()
            .collect();
        for session in &sessions {
            session.close(reason);
        }
        if !sessions.is_empty() {
            tracing::info!(%machine, count = sessions.len(), reason, "sessions de la machine fermées");
        }
        sessions.len()
    }

    /// Ferme les sessions de nature `kind` de l'organisation `org`, toutes machines confondues :
    /// fonctionnalité coupée pour l'organisation (ADR 0026). Chaque jambe reçoit une fin propre
    /// portant `reason`, et la fin de chaque session est journalisée. Rend le nombre de sessions
    /// fermées.
    pub fn close_org_sessions(&self, org: &OrgId, kind: ChannelKind, reason: &str) -> usize {
        let sessions: Vec<Arc<Session>> = lock(&self.inner.sessions)
            .values()
            .filter(|session| {
                session.org == *org && session.kind == kind && !session.closed.is_cancelled()
            })
            .cloned()
            .collect();
        for session in &sessions {
            session.close(reason);
        }
        if !sessions.is_empty() {
            tracing::info!(
                org = org.as_str(),
                ?kind,
                count = sessions.len(),
                reason,
                "sessions de l'organisation fermées"
            );
        }
        sessions.len()
    }

    fn find(&self, org: &OrgId, session_id: SessionId) -> Result<Arc<Session>, RelayError> {
        let session = lock(&self.inner.sessions)
            .get(&session_id)
            .cloned()
            .ok_or(RelayError::NotFound)?;
        if session.org != *org || session.closed.is_cancelled() {
            return Err(RelayError::NotFound);
        }
        Ok(session)
    }

    /// Surveille une session : expirations, refus de l'agent ; à la fin, retire la session,
    /// prévient l'agent et journalise la durée.
    fn spawn_watch(&self, session: Arc<Session>, mut events: broadcast::Receiver<AgentEvent>) {
        let relay = self.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(WATCH_PERIOD);
            let mut listening = true;
            loop {
                tokio::select! {
                    () = session.closed.cancelled() => break,
                    _ = tick.tick() => {
                        if let Some(reason) = session.expiry(&relay.inner.config, Instant::now()) {
                            session.close(reason);
                        }
                    }
                    event = events.recv(), if listening => match event {
                        Ok(event) if event.agent == session.agent => {
                            if let Some(reason) = refusal_reason(&event.message, session.id) {
                                session.close(reason);
                            }
                            // Issue d'un transfert : retenue pour l'audit. Si la jambe de l'agent est
                            // ouverte, c'est sa fin qui ferme la session : les trames déjà parties
                            // (`done`) passent avant, la fin du canal de contrôle pouvant les doubler.
                            if let Some(reason) = record_outcome(&session, &event.message)
                                && !lock(&session.state).agent_attached
                            {
                                session.close(reason);
                            }
                        }
                        Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                        Err(broadcast::error::RecvError::Closed) => listening = false,
                    },
                }
            }
            // Transfert : l'agent rend son résultat sur son canal de contrôle juste après avoir
            // fermé sa jambe ; il est attendu un moment pour que l'audit le porte.
            if let Some(transfer) = &session.transfer {
                let attached = lock(&session.state).agent_attached;
                let deadline = tokio::time::sleep(files::RESULT_GRACE);
                tokio::pin!(deadline);
                while listening && attached && !transfer.has_outcome() {
                    tokio::select! {
                        () = &mut deadline => break,
                        event = events.recv() => match event {
                            Ok(event) if event.agent == session.agent => {
                                record_outcome(&session, &event.message);
                            }
                            Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                            Err(broadcast::error::RecvError::Closed) => listening = false,
                        },
                    }
                }
            }
            relay.finish(&session).await;
        });
    }

    async fn finish(&self, session: &Session) {
        lock(&self.inner.sessions).remove(&session.id);
        metrics::RELAY_SESSIONS_ACTIVE.dec(&[kind_name(session.kind)]);
        let reason = session.close_reason();
        let close = ServerMessage::CloseChannel {
            session_id: session.id,
        };
        if let Err(error) = self.inner.hub.send(&session.agent, close) {
            tracing::debug!(session_id = %session.id, %error, "fermeture non remise à l'agent");
        }
        let (agent_attached, viewers_total) = {
            let state = lock(&session.state);
            (state.agent_attached, state.viewers_total)
        };
        let duration = session.started.elapsed();
        // Enregistrement : dernier lot écrit et enregistrement clos avant la trace de fin.
        let recording = match &session.recording {
            Some(recorder) if recorder.is_running() => {
                recorder
                    .finish(self.inner.config.recording.close_timeout)
                    .await;
                Some((session.id, recorder.truncated()))
            }
            _ => None,
        };
        let mut details = json!({
            "session_id": session.id,
            "machine_id": session.machine,
            "opened_at": session.opened_at.unix_timestamp(),
            "closed_at": OffsetDateTime::now_utc().unix_timestamp(),
            "duration_ms": u64::try_from(duration.as_millis()).unwrap_or(u64::MAX),
            "agent_attached": agent_attached,
            "viewers_total": viewers_total,
            "reason": reason,
        });
        if let Some((recording_id, truncated)) = recording {
            details["recording_id"] = json!(recording_id);
            // Enregistrement incomplet (plafond, file saturée, base en échec) : dit dans la trace
            // de fin, pas seulement à qui ouvre la console (#55).
            details["recording_truncated"] = json!(truncated);
        }
        let event = match &session.transfer {
            // Un transfert = un événement : chemin, taille, empreinte, statut, durée.
            Some(transfer) => {
                let viewer_joined = viewers_total > 0;
                if let (Some(target), Some(extra)) = (
                    details.as_object_mut(),
                    transfer.audit_details(viewer_joined).as_object(),
                ) {
                    for (key, value) in extra {
                        target.insert(key.clone(), value.clone());
                    }
                }
                let event = AuditEvent::new(transfer.audit_action())
                    .target("machine", session.machine)
                    .details(details);
                if transfer.succeeded(viewer_joined) {
                    event
                } else {
                    event.outcome(Outcome::Failure)
                }
            }
            None => AuditEvent::new(audit_actions(session.kind).close)
                .target("machine", session.machine)
                .details(details),
        };
        self.audit_logged(&session.opener, event).await;
        tracing::info!(
            session_id = %session.id,
            duration_ms = duration.as_millis(),
            %reason,
            "session du relais terminée"
        );
    }

    /// Consentement redemandé en cours de session de bureau (ADR 0006, point 7), accepté
    /// (`granted`) ou annoncé (`notified`) : journalisé `desktop.consent` au nom de l'agent, qui
    /// rapporte la décision de l'utilisateur du poste. Le refus et le silence le sont déjà
    /// (`channel.refused`, par la passerelle).
    async fn audit_consent(&self, session: &Session, state: ConsentState) {
        let scope = OrgScope::for_agent(session.org.clone(), session.agent);
        let event = AuditEvent::new("desktop.consent")
            .target("machine", session.machine)
            .details(json!({
                "session_id": session.id,
                "machine_id": session.machine,
                "state": state,
            }));
        self.audit_logged(&scope, event).await;
    }

    fn attach_agent(
        &self,
        hello: &RelayHello,
    ) -> Result<(Arc<Session>, mpsc::Receiver<Bytes>), Refusal> {
        let denied = Refusal::policy("jeton de jambe refusé");
        let session = lock(&self.inner.sessions)
            .get(&hello.session_id)
            .cloned()
            .ok_or(denied)?;
        if session.closed.is_cancelled() {
            return Err(denied);
        }
        {
            let mut state = lock(&session.state);
            let valid = state
                .agent_grant
                .as_ref()
                .is_some_and(|grant| grant.matches(&hello.token, Instant::now()));
            if !valid {
                return Err(denied);
            }
            state.agent_grant = None;
            state.agent_attached = true;
        }
        let inbox = lock(&session.agent_inbox).take().ok_or(denied)?;
        Ok((session, inbox))
    }

    fn attach_viewer(
        &self,
        org: &OrgId,
        session_id: SessionId,
        hello: &RelayHello,
    ) -> Result<(Arc<Session>, Feed, Option<String>), Refusal> {
        let denied = Refusal::policy("jeton de jambe refusé");
        if hello.session_id != session_id {
            return Err(denied);
        }
        let session = self.find(org, session_id).map_err(|_| denied)?;
        let now = Instant::now();
        let mut state = lock(&session.state);
        // Chaque empreinte est comparée, sans sortie anticipée sur la première égalité.
        let mut found = None;
        for (index, grant) in state.viewer_grants.iter().enumerate() {
            if grant.matches(&hello.token, now) {
                found = Some(index);
            }
        }
        let index = found.ok_or(denied)?;
        state.viewer_grants.swap_remove(index);
        if state.viewers >= self.inner.config.max_viewers {
            return Err(Refusal::policy("trop de spectateurs sur cette session"));
        }
        let feed = if session.to_single_viewer.is_some() {
            // Transfert : un seul spectateur, qui prend la file sans perte.
            let inbox = lock(&session.single_inbox).take();
            Feed::Single(inbox.ok_or(Refusal::policy("un seul spectateur par transfert"))?)
        } else {
            Feed::Broadcast(session.to_viewers.subscribe())
        };
        state.viewers += 1;
        metrics::RELAY_VIEWERS_ACTIVE.inc(&[kind_name(session.kind)]);
        state.viewers_total = state.viewers_total.saturating_add(1);
        state.no_viewer_since = None;
        // Lu sous le même verrou que l'arrivée : une fin d'agent postérieure ferme la session.
        let agent_ended = state.agent_ended.clone();
        drop(state);
        Ok((session, feed, agent_ended))
    }

    /// Jambe agent sur un transport déjà établi et abstrait (messages [`Incoming`] et
    /// [`Outgoing`]) : la passerelle passe par [`Relay::serve_agent_leg`] (WebSocket) ; les tests
    /// d'autres crates y branchent un agent simulé en mémoire.
    pub async fn serve_agent_socket<S, E>(&self, socket: S, peer: IpAddr)
    where
        S: Stream<Item = Result<Incoming, E>> + Sink<Outgoing> + Unpin + Send,
        E: Display,
        <S as Sink<Outgoing>>::Error: Display,
    {
        self.run_agent_leg(socket, peer).await;
    }

    /// Jambe agent, une fois le transport établi : `RelayHello`, appariement, puis vie de la jambe.
    async fn run_agent_leg<S, E>(&self, mut socket: S, peer: IpAddr)
    where
        S: Stream<Item = Result<Incoming, E>> + Sink<Outgoing> + Unpin + Send,
        E: Display,
        <S as Sink<Outgoing>>::Error: Display,
    {
        let timeout = self.inner.config.hello_timeout;
        let attached = match leg::read_hello(&mut socket, timeout, LegRole::Agent).await {
            Ok(hello) => self.attach_agent(&hello),
            Err(refusal) => Err(refusal),
        };
        match attached {
            Ok((session, inbox)) => {
                self.run_paired_agent_leg(socket, peer, session, inbox)
                    .await
            }
            Err(refusal) => refuse_agent_leg(&mut socket, peer, refusal).await,
        }
    }

    /// Vie d'une jambe agent appariée à sa session (jeton consommé), jusqu'à sa fin.
    async fn run_paired_agent_leg<S, E>(
        &self,
        mut socket: S,
        peer: IpAddr,
        session: Arc<Session>,
        mut inbox: mpsc::Receiver<Bytes>,
    ) where
        S: Stream<Item = Result<Incoming, E>> + Sink<Outgoing> + Unpin + Send,
        E: Display,
        <S as Sink<Outgoing>>::Error: Display,
    {
        let config = &self.inner.config;
        tracing::info!(session_id = %session.id, %peer, "jambe agent jointe");
        // Récupération de fichier : le débit d'un transfert, pas celui d'un terminal ou d'un écran.
        let mut limiter = TokenBucket::new(if session.transfer.is_some() {
            config.transfer_bytes_per_sec
        } else {
            config.agent_bytes_per_sec
        });
        loop {
            tokio::select! {
                () = session.closed.cancelled() => {
                    let reason = session.close_reason();
                    end_within(&mut socket, close_code::NORMAL, &reason).await;
                    break;
                }
                frame = inbox.recv() => {
                    let Some(frame) = frame else { break };
                    match tokio::time::timeout(config.write_timeout, socket.send(Outgoing::Binary(frame))).await {
                        Ok(Ok(())) => {}
                        Ok(Err(error)) => {
                            tracing::debug!(session_id = %session.id, %error, "jambe agent perdue");
                            session.close("connexion de l'agent perdue");
                        }
                        Err(_) => {
                            // L'agent ne lit plus : la jambe est coupée sans réutiliser sa connexion
                            // (#112).
                            tracing::warn!(session_id = %session.id, "jambe agent qui ne lit plus : coupée");
                            session.close("connexion de l'agent perdue");
                            break;
                        }
                    }
                }
                message = socket.next() => match message {
                    Some(Ok(Incoming::Binary(bytes))) => {
                        limiter.acquire(bytes.len() as u64).await;
                        match leg::check_frame(session.kind, session.direction(), LegRole::Agent, &bytes) {
                            Ok(Verdict::Forward) => {
                                metrics::RELAY_BYTES.add(
                                    &[kind_name(session.kind), "agent_to_viewers"],
                                    bytes.len() as u64,
                                );
                                // Enregistrée même sans spectateur : ce qui s'affiche a eu lieu.
                                if let Some(recorder) = &session.recording {
                                    recorder.capture(Source::Agent, &bytes);
                                }
                                match agent_desktop_control(session.kind, &bytes) {
                                    Some(DesktopControl::Consent { state }) => {
                                        // Verrou relâché avant l'écriture de l'audit.
                                        let verdict = lock(&session.consent_audit).admit(state, Instant::now());
                                        match verdict {
                                            ConsentVerdict::Skip => {}
                                            ConsentVerdict::Audit => self.audit_consent(&session, state).await,
                                            ConsentVerdict::Exceeded => {
                                                // Ni écrit ni diffusé : le technicien ne voit pas
                                                // un consentement sans trace d'audit (#113).
                                                tracing::warn!(
                                                    session_id = %session.id,
                                                    agent_id = %session.agent,
                                                    "débit d'audit des consentements de l'agent dépassé : session fermée"
                                                );
                                                session.close(CONSENT_FLOOD);
                                                continue;
                                            }
                                        }
                                    }
                                    Some(DesktopControl::DesktopChanged { .. }) => {
                                        // Gardée **avant** la diffusion : un spectateur abonné
                                        // après la diffusion la trouve ici (voir
                                        // `serve_viewer_leg`).
                                        *lock(&session.desktop_shown) = Some(bytes.clone());
                                    }
                                    _ => {}
                                }
                                if let Some(single) = &session.to_single_viewer {
                                    // Transfert : rien ne se perd, l'agent attend le spectateur.
                                    tokio::select! {
                                        sent = single.send(bytes) => if sent.is_err() {
                                            session.close("spectateur parti");
                                        },
                                        () = session.closed.cancelled() => {}
                                    }
                                } else if !session.to_viewers.send(&bytes) {
                                    // Aucun spectateur en ce moment : la trame est perdue, comme
                                    // un écran que personne ne regarde.
                                    tracing::trace!(session_id = %session.id, "aucun spectateur");
                                }
                            }
                            Ok(Verdict::Close(reason)) => {
                                if !session.end_agent_leg(format!("fin côté agent : {reason}")) {
                                    end_within(&mut socket, close_code::NORMAL, "transfert terminé").await;
                                    break;
                                }
                            }
                            Err(refusal) => {
                                tracing::warn!(session_id = %session.id, reason = refusal.reason, "trame de l'agent refusée");
                                session.close(refusal.reason);
                            }
                        }
                    }
                    Some(Ok(Incoming::Other)) => {}
                    Some(Ok(Incoming::Text(_))) => {
                        session.close("trame texte inattendue de l'agent");
                    }
                    Some(Ok(Incoming::Close)) | None => {
                        if !session.end_agent_leg("connexion de l'agent fermée") {
                            break;
                        }
                    }
                    Some(Err(error)) => {
                        tracing::debug!(session_id = %session.id, %error, "jambe agent en erreur");
                        if !session.end_agent_leg("connexion de l'agent perdue") {
                            break;
                        }
                    }
                },
            }
        }
    }

    /// Fait vivre une jambe spectateur dont la requête a **déjà** passé la chaîne de l'API
    /// (jeton, organisation, liste d'IP, capacité) : `scope` est la portée du technicien.
    ///
    /// La première trame doit être un `RelayHello` de rôle `viewer` pour la session `session_id`,
    /// avec un jeton spectateur valable de cette session.
    ///
    /// Sans autorisation à échéance : réservé au spectateur interne ([`ai_viewer`]), dont l'accès
    /// est gouverné par le serveur MCP. La jambe d'un navigateur passe par
    /// [`Relay::serve_authorized_viewer_leg`].
    pub async fn serve_viewer_leg<S, E>(&self, scope: OrgScope, session_id: SessionId, socket: S)
    where
        S: Stream<Item = Result<Incoming, E>> + Sink<Outgoing> + Unpin + Send,
        E: Display,
        <S as Sink<Outgoing>>::Error: Display,
    {
        self.run_viewer_leg(scope, session_id, socket, None).await;
    }

    /// Jambe spectateur d'un navigateur : comme [`Relay::serve_viewer_leg`], avec une autorisation
    /// à échéance que le navigateur renouvelle sur la jambe ([`authority`], #99). Sans jeton neuf
    /// valable à l'échéance, ou sur un refus, la jambe est fermée.
    pub async fn serve_authorized_viewer_leg<S, E>(
        &self,
        scope: OrgScope,
        session_id: SessionId,
        socket: S,
        lease: ViewerLease,
    ) where
        S: Stream<Item = Result<Incoming, E>> + Sink<Outgoing> + Unpin + Send,
        E: Display,
        <S as Sink<Outgoing>>::Error: Display,
    {
        self.run_viewer_leg(scope, session_id, socket, Some(lease))
            .await;
    }

    async fn run_viewer_leg<S, E>(
        &self,
        scope: OrgScope,
        session_id: SessionId,
        mut socket: S,
        lease: Option<ViewerLease>,
    ) where
        S: Stream<Item = Result<Incoming, E>> + Sink<Outgoing> + Unpin + Send,
        E: Display,
        <S as Sink<Outgoing>>::Error: Display,
    {
        let config = &self.inner.config;
        let attached =
            match leg::read_hello(&mut socket, config.hello_timeout, LegRole::Viewer).await {
                Ok(hello) => self.attach_viewer(scope.org_id(), session_id, &hello),
                Err(refusal) => Err(refusal),
            };
        let (session, mut stream, agent_ended) = match attached {
            Ok(attached) => attached,
            Err(refusal) => {
                // Le motif exact reste dans le journal du serveur ; l'audit garde le refus.
                let event = AuditEvent::new("relay.denied")
                    .target("relay_session", session_id)
                    .outcome(Outcome::Denied)
                    .details(json!({ "role": "viewer", "reason": refusal.reason }));
                self.audit_logged(&scope, event).await;
                tracing::warn!(%session_id, reason = refusal.reason, "jambe spectateur refusée");
                metrics::RELAY_LEGS_REFUSED.inc(&["viewer"]);
                close_within(&mut socket, refusal.code, refusal.reason).await;
                return;
            }
        };
        let join = AuditEvent::new(audit_actions(session.kind).join)
            .target("machine", session.machine)
            .details(json!({ "session_id": session.id, "machine_id": session.machine }));
        // Échec fermé, comme l'ouverture : pas de spectateur sans trace à son nom (#28).
        if let Err(error) = self.audit(&scope, join).await {
            tracing::error!(session_id = %session.id, ?error, "arrivée du spectateur non journalisée : jambe refusée");
            metrics::RELAY_LEGS_REFUSED.inc(&["viewer"]);
            drop(stream);
            session.detach_viewer();
            close_within(
                &mut socket,
                close_code::INTERNAL,
                "journal d'audit indisponible",
            )
            .await;
            return;
        }
        let joined = Instant::now();
        tracing::info!(session_id = %session.id, "spectateur joint");

        if let Some(reason) = agent_ended {
            // Transfert que l'agent a fini avant cette arrivée : tout ce qu'il a envoyé est dans la
            // file (sa jambe ne s'arrête qu'après l'y avoir mis) ; le spectateur le reçoit, puis la
            // fin. Sous une échéance globale : un navigateur qui ne lit plus ne retient pas la file
            // (#112).
            let drain = async {
                while let Some(frame) = stream.try_recv() {
                    if socket.send(Outgoing::Binary(frame)).await.is_err() {
                        return false;
                    }
                }
                true
            };
            if matches!(
                tokio::time::timeout(config.write_timeout, drain).await,
                Ok(true)
            ) {
                end_within(&mut socket, close_code::NORMAL, &reason).await;
            }
            drop(stream);
            self.viewer_left(&scope, &session, joined).await;
            session.close(reason);
            return;
        }

        // Bureau : le flux de ce spectateur commence à une image clé, demandée à son arrivée.
        let desktop = session.kind == ChannelKind::Desktop;
        let mut awaiting_keyframe = desktop;
        if desktop {
            // Bureau affiché sur le poste, annoncé avant que ce spectateur ne soit arrivé : rejoué.
            // Lu **après** l'abonnement au flux (`attach_viewer`) : une annonce postérieure arrive
            // par le flux, derrière celle-ci, et le dernier état reçu est toujours le bon.
            if let Some(frame) = session.desktop_shown()
                && let Delivery::Lost = deliver(
                    &mut socket,
                    frame,
                    config.write_timeout,
                    std::future::pending(),
                )
                .await
            {
                drop(stream);
                self.viewer_left(&scope, &session, joined).await;
                return;
            }
            request_keyframe(&session);
        }
        let transfer = session.transfer.is_some();
        let mut bytes_limit = TokenBucket::new(if transfer {
            config.transfer_bytes_per_sec
        } else {
            config.viewer_bytes_per_sec
        });
        let mut frames_limit = TokenBucket::new(config.viewer_frames_per_sec);
        // Auteur des entrées de ce spectateur, dans l'enregistrement.
        let viewer_user: Arc<str> = Arc::from(scope.actor().id());
        // Bureau : numéros de ce spectateur (voir `numbering`).
        let mut numbers = desktop.then(ViewerSeq::default);
        // Échéance de l'autorisation du technicien (#99), repoussée par chaque jeton neuf accepté.
        let mut authorized_until = lease.as_ref().map(|lease| lease.valid_until);
        loop {
            tokio::select! {
                () = authority::revocation(lease.as_ref()) => {
                    tracing::warn!(session_id = %session.id, "jambe du spectateur coupée par le serveur");
                    self.audit_renewal(&scope, &session, "ai_session_open").await;
                    end_within(&mut socket, close_code::POLICY, authority::AUTHORIZATION_SUSPENDED_REASON).await;
                    break;
                }
                () = authority::expiry(authorized_until) => {
                    tracing::warn!(session_id = %session.id, "autorisation du spectateur expirée : jambe fermée");
                    self.audit_renewal(&scope, &session, "authorization_expired").await;
                    end_within(&mut socket, close_code::POLICY, authority::AUTHORIZATION_EXPIRED_REASON).await;
                    break;
                }
                () = session.closed.cancelled() => {
                    // Ce qui était déjà diffusé (fin du processus…) passe avant la fin, sous une
                    // échéance globale : un navigateur qui ne lit plus ne retient pas la jambe (#112).
                    let drain = async {
                        while let Some(frame) = stream.try_recv() {
                            let Some(frame) = for_viewer(numbers.as_mut(), frame) else {
                                continue;
                            };
                            if socket.send(Outgoing::Binary(frame)).await.is_err() {
                                return false;
                            }
                        }
                        true
                    };
                    if matches!(tokio::time::timeout(config.write_timeout, drain).await, Ok(true)) {
                        let reason = session.close_reason();
                        end_within(&mut socket, close_code::NORMAL, &reason).await;
                    }
                    break;
                }
                // Une fin déjà acquise (session fermée, autorisation expirée ou retirée) passe avant
                // les trames : sa branche est la seule encore prête avec la lecture du navigateur.
                frame = stream.recv(), if live(&session, authorized_until, lease.as_ref()) => match frame {
                    Ok(frame) => {
                        let keyframe = peek_keyframe(&frame);
                        if awaiting_keyframe && keyframe == Some(true) {
                            awaiting_keyframe = false;
                        }
                        let skipped = awaiting_keyframe && keyframe == Some(false);
                        if skipped {
                            continue;
                        }
                        let Some(frame) = for_viewer(numbers.as_mut(), frame) else {
                            continue;
                        };
                        // Sous délai, et interrompue par la fin de l'autorisation (#112) : un
                        // navigateur qui ne lit plus ne bloque pas la jambe dans une écriture sans
                        // fin.
                        let interrupt = ended(authorized_until, lease.as_ref());
                        match deliver(&mut socket, frame, config.write_timeout, interrupt).await {
                            Delivery::Sent | Delivery::Interrupted => {}
                            Delivery::Lost => break,
                        }
                    }
                    Err(FeedError::Lagged) if desktop => {
                        // Les images en retard sont sautées : on repart de la prochaine image clé.
                        tracing::debug!(session_id = %session.id, "spectateur de bureau en retard");
                        awaiting_keyframe = true;
                        // L'annonce du bureau affiché a pu faire partie des trames sautées : la
                        // dernière est rejouée, une plus récente suivra par le flux.
                        if let Some(frame) = session.desktop_shown() {
                            let interrupt = ended(authorized_until, lease.as_ref());
                            if let Delivery::Lost =
                                deliver(&mut socket, frame, config.write_timeout, interrupt).await
                            {
                                break;
                            }
                        }
                        request_keyframe(&session);
                    }
                    Err(FeedError::Lagged) => {
                        end_within(&mut socket, close_code::POLICY, SLOW_VIEWER_REASON).await;
                        break;
                    }
                    Err(FeedError::Closed) => break,
                },
                message = socket.next() => match message {
                    Some(Ok(Incoming::Binary(bytes))) => {
                        frames_limit.acquire(1).await;
                        bytes_limit.acquire(bytes.len() as u64).await;
                        match leg::check_frame(session.kind, session.direction(), LegRole::Viewer, &bytes) {
                            Ok(Verdict::Forward) if session.view_only && acts_on_machine(&bytes) => {
                                // Vue seule (ADR 0020) : l'entrée est écartée sans couper la jambe
                                // (un navigateur peut encore envoyer un mouvement en transit).
                                tracing::debug!(session_id = %session.id, "entrée écartée : session en vue seule");
                            }
                            Ok(Verdict::Forward) => {
                                if is_input(session.kind, &bytes) {
                                    lock(&session.state).last_input = Instant::now();
                                }
                                metrics::RELAY_BYTES.add(
                                    &[kind_name(session.kind), "viewers_to_agent"],
                                    bytes.len() as u64,
                                );
                                if let Some(recorder) = &session.recording
                                    && !recorder.capture_input(&viewer_user, &bytes)
                                {
                                    // Plafond des saisies enregistrées : cette saisie ne part pas,
                                    // la session se ferme (#51).
                                    tracing::warn!(session_id = %session.id, "plafond des saisies enregistrées atteint : session fermée");
                                    session.close(INPUT_LIMIT_REASON);
                                    continue;
                                }
                                if !to_agent(&session, numbers.as_mut(), bytes).await {
                                    break;
                                }
                            }
                            Ok(Verdict::Close(_)) => session.close("fermée par un spectateur"),
                            Err(refusal) => {
                                end_within(&mut socket, refusal.code, refusal.reason).await;
                                break;
                            }
                        }
                    }
                    Some(Ok(Incoming::Other)) => {}
                    Some(Ok(Incoming::Text(text))) => {
                        // Seule trame texte admise après le `RelayHello` : le renouvellement de
                        // l'autorisation d'une jambe de navigateur (#99).
                        frames_limit.acquire(1).await;
                        bytes_limit.acquire(text.len() as u64).await;
                        let token = lease.as_ref().zip(authority::renewal_token(&text));
                        let Some((lease, token)) = token else {
                            let refusal = Refusal::protocol("trame texte inattendue");
                            end_within(&mut socket, refusal.code, refusal.reason).await;
                            break;
                        };
                        match lease.authority.renew(&token).await {
                            Ok(until) => {
                                authorized_until = authorized_until.max(Some(until));
                            }
                            Err(denied) => {
                                tracing::warn!(session_id = %session.id, reason = denied.0, "renouvellement du spectateur refusé : jambe fermée");
                                self.audit_renewal(&scope, &session, denied.0).await;
                                end_within(&mut socket, close_code::POLICY, authority::AUTHORIZATION_REVOKED_REASON).await;
                                break;
                            }
                        }
                    }
                    Some(Ok(Incoming::Close)) | None | Some(Err(_)) => break,
                },
            }
        }
        // La file du spectateur est rendue avant l'audit de son départ (#112).
        drop(stream);
        self.viewer_left(&scope, &session, joined).await;
        if transfer {
            // Sans son spectateur, un transfert n'a plus de destination ni de source : l'agent est
            // interrompu (il garde son fichier temporaire pour une reprise).
            session.close("spectateur parti");
        }
    }

    /// Fin d'une jambe spectateur dont l'autorisation a expiré ou dont le renouvellement est refusé
    /// (#99) : journalisée au nom du technicien, au mieux (la jambe est fermée de toute façon).
    async fn audit_renewal(&self, scope: &OrgScope, session: &Session, reason: &'static str) {
        let event = AuditEvent::new("relay.denied")
            .target("relay_session", session.id)
            .outcome(Outcome::Denied)
            .details(json!({
                "role": "viewer",
                "phase": "renewal",
                "reason": reason,
                "machine_id": session.machine,
            }));
        self.audit_logged(scope, event).await;
        metrics::RELAY_LEGS_REFUSED.inc(&["viewer"]);
    }

    /// Départ d'un spectateur : compté, puis journalisé à son nom avec la durée de sa présence
    /// (`*.leave`, #28). Au mieux : un départ a eu lieu, l'audit ne peut plus l'empêcher.
    async fn viewer_left(&self, scope: &OrgScope, session: &Session, joined: Instant) {
        session.detach_viewer();
        let duration_ms = u64::try_from(joined.elapsed().as_millis()).unwrap_or(u64::MAX);
        let leave = AuditEvent::new(audit_actions(session.kind).leave)
            .target("machine", session.machine)
            .details(json!({
                "session_id": session.id,
                "machine_id": session.machine,
                "duration_ms": duration_ms,
            }));
        self.audit_logged(scope, leave).await;
        tracing::info!(session_id = %session.id, duration_ms, "spectateur parti");
    }
}

/// Motif de fermeture d'une session qui a atteint sa durée maximale (#99).
pub const MAX_DURATION_REASON: &str = "durée maximale de session atteinte";
/// Motif de fermeture d'une session terminal ou bureau sans saisie depuis le délai d'inactivité
/// (#99).
pub const IDLE_REASON: &str = "session inactive : aucune saisie dans le délai";

/// Motif de fermeture d'une session terminal dont les saisies enregistrées ont atteint leur plafond.
const INPUT_LIMIT_REASON: &str = "plafond des saisies enregistrées atteint";

/// Motif de fin d'un spectateur de terminal en retard, dont la file a débordé.
const SLOW_VIEWER_REASON: &str = "spectateur trop lent : reconnectez-vous";

/// Délai accordé aux trames de fin d'une jambe (#112) : une jambe qui ne lit plus ne retient pas
/// sa tâche.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// Envoie la trame `Close` du relais puis la fermeture WebSocket, sous [`CLOSE_TIMEOUT`].
async fn end_within<S>(socket: &mut S, code: u16, reason: &str)
where
    S: Sink<Outgoing> + Unpin,
    S::Error: Display,
{
    if tokio::time::timeout(CLOSE_TIMEOUT, leg::end(socket, code, reason))
        .await
        .is_err()
    {
        tracing::debug!("trames de fin non remises dans le délai");
    }
}

/// Envoie la fermeture WebSocket, sous [`CLOSE_TIMEOUT`].
async fn close_within<S>(socket: &mut S, code: u16, reason: &str)
where
    S: Sink<Outgoing> + Unpin,
    S::Error: Display,
{
    if tokio::time::timeout(CLOSE_TIMEOUT, leg::close(socket, code, reason))
        .await
        .is_err()
    {
        tracing::debug!("fermeture non remise dans le délai");
    }
}

/// Issue d'une écriture vers un spectateur ([`deliver`]).
enum Delivery {
    Sent,
    /// Connexion perdue, ou spectateur qui ne lit plus dans le délai : la jambe est coupée, sans
    /// réutiliser sa connexion.
    Lost,
    /// L'autorisation a pris fin pendant l'écriture : la boucle de la jambe la traite.
    Interrupted,
}

/// Écrit une trame vers un spectateur sous délai (#112), en course avec `interrupt`.
async fn deliver<S>(
    socket: &mut S,
    frame: Bytes,
    limit: Duration,
    interrupt: impl Future<Output = ()>,
) -> Delivery
where
    S: Sink<Outgoing> + Unpin,
{
    tokio::select! {
        () = interrupt => Delivery::Interrupted,
        sent = tokio::time::timeout(limit, socket.send(Outgoing::Binary(frame))) => match sent {
            Ok(Ok(())) => Delivery::Sent,
            Ok(Err(_)) => Delivery::Lost,
            Err(_) => {
                tracing::warn!("spectateur qui ne lit plus dans le délai : jambe coupée");
                Delivery::Lost
            }
        },
    }
}

/// Se termine quand l'autorisation de la jambe spectateur expire ou est retirée par le serveur :
/// l'écriture en cours est abandonnée, la jambe est fermée.
///
/// La fermeture de la session n'interrompt pas une écriture : la trame en cours (sortie finale,
/// `done` d'un transfert…) passe avant celles que vide la fin, dans l'ordre. L'écriture reste bornée
/// par le délai d'écriture.
async fn ended(until: Option<Instant>, lease: Option<&ViewerLease>) {
    tokio::select! {
        () = authority::expiry(until) => {}
        () = authority::revocation(lease) => {}
    }
}

/// Aucune fin n'est encore acquise ([`ended`]).
fn live(session: &Session, until: Option<Instant>, lease: Option<&ViewerLease>) -> bool {
    !session.closed.is_cancelled()
        && until.is_none_or(|until| Instant::now() < until)
        && lease.is_none_or(|lease| !lease.revoked.is_cancelled())
}

/// Met en file vers l'agent une trame admise d'un spectateur ; `false` si l'agent n'est plus là.
///
/// Bureau (`numbers`) : une entrée ou un `ping` part avec un numéro de session à la place de celui
/// du spectateur ; ce numéro est attribué **sous le verrou** de la session, une place dans la file
/// déjà réservée, pour que l'agent reçoive les entrées dans l'ordre de leurs numéros.
async fn to_agent(session: &Session, numbers: Option<&mut ViewerSeq>, bytes: Bytes) -> bool {
    let permit = tokio::select! {
        permit = session.to_agent.reserve() => match permit {
            Ok(permit) => permit,
            Err(_) => return false,
        },
        () = session.closed.cancelled() => return true,
    };
    let (Some(numbers), Some(mut control)) = (numbers, numbered_control(session.kind, &bytes))
    else {
        permit.send(bytes);
        return true;
    };
    let Some((kind, seq)) = control.seq_mut() else {
        permit.send(bytes);
        return true;
    };
    let mut order = lock(&session.input_order);
    let global = order.take();
    let own = std::mem::replace(seq, global);
    match control.to_json() {
        Ok(json) => {
            permit.send(Bytes::from(RelayFrame::Control(json).encode()));
            drop(order);
            numbers.sent(kind, global, own);
        }
        Err(error) => {
            tracing::warn!(session_id = %session.id, %error, "entrée du spectateur non réencodée");
        }
    }
    true
}

/// Contrôle de bureau d'un spectateur qui **agit sur le poste** (clavier, pointeur, molette, actions
/// et texte d'un téléphone, Ctrl+Alt+Suppr, presse-papiers) : refusé en vue seule (ADR 0020). Le
/// choix de l'écran, la qualité, l'image clé, le `ping` et le message à l'utilisateur restent permis.
/// Trame déjà admise par [`leg::check_frame`] ; une trame illisible ici n'est pas une entrée.
fn acts_on_machine(bytes: &[u8]) -> bool {
    if bytes.first() != Some(&CONTROL_TAG) {
        return false;
    }
    let Ok(RelayFrame::Control(json)) = RelayFrame::decode(bytes) else {
        return false;
    };
    let Ok(control) = DesktopControl::parse_from(&json, LegRole::Viewer) else {
        return false;
    };
    match control {
        DesktopControl::Key { .. }
        | DesktopControl::PointerMove { .. }
        | DesktopControl::PointerButton { .. }
        | DesktopControl::Wheel { .. }
        | DesktopControl::ReleaseAll
        | DesktopControl::SecureAttention
        | DesktopControl::MobileAction { .. }
        | DesktopControl::TypeText { .. }
        | DesktopControl::Clipboard { .. } => true,
        DesktopControl::SelectScreen { .. }
        | DesktopControl::Quality { .. }
        | DesktopControl::RequestKeyframe
        | DesktopControl::Ping { .. }
        | DesktopControl::OperatorMessage { .. }
        | DesktopControl::RequestAccessibility
        | DesktopControl::Screens { .. }
        | DesktopControl::Encoder { .. }
        | DesktopControl::DesktopChanged { .. }
        | DesktopControl::Stats { .. }
        | DesktopControl::Pong { .. }
        | DesktopControl::Consent { .. }
        | DesktopControl::ControlPaused { .. }
        | DesktopControl::ControlAvailable { .. }
        | DesktopControl::SecureAttentionUnavailable => false,
    }
}

/// Saisie d'un spectateur, pour le délai d'inactivité (#99) : données du terminal (frappes), ou
/// entrée du bureau qui agit sur le poste ([`acts_on_machine`]). Un redimensionnement, un `ping` ou
/// un changement de qualité ne gardent pas une session ouverte. Trame déjà admise.
fn is_input(kind: ChannelKind, bytes: &[u8]) -> bool {
    match kind {
        ChannelKind::Terminal => bytes.first() == Some(&DATA_TAG),
        ChannelKind::Desktop => acts_on_machine(bytes),
        ChannelKind::Files => false,
    }
}

/// Contrôle de bureau porteur d'un numéro (entrée, `ping`), lu d'une trame déjà admise.
fn numbered_control(kind: ChannelKind, bytes: &[u8]) -> Option<DesktopControl> {
    if kind != ChannelKind::Desktop || bytes.first() != Some(&CONTROL_TAG) {
        return None;
    }
    let Ok(RelayFrame::Control(json)) = RelayFrame::decode(bytes) else {
        return None;
    };
    let mut control = DesktopControl::parse_from(&json, LegRole::Viewer).ok()?;
    control.seq_mut()?;
    Some(control)
}

/// Trame de l'agent telle que la reçoit un spectateur. Bureau (`numbers`) : l'en-tête des images
/// porte la dernière entrée appliquée **de ce spectateur**, et un `pong` n'est remis qu'au
/// spectateur du `ping`, avec son numéro (`None` : la trame n'est pas pour lui).
fn for_viewer(numbers: Option<&mut ViewerSeq>, frame: Bytes) -> Option<Bytes> {
    let Some(numbers) = numbers else {
        return Some(frame);
    };
    if let Some(applied) = peek_input_seq(&frame) {
        let own = numbers.shown(applied);
        if own == applied {
            return Some(frame);
        }
        // Chaque spectateur a son en-tête : copie de l'image (l'agent n'a encodé qu'une fois).
        let mut copy = frame.to_vec();
        set_input_seq(&mut copy, own);
        return Some(Bytes::from(copy));
    }
    if frame.first() != Some(&CONTROL_TAG) {
        return Some(frame);
    }
    let Ok(RelayFrame::Control(json)) = RelayFrame::decode(&frame) else {
        return Some(frame);
    };
    let Ok(DesktopControl::Pong { seq }) = DesktopControl::parse_from(&json, LegRole::Agent) else {
        return Some(frame);
    };
    let own = numbers.pong(seq)?;
    match (DesktopControl::Pong { seq: own }).to_json() {
        Ok(json) => Some(Bytes::from(RelayFrame::Control(json).encode())),
        Err(error) => {
            tracing::warn!(%error, "pong non réencodé");
            None
        }
    }
}

/// Demande une image clé à l'agent d'une session de bureau (spectateur qui arrive ou en retard).
/// La file vers l'agent pleine, la demande est abandonnée : l'agent est déjà submergé d'entrées,
/// et le spectateur en redemandera une.
fn request_keyframe(session: &Session) {
    let json = match DesktopControl::RequestKeyframe.to_json() {
        Ok(json) => json,
        Err(error) => {
            tracing::warn!(session_id = %session.id, %error, "demande d'image clé non encodée");
            return;
        }
    };
    let frame = RelayFrame::Control(json).encode();
    if session.to_agent.try_send(Bytes::from(frame)).is_err() {
        tracing::debug!(session_id = %session.id, "demande d'image clé non remise");
    }
}

/// Contrôle de bureau porté par une trame déjà admise de la jambe agent (consentement redemandé,
/// changement de bureau…) ; `None` pour une image ou une autre nature de session.
fn agent_desktop_control(kind: ChannelKind, bytes: &[u8]) -> Option<DesktopControl> {
    // Les images (la quasi-totalité des trames) ne sont pas décodées : l'étiquette de la trame dit
    // sans copie si c'est un contrôle.
    if kind != ChannelKind::Desktop || bytes.first() != Some(&CONTROL_TAG) {
        return None;
    }
    let Ok(RelayFrame::Control(json)) = RelayFrame::decode(bytes) else {
        return None;
    };
    DesktopControl::parse_from(&json, LegRole::Agent).ok()
}

/// Étiquette d'un refus de canal (voir [`refusal_reason`]).
fn refusal_label(reason: &ChannelRefusal) -> String {
    let value = serde_json::to_value(reason).ok();
    let field = |name: &str| {
        value
            .as_ref()
            .and_then(|value| value.get(name))
            .and_then(|field| field.as_str())
            .map(str::to_owned)
    };
    let label = field("reason").unwrap_or_else(|| "inconnu".to_owned());
    match reason {
        ChannelRefusal::DisplayUnavailable { .. } => {
            let cause = field("cause").unwrap_or_else(|| "other".to_owned());
            format!("{label} ({cause})")
        }
        _ => label,
    }
}

/// Retient l'issue d'un transfert portée par `message` ; rend le motif de fin de session.
fn record_outcome(session: &Session, message: &AgentMessage) -> Option<String> {
    let transfer = session.transfer.as_ref()?;
    let outcome: TransferOutcome =
        files::outcome_of(message, transfer.spec.transfer_id, session.id)?;
    // Un refus de l'ordre (`Error` corrélé au seul `transfer_id`) précède toute jambe : une fois
    // l'agent joint, il vise une autre demande du même transfert (reprise), pas cette session.
    if matches!(outcome, TransferOutcome::AgentError(_)) && lock(&session.state).agent_attached {
        return None;
    }
    Some(transfer.record(outcome))
}

/// Fin de session signalée par l'agent sur son canal de contrôle.
///
/// Format stable du motif d'un refus, lu par la console dans la trame de fin du relais :
/// `refusée par l'agent : <motif>`, où `<motif>` est l'étiquette du refus (`consent_denied`,
/// `wayland_session`…) ; pour `display_unavailable`, suivie de ` (<cause>)`
/// (`display_unavailable (authorization_refused)`…, causes de `DisplayFailure`). Le détail libre de
/// l'agent n'y figure pas : il reste dans l'audit `channel.refused`.
fn refusal_reason(message: &AgentMessage, session_id: SessionId) -> Option<String> {
    match message {
        AgentMessage::ChannelRefused {
            session_id: refused,
            reason,
        } if *refused == session_id => {
            Some(format!("refusée par l'agent : {}", refusal_label(reason)))
        }
        AgentMessage::Error {
            correlation: Correlation::Session(failed),
            error,
        } if *failed == session_id => Some(format!("erreur de l'agent : {}", error.message)),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
