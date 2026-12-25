//! Poignée de main, enrôlement, refus, remplacement de session et détection de connexion morte,
//! contre une vraie base (job `rust-db`).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use common::*;
use futures_util::{SinkExt, StreamExt};
use rmm_agent::ConnectError;
use rmm_agent::tls::PinnedConnector;
use rmm_protocol::PROTOCOL_VERSION;
use rmm_protocol::codec;
use rmm_protocol::handshake::{
    AgentAuth, AgentHello, RejectReason, ServerAuth, ServerChallenge, Transcript,
};
use rmm_protocol::ids::JobId;
use rmm_protocol::messages::ServerMessage;
use rmm_server_core::repo::machines::{MachineFilter, MachineStatus};
use rmm_server_core::{AgentHub, AuditEntry, Database, OrgScope, Outcome, PageRequest};
use tokio_tungstenite::tungstenite::Message;

const LOCALHOST: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn refused(result: Result<impl Sized, ConnectError>) -> RejectReason {
    match result {
        Err(ConnectError::Rejected(reason)) => reason,
        Err(other) => panic!("refus attendu, obtenu l'erreur : {other}"),
        Ok(_) => panic!("refus attendu, connexion acceptée"),
    }
}

async fn audit(db: &Database, scope: &OrgScope) -> Vec<AuditEntry> {
    db.list_audit(scope, PageRequest::first(200))
        .await
        .expect("journal d'audit")
        .items
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn enrolement_puis_reconnexion_sans_jeton_et_audit_avec_ip_source() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let org = random_org();
    let scope = system(&org);
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;

    let agent = SimAgent::new("PC-ENROLE");
    let (ws, accepted) = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await
        .expect("enrôlement");
    assert_eq!(accepted.agent_id, agent.agent_id());
    assert_eq!(accepted.heartbeat, Duration::from_secs(1));
    assert!(gateway.hub.is_online(&agent.agent_id()));
    let machine = machine_of(&db, agent.agent_id()).await;
    assert_eq!(machine.hostname, "PC-ENROLE");
    assert_eq!(machine.group_id, group.id);
    assert_eq!(
        gateway.hub.session_of(&agent.agent_id()),
        Some((org.clone(), machine.id))
    );
    let (db_ref, scope_ref, machine_id) = (&db, &scope, machine.id);
    eventually("machine en ligne en base", move || async move {
        let machine = db_ref.get_machine(scope_ref, machine_id).await;
        machine.expect("machine").status == MachineStatus::Online
    })
    .await;
    drop(ws);

    // Le jeton est épuisé, mais un agent connu n'en a plus besoin : même machine.
    let (_ws, _) = agent
        .connect(&gateway.url(), gateway.fingerprint, None)
        .await
        .expect("reconnexion");
    assert_eq!(machine_of(&db, agent.agent_id()).await.id, machine.id);

    let entries = audit(&db, &scope).await;
    let enrolled = entries
        .iter()
        .find(|e| e.action == "machine.enroll" && e.outcome == Outcome::Success)
        .expect("enrôlement audité");
    assert_eq!(enrolled.source_ip, Some(LOCALHOST));
    assert_eq!(enrolled.actor_kind, "agent");
    gateway.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn s5_jeton_expire_revoque_epuise_ou_inconnu_refuse() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let org = random_org();
    let scope = system(&org);
    let group = group(&db, &scope).await;
    let url = gateway.url();
    let pin = gateway.fingerprint;

    // Expiré.
    let expired = token(&db, &scope, &group, 5, time::Duration::seconds(1)).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let result = SimAgent::new("PC-EXP")
        .connect(&url, pin, Some(&expired))
        .await;
    assert_eq!(refused(result), RejectReason::EnrollmentRefused);

    // Révoqué.
    let (revoked_id, revoked) =
        token_and_id(&db, &scope, &group, 5, time::Duration::hours(1)).await;
    db.revoke_enrollment_token(&scope, revoked_id)
        .await
        .expect("révocation");
    let result = SimAgent::new("PC-REV")
        .connect(&url, pin, Some(&revoked))
        .await;
    assert_eq!(refused(result), RejectReason::EnrollmentRefused);

    // Épuisé.
    let single = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let (_first, _) = SimAgent::new("PC-1")
        .connect(&url, pin, Some(&single))
        .await
        .expect("premier usage");
    let result = SimAgent::new("PC-2")
        .connect(&url, pin, Some(&single))
        .await;
    assert_eq!(refused(result), RejectReason::EnrollmentRefused);

    // Inconnu, et agent inconnu sans jeton.
    let result = SimAgent::new("PC-X")
        .connect(&url, pin, Some("rmm_enr_jeton-qui-n-existe-pas"))
        .await;
    assert_eq!(refused(result), RejectReason::EnrollmentRefused);
    let result = SimAgent::new("PC-Y").connect(&url, pin, None).await;
    assert_eq!(refused(result), RejectReason::EnrollmentRefused);

    // Les refus sur un jeton connu sont audités dans son organisation, avec l'IP et la cause.
    let entries = audit(&db, &scope).await;
    let mut reasons: Vec<String> = entries
        .iter()
        .filter(|e| e.action == "machine.enroll" && e.outcome == Outcome::Denied)
        .map(|e| {
            assert_eq!(e.source_ip, Some(LOCALHOST));
            assert!(!e.details.to_string().contains("rmm_enr_"), "aucun secret");
            e.details["reason"].as_str().expect("cause").to_owned()
        })
        .collect();
    reasons.sort();
    assert_eq!(reasons, ["exhausted", "expired", "revoked"]);
    let machines = db
        .list_machines(&scope, &MachineFilter::default(), PageRequest::first(50))
        .await
        .expect("machines");
    assert_eq!(machines.items.len(), 1, "seul PC-1 est enrôlé");
    gateway.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_agent_desactive_est_refuse_et_le_refus_est_audite() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let org = random_org();
    let scope = system(&org);
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let agent = SimAgent::new("PC-DESACTIVE");
    let (ws, _) = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await
        .expect("enrôlement");
    drop(ws);
    // La passerelle ne retire la première session du registre qu'après avoir lu la fin du flux et
    // vidé ses écritures en base : sur un runner chargé, c'était parfois après le refus qui suit,
    // et l'assertion finale voyait cette session-là et non la connexion refusée. On attend ce
    // retrait avant de désactiver la machine.
    let (hub, id) = (&gateway.hub, agent.agent_id());
    eventually("première session fermée", move || async move {
        !hub.is_online(&id)
    })
    .await;
    let machine = machine_of(&db, agent.agent_id()).await;
    db.set_machine_disabled(&scope, machine.id, true)
        .await
        .expect("désactivation");

    let result = agent
        .connect(&gateway.url(), gateway.fingerprint, None)
        .await;
    assert_eq!(refused(result), RejectReason::AgentDisabled);
    assert!(
        !gateway.hub.is_online(&agent.agent_id()),
        "la connexion refusée n'est pas inscrite au registre"
    );
    let entries = audit(&db, &scope).await;
    let denied = entries
        .iter()
        .find(|e| e.action == "agent.connect" && e.outcome == Outcome::Denied)
        .expect("refus audité");
    assert_eq!(denied.source_ip, Some(LOCALHOST));
    assert_eq!(
        denied.target_id.as_deref(),
        Some(machine.id.to_string().as_str())
    );
    gateway.stop().await;
}

/// Machine retirée du parc (ADR 0012) : sa session en cours est coupée, sa reconnexion refusée
/// comme celle d'un agent inconnu (y compris avec le jeton déjà consommé) ; un nouveau jeton
/// l'enrôle comme une nouvelle machine.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_machine_retiree_est_refusee_comme_un_inconnu_puis_reenrolee() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let org = random_org();
    let scope = system(&org);
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let agent = SimAgent::new("PC-RETIRE");
    let (_ws, _) = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await
        .expect("enrôlement");
    let old = machine_of(&db, agent.agent_id()).await;

    // Ce que fait l'API au retrait : suppression logique, puis coupure de la session.
    db.delete_machine(&scope, old.id).await.expect("retrait");
    assert!(gateway.hub.disconnect(&agent.agent_id()), "session coupée");
    let (hub, id) = (&gateway.hub, agent.agent_id());
    eventually("session fermée", move || async move { !hub.is_online(&id) }).await;

    let result = agent
        .connect(&gateway.url(), gateway.fingerprint, None)
        .await;
    assert_eq!(refused(result), RejectReason::EnrollmentRefused);
    let result = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await;
    assert_eq!(refused(result), RejectReason::EnrollmentRefused);
    assert!(!gateway.hub.is_online(&agent.agent_id()));
    // Refusé comme un inconnu : aucun « agent.connect » refusé n'est écrit pour la machine.
    let entries = audit(&db, &scope).await;
    assert!(
        !entries
            .iter()
            .any(|e| e.action == "agent.connect" && e.outcome == Outcome::Denied),
        "{entries:?}"
    );

    let fresh = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let (_ws, accepted) = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&fresh))
        .await
        .expect("réenrôlement");
    assert_eq!(accepted.agent_id, agent.agent_id());
    let new = machine_of(&db, agent.agent_id()).await;
    assert_ne!(new.id, old.id);
    assert_eq!(
        gateway.hub.session_of(&agent.agent_id()),
        Some((org.clone(), new.id))
    );
    gateway.stop().await;
}

/// Poignée de main faite main : annonce `version` et `agent_nonce`, puis envoie la réponse que
/// `answer` donne au défi. Rend la première réponse du serveur qui n'est pas un défi.
async fn raw_handshake(
    gateway: &TestGateway,
    version: u16,
    agent_nonce: [u8; 32],
    answer: impl FnOnce([u8; 32], &ServerChallenge) -> AgentAuth,
) -> ServerAuth {
    let connector =
        PinnedConnector::new(gateway.fingerprint, Duration::from_secs(10)).expect("connecteur");
    let (mut ws, seen) = connector.connect(&gateway.url()).await.expect("connexion");
    let hello = AgentHello {
        protocol_version: version,
        server_certificate_sha256: seen,
        agent_nonce,
    };
    ws.send(Message::text(codec::encode(&hello).expect("encodage")))
        .await
        .expect("envoi");
    let mut answer = Some(answer);
    loop {
        let Message::Text(text) = ws.next().await.expect("réponse").expect("trame") else {
            continue;
        };
        if let Ok(challenge) = codec::decode::<ServerChallenge>(text.as_str()) {
            let answer = answer.take().expect("un seul défi");
            let auth = answer(seen, &challenge);
            ws.send(Message::text(codec::encode(&auth).expect("encodage")))
                .await
                .expect("envoi");
        } else {
            return codec::decode(text.as_str()).expect("réponse");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_version_de_protocole_inconnue_est_refusee_avant_le_defi() {
    let _db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let answer = raw_handshake(&gateway, PROTOCOL_VERSION + 1, [5u8; 32], |_, _| {
        panic!("aucun défi ne doit être envoyé")
    })
    .await;
    assert_eq!(
        answer,
        ServerAuth::Rejected {
            reason: RejectReason::UnsupportedVersion
        }
    );
    gateway.stop().await;
}

/// Une réponse d'agent valide, acceptée une fois puis renvoyée telle quelle sur une autre connexion
/// avec le même nonce d'agent : le nonce du serveur a changé, la signature ne vaut plus.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_authentification_d_agent_rejouee_est_refusee() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let scope = system(&random_org());
    let group = group(&db, &scope).await;
    // Deux utilisations : le refus du rejeu ne doit rien à l'épuisement du jeton.
    let secret = token(&db, &scope, &group, 2, time::Duration::hours(1)).await;

    let key = random_signing_key();
    let agent_nonce = [6u8; 32];
    let mut recorded = None;
    let first = raw_handshake(
        &gateway,
        PROTOCOL_VERSION,
        agent_nonce,
        |seen, challenge| {
            let public = key.verifying_key().to_bytes();
            let transcript = Transcript::new(
                PROTOCOL_VERSION,
                &seen,
                &agent_nonce,
                &challenge.server_nonce,
                &public,
            );
            let auth = AgentAuth {
                agent_public_key: public,
                signature: transcript.sign_as_agent(&key),
                info: agent_info("PC-REJEU"),
                enrollment_token: Some(secret),
            };
            recorded = Some(auth.clone());
            auth
        },
    )
    .await;
    assert!(matches!(first, ServerAuth::Accepted { .. }), "{first:?}");

    let recorded = recorded.expect("réponse enregistrée");
    let replayed = raw_handshake(&gateway, PROTOCOL_VERSION, agent_nonce, |_, _| recorded).await;
    assert_eq!(
        replayed,
        ServerAuth::Rejected {
            reason: RejectReason::InvalidSignature
        }
    );
    gateway.stop().await;
}

/// Client fait main : signature corrompue, ou empreinte de certificat d'un intermédiaire.
async fn tampered_handshake(gateway: &TestGateway, wrong_certificate: bool) -> ServerAuth {
    let connector =
        PinnedConnector::new(gateway.fingerprint, Duration::from_secs(10)).expect("connecteur");
    let (mut ws, seen) = connector.connect(&gateway.url()).await.expect("connexion");
    let announced = if wrong_certificate { [0xee; 32] } else { seen };
    let key = random_signing_key();
    let agent_nonce = [7u8; 32];
    let hello = AgentHello {
        protocol_version: PROTOCOL_VERSION,
        server_certificate_sha256: announced,
        agent_nonce,
    };
    ws.send(Message::text(codec::encode(&hello).expect("encodage")))
        .await
        .expect("envoi");
    let challenge: ServerChallenge = loop {
        match ws.next().await.expect("réponse").expect("trame") {
            Message::Text(text) => break codec::decode(text.as_str()).expect("défi"),
            _ => continue,
        }
    };
    assert_eq!(challenge.server_certificate_sha256, seen);
    let public = key.verifying_key().to_bytes();
    let transcript = Transcript::new(
        PROTOCOL_VERSION,
        &announced,
        &agent_nonce,
        &challenge.server_nonce,
        &public,
    );
    let mut signature = transcript.sign_as_agent(&key);
    if !wrong_certificate {
        signature[0] ^= 0x01;
    }
    let auth = AgentAuth {
        agent_public_key: public,
        signature,
        info: agent_info("PC-FAUX"),
        enrollment_token: None,
    };
    ws.send(Message::text(codec::encode(&auth).expect("encodage")))
        .await
        .expect("envoi");
    loop {
        match ws.next().await.expect("réponse").expect("trame") {
            Message::Text(text) => return codec::decode(text.as_str()).expect("réponse"),
            _ => continue,
        }
    }
}

/// Poignée de main correctement signée, dont l'annonce est retouchée en JSON avant l'envoi : un
/// agent plus récent que le serveur.
async fn handshake_with_info(gateway: &TestGateway, info: serde_json::Value) -> ServerAuth {
    let connector =
        PinnedConnector::new(gateway.fingerprint, Duration::from_secs(10)).expect("connecteur");
    let (mut ws, seen) = connector.connect(&gateway.url()).await.expect("connexion");
    let key = random_signing_key();
    let agent_nonce = [9u8; 32];
    let hello = AgentHello {
        protocol_version: PROTOCOL_VERSION,
        server_certificate_sha256: seen,
        agent_nonce,
    };
    ws.send(Message::text(codec::encode(&hello).expect("encodage")))
        .await
        .expect("envoi");
    let challenge: ServerChallenge = loop {
        match ws.next().await.expect("réponse").expect("trame") {
            Message::Text(text) => break codec::decode(text.as_str()).expect("défi"),
            _ => continue,
        }
    };
    let public = key.verifying_key().to_bytes();
    let transcript = Transcript::new(
        PROTOCOL_VERSION,
        &seen,
        &agent_nonce,
        &challenge.server_nonce,
        &public,
    );
    let auth = AgentAuth {
        agent_public_key: public,
        signature: transcript.sign_as_agent(&key),
        info: agent_info("PC-RECENT"),
        enrollment_token: None,
    };
    let mut frame: serde_json::Value =
        serde_json::from_str(&codec::encode(&auth).expect("encodage")).expect("trame JSON");
    frame["msg"]["info"] = info;
    ws.send(Message::text(frame.to_string()))
        .await
        .expect("envoi");
    loop {
        match ws.next().await.expect("réponse").expect("trame") {
            Message::Text(text) => return codec::decode(text.as_str()).expect("réponse"),
            _ => continue,
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_agent_d_un_systeme_inconnu_est_refuse_explicitement() {
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let info = serde_json::json!({
        "agent_version": "9.0.0",
        "os": "fuchsia",
        "arch": "aarch64",
        "hostname": "tel",
        "os_version": "15",
        "capabilities": ["inventory"],
    });
    assert_eq!(
        handshake_with_info(&gateway, info).await,
        ServerAuth::Rejected {
            reason: RejectReason::UnsupportedVersion
        }
    );
    gateway.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn signature_invalide_interception_et_chemin_inconnu_refuses() {
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;

    assert_eq!(
        tampered_handshake(&gateway, false).await,
        ServerAuth::Rejected {
            reason: RejectReason::InvalidSignature
        }
    );
    assert_eq!(
        tampered_handshake(&gateway, true).await,
        ServerAuth::Rejected {
            reason: RejectReason::CertificateMismatch
        }
    );

    // L'écouteur agents ne sert que /agent (§7.6).
    let connector =
        PinnedConnector::new(gateway.fingerprint, Duration::from_secs(10)).expect("connecteur");
    let url = format!("wss://{}/api/console", gateway.addr);
    assert!(matches!(
        connector.connect(&url).await,
        Err(ConnectError::WebSocket(_))
    ));

    // Un autre certificat épinglé (proxy TLS, réinstallation) fait échouer la connexion.
    let wrong = PinnedConnector::new([1u8; 32], Duration::from_secs(10)).expect("connecteur");
    assert!(matches!(
        wrong.connect(&gateway.url()).await,
        Err(ConnectError::Tls(_))
    ));
    gateway.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_nouvelle_connexion_remplace_l_ancienne_session() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let org = random_org();
    let scope = system(&org);
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let agent = SimAgent::new("PC-DOUBLE");
    let (first, _) = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await
        .expect("première connexion");
    let first = tokio::spawn(keep_alive(first));
    let (mut second, _) = agent
        .connect(&gateway.url(), gateway.fingerprint, None)
        .await
        .expect("seconde connexion");

    let end = tokio::time::timeout(STEP, first)
        .await
        .expect("l'ancienne session doit être fermée")
        .expect("tâche");
    assert_eq!(end, "fermée par le serveur");
    assert!(gateway.hub.is_online(&agent.agent_id()));

    // Les ordres vont à la nouvelle session.
    let job_id = JobId::new_random();
    gateway
        .hub
        .send(&agent.agent_id(), ServerMessage::CancelCommand { job_id })
        .expect("envoi");
    assert_eq!(
        next_order(&mut second).await,
        ServerMessage::CancelCommand { job_id }
    );

    // La nouvelle session répond désormais aux battements : sans réponse, la passerelle la tenait
    // pour morte au bout de trois battements (3 s) et la machine passait, à raison, hors ligne
    // quand le runner était lent.
    let second = tokio::spawn(keep_alive(second));

    // Une seule machine, toujours en ligne en base après la fin de l'ancienne session.
    let machines = db
        .list_machines(&scope, &MachineFilter::default(), PageRequest::first(50))
        .await
        .expect("machines");
    assert_eq!(machines.items.len(), 1);
    // Fenêtre laissée à l'ancienne session pour finir (un « hors ligne » de sa part viendrait après
    // la fermeture vue par l'agent) ; l'écriture « en ligne » de la nouvelle session, asynchrone,
    // est ensuite attendue au lieu d'être supposée faite.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (db_ref, agent_id) = (&db, agent.agent_id());
    eventually("machine en ligne en base", move || async move {
        machine_of(db_ref, agent_id).await.status == MachineStatus::Online
    })
    .await;
    assert!(
        gateway.hub.is_online(&agent.agent_id()) && !second.is_finished(),
        "la nouvelle session est restée ouverte"
    );
    gateway.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_connexion_muette_est_detectee_morte_et_la_machine_passe_hors_ligne() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let org = random_org();
    let scope = system(&org);
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let agent = SimAgent::new("PC-MUET");
    // L'agent ne lit plus rien et ne répond à aucun Ping.
    let (_silent, _) = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await
        .expect("connexion");
    assert!(gateway.hub.is_online(&agent.agent_id()));
    let machine = machine_of(&db, agent.agent_id()).await;

    // Battement d'une seconde, trois battements manqués : coupée en quelques secondes.
    let hub = gateway.hub.clone();
    let id = agent.agent_id();
    eventually("session muette fermée", || {
        let hub = hub.clone();
        async move { !hub.is_online(&id) }
    })
    .await;
    let (db_ref, scope_ref, machine_id) = (&db, &scope, machine.id);
    eventually("machine hors ligne en base", move || async move {
        let machine = db_ref.get_machine(scope_ref, machine_id).await;
        machine.expect("machine").status == MachineStatus::Offline
    })
    .await;
    assert_eq!(
        gateway.hub.send(&id, ServerMessage::Ping { seq: 1 }),
        Err(rmm_server_core::DispatchError::Offline)
    );
    gateway.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn l_arret_propre_ferme_les_sessions_et_marque_les_machines_hors_ligne() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let org = random_org();
    let scope = system(&org);
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let agent = SimAgent::new("PC-ARRET");
    let (ws, _) = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await
        .expect("connexion");
    let alive = tokio::spawn(keep_alive(ws));
    let machine = machine_of(&db, agent.agent_id()).await;

    gateway.stop().await;
    let end = tokio::time::timeout(STEP, alive)
        .await
        .expect("session fermée")
        .expect("tâche");
    assert_eq!(end, "fermée par le serveur");
    assert_eq!(
        db.get_machine(&scope, machine.id)
            .await
            .expect("machine")
            .status,
        MachineStatus::Offline
    );
}

/// #4 : une machine désactivée qui rejoue sa poignée de main en boucle, avec un nom d'hôte
/// démesuré, n'écrit qu'une entrée d'audit par fenêtre, au nom d'hôte borné. Avant : une entrée
/// par tentative, avec le nom d'hôte tel que reçu.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_machine_desactivee_qui_insiste_n_est_auditee_qu_une_fois() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let org = random_org();
    let scope = system(&org);
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let agent = SimAgent::new("PC-INSISTANT");
    let (ws, _) = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await
        .expect("enrôlement");
    drop(ws);
    let machine = machine_of(&db, agent.agent_id()).await;
    db.set_machine_disabled(&scope, machine.id, true)
        .await
        .expect("désactivation");

    let huge = format!("PC\n{}", "H".repeat(30_000));
    for _ in 0..20 {
        let result = agent
            .connect_with(&gateway.url(), gateway.fingerprint, None, agent_info(&huge))
            .await;
        assert_eq!(refused(result), RejectReason::AgentDisabled);
    }
    let entries = audit(&db, &scope).await;
    let denied: Vec<&AuditEntry> = entries
        .iter()
        .filter(|e| e.action == "agent.connect" && e.outcome == Outcome::Denied)
        .collect();
    assert_eq!(denied.len(), 1, "une entrée par fenêtre : {}", denied.len());
    let hostname = denied[0].details["hostname"].as_str().expect("nom d'hôte");
    assert_eq!(hostname.chars().count(), 255);
    assert!(!hostname.contains('\n'));
    gateway.stop().await;
}

/// #4 : un jeton d'enrôlement mort présenté en boucle (une clé neuve à chaque fois) n'écrit
/// qu'une entrée d'audit par fenêtre. Avant : une entrée par tentative.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_jeton_mort_presente_en_boucle_n_est_audite_qu_une_fois() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let scope = system(&random_org());
    let group = group(&db, &scope).await;
    let (revoked_id, revoked) =
        token_and_id(&db, &scope, &group, 5, time::Duration::hours(1)).await;
    db.revoke_enrollment_token(&scope, revoked_id)
        .await
        .expect("révocation");
    for i in 0..10 {
        let result = SimAgent::new(&format!("PC-{i}"))
            .connect(&gateway.url(), gateway.fingerprint, Some(&revoked))
            .await;
        assert_eq!(refused(result), RejectReason::EnrollmentRefused);
    }
    let entries = audit(&db, &scope).await;
    let denied = entries
        .iter()
        .filter(|e| e.action == "machine.enroll" && e.outcome == Outcome::Denied)
        .count();
    assert_eq!(denied, 1);
    gateway.stop().await;
}
