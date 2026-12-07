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
use rmm_protocol::codec;
use rmm_protocol::command::{ExecContext, Shell};
use rmm_protocol::ids::{DeploymentId, JobId};
use rmm_protocol::messages::AgentMessage;
use rmm_protocol::package::{InstallStatus, PackageResult};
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
    let now = OffsetDateTime::now_utc();
    let deployment = db
        .create_deployment(
            scope,
            NewDeployment {
                name: "Passerelle".into(),
                payload: DeploymentPayload::Package(version.id),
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
