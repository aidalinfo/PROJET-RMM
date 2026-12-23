//! Connexion épinglée, enrôlement, reconnexion (CDC §4.3 mécanisme 1, S1, S3, S4 ; lot 0 critères
//! 2 et 7).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]
#![cfg(target_os = "linux")]

mod common;

use common::{
    AgentFiles, FakeServer, RunningAgent, STEP, ServerBehavior, TlsIdentity, is_connected,
    random_signing_key,
};
use rmm_agent::{AgentEvent, ConnectError, KeyStore, SessionEnd};
use rmm_protocol::handshake::{AgentCapability, HandshakeError, OsFamily};
use rmm_protocol::ids::{AgentId, DeploymentId};
use rmm_protocol::messages::{AgentMessage, ServerMessage};
use rmm_protocol::package::{CANCELLED_NOT_RUNNING, InstallStatus};

const TOKEN: &str = "jeton-de-groupe-42";

#[tokio::test]
async fn enrolement_complet_puis_jeton_efface() {
    let server = FakeServer::start().await;
    let files = AgentFiles::new(&server.url(), server.tls().fingerprint(), Some(TOKEN), "");
    let mut agent = RunningAgent::start(files.agent());

    let (_conn, auth) = server.accept_session(30).await;
    assert_eq!(auth.enrollment_token.as_deref(), Some(TOKEN));
    assert_eq!(
        AgentId::from_public_key(&auth.agent_public_key),
        agent.agent_id,
        "l'identité est l'empreinte de la clé publique"
    );
    assert_eq!(auth.info.os, OsFamily::Linux);
    assert!(auth.info.capabilities.contains(&AgentCapability::Command));
    assert!(auth.info.capabilities.contains(&AgentCapability::Inventory));
    assert!(!auth.info.capabilities.contains(&AgentCapability::EventLog));

    agent
        .wait_for(|event| matches!(event, AgentEvent::Enrolled(_)))
        .await;
    agent.wait_for(is_connected).await;

    let config = files.config_text();
    assert!(
        !config.contains(TOKEN),
        "le jeton doit être effacé : {config}"
    );
    assert!(!config.contains("enrollment_token"));
    assert!(
        config.contains("server_url"),
        "le reste du fichier est gardé"
    );
    assert_eq!(
        files.key_store().load_server_key().expect("clé du serveur"),
        Some(server.server_key.verifying_key().to_bytes())
    );
    let stored = files
        .key_store()
        .load_agent_key()
        .expect("clé de l'agent")
        .expect("clé présente");
    assert_eq!(stored.verifying_key().to_bytes(), auth.agent_public_key);
    agent.stop().await;
}

#[tokio::test]
async fn reconnexion_sans_jeton_avec_la_meme_identite() {
    let server = FakeServer::start().await;
    let files = AgentFiles::new(&server.url(), server.tls().fingerprint(), Some(TOKEN), "");

    let mut first = RunningAgent::start(files.agent());
    let (_conn, first_auth) = server.accept_session(30).await;
    first.wait_for(is_connected).await;
    let first_id = first.agent_id;
    first.stop().await;

    // Redémarrage de l'agent (nouveau processus : configuration et clés relues sur disque).
    let mut second = RunningAgent::start(files.agent());
    let (_conn, second_auth) = server.accept_session(30).await;
    second.wait_for(is_connected).await;
    assert_eq!(second_auth.enrollment_token, None);
    assert_eq!(second_auth.agent_public_key, first_auth.agent_public_key);
    assert_eq!(second.agent_id, first_id);
    second.stop().await;
}

#[tokio::test]
async fn un_certificat_different_de_l_epingle_est_refuse_sans_rien_envoyer() {
    // L'agent a épinglé le vrai certificat ; un intermédiaire présente le sien (proxy TLS, S3).
    let genuine = TlsIdentity::generate();
    let proxy = FakeServer::start().await;
    let files = AgentFiles::new(&proxy.url(), genuine.fingerprint(), Some(TOKEN), "");
    let mut agent = files.agent();

    let (agent_side, server_side) = tokio::join!(
        tokio::time::timeout(STEP, agent.connect_once()),
        proxy.accept_tls(),
    );
    let error = agent_side
        .expect("délai")
        .err()
        .expect("la connexion doit échouer");
    assert!(matches!(error, ConnectError::Tls(_)), "{error:?}");
    assert!(
        server_side.is_err(),
        "la poignée de main TLS ne doit pas aboutir : aucune donnée applicative ne passe"
    );

    assert!(
        files.config_text().contains(TOKEN),
        "le jeton n'est pas consommé"
    );
    assert_eq!(files.key_store().load_server_key().expect("lecture"), None);
}

#[tokio::test]
async fn une_signature_serveur_invalide_est_refusee_a_l_enrolement() {
    let server = FakeServer::start().await;
    let files = AgentFiles::new(&server.url(), server.tls().fingerprint(), Some(TOKEN), "");
    let mut agent = files.agent();

    let (agent_side, _) = tokio::join!(agent.connect_once(), async {
        let mut conn = server.accept().await;
        conn.handshake(&server, ServerBehavior::CorruptSignature, 30)
            .await;
        conn
    });
    let error = agent_side.err().expect("refus attendu");
    assert!(
        matches!(
            error,
            ConnectError::Handshake(HandshakeError::InvalidSignature)
        ),
        "{error:?}"
    );
    assert!(!agent.is_enrolled());
    assert!(
        files.config_text().contains(TOKEN),
        "le jeton reste en place"
    );
    assert_eq!(files.key_store().load_server_key().expect("lecture"), None);
}

#[tokio::test]
async fn une_autre_cle_serveur_que_celle_enregistree_est_refusee() {
    let server = FakeServer::start().await;
    let files = AgentFiles::new(&server.url(), server.tls().fingerprint(), Some(TOKEN), "");
    let mut agent = files.agent();
    let (enrolled, _) = tokio::join!(agent.connect_once(), server.accept_session(30));
    enrolled.expect("enrôlement");

    // Même certificat TLS, mais signature faite avec une autre clé d'identité.
    let (agent_side, _) = tokio::join!(agent.connect_once(), async {
        let mut conn = server.accept().await;
        conn.handshake(
            &server,
            ServerBehavior::OtherKey(Box::new(random_signing_key())),
            30,
        )
        .await;
        conn
    });
    let error = agent_side.err().expect("refus attendu");
    assert!(
        matches!(error, ConnectError::ServerKeyMismatch),
        "{error:?}"
    );
    assert_eq!(
        files.key_store().load_server_key().expect("lecture"),
        Some(server.server_key.verifying_key().to_bytes()),
        "la clé enregistrée n'est pas remplacée"
    );
}

#[tokio::test]
async fn l_agent_se_reconnecte_seul_apres_une_coupure_brutale_du_serveur() {
    let server = FakeServer::start().await;
    let files = AgentFiles::new(&server.url(), server.tls().fingerprint(), Some(TOKEN), "");
    let mut agent = RunningAgent::start(files.agent());
    let (conn, _) = server.accept_session(30).await;
    agent.wait_for(is_connected).await;

    // Coupure brutale : connexion et écouteur détruits sans trame de fermeture.
    let addr = server.addr;
    let tls = server.tls().clone();
    let server_key = server.server_key.clone();
    drop(conn);
    drop(server);
    let event = agent
        .wait_for(|event| matches!(event, AgentEvent::Disconnected(_)))
        .await;
    assert!(
        matches!(
            event,
            AgentEvent::Disconnected(SessionEnd::ConnectionLost(_))
        ),
        "{event:?}"
    );
    // Pendant l'arrêt, les tentatives échouent et l'agent persiste.
    agent
        .wait_for(|event| matches!(event, AgentEvent::ConnectFailed(_)))
        .await;

    // Le serveur revient sur la même adresse.
    let server = FakeServer::start_with(tls, server_key, Some(addr)).await;
    let (_conn, auth) = server.accept_session(30).await;
    assert_eq!(auth.enrollment_token, None);
    agent.wait_for(is_connected).await;
    agent.stop().await;
}

/// #339 : le résultat d'une installation est renvoyé à chaque connexion jusqu'à l'accusé de réception
/// du serveur, et une annulation reçue entre-temps rend ce résultat, pas « aucune en cours ».
#[tokio::test]
async fn un_resultat_d_installation_est_renvoye_jusqu_a_l_accuse_de_reception() {
    let server = FakeServer::start().await;
    let files = AgentFiles::new(&server.url(), server.tls().fingerprint(), None, "");
    let deployment_id = DeploymentId::new_random();
    let witnesses = files.state_dir().join("installs");
    std::fs::create_dir_all(&witnesses).expect("répertoire");
    let started_at = "2026-12-22T10:00:00Z";
    let witness = serde_json::json!({
        "deployment_id": deployment_id,
        "attempt": 1,
        "started_at": started_at,
        "result": {
            "deployment_id": deployment_id,
            "status": InstallStatus::Succeeded { reboot_required: false },
            "started_at": started_at,
            "duration_ms": 5,
            "attempt": 1,
        },
    });
    std::fs::write(
        witnesses.join(format!("{deployment_id}.1.json")),
        witness.to_string(),
    )
    .expect("témoin");
    let status = |message: AgentMessage| match message {
        AgentMessage::PackageResult(result) => {
            assert_eq!(result.deployment_id, deployment_id);
            result.status
        }
        other => panic!("résultat attendu : {other:?}"),
    };
    let succeeded = InstallStatus::Succeeded {
        reboot_required: false,
    };
    let agent = RunningAgent::start(files.agent());

    // Coupure sans annulation, puis avec : le serveur n'a rien enregistré.
    let (mut conn, _) = server.accept_session(30).await;
    assert_eq!(status(conn.recv().await), succeeded);
    drop(conn);
    let (mut conn, _) = server.accept_session(30).await;
    assert_eq!(status(conn.recv().await), succeeded);
    let cancel = ServerMessage::CancelDeployment { deployment_id };
    conn.send(&cancel).await;
    assert_eq!(status(conn.recv().await), succeeded);
    conn.send(&ServerMessage::PackageResultRecorded {
        deployment_id,
        attempt: Some(1),
    })
    .await;
    conn.send(&cancel).await;
    assert_eq!(
        status(conn.recv().await),
        InstallStatus::Cancelled {
            detail: CANCELLED_NOT_RUNNING.into()
        }
    );
    agent.stop().await;
}

#[tokio::test]
async fn une_connexion_muette_est_detectee_morte_puis_reprise() {
    let server = FakeServer::start().await;
    let files = AgentFiles::new(&server.url(), server.tls().fingerprint(), None, "");
    let mut agent = RunningAgent::start(files.agent());
    // Battement d'une seconde, deux intervalles manqués tolérés : le serveur se tait ensuite.
    let (_silent, _) = server.accept_session(1).await;
    agent.wait_for(is_connected).await;
    agent
        .wait_for(|event| {
            matches!(
                event,
                AgentEvent::Disconnected(SessionEnd::HeartbeatTimeout)
            )
        })
        .await;
    let (_conn, _) = server.accept_session(30).await;
    agent.wait_for(is_connected).await;
    agent.stop().await;
}

#[tokio::test]
async fn l_agent_repond_aux_battements_de_coeur() {
    let server = FakeServer::start().await;
    let files = AgentFiles::new(&server.url(), server.tls().fingerprint(), None, "");
    let mut agent = RunningAgent::start(files.agent());
    let (mut conn, _) = server.accept_session(30).await;
    agent.wait_for(is_connected).await;
    for seq in [1u64, 2, 3] {
        conn.send(&rmm_protocol::messages::ServerMessage::Ping { seq })
            .await;
        assert_eq!(
            conn.recv().await,
            rmm_protocol::messages::AgentMessage::Pong { seq }
        );
    }
    agent.stop().await;
}
