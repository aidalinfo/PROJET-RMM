//! Auto-mise à jour de l'agent (mécanisme 7, S6) de bout en bout contre le faux serveur : l'ordre
//! arrive sur le canal de contrôle, le binaire est téléchargé par le dépôt épinglé, vérifié, puis
//! essayé comme vrai processus enfant (un script qui joue le nouvel agent), avant bascule ou
//! retour arrière sur un vrai système de fichiers temporaire.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]
#![cfg(target_os = "linux")]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::{AgentFiles, FakeServer, RunningAgent, STEP};
use ed25519_dalek::{Signer, SigningKey};
use rmm_agent::download::Downloader;
use rmm_agent::tls::PinnedConnector;
use rmm_agent::update::journal::Journal;
use rmm_agent::update::probation::UnixLauncher;
use rmm_agent::update::switch::{CommitRecord, UnixSwitch};
use rmm_agent::update::{
    FsOps, JournalStore, MAX_BOOTS, RealFs, SignaturePolicy, UpdateKeys, Updater, UpdaterConfig,
};
use rmm_agent::{AGENT_VERSION, AgentEvent};
use rmm_protocol::handshake::AgentCapability;
use rmm_protocol::messages::{AgentMessage, ServerMessage};
use rmm_protocol::package::Artifact;
use rmm_protocol::update::{AgentUpdate, UpdateState, UpdateStatus};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const OLD_BINARY: &[u8] = b"#!/bin/sh\necho ancien agent\n";
const NEW_VERSION: &str = "99.0.0";
const ARCH: &str = std::env::consts::ARCH;

/// Nouvel agent qui réussit sa poignée de main : il écrit sa version dans le témoin, puis tourne
/// jusqu'à ce que l'ancien agent l'arrête.
fn connecting_binary() -> Vec<u8> {
    format!("#!/bin/sh\nprintf {NEW_VERSION} > \"$RMM_AGENT_PROBATION_MARKER\"\nexec sleep 300\n")
        .into_bytes()
}

/// Nouvel agent qui plante au démarrage.
const CRASHING_BINARY: &[u8] = b"#!/bin/sh\necho plantage >&2\nexit 3\n";

struct Install {
    files: AgentFiles,
    boot: PathBuf,
    /// Clés jetables : clé courante et clé de secours de cet agent.
    current: SigningKey,
    spare: SigningKey,
}

fn throwaway() -> SigningKey {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).expect("aléa");
    SigningKey::from_bytes(&seed)
}

/// Signature d'une mise à jour, écrite ici sans le code de l'agent (format de l'ADR 0044).
fn sign(key: &SigningKey, version: &str, arch: &str, binary: &[u8]) -> String {
    let message = format!(
        "palmi-agent-update-v1\nversion={version}\nos=linux\narch={arch}\nsize={}\nsha256={}\n",
        binary.len(),
        hex::encode(Sha256::digest(binary))
    );
    format!(
        "v1:{}",
        hex::encode(key.sign(message.as_bytes()).to_bytes())
    )
}

impl Install {
    fn new(server: &FakeServer) -> Self {
        let files = AgentFiles::new(&server.url(), server.tls().fingerprint(), Some("jeton"), "");
        let bin = files.dir.path().join("bin");
        std::fs::create_dir(&bin).expect("bin");
        let boot = bin.join("rmm-agent");
        std::fs::write(&boot, OLD_BINARY).expect("binaire");
        Self {
            files,
            boot,
            current: throwaway(),
            spare: throwaway(),
        }
    }

    fn updater(&self, server: &FakeServer, version: &str) -> Updater {
        self.updater_with(server, version, SignaturePolicy::Required(self.keys()))
    }

    fn updater_with(
        &self,
        server: &FakeServer,
        version: &str,
        signature: SignaturePolicy,
    ) -> Updater {
        let connector = PinnedConnector::new(server.tls().fingerprint(), STEP).expect("connecteur");
        let downloader =
            Downloader::new(connector, server.url()).with_read_timeout(Duration::from_secs(5));
        let ops: Arc<dyn FsOps> = Arc::new(RealFs);
        Updater::new(UpdaterConfig {
            state_dir: self.files.state_dir(),
            downloader,
            switch: Arc::new(UnixSwitch::new(self.boot.clone(), Arc::clone(&ops))),
            launcher: Arc::new(UnixLauncher),
            child_args: Vec::new(),
            current_version: version.into(),
            ops,
            signature,
        })
    }

    fn keys(&self) -> UpdateKeys {
        let text = format!(
            "courante {}\nsecours {}\n",
            hex::encode(self.current.verifying_key().to_bytes()),
            hex::encode(self.spare.verifying_key().to_bytes())
        );
        UpdateKeys::parse(&text).expect("clés")
    }

    /// Ordre signé par la clé courante pour le binaire `announced`.
    fn order(&self, served: &[u8], announced: &[u8]) -> ServerMessage {
        let signature = sign(&self.current, NEW_VERSION, ARCH, announced);
        order(served, announced, Some(signature))
    }

    fn journal(&self) -> JournalStore {
        JournalStore::new(&self.files.state_dir(), Arc::new(RealFs))
    }

    fn sibling(&self, suffix: &str) -> PathBuf {
        self.boot.with_file_name(format!("rmm-agent{suffix}"))
    }

    fn bin_files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.boot.parent().expect("parent"))
            .expect("liste")
            .map(|entry| {
                entry
                    .expect("entrée")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }
}

fn order(served: &[u8], announced: &[u8], signature: Option<String>) -> ServerMessage {
    ServerMessage::UpdateAgent(AgentUpdate {
        version: NEW_VERSION.into(),
        artifact: Artifact {
            url: "/packages/agent/linux-x86_64/jeton".into(),
            size: served.len() as u64,
            sha256: Sha256::digest(announced).into(),
        },
        signature,
        rollback_after_secs: 60,
    })
}

/// Sert un fichier (une requête HTTP) sur la prochaine connexion TLS.
async fn serve(server: &FakeServer, body: &[u8]) {
    let mut tls = server.accept_tls().await.expect("TLS du téléchargement");
    let mut request = Vec::new();
    let mut buffer = [0u8; 1024];
    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
        let read = tokio::time::timeout(STEP, tls.read(&mut buffer))
            .await
            .expect("requête attendue")
            .expect("lecture de la requête");
        assert!(read > 0, "connexion fermée avant la fin de la requête");
        request.extend_from_slice(&buffer[..read]);
    }
    let request = String::from_utf8(request).expect("ASCII");
    assert!(
        request.starts_with("GET /packages/agent/linux-x86_64/jeton HTTP/1.1\r\n"),
        "{request}"
    );
    let head = format!(
        "HTTP/1.1 200 OK\r\ncontent-length: {}\r\ncontent-type: application/octet-stream\r\n\r\n",
        body.len()
    );
    tls.write_all(head.as_bytes()).await.expect("en-tête");
    tls.write_all(body).await.expect("corps");
    tls.flush().await.expect("vidage");
    tls.shutdown().await.expect("fermeture");
}

fn status(message: AgentMessage) -> UpdateStatus {
    match message {
        AgentMessage::UpdateStatus(status) => status,
        other => panic!("état de mise à jour attendu : {other:?}"),
    }
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).expect("lecture")
}

#[tokio::test]
async fn un_binaire_corrompu_est_refuse_et_l_ancien_reste_intact() {
    let server = FakeServer::start().await;
    let install = Install::new(&server);
    let agent = install
        .files
        .agent()
        .with_updater(install.updater(&server, AGENT_VERSION));
    let running = RunningAgent::start(agent);
    let (mut conn, _) = server.accept_session(30).await;

    // L'empreinte annoncée est celle du bon binaire ; le dépôt sert un binaire altéré.
    let good = connecting_binary();
    let mut corrupted = good.clone();
    corrupted[12] ^= 0x01;
    conn.send(&install.order(&corrupted, &good)).await;
    serve(&server, &corrupted).await;

    assert_eq!(status(conn.recv().await).state, UpdateState::Downloading);
    let refused = status(conn.recv().await);
    assert_eq!(refused.version, NEW_VERSION);
    assert!(
        matches!(&refused.state, UpdateState::Rejected { reason } if reason.contains("SHA-256")),
        "{refused:?}"
    );
    assert_eq!(read(&install.boot), OLD_BINARY);
    assert_eq!(install.bin_files(), ["rmm-agent"], "candidat supprimé");
    assert_eq!(install.journal().load().expect("journal"), None);

    // Même version que l'agent : refusée sans téléchargement.
    conn.send(&ServerMessage::UpdateAgent(AgentUpdate {
        version: AGENT_VERSION.into(),
        artifact: Artifact {
            url: "/packages/agent/linux-x86_64/jeton".into(),
            size: 10,
            sha256: [0u8; 32],
        },
        signature: None,
        rollback_after_secs: 60,
    }))
    .await;
    let same = status(conn.recv().await);
    assert!(
        matches!(&same.state, UpdateState::Rejected { reason } if reason.contains("déjà installée")),
        "{same:?}"
    );
    running.stop().await;
}

#[tokio::test]
async fn un_nouvel_agent_qui_se_connecte_en_essai_est_bascule() {
    let server = FakeServer::start().await;
    let install = Install::new(&server);
    let agent = install
        .files
        .agent()
        .with_updater(install.updater(&server, AGENT_VERSION));
    let restart = agent.restart_flag();
    let mut running = RunningAgent::start(agent);
    let (mut conn, auth) = server.accept_session(30).await;
    assert!(
        auth.info
            .capabilities
            .contains(&AgentCapability::SelfUpdate),
        "{:?}",
        auth.info.capabilities
    );
    assert_eq!(auth.info.agent_version, AGENT_VERSION);

    let binary = connecting_binary();
    conn.send(&install.order(&binary, &binary)).await;
    serve(&server, &binary).await;
    assert_eq!(status(conn.recv().await).state, UpdateState::Downloading);
    assert_eq!(status(conn.recv().await).state, UpdateState::Verified);

    running
        .wait_for(|event| matches!(event, AgentEvent::RestartRequested))
        .await;
    running
        .wait_for(|event| matches!(event, AgentEvent::Stopped))
        .await;
    assert!(
        restart.is_requested(),
        "l'hôte doit redémarrer sur le nouveau binaire"
    );
    assert_eq!(read(&install.boot), binary, "bascule faite");
    assert_eq!(read(&install.sibling(".previous")), OLD_BINARY);
    assert!(matches!(
        install.journal().load().expect("journal"),
        Some(Journal::Committed { ref version, boots: 0, .. }) if version == NEW_VERSION
    ));
    running.stop().await;
}

/// Refus avant tout téléchargement, l'agent reste connecté, puis la clé de secours est acceptée.
#[tokio::test]
async fn une_mise_a_jour_sans_signature_valable_est_refusee_et_la_cle_de_secours_acceptee() {
    let server = FakeServer::start().await;
    let install = Install::new(&server);
    let agent = install
        .files
        .agent()
        .with_updater(install.updater(&server, AGENT_VERSION));
    let mut running = RunningAgent::start(agent);
    let (mut conn, _) = server.accept_session(30).await;

    let binary = connecting_binary();
    let other_arch = if ARCH == "x86_64" {
        "aarch64"
    } else {
        "x86_64"
    };
    for (signature, expected) in [
        (None, "absente"),
        (Some("v1:00".to_owned()), "illisible"),
        (
            Some(sign(&throwaway(), NEW_VERSION, ARCH, &binary)),
            "non valable",
        ),
        (
            Some(sign(&install.current, "98.0.0", ARCH, &binary)),
            "non valable",
        ),
        (
            Some(sign(&install.current, NEW_VERSION, other_arch, &binary)),
            "non valable",
        ),
    ] {
        conn.send(&order(&binary, &binary, signature)).await;
        // Premier état reçu : le refus, sans « Downloading ».
        let refused = status(conn.recv().await);
        assert!(
            matches!(&refused.state, UpdateState::Rejected { reason } if reason.contains(expected)),
            "{refused:?}"
        );
        assert_eq!(read(&install.boot), OLD_BINARY);
        assert_eq!(install.bin_files(), ["rmm-agent"]);
        assert_eq!(install.journal().load().expect("journal"), None);
    }

    let signature = sign(&install.spare, NEW_VERSION, ARCH, &binary);
    conn.send(&order(&binary, &binary, Some(signature))).await;
    serve(&server, &binary).await;
    assert_eq!(status(conn.recv().await).state, UpdateState::Downloading);
    assert_eq!(status(conn.recv().await).state, UpdateState::Verified);
    running
        .wait_for(|event| matches!(event, AgentEvent::RestartRequested))
        .await;
    assert_eq!(read(&install.boot), binary, "bascule faite");
    running.stop().await;
}

/// Agent construit sans clé publique : il ne propose pas l'auto-mise à jour et refuse un ordre.
#[tokio::test]
async fn un_agent_sans_cle_n_annonce_pas_l_auto_mise_a_jour() {
    let server = FakeServer::start().await;
    let install = Install::new(&server);
    let updater = install.updater_with(
        &server,
        AGENT_VERSION,
        SignaturePolicy::Required(UpdateKeys::default()),
    );
    let running = RunningAgent::start(install.files.agent().with_updater(updater));
    let (mut conn, auth) = server.accept_session(30).await;
    assert!(
        !auth
            .info
            .capabilities
            .contains(&AgentCapability::SelfUpdate)
    );
    let binary = connecting_binary();
    conn.send(&install.order(&binary, &binary)).await;
    let refused = status(conn.recv().await);
    assert!(
        matches!(&refused.state, UpdateState::Rejected { reason } if reason.contains("sans clé publique")),
        "{refused:?}"
    );
    running.stop().await;
}

#[tokio::test]
async fn un_nouvel_agent_qui_plante_en_essai_declenche_le_retour_arriere() {
    let server = FakeServer::start().await;
    let install = Install::new(&server);
    let agent = install
        .files
        .agent()
        .with_updater(install.updater(&server, AGENT_VERSION));
    let restart = agent.restart_flag();
    let running = RunningAgent::start(agent);
    let (mut conn, _) = server.accept_session(30).await;

    conn.send(&install.order(CRASHING_BINARY, CRASHING_BINARY))
        .await;
    serve(&server, CRASHING_BINARY).await;
    assert_eq!(status(conn.recv().await).state, UpdateState::Downloading);
    assert_eq!(status(conn.recv().await).state, UpdateState::Verified);

    // L'ancien agent se reconnecte et rapporte le retour arrière.
    let (mut conn, auth) = server.accept_session(30).await;
    assert_eq!(auth.info.agent_version, AGENT_VERSION);
    let back = status(conn.recv().await);
    assert_eq!(back.version, NEW_VERSION);
    assert!(
        matches!(
            &back.state,
            UpdateState::RolledBack { failed_version, reason: Some(reason) }
                if failed_version == NEW_VERSION && reason.contains("arrêté")
        ),
        "{back:?}"
    );
    assert!(!restart.is_requested());
    assert_eq!(read(&install.boot), OLD_BINARY);
    assert_eq!(install.bin_files(), ["rmm-agent"]);
    assert_eq!(install.journal().load().expect("journal"), None);
    running.stop().await;
}

/// Côté nouvel agent, démarré après la bascule : sa première poignée de main confirme la mise à
/// jour (ancien binaire supprimé, journal effacé).
#[tokio::test]
async fn le_nouvel_agent_confirme_a_sa_premiere_connexion() {
    let server = FakeServer::start().await;
    let install = Install::new(&server);
    std::fs::write(install.sibling(".previous"), OLD_BINARY).expect("ancien");
    std::fs::write(&install.boot, connecting_binary()).expect("nouveau");
    let record = CommitRecord {
        current: install.boot.clone(),
        previous: install.sibling(".previous"),
        previous_sha256: None,
    };
    std::fs::create_dir_all(install.files.state_dir()).expect("état");
    install
        .journal()
        .save(&Journal::Committed {
            version: NEW_VERSION.into(),
            from_version: AGENT_VERSION.into(),
            record,
            rollback_after_secs: 60,
            boots: 0,
        })
        .expect("journal");

    let agent = install
        .files
        .agent()
        .with_updater(install.updater(&server, NEW_VERSION));
    let mut running = RunningAgent::start(agent);
    let (_conn, _) = server.accept_session(30).await;
    running.wait_for(common::is_connected).await;
    let mut confirmed = false;
    for _ in 0..50 {
        if install.journal().load().expect("journal").is_none() {
            confirmed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        confirmed,
        "le journal doit être effacé après la confirmation"
    );
    assert_eq!(install.bin_files(), ["rmm-agent"]);
    running.stop().await;
}

/// Nouvel agent qui redémarre en boucle sans jamais se connecter : au démarrage de trop, il remet
/// l'ancien binaire et demande un redémarrage ; l'ancien rapporte alors le retour arrière.
#[tokio::test]
async fn un_nouvel_agent_qui_boucle_remet_l_ancien_qui_le_rapporte() {
    let server = FakeServer::start().await;
    let install = Install::new(&server);
    std::fs::write(install.sibling(".previous"), OLD_BINARY).expect("ancien");
    std::fs::write(&install.boot, connecting_binary()).expect("nouveau");
    std::fs::create_dir_all(install.files.state_dir()).expect("état");
    install
        .journal()
        .save(&Journal::Committed {
            version: NEW_VERSION.into(),
            from_version: AGENT_VERSION.into(),
            record: CommitRecord {
                current: install.boot.clone(),
                previous: install.sibling(".previous"),
                previous_sha256: None,
            },
            rollback_after_secs: 60,
            boots: MAX_BOOTS,
        })
        .expect("journal");

    let agent = install
        .files
        .agent()
        .with_updater(install.updater(&server, NEW_VERSION));
    let restart = agent.restart_flag();
    let mut running = RunningAgent::start(agent);
    running
        .wait_for(|event| matches!(event, AgentEvent::RestartRequested))
        .await;
    running.stop().await;
    assert!(restart.is_requested());
    assert_eq!(read(&install.boot), OLD_BINARY, "ancien binaire remis");

    // L'ancien agent redémarre.
    let agent = install
        .files
        .agent()
        .with_updater(install.updater(&server, AGENT_VERSION));
    let running = RunningAgent::start(agent);
    let (mut conn, _) = server.accept_session(30).await;
    let back = status(conn.recv().await);
    assert!(
        matches!(&back.state, UpdateState::RolledBack { failed_version, .. } if failed_version == NEW_VERSION),
        "{back:?}"
    );
    assert_eq!(install.bin_files(), ["rmm-agent"]);
    assert_eq!(install.journal().load().expect("journal"), None);
    running.stop().await;
}

/// Un candidat en période d'essai refuse toute nouvelle mise à jour.
#[tokio::test]
async fn un_agent_en_periode_d_essai_refuse_les_mises_a_jour() {
    let server = FakeServer::start().await;
    let install = Install::new(&server);
    let marker = install.files.dir.path().join("temoin");
    let agent = install
        .files
        .agent()
        .with_probation_marker(Some(marker.clone()))
        .with_updater(install.updater(&server, AGENT_VERSION));
    let running = RunningAgent::start(agent);
    let (mut conn, _) = server.accept_session(30).await;
    conn.send(&install.order(CRASHING_BINARY, CRASHING_BINARY))
        .await;
    let refused = conn.recv().await;
    assert!(
        matches!(&refused, AgentMessage::Error { error, .. } if error.message.contains("essai")),
        "{refused:?}"
    );
    assert_eq!(
        std::fs::read_to_string(&marker).expect("témoin écrit après la poignée de main"),
        AGENT_VERSION
    );
    running.stop().await;
}
