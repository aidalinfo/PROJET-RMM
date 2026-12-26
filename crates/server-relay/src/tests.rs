//! Tests du relais sans base ni réseau : passerelle et journal d'audit en mémoire, jambes simulées
//! par des canaux. Les tests de bout en bout (vrai agent Linux, vraie passerelle, vraie API) sont
//! dans `crates/server/tests/terminal_e2e.rs`.

use std::collections::HashSet;
use std::pin::Pin;
use std::sync::Mutex;
use std::task::{Context, Poll};

use rmm_protocol::command::{ExecContext, Shell};
use rmm_protocol::messages::ChannelRefusal;
use rmm_protocol::relay::{RELAY_PROTOCOL_VERSION, RelayFrame, TerminalControl, TerminalParams};
use rmm_server_core::hub::ReplyFuture;
use rmm_server_core::repo::terminal_recordings::{NewTerminalRecording, RecordingProgress};
use rmm_server_core::{AuditEvent, UserId};

use super::*;

const STEP: Duration = Duration::from_secs(5);

// ---------------------------------------------------------------- doublures

#[derive(Default)]
struct MemoryAudit {
    events: Mutex<Vec<(OrgId, String, AuditEvent)>>,
    /// Actions dont l'écriture échoue (journal indisponible).
    failing: Mutex<HashSet<String>>,
}

impl MemoryAudit {
    fn actions(&self) -> Vec<String> {
        lock(&self.events)
            .iter()
            .map(|(_, _, event)| event.action.to_owned())
            .collect()
    }

    fn find(&self, action: &str) -> Vec<(OrgId, String, AuditEvent)> {
        lock(&self.events)
            .iter()
            .filter(|(_, _, event)| event.action == action)
            .cloned()
            .collect()
    }
}

impl AuditSink for MemoryAudit {
    fn record<'a>(
        &'a self,
        scope: &'a OrgScope,
        event: AuditEvent,
    ) -> Pin<Box<dyn Future<Output = rmm_server_core::Result<()>> + Send + 'a>> {
        if lock(&self.failing).contains(event.action) {
            return Box::pin(async {
                Err(rmm_server_core::Error::Invalid(
                    "journal indisponible".into(),
                ))
            });
        }
        let actor = format!("{:?}", scope.actor());
        lock(&self.events).push((scope.org_id().clone(), actor, event));
        Box::pin(async { Ok(()) })
    }
}

/// Stockage des enregistrements en mémoire. Réglage coupé par organisation (`disabled`), lots lents
/// (`append_delay`) ou en échec (`fail_appends`) pour les tests de dégradation.
/// Lot écrit : session, numéro, contenu, compteurs.
type StoredChunk = (SessionId, u32, Vec<u8>, RecordingProgress);

#[derive(Default)]
struct MemoryRecordings {
    disabled: Mutex<HashSet<String>>,
    append_delay: Mutex<Option<Duration>>,
    fail_appends: std::sync::atomic::AtomicBool,
    created: Mutex<Vec<(OrgId, String, NewTerminalRecording)>>,
    chunks: Mutex<Vec<StoredChunk>>,
    closed: Mutex<Vec<(SessionId, RecordingProgress)>>,
}

impl MemoryRecordings {
    fn disable(&self, org: &str) {
        lock(&self.disabled).insert(org.to_owned());
    }

    fn chunks_of(&self, id: SessionId) -> Vec<(u32, Vec<u8>, RecordingProgress)> {
        lock(&self.chunks)
            .iter()
            .filter(|(session, ..)| *session == id)
            .map(|(_, seq, data, progress)| (*seq, data.clone(), *progress))
            .collect()
    }

    /// Événements de l'enregistrement, lots concaténés dans l'ordre.
    fn events(&self, id: SessionId) -> Vec<serde_json::Value> {
        let mut chunks = self.chunks_of(id);
        chunks.sort_by_key(|(seq, ..)| *seq);
        chunks
            .iter()
            .flat_map(|(_, data, _)| data.split(|b| *b == b'\n').filter(|l| !l.is_empty()))
            .map(|line| serde_json::from_slice(line).expect("ligne JSON"))
            .collect()
    }

    fn closed(&self, id: SessionId) -> Option<RecordingProgress> {
        lock(&self.closed)
            .iter()
            .find(|(session, _)| *session == id)
            .map(|(_, progress)| *progress)
    }
}

/// Octets d'un événement `o` ou `i` (base64).
fn event_bytes(event: &serde_json::Value) -> Vec<u8> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(event[2].as_str().expect("base64"))
        .expect("base64 valide")
}

impl RecordingStore for MemoryRecordings {
    fn recording_enabled<'a>(
        &'a self,
        scope: &'a OrgScope,
    ) -> Pin<Box<dyn Future<Output = rmm_server_core::Result<bool>> + Send + 'a>> {
        let enabled = !lock(&self.disabled).contains(scope.org_id().as_str());
        Box::pin(async move { Ok(enabled) })
    }

    fn create_recording<'a>(
        &'a self,
        scope: &'a OrgScope,
        recording: &'a NewTerminalRecording,
    ) -> Pin<Box<dyn Future<Output = rmm_server_core::Result<()>> + Send + 'a>> {
        lock(&self.created).push((
            scope.org_id().clone(),
            scope.actor().id(),
            recording.clone(),
        ));
        Box::pin(async { Ok(()) })
    }

    fn append_chunk<'a>(
        &'a self,
        _scope: &'a OrgScope,
        id: SessionId,
        seq: u32,
        data: &'a [u8],
        progress: RecordingProgress,
    ) -> Pin<Box<dyn Future<Output = rmm_server_core::Result<()>> + Send + 'a>> {
        let delay = *lock(&self.append_delay);
        Box::pin(async move {
            if let Some(delay) = delay {
                tokio::time::sleep(delay).await;
            }
            if self.fail_appends.load(std::sync::atomic::Ordering::Acquire) {
                return Err(rmm_server_core::Error::Invalid("base indisponible".into()));
            }
            lock(&self.chunks).push((id, seq, data.to_vec(), progress));
            Ok(())
        })
    }

    fn close_recording<'a>(
        &'a self,
        _scope: &'a OrgScope,
        id: SessionId,
        progress: RecordingProgress,
    ) -> Pin<Box<dyn Future<Output = rmm_server_core::Result<()>> + Send + 'a>> {
        lock(&self.closed).push((id, progress));
        Box::pin(async { Ok(()) })
    }
}

struct FakeHub {
    online: Mutex<HashSet<AgentId>>,
    sent: Mutex<Vec<(AgentId, ServerMessage)>>,
    events: broadcast::Sender<AgentEvent>,
}

impl FakeHub {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            online: Mutex::new(HashSet::new()),
            sent: Mutex::new(Vec::new()),
            events: broadcast::channel(64).0,
        })
    }

    fn sent(&self) -> Vec<ServerMessage> {
        lock(&self.sent).iter().map(|(_, m)| m.clone()).collect()
    }

    /// Ordre `OpenChannel` reçu pour la session.
    fn open_order(&self, session_id: SessionId) -> RelayOpen {
        self.sent()
            .into_iter()
            .find_map(|message| match message {
                ServerMessage::OpenChannel { relay, .. } if relay.session_id == session_id => {
                    Some(relay)
                }
                _ => None,
            })
            .expect("OpenChannel envoyé à l'agent")
    }

    fn closed(&self, session_id: SessionId) -> bool {
        self.sent().iter().any(|message| {
            matches!(message, ServerMessage::CloseChannel { session_id: s } if *s == session_id)
        })
    }
}

impl AgentHub for FakeHub {
    fn is_online(&self, agent: &AgentId) -> bool {
        lock(&self.online).contains(agent)
    }

    fn send(&self, agent: &AgentId, message: ServerMessage) -> Result<(), DispatchError> {
        if !self.is_online(agent) {
            return Err(DispatchError::Offline);
        }
        lock(&self.sent).push((*agent, message));
        Ok(())
    }

    fn request(
        &self,
        _agent: &AgentId,
        _message: ServerMessage,
        _timeout: Duration,
    ) -> ReplyFuture<'_> {
        Box::pin(async { Err(DispatchError::NotARequest) })
    }

    fn subscribe(&self) -> broadcast::Receiver<AgentEvent> {
        self.events.subscribe()
    }
}

/// Jambe simulée : ce que le test envoie, ce que le relais renvoie.
struct TestSocket {
    rx: mpsc::UnboundedReceiver<Incoming>,
    tx: mpsc::UnboundedSender<Outgoing>,
}

impl Stream for TestSocket {
    type Item = Result<Incoming, String>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.rx.poll_recv(cx).map(|message| message.map(Ok))
    }
}

impl Sink<Outgoing> for TestSocket {
    type Error = String;

    fn poll_ready(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Result<(), String>> {
        Poll::Ready(Ok(()))
    }

    fn start_send(self: Pin<&mut Self>, item: Outgoing) -> Result<(), String> {
        self.tx.send(item).map_err(|_| "jambe fermée".to_owned())
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Result<(), String>> {
        Poll::Ready(Ok(()))
    }

    fn poll_close(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Result<(), String>> {
        Poll::Ready(Ok(()))
    }
}

/// Extrémité du test d'une jambe.
struct Peer {
    tx: mpsc::UnboundedSender<Incoming>,
    rx: mpsc::UnboundedReceiver<Outgoing>,
    task: tokio::task::JoinHandle<()>,
}

impl Peer {
    fn hello(&self, session_id: SessionId, role: LegRole, token: &str) {
        let hello = RelayHello {
            relay_protocol_version: RELAY_PROTOCOL_VERSION,
            session_id,
            role,
            token: token.to_owned(),
        };
        self.send_text(serde_json::to_string(&hello).expect("json"));
    }

    fn send_text(&self, text: String) {
        self.tx.send(Incoming::Text(text)).expect("jambe ouverte");
    }

    /// Envoie une trame si la jambe est encore ouverte ; `false` sinon.
    fn try_send(&self, frame: RelayFrame) -> bool {
        self.tx
            .send(Incoming::Binary(Bytes::from(frame.encode())))
            .is_ok()
    }

    fn send(&self, frame: RelayFrame) {
        self.tx
            .send(Incoming::Binary(Bytes::from(frame.encode())))
            .expect("jambe ouverte");
    }

    fn control(&self, control: &TerminalControl) {
        self.send(RelayFrame::Control(
            serde_json::to_vec(control).expect("json"),
        ));
    }

    async fn next(&mut self) -> Outgoing {
        tokio::time::timeout(STEP, self.rx.recv())
            .await
            .expect("message du relais dans le délai")
            .expect("jambe encore ouverte")
    }

    async fn frame(&mut self) -> RelayFrame {
        match self.next().await {
            Outgoing::Binary(bytes) => RelayFrame::decode(&bytes).expect("trame"),
            other => panic!("trame attendue, reçu {other:?}"),
        }
    }

    /// Attend la fermeture WebSocket et rend son code.
    async fn closed(&mut self) -> (u16, String) {
        loop {
            if let Outgoing::Close { code, reason } = self.next().await {
                return (code, reason);
            }
        }
    }

    async fn ends(self) {
        tokio::time::timeout(STEP, self.task)
            .await
            .expect("fin de la jambe dans le délai")
            .expect("tâche de la jambe");
    }
}

fn socket() -> (
    TestSocket,
    mpsc::UnboundedSender<Incoming>,
    mpsc::UnboundedReceiver<Outgoing>,
) {
    let (in_tx, in_rx) = mpsc::unbounded_channel();
    let (out_tx, out_rx) = mpsc::unbounded_channel();
    (
        TestSocket {
            rx: in_rx,
            tx: out_tx,
        },
        in_tx,
        out_rx,
    )
}

struct Fixture {
    relay: Relay,
    hub: Arc<FakeHub>,
    audit: Arc<MemoryAudit>,
    recordings: Arc<MemoryRecordings>,
    agent: AgentId,
    machine: MachineId,
    scope: OrgScope,
}

fn config() -> RelayConfig {
    RelayConfig {
        hello_timeout: Duration::from_secs(2),
        agent_attach_timeout: Duration::from_secs(2),
        viewer_grace: Duration::from_secs(2),
        ..RelayConfig::default()
    }
}

fn org(name: &str) -> OrgId {
    OrgId::new(name).expect("org")
}

fn technician(org: &OrgId, user: &str) -> OrgScope {
    OrgScope::from_verified_claims(
        org.clone(),
        UserId::new(user).expect("user"),
        rmm_server_core::OrgRole::Technician,
    )
}

fn fixture_with(config: RelayConfig) -> Fixture {
    fixture_recording(config, Arc::new(MemoryRecordings::default()))
}

fn fixture_recording(config: RelayConfig, recordings: Arc<MemoryRecordings>) -> Fixture {
    let hub = FakeHub::new();
    let audit = Arc::new(MemoryAudit::default());
    let relay = Relay::new(audit.clone(), recordings.clone(), hub.clone(), config).expect("relais");
    let agent = AgentId::from_public_key(&[7; 32]);
    lock(&hub.online).insert(agent);
    Fixture {
        relay,
        hub,
        audit,
        recordings,
        agent,
        machine: "6f9619ff-8b86-d011-b42d-00c04fc964ff"
            .parse()
            .expect("machine"),
        scope: technician(&org("org_a"), "usr_a"),
    }
}

fn fixture() -> Fixture {
    fixture_with(config())
}

fn terminal() -> ChannelParams {
    ChannelParams::Terminal(TerminalParams {
        shell: Shell::Bash,
        context: ExecContext::System,
        cols: 80,
        rows: 24,
        operator_name: "tech@exemple.fr".into(),
    })
}

impl Fixture {
    async fn open(&self) -> ViewerGrant {
        self.relay
            .open_session(&self.scope, self.machine, self.agent, terminal())
            .await
            .expect("session ouverte")
    }

    fn agent_leg(&self) -> Peer {
        let (socket, tx, rx) = socket();
        let relay = self.relay.clone();
        let task = tokio::spawn(async move {
            relay
                .run_agent_leg(socket, "198.51.100.7".parse().expect("ip"))
                .await;
        });
        Peer { tx, rx, task }
    }

    fn viewer_leg(&self, scope: &OrgScope, session_id: SessionId) -> Peer {
        let (socket, tx, rx) = socket();
        let relay = self.relay.clone();
        let scope = scope.clone();
        let task = tokio::spawn(async move {
            relay.serve_viewer_leg(scope, session_id, socket).await;
        });
        Peer { tx, rx, task }
    }

    /// Ouvre une session, raccorde l'agent et un spectateur.
    async fn connected(&self) -> (SessionId, Peer, Peer) {
        let grant = self.open().await;
        let id = grant.session_id;
        let order = self.hub.open_order(id);
        let agent = self.agent_leg();
        agent.hello(id, LegRole::Agent, &order.token);
        let viewer = self.viewer_leg(&self.scope, id);
        viewer.hello(id, LegRole::Viewer, grant.token.expose());
        self.wait(id, |s| s.agent_attached && s.viewers == 1).await;
        (id, agent, viewer)
    }

    async fn wait(&self, id: SessionId, condition: impl Fn(SessionStatus) -> bool) {
        let org = self.scope.org_id().clone();
        let waited = tokio::time::timeout(STEP, async {
            while !self.relay.status(&org, id).is_some_and(&condition) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(waited.is_ok(), "état de session attendu");
    }

    async fn gone(&self, id: SessionId) {
        let waited = tokio::time::timeout(STEP, async {
            while self.relay.session_count() > 0 || !self.hub.closed(id) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(waited.is_ok(), "session retirée et agent prévenu");
        // L'audit de fin suit le retrait.
        let waited = tokio::time::timeout(STEP, async {
            while self.audit.find("terminal.close").is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(waited.is_ok(), "fin de session journalisée");
    }
}

fn data(frame: RelayFrame) -> Vec<u8> {
    match frame {
        RelayFrame::Data(bytes) => bytes,
        other => panic!("données attendues, reçu {other:?}"),
    }
}

// ---------------------------------------------------------------- tests

#[tokio::test]
async fn une_session_relaie_dans_les_deux_sens_puis_se_termine_proprement() {
    let fx = fixture();
    let (id, mut agent, mut viewer) = fx.connected().await;

    let order = fx.hub.open_order(id);
    assert_eq!(order.kind, ChannelKind::Terminal);
    assert_eq!(order.url, AGENT_LEG_PATH);

    agent.send(RelayFrame::Data(b"PS C:\\> ".to_vec()));
    assert_eq!(data(viewer.frame().await), b"PS C:\\> ");

    viewer.send(RelayFrame::Data(b"Read-Host\r".to_vec()));
    assert_eq!(data(agent.frame().await), b"Read-Host\r");
    viewer.control(&TerminalControl::Resize {
        cols: 132,
        rows: 50,
    });
    assert_eq!(
        agent.frame().await,
        RelayFrame::Control(
            serde_json::to_vec(&TerminalControl::Resize {
                cols: 132,
                rows: 50
            })
            .expect("json")
        )
    );

    agent.control(&TerminalControl::Exited { exit_code: Some(0) });
    agent.send(RelayFrame::Close("processus terminé".into()));
    let exited = viewer.frame().await;
    assert_eq!(
        exited,
        RelayFrame::Control(
            serde_json::to_vec(&TerminalControl::Exited { exit_code: Some(0) }).expect("json")
        )
    );
    assert!(
        matches!(viewer.frame().await, RelayFrame::Close(reason) if reason.contains("processus terminé"))
    );
    assert_eq!(viewer.closed().await.0, close_code::NORMAL);
    assert_eq!(agent.closed().await.0, close_code::NORMAL);
    fx.gone(id).await;
    agent.ends().await;
    viewer.ends().await;

    // Le départ du spectateur et la fin de session se croisent : l'ordre entre eux n'est pas fixé.
    let mut actions = fx.audit.actions();
    actions.sort();
    assert_eq!(
        actions,
        [
            "terminal.close",
            "terminal.join",
            "terminal.leave",
            "terminal.open"
        ]
    );
    let (org, actor, close) = fx.audit.find("terminal.close").remove(0);
    assert_eq!(org.as_str(), "org_a");
    assert!(
        actor.contains("usr_a"),
        "fin journalisée au nom de l'ouvreur : {actor}"
    );
    assert_eq!(
        close.target_id.as_deref(),
        Some(fx.machine.to_string().as_str())
    );
    assert!(close.details["duration_ms"].is_u64());
    assert_eq!(close.details["viewers_total"], 1);
    let open = fx.audit.find("terminal.open").remove(0).2;
    assert_eq!(open.details["params"]["context"], "system");
    assert_eq!(open.details["params"]["shell"], "bash");
}

#[tokio::test]
async fn deux_spectateurs_recoivent_le_meme_flux_unique_et_leurs_entrees_sont_fusionnees() {
    let fx = fixture();
    let (id, mut agent, mut first) = fx.connected().await;
    let grant = fx.relay.grant_viewer(&fx.scope, id).expect("second jeton");
    let other_user = technician(fx.scope.org_id(), "usr_b");
    let mut second = fx.viewer_leg(&other_user, id);
    second.hello(id, LegRole::Viewer, grant.token.expose());
    fx.wait(id, |s| s.viewers == 2).await;

    for chunk in [&b"un"[..], b"deux", b"trois"] {
        agent.send(RelayFrame::Data(chunk.to_vec()));
    }
    for viewer in [&mut first, &mut second] {
        for chunk in [&b"un"[..], b"deux", b"trois"] {
            assert_eq!(data(viewer.frame().await), chunk);
        }
    }

    first.send(RelayFrame::Data(b"a".to_vec()));
    second.send(RelayFrame::Data(b"b".to_vec()));
    let mut received = vec![data(agent.frame().await), data(agent.frame().await)];
    received.sort();
    assert_eq!(received, [b"a".to_vec(), b"b".to_vec()]);

    // Un spectateur qui part ne ferme pas la session.
    first.tx.send(Incoming::Close).expect("jambe");
    first.ends().await;
    fx.wait(id, |s| s.viewers == 1).await;
    agent.send(RelayFrame::Data(b"encore".to_vec()));
    assert_eq!(data(second.frame().await), b"encore");

    // Un spectateur peut mettre fin à la session.
    second.send(RelayFrame::Close("au revoir".into()));
    assert!(
        matches!(second.frame().await, RelayFrame::Close(reason) if reason.contains("spectateur"))
    );
    assert!(matches!(agent.frame().await, RelayFrame::Close(_)));
    fx.gone(id).await;
    assert_eq!(fx.audit.find("terminal.join").len(), 2);
}

#[tokio::test]
async fn un_jeton_rejoue_ou_d_une_autre_session_est_refuse() {
    let fx = fixture();
    let (id, _agent, _viewer) = fx.connected().await;
    let token_a = fx.hub.open_order(id).token;

    // Jeton agent rejoué.
    let mut replay = fx.agent_leg();
    replay.hello(id, LegRole::Agent, &token_a);
    assert_eq!(replay.closed().await.0, close_code::POLICY);

    // Jeton spectateur déjà consommé : on en demande un neuf, on le consomme, on le rejoue.
    let grant = fx.relay.grant_viewer(&fx.scope, id).expect("jeton");
    let second = fx.viewer_leg(&fx.scope, id);
    second.hello(id, LegRole::Viewer, grant.token.expose());
    fx.wait(id, |s| s.viewers == 2).await;
    let mut replayed = fx.viewer_leg(&fx.scope, id);
    replayed.hello(id, LegRole::Viewer, grant.token.expose());
    assert_eq!(replayed.closed().await.0, close_code::POLICY);

    // Jeton d'une autre session.
    let other = fx.open().await;
    let mut crossed = fx.viewer_leg(&fx.scope, id);
    crossed.hello(id, LegRole::Viewer, other.token.expose());
    assert_eq!(crossed.closed().await.0, close_code::POLICY);
    let mut mismatched = fx.viewer_leg(&fx.scope, id);
    mismatched.hello(other.session_id, LegRole::Viewer, other.token.expose());
    assert_eq!(mismatched.closed().await.0, close_code::POLICY);

    // Jeton spectateur présenté comme jambe agent.
    let fresh = fx
        .relay
        .grant_viewer(&fx.scope, other.session_id)
        .expect("jeton");
    let mut as_agent = fx.agent_leg();
    as_agent.hello(other.session_id, LegRole::Agent, fresh.token.expose());
    assert_eq!(as_agent.closed().await.0, close_code::POLICY);

    assert_eq!(fx.audit.find("relay.denied").len(), 3);
    assert_eq!(
        fx.relay.status(fx.scope.org_id(), id).map(|s| s.viewers),
        Some(2)
    );
}

#[tokio::test]
async fn un_spectateur_d_une_autre_organisation_ne_voit_pas_la_session() {
    let fx = fixture();
    let grant = fx.open().await;
    let id = grant.session_id;
    let intruder = technician(&org("org_b"), "usr_b");

    assert!(matches!(
        fx.relay.grant_viewer(&intruder, id),
        Err(RelayError::NotFound)
    ));
    assert_eq!(fx.relay.status(intruder.org_id(), id), None);

    // Même avec le vrai jeton : refusé, et le refus est journalisé dans SON organisation.
    let mut leg = fx.viewer_leg(&intruder, id);
    leg.hello(id, LegRole::Viewer, grant.token.expose());
    assert_eq!(leg.closed().await.0, close_code::POLICY);
    let denied = fx.audit.find("relay.denied");
    assert_eq!(denied.len(), 1);
    assert_eq!(denied[0].0.as_str(), "org_b");

    // Le jeton n'a pas été consommé par la tentative : le bon spectateur entre.
    let viewer = fx.viewer_leg(&fx.scope, id);
    viewer.hello(id, LegRole::Viewer, grant.token.expose());
    fx.wait(id, |s| s.viewers == 1).await;
}

#[tokio::test]
async fn une_machine_hors_ligne_est_signalee_sans_file_d_attente() {
    let fx = fixture();
    lock(&fx.hub.online).clear();
    let result = fx
        .relay
        .open_session(&fx.scope, fx.machine, fx.agent, terminal())
        .await;
    assert!(matches!(result, Err(RelayError::Offline)));
    assert_eq!(fx.relay.session_count(), 0);
    assert!(fx.hub.sent().is_empty());
    let failed = fx.audit.find("terminal.open");
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].2.outcome, Outcome::Failure);
}

#[tokio::test]
async fn un_agent_qui_ne_rejoint_pas_ferme_la_session_et_previent_le_spectateur() {
    let fx = fixture_with(RelayConfig {
        agent_attach_timeout: Duration::from_millis(300),
        ..config()
    });
    let grant = fx.open().await;
    let id = grant.session_id;
    let mut viewer = fx.viewer_leg(&fx.scope, id);
    viewer.hello(id, LegRole::Viewer, grant.token.expose());
    assert!(matches!(viewer.frame().await, RelayFrame::Close(reason) if reason.contains("agent")));
    fx.gone(id).await;
    let close = fx.audit.find("terminal.close").remove(0).2;
    assert_eq!(close.details["agent_attached"], false);
}

#[tokio::test]
async fn un_refus_de_l_agent_ferme_la_session_aussitot() {
    let fx = fixture();
    let grant = fx.open().await;
    let id = grant.session_id;
    let mut viewer = fx.viewer_leg(&fx.scope, id);
    viewer.hello(id, LegRole::Viewer, grant.token.expose());
    fx.wait(id, |s| s.viewers == 1).await;
    fx.hub
        .events
        .send(AgentEvent {
            org: fx.scope.org_id().clone(),
            machine: fx.machine,
            agent: fx.agent,
            message: AgentMessage::ChannelRefused {
                session_id: id,
                reason: ChannelRefusal::NoInteractiveSession,
            },
        })
        .expect("abonné");
    assert!(
        matches!(viewer.frame().await, RelayFrame::Close(reason) if reason.contains("no_interactive_session"))
    );
    fx.gone(id).await;
}

#[tokio::test]
async fn un_spectateur_trop_lent_est_deconnecte_sans_gener_les_autres() {
    let fx = fixture_with(RelayConfig {
        viewer_backlog: 4,
        ..config()
    });
    let (id, agent, mut fast) = fx.connected().await;
    let grant = fx.relay.grant_viewer(&fx.scope, id).expect("jeton");
    // Le spectateur lent n'est jamais lu ; son WebSocket est simulé par un canal non borné, donc
    // c'est la file du relais qui déborde : on bloque sa jambe en ne la faisant pas avancer.
    let (socket, tx, mut slow_rx) = socket();
    let relay = fx.relay.clone();
    let scope = fx.scope.clone();
    let gate = Arc::new(Gate::default());
    let held = gate.clone();
    let slow = tokio::spawn(async move {
        let socket = Gated {
            inner: socket,
            gate: held,
        };
        relay.serve_viewer_leg(scope, id, socket).await;
    });
    let hello = RelayHello {
        relay_protocol_version: RELAY_PROTOCOL_VERSION,
        session_id: id,
        role: LegRole::Viewer,
        token: grant.token.expose().to_owned(),
    };
    tx.send(Incoming::Text(serde_json::to_string(&hello).expect("json")))
        .expect("jambe");
    fx.wait(id, |s| s.viewers == 2).await;

    for i in 0..20u8 {
        agent.send(RelayFrame::Data(vec![i]));
        assert_eq!(data(fast.frame().await), [i]);
    }
    gate.open();
    let ended = tokio::time::timeout(STEP, async {
        loop {
            match slow_rx.recv().await {
                Some(Outgoing::Close { code, .. }) => return code,
                Some(Outgoing::Binary(_)) => {}
                None => panic!("jambe lente fermée sans motif"),
            }
        }
    })
    .await
    .expect("fermeture du spectateur lent");
    assert_eq!(ended, close_code::POLICY);
    tokio::time::timeout(STEP, slow)
        .await
        .expect("fin du spectateur lent")
        .expect("tâche");
    fx.wait(id, |s| s.viewers == 1).await;
    agent.send(RelayFrame::Data(b"toujours".to_vec()));
    assert_eq!(data(fast.frame().await), b"toujours");
}

/// Barrière : fermée, elle retient l'envoi ; ouverte, elle le laisse passer.
#[derive(Default)]
struct Gate {
    state: Mutex<(bool, Option<std::task::Waker>)>,
}

impl Gate {
    fn open(&self) {
        let waker = {
            let mut state = lock(&self.state);
            state.0 = true;
            state.1.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

/// Jambe dont l'envoi reste bloqué jusqu'à l'ouverture de la barrière : simule un navigateur qui ne
/// lit plus.
struct Gated {
    inner: TestSocket,
    gate: Arc<Gate>,
}

impl Stream for Gated {
    type Item = Result<Incoming, String>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.inner).poll_next(cx)
    }
}

impl Sink<Outgoing> for Gated {
    type Error = String;

    fn poll_ready(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), String>> {
        {
            let mut state = lock(&self.gate.state);
            if !state.0 {
                state.1 = Some(cx.waker().clone());
                return Poll::Pending;
            }
        }
        Pin::new(&mut self.inner).poll_ready(cx)
    }

    fn start_send(mut self: Pin<&mut Self>, item: Outgoing) -> Result<(), String> {
        Pin::new(&mut self.inner).start_send(item)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), String>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_close(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), String>> {
        Pin::new(&mut self.inner).poll_close(cx)
    }
}

// ---------------------------------------------------------------- bureau distant (lot 4)

fn desktop_params() -> ChannelParams {
    ChannelParams::Desktop(rmm_protocol::relay::DesktopParams {
        consent: rmm_protocol::relay::ConsentMode::Ask,
        operator_name: "tech@exemple.fr".into(),
        view_only: false,
    })
}

/// Trame vidéo synthétique ; `stamp` la distingue des autres.
fn video(keyframe: bool, stamp: u64) -> RelayFrame {
    use rmm_protocol::desktop::{VideoCodec, VideoFrame, VideoFrameHeader};
    RelayFrame::Data(
        VideoFrame {
            header: VideoFrameHeader {
                codec: VideoCodec::H264,
                keyframe,
                screen: 0,
                width: 1920,
                height: 1080,
                timestamp_us: stamp,
                input_seq: 0,
            },
            body: vec![0, 0, 0, 1, if keyframe { 0x65 } else { 0x41 }],
        }
        .encode(),
    )
}

/// Horodatage d'une trame vidéo reçue.
fn stamp(frame: RelayFrame) -> u64 {
    let bytes = data(frame);
    rmm_protocol::desktop::VideoFrameHeader::decode(&bytes)
        .expect("en-tête vidéo")
        .timestamp_us
}

fn desktop_control(frame: RelayFrame) -> DesktopControl {
    match frame {
        RelayFrame::Control(json) => serde_json::from_slice(&json).expect("contrôle de bureau"),
        other => panic!("contrôle attendu, reçu {other:?}"),
    }
}

impl Peer {
    fn desktop(&self, control: &DesktopControl) {
        self.send(RelayFrame::Control(control.to_json().expect("encodage")));
    }
}

impl Fixture {
    async fn open_desktop(&self) -> ViewerGrant {
        self.relay
            .open_session(&self.scope, self.machine, self.agent, desktop_params())
            .await
            .expect("session de bureau ouverte")
    }

    /// Ouvre une session de bureau et raccorde l'agent, sans spectateur.
    async fn desktop_with_agent(&self) -> (SessionId, ViewerGrant, Peer) {
        let grant = self.open_desktop().await;
        let id = grant.session_id;
        let order = self.hub.open_order(id);
        assert_eq!(order.kind, ChannelKind::Desktop);
        let agent = self.agent_leg();
        agent.hello(id, LegRole::Agent, &order.token);
        self.wait(id, |s| s.agent_attached).await;
        (id, grant, agent)
    }

    fn join(&self, id: SessionId, token: &str) -> Peer {
        let viewer = self.viewer_leg(&self.scope, id);
        viewer.hello(id, LegRole::Viewer, token);
        viewer
    }

    /// Attend que la jambe agent de la session `id` ait traité un `desktop_changed` (donc toutes
    /// les trames envoyées avant lui).
    async fn agent_frames_handled(&self, id: SessionId) {
        let waited = tokio::time::timeout(STEP, async {
            loop {
                let session = lock(&self.relay.inner.sessions).get(&id).cloned();
                if session.is_some_and(|session| session.desktop_shown().is_some()) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(waited.is_ok(), "trames de l'agent traitées");
    }

    async fn audited(&self, action: &str) -> AuditEvent {
        let found = tokio::time::timeout(STEP, async {
            loop {
                if let Some((_, _, event)) = self.audit.find(action).into_iter().next() {
                    return event;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        found.unwrap_or_else(|_| panic!("{action} journalisé"))
    }
}

/// Lot 4 critère 4 et §4.3 mécanisme 5 : deux spectateurs reçoivent le même flux, envoyé une seule
/// fois par l'agent ; chaque arrivée demande une image clé, et un spectateur n'est servi qu'à
/// partir d'une image clé. Critère 6 : ouverture, arrivées et fin journalisées, avec la durée.
#[tokio::test]
async fn deux_spectateurs_de_bureau_partagent_un_seul_flux_a_partir_d_une_image_cle() {
    let fx = fixture();
    let (id, grant, mut agent) = fx.desktop_with_agent().await;

    let mut first = fx.join(id, grant.token.expose());
    fx.wait(id, |s| s.viewers == 1).await;
    assert_eq!(
        desktop_control(agent.frame().await),
        DesktopControl::RequestKeyframe,
        "image clé demandée à l'arrivée du premier spectateur"
    );
    // Une image delta antérieure à l'image clé n'est pas servie ; un contrôle de l'agent, si.
    agent.send(video(false, 1));
    agent.desktop(&DesktopControl::Encoder {
        codec: rmm_protocol::desktop::VideoCodec::H264,
        hardware: false,
        name: "logiciel".into(),
    });
    agent.send(video(true, 2));
    agent.send(video(false, 3));
    assert!(matches!(
        desktop_control(first.frame().await),
        DesktopControl::Encoder { .. }
    ));
    assert_eq!(stamp(first.frame().await), 2);
    assert_eq!(stamp(first.frame().await), 3);

    let second_grant = fx.relay.grant_viewer(&fx.scope, id).expect("jeton");
    let mut second = fx.join(id, second_grant.token.expose());
    fx.wait(id, |s| s.viewers == 2).await;
    assert_eq!(
        desktop_control(agent.frame().await),
        DesktopControl::RequestKeyframe,
        "image clé demandée à l'arrivée du second spectateur"
    );
    agent.send(video(false, 4));
    agent.send(video(true, 5));
    agent.send(video(false, 6));
    assert_eq!(stamp(first.frame().await), 4);
    assert_eq!(stamp(first.frame().await), 5);
    assert_eq!(stamp(first.frame().await), 6);
    assert_eq!(
        stamp(second.frame().await),
        5,
        "le second commence à l'image clé"
    );
    assert_eq!(stamp(second.frame().await), 6);

    // Les entrées des deux spectateurs arrivent à l'agent (numérotées par le relais : première
    // entrée de la session, numéro 1).
    let click = DesktopControl::PointerMove {
        x: 5,
        y: 6,
        input_seq: 1,
    };
    second.desktop(&click);
    assert_eq!(desktop_control(agent.frame().await), click);

    // Le premier ferme la session pour tous ; la fin est journalisée avec sa durée.
    first.send(RelayFrame::Close("fin".into()));
    assert!(matches!(second.frame().await, RelayFrame::Close(_)));
    let closed = fx.audited("desktop.close").await;
    assert!(closed.details["duration_ms"].is_u64());
    assert_eq!(closed.details["viewers_total"], 2);
    assert_eq!(closed.target_kind, Some("machine"));
    let opened = fx.audited("desktop.open").await;
    assert_eq!(opened.details["params"]["consent"], "ask");
    assert_eq!(opened.details["params"]["operator_name"], "tech@exemple.fr");
    assert_eq!(fx.audit.find("desktop.join").len(), 2);
    assert!(
        fx.relay
            .find_open_session(fx.scope.org_id(), fx.machine, ChannelKind::Desktop)
            .is_none()
    );
}

/// Trame vidéo synthétique portant le numéro de la dernière entrée appliquée.
fn video_after(input_seq: u32, stamp: u64) -> RelayFrame {
    let mut bytes = video(false, stamp).encode();
    assert!(rmm_protocol::desktop::set_input_seq(&mut bytes, input_seq));
    RelayFrame::decode(&bytes).expect("trame")
}

/// Numéro de la dernière entrée appliquée d'une trame vidéo reçue.
fn input_seq(frame: RelayFrame) -> u32 {
    let bytes = data(frame);
    rmm_protocol::desktop::VideoFrameHeader::decode(&bytes)
        .expect("en-tête vidéo")
        .input_seq
}

fn pointer(input_seq: u32) -> DesktopControl {
    DesktopControl::PointerMove {
        x: 1,
        y: 2,
        input_seq,
    }
}

/// Défaut D2 de la recette du lot 4 : deux spectateurs numérotent leurs entrées et leurs `ping`
/// chacun de leur côté (ici avec les **mêmes** numéros). Le relais les renumérote pour l'agent ;
/// chaque spectateur ne reçoit, dans l'en-tête des images, que le numéro de **sa** dernière entrée
/// appliquée, et le `pong` de son seul `ping`.
#[tokio::test]
async fn chaque_spectateur_de_bureau_ne_recoit_que_l_echo_de_ses_propres_numeros() {
    let fx = fixture();
    let (id, grant, mut agent) = fx.desktop_with_agent().await;
    let mut first = fx.join(id, grant.token.expose());
    fx.wait(id, |s| s.viewers == 1).await;
    assert_eq!(
        desktop_control(agent.frame().await),
        DesktopControl::RequestKeyframe
    );
    let second_grant = fx.relay.grant_viewer(&fx.scope, id).expect("jeton");
    let mut second = fx.join(id, second_grant.token.expose());
    fx.wait(id, |s| s.viewers == 2).await;
    assert_eq!(
        desktop_control(agent.frame().await),
        DesktopControl::RequestKeyframe
    );
    agent.send(video(true, 1));
    assert_eq!(stamp(first.frame().await), 1);
    assert_eq!(stamp(second.frame().await), 1);

    // Entrées entrelacées, mêmes numéros locaux : l'agent reçoit 1, 2, 3, 4, dans cet ordre.
    first.desktop(&pointer(100));
    assert_eq!(desktop_control(agent.frame().await), pointer(1));
    second.desktop(&pointer(100));
    assert_eq!(desktop_control(agent.frame().await), pointer(2));
    first.desktop(&pointer(101));
    assert_eq!(desktop_control(agent.frame().await), pointer(3));
    second.desktop(&pointer(101));
    assert_eq!(desktop_control(agent.frame().await), pointer(4));

    // Appliquées jusqu'à la 2ᵉ entrée de la session (la 1ʳᵉ de chacun).
    agent.send(video_after(2, 2));
    assert_eq!(input_seq(first.frame().await), 100);
    assert_eq!(input_seq(second.frame().await), 100);
    // Puis la 3ᵉ (2ᵉ du premier) : le second n'a rien de nouveau. Avant correction, le second
    // recevait le numéro d'une entrée du premier.
    agent.send(video_after(3, 3));
    assert_eq!(input_seq(first.frame().await), 101);
    assert_eq!(input_seq(second.frame().await), 100);
    agent.send(video_after(4, 4));
    assert_eq!(input_seq(first.frame().await), 101);
    assert_eq!(input_seq(second.frame().await), 101);

    // `ping` des deux, même numéro : chaque `pong` ne revient qu'à son spectateur.
    first.desktop(&DesktopControl::Ping { seq: 7 });
    assert_eq!(
        desktop_control(agent.frame().await),
        DesktopControl::Ping { seq: 5 }
    );
    second.desktop(&DesktopControl::Ping { seq: 7 });
    assert_eq!(
        desktop_control(agent.frame().await),
        DesktopControl::Ping { seq: 6 }
    );
    agent.desktop(&DesktopControl::Pong { seq: 6 });
    agent.desktop(&DesktopControl::Pong { seq: 5 });
    // Un contrôle diffusé après les `pong` : ce qui arrive avant lui est tout ce qui a été remis.
    let clipboard = DesktopControl::Clipboard {
        text: "témoin".into(),
    };
    agent.desktop(&clipboard);
    for viewer in [&mut first, &mut second] {
        assert_eq!(
            desktop_control(viewer.frame().await),
            DesktopControl::Pong { seq: 7 }
        );
        assert_eq!(desktop_control(viewer.frame().await), clipboard);
    }
}

/// ADR 0020, lot 13 critère 3 : en vue seule, aucune entrée d'un spectateur n'atteint le poste
/// (clavier, pointeur, molette, actions et texte d'un téléphone, Ctrl+Alt+Suppr, presse-papiers),
/// sans couper la jambe ; `ping` et message à l'utilisateur passent. Un second technicien qui
/// rejoint la session hérite de la vue seule, même s'il demandait la main.
#[tokio::test]
async fn en_vue_seule_le_relais_ne_transmet_aucune_entree() {
    use rmm_protocol::desktop::MobileAction;

    let fx = fixture();
    let view_only = ChannelParams::Desktop(rmm_protocol::relay::DesktopParams {
        consent: rmm_protocol::relay::ConsentMode::Ask,
        operator_name: "tech@exemple.fr".into(),
        view_only: true,
    });
    let grant = match fx
        .relay
        .open_or_join_session(&fx.scope, fx.machine, fx.agent, view_only)
        .await
        .expect("session ouverte")
    {
        Opened::New(grant) => grant,
        Opened::Joined(_) => panic!("nouvelle session attendue"),
    };
    assert!(grant.view_only);
    let id = grant.session_id;
    let order = fx.hub.open_order(id);
    let mut agent = fx.agent_leg();
    agent.hello(id, LegRole::Agent, &order.token);
    fx.wait(id, |s| s.agent_attached).await;

    // Un second technicien qui demande la main rejoint la session telle qu'elle est.
    match fx
        .relay
        .open_or_join_session(&fx.scope, fx.machine, fx.agent, desktop_params())
        .await
        .expect("session rejointe")
    {
        Opened::Joined(joined) => assert!(joined.view_only, "la vue seule s'impose au second"),
        Opened::New(_) => panic!("la session ouverte doit être rejointe"),
    }
    assert!(
        fx.relay
            .grant_viewer(&fx.scope, id)
            .expect("jeton")
            .view_only
    );

    let viewer = fx.join(id, grant.token.expose());
    fx.wait(id, |s| s.viewers == 1).await;
    assert_eq!(
        desktop_control(agent.frame().await),
        DesktopControl::RequestKeyframe
    );
    for input in [
        pointer(1),
        DesktopControl::PointerButton {
            button: rmm_protocol::desktop::MouseButton::Left,
            down: true,
            x: 1,
            y: 2,
            input_seq: 2,
        },
        DesktopControl::Key {
            code: "KeyA".into(),
            down: true,
            input_seq: 3,
            num_lock: None,
        },
        DesktopControl::Wheel {
            dx: 0,
            dy: 120,
            input_seq: 4,
        },
        DesktopControl::MobileAction {
            action: MobileAction::Home,
            input_seq: 5,
        },
        DesktopControl::TypeText {
            text: "secret".into(),
            input_seq: 6,
        },
        DesktopControl::SecureAttention,
        DesktopControl::ReleaseAll,
        DesktopControl::Clipboard {
            text: "presse-papiers".into(),
        },
    ] {
        viewer.desktop(&input);
    }
    // Le `ping` qui suit est le premier contrôle reçu par l'agent : rien de ce qui précède n'est passé.
    viewer.desktop(&DesktopControl::Ping { seq: 9 });
    assert!(matches!(
        desktop_control(agent.frame().await),
        DesktopControl::Ping { .. }
    ));
    let message = DesktopControl::OperatorMessage {
        text: "Je regarde votre écran".into(),
    };
    viewer.desktop(&message);
    assert_eq!(desktop_control(agent.frame().await), message);
    // La demande d'activation de l'accessibilité n'agit pas sur le poste : elle passe aussi.
    viewer.desktop(&DesktopControl::RequestAccessibility);
    assert_eq!(
        desktop_control(agent.frame().await),
        DesktopControl::RequestAccessibility
    );
    // La jambe du spectateur est toujours là.
    assert_eq!(
        fx.relay.status(fx.scope.org_id(), id).map(|s| s.viewers),
        Some(1)
    );
}

fn desktop_changed(desktop: rmm_protocol::desktop::DesktopKind) -> DesktopControl {
    DesktopControl::DesktopChanged { desktop }
}

impl Fixture {
    /// Attend que le relais ait gardé une annonce de bureau pour la session.
    async fn desktop_shown(&self, id: SessionId, expected: &DesktopControl) {
        let kept = tokio::time::timeout(STEP, async {
            loop {
                let session = lock(&self.relay.inner.sessions).get(&id).cloned();
                let shown = session.and_then(|session| lock(&session.desktop_shown).clone());
                if let Some(bytes) = shown
                    && desktop_control(RelayFrame::decode(&bytes).expect("trame")) == *expected
                {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(kept.is_ok(), "annonce de bureau gardée par le relais");
    }
}

/// Défaut X2 de la recette x86_64 : l'agent n'annonce le bureau affiché (`desktop_changed`) qu'au
/// changement. Un spectateur qui ouvre la session alors que le poste est **déjà** sur le bureau
/// sécurisé (annonce faite avant son arrivée, sans personne pour la recevoir), ou qui la rejoint
/// ensuite, reçoit l'état courant en premier ; après le retour au bureau normal, c'est cet état qui
/// est rejoué.
#[tokio::test]
async fn un_spectateur_qui_arrive_recoit_le_bureau_deja_affiche() {
    use rmm_protocol::desktop::DesktopKind;

    let fx = fixture();
    let (id, grant, mut agent) = fx.desktop_with_agent().await;
    // Ouverture sur l'invite UAC : l'agent l'annonce avant l'arrivée du premier spectateur.
    agent.desktop(&desktop_changed(DesktopKind::Secure));
    fx.desktop_shown(id, &desktop_changed(DesktopKind::Secure))
        .await;

    let mut first = fx.join(id, grant.token.expose());
    fx.wait(id, |s| s.viewers == 1).await;
    assert_eq!(
        desktop_control(first.frame().await),
        desktop_changed(DesktopKind::Secure),
        "bureau sécurisé annoncé au spectateur qui ouvre la session"
    );
    assert_eq!(
        desktop_control(agent.frame().await),
        DesktopControl::RequestKeyframe
    );

    // Un second technicien rejoint pendant l'invite.
    let second_grant = fx.relay.grant_viewer(&fx.scope, id).expect("jeton");
    let mut second = fx.join(id, second_grant.token.expose());
    fx.wait(id, |s| s.viewers == 2).await;
    assert_eq!(
        desktop_control(second.frame().await),
        desktop_changed(DesktopKind::Secure),
        "bureau sécurisé annoncé au spectateur qui rejoint"
    );
    assert_eq!(
        desktop_control(agent.frame().await),
        DesktopControl::RequestKeyframe
    );

    // Retour au bureau normal : diffusé aux deux, puis rejoué au suivant.
    agent.desktop(&desktop_changed(DesktopKind::Default));
    agent.send(video(true, 1));
    for viewer in [&mut first, &mut second] {
        assert_eq!(
            desktop_control(viewer.frame().await),
            desktop_changed(DesktopKind::Default)
        );
        assert_eq!(stamp(viewer.frame().await), 1);
    }
    let third_grant = fx.relay.grant_viewer(&fx.scope, id).expect("jeton");
    let mut third = fx.join(id, third_grant.token.expose());
    fx.wait(id, |s| s.viewers == 3).await;
    assert_eq!(
        desktop_control(agent.frame().await),
        DesktopControl::RequestKeyframe
    );
    agent.send(video(true, 2));
    assert_eq!(
        desktop_control(third.frame().await),
        desktop_changed(DesktopKind::Default),
        "seul le dernier état est rejoué"
    );
    assert_eq!(stamp(third.frame().await), 2);
    for viewer in [&mut first, &mut second] {
        assert_eq!(
            stamp(viewer.frame().await),
            2,
            "rien n'est rejoué aux présents"
        );
    }
}

/// Session dont l'agent n'a jamais annoncé de changement de bureau : rien n'est rejoué, le
/// spectateur commence à l'image clé.
#[tokio::test]
async fn sans_changement_de_bureau_rien_n_est_rejoue_au_spectateur() {
    let fx = fixture();
    let (id, grant, mut agent) = fx.desktop_with_agent().await;
    let mut viewer = fx.join(id, grant.token.expose());
    fx.wait(id, |s| s.viewers == 1).await;
    assert_eq!(
        desktop_control(agent.frame().await),
        DesktopControl::RequestKeyframe
    );
    agent.send(video(true, 1));
    assert_eq!(stamp(viewer.frame().await), 1, "aucune annonce de bureau");
}

/// Une jambe ne peut pas émettre les messages de l'autre : un spectateur qui forge un message de
/// l'agent ou envoie une image est coupé, et rien n'arrive à l'agent.
#[tokio::test]
async fn un_spectateur_de_bureau_ne_peut_pas_se_faire_passer_pour_l_agent() {
    let fx = fixture();
    let (id, grant, mut agent) = fx.desktop_with_agent().await;
    let mut viewer = fx.join(id, grant.token.expose());
    fx.wait(id, |s| s.viewers == 1).await;
    assert_eq!(
        desktop_control(agent.frame().await),
        DesktopControl::RequestKeyframe
    );

    viewer.desktop(&DesktopControl::Stats {
        fps: 1,
        kbps: 1,
        frames_encoded: 1,
        cpu_permille: 1,
    });
    let (code, _) = viewer.closed().await;
    assert_eq!(code, close_code::POLICY);
    fx.wait(id, |s| s.viewers == 0).await;

    let grant = fx.relay.grant_viewer(&fx.scope, id).expect("jeton");
    let mut viewer = fx.join(id, grant.token.expose());
    fx.wait(id, |s| s.viewers == 1).await;
    assert_eq!(
        desktop_control(agent.frame().await),
        DesktopControl::RequestKeyframe
    );
    viewer.send(video(true, 1));
    let (code, _) = viewer.closed().await;
    assert_eq!(code, close_code::POLICY);

    // Rien d'autre n'a atteint l'agent.
    assert!(
        tokio::time::timeout(Duration::from_millis(200), agent.rx.recv())
            .await
            .is_err()
    );
}

/// Un spectateur de bureau en retard n'est pas déconnecté : il saute les images en retard, demande
/// une image clé et repart d'elle.
#[tokio::test]
async fn un_spectateur_de_bureau_en_retard_repart_de_l_image_cle_suivante() {
    let fx = fixture_with(RelayConfig {
        viewer_backlog: 4,
        ..config()
    });
    let (id, grant, mut agent) = fx.desktop_with_agent().await;
    let (socket, tx, mut slow_rx) = socket();
    let relay = fx.relay.clone();
    let scope = fx.scope.clone();
    let gate = Arc::new(Gate::default());
    let held = gate.clone();
    let slow = tokio::spawn(async move {
        let socket = Gated {
            inner: socket,
            gate: held,
        };
        relay.serve_viewer_leg(scope, id, socket).await;
    });
    let hello = RelayHello {
        relay_protocol_version: RELAY_PROTOCOL_VERSION,
        session_id: id,
        role: LegRole::Viewer,
        token: grant.token.expose().to_owned(),
    };
    tx.send(Incoming::Text(serde_json::to_string(&hello).expect("json")))
        .expect("jambe");
    fx.wait(id, |s| s.viewers == 1).await;
    assert_eq!(
        desktop_control(agent.frame().await),
        DesktopControl::RequestKeyframe
    );

    agent.send(video(true, 1));
    for i in 2..30 {
        agent.send(video(false, i));
    }
    // Laisse le relais diffuser tout le flux avant de débloquer le navigateur.
    tokio::time::sleep(Duration::from_millis(200)).await;
    gate.open();
    assert_eq!(
        desktop_control(agent.frame().await),
        DesktopControl::RequestKeyframe,
        "image clé redemandée après le retard"
    );
    agent.send(video(false, 100));
    agent.send(video(true, 101));
    let mut stamps = Vec::new();
    let read = tokio::time::timeout(STEP, async {
        while let Some(message) = slow_rx.recv().await {
            if let Outgoing::Binary(bytes) = message {
                let value = stamp(RelayFrame::decode(&bytes).expect("trame"));
                stamps.push(value);
                if value == 101 {
                    break;
                }
            }
        }
    })
    .await;
    assert!(read.is_ok(), "image clé reçue après le retard : {stamps:?}");
    assert!(
        !stamps.contains(&100),
        "pas d'image delta avant la reprise : {stamps:?}"
    );
    assert_eq!(
        fx.relay.status(fx.scope.org_id(), id).map(|s| s.viewers),
        Some(1)
    );
    slow.abort();
}

/// Défaut X2 : un spectateur de bureau en retard saute des trames, parmi lesquelles peut se trouver
/// l'annonce du bureau affiché (`desktop_changed`). Quand il repart de l'image clé, le relais lui
/// rejoue la dernière annonce : il voit le bureau sécurisé comme les autres.
#[tokio::test]
async fn un_spectateur_de_bureau_en_retard_recoit_de_nouveau_le_bureau_affiche() {
    use rmm_protocol::desktop::DesktopKind;

    let fx = fixture_with(RelayConfig {
        viewer_backlog: 4,
        ..config()
    });
    let (id, grant, mut agent) = fx.desktop_with_agent().await;
    let (socket, tx, mut slow_rx) = socket();
    let relay = fx.relay.clone();
    let scope = fx.scope.clone();
    let gate = Arc::new(Gate::default());
    let held = gate.clone();
    let slow = tokio::spawn(async move {
        let socket = Gated {
            inner: socket,
            gate: held,
        };
        relay.serve_viewer_leg(scope, id, socket).await;
    });
    let hello = RelayHello {
        relay_protocol_version: RELAY_PROTOCOL_VERSION,
        session_id: id,
        role: LegRole::Viewer,
        token: grant.token.expose().to_owned(),
    };
    tx.send(Incoming::Text(serde_json::to_string(&hello).expect("json")))
        .expect("jambe");
    fx.wait(id, |s| s.viewers == 1).await;
    assert_eq!(
        desktop_control(agent.frame().await),
        DesktopControl::RequestKeyframe
    );

    // Navigateur bloqué : l'annonce du bureau sécurisé se perd dans les trames sautées.
    agent.send(video(true, 1));
    agent.desktop(&desktop_changed(DesktopKind::Secure));
    for i in 2..30 {
        agent.send(video(false, i));
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    gate.open();
    assert_eq!(
        desktop_control(agent.frame().await),
        DesktopControl::RequestKeyframe,
        "image clé redemandée après le retard"
    );
    agent.send(video(true, 101));
    let mut announced = Vec::new();
    let read = tokio::time::timeout(STEP, async {
        while let Some(message) = slow_rx.recv().await {
            let Outgoing::Binary(bytes) = message else {
                continue;
            };
            match RelayFrame::decode(&bytes).expect("trame") {
                RelayFrame::Control(json) => {
                    announced.push(desktop_control(RelayFrame::Control(json)))
                }
                frame => {
                    if stamp(frame) == 101 {
                        break;
                    }
                }
            }
        }
    })
    .await;
    assert!(read.is_ok(), "image clé reçue après le retard");
    assert_eq!(
        announced,
        vec![desktop_changed(DesktopKind::Secure)],
        "bureau sécurisé rejoué avant l'image clé de reprise"
    );
    slow.abort();
}

/// Un second technicien retrouve la session ouverte sur la machine (un seul encodage) ; une autre
/// organisation ne la voit pas.
#[tokio::test]
async fn la_session_de_bureau_ouverte_se_retrouve_dans_son_organisation_seulement() {
    let fx = fixture();
    let grant = fx.open_desktop().await;
    let org = fx.scope.org_id().clone();
    assert_eq!(
        fx.relay
            .find_open_session(&org, fx.machine, ChannelKind::Desktop),
        Some(grant.session_id)
    );
    assert_eq!(
        fx.relay
            .find_open_session(&org, fx.machine, ChannelKind::Terminal),
        None
    );
    assert_eq!(
        fx.relay
            .find_open_session(&self::org("org_b"), fx.machine, ChannelKind::Desktop),
        None
    );
}

// ---------------------------------------------------------------- une session par machine, plafonds

/// Passerelle dont les `count` premiers `is_online` attendent tous ensemble : les appels
/// concurrents sont tous au-delà de la vérification « en ligne » (donc de toute recherche faite
/// avant elle) quand l'un d'eux réserve sa session. C'est l'entrelacement qui faisait ouvrir deux
/// sessions de bureau à deux techniciens simultanés.
struct GatedHub {
    inner: Arc<FakeHub>,
    gate: std::sync::Barrier,
    count: usize,
    calls: std::sync::atomic::AtomicUsize,
}

impl AgentHub for GatedHub {
    fn is_online(&self, agent: &AgentId) -> bool {
        let call = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if call < self.count {
            self.gate.wait();
        }
        self.inner.is_online(agent)
    }

    fn send(&self, agent: &AgentId, message: ServerMessage) -> Result<(), DispatchError> {
        self.inner.send(agent, message)
    }

    fn request(
        &self,
        agent: &AgentId,
        message: ServerMessage,
        timeout: Duration,
    ) -> ReplyFuture<'_> {
        self.inner.request(agent, message, timeout)
    }

    fn subscribe(&self) -> broadcast::Receiver<AgentEvent> {
        self.inner.subscribe()
    }
}

/// Deux techniciens ouvrent le bureau de la même machine au même instant : une seule session est
/// ouverte (un seul `OpenChannel`, donc un seul dialogue de consentement et un seul encodage),
/// l'autre la rejoint. Déterministe : les deux appels sont retenus ensemble juste avant la
/// réservation.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn deux_techniciens_simultanes_obtiennent_une_seule_session_de_bureau() {
    const TECHNICIANS: usize = 2;
    let fake = FakeHub::new();
    let agent = AgentId::from_public_key(&[7; 32]);
    lock(&fake.online).insert(agent);
    let hub = Arc::new(GatedHub {
        inner: Arc::clone(&fake),
        gate: std::sync::Barrier::new(TECHNICIANS),
        count: TECHNICIANS,
        calls: std::sync::atomic::AtomicUsize::new(0),
    });
    let audit = Arc::new(MemoryAudit::default());
    let recordings = Arc::new(MemoryRecordings::default());
    let relay = Relay::new(audit, recordings, hub, config()).expect("relais");
    let machine: MachineId = "6f9619ff-8b86-d011-b42d-00c04fc964ff"
        .parse()
        .expect("machine");
    let org = org("org_a");
    let mut tasks = Vec::new();
    for i in 0..TECHNICIANS {
        let relay = relay.clone();
        let scope = technician(&org, &format!("usr_{i}"));
        // `is_online` bloque son fil jusqu'à l'arrivée de l'autre : chaque appel a le sien.
        tasks.push(tokio::task::spawn_blocking(move || {
            tokio::runtime::Handle::current().block_on(relay.open_or_join_session(
                &scope,
                machine,
                agent,
                desktop_params(),
            ))
        }));
    }
    let mut new = Vec::new();
    let mut joined = Vec::new();
    for task in tasks {
        match tokio::time::timeout(STEP, task)
            .await
            .expect("ouverture dans le délai")
            .expect("tâche")
            .expect("session ouverte ou rejointe")
        {
            Opened::New(grant) => new.push(grant.session_id),
            Opened::Joined(grant) => joined.push(grant.session_id),
        }
    }
    assert_eq!(new.len(), 1, "une seule session ouverte");
    assert_eq!(joined, vec![new[0]], "l'autre technicien la rejoint");
    assert_eq!(relay.session_count(), 1);
    let orders = fake
        .sent()
        .into_iter()
        .filter(|m| matches!(m, ServerMessage::OpenChannel { .. }))
        .count();
    assert_eq!(orders, 1, "un seul ordre d'ouverture vers l'agent");
}

/// La session rejointe donne un jeton spectateur valable pour la même session ; une session d'une
/// autre nature (terminal) ou d'une autre organisation n'est jamais rejointe.
#[tokio::test]
async fn ouvrir_ou_rejoindre_ne_rejoint_que_la_meme_nature_dans_la_meme_organisation() {
    let fx = fixture();
    let terminal = fx.open().await;
    let first = match fx
        .relay
        .open_or_join_session(&fx.scope, fx.machine, fx.agent, desktop_params())
        .await
        .expect("bureau")
    {
        Opened::New(grant) => grant,
        Opened::Joined(_) => panic!("le terminal ne doit pas être rejoint"),
    };
    assert_ne!(first.session_id, terminal.session_id);
    let second = fx.scope.clone();
    match fx
        .relay
        .open_or_join_session(&second, fx.machine, fx.agent, desktop_params())
        .await
        .expect("bureau rejoint")
    {
        Opened::Joined(grant) => {
            assert_eq!(grant.session_id, first.session_id);
            let viewer = fx.join(grant.session_id, grant.token.expose());
            fx.wait(grant.session_id, |s| s.viewers == 1).await;
            drop(viewer);
        }
        Opened::New(_) => panic!("la session de bureau ouverte doit être rejointe"),
    }
    let other = technician(&org("org_b"), "usr_b");
    assert!(matches!(
        fx.relay
            .open_or_join_session(&other, fx.machine, fx.agent, desktop_params())
            .await,
        Ok(Opened::New(_))
    ));
    assert_eq!(fx.relay.session_count(), 3);
}

/// Ouverture exclusive : refusée tant qu'une session de bureau est ouverte sur la machine, sans rien
/// changer à celle-ci ni rien envoyer à l'agent ; un terminal ou une autre organisation ne la gênent
/// pas.
#[tokio::test]
async fn une_ouverture_exclusive_laisse_intacte_la_session_deja_ouverte() {
    let fx = fixture();
    fx.open().await;
    let first = fx
        .relay
        .open_exclusive_session(&fx.scope, fx.machine, fx.agent, desktop_params())
        .await
        .expect("aucun bureau ouvert : le terminal ne compte pas");
    let before = fx.relay.status(fx.scope.org_id(), first.session_id);
    let sent = fx.hub.sent().len();

    let refused = fx
        .relay
        .open_exclusive_session(&fx.scope, fx.machine, fx.agent, desktop_params())
        .await;
    assert!(
        matches!(refused, Err(RelayError::AlreadyOpen)),
        "{refused:?}"
    );
    assert_eq!(fx.hub.sent().len(), sent, "rien n'est envoyé à l'agent");
    assert_eq!(fx.relay.session_count(), 2);
    assert_eq!(
        fx.relay.status(fx.scope.org_id(), first.session_id),
        before,
        "session ouverte inchangée"
    );
    // Le jeton remis à l'ouverture sert toujours.
    let viewer = fx.join(first.session_id, first.token.expose());
    fx.wait(first.session_id, |s| s.viewers == 1).await;
    drop(viewer);

    let other = technician(&org("org_b"), "usr_b");
    fx.relay
        .open_exclusive_session(&other, fx.machine, fx.agent, desktop_params())
        .await
        .expect("l'autre organisation n'est pas gênée");
}

/// Plafond par organisation : au-delà, `OrgBusy` (rendu 503 `relay_busy` par l'API), sans rien
/// envoyer à l'agent ; les autres organisations ouvrent encore leurs sessions.
#[tokio::test]
async fn une_organisation_ne_peut_pas_epuiser_le_relais_des_autres() {
    let fx = fixture_with(RelayConfig {
        max_sessions_per_org: 3,
        ..config()
    });
    for _ in 0..3 {
        fx.open().await;
    }
    let sent = fx.hub.sent().len();
    let refused = fx
        .relay
        .open_session(&fx.scope, fx.machine, fx.agent, terminal())
        .await;
    assert!(matches!(refused, Err(RelayError::OrgBusy)), "{refused:?}");
    let refused = fx
        .relay
        .open_or_join_session(&fx.scope, fx.machine, fx.agent, desktop_params())
        .await;
    assert!(matches!(refused, Err(RelayError::OrgBusy)), "{refused:?}");
    assert_eq!(fx.hub.sent().len(), sent, "rien n'est envoyé à l'agent");
    assert_eq!(fx.relay.session_count(), 3);

    let other = technician(&org("org_b"), "usr_b");
    fx.relay
        .open_session(&other, fx.machine, fx.agent, terminal())
        .await
        .expect("l'organisation B ouvre encore");
    assert_eq!(fx.relay.session_count(), 4);
}

// ---------------------------------------------------------------- transferts de fichiers (lot 6)

fn transfer_spec(direction: rmm_protocol::files::TransferDirection) -> TransferSpec {
    TransferSpec {
        transfer_id: rmm_protocol::ids::TransferId::new_random(),
        direction,
        remote_path: "/tmp/rapport.pdf".into(),
        expected: Some(rmm_protocol::files::FileDigest {
            size: 6,
            sha256: [0x11; 32],
        }),
        resume_from: 0,
        overwrite: false,
        operator_name: "tech@exemple.fr".into(),
    }
}

impl FakeHub {
    /// Ordre `StartFileTransfer` reçu pour la session.
    fn transfer_order(&self, session_id: SessionId) -> rmm_protocol::files::FileTransfer {
        self.sent()
            .into_iter()
            .find_map(|message| match message {
                ServerMessage::StartFileTransfer(order) if order.relay.session_id == session_id => {
                    Some(order)
                }
                _ => None,
            })
            .expect("StartFileTransfer envoyé à l'agent")
    }
}

impl Fixture {
    fn emit(&self, message: AgentMessage) {
        let event = AgentEvent {
            org: self.scope.org_id().clone(),
            machine: self.machine,
            agent: self.agent,
            message,
        };
        if self.hub.events.send(event).is_err() {
            panic!("aucun abonné aux événements");
        }
    }
}

fn files_control(control: &rmm_protocol::files::FilesControl) -> RelayFrame {
    RelayFrame::Control(serde_json::to_vec(control).expect("json"))
}

#[tokio::test]
async fn un_telechargement_ne_perd_aucune_trame_et_attend_son_spectateur() {
    use rmm_protocol::files::{FilesControl, TransferDirection};

    let fx = fixture();
    let spec = transfer_spec(TransferDirection::FromAgent);
    let grant = fx
        .relay
        .open_transfer(&fx.scope, fx.machine, fx.agent, spec.clone())
        .await
        .expect("transfert ouvert");
    let id = grant.session_id;
    let order = fx.hub.transfer_order(id);
    assert_eq!(order.transfer_id, spec.transfer_id);
    assert_eq!(order.remote_path, spec.remote_path);
    assert_eq!(order.relay.kind, ChannelKind::Files);

    // L'agent parle avant l'arrivée du spectateur, et plus que la diffusion n'en garde : rien ne
    // se perd, l'agent attend.
    let agent = fx.agent_leg();
    agent.hello(id, LegRole::Agent, &order.relay.token);
    fx.wait(id, |s| s.agent_attached).await;
    agent.send(files_control(&FilesControl::Ready {
        offset: 0,
        size: 200,
    }));
    for index in 0..200u8 {
        agent.send(RelayFrame::Data(vec![index]));
    }
    let mut viewer = fx.viewer_leg(&fx.scope, id);
    viewer.hello(id, LegRole::Viewer, grant.token.expose());
    assert!(matches!(viewer.frame().await, RelayFrame::Control(_)));
    for index in 0..200u8 {
        assert_eq!(data(viewer.frame().await), vec![index]);
    }

    // Un second spectateur est refusé : un transfert n'a qu'une destination.
    let extra = fx.relay.grant_viewer(&fx.scope, id).expect("jeton");
    let mut second = fx.viewer_leg(&fx.scope, id);
    second.hello(id, LegRole::Viewer, extra.token.expose());
    assert_eq!(second.closed().await.0, close_code::POLICY);

    // Le spectateur ne peut pas envoyer de données sur un téléchargement.
    viewer.send(RelayFrame::Data(vec![1]));
    let (code, _) = viewer.closed().await;
    assert_eq!(code, close_code::POLICY);

    // Spectateur parti : la session se termine, l'agent est prévenu, l'issue rendue par l'agent
    // est auditée comme un téléchargement.
    fx.emit(AgentMessage::FileTransferResult(
        rmm_protocol::files::FileTransferResult {
            transfer_id: spec.transfer_id,
            session_id: Some(id),
            status: rmm_protocol::files::TransferStatus::Interrupted { received: 100 },
        },
    ));
    let event = fx.audited("file.download").await;
    assert_eq!(event.outcome, Outcome::Failure);
    let details = event.details;
    assert_eq!(details["path"], "/tmp/rapport.pdf");
    assert_eq!(details["status"], "interrupted");
    assert_eq!(details["received"], 100);
    assert!(details["duration_ms"].is_u64());
    assert!(fx.hub.closed(id));
}

#[tokio::test]
async fn un_envoi_reussi_est_audite_avec_son_empreinte() {
    use rmm_protocol::files::{FileDigest, FilesControl, TransferDirection, TransferStatus};

    let fx = fixture();
    let spec = transfer_spec(TransferDirection::ToAgent);
    let grant = fx
        .relay
        .open_transfer(&fx.scope, fx.machine, fx.agent, spec.clone())
        .await
        .expect("transfert ouvert");
    let id = grant.session_id;
    let order = fx.hub.transfer_order(id);
    assert_eq!(order.expected, spec.expected);
    let mut agent = fx.agent_leg();
    agent.hello(id, LegRole::Agent, &order.relay.token);
    let mut viewer = fx.viewer_leg(&fx.scope, id);
    viewer.hello(id, LegRole::Viewer, grant.token.expose());
    fx.wait(id, |s| s.agent_attached && s.viewers == 1).await;

    agent.send(files_control(&FilesControl::Ready { offset: 0, size: 6 }));
    assert!(matches!(viewer.frame().await, RelayFrame::Control(_)));
    viewer.send(RelayFrame::Data(b"abc".to_vec()));
    viewer.send(RelayFrame::Data(b"def".to_vec()));
    assert_eq!(data(agent.frame().await), b"abc");
    assert_eq!(data(agent.frame().await), b"def");
    // L'agent ne peut pas envoyer de données sur un envoi, ni un contrôle de spectateur.
    let digest = FileDigest {
        size: 6,
        sha256: [0x11; 32],
    };
    agent.send(files_control(&FilesControl::Done {
        path: "/tmp/rapport.pdf".into(),
        digest,
    }));
    assert!(matches!(viewer.frame().await, RelayFrame::Control(_)));
    agent.send(RelayFrame::Close("transfert terminé".into()));
    fx.emit(AgentMessage::FileTransferResult(
        rmm_protocol::files::FileTransferResult {
            transfer_id: spec.transfer_id,
            session_id: Some(id),
            status: TransferStatus::Completed { digest },
        },
    ));
    let event = fx.audited("file.upload").await;
    assert_eq!(event.outcome, Outcome::Success);
    let details = event.details;
    assert_eq!(details["status"], "completed");
    assert_eq!(details["sha256"], "11".repeat(32));
    assert_eq!(details["size"], 6);
    assert_eq!(details["direction"], "to_agent");
    assert!(
        fx.audit.find("files.close").is_empty(),
        "un seul événement de fin"
    );
}

/// Course de `files_e2e` : un petit téléchargement tient dans la file du spectateur ; l'agent y
/// met tout (`ready`, données, `done`) et ferme sa jambe **avant** que le navigateur ait ouvert la
/// sienne. La session doit rester joignable et remettre la file entière, puis la fin ; jamais un
/// 404 ni des trames perdues.
#[tokio::test]
async fn un_telechargement_fini_avant_l_arrivee_du_spectateur_lui_est_remis() {
    use rmm_protocol::files::{FileDigest, FilesControl, TransferDirection, TransferStatus};

    let fx = fixture();
    let spec = transfer_spec(TransferDirection::FromAgent);
    let grant = fx
        .relay
        .open_transfer(&fx.scope, fx.machine, fx.agent, spec.clone())
        .await
        .expect("transfert ouvert");
    let id = grant.session_id;
    let order = fx.hub.transfer_order(id);
    let mut agent = fx.agent_leg();
    agent.hello(id, LegRole::Agent, &order.relay.token);
    fx.wait(id, |s| s.agent_attached).await;
    let digest = FileDigest {
        size: 6,
        sha256: [0x22; 32],
    };
    agent.send(files_control(&FilesControl::Ready { offset: 0, size: 6 }));
    agent.send(RelayFrame::Data(b"abc".to_vec()));
    agent.send(RelayFrame::Data(b"def".to_vec()));
    agent.send(files_control(&FilesControl::Done {
        path: "/tmp/rapport.pdf".into(),
        digest,
    }));
    agent.send(RelayFrame::Close("transfert terminé".into()));
    // La jambe agent se termine, et l'agent rend son résultat sur son canal de contrôle.
    assert_eq!(agent.closed().await.0, close_code::NORMAL);
    agent.ends().await;
    fx.emit(AgentMessage::FileTransferResult(
        rmm_protocol::files::FileTransferResult {
            transfer_id: spec.transfer_id,
            session_id: Some(id),
            status: TransferStatus::Completed { digest },
        },
    ));
    tokio::time::sleep(WATCH_PERIOD * 2).await;
    assert!(
        fx.relay.status(fx.scope.org_id(), id).is_some(),
        "la session attend son spectateur (sinon : 404 à l'ouverture de sa jambe)"
    );

    let mut viewer = fx.viewer_leg(&fx.scope, id);
    viewer.hello(id, LegRole::Viewer, grant.token.expose());
    assert!(matches!(viewer.frame().await, RelayFrame::Control(_)));
    assert_eq!(data(viewer.frame().await), b"abc");
    assert_eq!(data(viewer.frame().await), b"def");
    match viewer.frame().await {
        RelayFrame::Control(json) => assert!(matches!(
            FilesControl::parse_from(&json, LegRole::Agent),
            Ok(FilesControl::Done { .. })
        )),
        other => panic!("done attendu, reçu {other:?}"),
    }
    assert!(matches!(viewer.frame().await, RelayFrame::Close(_)));
    assert_eq!(viewer.closed().await.0, close_code::NORMAL);
    viewer.ends().await;

    let event = fx.audited("file.download").await;
    assert_eq!(event.outcome, Outcome::Success);
    assert_eq!(event.details["status"], "completed");
    assert_eq!(event.details["delivery"], "sent_by_server_unconfirmed");
    assert_eq!(event.details["viewers_total"], 1);
    assert!(fx.hub.closed(id));
}

/// Même course pour un refus immédiat de l'agent (cible existante, chemin refusé…) : le
/// spectateur reçoit le `failed` et son motif, pas un 404. Sans spectateur, la session expire.
#[tokio::test]
async fn un_refus_de_l_agent_avant_l_arrivee_du_spectateur_lui_est_remis() {
    use rmm_protocol::files::{FilesControl, FilesError, FilesErrorCode, TransferDirection};

    let fx = fixture();
    let spec = transfer_spec(TransferDirection::ToAgent);
    let grant = fx
        .relay
        .open_transfer(&fx.scope, fx.machine, fx.agent, spec.clone())
        .await
        .expect("transfert ouvert");
    let id = grant.session_id;
    let order = fx.hub.transfer_order(id);
    let agent = fx.agent_leg();
    agent.hello(id, LegRole::Agent, &order.relay.token);
    fx.wait(id, |s| s.agent_attached).await;
    let error = FilesError::new(FilesErrorCode::AlreadyExists, "la cible existe déjà");
    agent.send(files_control(&FilesControl::Failed { error }));
    // Connexion de l'agent coupée sans fermeture propre.
    drop(agent.tx);
    tokio::time::timeout(STEP, agent.task)
        .await
        .expect("fin de la jambe agent dans le délai")
        .expect("tâche de la jambe");
    tokio::time::sleep(WATCH_PERIOD * 2).await;

    let mut viewer = fx.viewer_leg(&fx.scope, id);
    viewer.hello(id, LegRole::Viewer, grant.token.expose());
    match viewer.frame().await {
        RelayFrame::Control(json) => match FilesControl::parse_from(&json, LegRole::Agent) {
            Ok(FilesControl::Failed { error }) => {
                assert_eq!(error.code, FilesErrorCode::AlreadyExists);
            }
            other => panic!("failed attendu, reçu {other:?}"),
        },
        other => panic!("contrôle attendu, reçu {other:?}"),
    }
    match viewer.frame().await {
        RelayFrame::Close(reason) => assert_eq!(reason, "connexion de l'agent fermée"),
        other => panic!("fin attendue, reçu {other:?}"),
    }
    viewer.ends().await;
    fx.emit(AgentMessage::FileTransferResult(
        rmm_protocol::files::FileTransferResult {
            transfer_id: spec.transfer_id,
            session_id: Some(id),
            status: rmm_protocol::files::TransferStatus::Failed {
                reason: "la cible existe déjà".into(),
                code: Some(FilesErrorCode::AlreadyExists),
            },
        },
    ));
    let event = fx.audited("file.upload").await;
    assert_eq!(event.outcome, Outcome::Failure);
    assert_eq!(event.details["status"], "failed");
}

/// Sans spectateur, une session de transfert dont l'agent a fini n'attend pas indéfiniment.
#[tokio::test]
async fn un_transfert_fini_sans_spectateur_expire() {
    use rmm_protocol::files::TransferDirection;

    let fx = fixture();
    let spec = transfer_spec(TransferDirection::FromAgent);
    let grant = fx
        .relay
        .open_transfer(&fx.scope, fx.machine, fx.agent, spec.clone())
        .await
        .expect("transfert ouvert");
    let id = grant.session_id;
    let order = fx.hub.transfer_order(id);
    let agent = fx.agent_leg();
    agent.hello(id, LegRole::Agent, &order.relay.token);
    fx.wait(id, |s| s.agent_attached).await;
    agent.send(RelayFrame::Close("transfert terminé".into()));
    agent.ends().await;
    fx.emit(AgentMessage::FileTransferResult(
        rmm_protocol::files::FileTransferResult {
            transfer_id: spec.transfer_id,
            session_id: Some(id),
            status: rmm_protocol::files::TransferStatus::Interrupted { received: 0 },
        },
    ));
    let event = fx.audited("file.download").await;
    assert_eq!(event.details["reason"], "aucun spectateur");
    assert_eq!(event.details["viewers_total"], 0);
    assert!(fx.relay.status(fx.scope.org_id(), id).is_none());
}

/// Reprise juste après une coupure : la nouvelle session (même `transfer_id`) s'ouvre pendant que
/// l'exécution supplantée rend encore son résultat. Ce résultat nomme son ancienne session : il ne
/// ferme pas la reprise et n'en fausse pas l'audit, et l'audit de l'ancienne reste `interrupted`.
#[tokio::test]
async fn le_resultat_de_l_execution_supplantee_ne_ferme_pas_la_reprise() {
    use rmm_protocol::files::{
        FileTransferResult, FilesControl, FilesError, FilesErrorCode, TransferDirection,
        TransferStatus,
    };

    let fx = fixture();
    let spec = transfer_spec(TransferDirection::ToAgent);
    let first = fx
        .relay
        .open_transfer(&fx.scope, fx.machine, fx.agent, spec.clone())
        .await
        .expect("transfert ouvert");
    let old = first.session_id;
    let old_order = fx.hub.transfer_order(old);
    let old_agent = fx.agent_leg();
    old_agent.hello(old, LegRole::Agent, &old_order.relay.token);
    fx.wait(old, |s| s.agent_attached).await;

    // Le technicien reprend aussitôt, l'ancienne session est encore ouverte.
    let resume = fx
        .relay
        .open_transfer(&fx.scope, fx.machine, fx.agent, spec.clone())
        .await
        .expect("reprise ouverte");
    let id = resume.session_id;
    // L'agent annule l'ancienne exécution : elle rend `interrupted` pour sa session, et un refus
    // de l'agent corrélé au seul transfert ne vise pas l'ancienne session déjà jointe.
    fx.emit(AgentMessage::FileTransferResult(FileTransferResult {
        transfer_id: spec.transfer_id,
        session_id: Some(old),
        status: TransferStatus::Interrupted { received: 3 },
    }));
    old_agent.send(RelayFrame::Close("transfert terminé".into()));
    tokio::time::sleep(WATCH_PERIOD * 2).await;
    assert!(
        fx.relay.status(fx.scope.org_id(), id).is_some(),
        "la reprise reste ouverte"
    );

    // La reprise se déroule ; son propre refus (exemple : `busy`) parvient à son spectateur.
    let order = fx.hub.transfer_order(id);
    let agent = fx.agent_leg();
    agent.hello(id, LegRole::Agent, &order.relay.token);
    fx.wait(id, |s| s.agent_attached).await;
    let error = FilesError::new(FilesErrorCode::Busy, "ce transfert est déjà en cours");
    agent.send(files_control(&FilesControl::Failed { error }));
    let mut viewer = fx.viewer_leg(&fx.scope, id);
    viewer.hello(id, LegRole::Viewer, resume.token.expose());
    match viewer.frame().await {
        RelayFrame::Control(json) => assert!(matches!(
            FilesControl::parse_from(&json, LegRole::Agent),
            Ok(FilesControl::Failed { error }) if error.code == FilesErrorCode::Busy
        )),
        other => panic!("failed attendu, reçu {other:?}"),
    }
    // L'ancienne session, sans spectateur, expire ; son audit garde son propre résultat.
    let event = fx.audited("file.upload").await;
    assert_eq!(event.details["session_id"], json!(old));
    assert_eq!(event.details["status"], "interrupted");
    assert_eq!(event.details["received"], 3);
}

// ---------------------------------------------------------------- machine désactivée ou retirée

/// Machine désactivée ou retirée : toutes ses sessions (terminal, bureau, fichiers) sont fermées,
/// chaque jambe reçoit la fin avec le motif et chaque fin est journalisée ; les sessions d'une
/// autre machine, ou de la même machine vue par une autre organisation, ne sont pas touchées.
#[tokio::test]
async fn fermer_les_sessions_d_une_machine_coupe_terminal_bureau_et_fichiers_et_rien_d_autre() {
    use rmm_protocol::files::TransferDirection;

    let fx = fixture();
    let (terminal_id, mut terminal_agent, mut terminal_viewer) = fx.connected().await;
    let (desktop_id, _grant, mut desktop_agent) = fx.desktop_with_agent().await;
    let transfer = fx
        .relay
        .open_transfer(
            &fx.scope,
            fx.machine,
            fx.agent,
            transfer_spec(TransferDirection::FromAgent),
        )
        .await
        .expect("transfert ouvert");

    // Une autre machine de la même organisation, et la même machine vue par une autre organisation.
    let other_machine: MachineId = "0e3c5a52-34f4-4f53-9c2e-3b9a2b5ad1c7"
        .parse()
        .expect("machine");
    let other = fx
        .relay
        .open_session(&fx.scope, other_machine, fx.agent, terminal())
        .await
        .expect("autre machine");
    let foreign_scope = technician(&org("org_b"), "usr_b");
    let foreign = fx
        .relay
        .open_session(&foreign_scope, fx.machine, fx.agent, terminal())
        .await
        .expect("autre organisation");
    assert_eq!(fx.relay.session_count(), 5);

    let closed =
        fx.relay
            .close_machine_sessions(fx.scope.org_id(), fx.machine, "machine désactivée");
    assert_eq!(closed, 3, "terminal, bureau et transfert de la machine");

    for peer in [
        &mut terminal_viewer,
        &mut terminal_agent,
        &mut desktop_agent,
    ] {
        let (code, reason) = peer.closed().await;
        assert_eq!(code, close_code::NORMAL);
        assert_eq!(reason, "machine désactivée");
    }
    let ids = [terminal_id, desktop_id, transfer.session_id];
    let waited = tokio::time::timeout(STEP, async {
        while fx.relay.session_count() > 2 || !ids.iter().all(|id| fx.hub.closed(*id)) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(
        waited.is_ok(),
        "sessions de la machine retirées, agent prévenu"
    );
    for id in ids {
        assert!(fx.relay.status(fx.scope.org_id(), id).is_none());
    }
    assert!(
        fx.relay
            .status(fx.scope.org_id(), other.session_id)
            .is_some()
    );
    assert!(
        fx.relay
            .status(foreign_scope.org_id(), foreign.session_id)
            .is_some()
    );

    let terminal_close = fx.audited("terminal.close").await;
    assert_eq!(terminal_close.details["reason"], "machine désactivée");
    let desktop_close = fx.audited("desktop.close").await;
    assert_eq!(desktop_close.details["reason"], "machine désactivée");
    terminal_agent.ends().await;
    terminal_viewer.ends().await;
    desktop_agent.ends().await;
}

/// Fonctionnalité coupée pour l'organisation (ADR 0026) : ses sessions de cette nature sont fermées
/// sur toutes ses machines, avec le motif ; les autres natures et les autres organisations restent.
#[tokio::test]
async fn fermer_les_sessions_d_une_nature_dans_l_organisation_ne_touche_rien_d_autre() {
    let fx = fixture();
    let (terminal_id, mut terminal_agent, mut terminal_viewer) = fx.connected().await;
    let (desktop_id, _grant, _desktop_agent) = fx.desktop_with_agent().await;
    let other_machine: MachineId = "0e3c5a52-34f4-4f53-9c2e-3b9a2b5ad1c7"
        .parse()
        .expect("machine");
    let other = fx
        .relay
        .open_session(&fx.scope, other_machine, fx.agent, terminal())
        .await
        .expect("terminal d'une autre machine");
    let foreign_scope = technician(&org("org_b"), "usr_b");
    let foreign = fx
        .relay
        .open_session(&foreign_scope, fx.machine, fx.agent, terminal())
        .await
        .expect("autre organisation");

    let closed = fx.relay.close_org_sessions(
        fx.scope.org_id(),
        ChannelKind::Terminal,
        "terminal désactivé pour l'organisation",
    );
    assert_eq!(closed, 2, "les deux terminaux de l'organisation");

    for peer in [&mut terminal_viewer, &mut terminal_agent] {
        let (code, reason) = peer.closed().await;
        assert_eq!(code, close_code::NORMAL);
        assert_eq!(reason, "terminal désactivé pour l'organisation");
    }
    let waited = tokio::time::timeout(STEP, async {
        while fx.relay.status(fx.scope.org_id(), terminal_id).is_some()
            || fx
                .relay
                .status(fx.scope.org_id(), other.session_id)
                .is_some()
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(waited.is_ok(), "terminaux de l'organisation retirés");
    assert!(fx.relay.status(fx.scope.org_id(), desktop_id).is_some());
    assert!(
        fx.relay
            .status(foreign_scope.org_id(), foreign.session_id)
            .is_some()
    );
    let terminal_close = fx.audited("terminal.close").await;
    assert_eq!(
        terminal_close.details["reason"],
        "terminal désactivé pour l'organisation"
    );
}

/// ADR 0006 point 7 : l'acceptation d'un consentement redemandé en cours de session de bureau est
/// journalisée (`desktop.consent`, au nom de l'agent qui rapporte la décision de l'utilisateur),
/// comme l'annonce en mode `notify` ; la question (`asking`) ne l'est pas, et le contrôle parvient
/// toujours au technicien.
#[tokio::test]
async fn l_acceptation_d_un_consentement_redemande_est_journalisee() {
    use rmm_protocol::desktop::ConsentState;

    let fx = fixture();
    let (id, grant, agent) = fx.desktop_with_agent().await;
    let mut viewer = fx.join(id, grant.token.expose());
    fx.wait(id, |s| s.viewers == 1).await;

    for state in [ConsentState::Asking, ConsentState::Granted] {
        agent.desktop(&DesktopControl::Consent { state });
        // Les contrôles passent avant la première image clé ; d'autres trames peuvent précéder.
        loop {
            if let RelayFrame::Control(json) = viewer.frame().await
                && let Ok(DesktopControl::Consent { state: seen }) =
                    DesktopControl::parse_from(&json, LegRole::Agent)
            {
                assert_eq!(seen, state);
                break;
            }
        }
    }

    let consent = fx.audited("desktop.consent").await;
    assert_eq!(consent.details["state"], "granted");
    assert_eq!(consent.details["session_id"], json!(id));
    assert_eq!(
        consent.target_id.as_deref(),
        Some(fx.machine.to_string().as_str())
    );
    let recorded = fx.audit.find("desktop.consent");
    assert_eq!(recorded.len(), 1, "la question seule n'est pas journalisée");
    let (org, actor, _) = &recorded[0];
    assert_eq!(org.as_str(), "org_a");
    assert!(actor.starts_with("Agent("), "au nom de l'agent : {actor}");
}

/// #113 : décision du relais sur un contrôle `consent` de l'agent. Une répétition n'écrit rien ;
/// le mode `notify` seul et une vraie re-demande (`asking` puis `granted`) restent journalisés ;
/// au-delà du seau de la session, la transition est refusée.
#[test]
fn seules_les_transitions_de_consentement_sont_journalisees_dans_la_limite_du_seau() {
    use rmm_protocol::desktop::ConsentState::{Asking, Granted, Notified};

    let now = Instant::now();
    let mut notify = ConsentAudit::new(now);
    assert_eq!(
        notify.admit(Notified, now),
        ConsentVerdict::Audit,
        "notify seul"
    );
    assert_eq!(
        notify.admit(Notified, now),
        ConsentVerdict::Skip,
        "répétition"
    );

    let mut ask = ConsentAudit::new(now);
    for _ in 0..2 {
        assert_eq!(ask.admit(Asking, now), ConsentVerdict::Skip, "question");
        assert_eq!(
            ask.admit(Granted, now),
            ConsentVerdict::Audit,
            "re-demande acceptée"
        );
        assert_eq!(ask.admit(Granted, now), ConsentVerdict::Skip, "répétition");
    }

    let mut flood = ConsentAudit::new(now);
    let mut audited = 0;
    let mut exceeded = 0;
    for _ in 0..1_000 {
        flood.admit(Asking, now);
        match flood.admit(Granted, now) {
            ConsentVerdict::Audit => audited += 1,
            ConsentVerdict::Exceeded => exceeded += 1,
            ConsentVerdict::Skip => panic!("une transition n'est pas une répétition"),
        }
    }
    assert_eq!(audited, 30, "rafale du seau");
    assert_eq!(exceeded, 970);
    let later = now + Duration::from_secs(10);
    flood.admit(Asking, later);
    assert_eq!(
        flood.admit(Granted, later),
        ConsentVerdict::Audit,
        "un jeton par 10 s"
    );
}

/// #113 : un agent qui répète `consent` `granted` en boucle ne fait écrire qu'**une** entrée
/// `desktop.consent` : seule une transition d'état est journalisée.
#[tokio::test]
async fn un_consentement_repete_par_l_agent_n_est_journalise_qu_une_fois() {
    use rmm_protocol::desktop::{ConsentState, DesktopKind};

    let fx = fixture();
    let (id, grant, agent) = fx.desktop_with_agent().await;
    let _viewer = fx.join(id, grant.token.expose());
    fx.wait(id, |s| s.viewers == 1).await;

    for _ in 0..1_000 {
        agent.desktop(&DesktopControl::Consent {
            state: ConsentState::Granted,
        });
    }
    // La jambe agent traite ses trames dans l'ordre : une fois ce changement de bureau retenu,
    // toute la rafale qui le précède l'a été.
    agent.desktop(&DesktopControl::DesktopChanged {
        desktop: DesktopKind::Secure,
    });
    fx.agent_frames_handled(id).await;

    assert_eq!(
        fx.audit.find("desktop.consent").len(),
        1,
        "une répétition du même état n'écrit rien"
    );
    assert!(
        fx.relay.status(fx.scope.org_id(), id).is_some(),
        "session ouverte"
    );
}

/// #113 : une alternance `asking` / `granted` en boucle passe le dédoublonnage (chaque `granted`
/// est une transition) mais reste sous le seau d'audit de la session (rafale de 30, comme la
/// passerelle depuis #4) ; au-delà, la session est fermée plutôt que de diffuser un consentement
/// sans trace d'audit.
#[tokio::test]
async fn une_alternance_de_consentements_reste_sous_le_plafond_puis_ferme_la_session() {
    use rmm_protocol::desktop::ConsentState;

    let fx = fixture();
    let (id, grant, agent) = fx.desktop_with_agent().await;
    let _viewer = fx.join(id, grant.token.expose());
    fx.wait(id, |s| s.viewers == 1).await;

    for _ in 0..1_000 {
        for state in [ConsentState::Asking, ConsentState::Granted] {
            let frame = RelayFrame::Control(
                DesktopControl::Consent { state }
                    .to_json()
                    .expect("encodage"),
            );
            if !agent.try_send(frame) {
                break;
            }
        }
    }

    let closed = fx.audited("desktop.close").await;
    assert_eq!(
        closed.details["reason"],
        "trop de consentements de l'agent : session fermée"
    );
    let logged = fx.audit.find("desktop.consent").len();
    // Rafale de 30 ; la recharge (0,1/s) ne rend pas un jeton pendant un test de quelques secondes.
    assert!(
        (30..=31).contains(&logged),
        "entrées desktop.consent bornées par le seau : {logged}"
    );
}

/// Format stable du motif d'un refus dans la trame de fin, lu par la console : l'étiquette, et pour
/// `display_unavailable` sa cause (`display_unavailable (<cause>)`), jamais le détail libre.
#[test]
fn le_motif_d_un_refus_porte_la_cause_d_un_affichage_indisponible_sans_son_detail() {
    use rmm_protocol::messages::DisplayFailure;

    let session = SessionId::new_random();
    let refused = |reason: ChannelRefusal| {
        refusal_reason(
            &AgentMessage::ChannelRefused {
                session_id: session,
                reason,
            },
            session,
        )
        .expect("motif")
    };
    assert_eq!(
        refused(ChannelRefusal::ConsentDenied),
        "refusée par l'agent : consent_denied"
    );
    assert_eq!(
        refused(ChannelRefusal::WaylandSession),
        "refusée par l'agent : wayland_session"
    );
    for (cause, label) in [
        (DisplayFailure::DisplayInvalid, "display_invalid"),
        (DisplayFailure::DisplayUnreachable, "display_unreachable"),
        (
            DisplayFailure::AuthorizationRefused,
            "authorization_refused",
        ),
        (DisplayFailure::UnsupportedFormat, "unsupported_format"),
        (DisplayFailure::HelperExited, "helper_exited"),
        (DisplayFailure::HelperLaunchFailed, "helper_launch_failed"),
        (
            DisplayFailure::ScreenRecordingDenied,
            "screen_recording_denied",
        ),
        (DisplayFailure::AccessibilityDenied, "accessibility_denied"),
        (DisplayFailure::CompositorRefused, "compositor_refused"),
        (DisplayFailure::PipewireUnavailable, "pipewire_unavailable"),
        (DisplayFailure::SessionLocked, "session_locked"),
        (DisplayFailure::Other, "other"),
    ] {
        let reason = refused(ChannelRefusal::DisplayUnavailable {
            cause,
            detail: "XAUTHORITY=/run/user/1000/secret".into(),
        });
        assert_eq!(
            reason,
            format!("refusée par l'agent : display_unavailable ({label})")
        );
        assert!(!reason.contains("XAUTHORITY"), "détail jamais transmis");
    }
    assert_eq!(
        refused(ChannelRefusal::Failed { detail: "x".into() }),
        "refusée par l'agent : failed"
    );
    assert_eq!(
        refusal_reason(
            &AgentMessage::ChannelRefused {
                session_id: SessionId::new_random(),
                reason: ChannelRefusal::ConsentDenied,
            },
            session,
        ),
        None,
        "refus d'une autre session"
    );
}

// ---------------------------------------------------------------- spectateur interne (ADR 0022)

/// Image clé JPEG (tuiles du repli des agents) d'une couleur unie.
fn jpeg_keyframe(width: u16, height: u16, rgb: [u8; 3]) -> RelayFrame {
    use rmm_desktop::pipeline::FrameEncoder;
    use rmm_protocol::desktop::{VideoCodec, VideoFrame, VideoFrameHeader};
    let mut frame = rmm_desktop::pixels::Frame::new(u32::from(width), u32::from(height));
    for px in frame.data.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&[rgb[2], rgb[1], rgb[0], 255]);
    }
    let mut encoder: Box<dyn FrameEncoder> = Box::new(rmm_desktop::jpeg::JpegTiles::new());
    let encoded = encoder
        .encode(&frame, true, 20_000, 30)
        .expect("encodage")
        .expect("image");
    RelayFrame::Data(
        VideoFrame {
            header: VideoFrameHeader {
                codec: VideoCodec::JpegTiles,
                keyframe: true,
                screen: rmm_protocol::desktop::ALL_SCREENS,
                width,
                height,
                timestamp_us: 1,
                input_seq: 0,
            },
            body: encoded.data,
        }
        .encode(),
    )
}

impl Fixture {
    /// Session de bureau retirée du relais, fin journalisée.
    async fn desktop_gone(&self) {
        let waited = tokio::time::timeout(STEP, async {
            while self.relay.session_count() > 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(waited.is_ok(), "session retirée");
        self.audited("desktop.close").await;
    }
}

impl Peer {
    /// Prochain contrôle de bureau reçu, en sautant les autres trames.
    async fn next_desktop_control(
        &mut self,
        wanted: impl Fn(&DesktopControl) -> bool,
    ) -> DesktopControl {
        loop {
            if let RelayFrame::Control(json) = self.frame().await {
                let control: DesktopControl = serde_json::from_slice(&json).expect("contrôle");
                if wanted(&control) {
                    return control;
                }
            }
        }
    }
}

/// Spec MCP v2 §10 : le spectateur interne est une jambe spectateur ordinaire (jeton, image clé à
/// l'arrivée, `desktop.join`) ; il reconstitue l'image et rend une capture réduite ; ses entrées
/// arrivent à l'agent comme celles d'un navigateur.
#[tokio::test(flavor = "multi_thread")]
async fn le_spectateur_interne_rend_une_capture_et_envoie_les_entrees_de_l_agent_ia() {
    use crate::ai_viewer::input::{Basis, InputCounter, key_combo};
    use rmm_protocol::desktop::{MouseButton, ScreenInfo};

    let fx = fixture();
    let (id, _grant, mut agent) = fx.desktop_with_agent().await;
    let viewer = fx
        .relay
        .attach_ai_viewer(fx.scope.clone(), id)
        .expect("spectateur interne");
    fx.wait(id, |s| s.viewers == 1).await;
    fx.audited("desktop.join").await;
    // Comme pour un navigateur : une image clé est demandée à l'arrivée.
    agent
        .next_desktop_control(|c| *c == DesktopControl::RequestKeyframe)
        .await;
    let screens = vec![ScreenInfo {
        index: 0,
        name: "Écran 1".into(),
        x: 0,
        y: 0,
        width: 3200,
        height: 900,
        primary: true,
    }];
    agent.desktop(&DesktopControl::Screens {
        screens: screens.clone(),
        selected: None,
    });
    agent.send(jpeg_keyframe(3200, 900, [10, 120, 200]));
    let shot = viewer.screenshot(1568, STEP).await.expect("capture");
    assert_eq!((shot.width, shot.height), (1568, 441));
    assert_eq!((shot.frame.width, shot.frame.height), (3200, 900));
    assert!(shot.png.starts_with(&[0x89, b'P', b'N', b'G']));
    assert_eq!(
        viewer.screens().map(|s| s.screens),
        Some(screens),
        "écrans annoncés par l'agent"
    );

    // Clic au centre de la capture → centre de l'image reçue.
    let basis = Basis {
        shot_width: shot.width,
        shot_height: shot.height,
        frame_width: shot.frame.width,
        frame_height: shot.frame.height,
    };
    let at = basis.to_frame(784, 220).expect("coordonnées");
    assert_eq!(at, (1601, 450));
    let mut counter = InputCounter::default();
    let click = counter.click(at, MouseButton::Left, false);
    let mut sent = 0;
    viewer.send(&click, &mut sent).await.expect("clic");
    assert_eq!(sent, click.len(), "chaque entrée remise est comptée");
    let moved = agent
        .next_desktop_control(|c| matches!(c, DesktopControl::PointerMove { .. }))
        .await;
    assert!(matches!(
        moved,
        DesktopControl::PointerMove {
            x: 1601,
            y: 450,
            ..
        }
    ));
    for down in [true, false] {
        let button = agent
            .next_desktop_control(|c| matches!(c, DesktopControl::PointerButton { .. }))
            .await;
        assert!(
            matches!(button, DesktopControl::PointerButton { button: MouseButton::Left, down: d, x: 1601, y: 450, .. } if d == down),
            "{button:?}"
        );
    }
    viewer
        .send(
            &counter.keys(&key_combo("ctrl+c").expect("combinaison")),
            &mut sent,
        )
        .await
        .expect("touches");
    let key = agent
        .next_desktop_control(|c| matches!(c, DesktopControl::Key { .. }))
        .await;
    assert!(
        matches!(key, DesktopControl::Key { ref code, down: true, .. } if code == "ControlLeft")
    );
    // Jamais de Ctrl+Alt+Suppr ni de presse-papiers, même demandé directement.
    for forbidden in [
        DesktopControl::SecureAttention,
        DesktopControl::Clipboard { text: "x".into() },
    ] {
        let mut refused = 0;
        assert!(viewer.send(&[forbidden], &mut refused).await.is_err());
        assert_eq!(refused, 0, "rien n'est parti");
    }

    // Une capture « après l'action » attend l'image suivante.
    let before = viewer.frames_applied();
    agent.send(jpeg_keyframe(3200, 900, [200, 20, 20]));
    assert!(viewer.wait_frame_after(before, STEP).await);
    let after = viewer.screenshot(1568, STEP).await.expect("capture");
    assert_ne!(after.sha256, shot.sha256);

    // Quitter sans terminer : la session reste pour les techniciens qui regardent.
    viewer.leave(false, "fin de la session de l'agent IA").await;
    fx.wait(id, |s| s.viewers == 0).await;
    assert!(fx.relay.status(fx.scope.org_id(), id).is_some());
}

/// Un refus de consentement (ou toute fin de session) est vu par le spectateur interne, avec son
/// motif ; une session d'une autre organisation n'accepte pas de spectateur interne.
#[tokio::test(flavor = "multi_thread")]
async fn le_spectateur_interne_voit_la_fin_et_ne_traverse_pas_les_organisations() {
    let fx = fixture();
    let (id, _grant, _agent) = fx.desktop_with_agent().await;
    let other = technician(&org("org_b"), "usr_b");
    assert!(matches!(
        fx.relay.attach_ai_viewer(other, id),
        Err(AiViewerError::Relay(RelayError::NotFound))
    ));
    let viewer = fx
        .relay
        .attach_ai_viewer(fx.scope.clone(), id)
        .expect("spectateur interne");
    fx.wait(id, |s| s.viewers == 1).await;
    fx.emit(AgentMessage::ChannelRefused {
        session_id: id,
        reason: ChannelRefusal::ConsentDenied,
    });
    let reason = tokio::time::timeout(STEP, viewer.wait_closed())
        .await
        .expect("fin vue dans le délai");
    assert!(reason.contains("consent_denied"), "{reason}");
    assert!(matches!(
        viewer.screenshot(1568, STEP).await,
        Err(AiViewerError::Closed(_))
    ));
    // Session finie : aucune entrée ne part, et le compte le dit (issue #91).
    let mut sent = 0;
    assert!(matches!(
        viewer
            .send(&[DesktopControl::RequestKeyframe], &mut sent)
            .await,
        Err(AiViewerError::Closed(_))
    ));
    assert_eq!(sent, 0);
    fx.desktop_gone().await;
}

/// Terminer la session de l'agent IA la termine pour tous (trame de fin du relais).
#[tokio::test(flavor = "multi_thread")]
async fn le_spectateur_interne_peut_terminer_la_session_pour_tous() {
    let fx = fixture();
    let (id, grant, _agent) = fx.desktop_with_agent().await;
    let mut human = fx.join(id, grant.token.expose());
    let viewer = fx
        .relay
        .attach_ai_viewer(fx.scope.clone(), id)
        .expect("spectateur interne");
    fx.wait(id, |s| s.viewers == 2).await;
    viewer.leave(true, "session de l'agent IA arrêtée").await;
    loop {
        if let RelayFrame::Close(reason) = human.frame().await {
            assert!(reason.contains("spectateur"), "{reason}");
            break;
        }
    }
    fx.desktop_gone().await;
    assert!(viewer.closed().is_some());
}

// ---------------------------------------------------------------- enregistrement (ADR 0024)

/// Réglages des tests d'enregistrement : lots au fil de l'eau, fin de session rapide.
fn recording_config(limits: RecordingLimits) -> RelayConfig {
    RelayConfig {
        recording: limits,
        ..config()
    }
}

fn kinds(events: &[serde_json::Value]) -> Vec<String> {
    events
        .iter()
        .map(|e| e[1].as_str().expect("code").to_owned())
        .collect()
}

/// Ferme la session côté agent et attend sa fin (enregistrement clos avant `terminal.close`).
async fn end_session(fx: &Fixture, id: SessionId, agent: Peer, mut viewer: Peer) {
    agent.send(RelayFrame::Close("fin".into()));
    viewer.closed().await;
    fx.gone(id).await;
    agent.ends().await;
    viewer.ends().await;
}

#[tokio::test]
async fn une_session_terminal_est_enregistree_sorties_entrees_et_redimensionnements() {
    let fx = fixture();
    let (id, mut agent, mut viewer) = fx.connected().await;

    agent.send(RelayFrame::Data(b"PS C:\\> ".to_vec()));
    assert_eq!(data(viewer.frame().await), b"PS C:\\> ");
    viewer.send(RelayFrame::Data(b"Get-Date\r".to_vec()));
    assert_eq!(data(agent.frame().await), b"Get-Date\r");
    viewer.control(&TerminalControl::Resize {
        cols: 132,
        rows: 50,
    });
    agent.frame().await;
    agent.control(&TerminalControl::Exited { exit_code: Some(0) });
    viewer.frame().await;
    end_session(&fx, id, agent, viewer).await;

    // Ouvert au nom de l'ouvreur, avec le shell, le contexte et la taille initiale.
    let created = lock(&fx.recordings.created).clone();
    assert_eq!(created.len(), 1);
    let (org, actor, recording) = &created[0];
    assert_eq!(org.as_str(), "org_a");
    assert_eq!(actor, "usr_a");
    assert_eq!(recording.id, id.0);
    assert_eq!(recording.machine_id, fx.machine);
    assert_eq!((recording.cols, recording.rows), (80, 24));
    assert_eq!(recording.shell, Shell::Bash);

    let events = fx.recordings.events(id);
    assert_eq!(kinds(&events), ["o", "i", "r", "x"], "{events:?}");
    assert_eq!(event_bytes(&events[0]), b"PS C:\\> ");
    assert_eq!(event_bytes(&events[1]), b"Get-Date\r");
    assert_eq!(events[1][3], "usr_a", "auteur de la saisie");
    assert_eq!(events[2][2], "132x50");
    assert_eq!(events[3][2], 0);
    // Horodatage en millisecondes depuis l'ouverture, croissant.
    let times: Vec<u64> = events.iter().map(|e| e[0].as_u64().expect("ms")).collect();
    assert!(times.windows(2).all(|w| w[0] <= w[1]), "{times:?}");

    let closed = fx.recordings.closed(id).expect("enregistrement clos");
    assert_eq!(closed.bytes_out, 8);
    assert_eq!(closed.bytes_in, 9);
    assert!(!closed.truncated);

    let open = fx.audit.find("terminal.open").remove(0).2;
    assert_eq!(open.details["recorded"], true);
    let close = fx.audit.find("terminal.close").remove(0).2;
    assert_eq!(close.details["recording_id"], id.0.to_string());
    assert!(fx.audit.find("terminal.recording.degraded").is_empty());
}

#[tokio::test]
async fn chaque_saisie_porte_l_utilisateur_qui_l_a_tapee() {
    let fx = fixture();
    let (id, mut agent, first) = fx.connected().await;
    let grant = fx.relay.grant_viewer(&fx.scope, id).expect("second jeton");
    assert!(
        grant.recorded,
        "le second spectateur sait que la session est enregistrée"
    );
    let other = technician(fx.scope.org_id(), "usr_b");
    let second = fx.viewer_leg(&other, id);
    second.hello(id, LegRole::Viewer, grant.token.expose());
    fx.wait(id, |s| s.viewers == 2 && s.recorded).await;

    first.send(RelayFrame::Data(b"whoami\r".to_vec()));
    agent.frame().await;
    second.send(RelayFrame::Data(b"exit\r".to_vec()));
    agent.frame().await;
    second.tx.send(Incoming::Close).expect("jambe");
    second.ends().await;
    end_session(&fx, id, agent, first).await;

    let inputs: Vec<(Vec<u8>, String)> = fx
        .recordings
        .events(id)
        .iter()
        .filter(|e| e[1] == "i")
        .map(|e| (event_bytes(e), e[3].as_str().expect("auteur").to_owned()))
        .collect();
    assert_eq!(
        inputs,
        [
            (b"whoami\r".to_vec(), "usr_a".to_owned()),
            (b"exit\r".to_vec(), "usr_b".to_owned())
        ]
    );
}

#[tokio::test]
async fn les_lots_partent_au_delai_puis_a_la_taille() {
    // Au délai : un événement isolé est écrit pendant la session, sans attendre la fin.
    let fx = fixture_with(recording_config(RecordingLimits {
        flush_interval: Duration::from_millis(50),
        flush_bytes: 1024 * 1024,
        ..RecordingLimits::default()
    }));
    let (id, agent, mut viewer) = fx.connected().await;
    agent.send(RelayFrame::Data(b"bonjour".to_vec()));
    viewer.frame().await;
    let waited = tokio::time::timeout(STEP, async {
        while fx.recordings.chunks_of(id).is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(waited.is_ok(), "lot écrit au délai, session ouverte");
    assert!(fx.relay.status(fx.scope.org_id(), id).is_some());
    end_session(&fx, id, agent, viewer).await;

    // À la taille : un long délai, de petits lots.
    let fx = fixture_with(recording_config(RecordingLimits {
        flush_interval: Duration::from_secs(600),
        flush_bytes: 200,
        ..RecordingLimits::default()
    }));
    let (id, agent, mut viewer) = fx.connected().await;
    for i in 0..20 {
        agent.send(RelayFrame::Data(
            format!("ligne {i:02} de sortie\r\n").into_bytes(),
        ));
        viewer.frame().await;
    }
    let waited = tokio::time::timeout(STEP, async {
        while fx.recordings.chunks_of(id).len() < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(waited.is_ok(), "plusieurs lots avant la fin, à la taille");
    end_session(&fx, id, agent, viewer).await;
    let chunks = fx.recordings.chunks_of(id);
    let seqs: Vec<u32> = chunks.iter().map(|(seq, ..)| *seq).collect();
    assert_eq!(
        seqs,
        (0..u32::try_from(seqs.len()).expect("nombre")).collect::<Vec<_>>()
    );
    // Compteurs croissants, portés par chaque lot.
    assert!(
        chunks
            .windows(2)
            .all(|w| w[0].2.bytes_out <= w[1].2.bytes_out)
    );
    let outputs: Vec<u8> = fx
        .recordings
        .events(id)
        .iter()
        .filter(|e| e[1] == "o")
        .flat_map(event_bytes)
        .collect();
    let expected: Vec<u8> = (0..20)
        .flat_map(|i| format!("ligne {i:02} de sortie\r\n").into_bytes())
        .collect();
    assert_eq!(outputs, expected, "rien de perdu ni de réordonné");
}

#[tokio::test]
async fn au_dela_du_plafond_la_sortie_n_est_plus_enregistree_mais_les_saisies_si() {
    let fx = fixture_with(recording_config(RecordingLimits {
        max_output_bytes: 10,
        ..RecordingLimits::default()
    }));
    let (id, mut agent, mut viewer) = fx.connected().await;
    agent.send(RelayFrame::Data(b"123456".to_vec()));
    agent.send(RelayFrame::Data(b"abcdef".to_vec()));
    // La session, elle, n'est pas touchée.
    assert_eq!(data(viewer.frame().await), b"123456");
    assert_eq!(data(viewer.frame().await), b"abcdef");
    viewer.send(RelayFrame::Data(b"ls\r".to_vec()));
    agent.frame().await;
    agent.send(RelayFrame::Data(b"encore".to_vec()));
    viewer.frame().await;
    end_session(&fx, id, agent, viewer).await;

    let events = fx.recordings.events(id);
    assert_eq!(kinds(&events), ["o", "o", "m", "i"], "{events:?}");
    assert_eq!(event_bytes(&events[1]), b"abcd");
    assert_eq!(events[2][2], "output_limit");
    assert_eq!(event_bytes(&events[3]), b"ls\r");
    let closed = fx.recordings.closed(id).expect("clos");
    assert_eq!(closed.bytes_out, 10);
    assert_eq!(closed.bytes_in, 3);
    assert!(closed.truncated);
    // #55 : le plafond atteint laisse une trace dans le journal d'audit, et la fin le dit.
    let degraded = fx.audit.find("terminal.recording.degraded");
    assert_eq!(degraded.len(), 1, "{degraded:?}");
    assert_eq!(degraded[0].2.details["reason"], "output_limit");
    assert_eq!(degraded[0].2.outcome, Outcome::Failure);
    let close = fx.audit.find("terminal.close").remove(0).2;
    assert_eq!(close.details["recording_truncated"], true);
}

/// #55 : une première dégradation (base en échec) ne masque pas le plafond de sortie atteint
/// ensuite.
#[tokio::test]
async fn le_plafond_de_sortie_est_journalise_meme_apres_une_autre_degradation() {
    let recordings = Arc::new(MemoryRecordings::default());
    recordings
        .fail_appends
        .store(true, std::sync::atomic::Ordering::Release);
    let fx = fixture_recording(
        recording_config(RecordingLimits {
            flush_bytes: 1,
            max_output_bytes: 10,
            ..RecordingLimits::default()
        }),
        recordings,
    );
    let (id, agent, mut viewer) = fx.connected().await;
    agent.send(RelayFrame::Data(b"12345".to_vec()));
    viewer.frame().await;
    let waited = tokio::time::timeout(STEP, async {
        while fx.audit.find("terminal.recording.degraded").is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(waited.is_ok(), "base en échec journalisée");
    agent.send(RelayFrame::Data(b"abcdefghij".to_vec()));
    viewer.frame().await;
    end_session(&fx, id, agent, viewer).await;

    let mut reasons: Vec<String> = fx
        .audit
        .find("terminal.recording.degraded")
        .iter()
        .map(|(_, _, event)| event.details["reason"].as_str().expect("motif").to_owned())
        .collect();
    reasons.sort();
    assert_eq!(reasons, ["database_error", "output_limit"]);
}

/// #51 : les saisies enregistrées ont un plafond. Celle qui le dépasserait n'atteint pas l'agent,
/// la session est fermée, l'enregistrement porte le repère `input_limit` et la perte est auditée.
#[tokio::test]
async fn au_plafond_des_saisies_la_session_est_fermee_et_rien_ne_passe_sans_trace() {
    // Deux saisies d'un octet tiennent, pas une troisième.
    let one = crate::recording::input_cost(2, "usr_a".len());
    let fx = fixture_with(recording_config(RecordingLimits {
        max_input_bytes: 2 * one + one / 2,
        ..RecordingLimits::default()
    }));
    let (id, mut agent, mut viewer) = fx.connected().await;
    viewer.send(RelayFrame::Data(b"a".to_vec()));
    assert_eq!(data(agent.frame().await), b"a");
    viewer.send(RelayFrame::Data(b"b".to_vec()));
    assert_eq!(data(agent.frame().await), b"b");
    viewer.send(RelayFrame::Data(b"c".to_vec()));
    // L'agent ne reçoit pas `c` : seulement la fin de la session.
    match agent.frame().await {
        RelayFrame::Close(_) => {}
        other => panic!("fin de session attendue, reçu {other:?}"),
    }
    loop {
        if let RelayFrame::Close(reason) = viewer.frame().await {
            assert!(reason.contains("plafond des saisies"), "{reason}");
            break;
        }
    }
    fx.gone(id).await;
    viewer.ends().await;

    let events = fx.recordings.events(id);
    assert_eq!(kinds(&events), ["i", "i", "m"], "{events:?}");
    assert_eq!(events[2][2], "input_limit");
    let closed = fx.recordings.closed(id).expect("clos");
    assert_eq!(closed.bytes_in, 2);
    assert!(closed.truncated);
    let degraded = fx.audit.find("terminal.recording.degraded");
    assert_eq!(degraded.len(), 1, "{degraded:?}");
    assert_eq!(degraded[0].2.details["reason"], "input_limit");
    let close = fx.audit.find("terminal.close").remove(0).2;
    assert!(
        close.details["reason"]
            .as_str()
            .is_some_and(|r| r.contains("plafond des saisies"))
    );
    assert_eq!(close.details["recording_truncated"], true);
}

/// #51 : plafond par défaut, débit soutenu d'un spectateur : ce qui est enregistré reste sous le
/// plafond, quelle que soit la quantité envoyée.
#[tokio::test(flavor = "multi_thread")]
async fn un_spectateur_ne_depasse_jamais_le_plafond_des_saisies() {
    let fx = fixture_with(recording_config(RecordingLimits {
        max_input_bytes: 64 * 1024,
        ..RecordingLimits::default()
    }));
    let (id, _agent, viewer) = fx.connected().await;
    // 256 Kio envoyés en trames de 4 Kio : quatre fois le plafond.
    for _ in 0..64 {
        if viewer
            .tx
            .send(Incoming::Binary(Bytes::from(
                RelayFrame::Data(vec![b'x'; 4096]).encode(),
            )))
            .is_err()
        {
            break;
        }
    }
    fx.gone(id).await;
    viewer.ends().await;
    let closed = fx.recordings.closed(id).expect("clos");
    assert!(closed.truncated);
    assert!(closed.bytes_in > 0);
    assert!(closed.bytes_in <= 64 * 1024, "{}", closed.bytes_in);
    let written: usize = fx
        .recordings
        .chunks_of(id)
        .iter()
        .map(|(_, data, _)| data.len())
        .sum();
    assert!(written <= 64 * 1024 + 1024, "{written} octets écrits");
}

/// #28 : l'arrivée d'un spectateur est en échec fermé (journal indisponible : jambe refusée, rien
/// ne lui est servi) ; son départ est journalisé à son nom avec sa durée.
#[tokio::test]
async fn arrivee_refusee_sans_trace_et_depart_journalise_avec_sa_duree() {
    let fx = fixture();
    let (id, _agent, first) = fx.connected().await;

    // Journal indisponible pour les arrivées : le second spectateur est refusé.
    lock(&fx.audit.failing).insert("terminal.join".to_owned());
    let grant = fx.relay.grant_viewer(&fx.scope, id).expect("second jeton");
    let other = technician(fx.scope.org_id(), "usr_b");
    let mut second = fx.viewer_leg(&other, id);
    second.hello(id, LegRole::Viewer, grant.token.expose());
    let (code, _) = second.closed().await;
    assert_eq!(code, close_code::INTERNAL);
    second.ends().await;
    fx.wait(id, |s| s.viewers == 1).await;
    lock(&fx.audit.failing).clear();

    // Départ du premier : `terminal.leave` à son nom, avec sa durée.
    tokio::time::sleep(Duration::from_millis(30)).await;
    first.tx.send(Incoming::Close).expect("jambe");
    first.ends().await;
    let leaves = fx.audit.find("terminal.leave");
    assert_eq!(
        leaves.len(),
        1,
        "seul le spectateur admis part : {leaves:?}"
    );
    let (org, actor, leave) = &leaves[0];
    assert_eq!(org.as_str(), "org_a");
    assert!(actor.contains("usr_a"), "{actor}");
    assert_eq!(
        leave.target_id.as_deref(),
        Some(fx.machine.to_string().as_str())
    );
    assert_eq!(leave.details["session_id"], id.0.to_string());
    assert!(leave.details["duration_ms"].as_u64().expect("durée") >= 30);
    assert_eq!(fx.audit.find("terminal.join").len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn file_saturee_la_session_n_attend_pas_et_l_enregistrement_est_tronque() {
    let recordings = Arc::new(MemoryRecordings::default());
    // Base lente : chaque lot met 300 ms ; file de deux trames.
    *lock(&recordings.append_delay) = Some(Duration::from_millis(300));
    let fx = fixture_recording(
        recording_config(RecordingLimits {
            flush_bytes: 1,
            queue_frames: 2,
            ..RecordingLimits::default()
        }),
        recordings,
    );
    let (id, agent, mut viewer) = fx.connected().await;
    let started = Instant::now();
    for i in 0..50u8 {
        agent.send(RelayFrame::Data(vec![b'a' + i % 26; 32]));
    }
    for _ in 0..50 {
        assert_eq!(data(viewer.frame().await).len(), 32);
    }
    // 50 lots de 300 ms auraient pris 15 s : le spectateur a tout reçu bien avant.
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "la session a attendu l'enregistrement"
    );
    let waited = tokio::time::timeout(STEP, async {
        while fx.audit.find("terminal.recording.degraded").is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(waited.is_ok(), "dégradation journalisée pendant la session");
    end_session(&fx, id, agent, viewer).await;

    let degraded = fx.audit.find("terminal.recording.degraded");
    assert_eq!(degraded.len(), 1, "journalisée une fois");
    let (org, _, event) = &degraded[0];
    assert_eq!(org.as_str(), "org_a");
    assert_eq!(event.details["reason"], "queue_full");
    assert_eq!(event.outcome, Outcome::Failure);
    let closed = fx.recordings.closed(id).expect("clos");
    assert!(closed.truncated);
    assert!(closed.bytes_out < 50 * 32, "des trames ont été perdues");
    let events = fx.recordings.events(id);
    assert!(events.iter().any(|e| e[1] == "m" && e[2] == "dropped"));
}

#[tokio::test]
async fn base_en_echec_la_session_continue_et_l_enregistrement_est_tronque() {
    let recordings = Arc::new(MemoryRecordings::default());
    recordings
        .fail_appends
        .store(true, std::sync::atomic::Ordering::Release);
    let fx = fixture_recording(
        recording_config(RecordingLimits {
            flush_bytes: 1,
            ..RecordingLimits::default()
        }),
        recordings,
    );
    let (id, mut agent, mut viewer) = fx.connected().await;
    agent.send(RelayFrame::Data(b"sortie".to_vec()));
    assert_eq!(data(viewer.frame().await), b"sortie");
    viewer.send(RelayFrame::Data(b"x".to_vec()));
    assert_eq!(data(agent.frame().await), b"x");
    end_session(&fx, id, agent, viewer).await;

    let degraded = fx.audit.find("terminal.recording.degraded");
    assert_eq!(degraded.len(), 1);
    assert_eq!(degraded[0].2.details["reason"], "database_error");
    assert!(fx.recordings.closed(id).expect("clos").truncated);
}

#[tokio::test]
async fn reglage_coupe_rien_n_est_enregistre() {
    let recordings = Arc::new(MemoryRecordings::default());
    recordings.disable("org_a");
    let fx = fixture_recording(config(), recordings);
    let grant = fx.open().await;
    assert!(!grant.recorded);
    let id = grant.session_id;
    let order = fx.hub.open_order(id);
    let mut agent = fx.agent_leg();
    agent.hello(id, LegRole::Agent, &order.token);
    let mut viewer = fx.viewer_leg(&fx.scope, id);
    viewer.hello(id, LegRole::Viewer, grant.token.expose());
    fx.wait(id, |s| s.agent_attached && s.viewers == 1 && !s.recorded)
        .await;
    agent.send(RelayFrame::Data(b"secret".to_vec()));
    viewer.frame().await;
    viewer.send(RelayFrame::Data(b"motdepasse\r".to_vec()));
    agent.frame().await;
    end_session(&fx, id, agent, viewer).await;

    assert!(lock(&fx.recordings.created).is_empty());
    assert!(lock(&fx.recordings.chunks).is_empty());
    assert!(fx.recordings.closed(id).is_none());
    let open = fx.audit.find("terminal.open").remove(0).2;
    assert_eq!(open.details["recorded"], false);
    let close = fx.audit.find("terminal.close").remove(0).2;
    assert!(close.details.get("recording_id").is_none());
}

#[tokio::test]
async fn le_bureau_distant_n_est_pas_enregistre() {
    let fx = fixture();
    let grant = fx.open_desktop().await;
    assert!(!grant.recorded);
    assert!(lock(&fx.recordings.created).is_empty());
}

// ---------------------------------------------------------------- autorisation des spectateurs (#99)

/// Revérification simulée : le jeton `accepted` prolonge l'autorisation de `extension`, tout autre
/// jeton est refusé (membre retiré, rétrogradé, banni…). Les jetons présentés sont gardés.
struct FakeAuthority {
    accepted: &'static str,
    extension: Duration,
    seen: Mutex<Vec<String>>,
}

impl FakeAuthority {
    fn new(accepted: &'static str, extension: Duration) -> Arc<Self> {
        Arc::new(Self {
            accepted,
            extension,
            seen: Mutex::new(Vec::new()),
        })
    }
}

impl ViewerAuthority for FakeAuthority {
    fn renew<'a>(
        &'a self,
        token: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Instant, RenewalDenied>> + Send + 'a>> {
        lock(&self.seen).push(token.to_owned());
        let result = if token == self.accepted {
            Ok(Instant::now() + self.extension)
        } else {
            Err(RenewalDenied("member_removed"))
        };
        Box::pin(async move { result })
    }
}

impl Fixture {
    fn authorized_viewer_leg(
        &self,
        scope: &OrgScope,
        session_id: SessionId,
        lease: ViewerLease,
    ) -> Peer {
        let (socket, tx, rx) = socket();
        let relay = self.relay.clone();
        let scope = scope.clone();
        let task = tokio::spawn(async move {
            relay
                .serve_authorized_viewer_leg(scope, session_id, socket, lease)
                .await;
        });
        Peer { tx, rx, task }
    }

    /// Session ouverte, agent raccordé, spectateur de navigateur avec une autorisation de `valid_for`.
    async fn connected_authorized(
        &self,
        authority: Arc<FakeAuthority>,
        valid_for: Duration,
    ) -> (SessionId, Peer, Peer) {
        self.connected_revocable(authority, valid_for, CancellationToken::new())
            .await
    }

    /// Comme [`Self::connected_authorized`], avec la coupure `revoked` de l'autorisation.
    async fn connected_revocable(
        &self,
        authority: Arc<FakeAuthority>,
        valid_for: Duration,
        revoked: CancellationToken,
    ) -> (SessionId, Peer, Peer) {
        let grant = self.open().await;
        let id = grant.session_id;
        let order = self.hub.open_order(id);
        let agent = self.agent_leg();
        agent.hello(id, LegRole::Agent, &order.token);
        let lease = ViewerLease {
            valid_until: Instant::now() + valid_for,
            authority,
            revoked,
        };
        let viewer = self.authorized_viewer_leg(&self.scope, id, lease);
        viewer.hello(id, LegRole::Viewer, grant.token.expose());
        self.wait(id, |s| s.agent_attached && s.viewers == 1).await;
        (id, agent, viewer)
    }
}

fn renewal(token: &str) -> String {
    serde_json::json!({ "type": "renew", "token": token }).to_string()
}

/// Fin de jambe reçue par le navigateur : trame de fin du relais (motif), puis fermeture.
async fn ended_with(viewer: &mut Peer, reason: &str) {
    match viewer.frame().await {
        RelayFrame::Close(got) => assert_eq!(got, reason),
        other => panic!("trame de fin attendue, reçu {other:?}"),
    }
    let (code, got) = viewer.closed().await;
    assert_eq!(code, close_code::POLICY);
    assert_eq!(got, reason);
}

/// #99 : sans jeton neuf à l'échéance de son autorisation (technicien retiré, qui ne peut plus en
/// obtenir), la jambe du navigateur est fermée et sa frappe n'atteint plus l'agent ; la fin est
/// journalisée à son nom.
#[tokio::test]
async fn sans_jeton_neuf_a_l_echeance_la_jambe_du_navigateur_est_fermee() {
    let fx = fixture();
    let authority = FakeAuthority::new("jeton-neuf", Duration::from_secs(60));
    let (id, mut agent, mut viewer) = fx
        .connected_authorized(authority, Duration::from_millis(300))
        .await;
    viewer.send(RelayFrame::Data(b"whoami\r".to_vec()));
    assert_eq!(data(agent.frame().await), b"whoami\r");

    ended_with(&mut viewer, authority::AUTHORIZATION_EXPIRED_REASON).await;
    viewer.ends().await;
    let denied = fx.audited("relay.denied").await;
    assert_eq!(denied.details["phase"], "renewal");
    assert_eq!(denied.details["reason"], "authorization_expired");
    // Plus aucun spectateur : la session se ferme après le délai de grâce, l'agent est prévenu.
    fx.gone(id).await;
    agent.ends().await;
}

/// #99 : un jeton neuf accepté repousse l'échéance ; la jambe reste ouverte au-delà de la première
/// autorisation et relaie toujours.
#[tokio::test]
async fn un_jeton_neuf_accepte_prolonge_la_jambe() {
    let fx = fixture();
    let authority = FakeAuthority::new("jeton-neuf", Duration::from_secs(60));
    let (_id, mut agent, mut viewer) = fx
        .connected_authorized(authority.clone(), Duration::from_millis(400))
        .await;
    viewer.send_text(renewal("jeton-neuf"));
    tokio::time::sleep(Duration::from_millis(700)).await;
    viewer.send(RelayFrame::Data(b"ls\r".to_vec()));
    assert_eq!(data(agent.frame().await), b"ls\r");
    agent.send(RelayFrame::Data(b"ok".to_vec()));
    assert_eq!(data(viewer.frame().await), b"ok");
    assert_eq!(*lock(&authority.seen), ["jeton-neuf"]);
}

/// #99 : un jeton neuf refusé (rôle relu : membre retiré, rétrogradé, banni) ferme la jambe aussitôt,
/// sans attendre l'échéance.
#[tokio::test]
async fn un_jeton_neuf_refuse_ferme_la_jambe_aussitot() {
    let fx = fixture();
    let authority = FakeAuthority::new("jeton-neuf", Duration::from_secs(60));
    let (_id, mut agent, mut viewer) = fx
        .connected_authorized(authority, Duration::from_secs(60))
        .await;
    viewer.send_text(renewal("jeton-d-un-membre-retire"));
    ended_with(&mut viewer, authority::AUTHORIZATION_REVOKED_REASON).await;
    viewer.ends().await;
    let denied = fx.audited("relay.denied").await;
    assert_eq!(denied.details["reason"], "member_removed");
    // Le jeton refusé ne part pas vers l'agent : le renouvellement reste au relais.
    let next = tokio::time::timeout(Duration::from_millis(200), agent.rx.recv()).await;
    assert!(
        !matches!(next, Ok(Some(Outgoing::Binary(_)))),
        "rien de plus vers l'agent"
    );
}

/// #49 : le serveur coupe la jambe d'un navigateur sans attendre l'échéance de son autorisation
/// (session de dépannage visuel d'un agent IA ouverte pour le technicien) ; la coupure est auditée
/// et plus rien de ce spectateur ne part vers l'agent.
#[tokio::test]
async fn une_jambe_coupee_par_le_serveur_se_ferme_aussitot() {
    let fx = fixture();
    let authority = FakeAuthority::new("jeton-neuf", Duration::from_secs(60));
    let revoked = CancellationToken::new();
    let (_id, mut agent, mut viewer) = fx
        .connected_revocable(authority, Duration::from_secs(60), revoked.clone())
        .await;
    revoked.cancel();
    ended_with(&mut viewer, authority::AUTHORIZATION_SUSPENDED_REASON).await;
    viewer.ends().await;
    let denied = fx.audited("relay.denied").await;
    assert_eq!(denied.details["reason"], "ai_session_open");
    assert_eq!(denied.details["phase"], "renewal");
    let next = tokio::time::timeout(Duration::from_millis(200), agent.rx.recv()).await;
    assert!(
        !matches!(next, Ok(Some(Outgoing::Binary(_)))),
        "rien de plus vers l'agent"
    );
}

/// Une trame texte qui n'est pas un renouvellement, ou un renouvellement sur une jambe sans
/// autorisation à échéance, reste une erreur de protocole.
#[tokio::test]
async fn une_trame_texte_qui_n_est_pas_un_renouvellement_est_refusee() {
    let fx = fixture();
    let (_id, _agent, mut viewer) = fx.connected().await;
    viewer.send_text(renewal("jeton"));
    assert_eq!(viewer.closed().await.0, close_code::PROTOCOL);

    let authority = FakeAuthority::new("jeton-neuf", Duration::from_secs(60));
    let (_id, _agent, mut viewer) = fx
        .connected_authorized(authority, Duration::from_secs(60))
        .await;
    viewer.send_text(r#"{"type":"sudo"}"#.to_owned());
    assert_eq!(viewer.closed().await.0, close_code::PROTOCOL);
}

/// #99 : une session ne vit pas au-delà de sa durée maximale, même active.
#[tokio::test]
async fn une_session_est_fermee_a_sa_duree_maximale() {
    let fx = fixture_with(RelayConfig {
        max_session_duration: Duration::from_millis(600),
        idle_timeout: Duration::from_millis(600),
        ..config()
    });
    let (id, agent, mut viewer) = fx.connected().await;
    for _ in 0..4 {
        viewer.send(RelayFrame::Data(b"x".to_vec()));
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let reason = loop {
        if let RelayFrame::Close(reason) = viewer.frame().await {
            break reason;
        }
    };
    assert_eq!(reason, MAX_DURATION_REASON);
    fx.gone(id).await;
    let close = fx.audited("terminal.close").await;
    assert_eq!(close.details["reason"], MAX_DURATION_REASON);
    agent.ends().await;
    viewer.ends().await;
}

/// #99 : sans saisie depuis le délai d'inactivité, une session terminal est fermée ; une frappe le
/// fait repartir, un redimensionnement non.
#[tokio::test]
async fn une_session_sans_saisie_est_fermee_au_delai_d_inactivite() {
    let fx = fixture_with(RelayConfig {
        idle_timeout: Duration::from_millis(800),
        ..config()
    });
    let (id, mut agent, mut viewer) = fx.connected().await;
    // Des frappes régulières gardent la session au-delà du délai.
    for _ in 0..4 {
        tokio::time::sleep(Duration::from_millis(400)).await;
        viewer.send(RelayFrame::Data(b"a".to_vec()));
        assert_eq!(data(agent.frame().await), b"a");
    }
    assert!(fx.relay.status(fx.scope.org_id(), id).is_some());
    // Seuls des redimensionnements : la session expire.
    viewer.control(&TerminalControl::Resize { cols: 90, rows: 30 });
    let reason = loop {
        if let RelayFrame::Close(reason) = viewer.frame().await {
            break reason;
        }
    };
    assert_eq!(reason, IDLE_REASON);
    fx.gone(id).await;
    agent.ends().await;
    viewer.ends().await;
}

// ---------------------------------------------------------------- files bornées en octets (#112)

/// Propriétaire d'une trame de l'agent qui compte sa libération : le test vérifie que la mémoire
/// est réellement rendue, pas un compteur du relais.
struct Counted {
    bytes: Vec<u8>,
    released: Arc<std::sync::atomic::AtomicUsize>,
}

impl AsRef<[u8]> for Counted {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.released
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Image clé de `len` octets, dont la libération est comptée dans `released`.
fn counted_keyframe(
    stamp: u64,
    len: usize,
    released: &Arc<std::sync::atomic::AtomicUsize>,
) -> Bytes {
    use rmm_protocol::desktop::{VideoCodec, VideoFrame, VideoFrameHeader};
    let frame = RelayFrame::Data(
        VideoFrame {
            header: VideoFrameHeader {
                codec: VideoCodec::H264,
                keyframe: true,
                screen: 0,
                width: 1920,
                height: 1080,
                timestamp_us: stamp,
                input_seq: 0,
            },
            body: vec![0; len],
        }
        .encode(),
    );
    Bytes::from_owner(Counted {
        bytes: frame.encode(),
        released: Arc::clone(released),
    })
}

impl Fixture {
    /// Spectateur dont le navigateur ne lit jamais : chaque écriture vers lui reste en attente. La
    /// jambe reste ouverte tant que l'extrémité rendue (envoi du navigateur) n'est pas lâchée.
    fn stalled_viewer(&self, id: SessionId, token: &str) -> (tokio::task::JoinHandle<()>, Peer) {
        let (socket, tx, rx) = socket();
        let relay = self.relay.clone();
        let scope = self.scope.clone();
        let task = tokio::spawn(async move {
            let socket = Gated {
                inner: socket,
                gate: Arc::new(Gate::default()),
            };
            relay.serve_viewer_leg(scope, id, socket).await;
        });
        let hello = RelayHello {
            relay_protocol_version: RELAY_PROTOCOL_VERSION,
            session_id: id,
            role: LegRole::Viewer,
            token: token.to_owned(),
        };
        tx.send(Incoming::Text(serde_json::to_string(&hello).expect("json")))
            .expect("jambe");
        // Tâche déjà rendue au test : la jambe du `Peer` est une tâche vide.
        let peer = Peer {
            tx,
            rx,
            task: tokio::spawn(async {}),
        };
        (task, peer)
    }
}

/// #112 : un spectateur de bureau dont le navigateur ne lit plus ne fait pas retenir au relais le
/// flux de l'agent au-delà du plafond en octets ; à la fermeture de la session, sa jambe se termine
/// dans un délai borné et toutes les trames sont rendues.
#[tokio::test]
async fn un_spectateur_qui_ne_lit_plus_ne_retient_pas_le_flux_de_l_agent() {
    let fx = fixture_with(RelayConfig {
        agent_bytes_per_sec: u32::MAX,
        // Assez long pour que la purge soit constatée avant que le délai ne coupe la jambe.
        write_timeout: Duration::from_secs(2),
        ..config()
    });
    let (id, grant, agent) = fx.desktop_with_agent().await;
    let (stalled, _browser) = fx.stalled_viewer(id, grant.token.expose());
    fx.wait(id, |s| s.viewers == 1).await;

    // 64 images de 1 Mio : 64 Mio, que l'anneau de 1 024 trames gardait toutes.
    const FRAMES: usize = 64;
    const FRAME_BYTES: usize = 1024 * 1024;
    let released = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    for stamp in 0..FRAMES {
        agent
            .tx
            .send(Incoming::Binary(counted_keyframe(
                stamp as u64,
                FRAME_BYTES,
                &released,
            )))
            .expect("jambe agent ouverte");
    }
    // Au plus le plafond (8 Mio) en file, plus l'image en cours d'écriture.
    let bound = fx.relay.config().viewer_backlog_bytes / FRAME_BYTES + 1;
    let purged = tokio::time::timeout(STEP, async {
        while released.load(std::sync::atomic::Ordering::SeqCst) < FRAMES - bound {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(
        purged.is_ok(),
        "trames encore retenues : {} sur {FRAMES}",
        FRAMES - released.load(std::sync::atomic::Ordering::SeqCst)
    );
    // Toujours en ligne : la purge n'a pas coupé ce spectateur de bureau.
    assert_eq!(
        fx.relay.status(fx.scope.org_id(), id).map(|s| s.viewers),
        Some(1)
    );

    // Fermeture : la jambe bloquée dans son écriture se termine et rend tout.
    fx.relay.close_all("fin du test");
    tokio::time::timeout(STEP, stalled)
        .await
        .expect("fin de la jambe bloquée dans un délai borné")
        .expect("tâche");
    let freed = tokio::time::timeout(STEP, async {
        while released.load(std::sync::atomic::Ordering::SeqCst) < FRAMES {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(
        freed.is_ok(),
        "toutes les trames rendues après la fermeture"
    );
}

/// #112 : un spectateur dont le navigateur ne lit plus est coupé après le délai d'écriture, sans
/// attendre la fin de la session ; les autres spectateurs continuent.
#[tokio::test]
async fn un_spectateur_qui_ne_lit_plus_est_coupe_apres_le_delai_d_ecriture() {
    let fx = fixture_with(RelayConfig {
        write_timeout: Duration::from_millis(200),
        ..config()
    });
    let (id, agent, mut fast) = fx.connected().await;
    let grant = fx.relay.grant_viewer(&fx.scope, id).expect("jeton");
    let (stalled, _browser) = fx.stalled_viewer(id, grant.token.expose());
    fx.wait(id, |s| s.viewers == 2).await;

    agent.send(RelayFrame::Data(b"sortie".to_vec()));
    assert_eq!(data(fast.frame().await), b"sortie");
    tokio::time::timeout(STEP, stalled)
        .await
        .expect("spectateur muet coupé dans le délai")
        .expect("tâche");
    fx.wait(id, |s| s.viewers == 1).await;
    agent.send(RelayFrame::Data(b"toujours".to_vec()));
    assert_eq!(data(fast.frame().await), b"toujours");
}
