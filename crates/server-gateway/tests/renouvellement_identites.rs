//! Perte, renouvellement et restauration du matériel cryptographique du serveur, avec la vraie
//! passerelle, le vrai agent et la base (issue #70, AG-CRYPTO-01).
//!
//! Tests de **caractérisation** du comportement actuel, pas d'une politique. Tout le matériel est
//! généré pour le test et détruit avec lui.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]
#![cfg(target_os = "linux")]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::*;
use rmm_agent::linux::LinuxPlatform;
use rmm_agent::{Agent, AgentConfig, ConnectError, FileKeyStore};
use rmm_protocol::handshake::RejectReason;
use rmm_server_core::repo::enrollment::AgentLookup;

/// Fichiers d'un agent installé sur un poste.
struct Workstation {
    dir: tempfile::TempDir,
}

impl Workstation {
    fn install(url: &str, pin: [u8; 32], token: Option<&str>) -> Self {
        let post = Self {
            dir: tempfile::tempdir().expect("répertoire"),
        };
        post.configure(url, pin, token);
        post
    }

    /// Écrit `agent.toml`, comme l'installeur ; l'état (clés) n'est pas touché.
    fn configure(&self, url: &str, pin: [u8; 32], token: Option<&str>) {
        let mut text = format!(
            "server_url = \"{url}\"\nserver_certificate_sha256 = \"{}\"\nstate_dir = \"{}\"\n",
            hex::encode(pin),
            self.state_dir().display()
        );
        if let Some(token) = token {
            text.push_str(&format!("enrollment_token = \"{token}\"\n"));
        }
        std::fs::write(self.config_path(), text).expect("configuration de l'agent");
    }

    fn config_path(&self) -> PathBuf {
        self.dir.path().join("agent.toml")
    }

    fn state_dir(&self) -> PathBuf {
        self.dir.path().join("etat")
    }

    fn key_store(&self) -> FileKeyStore {
        FileKeyStore::new(self.state_dir())
    }

    /// Agent relancé : configuration et clés relues sur disque.
    fn agent(&self) -> Agent {
        Agent::new(
            self.config_path(),
            AgentConfig::load(&self.config_path()).expect("configuration"),
            Arc::new(self.key_store()),
            Arc::new(LinuxPlatform::new().expect("plateforme Linux")),
        )
        .expect("agent")
    }

    async fn accepted(&self) -> rmm_agent::Connection {
        self.agent().connect_once().await.expect("agent accepté")
    }

    async fn error(&self) -> ConnectError {
        self.agent()
            .connect_once()
            .await
            .err()
            .expect("refus attendu")
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("répertoire de copie");
    for entry in std::fs::read_dir(from).expect("lecture du répertoire") {
        let entry = entry.expect("entrée");
        std::fs::copy(entry.path(), to.join(entry.file_name())).expect("copie");
    }
}

/// Restauration après un premier démarrage à vide : le serveur s'est créé un autre matériel, l'agent
/// le refuse. Le matériel sauvegardé remis en place, l'agent retrouve sa machine sans jeton.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_materiel_sauvegarde_ramene_le_parc_apres_un_demarrage_a_vide() {
    let db = database(5).await;
    let scope = system(&random_org());
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let original = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(original.path(), None).await;
    let addr = gateway.addr;
    let post = Workstation::install(&gateway.url(), gateway.fingerprint, Some(&secret));
    let agent_id = post.accepted().await.agent_id();
    let machine = machine_of(&db, agent_id).await.id;
    gateway.stop().await;
    let backup = tempfile::tempdir().expect("sauvegarde");
    copy_dir(original.path(), backup.path());

    let empty = tempfile::tempdir().expect("répertoire vide");
    let restarted = TestGateway::start(empty.path(), Some(addr)).await;
    let error = post.error().await;
    assert!(matches!(error, ConnectError::Tls(_)), "{error:?}");
    restarted.stop().await;

    let restored = TestGateway::start(backup.path(), Some(addr)).await;
    assert_eq!(post.accepted().await.agent_id(), agent_id);
    assert_eq!(machine_of(&db, agent_id).await.id, machine);
    restored.stop().await;
}

/// Tout le matériel du serveur est renouvelé, la base gardée. Le poste remis en confiance (nouvelle
/// épingle, ancienne clé du serveur effacée) retrouve la même machine sans jeton et refuse l'ancien
/// matériel ; le poste resté à l'écart ne connaît encore que l'ancien.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_poste_remis_en_confiance_garde_sa_machine_et_refuse_l_ancien_materiel() {
    let db = database(5).await;
    let scope = system(&random_org());
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 2, time::Duration::hours(1)).await;
    let old_dir = tempfile::tempdir().expect("répertoire");
    let old = TestGateway::start(old_dir.path(), None).await;
    let addr = old.addr;
    let migrated = Workstation::install(&old.url(), old.fingerprint, Some(&secret));
    let absent = Workstation::install(&old.url(), old.fingerprint, Some(&secret));
    let migrated_id = migrated.accepted().await.agent_id();
    let absent_id = absent.accepted().await.agent_id();
    let machine = machine_of(&db, migrated_id).await.id;
    old.stop().await;

    let new_dir = tempfile::tempdir().expect("répertoire");
    let new = TestGateway::start(new_dir.path(), Some(addr)).await;
    migrated.configure(&new.url(), new.fingerprint, None);
    let error = migrated.error().await;
    assert!(
        matches!(error, ConnectError::ServerKeyMismatch),
        "{error:?}"
    );
    std::fs::remove_file(migrated.key_store().server_key_path()).expect("effacement de server.pub");
    assert_eq!(migrated.accepted().await.agent_id(), migrated_id);
    assert_eq!(machine_of(&db, migrated_id).await.id, machine);
    let error = absent.error().await;
    assert!(matches!(error, ConnectError::Tls(_)), "{error:?}");
    new.stop().await;

    // Ancien matériel remis en service.
    let old = TestGateway::start(old_dir.path(), Some(addr)).await;
    let error = migrated.error().await;
    assert!(matches!(error, ConnectError::Tls(_)), "{error:?}");
    assert_eq!(absent.accepted().await.agent_id(), absent_id);
    old.stop().await;
}

/// Renouvellement de l'identité d'un agent : état effacé et nouveau jeton. Une nouvelle machine est
/// créée ; l'ancienne identité ne tombe que lorsque l'ancienne machine est retirée du parc.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn renouveler_l_identite_d_un_agent_cree_une_machine_et_exige_le_retrait_de_l_ancienne() {
    let db = database(5).await;
    let scope = system(&random_org());
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let server_dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(server_dir.path(), None).await;
    let post = Workstation::install(&gateway.url(), gateway.fingerprint, Some(&secret));
    let old_id = post.accepted().await.agent_id();
    let old_machine = machine_of(&db, old_id).await.id;

    // Ancien état mis de côté, pour vérifier ensuite ce que vaut l'ancienne identité.
    let aside = post.dir.path().join("etat-ancien");
    std::fs::rename(post.state_dir(), &aside).expect("mise de côté de l'état");
    let error = post.error().await;
    assert!(
        matches!(
            error,
            ConnectError::Rejected(RejectReason::EnrollmentRefused)
        ),
        "sans jeton, une identité neuve est refusée : {error:?}"
    );
    let fresh = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    post.configure(&gateway.url(), gateway.fingerprint, Some(&fresh));
    let new_id = post.accepted().await.agent_id();
    assert_ne!(new_id, old_id);
    assert_ne!(machine_of(&db, new_id).await.id, old_machine);

    // Réenrôler ne révoque pas : l'ancienne identité vaut jusqu'au retrait de sa machine.
    std::fs::remove_dir_all(post.state_dir()).expect("effacement du nouvel état");
    std::fs::rename(&aside, post.state_dir()).expect("retour de l'ancien état");
    post.configure(&gateway.url(), gateway.fingerprint, None);
    assert_eq!(post.accepted().await.agent_id(), old_id);
    db.delete_machine(&scope, old_machine)
        .await
        .expect("retrait");
    let error = post.error().await;
    assert!(
        matches!(
            error,
            ConnectError::Rejected(RejectReason::EnrollmentRefused)
        ),
        "{error:?}"
    );
    assert!(matches!(
        db.lookup_agent(old_id).await.expect("lecture"),
        AgentLookup::Unknown
    ));
    gateway.stop().await;
}
