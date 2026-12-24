//! Collectes de l'agent (issues #337, #338) : l'échec de l'une est journalisé en WARN avec le code du
//! système et n'empêche pas les autres.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]
#![cfg(target_os = "linux")]

mod common;

use std::io::Write;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use common::{AgentFiles, FakeServer, RunningAgent, is_connected};
use rmm_agent::{Agent, AgentConfig, Platform, PlatformError, SystemDescription};
use rmm_protocol::MAX_CONTROL_FRAME_BYTES;
use rmm_protocol::eventlog::{EventLogFilter, EventLogName, EventLogPage, EventLogQuery};
use rmm_protocol::handshake::{AgentCapability, Arch, OsFamily};
use rmm_protocol::ids::RequestId;
use rmm_protocol::inventory::Inventory;
use rmm_protocol::messages::{AgentErrorCode, AgentMessage, Correlation, ServerMessage};
use rmm_protocol::package::WindowsUpdate;

const REGISTRY_ERROR: &str = "échec de RegOpenKeyExW : code 0x80070005 (Accès refusé.)";
const WUA_ERROR: &str = "échec de IUpdateSearcher::Search : code 0x80240438 (essai)";

/// Poste dont l'inventaire ou la recherche de correctifs échoue.
struct Broken {
    inventory: bool,
    updates: bool,
}

#[async_trait]
impl Platform for Broken {
    fn describe(&self) -> SystemDescription {
        SystemDescription {
            os: OsFamily::Windows,
            arch: Arch::X86_64,
            hostname: "SRV-CONFIDENTIEL".into(),
            os_version: "Windows Server 2022".into(),
        }
    }

    fn capabilities(&self) -> Vec<AgentCapability> {
        vec![AgentCapability::Inventory, AgentCapability::WindowsUpdate]
    }

    async fn inventory(&self) -> Result<Inventory, PlatformError> {
        if self.inventory {
            return Err(PlatformError::internal(REGISTRY_ERROR));
        }
        Ok(serde_json::from_value(serde_json::json!({
            "collected_at": "2026-12-22T10:00:00Z",
            "hostname": "SRV-CONFIDENTIEL",
            "os": {
                "family": "windows",
                "name": "Windows Server 2022 Standard",
                "version": "21H2",
                "build": "20348.587",
                "arch": "x86_64"
            },
            "software": [{ "name": "7-Zip 26.06 (x64)" }]
        }))
        .expect("inventaire"))
    }

    async fn list_windows_updates(&self) -> Result<Vec<WindowsUpdate>, PlatformError> {
        if self.updates {
            return Err(PlatformError::internal(WUA_ERROR));
        }
        Ok(Vec::new())
    }
}

/// Journal de l'agent, gardé en mémoire.
#[derive(Clone, Default)]
struct Journal(Arc<Mutex<Vec<u8>>>);

impl Write for Journal {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("verrou").extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Journal {
    /// Capture le journal du fil courant (les tests tournent sur un seul fil).
    fn capture(&self) -> tracing::subscriber::DefaultGuard {
        let journal = self.clone();
        tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .with_ansi(false)
                .with_writer(move || journal.clone())
                .finish(),
        )
    }

    /// Ligne WARN qui contient `text`.
    fn warning(&self, text: &str) -> String {
        let bytes = self.0.lock().expect("verrou").clone();
        let journal = String::from_utf8(bytes).expect("UTF-8");
        journal
            .lines()
            .find(|line| line.contains("WARN") && line.contains(text))
            .unwrap_or_else(|| panic!("aucun WARN « {text} » dans :\n{journal}"))
            .to_owned()
    }
}

fn agent(files: &AgentFiles, platform: impl Platform + 'static) -> Agent {
    Agent::new(
        files.config_path.clone(),
        AgentConfig::load(&files.config_path).expect("configuration"),
        Arc::new(files.key_store()),
        Arc::new(platform),
    )
    .expect("agent")
}

#[tokio::test]
async fn un_inventaire_en_echec_est_journalise_et_n_empeche_pas_les_correctifs() {
    let journal = Journal::default();
    let _guard = journal.capture();
    let server = FakeServer::start().await;
    let files = AgentFiles::new(&server.url(), server.tls().fingerprint(), None, "");
    let mut running = RunningAgent::start(agent(
        &files,
        Broken {
            inventory: true,
            updates: false,
        },
    ));
    let (mut conn, _) = server.accept_session(30).await;
    running.wait_for(is_connected).await;

    let request_id = RequestId::new_random();
    conn.send(&ServerMessage::ListWindowsUpdates { request_id })
        .await;
    assert_eq!(
        conn.recv().await,
        AgentMessage::WindowsUpdates {
            request_id,
            updates: Vec::new(),
        }
    );
    running.stop().await;
    let line = journal.warning("0x80070005");
    assert!(line.contains("inventaire"), "{line}");
    assert!(!line.contains("SRV-CONFIDENTIEL"), "{line}");
}

#[tokio::test]
async fn un_releve_de_correctifs_en_echec_est_journalise_et_n_empeche_pas_l_inventaire() {
    let journal = Journal::default();
    let _guard = journal.capture();
    let server = FakeServer::start().await;
    let files = AgentFiles::new(&server.url(), server.tls().fingerprint(), None, "");
    let mut running = RunningAgent::start(agent(
        &files,
        Broken {
            inventory: false,
            updates: true,
        },
    ));
    let (mut conn, _) = server.accept_session(30).await;
    running.wait_for(is_connected).await;
    // `recv` écarte l'inventaire spontané de la connexion : il est redemandé plus bas.
    let request_id = RequestId::new_random();
    conn.send(&ServerMessage::ListWindowsUpdates { request_id })
        .await;
    match conn.recv().await {
        AgentMessage::Error { correlation, error } => {
            assert_eq!(correlation, Correlation::Request(request_id));
            assert_eq!(error.message, WUA_ERROR);
        }
        other => panic!("erreur attendue : {other:?}"),
    }
    running.stop().await;
    let line = journal.warning("0x80240438");
    assert!(line.contains("correctifs Windows"), "{line}");
    assert!(!line.contains("SRV-CONFIDENTIEL"), "{line}");
}

/// Poste dont chaque réponse dépasse la trame de contrôle (4 Mio).
struct Oversized;

#[async_trait]
impl Platform for Oversized {
    fn describe(&self) -> SystemDescription {
        SystemDescription {
            os: OsFamily::Windows,
            arch: Arch::X86_64,
            hostname: "PC-01".into(),
            os_version: "Windows 11".into(),
        }
    }

    async fn event_log_page(
        &self,
        query: EventLogQuery,
        _max_page_size: u32,
    ) -> Result<EventLogPage, PlatformError> {
        let record = serde_json::from_value(serde_json::json!({
            "record_id": 1,
            "log": "Application",
            "provider": "Test",
            "event_id": 1,
            "level": "information",
            "time_created": "2026-12-24T10:00:00Z",
            "computer": "PC-01",
            "raw_xml": "x".repeat(MAX_CONTROL_FRAME_BYTES),
        }))
        .expect("événement");
        Ok(EventLogPage {
            records: vec![record],
            next_cursor: None,
            page_size: query.page_size,
        })
    }

    async fn list_windows_updates(&self) -> Result<Vec<WindowsUpdate>, PlatformError> {
        Err(PlatformError::internal("x".repeat(MAX_CONTROL_FRAME_BYTES)))
    }
}

/// #151 : une réponse trop grosse était abandonnée sans rien dire, et le serveur attendait son délai.
#[tokio::test]
async fn une_reponse_non_encodable_rend_une_erreur_correlee_sans_couper_la_connexion() {
    let server = FakeServer::start().await;
    let files = AgentFiles::new(&server.url(), server.tls().fingerprint(), None, "");
    let mut running = RunningAgent::start(agent(&files, Oversized));
    let (mut conn, _) = server.accept_session(30).await;
    running.wait_for(is_connected).await;

    let events = RequestId::new_random();
    let query = EventLogQuery {
        log: EventLogName::Application,
        filter: EventLogFilter::default(),
        page_size: 50,
        cursor: None,
    };
    let updates = RequestId::new_random();
    for (request_id, order) in [
        (
            events,
            ServerMessage::EventLogQuery {
                request_id: events,
                query,
            },
        ),
        // Une erreur dont le texte est lui-même trop gros garde aussi sa corrélation.
        (
            updates,
            ServerMessage::ListWindowsUpdates {
                request_id: updates,
            },
        ),
    ] {
        conn.send(&order).await;
        let reply = tokio::time::timeout(std::time::Duration::from_secs(20), conn.recv())
            .await
            .expect("une réponse, pas un silence");
        let AgentMessage::Error { correlation, error } = reply else {
            panic!("erreur attendue");
        };
        assert_eq!(correlation, Correlation::Request(request_id));
        assert_eq!(error.code, AgentErrorCode::Internal);
        assert!(error.message.len() < 300, "message court");
    }

    conn.send(&ServerMessage::Ping { seq: 9 }).await;
    assert_eq!(conn.recv().await, AgentMessage::Pong { seq: 9 });
    running.stop().await;
}
