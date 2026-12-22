//! Ce que la passerelle garde quand personne n'écoute ou quand la session s'arrête, contre une
//! vraie base (job `rust-db`) :
//!
//! - un résultat de déploiement est enregistré par la passerelle elle-même, **avant** sa diffusion :
//!   aucun abonné (ou un abonné en retard) ne le perd ;
//! - à la fin de la session d'un agent, ses exécutions de commandes en vol sont closes en échec ;
//! - une session coupée (machine désactivée ou retirée) se ferme et la machine passe hors ligne.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use common::*;
use futures_util::SinkExt;
use rmm_agent::tls::WsStream;
use rmm_protocol::codec;
use rmm_protocol::command::{ExecContext, Shell};
use rmm_protocol::handshake::{AgentCapability, AgentInfo, OsFamily};
use rmm_protocol::ids::{DeploymentId, JobId, RequestId};
use rmm_protocol::inventory::Inventory;
use rmm_protocol::messages::{
    AgentError, AgentErrorCode, AgentMessage, Correlation, ServerMessage,
};
use rmm_protocol::package::{
    InstallStatus, InstallUpdatesResult, PackageResult, UpdateInstallResult, WindowsUpdate,
};
use rmm_server_core::repo::commands::{NewCommandJob, ResultStatus, SESSION_LOST_REASON};
use rmm_server_core::repo::deployments::{
    DeploymentPayload, DeploymentTargets, NewDeployment, TargetClaim, TargetStatus,
};
use rmm_server_core::repo::machines::MachineStatus;
use rmm_server_core::repo::packages::{NewPackage, NewPackageVersion, PackageKind};
use rmm_server_core::store::StoredFile;
use rmm_server_core::{AgentHub, Database, MachineId, OrgScope};
use time::OffsetDateTime;
use tokio_tungstenite::tungstenite::Message;

/// Déploiement d'un `.deb` (l'agent simulé est un Linux) dont la cible `machine` est réservée
/// (`running`), comme juste après l'envoi de l'ordre par le planificateur.
async fn running_deployment(db: &Database, scope: &OrgScope, machine: MachineId) -> DeploymentId {
    let package = db
        .create_package(
            scope,
            NewPackage {
                name: "Paquet passerelle".into(),
                description: String::new(),
            },
        )
        .await
        .expect("paquet");
    let version = db
        .create_package_version(
            scope,
            package.id,
            NewPackageVersion {
                version: "1.0".into(),
                kind: PackageKind::Deb,
                install_args: Vec::new(),
                success_exit_codes: Vec::new(),
                timeout_secs: None,
                winget_id: None,
                winget_version: None,
                winget_source: None,
            },
        )
        .await
        .expect("version");
    let mut sha256 = [0u8; 32];
    sha256[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    db.attach_package_file(
        scope,
        version.id,
        "paquet.deb",
        StoredFile { sha256, size: 10 },
        1 << 30,
    )
    .await
    .expect("fichier");
    claimed_deployment(db, scope, machine, DeploymentPayload::Package(version.id)).await
}

/// Déploiement de `payload` en cours sur la machine.
async fn claimed_deployment(
    db: &Database,
    scope: &OrgScope,
    machine: MachineId,
    payload: DeploymentPayload,
) -> DeploymentId {
    let now = OffsetDateTime::now_utc();
    let deployment = db
        .create_deployment(
            scope,
            NewDeployment {
                name: "Passerelle".into(),
                payload,
                targets: DeploymentTargets::Machines(vec![machine]),
                start_at: None,
                expires_at: None,
                maintenance_window: None,
                max_concurrency: None,
                max_attempts: None,
                timeout_secs: None,
            },
            now,
        )
        .await
        .expect("déploiement");
    let claimed = db
        .claim_targets(
            scope,
            deployment.id,
            &[TargetClaim {
                machine_id: machine,
                download_token_hash: None,
            }],
            10,
            now,
            now + time::Duration::hours(1),
        )
        .await
        .expect("réservation");
    assert_eq!(
        claimed.iter().map(|c| c.machine_id).collect::<Vec<_>>(),
        vec![machine]
    );
    deployment.id
}

/// Ordre d'exécution envoyé à la machine (encore `pending`, aucune fin ne viendra).
async fn command_in_flight(db: &Database, scope: &OrgScope, machine: MachineId) -> JobId {
    let created = db
        .create_command_job(
            scope,
            NewCommandJob {
                shell: Shell::Sh,
                context: ExecContext::System,
                script: "sleep 600".into(),
                parameters: Vec::new(),
                script_id: None,
                timeout_secs: 3600,
                max_output_bytes: 1024,
                machines: vec![machine],
            },
        )
        .await
        .expect("ordre");
    assert_eq!(created.dispatch, vec![machine], "machine en ligne");
    created.job.id
}

async fn wait_online(db: &Database, agent: &SimAgent) -> MachineId {
    let agent_id = agent.agent_id();
    eventually("machine en ligne en base", move || async move {
        machine_of(db, agent_id).await.status == MachineStatus::Online
    })
    .await;
    machine_of(db, agent_id).await.id
}

async fn wait_command_closed(db: &Database, scope: &OrgScope, job: JobId, machine: MachineId) {
    eventually(
        "exécution en vol close à la fin de la session",
        move || async move {
            let result = db
                .get_command_result(scope, job, machine)
                .await
                .expect("résultat");
            result.status == ResultStatus::Failed
                && result.failure_reason.as_deref() == Some(SESSION_LOST_REASON)
        },
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_resultat_est_enregistre_sans_abonne_et_la_fin_de_session_clot_les_executions() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let org = random_org();
    let scope = system(&org);
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let agent = SimAgent::new("PC-RESULTAT");
    // Agent qui n'attend pas d'accusé de réception : il n'en recevra aucun.
    let (mut ws, _) = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await
        .expect("connexion");
    let machine = wait_online(&db, &agent).await;
    let deployment = running_deployment(&db, &scope, machine).await;
    let job = command_in_flight(&db, &scope, machine).await;

    // Personne n'est abonné aux messages des agents : seule la passerelle peut l'enregistrer.
    let result = AgentMessage::PackageResult(PackageResult {
        deployment_id: deployment,
        status: InstallStatus::Succeeded {
            reboot_required: false,
        },
        exit_code: Some(0),
        started_at: OffsetDateTime::now_utc(),
        duration_ms: 1_200,
        log_tail: "dpkg : paquet installé".into(),
        attempt: None,
    });
    ws.send(Message::text(codec::encode(&result).expect("encodage")))
        .await
        .expect("envoi du résultat");
    let (db_ref, scope_ref) = (&db, &scope);
    eventually(
        "résultat de déploiement enregistré par la passerelle",
        move || async move {
            db_ref
                .get_deployment_target(scope_ref, deployment, machine)
                .await
                .expect("cible")
                .status
                == TargetStatus::Succeeded
        },
    )
    .await;
    let target = db
        .get_deployment_target(&scope, deployment, machine)
        .await
        .expect("cible");
    assert_eq!(target.log_tail, "dpkg : paquet installé");
    // Premier ordre reçu : l'inventaire redemandé, donc pas d'accusé avant lui ; il le suivrait.
    assert!(matches!(
        next_order(&mut ws).await,
        ServerMessage::InventoryRequest { .. }
    ));
    let silence =
        tokio::time::timeout(std::time::Duration::from_millis(500), next_order(&mut ws)).await;
    assert!(
        silence.is_err(),
        "accusé envoyé à un agent ancien : {silence:?}"
    );

    // L'agent ferme sa connexion sans rapporter la fin de son exécution.
    ws.close(None).await.expect("fermeture");
    wait_command_closed(&db, &scope, job, machine).await;
    gateway.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn couper_la_session_d_une_machine_ferme_la_connexion_et_la_passe_hors_ligne() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let org = random_org();
    let scope = system(&org);
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let agent = SimAgent::new("PC-COUPE");
    let (ws, _) = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await
        .expect("connexion");
    let machine = wait_online(&db, &agent).await;
    let job = command_in_flight(&db, &scope, machine).await;
    let alive = tokio::spawn(keep_alive(ws));

    let (hub, agent_id, db_ref) = (&gateway.hub, agent.agent_id(), &db);
    assert!(hub.disconnect(&agent_id), "session coupée");
    let end = tokio::time::timeout(STEP, alive)
        .await
        .expect("la session coupée doit être fermée")
        .expect("tâche");
    assert_eq!(end, "fermée par le serveur");
    eventually("agent retiré du registre", move || async move {
        !hub.is_online(&agent_id)
    })
    .await;
    eventually("machine hors ligne en base", move || async move {
        machine_of(db_ref, agent_id).await.status == MachineStatus::Offline
    })
    .await;
    wait_command_closed(&db, &scope, job, machine).await;
    assert!(!hub.disconnect(&agent_id), "plus de session à couper");
    gateway.stop().await;
}

fn inventory_with(software: &[&str]) -> Box<Inventory> {
    let software: Vec<_> = software
        .iter()
        .map(|name| serde_json::json!({ "name": name }))
        .collect();
    Box::new(
        serde_json::from_value(serde_json::json!({
            "collected_at": "2026-12-22T10:00:00Z",
            "hostname": "SRV-CORE",
            "os": {
                "family": "linux",
                "name": "Debian GNU/Linux",
                "version": "12",
                "build": "6.1",
                "arch": "x86_64"
            },
            "software": software,
        }))
        .expect("inventaire"),
    )
}

/// #338 : l'agent n'envoie son inventaire qu'à la connexion ; un paquet installé ensuite restait
/// invisible jusqu'à la suivante. La passerelle le redemande, et l'enregistre même si le précédent
/// date de moins de cinq minutes.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_paquet_installe_apparait_dans_les_logiciels_sans_reconnexion() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let scope = system(&random_org());
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let agent = SimAgent::new("SRV-CORE");
    let (mut ws, _) = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await
        .expect("connexion");
    let machine = wait_online(&db, &agent).await;
    let deployment = running_deployment(&db, &scope, machine).await;
    // Inventaire de la connexion, puis fin de l'installation.
    let first = AgentMessage::Inventory {
        request_id: None,
        inventory: inventory_with(&[]),
    };
    let installed = AgentMessage::PackageResult(PackageResult {
        deployment_id: deployment,
        status: InstallStatus::Succeeded {
            reboot_required: false,
        },
        exit_code: Some(0),
        started_at: OffsetDateTime::now_utc(),
        duration_ms: 1_200,
        log_tail: String::new(),
        attempt: None,
    });
    for message in [first, installed] {
        ws.send(Message::text(codec::encode(&message).expect("encodage")))
            .await
            .expect("envoi");
    }
    let ServerMessage::InventoryRequest { request_id } = next_order(&mut ws).await else {
        panic!("inventaire non redemandé");
    };
    let reply = AgentMessage::Inventory {
        request_id: Some(request_id),
        inventory: inventory_with(&["7-Zip 26.06 (x64)"]),
    };
    ws.send(Message::text(codec::encode(&reply).expect("encodage")))
        .await
        .expect("envoi");
    let (db_ref, scope_ref) = (&db, &scope);
    eventually("logiciel installé visible", move || async move {
        db_ref
            .list_machine_software(scope_ref, machine, rmm_server_core::PageRequest::first(10))
            .await
            .expect("logiciels")
            .items
            .iter()
            .any(|s| s.name == "7-Zip 26.06 (x64)")
    })
    .await;
    gateway.stop().await;
}

/// #339 : l'agent garde son résultat tant qu'il n'est pas enregistré. L'accusé ne part qu'après, y
/// compris pour un doublon ou un déploiement que le serveur ne connaît pas (plus).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_resultat_enregistre_est_accuse_meme_en_double_ou_sans_objet() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let scope = system(&random_org());
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let agent = SimAgent::new("PC-ACCUSE");
    let mut info = agent_info("PC-ACCUSE");
    info.capabilities.push(AgentCapability::DeploymentCancel);
    let (mut ws, _) = agent
        .connect_with(&gateway.url(), gateway.fingerprint, Some(&secret), info)
        .await
        .expect("connexion");
    let machine = wait_online(&db, &agent).await;
    let deployment = running_deployment(&db, &scope, machine).await;
    for deployment_id in [deployment, deployment, DeploymentId::new_random()] {
        let result = AgentMessage::PackageResult(PackageResult {
            deployment_id,
            status: InstallStatus::Failed {
                reason: "essai".into(),
            },
            exit_code: Some(1),
            started_at: OffsetDateTime::now_utc(),
            duration_ms: 5,
            log_tail: String::new(),
            attempt: Some(1),
        });
        ws.send(Message::text(codec::encode(&result).expect("encodage")))
            .await
            .expect("envoi");
        let ServerMessage::PackageResultRecorded {
            deployment_id: recorded,
            attempt,
        } = next_order(&mut ws).await
        else {
            panic!("accusé de réception attendu");
        };
        assert_eq!((recorded, attempt), (deployment_id, Some(1)));
        if deployment_id == deployment {
            let target = db
                .get_deployment_target(&scope, deployment, machine)
                .await
                .expect("cible");
            assert_eq!(
                target.status,
                TargetStatus::Failed,
                "enregistré avant l'accusé"
            );
        }
    }
    gateway.stop().await;
}

fn pending(update_id: &str) -> WindowsUpdate {
    WindowsUpdate {
        update_id: update_id.into(),
        revision: 1,
        title: "Mise à jour cumulative".into(),
        kb_article_ids: Vec::new(),
        classification: None,
        severity: None,
        size_bytes: None,
        is_downloaded: false,
        reboot_required: true,
    }
}

/// Recherche de correctifs que l'API abandonne avant la réponse ; rend l'identifiant reçu par l'agent.
async fn abandoned_scan(gateway: &TestGateway, agent: &SimAgent, ws: &mut WsStream) -> RequestId {
    let request_id = RequestId::new_random();
    let abandoned = gateway
        .hub
        .request(
            &agent.agent_id(),
            ServerMessage::ListWindowsUpdates { request_id },
            std::time::Duration::from_millis(50),
        )
        .await;
    assert_eq!(abandoned, Err(rmm_server_core::DispatchError::Timeout));
    let ServerMessage::ListWindowsUpdates { request_id: seen } = next_order(ws).await else {
        panic!("recherche de correctifs attendue");
    };
    assert_eq!(seen, request_id);
    request_id
}

async fn send_message(ws: &mut WsStream, message: &AgentMessage) {
    ws.send(Message::text(codec::encode(message).expect("encodage")))
        .await
        .expect("envoi");
}

/// Attend que la passerelle ait traité tout ce qui précède : un inventaire spontané (le premier de la
/// session est toujours enregistré) porte un logiciel témoin.
async fn processed(db: &Database, scope: &OrgScope, machine: MachineId, ws: &mut WsStream) {
    send_message(
        ws,
        &AgentMessage::Inventory {
            request_id: None,
            inventory: inventory_with(&["témoin"]),
        },
    )
    .await;
    eventually("messages traités", move || async move {
        !db.list_machine_software(scope, machine, rmm_server_core::PageRequest::first(10))
            .await
            .expect("logiciels")
            .items
            .is_empty()
    })
    .await;
}

/// #337 : l'agent cherche jusqu'à 15 minutes, l'API n'attend que 5. Le relevé arrivé après elle
/// était perdu ; la machine restait « jamais relevée ». Il est daté du début de la recherche.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_releve_de_correctifs_tardif_est_enregistre() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let scope = system(&random_org());
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let agent = SimAgent::new("SRV-LENT");
    let (mut ws, _) = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await
        .expect("connexion");
    let machine = wait_online(&db, &agent).await;
    let request_id = abandoned_scan(&gateway, &agent, &mut ws).await;
    let answered_at = OffsetDateTime::now_utc();
    assert_eq!(
        db.pending_update_ids(&scope, machine).await.expect("ids"),
        None
    );
    let late = AgentMessage::WindowsUpdates {
        request_id,
        updates: vec![pending("upd-1")],
    };
    send_message(&mut ws, &late).await;
    processed(&db, &scope, machine, &mut ws).await;
    let stored = db.pending_updates(&scope, machine).await.expect("relevé");
    assert_eq!(stored.updates, vec![pending("upd-1")]);
    assert!(stored.collected_at.expect("date") <= answered_at);
    gateway.stop().await;
}

/// Un relevé plus récent que le début de la recherche tardive n'est jamais remplacé par elle.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_releve_tardif_n_ecrase_pas_un_releve_plus_recent() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let scope = system(&random_org());
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let agent = SimAgent::new("SRV-LENT");
    let (mut ws, _) = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await
        .expect("connexion");
    let machine = wait_online(&db, &agent).await;
    let request_id = abandoned_scan(&gateway, &agent, &mut ws).await;
    // Relevé suivant, demandé après et déjà enregistré : « upd-1 » n'est plus en attente.
    db.store_pending_updates(
        &scope,
        machine,
        &[pending("upd-2")],
        OffsetDateTime::now_utc(),
    )
    .await
    .expect("relevé récent");
    let recent = db.pending_updates(&scope, machine).await.expect("relevé");
    let late = AgentMessage::WindowsUpdates {
        request_id,
        updates: vec![pending("upd-1"), pending("upd-2")],
    };
    send_message(&mut ws, &late).await;
    processed(&db, &scope, machine, &mut ws).await;
    assert_eq!(
        db.pending_updates(&scope, machine).await.expect("relevé"),
        recent
    );
    gateway.stop().await;
}

/// Des correctifs installés pendant la recherche tardive ne redeviennent pas « en attente ».
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_releve_tardif_n_efface_pas_une_installation_terminee_depuis() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let scope = system(&random_org());
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let agent = SimAgent::new("SRV-LENT");
    // Poste Windows : le serveur refuse de déployer des correctifs ailleurs.
    let info = AgentInfo {
        os: OsFamily::Windows,
        ..agent_info(&agent.hostname)
    };
    let (mut ws, _) = agent
        .connect_with(&gateway.url(), gateway.fingerprint, Some(&secret), info)
        .await
        .expect("connexion");
    let machine = wait_online(&db, &agent).await;
    db.store_pending_updates(
        &scope,
        machine,
        &[pending("upd-1"), pending("upd-2")],
        OffsetDateTime::now_utc(),
    )
    .await
    .expect("relevé");
    let deployment = claimed_deployment(
        &db,
        &scope,
        machine,
        DeploymentPayload::WindowsUpdates(vec!["upd-1".into()]),
    )
    .await;
    let request_id = abandoned_scan(&gateway, &agent, &mut ws).await;
    let installed = AgentMessage::WindowsUpdatesInstalled(InstallUpdatesResult {
        deployment_id: deployment,
        results: vec![UpdateInstallResult {
            update_id: "upd-1".into(),
            status: InstallStatus::Succeeded {
                reboot_required: false,
            },
            hresult: None,
        }],
        reboot_required: false,
        started_at: OffsetDateTime::now_utc(),
        duration_ms: 1_200,
        attempt: None,
    });
    send_message(&mut ws, &installed).await;
    let late = AgentMessage::WindowsUpdates {
        request_id,
        updates: vec![pending("upd-1"), pending("upd-2")],
    };
    send_message(&mut ws, &late).await;
    processed(&db, &scope, machine, &mut ws).await;
    assert_eq!(
        db.pending_update_ids(&scope, machine).await.expect("ids"),
        Some(vec!["upd-2".to_owned()])
    );
    gateway.stop().await;
}

/// Agent Windows connecté, dont le planificateur vient de demander le relevé quotidien (#346).
struct DailyScan {
    db: Database,
    _dir: tempfile::TempDir,
    gateway: TestGateway,
    scope: OrgScope,
    agent: SimAgent,
    machine: MachineId,
    ws: WsStream,
    request_id: RequestId,
}

fn windows_info(agent: &SimAgent) -> AgentInfo {
    AgentInfo {
        os: OsFamily::Windows,
        capabilities: vec![AgentCapability::WindowsUpdate],
        ..agent_info(&agent.hostname)
    }
}

impl DailyScan {
    async fn start() -> Self {
        let db = database(5).await;
        let dir = tempfile::tempdir().expect("répertoire");
        let gateway = TestGateway::start(dir.path(), None).await;
        let scope = system(&random_org());
        let group = group(&db, &scope).await;
        let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
        let agent = SimAgent::new("SRV-QUOTIDIEN");
        let (mut ws, _) = agent
            .connect_with(
                &gateway.url(),
                gateway.fingerprint,
                Some(&secret),
                windows_info(&agent),
            )
            .await
            .expect("connexion");
        let machine = wait_online(&db, &agent).await;
        // Comme le planificateur : réservation en base, puis envoi que personne n'attend.
        let request_id = RequestId::new_random();
        let now = OffsetDateTime::now_utc();
        assert!(
            db.claim_update_scan(&scope, machine, request_id, now)
                .await
                .expect("réservation")
        );
        gateway
            .hub
            .send(
                &agent.agent_id(),
                ServerMessage::ListWindowsUpdates { request_id },
            )
            .expect("envoi");
        let ServerMessage::ListWindowsUpdates { request_id: seen } = next_order(&mut ws).await
        else {
            panic!("recherche de correctifs attendue");
        };
        assert_eq!(seen, request_id);
        Self {
            db,
            _dir: dir,
            gateway,
            scope,
            agent,
            machine,
            ws,
            request_id,
        }
    }

    /// Courte coupure : l'agent revient dans une nouvelle session, qui n'a pas vu partir la demande.
    async fn reconnect(&mut self) {
        self.ws.close(None).await.expect("fermeture");
        let info = windows_info(&self.agent);
        let (ws, _) = self
            .agent
            .connect_with(&self.gateway.url(), self.gateway.fingerprint, None, info)
            .await
            .expect("reconnexion");
        self.ws = ws;
    }

    /// L'agent répond « upd-1 et upd-2 en attente ».
    async fn answer(&mut self) {
        let answer = AgentMessage::WindowsUpdates {
            request_id: self.request_id,
            updates: vec![pending("upd-1"), pending("upd-2")],
        };
        send_message(&mut self.ws, &answer).await;
        processed(&self.db, &self.scope, self.machine, &mut self.ws).await;
    }

    async fn pending_ids(&self) -> Option<Vec<String>> {
        self.db
            .pending_update_ids(&self.scope, self.machine)
            .await
            .expect("ids")
    }

    async fn is_scanning(&self) -> bool {
        self.db
            .machines_scanning_updates(&self.scope)
            .await
            .expect("relevés en cours")
            .contains(&self.machine)
    }
}

fn both() -> Option<Vec<String>> {
    Some(vec!["upd-1".to_owned(), "upd-2".to_owned()])
}

/// #346 : la réponse au relevé quotidien, que personne n'attend, est enregistrée et clôt la demande.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_releve_quotidien_est_enregistre_et_sa_demande_close() {
    let mut scan = DailyScan::start().await;
    assert!(scan.is_scanning().await);
    scan.answer().await;
    assert_eq!(scan.pending_ids().await, both());
    assert!(!scan.is_scanning().await);
    scan.gateway.stop().await;
}

/// #346 : l'agent renvoie sa réponse à la reconnexion ; la demande gardée en base la fait reconnaître.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_releve_renvoye_apres_une_coupure_est_enregistre() {
    let mut scan = DailyScan::start().await;
    scan.reconnect().await;
    scan.answer().await;
    assert_eq!(scan.pending_ids().await, both());
    assert!(!scan.is_scanning().await);
    scan.gateway.stop().await;
}

/// Même coupure, mais des correctifs ont fini de s'installer entre-temps : le relevé est périmé.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_releve_renvoye_apres_une_installation_reste_ecarte() {
    let mut scan = DailyScan::start().await;
    let deployment = claimed_deployment(
        &scan.db,
        &scan.scope,
        scan.machine,
        DeploymentPayload::WindowsUpdates(vec!["upd-1".into()]),
    )
    .await;
    scan.reconnect().await;
    let installed = AgentMessage::WindowsUpdatesInstalled(InstallUpdatesResult {
        deployment_id: deployment,
        results: vec![UpdateInstallResult {
            update_id: "upd-1".into(),
            status: InstallStatus::Succeeded {
                reboot_required: false,
            },
            hresult: None,
        }],
        reboot_required: false,
        started_at: OffsetDateTime::now_utc(),
        duration_ms: 1_200,
        attempt: None,
    });
    send_message(&mut scan.ws, &installed).await;
    scan.answer().await;
    assert_eq!(scan.pending_ids().await, None);
    assert!(!scan.is_scanning().await, "machine de nouveau due");
    scan.gateway.stop().await;
}

/// Le refus d'un déploiement de paquet ne dit rien des correctifs : le relevé en cours reste valable.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn l_echec_d_un_paquet_ne_perime_pas_un_releve_en_cours() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let scope = system(&random_org());
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let agent = SimAgent::new("SRV-PAQUET");
    let (mut ws, _) = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await
        .expect("connexion");
    let machine = wait_online(&db, &agent).await;
    let deployment = running_deployment(&db, &scope, machine).await;
    // Sans réservation en base : seule la mémoire de la session reconnaît la réponse.
    let request_id = abandoned_scan(&gateway, &agent, &mut ws).await;
    let refused = AgentMessage::Error {
        correlation: Correlation::Deployment(deployment),
        error: AgentError {
            code: AgentErrorCode::Internal,
            message: "paquet refusé".into(),
        },
    };
    send_message(&mut ws, &refused).await;
    let answer = AgentMessage::WindowsUpdates {
        request_id,
        updates: vec![pending("upd-1"), pending("upd-2")],
    };
    send_message(&mut ws, &answer).await;
    processed(&db, &scope, machine, &mut ws).await;
    assert_eq!(
        db.pending_update_ids(&scope, machine).await.expect("ids"),
        both()
    );
    gateway.stop().await;
}
