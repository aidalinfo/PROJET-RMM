//! Suppression logique des machines (ADR 0012) : la machine retirée quitte le parc (listes,
//! recherches, compteurs, cibles, passerelle), son inventaire détaillé est purgé, ce qui était en
//! cours pour elle est clos, et son historique (exécutions, déploiements, campagnes, audit) reste
//! lisible sous son nom d'hôte. Réenrôlé par un jeton, le même poste devient une nouvelle machine.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use common::*;
use rmm_protocol::command::{CommandFinished, CommandStatus, ExecContext, Shell};
use rmm_protocol::handshake::{Arch, OsFamily};
use rmm_protocol::ids::JobId;
use rmm_server_core::repo::agent_updates::{
    CampaignStatus, CampaignTargets, NewAgentRelease, NewCampaign, UpdateTargetStatus,
};
use rmm_server_core::repo::commands::{NewCommandJob, ResultStatus};
use rmm_server_core::repo::deployments::{
    DeploymentPayload, DeploymentStatus, DeploymentTargets, NewDeployment, TargetClaim,
    TargetStatus,
};
use rmm_server_core::repo::enrollment::{AgentLookup, NewEnrollmentToken};
use rmm_server_core::repo::machines::{MachineFilter, MachineStatus};
use rmm_server_core::store::StoredFile;
use rmm_server_core::{Database, Error, MachineId, OrgScope, PageRequest};
use time::{Duration, OffsetDateTime};

const REASON: &str = "machine retirée du parc";

fn page() -> PageRequest {
    PageRequest::first(200)
}

fn all_machines() -> MachineFilter {
    MachineFilter {
        include_disabled: true,
        ..MachineFilter::default()
    }
}

fn command(machines: Vec<MachineId>) -> NewCommandJob {
    NewCommandJob {
        shell: Shell::PowerShell,
        context: ExecContext::System,
        script: "hostname".into(),
        parameters: Vec::new(),
        script_id: None,
        timeout_secs: 60,
        max_output_bytes: 1024,
        machines,
    }
}

fn updates_deployment(targets: DeploymentTargets) -> NewDeployment {
    NewDeployment {
        name: "Correctifs".into(),
        payload: DeploymentPayload::WindowsUpdates(Vec::new()),
        targets,
        start_at: None,
        expires_at: None,
        maintenance_window: None,
        max_concurrency: None,
        max_attempts: None,
        timeout_secs: None,
    }
}

fn campaign(version: &str, machines: Vec<MachineId>) -> NewCampaign {
    NewCampaign {
        name: "Mise à jour".into(),
        version: version.into(),
        targets: CampaignTargets::Machines(machines),
        batch_size: Some(10),
        failure_threshold_percent: None,
        rollback_after_secs: None,
        deadline_hours: None,
    }
}

/// Publie une version d'agent Windows x86_64 au numéro unique.
async fn published_version(db: &Database, scope: &OrgScope) -> String {
    let version = format!(
        "9.2.0-suppr.{}",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    );
    db.publish_agent_release(
        scope,
        NewAgentRelease {
            version: version.clone(),
            os_family: OsFamily::Windows,
            arch: Arch::X86_64,
            kind: rmm_server_core::repo::agent_updates::ReleaseKind::Binary,
            file_name: "rmm-agent.exe".into(),
            notes: String::new(),
            update_signature: None,
        },
        StoredFile {
            sha256: [0x5d; 32],
            size: 10,
        },
    )
    .await
    .expect("version publiée");
    version
}

/// Exécution terminée sur la machine de `agent` (rapportée par son agent).
async fn finished_job(
    db: &Database,
    owner: &OrgScope,
    agent: &OrgScope,
    machine: MachineId,
) -> JobId {
    let job = db
        .create_command_job(owner, command(vec![machine]))
        .await
        .expect("ordre")
        .job
        .id;
    let started = OffsetDateTime::now_utc();
    db.mark_command_running(agent, job, machine, started)
        .await
        .expect("démarré");
    db.finish_command(
        agent,
        machine,
        &CommandFinished {
            job_id: job,
            status: CommandStatus::Completed { exit_code: 0 },
            context: ExecContext::System,
            started_at: started,
            duration_ms: 12,
            output_truncated: false,
        },
    )
    .await
    .expect("fin");
    job
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn retirer_une_machine_la_sort_du_parc_et_garde_son_historique() {
    let db = database().await;
    let scope = owner(&random_org());
    let g = group(&db, &scope, "Postes").await;
    let gone = enrolled_machine(&db, &scope, &g, "PC-SUPPR").await;
    let kept = enrolled_machine(&db, &scope, &g, "PC-RESTE").await;
    let (gone_id, kept_id) = (gone.machine.id, kept.machine.id);
    db.store_inventory(
        &gone.scope,
        gone_id,
        &inventory("PC-SUPPR", &[("Logiciel Retiré", "1.0")]),
    )
    .await
    .expect("inventaire");
    db.store_pending_updates(&gone.scope, gone_id, &[], OffsetDateTime::now_utc())
        .await
        .expect("relevé des correctifs");

    // Historique terminé, puis ordres encore en cours au moment du retrait.
    let finished = finished_job(&db, &scope, &gone.scope, gone_id).await;
    let running_job = db
        .create_command_job(&scope, command(vec![gone_id, kept_id]))
        .await
        .expect("ordre en cours");
    let mut both = vec![gone_id, kept_id];
    both.sort();
    assert_eq!(running_job.dispatch, both);
    let now = OffsetDateTime::now_utc();
    let deployment = db
        .create_deployment(
            &scope,
            updates_deployment(DeploymentTargets::Machines(vec![gone_id, kept_id])),
            now,
        )
        .await
        .expect("déploiement");
    db.claim_targets(
        &scope,
        deployment.id,
        &[TargetClaim {
            machine_id: gone_id,
            download_token_hash: None,
        }],
        10,
        now,
        now + Duration::hours(1),
    )
    .await
    .expect("installation en cours");
    let version = published_version(&db, &scope).await;
    let gone_only = db
        .create_agent_update_campaign(&scope, campaign(&version, vec![gone_id]))
        .await
        .expect("campagne");

    db.delete_machine(&scope, gone_id).await.expect("retrait");

    // --- Hors du parc : détail, listes, recherche, compteurs.
    assert_not_found(db.get_machine(&scope, gone_id).await, "get_machine");
    let listed = db
        .list_machines(&scope, &all_machines(), page())
        .await
        .expect("liste");
    assert_eq!(
        listed.items.iter().map(|m| m.id).collect::<Vec<_>>(),
        vec![kept_id]
    );
    assert_eq!(
        db.count_machines(&scope, &all_machines())
            .await
            .expect("compte"),
        1
    );
    let by_name = MachineFilter {
        hostname_contains: Some("SUPPR".into()),
        ..all_machines()
    };
    assert!(
        db.list_machines(&scope, &by_name, page())
            .await
            .expect("recherche")
            .items
            .is_empty()
    );
    assert_eq!(
        db.get_group(&scope, g.id)
            .await
            .expect("groupe")
            .machine_count,
        1
    );

    // --- Inventaire détaillé purgé.
    assert_not_found(db.get_inventory(&scope, gone_id).await, "get_inventory");
    assert_not_found(db.pending_updates(&scope, gone_id).await, "pending_updates");
    assert!(
        db.find_machines_with_software(&scope, "Logiciel Retiré", None, page())
            .await
            .expect("recherche de logiciel")
            .items
            .is_empty()
    );
    assert!(
        db.list_machine_software(&scope, gone_id, page())
            .await
            .expect("logiciels")
            .items
            .is_empty()
    );

    // --- Historique d'exécution lisible, sous le nom d'hôte, marqué « retirée ».
    let done = db
        .get_command_result(&scope, finished, gone_id)
        .await
        .expect("résultat passé");
    assert_eq!(done.status, ResultStatus::Completed);
    assert_eq!(done.exit_code, Some(0));
    assert_eq!(done.hostname.as_deref(), Some("PC-SUPPR"));
    assert!(done.machine_deleted);
    let results = db
        .list_command_results(&scope, running_job.job.id, page())
        .await
        .expect("résultats en cours");
    assert_eq!(results.items.len(), 2);
    for result in &results.items {
        if result.machine_id == gone_id {
            assert_eq!(result.status, ResultStatus::Cancelled, "{result:?}");
            assert_eq!(result.failure_reason.as_deref(), Some(REASON));
            assert!(result.finished_at.is_some());
            assert!(result.machine_deleted);
        } else {
            assert_eq!(result.status, ResultStatus::Pending, "{result:?}");
            assert!(!result.machine_deleted);
        }
    }

    // --- Déploiement : la cible reste, close, sous son nom d'hôte ; le journal le consigne.
    let targets = db
        .list_deployment_targets(&scope, deployment.id, page())
        .await
        .expect("cibles");
    assert_eq!(targets.items.len(), 2);
    let target = targets
        .items
        .iter()
        .find(|t| t.machine_id == gone_id)
        .expect("cible de la machine retirée");
    assert_eq!(target.status, TargetStatus::Cancelled);
    assert_eq!(target.hostname, "PC-SUPPR");
    assert!(target.machine_deleted);
    assert_eq!(target.failure_reason.as_deref(), Some(REASON));
    let other = targets
        .items
        .iter()
        .find(|t| t.machine_id == kept_id)
        .expect("autre cible");
    assert_eq!(other.status, TargetStatus::Pending);
    assert!(!other.machine_deleted);
    let events = db
        .list_deployment_events(&scope, deployment.id, page())
        .await
        .expect("journal");
    let logged = events
        .items
        .iter()
        .any(|e| e.kind == "cancelled" && e.machine_id == Some(gone_id) && e.message == REASON);
    assert!(logged, "{:?}", events.items);
    assert_ne!(
        db.get_deployment(&scope, deployment.id)
            .await
            .expect("déploiement")
            .status,
        DeploymentStatus::Completed,
        "une autre machine attend encore"
    );

    // --- Campagne : la machine retirée était la seule ; close, la campagne s'achève.
    let campaign_targets = db
        .list_agent_update_targets(&scope, gone_only.id)
        .await
        .expect("cibles de campagne");
    assert_eq!(campaign_targets.len(), 1);
    assert_eq!(campaign_targets[0].status, UpdateTargetStatus::Cancelled);
    assert_eq!(campaign_targets[0].hostname, "PC-SUPPR");
    assert!(campaign_targets[0].machine_deleted);
    assert_eq!(campaign_targets[0].reason.as_deref(), Some(REASON));
    assert_eq!(
        db.get_agent_update_campaign(&scope, gone_only.id)
            .await
            .expect("campagne")
            .status,
        CampaignStatus::Completed
    );

    // --- Plus aucune action sur elle, plus aucune cible nouvelle.
    assert_not_found(db.delete_machine(&scope, gone_id).await, "second retrait");
    assert_not_found(
        db.set_machine_disabled(&scope, gone_id, true).await,
        "désactivation",
    );
    assert_not_found(
        db.move_machine_to_group(&scope, gone_id, g.id).await,
        "changement de groupe",
    );
    assert_not_found(
        db.set_machine_status(&scope, gone_id, MachineStatus::Online, None)
            .await,
        "état de connexion",
    );
    assert_not_found(
        db.create_command_job(&scope, command(vec![gone_id])).await,
        "nouvel ordre",
    );
    assert_not_found(
        db.create_deployment(
            &scope,
            updates_deployment(DeploymentTargets::Machines(vec![gone_id])),
            now,
        )
        .await,
        "nouveau déploiement",
    );
    assert_not_found(
        db.create_agent_update_campaign(&scope, campaign(&version, vec![gone_id]))
            .await,
        "nouvelle campagne",
    );
    let by_group = db
        .create_deployment(
            &scope,
            updates_deployment(DeploymentTargets::Group(g.id)),
            now,
        )
        .await
        .expect("déploiement par groupe");
    let group_targets = db
        .list_deployment_targets(&scope, by_group.id, page())
        .await
        .expect("cibles du groupe");
    assert_eq!(
        group_targets
            .items
            .iter()
            .map(|t| t.machine_id)
            .collect::<Vec<_>>(),
        vec![kept_id]
    );

    // --- Son agent est inconnu ; il n'écrit plus rien.
    assert!(matches!(
        db.lookup_agent(gone.machine.agent_id).await,
        Ok(AgentLookup::Unknown)
    ));
    assert!(matches!(
        db.authenticate_agent(gone.machine.agent_id).await,
        Err(Error::AgentRefused)
    ));
    assert_not_found(
        db.store_inventory(&gone.scope, gone_id, &inventory("PC-SUPPR", &[]))
            .await,
        "inventaire de l'agent retiré",
    );

    // --- L'audit garde le retrait et ce qu'il a clos.
    let audit = db.list_audit(&scope, page()).await.expect("audit");
    let entry = audit
        .items
        .iter()
        .find(|e| e.action == "machine.delete")
        .expect("machine.delete");
    assert_eq!(
        entry.target_id.as_deref(),
        Some(gone_id.to_string().as_str())
    );
    assert_eq!(entry.details["cancelled_command_results"], 1);
    assert_eq!(entry.details["cancelled_deployment_targets"], 1);
    assert_eq!(entry.details["cancelled_agent_update_targets"], 1);

    // --- Le groupe vidé de ses machines du parc reste supprimable.
    let other_group = group(&db, &scope, "Ailleurs").await;
    db.move_machine_to_group(&scope, kept_id, other_group.id)
        .await
        .expect("déplacement");
    db.delete_group(&scope, g.id)
        .await
        .expect("groupe sans machine du parc supprimé");
    // L'historique reste lisible après la suppression du groupe.
    assert!(
        db.get_command_result(&scope, finished, gone_id)
            .await
            .expect("résultat passé")
            .machine_deleted
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_poste_retire_puis_reenrole_devient_une_nouvelle_machine() {
    let db = database().await;
    let scope = owner(&random_org());
    let g = group(&db, &scope, "Postes").await;
    let (_, secret) = db
        .create_enrollment_token(
            &scope,
            NewEnrollmentToken {
                group_id: g.id,
                label: "réenrôlement".into(),
                valid_for: Duration::hours(1),
                max_uses: 3,
            },
        )
        .await
        .expect("jeton");
    let key = random_key();
    let first = db
        .enroll_agent(secret.expose(), &key, &agent_info("PC-REVENU"))
        .await
        .expect("premier enrôlement");
    db.set_machine_status(&first.scope, first.machine.id, MachineStatus::Online, None)
        .await
        .expect("en ligne");
    let finished = finished_job(&db, &scope, &first.scope, first.machine.id).await;
    db.delete_machine(&scope, first.machine.id)
        .await
        .expect("retrait");

    // Sans jeton, le poste est refusé comme un inconnu ; avec un jeton, il revient comme une
    // NOUVELLE machine (même clé, nouvel identifiant), l'ancienne garde son historique.
    let second = db
        .enroll_agent(secret.expose(), &key, &agent_info("PC-REVENU"))
        .await
        .expect("réenrôlement");
    assert_ne!(second.machine.id, first.machine.id);
    assert_eq!(second.machine.agent_id, first.machine.agent_id);
    assert_eq!(second.machine.group_id, g.id);
    assert!(second.machine.inventory_at.is_none());
    let session = db
        .authenticate_agent(first.machine.agent_id)
        .await
        .expect("agent reconnu");
    assert_eq!(session.machine.id, second.machine.id);
    let listed = db
        .list_machines(&scope, &all_machines(), page())
        .await
        .expect("liste");
    assert_eq!(
        listed.items.iter().map(|m| m.id).collect::<Vec<_>>(),
        vec![second.machine.id]
    );
    assert_not_found(
        db.get_machine(&scope, first.machine.id).await,
        "ancienne machine",
    );
    let old = db
        .get_command_result(&scope, finished, first.machine.id)
        .await
        .expect("historique de l'ancienne machine");
    assert!(old.machine_deleted);
    assert_eq!(old.hostname.as_deref(), Some("PC-REVENU"));

    // Le nouvel agent (même clé) n'écrit rien sur l'ancienne machine.
    assert_not_found(
        db.set_machine_status(&second.scope, first.machine.id, MachineStatus::Online, None)
            .await,
        "état de l'ancienne machine",
    );
    assert_not_found(
        db.store_inventory(
            &second.scope,
            first.machine.id,
            &inventory("PC-REVENU", &[]),
        )
        .await,
        "inventaire de l'ancienne machine",
    );

    // Une seule machine active par clé : un second enrôlement est refusé.
    assert!(matches!(
        db.enroll_agent(secret.expose(), &key, &agent_info("PC-REVENU"))
            .await,
        Err(Error::Conflict(_))
    ));

    // Le poste peut être retiré et réenrôlé encore : deux machines retirées, une active.
    db.delete_machine(&scope, second.machine.id)
        .await
        .expect("second retrait");
    let third = db
        .enroll_agent(secret.expose(), &key, &agent_info("PC-REVENU"))
        .await
        .expect("troisième enrôlement");
    assert_ne!(third.machine.id, second.machine.id);
    assert_eq!(
        db.count_machines(&scope, &all_machines())
            .await
            .expect("compte"),
        1
    );
    let enrolled = db
        .list_audit(&scope, page())
        .await
        .expect("audit")
        .items
        .iter()
        .filter(|e| e.action == "machine.enroll")
        .count();
    assert_eq!(enrolled, 3);
}
