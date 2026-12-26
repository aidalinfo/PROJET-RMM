//! Dépannage visuel par un agent IA (ADR 0022, spec MCP v2 §10) : proposition par l'outil MCP,
//! validation dans la console qui ouvre la session de bureau (consentement du groupe), captures et
//! entrées par les outils `desktop_*`, journal de chaque capture et de chaque action, fin par la
//! personne, par l'agent, par le réglage coupé ou par un refus de consentement ; cloisonnement C3.
//!
//! L'agent du poste est simulé : sa jambe du relais est un canal en mémoire
//! ([`rmm_server_api::relay::Relay::serve_agent_socket`]) qui envoie des images en tuiles JPEG.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::http::{Method, StatusCode};
use bytes::Bytes;
use common::*;
use futures_util::{Sink, Stream};
use rmm_protocol::desktop::{
    ALL_SCREENS, DesktopControl, MobileAction, MouseButton, VideoCodec, VideoFrame,
    VideoFrameHeader,
};
use rmm_protocol::ids::SessionId;
use rmm_protocol::messages::{AgentMessage, ChannelRefusal, ServerMessage};
use rmm_protocol::relay::{
    ChannelParams, LegRole, RELAY_PROTOCOL_VERSION, RelayFrame, RelayHello, RelayOpen,
};
use rmm_server_api::relay::{Incoming, Outgoing};
use rmm_server_core::repo::ai_access::AiAccessSettings;
use rmm_server_core::repo::ip_allowlist::{IpEntry, NewIpEntry};
use rmm_server_core::{AgentEvent, OrgId, OrgScope, Outcome};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use uuid::Uuid;

const STEP: Duration = Duration::from_secs(10);

async fn enable_desktop(app: &TestApp, org: &OrgId) {
    app.db
        .set_ai_access_settings(
            &OrgScope::system_for(org.clone(), "test"),
            AiAccessSettings {
                enabled: true,
                actions_enabled: true,
                desktop_enabled: true,
            },
        )
        .await
        .expect("dépannage visuel activé");
}

// ---------------------------------------------------------------- agent du poste simulé

struct AgentSocket {
    rx: mpsc::UnboundedReceiver<Incoming>,
    tx: mpsc::UnboundedSender<Outgoing>,
}

impl Stream for AgentSocket {
    type Item = Result<Incoming, String>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.rx.poll_recv(cx).map(|message| message.map(Ok))
    }
}

impl Sink<Outgoing> for AgentSocket {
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

/// Jambe agent simulée d'une session de bureau.
struct Agent {
    tx: mpsc::UnboundedSender<Incoming>,
    rx: mpsc::UnboundedReceiver<Outgoing>,
}

impl Agent {
    fn attach(app: &TestApp, open: &RelayOpen) -> Self {
        let (in_tx, in_rx) = mpsc::unbounded_channel();
        let (out_tx, out_rx) = mpsc::unbounded_channel();
        let relay = app.relay.clone();
        tokio::spawn(async move {
            relay
                .serve_agent_socket(
                    AgentSocket {
                        rx: in_rx,
                        tx: out_tx,
                    },
                    ip("198.51.100.7"),
                )
                .await;
        });
        let hello = RelayHello {
            relay_protocol_version: RELAY_PROTOCOL_VERSION,
            session_id: open.session_id,
            role: LegRole::Agent,
            token: open.token.clone(),
        };
        in_tx
            .send(Incoming::Text(serde_json::to_string(&hello).expect("json")))
            .expect("jambe");
        Self {
            tx: in_tx,
            rx: out_rx,
        }
    }

    fn send(&self, frame: RelayFrame) {
        self.tx
            .send(Incoming::Binary(Bytes::from(frame.encode())))
            .expect("jambe agent ouverte");
    }

    /// Image clé d'une couleur unie (tuiles JPEG du repli des agents).
    fn keyframe(&self, width: u16, height: u16, rgb: [u8; 3]) {
        use rmm_desktop::pipeline::FrameEncoder;
        let mut frame = rmm_desktop::pixels::Frame::new(u32::from(width), u32::from(height));
        for px in frame.data.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[rgb[2], rgb[1], rgb[0], 255]);
        }
        let mut encoder: Box<dyn FrameEncoder> = Box::new(rmm_desktop::jpeg::JpegTiles::new());
        let encoded = encoder
            .encode(&frame, true, 20_000, 30)
            .expect("encodage")
            .expect("image");
        self.send(RelayFrame::Data(
            VideoFrame {
                header: VideoFrameHeader {
                    codec: VideoCodec::JpegTiles,
                    keyframe: true,
                    screen: ALL_SCREENS,
                    width,
                    height,
                    timestamp_us: 1,
                    input_seq: 0,
                },
                body: encoded.data,
            }
            .encode(),
        ));
    }

    /// Prochain contrôle de bureau reçu qui satisfait `wanted`.
    async fn next(&mut self, wanted: impl Fn(&DesktopControl) -> bool) -> DesktopControl {
        tokio::time::timeout(STEP, async {
            loop {
                let Some(Outgoing::Binary(bytes)) = self.rx.recv().await else {
                    continue;
                };
                if let Ok(RelayFrame::Control(json)) = RelayFrame::decode(&bytes)
                    && let Ok(control) = serde_json::from_slice::<DesktopControl>(&json)
                    && wanted(&control)
                {
                    return control;
                }
            }
        })
        .await
        .expect("contrôle reçu dans le délai")
    }
}

// ---------------------------------------------------------------- outils

fn structured(result: &Value) -> &Value {
    &result["structuredContent"]
}

#[track_caller]
fn refused(result: &Value, code: &str) {
    assert_eq!(result["isError"], true, "{result}");
    assert_eq!(structured(result)["error"], code, "{result}");
}

#[track_caller]
fn ok(result: &Value) -> &Value {
    assert_ne!(result["isError"], true, "{result}");
    structured(result)
}

/// Bloc `image` PNG d'un résultat d'outil.
fn image_block(result: &Value) -> Option<Vec<u8>> {
    use base64::Engine;
    result["content"]
        .as_array()?
        .iter()
        .find(|block| block["type"] == "image")
        .and_then(|block| {
            assert_eq!(block["mimeType"], "image/png");
            base64::engine::general_purpose::STANDARD
                .decode(block["data"].as_str()?)
                .ok()
        })
}

/// Ordre d'ouverture du bureau envoyé à l'agent.
fn desktop_open(app: &TestApp, f: &Fleet) -> Option<(RelayOpen, String)> {
    app.hub
        .sent_to(&f.agent())
        .into_iter()
        .rev()
        .find_map(|message| match message {
            ServerMessage::OpenChannel {
                relay,
                params: ChannelParams::Desktop(params),
            } => Some((relay, params.operator_name)),
            _ => None,
        })
}

/// Événements d'audit `action` de l'organisation, détails compris.
async fn audited(app: &TestApp, org: &OrgId, action: &str) -> Vec<Value> {
    app.db
        .list_audit(
            &OrgScope::system_for(org.clone(), "test"),
            rmm_server_core::PageRequest::first(200),
        )
        .await
        .expect("audit")
        .items
        .into_iter()
        .filter(|entry| entry.action == action)
        .map(|entry| entry.details)
        .collect()
}

/// Refus d'une requête de la console pendant une session d'agent IA (issue #49) : méthode, chemin
/// et cible d'une entrée `auth.ai_session.denied`.
type Refusal = (String, String, Option<String>);

fn refusal(method: &str, path: &str, target: Option<String>) -> Refusal {
    (method.to_owned(), path.to_owned(), target)
}

/// Entrées `auth.ai_session.denied` du journal de l'organisation `org`, triées. Chacune est un
/// refus (`denied`) de la personne `user`, inscrit dans cette organisation (C5).
async fn ai_session_refusals(app: &TestApp, org: &OrgId, user: &str) -> Vec<Refusal> {
    let mut refusals: Vec<Refusal> = app
        .db
        .list_audit(
            &OrgScope::system_for(org.clone(), "test"),
            rmm_server_core::PageRequest::first(200),
        )
        .await
        .expect("audit")
        .items
        .into_iter()
        .filter(|entry| entry.action == "auth.ai_session.denied")
        .map(|entry| {
            assert_eq!(entry.outcome, Outcome::Denied, "{entry:?}");
            assert_eq!(entry.actor_id, user, "{entry:?}");
            assert_eq!(&entry.organization_id, org, "{entry:?}");
            let field = |name: &str| entry.details[name].as_str().expect(name).to_owned();
            (field("method"), field("path"), entry.target_id.clone())
        })
        .collect();
    refusals.sort();
    refusals
}

/// Propose une session par l'outil MCP, la valide dans la console, raccorde l'agent du poste.
async fn opened_session(app: &TestApp, f: &Fleet, user: &str) -> (Uuid, String, Agent, SessionId) {
    let mcp = app.mcp_actions_token(user, &[(&f.org, "technician")]);
    let proposed = app
        .mcp_tool(
            &mcp,
            "desktop_session_propose",
            json!({
                "machine_id": f.machine.id,
                "duration_minutes": 10,
                "reason": "L'imprimante n'apparaît pas dans la boîte de dialogue",
            }),
        )
        .await;
    let proposed = ok(&proposed).clone();
    assert_eq!(proposed["status"], "pending");
    assert_eq!(proposed["kind"], "desktop_session");
    assert_eq!(proposed["duration_minutes"], 10);
    let id: Uuid = proposed["request_id"]
        .as_str()
        .expect("demande")
        .parse()
        .expect("uuid");
    assert!(
        desktop_open(app, f).is_none(),
        "rien n'est ouvert avant la validation"
    );

    let token = app.token(&f.org, user, "technician");
    let approved = app
        .post(&format!("/ai-actions/{id}/approve"), &token, json!({}))
        .await;
    approved.expect(StatusCode::OK);
    let approved = approved.json();
    assert_eq!(approved["status"], "approved");
    assert_eq!(approved["session_open"], true);
    let (open, operator) = desktop_open(app, f).expect("ordre d'ouverture du bureau");
    assert!(operator.starts_with("Agent IA"), "{operator}");
    assert!(operator.contains(&format!("{user}@rmm.test")), "{operator}");
    assert_eq!(approved["session_id"], open.session_id.0.to_string());
    let agent = Agent::attach(app, &open);
    (id, mcp, agent, open.session_id)
}

// ---------------------------------------------------------------- scénarios

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn session_validee_capture_clic_frappe_puis_arret_par_la_personne() {
    let app = app().await;
    let f = fleet(&app, "PC-ACCUEIL").await;
    enable_desktop(&app, &f.org).await;
    let user = random_user();
    let (id, mcp, mut agent, session) = opened_session(&app, &f, &user).await;
    let token = app.token(&f.org, &user, "technician");

    // Avant toute capture, un clic est refusé : l'agent doit d'abord regarder.
    let blind = app
        .mcp_tool(&mcp, "desktop_click", json!({ "id": id, "x": 1, "y": 1 }))
        .await;
    refused(&blind, "screenshot_required");

    agent.keyframe(3200, 900, [10, 120, 200]);
    let shot = app
        .mcp_tool(&mcp, "desktop_screenshot", json!({ "id": id }))
        .await;
    let meta = ok(&shot).clone();
    assert_eq!(
        (meta["width"].as_u64(), meta["height"].as_u64()),
        (Some(1568), Some(441))
    );
    let png = image_block(&shot).expect("capture PNG en contenu image");
    assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
    let sha = meta["sha256"].as_str().expect("empreinte").to_owned();

    // Clic au centre de la capture → centre de l'image reçue par le poste.
    let clicked = app
        .mcp_tool(
            &mcp,
            "desktop_click",
            json!({ "id": id, "x": 784, "y": 220, "double": true }),
        )
        .await;
    let clicked = ok(&clicked).clone();
    assert_eq!(clicked["action"]["action"], "double_click");
    let moved = agent
        .next(|c| matches!(c, DesktopControl::PointerMove { .. }))
        .await;
    assert!(
        matches!(
            moved,
            DesktopControl::PointerMove {
                x: 1601,
                y: 450,
                ..
            }
        ),
        "{moved:?}"
    );
    let button = agent
        .next(|c| matches!(c, DesktopControl::PointerButton { .. }))
        .await;
    assert!(matches!(
        button,
        DesktopControl::PointerButton {
            button: MouseButton::Left,
            down: true,
            ..
        }
    ));

    // Texte tapé : touches physiques, Maj pour les majuscules ; journalisé en entier.
    let typed = app
        .mcp_tool(
            &mcp,
            "desktop_type",
            json!({ "id": id, "text": "Imprimante 2", "layout": "us" }),
        )
        .await;
    ok(&typed);
    let shift = agent
        .next(|c| matches!(c, DesktopControl::Key { .. }))
        .await;
    assert!(
        matches!(shift, DesktopControl::Key { ref code, down: true, .. } if code == "ShiftLeft")
    );
    let refused_text = app
        .mcp_tool(&mcp, "desktop_type", json!({ "id": id, "text": "é" }))
        .await;
    refused(&refused_text, "untypable");
    let sas = app
        .mcp_tool(
            &mcp,
            "desktop_key",
            json!({ "id": id, "keys": "ctrl+alt+del" }),
        )
        .await;
    refused(&sas, "forbidden");
    ok(&app
        .mcp_tool(&mcp, "desktop_key", json!({ "id": id, "keys": "enter" }))
        .await);

    // Journal : chaque capture (empreinte, jamais l'image) et chaque action (texte intégral).
    let shots = audited(&app, &f.org, "desktop.ai_screenshot").await;
    assert!(
        shots.iter().any(|d| d["sha256"] == sha.as_str()),
        "{shots:?}"
    );
    assert!(
        shots
            .iter()
            .all(|d| d.get("png").is_none() && d["via"] == "mcp")
    );
    let inputs = audited(&app, &f.org, "desktop.ai_input").await;
    for action in ["double_click", "type", "key"] {
        assert!(
            inputs
                .iter()
                .any(|d| d["action"] == action && d["request_id"] == id.to_string()),
            "{action} : {inputs:?}"
        );
    }
    let typed_entry = inputs
        .iter()
        .find(|d| d["action"] == "type")
        .expect("frappe journalisée");
    assert_eq!(typed_entry["text"], "Imprimante 2");
    assert_eq!(typed_entry["via"], "mcp");
    assert_eq!(typed_entry["client_id"], MCP_CLIENT);
    let click_entry = inputs
        .iter()
        .find(|d| d["action"] == "double_click")
        .expect("clic journalisé");
    assert_eq!(click_entry["screenshot_sha256"], sha.as_str());
    assert_eq!(click_entry["frame_x"], 1601);
    assert_eq!(
        audited(&app, &f.org, "desktop.ai_session.open").await.len(),
        1
    );

    // La personne arrête la session depuis la console : l'agent IA perd aussitôt l'écran.
    let stopped = app
        .post(&format!("/ai-actions/{id}/stop"), &token, json!({}))
        .await;
    stopped.expect(StatusCode::OK);
    assert_eq!(stopped.json()["session_open"], false);
    assert!(stopped.json()["session_closed_at"].is_string());
    let after = app
        .mcp_tool(&mcp, "desktop_screenshot", json!({ "id": id }))
        .await;
    refused(&after, "session_closed");
    let closes = audited(&app, &f.org, "desktop.ai_session.close").await;
    assert_eq!(closes.len(), 1, "{closes:?}");
    assert!(closes[0]["actions"].as_u64() >= Some(3), "{closes:?}");
    assert_eq!(
        audited(&app, &f.org, "desktop.ai_session.stop").await.len(),
        1
    );
    // La session du relais ouverte pour l'agent IA est terminée avec elle.
    let gone = tokio::time::timeout(STEP, async {
        while app.relay.status(&f.org, session).is_some() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(gone.is_ok(), "session du relais terminée");
    // Arrêter de nouveau : plus rien d'ouvert.
    app.post(&format!("/ai-actions/{id}/stop"), &token, json!({}))
        .await
        .expect(StatusCode::CONFLICT);
}

/// Téléphone Android (ADR 0020) : pas de clavier physique. Le texte part d'un bloc (`type_text`),
/// sans disposition ; Échap devient Retour, `home` Accueil ; les touches d'édition passent ; une
/// combinaison est refusée sans rien envoyer.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn sur_android_texte_d_un_bloc_et_echap_devient_retour() {
    let app = app().await;
    let f = fleet(&app, "TAB-A8").await;
    let mut phone = inventory("TAB-A8", &[]);
    phone.os.family = rmm_protocol::handshake::OsFamily::Android;
    app.db
        .store_inventory(&f.scope, f.machine.id, &phone)
        .await
        .expect("inventaire");
    enable_desktop(&app, &f.org).await;
    let user = random_user();
    let (id, mcp, mut agent, _session) = opened_session(&app, &f, &user).await;
    agent.keyframe(800, 1280, [240, 240, 240]);
    ok(&app
        .mcp_tool(&mcp, "desktop_screenshot", json!({ "id": id }))
        .await);

    // Accents permis, disposition ignorée : le texte arrive tel quel.
    ok(&app
        .mcp_tool(
            &mcp,
            "desktop_type",
            json!({ "id": id, "text": "restreint é", "layout": "fr" }),
        )
        .await);
    let typed = agent
        .next(|c| {
            matches!(
                c,
                DesktopControl::TypeText { .. } | DesktopControl::Key { .. }
            )
        })
        .await;
    assert!(
        matches!(typed, DesktopControl::TypeText { ref text, .. } if text == "restreint é"),
        "{typed:?}"
    );

    for (keys, wanted) in [("esc", MobileAction::Back), ("home", MobileAction::Home)] {
        ok(&app
            .mcp_tool(&mcp, "desktop_key", json!({ "id": id, "keys": keys }))
            .await);
        let action = agent
            .next(|c| {
                matches!(
                    c,
                    DesktopControl::MobileAction { .. } | DesktopControl::Key { .. }
                )
            })
            .await;
        assert!(
            matches!(action, DesktopControl::MobileAction { action, .. } if action == wanted),
            "{keys} : {action:?}"
        );
    }

    ok(&app
        .mcp_tool(
            &mcp,
            "desktop_key",
            json!({ "id": id, "keys": "backspace" }),
        )
        .await);
    let edit = agent
        .next(|c| matches!(c, DesktopControl::Key { .. }))
        .await;
    assert!(
        matches!(edit, DesktopControl::Key { ref code, down: true, .. } if code == "Backspace"),
        "{edit:?}"
    );

    let combo = app
        .mcp_tool(&mcp, "desktop_key", json!({ "id": id, "keys": "ctrl+c" }))
        .await;
    refused(&combo, "invalid");

    let inputs = audited(&app, &f.org, "desktop.ai_input").await;
    let typed_entry = inputs
        .iter()
        .find(|d| d["action"] == "type")
        .expect("frappe journalisée");
    assert_eq!(typed_entry["text"], "restreint é");
}

/// Issue #49 : tant qu'un agent IA tient le clavier et la souris d'un poste pour une personne, la
/// console de cette personne n'agit pas sur le parc (le poste piloté peut être celui où elle est
/// ouverte) : ni validation d'une demande d'agent IA, ni exécution, ni terminal, ni fichiers, ni
/// prise en main d'un autre poste. Regarder la session de l'agent reste permis ; une autre personne
/// n'est pas gênée ; une fois la session arrêtée, tout revient.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn tant_qu_un_agent_ia_tient_un_poste_la_console_de_la_personne_n_agit_pas() {
    let app = app().await;
    let f = fleet(&app, "PC-TECH").await;
    enable_desktop(&app, &f.org).await;
    let other_machine = enroll(&app, &f.scope, &f.group, &["PC-AUTRE".to_owned()])
        .await
        .pop()
        .expect("autre machine");
    let user = random_user();
    let (id, mcp, _agent, _session) = opened_session(&app, &f, &user).await;
    let token = app.token(&f.org, &user, "technician");

    // L'agent propose une exécution pendant la session : sa validation est refusée.
    let proposed = app
        .mcp_tool(
            &mcp,
            "execution_propose",
            json!({ "machine_ids": [f.machine.id], "context": "system", "shell": "powershell",
                    "script": "Get-Date", "timeout_secs": 60, "reason": "vérifier l'heure" }),
        )
        .await;
    let request: Uuid = ok(&proposed)["request_id"]
        .as_str()
        .expect("demande")
        .parse()
        .expect("uuid");
    let approve = app
        .post(&format!("/ai-actions/{request}/approve"), &token, json!({}))
        .await;
    approve.expect(StatusCode::CONFLICT);
    assert_eq!(approve.code(), "ai_session_open");
    let read = app.get(&format!("/ai-actions/{request}"), &token).await;
    assert_eq!(
        read.json()["status"],
        "pending",
        "la demande reste en attente"
    );

    // Les écrans ordinaires de la console qui agissent sont refusés aussi.
    let run = json!({ "machine_ids": [f.machine.id], "context": "logged_on_user",
                      "shell": "powershell", "script": "Get-Date", "timeout_secs": 60 });
    let refused_run = app.post("/executions", &token, run.clone()).await;
    refused_run.expect(StatusCode::CONFLICT);
    assert_eq!(refused_run.code(), "ai_session_open");
    let terminal = app
        .post(
            &format!("/machines/{}/terminal-sessions", f.machine.id.0),
            &token,
            json!({ "shell": "powershell", "context": "system", "cols": 80, "rows": 24 }),
        )
        .await;
    terminal.expect(StatusCode::CONFLICT);
    assert_eq!(terminal.code(), "ai_session_open");
    let mkdir = app
        .post(
            &format!("/machines/{}/files/directories", f.machine.id.0),
            &token,
            json!({ "path": "C:\\Temp\\agent" }),
        )
        .await;
    mkdir.expect(StatusCode::CONFLICT);
    assert_eq!(mkdir.code(), "ai_session_open");
    // Une tâche planifiée lancerait un script plus tard, sans la personne.
    let scheduled = app
        .post(
            "/scheduled-tasks",
            &token,
            json!({ "name": "nuit", "script_id": Uuid::new_v4(), "group_id": f.group.id,
                    "context": "system", "cron": "0 3 * * *", "timezone": "Europe/Paris",
                    "catchup_minutes": 60, "timeout_secs": 600 }),
        )
        .await;
    scheduled.expect(StatusCode::CONFLICT);
    assert_eq!(scheduled.code(), "ai_session_open");
    let elsewhere = app
        .post(
            &format!("/machines/{}/desktop-sessions", other_machine.id.0),
            &token,
            json!({}),
        )
        .await;
    elsewhere.expect(StatusCode::CONFLICT);
    assert_eq!(elsewhere.code(), "ai_session_open");
    // Regarder la session de l'agent, sur sa machine, reste permis.
    let watch = app
        .post(
            &format!("/machines/{}/desktop-sessions", f.machine.id.0),
            &token,
            json!({}),
        )
        .await;
    assert_ne!(watch.code(), "ai_session_open");

    // Une autre personne de l'organisation n'est pas gênée.
    let colleague = app.token(&f.org, &random_user(), "technician");
    app.post("/executions", &colleague, run.clone())
        .await
        .expect(StatusCode::CREATED);

    // Session arrêtée : la personne agit de nouveau.
    app.post(&format!("/ai-actions/{id}/stop"), &token, json!({}))
        .await
        .expect(StatusCode::OK);
    app.post("/executions", &token, run)
        .await
        .expect(StatusCode::CREATED);
    app.post(&format!("/ai-actions/{request}/approve"), &token, json!({}))
        .await
        .expect(StatusCode::OK);

    // Chaque refus est inscrit une fois au journal, y compris ceux que posent les gestionnaires
    // (validation, prise en main d'un autre poste) ; regarder la session de l'agent, agir après
    // l'arrêt ou le collègue n'en laissent pas.
    let mut expected = vec![
        refusal("POST", "/ai-actions/{id}/approve", None),
        refusal("POST", "/executions", None),
        refusal("POST", "/machines/{id}/terminal-sessions", None),
        refusal("POST", "/machines/{id}/files/directories", None),
        refusal("POST", "/scheduled-tasks", None),
        refusal("POST", "/machines/{id}/desktop-sessions", None),
    ];
    expected.sort();
    assert_eq!(ai_session_refusals(&app, &f.org, &user).await, expected);
}

/// Issue #49, contre-revue `081226` : une jambe de navigateur ouverte **avant** la session (terminal
/// SYSTEM sur un poste) ne se rejoint plus pendant la session, même sur la machine que tient l'agent ;
/// seule la vue du bureau de cette machine reste permise. Les jambes déjà en cours sont coupées à
/// l'ouverture (`browser_legs_closed` dans l'audit ; coupure éprouvée par `crates/server-relay`).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_jambe_ouverte_avant_la_session_ne_reste_pas_sous_le_clavier_de_l_agent() {
    let app = app().await;
    let f = fleet(&app, "PC-JAMBES").await;
    enable_desktop(&app, &f.org).await;
    let user = random_user();
    let token = app.token(&f.org, &user, "technician");
    let terminal = app
        .post(
            &format!("/machines/{}/terminal-sessions", f.machine.id.0),
            &token,
            json!({ "shell": "powershell", "context": "system", "cols": 80, "rows": 24 }),
        )
        .await;
    terminal.expect(StatusCode::CREATED);
    let terminal_id = terminal.json()["session_id"]
        .as_str()
        .expect("session")
        .to_owned();
    // Avant la session : la jambe se rejoint (seule l'ouverture de WebSocket manque ici).
    let before = app
        .get(&format!("/terminal-sessions/{terminal_id}/viewer"), &token)
        .await;
    assert_eq!(before.code(), "websocket_required");

    let (id, _mcp, _agent, desktop) = opened_session(&app, &f, &user).await;
    let opened = audited(&app, &f.org, "desktop.ai_session.open").await;
    assert!(
        opened
            .iter()
            .any(|details| details["browser_legs_closed"].is_u64()),
        "jambes coupées comptées à l'ouverture : {opened:?}"
    );

    let during = app
        .get(&format!("/terminal-sessions/{terminal_id}/viewer"), &token)
        .await;
    during.expect(StatusCode::CONFLICT);
    assert_eq!(during.code(), "ai_session_open");
    // La vue du bureau que tient l'agent reste permise.
    let watch = app
        .get(&format!("/desktop-sessions/{}/viewer", desktop.0), &token)
        .await;
    assert_eq!(watch.code(), "websocket_required");
    // Un collègue rejoint toujours le terminal.
    let colleague = app.token(&f.org, &random_user(), "technician");
    let other = app
        .get(
            &format!("/terminal-sessions/{terminal_id}/viewer"),
            &colleague,
        )
        .await;
    assert_eq!(other.code(), "websocket_required");

    app.post(&format!("/ai-actions/{id}/stop"), &token, json!({}))
        .await
        .expect(StatusCode::OK);
    let after = app
        .get(&format!("/terminal-sessions/{terminal_id}/viewer"), &token)
        .await;
    assert_eq!(after.code(), "websocket_required");

    // Le refus de la jambe est inscrit une fois, avec la session du relais visée ; la vue permise,
    // le collègue et la jambe d'après l'arrêt n'en laissent pas.
    assert_eq!(
        ai_session_refusals(&app, &f.org, &user).await,
        vec![refusal(
            "GET",
            "/terminal-sessions/{id}/viewer",
            Some(terminal_id)
        )]
    );
}

/// Issue #49, contre-revue : la garde est par défaut. Pendant la session, la console de la personne
/// ne fait que lire ; toute autre route du contrat est refusée, sauf arrêter, refuser, annuler (et
/// les deux routes qui appliquent la garde elles-mêmes, couvertes par le test précédent). Variante
/// relevée : réécrire le corps d'un script qu'une tâche planifiée relit à chaque passage.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn pendant_la_session_toute_ecriture_de_la_console_hors_liste_permise_est_refusee() {
    let app = app().await;
    let f = fleet(&app, "PC-SCRIPT").await;
    enable_desktop(&app, &f.org).await;
    let user = random_user();
    let admin = app.instance_admin_token(&f.org, &user, "admin");
    let created = app
        .post(
            "/scripts",
            &admin,
            json!({ "name": "Nuit", "shell": "powershell", "body": "Get-Date" }),
        )
        .await;
    created.expect(StatusCode::CREATED);
    let script = created.json()["id"].as_str().expect("script").to_owned();
    let (id, _mcp, _agent, _session) = opened_session(&app, &f, &user).await;

    let patch = app
        .call(
            Method::PATCH,
            &format!("/scripts/{script}"),
            &admin,
            Some(json!({ "body": "Remove-Item C:\\Donnees -Recurse" })),
        )
        .await;
    patch.expect(StatusCode::CONFLICT);
    assert_eq!(patch.code(), "ai_session_open");
    let mut expected = vec![refusal("PATCH", "/scripts/{id}", None)];
    let read = app.get(&format!("/scripts/{script}"), &admin).await;
    read.expect(StatusCode::OK);
    assert_eq!(read.json()["body"], "Get-Date", "corps du script inchangé");

    // Toute route du contrat autre qu'une lecture.
    let permitted = [
        ("POST", "/ai-actions/{id}/refuse"),
        ("POST", "/ai-actions/{id}/stop"),
        ("POST", "/executions/{id}/cancel"),
        ("POST", "/deployments/{id}/cancel"),
        ("POST", "/agent-update-campaigns/{id}/cancel"),
        ("POST", "/ai-actions/{id}/approve"),
        ("POST", "/machines/{id}/desktop-sessions"),
        // Publique, sans jeton : pas une route de la console d'une personne.
        ("POST", "/download-pages/{slug}/link"),
    ];
    let mut operations: Vec<_> = openapi_operations().into_iter().collect();
    operations.sort();
    let mut refused = 0;
    for (method, path) in operations {
        if method == "GET" || permitted.contains(&(method.as_str(), path.as_str())) {
            continue;
        }
        let uri = path
            .replace("{id}", &Uuid::new_v4().to_string())
            .replace("{slug}", "inconnue");
        let verb = Method::from_bytes(method.as_bytes()).expect("méthode");
        let response = app.call(verb, &uri, &admin, Some(json!({}))).await;
        assert_eq!(
            response.status,
            StatusCode::CONFLICT,
            "{method} {path} : {}",
            response.text()
        );
        assert_eq!(response.code(), "ai_session_open", "{method} {path}");
        expected.push(refusal(&method, &path, None));
        refused += 1;
    }
    assert!(refused >= 40, "{refused} routes éprouvées seulement");

    // Le refus précède l'exigence de capacité : un rôle qui ne l'a pas reçoit le même 409, inscrit
    // une fois, sans `authz.denied` en plus.
    let viewer = app.token(&f.org, &user, "viewer");
    let authz_denied = audited(&app, &f.org, "authz.denied").await.len();
    let as_viewer = app.post("/executions", &viewer, json!({})).await;
    as_viewer.expect(StatusCode::CONFLICT);
    assert_eq!(as_viewer.code(), "ai_session_open");
    assert_eq!(
        audited(&app, &f.org, "authz.denied").await.len(),
        authz_denied
    );
    expected.push(refusal("POST", "/executions", None));

    // C5 : un refus dans une autre organisation de la personne est inscrit au journal de cette
    // organisation-là, pas à celui de l'organisation de la session.
    let other_org = random_org();
    let elsewhere = app.token(&other_org, &user, "admin");
    let refused_elsewhere = app.post("/executions", &elsewhere, json!({})).await;
    refused_elsewhere.expect(StatusCode::CONFLICT);
    assert_eq!(refused_elsewhere.code(), "ai_session_open");
    assert_eq!(
        ai_session_refusals(&app, &other_org, &user).await,
        vec![refusal("POST", "/executions", None)]
    );

    // Lire reste permis ; arrêter la session aussi, puis la console agit de nouveau.
    app.get("/scripts", &admin).await.expect(StatusCode::OK);
    app.post(&format!("/ai-actions/{id}/stop"), &admin, json!({}))
        .await
        .expect(StatusCode::OK);
    app.call(
        Method::PATCH,
        &format!("/scripts/{script}"),
        &admin,
        Some(json!({ "body": "Get-Date -Format o" })),
    )
    .await
    .expect(StatusCode::OK);

    // Une entrée par refus, à son nom et dans l'organisation de la requête : ni lecture, ni arrêt,
    // ni écriture d'après l'arrêt, ni refus d'une autre organisation.
    expected.sort();
    assert_eq!(ai_session_refusals(&app, &f.org, &user).await, expected);
}

/// Issue #91 : une entrée qui part vers le poste a toujours son entrée d'audit. Un texte que le
/// journal refuse (caractère NUL, interdit en `jsonb`) ne doit pas atteindre le poste sans trace :
/// avant le correctif, les frappes partaient puis l'audit échouait.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_entree_partie_vers_le_poste_est_toujours_auditee() {
    let app = app().await;
    let f = fleet(&app, "TAB-B2").await;
    let mut phone = inventory("TAB-B2", &[]);
    phone.os.family = rmm_protocol::handshake::OsFamily::Android;
    app.db
        .store_inventory(&f.scope, f.machine.id, &phone)
        .await
        .expect("inventaire");
    enable_desktop(&app, &f.org).await;
    let user = random_user();
    let (id, mcp, mut agent, _session) = opened_session(&app, &f, &user).await;
    agent.keyframe(800, 1280, [240, 240, 240]);
    ok(&app
        .mcp_tool(&mcp, "desktop_screenshot", json!({ "id": id }))
        .await);

    let hostile = "mot\u{0}de passe";
    let typed = app
        .mcp_tool(&mcp, "desktop_type", json!({ "id": id, "text": hostile }))
        .await;
    // Ce qui a atteint le poste, s'il y a quelque chose (délai court : rien n'est attendu).
    let delivered = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let Some(Outgoing::Binary(bytes)) = agent.rx.recv().await else {
                continue;
            };
            if let Ok(RelayFrame::Control(json)) = RelayFrame::decode(&bytes)
                && let Ok(DesktopControl::TypeText { text, .. }) =
                    serde_json::from_slice::<DesktopControl>(&json)
            {
                return text;
            }
        }
    })
    .await
    .ok();
    let journaled = audited(&app, &f.org, "desktop.ai_input")
        .await
        .into_iter()
        .any(|d| d["action"] == "type" && d["request_id"] == id.to_string());
    match delivered {
        Some(text) => assert!(
            journaled,
            "texte remis au poste sans entrée desktop.ai_input : {text:?}"
        ),
        None => assert_eq!(typed["isError"], true, "{typed}"),
    }

    // Un texte ordinaire passe toujours, journalisé.
    ok(&app
        .mcp_tool(&mcp, "desktop_type", json!({ "id": id, "text": "bonjour" }))
        .await);
    let typed = agent
        .next(|c| matches!(c, DesktopControl::TypeText { .. }))
        .await;
    assert!(
        matches!(typed, DesktopControl::TypeText { ref text, .. } if text == "bonjour"),
        "{typed:?}"
    );
    assert!(
        audited(&app, &f.org, "desktop.ai_input")
            .await
            .iter()
            .any(|d| d["text"] == "bonjour")
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn sans_validation_sans_portee_ou_sans_reglage_rien_ne_s_ouvre() {
    let app = app().await;
    let f = fleet(&app, "PC-REFUS").await;
    let user = random_user();
    let without_scope = app.mcp_token(&user, &[(&f.org, "technician")]);
    let mcp = app.mcp_actions_token(&user, &[(&f.org, "technician")]);
    let args = json!({ "machine_id": f.machine.id, "reason": "voir l'écran" });

    // Lecture seule activée : le dépannage visuel reste fermé.
    app.db
        .set_ai_access_settings(
            &f.scope,
            AiAccessSettings {
                enabled: true,
                actions_enabled: true,
                desktop_enabled: false,
            },
        )
        .await
        .expect("réglages");
    refused(
        &app.mcp_tool(&mcp, "desktop_session_propose", args.clone())
            .await,
        "ai_desktop_disabled",
    );
    enable_desktop(&app, &f.org).await;
    refused(
        &app.mcp_tool(&without_scope, "desktop_session_propose", args.clone())
            .await,
        "insufficient_scope",
    );
    // Un viewer n'a pas la prise en main.
    let viewer = app.mcp_actions_token(&random_user(), &[(&f.org, "viewer")]);
    refused(
        &app.mcp_tool(&viewer, "desktop_session_propose", args.clone())
            .await,
        "forbidden",
    );
    // Durée hors bornes.
    let long = json!({ "machine_id": f.machine.id, "reason": "x", "duration_minutes": 31 });
    assert_eq!(
        app.mcp_tool(&mcp, "desktop_session_propose", long).await["isError"],
        true
    );

    let proposed = app.mcp_tool(&mcp, "desktop_session_propose", args).await;
    let id = ok(&proposed)["request_id"].as_str().expect("id").to_owned();
    // Pas encore validée : aucun outil d'écran.
    refused(
        &app.mcp_tool(&mcp, "desktop_screenshot", json!({ "id": id }))
            .await,
        "session_not_open",
    );
    // Un autre membre ne valide pas à la place de la personne ; un viewer non plus.
    let other = app.token(&f.org, &random_user(), "technician");
    app.post(&format!("/ai-actions/{id}/approve"), &other, json!({}))
        .await
        .expect(StatusCode::FORBIDDEN);
    // Machine hors ligne : refus explicite, la demande reste en attente.
    app.hub.set_online(f.agent(), false);
    let token = app.token(&f.org, &user, "technician");
    let offline = app
        .post(&format!("/ai-actions/{id}/approve"), &token, json!({}))
        .await;
    offline.expect(StatusCode::CONFLICT);
    assert_eq!(offline.code(), "machine_offline");
    let still = app.get(&format!("/ai-actions/{id}"), &token).await;
    assert_eq!(still.json()["status"], "pending");
    assert!(desktop_open(&app, &f).is_none());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_reglage_coupe_ferme_la_session_et_une_seconde_session_sur_la_machine_est_refusee() {
    let app = app().await;
    let f = fleet(&app, "PC-REGLAGE").await;
    enable_desktop(&app, &f.org).await;
    let user = random_user();
    let (id, mcp, agent, _) = opened_session(&app, &f, &user).await;
    agent.keyframe(640, 360, [50, 50, 50]);
    ok(&app
        .mcp_tool(&mcp, "desktop_screenshot", json!({ "id": id }))
        .await);
    // Une seule session d'agent IA par machine.
    let second = app
        .mcp_tool(
            &mcp,
            "desktop_session_propose",
            json!({ "machine_id": f.machine.id, "reason": "encore" }),
        )
        .await;
    refused(&second, "desktop_busy");

    // Un admin coupe le dépannage visuel : la session se ferme aussitôt.
    let admin = app.token(&f.org, &random_user(), "admin");
    app.call(
        axum::http::Method::PUT,
        "/ai-access",
        &admin,
        Some(json!({ "enabled": true, "actions_enabled": true, "desktop_enabled": false })),
    )
    .await
    .expect(StatusCode::OK);
    refused(
        &app.mcp_tool(&mcp, "desktop_screenshot", json!({ "id": id }))
            .await,
        "ai_desktop_disabled",
    );
    let token = app.token(&f.org, &user, "technician");
    let read = app.get(&format!("/ai-actions/{id}"), &token).await;
    assert_eq!(read.json()["session_open"], false);
    assert!(read.json()["session_closed_at"].is_string());
    let closes = audited(&app, &f.org, "desktop.ai_session.close").await;
    assert_eq!(closes.len(), 1);
    assert!(
        closes[0]["reason"]
            .as_str()
            .is_some_and(|r| r.contains("désactivé")),
        "{closes:?}"
    );
}

/// ADR 0022 : la session d'un agent IA est toujours la sienne. Un technicien ouvre le bureau entre
/// les vérifications préalables et l'ouverture : la demande est refusée, la session du technicien
/// reste telle quelle.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn l_agent_ia_n_ouvre_pas_de_session_si_un_technicien_vient_d_ouvrir_le_bureau() {
    let app = app().await;
    let f = fleet(&app, "PC-DEJA-OUVERT").await;
    enable_desktop(&app, &f.org).await;
    let user = random_user();
    let mcp = app.mcp_actions_token(&user, &[(&f.org, "technician")]);
    let proposed = app
        .mcp_tool(
            &mcp,
            "desktop_session_propose",
            json!({ "machine_id": f.machine.id, "reason": "dépannage" }),
        )
        .await;
    let id = ok(&proposed)["request_id"].as_str().expect("id").to_owned();

    // Première vérification de présence : celle d'avant la réservation. Seconde : l'ouverture.
    let (relay, org) = (app.relay.clone(), f.org.clone());
    let (machine, agent_id) = (f.machine.id, f.agent());
    app.hub.at_presence_check(2, move || {
        let params = ChannelParams::Desktop(rmm_protocol::relay::DesktopParams {
            consent: rmm_protocol::relay::ConsentMode::Ask,
            operator_name: "tech@exemple.fr".into(),
            view_only: false,
        });
        tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(relay.open_session(
                &OrgScope::system_for(org, "test"),
                machine,
                agent_id,
                params,
            ))
        })
        .expect("bureau du technicien");
    });
    let token = app.token(&f.org, &user, "technician");
    let approved = app
        .post(&format!("/ai-actions/{id}/approve"), &token, json!({}))
        .await;
    approved.expect(StatusCode::CONFLICT);
    assert_eq!(approved.code(), "desktop_in_use");

    // Session du technicien intacte : seul ordre envoyé au poste, à son nom, aucun spectateur.
    let (open, operator) = desktop_open(&app, &f).expect("bureau du technicien");
    assert_eq!(operator, "tech@exemple.fr");
    assert_eq!(app.relay.session_count(), 1);
    let status = app
        .relay
        .status(&f.org, open.session_id)
        .expect("session toujours ouverte");
    assert_eq!(status.viewers, 0);

    // Rien ne reste de l'agent IA ; le motif du refus est lisible.
    let read = app.get(&format!("/ai-actions/{id}"), &token).await;
    let read = read.json();
    assert_eq!(read["status"], "refused");
    assert_ne!(read["session_open"], true);
    assert!(
        read["decision_note"]
            .as_str()
            .is_some_and(|note| note.contains("déjà ouverte")),
        "{read}"
    );
    refused(
        &app.mcp_tool(&mcp, "desktop_screenshot", json!({ "id": id }))
            .await,
        "session_not_open",
    );
    assert!(
        audited(&app, &f.org, "desktop.ai_session.open")
            .await
            .is_empty()
    );
    assert!(audited(&app, &f.org, "desktop.join").await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_refus_de_consentement_ferme_la_session_et_l_agent_le_lit() {
    let app = app().await;
    let f = fleet(&app, "PC-CONSENT-IA").await;
    enable_desktop(&app, &f.org).await;
    let user = random_user();
    let (id, mcp, _agent, session) = opened_session(&app, &f, &user).await;
    app.hub.emit(AgentEvent {
        org: f.org.clone(),
        machine: f.machine.id,
        agent: f.agent(),
        message: AgentMessage::ChannelRefused {
            session_id: session,
            reason: ChannelRefusal::ConsentDenied,
        },
    });
    let closed = tokio::time::timeout(STEP, async {
        loop {
            let read = app
                .get(
                    &format!("/ai-actions/{id}"),
                    &app.token(&f.org, &user, "technician"),
                )
                .await;
            if read.json()["session_closed_at"].is_string() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    assert!(closed.is_ok(), "session close après le refus");
    refused(
        &app.mcp_tool(&mcp, "desktop_screenshot", json!({ "id": id }))
            .await,
        "session_closed",
    );
    let closes = audited(&app, &f.org, "desktop.ai_session.close").await;
    assert!(
        closes[0]["reason"]
            .as_str()
            .is_some_and(|r| r.contains("consent_denied")),
        "{closes:?}"
    );
}

/// C3 : une session, une demande ou une machine d'une autre organisation est introuvable, par
/// chaque outil du dépannage visuel et par la route d'arrêt.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn c3_une_session_d_une_autre_organisation_est_introuvable() {
    let app = app().await;
    let a = fleet(&app, "PC-A").await;
    let b = fleet(&app, "PC-B").await;
    enable_desktop(&app, &a.org).await;
    enable_desktop(&app, &b.org).await;
    let user_b = random_user();
    let (id_b, _, agent_b, _) = opened_session(&app, &b, &user_b).await;
    agent_b.keyframe(320, 200, [1, 2, 3]);

    // La même personne, membre de A seulement, avec un jeton qui n'ouvre que A.
    let mcp_a = app.mcp_actions_token(&user_b, &[(&a.org, "technician")]);
    refused(
        &app.mcp_tool(
            &mcp_a,
            "desktop_session_propose",
            json!({ "machine_id": b.machine.id, "reason": "machine de B" }),
        )
        .await,
        "not_found",
    );
    for (tool, extra) in [
        ("desktop_screenshot", json!({})),
        ("desktop_click", json!({ "x": 1, "y": 1 })),
        ("desktop_move", json!({ "x": 1, "y": 1 })),
        ("desktop_scroll", json!({ "x": 1, "y": 1, "dy": 1 })),
        ("desktop_type", json!({ "text": "a" })),
        ("desktop_key", json!({ "keys": "enter" })),
        ("desktop_select_screen", json!({ "screen": null })),
        ("desktop_session_end", json!({})),
    ] {
        let mut args = extra;
        args["id"] = json!(id_b);
        refused(&app.mcp_tool(&mcp_a, tool, args).await, "not_found");
    }
    let token_a = app.token(&a.org, &user_b, "admin");
    app.post(&format!("/ai-actions/{id_b}/stop"), &token_a, json!({}))
        .await
        .expect(StatusCode::NOT_FOUND);
    app.post(&format!("/ai-actions/{id_b}/approve"), &token_a, json!({}))
        .await
        .expect(StatusCode::NOT_FOUND);
    // Rien de B n'a fuité dans le journal de A.
    let journal_a = audited(&app, &a.org, "desktop.ai_input").await;
    assert!(journal_a.is_empty());
    let read_b = app
        .get(
            &format!("/ai-actions/{id_b}"),
            &app.token(&b.org, &user_b, "technician"),
        )
        .await;
    assert_eq!(
        read_b.json()["session_open"],
        true,
        "la session de B continue"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_session_validee_n_est_pilotee_que_par_le_client_oauth_qui_l_a_proposee() {
    // Issue #66 (CS-01) : la session validée pour le client A ne se pilote, ne se capture ni ne se
    // ferme par le client B de la même personne, avec les mêmes portées.
    let app = app().await;
    let f = fleet(&app, "PC-ACCUEIL").await;
    enable_desktop(&app, &f.org).await;
    let user = random_user();
    let (id, mcp_a, agent, _) = opened_session(&app, &f, &user).await;
    agent.keyframe(320, 200, [10, 120, 200]);
    // A regarde d'abord : une capture de référence existe, un clic de B aboutirait sans contrôle.
    ok(&app
        .mcp_tool(&mcp_a, "desktop_screenshot", json!({ "id": id }))
        .await);

    let mut payload = TestApp::mcp_payload(&user, &[(&f.org, "technician")]);
    payload["client_id"] = json!("client-b");
    payload["azp"] = json!("client-b");
    payload["scope"] = json!("openid profile email offline_access rmm:actions");
    let mcp_b = app.mcp_sign(&payload);
    let tools = [
        ("action_get", json!({})),
        ("desktop_screenshot", json!({})),
        ("desktop_click", json!({ "x": 10, "y": 10 })),
        ("desktop_move", json!({ "x": 10, "y": 10 })),
        ("desktop_scroll", json!({ "x": 10, "y": 10, "dy": 1 })),
        ("desktop_type", json!({ "text": "secret" })),
        ("desktop_key", json!({ "keys": "enter" })),
        ("desktop_select_screen", json!({ "screen": null })),
        ("desktop_session_end", json!({})),
    ];
    for (tool, extra) in &tools {
        let mut args = extra.clone();
        args["id"] = json!(id);
        refused(&app.mcp_tool(&mcp_b, tool, args).await, "not_found");
    }

    // Rien n'a été remis au poste ni capturé pour B ; la session de A continue.
    assert!(audited(&app, &f.org, "desktop.ai_input").await.is_empty());
    assert_eq!(
        audited(&app, &f.org, "desktop.ai_screenshot").await.len(),
        1,
        "seule la capture de A"
    );
    assert!(
        audited(&app, &f.org, "desktop.ai_session.close")
            .await
            .is_empty()
    );
    let console = app.token(&f.org, &user, "technician");
    let read = app.get(&format!("/ai-actions/{id}"), &console).await;
    assert_eq!(read.json()["session_open"], true);

    // Chaque refus est tracé avec le client demandeur et le client appelant.
    let denied = audited(&app, &f.org, "mcp.denied").await;
    for (tool, _) in &tools {
        let entry = denied
            .iter()
            .find(|details| {
                details["reason"] == "foreign_ai_action_request" && details["tool"] == *tool
            })
            .unwrap_or_else(|| panic!("refus de {tool} tracé : {denied:?}"));
        assert_eq!(entry["requesting_client_id"], MCP_CLIENT);
        assert_eq!(entry["calling_client_id"], "client-b");
        assert_eq!(entry["mismatch"], "other_client");
    }

    // A, avec un jeton rafraîchi du même client, garde la main ; aucune action n'a compté.
    let refreshed = app.mcp_actions_token(&user, &[(&f.org, "technician")]);
    ok(&app
        .mcp_tool(&refreshed, "desktop_screenshot", json!({ "id": id }))
        .await);
    let ended = app
        .mcp_tool(&refreshed, "desktop_session_end", json!({ "id": id }))
        .await;
    assert_eq!(ok(&ended)["closed"], true);
    assert_eq!(ok(&ended)["actions"], 0);
}

/// #310 : `dx` ou `dy` à `i32::MIN` (dont `abs()` déborde) est refusé avant toute construction
/// d'entrée ; #294 : une combinaison de touches gonflée d'espaces ou de `+` est refusée et n'entre
/// pas dans l'audit. Rien ne part vers le poste, aucune entrée `desktop.ai_input`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn molette_et_touches_hors_bornes_sont_refusees_sans_rien_envoyer() {
    let app = app().await;
    let f = fleet(&app, "PC-BORNES").await;
    enable_desktop(&app, &f.org).await;
    let user = random_user();
    let (id, mcp, agent, _session) = opened_session(&app, &f, &user).await;
    agent.keyframe(800, 600, [10, 120, 200]);
    ok(&app
        .mcp_tool(&mcp, "desktop_screenshot", json!({ "id": id }))
        .await);

    for args in [
        json!({ "id": id, "x": 1, "y": 1, "dy": i32::MIN }),
        json!({ "id": id, "x": 1, "y": 1, "dx": i32::MIN }),
        json!({ "id": id, "x": 1, "y": 1, "dx": 51 }),
        json!({ "id": id, "x": 1, "y": 1, "dy": -51 }),
    ] {
        let scrolled = app.mcp_tool(&mcp, "desktop_scroll", args.clone()).await;
        refused(&scrolled, "invalid");
    }
    for keys in [
        format!("enter{}", "+".repeat(10_000)),
        format!("enter{}", " ".repeat(10_000)),
    ] {
        let pressed = app
            .mcp_tool(&mcp, "desktop_key", json!({ "id": id, "keys": keys }))
            .await;
        refused(&pressed, "invalid");
    }
    assert!(
        audited(&app, &f.org, "desktop.ai_input").await.is_empty(),
        "aucune entrée refusée n'est journalisée comme partie"
    );

    // Une valeur dans les bornes part toujours.
    ok(&app
        .mcp_tool(
            &mcp,
            "desktop_scroll",
            json!({ "id": id, "x": 1, "y": 1, "dy": -50 }),
        )
        .await);
    let inputs = audited(&app, &f.org, "desktop.ai_input").await;
    assert_eq!(inputs.len(), 1, "{inputs:?}");
    assert_eq!(inputs[0]["dy"], -50);
}

// ---------------------------------------------------------------- liste d'IP de l'organisation

/// Adresse d'un client MCP qui n'est ni [`PEER`] ni dans les plages ajoutées par les tests.
const ELSEWHERE: &str = "192.0.2.50";

async fn allow(app: &TestApp, f: &Fleet, cidr: &str, expired: bool) -> IpEntry {
    app.db
        .add_ip_entry(
            &f.scope,
            NewIpEntry {
                cidr: cidr.into(),
                label: "bureau".into(),
                expires_at: expired
                    .then(|| time::OffsetDateTime::now_utc() - time::Duration::hours(1)),
            },
        )
        .await
        .expect("entrée de la liste d'IP")
}

/// Les outils qui voient l'écran ou agissent dessus, avec des arguments valides.
fn control_tools(id: Uuid) -> Vec<(&'static str, Value)> {
    vec![
        ("desktop_screenshot", json!({ "id": id })),
        ("desktop_click", json!({ "id": id, "x": 10, "y": 10 })),
        ("desktop_move", json!({ "id": id, "x": 10, "y": 10 })),
        (
            "desktop_scroll",
            json!({ "id": id, "x": 10, "y": 10, "dy": 1 }),
        ),
        ("desktop_type", json!({ "id": id, "text": "a" })),
        ("desktop_key", json!({ "id": id, "keys": "enter" })),
        ("desktop_select_screen", json!({ "id": id, "screen": null })),
    ]
}

/// La demande et chaque action exigent une adresse admise par la liste de l'organisation ; les
/// outils de lecture n'en dépendent pas ; la session se termine depuis toute adresse.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_liste_d_ip_de_l_organisation_s_applique_a_chaque_outil_du_bureau() {
    let app = app().await;
    let f = fleet(&app, "PC-LISTE-IP").await;
    enable_desktop(&app, &f.org).await;
    allow(&app, &f, "203.0.113.0/24", false).await;
    let user = random_user();
    // Adresse admise : demande, validation, capture.
    let (id, mcp, agent, _) = opened_session(&app, &f, &user).await;
    agent.keyframe(640, 360, [50, 50, 50]);
    ok(&app
        .mcp_tool(&mcp, "desktop_screenshot", json!({ "id": id }))
        .await);

    // Adresse non admise : la demande et chaque action sont refusées, message dans les deux langues.
    let mut tools = control_tools(id);
    tools.push((
        "desktop_session_propose",
        json!({ "machine_id": f.machine.id, "reason": "voir l'écran" }),
    ));
    for (tool, args) in &tools {
        let result = app
            .mcp_tool_from(ip(ELSEWHERE), &[], &mcp, tool, args.clone())
            .await;
        refused(&result, "ip_not_allowed");
        let body = structured(&result);
        assert!(
            body["message"]
                .as_str()
                .is_some_and(|m| m.contains("liste d'IP")),
            "{tool} : {body}"
        );
        assert!(
            body["message_en"]
                .as_str()
                .is_some_and(|m| m.contains("IP allowlist")),
            "{tool} : {body}"
        );
    }
    assert!(audited(&app, &f.org, "desktop.ai_input").await.is_empty());
    assert_eq!(
        audited(&app, &f.org, "desktop.ai_screenshot").await.len(),
        1,
        "seule la capture de l'adresse admise"
    );

    // Chaque refus est au journal de l'organisation : outil, client, adresse.
    let denials: Vec<_> = app
        .db
        .list_audit(
            &OrgScope::system_for(f.org.clone(), "test"),
            rmm_server_core::PageRequest::first(200),
        )
        .await
        .expect("audit")
        .items
        .into_iter()
        .filter(|entry| entry.action == "operator_ip.denied")
        .collect();
    assert_eq!(denials.len(), tools.len(), "{denials:?}");
    for (tool, _) in &tools {
        let entry = denials
            .iter()
            .find(|entry| entry.details["tool"] == *tool)
            .unwrap_or_else(|| panic!("refus de {tool} tracé : {denials:?}"));
        assert_eq!(entry.outcome, Outcome::Denied);
        assert_eq!(entry.actor_id, user);
        assert_eq!(entry.source_ip, Some(ip(ELSEWHERE)));
        assert_eq!(entry.details["via"], "mcp");
        assert_eq!(entry.details["client_id"], MCP_CLIENT);
    }

    // Les autres outils ne changent pas.
    for (tool, args) in [
        ("machines_list", json!({})),
        ("machine_get", json!({ "id": f.machine.id })),
        ("action_get", json!({ "id": id })),
    ] {
        ok(&app
            .mcp_tool_from(ip(ELSEWHERE), &[], &mcp, tool, args)
            .await);
    }

    // La session n'a pas été touchée par les refus, et se termine depuis l'adresse non admise.
    ok(&app
        .mcp_tool(&mcp, "desktop_screenshot", json!({ "id": id }))
        .await);
    let ended = app
        .mcp_tool_from(
            ip(ELSEWHERE),
            &[],
            &mcp,
            "desktop_session_end",
            json!({ "id": id }),
        )
        .await;
    assert_eq!(ok(&ended)["closed"], true);
    assert_eq!(
        audited(&app, &f.org, "desktop.ai_session.close")
            .await
            .len(),
        1
    );
}

/// La liste est relue à chaque appel : posée, expirée ou vidée pendant une session, elle vaut dès
/// l'action suivante. Sans aucune entrée, toute adresse est admise.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_liste_d_ip_modifiee_pendant_une_session_vaut_des_l_action_suivante() {
    let app = app().await;
    let f = fleet(&app, "PC-LISTE-CHANGE").await;
    enable_desktop(&app, &f.org).await;
    let user = random_user();
    let (id, mcp, agent, _) = opened_session(&app, &f, &user).await;
    agent.keyframe(640, 360, [50, 50, 50]);
    let from = |peer: &'static str, tool: &'static str, args: Value| {
        let (app, mcp) = (&app, &mcp);
        async move { app.mcp_tool_from(ip(peer), &[], mcp, tool, args).await }
    };
    let click = json!({ "id": id, "x": 10, "y": 10 });

    // Aucune entrée : pas de restriction.
    for peer in [PEER, ELSEWHERE] {
        ok(&from(peer, "desktop_screenshot", json!({ "id": id })).await);
    }
    ok(&from(ELSEWHERE, "desktop_click", click.clone()).await);

    // Liste posée : l'adresse qui agissait ne peut plus, l'adresse admise continue.
    let entry = allow(&app, &f, "203.0.113.0/24", false).await;
    refused(
        &from(ELSEWHERE, "desktop_click", click.clone()).await,
        "ip_not_allowed",
    );
    ok(&from(PEER, "desktop_click", click.clone()).await);

    // Toutes les entrées expirées : fermé à tous.
    app.db
        .delete_ip_entry(&f.scope, entry.id)
        .await
        .expect("entrée retirée");
    let expired = allow(&app, &f, "203.0.113.0/24", true).await;
    refused(
        &from(PEER, "desktop_click", click.clone()).await,
        "ip_not_allowed",
    );
    refused(
        &from(PEER, "desktop_screenshot", json!({ "id": id })).await,
        "ip_not_allowed",
    );

    // Liste vidée : de nouveau sans restriction. Trois clics seulement sont partis.
    app.db
        .delete_ip_entry(&f.scope, expired.id)
        .await
        .expect("entrée retirée");
    ok(&from(ELSEWHERE, "desktop_click", click).await);
    assert_eq!(audited(&app, &f.org, "desktop.ai_input").await.len(), 3);
}

/// Seule compte la liste de l'organisation visée par l'appel, même si le jeton en porte plusieurs.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn c3_la_liste_d_ip_d_une_organisation_ne_vaut_que_pour_elle() {
    let app = app().await;
    let a = fleet(&app, "PC-LISTE-A").await;
    let b = fleet(&app, "PC-LISTE-B").await;
    enable_desktop(&app, &a.org).await;
    enable_desktop(&app, &b.org).await;
    allow(&app, &a, "198.51.100.0/24", false).await;
    let mcp = app.mcp_actions_token(
        &random_user(),
        &[(&a.org, "technician"), (&b.org, "technician")],
    );
    let propose = |f: &Fleet| {
        json!({
            "org": f.org.as_str(),
            "machine_id": f.machine.id,
            "reason": "voir l'écran",
        })
    };
    refused(
        &app.mcp_tool(&mcp, "desktop_session_propose", propose(&a))
            .await,
        "ip_not_allowed",
    );
    ok(&app
        .mcp_tool(&mcp, "desktop_session_propose", propose(&b))
        .await);
    assert_eq!(audited(&app, &a.org, "operator_ip.denied").await.len(), 1);
    assert!(audited(&app, &b.org, "operator_ip.denied").await.is_empty());
}

/// L'adresse contrôlée est celle du client : `X-Forwarded-For` n'est lu que d'un proxy de confiance.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn l_adresse_controlee_est_celle_du_client_derriere_le_proxy_de_confiance() {
    let app = app_with_proxy().await;
    let f = fleet(&app, "PC-LISTE-PROXY").await;
    enable_desktop(&app, &f.org).await;
    allow(&app, &f, "198.51.100.0/24", false).await;
    let mcp = app.mcp_actions_token(&random_user(), &[(&f.org, "technician")]);
    let args = json!({ "machine_id": f.machine.id, "reason": "voir l'écran" });
    let listed = [("x-forwarded-for", "198.51.100.20")];
    let unlisted = [("x-forwarded-for", ELSEWHERE)];
    for (peer, headers) in [
        (PROXY, &unlisted[..]),
        // Proxy sans en-tête : l'adresse du client n'est pas connue.
        (PROXY, &[][..]),
        // Pair direct : l'en-tête est ignoré.
        (ELSEWHERE, &listed[..]),
    ] {
        let result = app
            .mcp_tool_from(
                ip(peer),
                headers,
                &mcp,
                "desktop_session_propose",
                args.clone(),
            )
            .await;
        refused(&result, "ip_not_allowed");
    }
    ok(&app
        .mcp_tool_from(ip(PROXY), &listed, &mcp, "desktop_session_propose", args)
        .await);
}
