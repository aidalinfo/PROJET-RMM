//! Test d'étanchéité C3 (CDC §7.5, S7, lot 1 critère 1), exécuté à chaque CI (job `rust-db`).
//!
//! Deux organisations A et B ; une ressource de **chaque type** dans B. Avec la portée de A, par
//! identifiant direct, chaque lecture, liste, mise à jour et suppression échoue (`NotFound`, jamais
//! `Forbidden`) ou ne voit rien. Le méta-test refuse toute table du schéma `rmm` qui porte une
//! colonne `organization_id` sans figurer ici : ajouter une ressource oblige à l'ajouter au test.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::path::Path;

use common::*;
use rmm_protocol::command::{CommandFinished, CommandStatus, ExecContext, OutputStream, Shell};
use rmm_protocol::handshake::{AgentCapability, Arch, OsFamily};
use rmm_protocol::help::HelpOrigin;
use rmm_protocol::ids::{AgentId, DeploymentId, RequestId};
use rmm_protocol::messages::{AgentError, AgentErrorCode, AgentMessage};
use rmm_protocol::package::{InstallStatus, PackageResult, WindowsUpdate};
use rmm_protocol::update::{UpdateState, UpdateStatus};
use rmm_server_core::ip::IpDecision;
use rmm_server_core::repo::agent_updates::{
    CampaignStatus, CampaignTargets, NewAgentRelease, NewCampaign, UpdateTargetStatus,
};
use rmm_server_core::repo::ai_access::AiAccessSettings;
use rmm_server_core::repo::ai_actions::{
    AiActionFilter, AiActionOutcome, AiActionStatus, AiActionTargets, NewAiActionRequest,
    NewAiDesktopRequest,
};
use rmm_server_core::repo::commands::{NewCommandJob, ResultStatus};
use rmm_server_core::repo::deployments::{
    DeploymentPayload, DeploymentTargets, NewDeployment, TargetClaim, TargetOutcome, TargetStatus,
};
use rmm_server_core::repo::download_pages::PasswordChange;
use rmm_server_core::repo::enrollment::NewEnrollmentToken;
use rmm_server_core::repo::groups::{ConsentMode, GroupUpdate};
use rmm_server_core::repo::help_requests::HelpCloseReason;
use rmm_server_core::repo::inventory::SoftwareNameMatch;
use rmm_server_core::repo::ip_allowlist::{IpEntryUpdate, NewIpEntry};
use rmm_server_core::repo::machines::{MachineFilter, MachineStatus};
use rmm_server_core::repo::maintenance::{
    MaintenanceWindowUpdate, NewMaintenanceWindow, WindowRule,
};
use rmm_server_core::repo::packages::{
    NewPackage, NewPackageVersion, PackageKind, PackageUpdate, PackageVersionUpdate,
};
use rmm_server_core::repo::scheduled_tasks::{
    FireOutcome, NewScheduledTask, ScheduledTargets, ScheduledTaskUpdate,
};
use rmm_server_core::repo::scripts::{NewScript, ScriptUpdate};
use rmm_server_core::repo::terminal_recordings::{
    NewTerminalRecording, RecordingProgress, TerminalRecordingFilter,
};
use rmm_server_core::store::StoredFile;
use rmm_server_core::{
    AuditEvent, AuditFilter, Database, GroupId, MachineId, MaintenanceWindowId, OrgFeatures, OrgId,
    OrgRole, OrgScope, PackageId, PackageVersionId, PageRequest, UpdateCampaignId, UserId,
};
use time::{Duration, OffsetDateTime};

/// Tables couvertes par le test C3. Le méta-test exige que ce soit exactement les tables du schéma
/// `rmm` qui portent `organization_id`.
const C3_TABLES: [&str; 32] = [
    "agent_download_links",
    "agent_download_pages",
    "agent_update_campaigns",
    "agent_update_targets",
    "ai_action_request",
    "audit_log",
    "command_jobs",
    "command_results",
    "deployment_events",
    "deployment_targets",
    "deployments",
    "device_usage_daily",
    "enrollment_tokens",
    "ip_allowlist_entries",
    "machine_groups",
    "machine_help_requests",
    "machine_inventories",
    "machine_pending_updates",
    "machine_software",
    "machines",
    "maintenance_windows",
    "org_ai_access",
    "org_features",
    "org_terminal_recording",
    "organization_billing",
    "organization_contracts",
    "package_versions",
    "packages",
    "scheduled_tasks",
    "scripts",
    "terminal_recording_chunks",
    "terminal_recordings",
];

/// Tables du schéma `rmm` sans `organization_id`, par construction : ressources de l'instance.
/// - `agent_releases` : versions d'agent publiées (mécanisme 7), les mêmes binaires pour toutes les
///   organisations ; publication et retrait réservés à l'administrateur de l'instance.
/// - `instance_audit_log` : journal des actions de compte et d'instance, sans organisation
///   (ADR 0011) ; aucune lecture par une portée d'organisation (`Database::list_instance_audit`
///   exige un `InstanceAuditor`), lecture HTTP réservée à l'administrateur de l'instance
///   (`GET /instance/audit` : `crates/server-api/tests/roles.rs` et `c3_http.rs`). Il porte aussi
///   les sauvegardes déclarées (`instance.backup`).
///
/// Lecture transverse aux organisations : `Database::instance_snapshot` (écran « Serveur ») exige un
/// `InstanceAuditor` et ne rend que des agrégats ; `GET /instance/status` est réservé à
/// l'administrateur de l'instance (mêmes tests de droits, et `crates/server-api/tests/instance.rs`
/// pour l'absence de nom ou d'identifiant dans la réponse).
const INSTANCE_TABLES: [&str; 2] = ["agent_releases", "instance_audit_log"];

fn page() -> PageRequest {
    PageRequest::first(200)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn c3_l_organisation_a_ne_voit_ni_ne_modifie_aucune_ressource_de_b() {
    let db = database().await;
    let (org_a, org_b) = (random_org(), random_org());
    let a = owner(&org_a);
    let b = owner(&org_b);
    let mut covered = BTreeSet::new();

    // --- Une ressource de chaque type dans B (et le strict nécessaire dans A).
    let group_b = group(&db, &b, "Comptabilité").await;
    let group_a = group(&db, &a, "Siège").await;
    let agent_b = enrolled_machine(&db, &b, &group_b, "PC-B").await;
    let agent_a = enrolled_machine(&db, &a, &group_a, "PC-A").await;
    let machine_b = agent_b.machine.id;
    let machine_a = agent_a.machine.id;
    db.store_inventory(&b, machine_b, &inventory("PC-B", &[("Logiciel B", "1.0")]))
        .await
        .expect("inventaire B");
    let (token_b, _secret) = db
        .create_enrollment_token(
            &b,
            NewEnrollmentToken {
                group_id: group_b.id,
                label: "jeton B".into(),
                valid_for: Duration::hours(1),
                max_uses: 5,
            },
        )
        .await
        .expect("jeton B");
    let script_b = db
        .create_script(
            &b,
            NewScript {
                name: "Nettoyage".into(),
                description: String::new(),
                shell: Shell::PowerShell,
                body: "Get-Process".into(),
                parameters: Vec::new(),
            },
        )
        .await
        .expect("script B");
    let job_b = db
        .create_command_job(
            &b,
            NewCommandJob {
                shell: Shell::PowerShell,
                context: ExecContext::System,
                script: "Get-Process".into(),
                parameters: Vec::new(),
                script_id: Some(script_b.id),
                timeout_secs: 60,
                max_output_bytes: 1024,
                machines: vec![machine_b],
            },
        )
        .await
        .expect("ordre B")
        .job;
    let ip_b = db
        .add_ip_entry(
            &b,
            NewIpEntry {
                cidr: "198.51.100.0/24".into(),
                label: "bureau B".into(),
                expires_at: None,
            },
        )
        .await
        .expect("entrée IP B");

    // --- machine_groups
    assert_not_found(db.get_group(&a, group_b.id).await, "get_group");
    assert_not_found(
        db.update_group(
            &a,
            group_b.id,
            GroupUpdate {
                name: Some("piraté".into()),
                consent_mode: Some(ConsentMode::None),
            },
        )
        .await,
        "update_group",
    );
    assert_not_found(db.delete_group(&a, group_b.id).await, "delete_group");
    let groups = db.list_groups(&a, page()).await.expect("list_groups");
    assert!(groups.items.iter().all(|g| g.id != group_b.id));
    assert_eq!(groups.items.len(), 1);
    // Un nom de groupe n'est unique que dans son organisation : A peut reprendre celui de B et obtient
    // son propre groupe, invisible de B. Celui de B reste intact (vérifié en fin de test).
    let homonym = db
        .create_group(&a, "Comptabilité", ConsentMode::Notify)
        .await
        .expect("groupe homonyme de A");
    assert_ne!(homonym.id, group_b.id);
    assert_not_found(db.get_group(&b, homonym.id).await, "get_group (homonyme)");
    db.delete_group(&a, homonym.id)
        .await
        .expect("suppression du groupe homonyme");
    covered.insert("machine_groups");

    // --- machines
    assert_not_found(db.get_machine(&a, machine_b).await, "get_machine");
    let all = MachineFilter {
        include_disabled: true,
        ..MachineFilter::default()
    };
    let machines = db.list_machines(&a, &all, page()).await.expect("list");
    assert_eq!(
        machines.items.iter().map(|m| m.id).collect::<Vec<_>>(),
        vec![machine_a]
    );
    let by_group = MachineFilter {
        group_id: Some(group_b.id),
        include_disabled: true,
        ..MachineFilter::default()
    };
    assert!(
        db.list_machines(&a, &by_group, page())
            .await
            .expect("list")
            .items
            .is_empty()
    );
    let by_name = MachineFilter {
        hostname_contains: Some("PC-B".into()),
        include_disabled: true,
        ..MachineFilter::default()
    };
    assert!(
        db.list_machines(&a, &by_name, page())
            .await
            .expect("list")
            .items
            .is_empty()
    );
    assert_not_found(
        db.set_machine_status(&a, machine_b, MachineStatus::Offline, None)
            .await,
        "set_machine_status",
    );
    assert_not_found(
        db.move_machine_to_group(&a, machine_b, group_a.id).await,
        "move_machine_to_group (machine de B)",
    );
    assert_not_found(
        db.move_machine_to_group(&a, machine_a, group_b.id).await,
        "move_machine_to_group (vers un groupe de B)",
    );
    assert_not_found(
        db.set_machine_disabled(&a, machine_b, true).await,
        "disable",
    );
    assert_not_found(db.delete_machine(&a, machine_b).await, "delete_machine");
    // Changement d'organisation : la source doit être l'organisation de la machine, et le groupe
    // cible doit appartenir à l'organisation de destination.
    let other = owner(&random_org());
    assert_not_found(
        db.transfer_machine(&a, &other, machine_b, group_a.id).await,
        "transfer_machine (machine de B)",
    );
    assert_not_found(
        db.transfer_machine(&a, &other, machine_a, group_b.id).await,
        "transfer_machine (groupe de B)",
    );
    for scope in [&a, &agent_a.scope] {
        assert_not_found(
            db.set_machine_connected(scope, machine_b, "9.9.9-pirate", &[])
                .await,
            "set_machine_connected",
        );
    }
    covered.insert("machines");

    // --- machine_inventories
    assert_not_found(db.get_inventory(&a, machine_b).await, "get_inventory");
    assert_not_found(
        db.store_inventory(&a, machine_b, &inventory("PC-B-pirate", &[]))
            .await,
        "store_inventory",
    );
    covered.insert("machine_inventories");

    // --- machine_software
    assert!(
        db.list_machine_software(&a, machine_b, page())
            .await
            .expect("software")
            .items
            .is_empty()
    );
    assert!(
        db.find_machines_with_software(&a, "Logiciel B", None, page())
            .await
            .expect("find")
            .items
            .is_empty()
    );
    // Recherche partielle : un fragment du nom du logiciel de B ne le révèle pas à A.
    assert!(
        db.search_software(&a, "ciel", SoftwareNameMatch::Contains, None, page())
            .await
            .expect("recherche partielle")
            .items
            .is_empty()
    );
    covered.insert("machine_software");

    // --- enrollment_tokens
    assert_not_found(db.get_enrollment_token(&a, token_b.id).await, "get_token");
    assert_not_found(
        db.revoke_enrollment_token(&a, token_b.id).await,
        "revoke_token",
    );
    assert_not_found(
        db.delete_enrollment_token(&a, token_b.id).await,
        "delete_token",
    );
    assert!(
        db.list_enrollment_tokens(&a, page())
            .await
            .expect("tokens")
            .items
            .iter()
            .all(|t| t.id != token_b.id && t.group_id != group_b.id)
    );
    assert_not_found(
        db.create_enrollment_token(
            &a,
            NewEnrollmentToken {
                group_id: group_b.id,
                label: "vers B".into(),
                valid_for: Duration::hours(1),
                max_uses: 1,
            },
        )
        .await,
        "create_token dans un groupe de B",
    );
    covered.insert("enrollment_tokens");

    // --- scripts
    assert_not_found(db.get_script(&a, script_b.id).await, "get_script");
    assert_not_found(
        db.update_script(
            &a,
            script_b.id,
            ScriptUpdate {
                body: Some("Remove-Item C:\\ -Recurse".into()),
                ..ScriptUpdate::default()
            },
        )
        .await,
        "update_script",
    );
    assert_not_found(db.delete_script(&a, script_b.id).await, "delete_script");
    assert!(
        db.list_scripts(&a, page())
            .await
            .expect("scripts")
            .items
            .is_empty()
    );
    covered.insert("scripts");

    // --- command_jobs
    assert_not_found(db.get_command_job(&a, job_b.id).await, "get_command_job");
    assert!(
        db.list_command_jobs(&a, page())
            .await
            .expect("jobs")
            .items
            .is_empty()
    );
    let order = |machines, script_id| NewCommandJob {
        shell: Shell::PowerShell,
        context: ExecContext::System,
        script: "whoami".into(),
        parameters: Vec::new(),
        script_id,
        timeout_secs: 60,
        max_output_bytes: 1024,
        machines,
    };
    assert_not_found(
        db.create_command_job(&a, order(vec![machine_b], None))
            .await,
        "create_command_job sur une machine de B",
    );
    assert_not_found(
        db.create_command_job(&a, order(vec![machine_a, machine_b], None))
            .await,
        "create_command_job mêlant A et B",
    );
    assert_not_found(
        db.create_command_job(&a, order(vec![machine_a], Some(script_b.id)))
            .await,
        "create_command_job avec un script de B",
    );
    assert!(
        db.list_command_jobs_for(&a, Some(machine_b), page())
            .await
            .expect("jobs de la machine de B")
            .items
            .is_empty(),
        "list_command_jobs_for"
    );
    covered.insert("command_jobs");

    // --- command_results (côté opérateur et côté agent)
    assert!(
        db.list_command_results(&a, job_b.id, page())
            .await
            .expect("results")
            .items
            .is_empty()
    );
    assert_not_found(
        db.get_command_result(&a, job_b.id, machine_b).await,
        "get_command_result",
    );
    assert!(
        db.list_command_result_states(&a, job_b.id)
            .await
            .expect("états")
            .is_empty()
    );
    assert!(
        db.command_results_snapshot(&a, job_b.id)
            .await
            .expect("instantané")
            .is_empty()
    );
    assert!(
        db.command_result_counts(&a, &[job_b.id])
            .await
            .expect("bilan")
            .is_empty(),
        "command_result_counts"
    );
    let now = OffsetDateTime::now_utc();
    for scope in [&a, &agent_a.scope] {
        assert_not_found(
            db.mark_command_running(scope, job_b.id, machine_b, now)
                .await,
            "mark_command_running",
        );
        assert_not_found(
            db.append_command_output(scope, job_b.id, machine_b, OutputStream::Stdout, "x")
                .await,
            "append_command_output",
        );
        let finished = CommandFinished {
            job_id: job_b.id,
            status: CommandStatus::Completed { exit_code: 0 },
            context: ExecContext::System,
            started_at: now,
            duration_ms: 1,
            output_truncated: false,
        };
        assert_not_found(
            db.finish_command(scope, machine_b, &finished).await,
            "finish_command",
        );
        assert_not_found(
            db.mark_command_offline(scope, job_b.id, machine_b).await,
            "mark_command_offline",
        );
        // Fin de session d'un agent de A : rien de B n'est clos.
        assert_eq!(
            db.fail_inflight_commands(scope, machine_b)
                .await
                .expect("fin de session"),
            0,
            "fail_inflight_commands"
        );
    }
    // Échéance des exécutions : A ne clôt rien de B, même bien après le délai de son ordre.
    assert_eq!(
        db.expire_overdue_commands(&a, now + Duration::days(2), 0)
            .await
            .expect("échéance des exécutions"),
        0,
        "expire_overdue_commands"
    );
    covered.insert("command_results");

    // --- ip_allowlist_entries
    assert_not_found(db.get_ip_entry(&a, ip_b.id).await, "get_ip_entry");
    assert_not_found(
        db.update_ip_entry(
            &a,
            ip_b.id,
            IpEntryUpdate {
                cidr: Some("0.0.0.0/0".into()),
                label: Some("piraté".into()),
                expires_at: Some(Some(now)),
            },
        )
        .await,
        "update_ip_entry",
    );
    assert_not_found(db.delete_ip_entry(&a, ip_b.id).await, "delete_ip_entry");
    assert!(
        db.list_ip_entries(&a, page())
            .await
            .expect("ip")
            .items
            .is_empty()
    );
    let ip: IpAddr = "203.0.113.7".parse().expect("ip");
    // La liste de B ne s'applique pas à A, et inversement.
    assert_eq!(
        db.check_operator_ip(&a, ip).await.expect("ip"),
        IpDecision::Unrestricted
    );
    assert_eq!(
        db.check_operator_ip(&b, ip).await.expect("ip"),
        IpDecision::Denied
    );
    covered.insert("ip_allowlist_entries");

    // --- Lot 5 : paquets, versions, fenêtres, déploiements, cibles, journal, correctifs.
    let lot5_b = lot5_resources_of_b(&db, &b, machine_b).await;
    lot5_a_reaches_nothing_of_b(
        &db,
        (&a, &agent_a.scope),
        (machine_a, machine_b),
        (&b, group_b.id),
        agent_b.machine.agent_id,
        &lot5_b,
        &mut covered,
    )
    .await;

    // --- Mécanisme 7 : campagnes de mise à jour des agents et leurs cibles.
    let (campaign_b, version_b) = agent_update_campaign_of_b(&db, &b, machine_b).await;
    agent_updates_a_reach_nothing_of_b(
        &db,
        (&a, &agent_a.scope),
        (machine_a, machine_b),
        (&b, group_b.id),
        (campaign_b, &version_b),
        &mut covered,
    )
    .await;
    // Témoin : la cible de B est toujours en vol et son jeton sert toujours.
    let targets_b = db
        .list_agent_update_targets(&b, campaign_b)
        .await
        .expect("cibles B");
    assert_eq!(targets_b[0].status, UpdateTargetStatus::Sent);
    db.release_grant(
        campaign_b,
        machine_b,
        &CAMPAIGN_TOKEN_B,
        OffsetDateTime::now_utc(),
    )
    .await
    .expect("téléchargement de B intact");

    // --- agent_download_links (lot 13) : le lien de B (sur une version de l'instance) n'apparaît
    // pas dans les liens de A sur la même version ; présenté, il se rattache à B, jamais à A.
    let apk_b = db
        .publish_agent_release(
            &b,
            NewAgentRelease {
                version: format!("{version_b}-apk"),
                os_family: OsFamily::Android,
                arch: Arch::Aarch64,
                kind: rmm_server_core::repo::agent_updates::ReleaseKind::Binary,
                file_name: "rmm-agent.apk".into(),
                notes: String::new(),
                update_signature: None,
            },
            StoredFile {
                sha256: [0xa5; 32],
                size: 10,
            },
        )
        .await
        .expect("APK publié");
    let (link_b, link_secret_b) = db
        .create_agent_download_link(&b, apk_b.id, Duration::hours(1), 10)
        .await
        .expect("lien de B");
    assert!(
        db.list_agent_download_links(&a, apk_b.id)
            .await
            .expect("liens de A")
            .is_empty(),
        "A ne voit pas le lien de B"
    );
    assert_eq!(
        db.list_agent_download_links(&b, apk_b.id)
            .await
            .expect("liens de B")
            .iter()
            .map(|(link, _)| link.id)
            .collect::<Vec<_>>(),
        vec![link_b.id]
    );
    let resolved = db
        .resolve_agent_download_link(link_secret_b.expose())
        .await
        .expect("lien de B présenté");
    assert_eq!(resolved.org, b.org_id().clone());
    assert_eq!(resolved.id, link_b.id);
    // A ne révoque pas le lien de B (#59) : introuvable, et le lien sert toujours.
    assert_not_found(
        db.revoke_agent_download_link(&a, link_b.id).await,
        "revoke_agent_download_link",
    );
    db.resolve_agent_download_link(link_secret_b.expose())
        .await
        .expect("lien de B toujours valable");
    assert!(
        db.revoke_agent_download_link(&b, link_b.id)
            .await
            .expect("révoqué par B")
            .revoked_at
            .is_some()
    );
    assert_not_found(
        db.resolve_agent_download_link(link_secret_b.expose()).await,
        "lien révoqué",
    );
    covered.insert("agent_download_links");
    // La version Android ne doit pas survivre au test : `db_migrations` (même base, binaire suivant)
    // annule 0018, qui refuse une ligne `android`.
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = sqlx::PgPool::connect(&url).await.expect("connexion");
    sqlx::query("DELETE FROM rmm.agent_download_links WHERE release_id = $1")
        .bind(apk_b.id.0)
        .execute(&pool)
        .await
        .expect("liens retirés");
    sqlx::query("DELETE FROM rmm.agent_releases WHERE id = $1")
        .bind(apk_b.id.0)
        .execute(&pool)
        .await
        .expect("version Android retirée");

    // --- machine_help_requests (lot 13) : la demande d'aide de l'utilisateur de B n'est ni lue,
    // ni filtrée, ni close par A ; ni l'agent de A ni un membre de A n'en crée pour la machine de B.
    let help_b = db
        .record_help_request(
            &agent_b.scope,
            machine_b,
            HelpOrigin::Home,
            Some("écran noir chez B"),
        )
        .await
        .expect("demande de B")
        .expect("demande de B ouverte");
    assert_not_found(
        db.record_help_request(&agent_a.scope, machine_b, HelpOrigin::Home, None)
            .await,
        "record_help_request (agent de A)",
    );
    assert_not_found(
        db.record_help_request(&a, machine_b, HelpOrigin::SessionEnd, None)
            .await,
        "record_help_request (membre de A)",
    );
    assert!(
        db.open_help_requests(&a, &[machine_b, machine_a])
            .await
            .expect("demandes ouvertes de A")
            .is_empty()
    );
    assert!(
        db.list_help_requests(&a, machine_b)
            .await
            .expect("historique vu de A")
            .is_empty()
    );
    assert_not_found(
        db.close_help_request(&a, machine_b, HelpCloseReason::Operator)
            .await,
        "close_help_request",
    );
    let asking = MachineFilter {
        include_disabled: true,
        help_requested: true,
        ..MachineFilter::default()
    };
    assert!(
        db.list_machines(&a, &asking, page())
            .await
            .expect("filtre de A")
            .items
            .is_empty()
    );
    assert_eq!(db.count_machines(&a, &asking).await.expect("compte A"), 0);
    assert_eq!(
        db.list_machines(&b, &asking, page())
            .await
            .expect("filtre de B")
            .items
            .iter()
            .map(|m| m.id)
            .collect::<Vec<_>>(),
        vec![machine_b]
    );
    let open_b = db
        .open_help_requests(&b, &[machine_b])
        .await
        .expect("demandes ouvertes de B");
    assert_eq!(open_b.get(&machine_b).map(|r| r.id), Some(help_b.id));
    assert_eq!(
        open_b.get(&machine_b).and_then(|r| r.message.clone()),
        Some("écran noir chez B".into())
    );
    covered.insert("machine_help_requests");

    // --- audit_log (C5) : A ne voit aucune entrée de B, même celles qui citent ses ressources.
    db.record_audit(&b, AuditEvent::new("test.b_only"))
        .await
        .expect("audit B");
    let audit_a = db.list_audit(&a, page()).await.expect("audit A");
    assert!(!audit_a.items.is_empty());
    assert!(audit_a.items.iter().all(|e| e.organization_id == org_a));
    assert!(audit_a.items.iter().all(|e| e.action != "test.b_only"));
    let b_targets = [
        group_b.id.to_string(),
        machine_b.to_string(),
        token_b.id.to_string(),
        script_b.id.to_string(),
        job_b.id.to_string(),
        ip_b.id.to_string(),
        lot5_b.package.to_string(),
        lot5_b.version.to_string(),
        lot5_b.window.to_string(),
        lot5_b.deployment.to_string(),
        campaign_b.to_string(),
    ];
    assert!(
        audit_a
            .items
            .iter()
            .all(|e| e.target_id.as_ref().is_none_or(|t| !b_targets.contains(t))),
        "une entrée d'audit de A cite une ressource de B"
    );
    for filter in [
        AuditFilter {
            action: Some("test.b_only".into()),
            ..AuditFilter::default()
        },
        AuditFilter {
            target_id: Some(machine_b.to_string()),
            ..AuditFilter::default()
        },
    ] {
        assert!(
            db.list_audit_filtered(&a, &filter, page())
                .await
                .expect("audit A filtré")
                .items
                .is_empty(),
            "list_audit_filtered {filter:?}"
        );
        assert!(
            !db.list_audit_filtered(&b, &filter, page())
                .await
                .expect("audit B filtré")
                .items
                .is_empty(),
            "list_audit_filtered (témoin B) {filter:?}"
        );
    }
    covered.insert("audit_log");

    // --- B est intact : aucune tentative de A ne l'a modifié.
    let group = db.get_group(&b, group_b.id).await.expect("groupe B");
    assert_eq!(group.name, "Comptabilité");
    assert_eq!(group.consent_mode, ConsentMode::Prompt);
    let machine = db.get_machine(&b, machine_b).await.expect("machine B");
    assert_eq!(machine.group_id, group_b.id);
    assert_eq!(machine.status, MachineStatus::Online);
    assert!(machine.disabled_at.is_none());
    assert_ne!(machine.agent_version, "9.9.9-pirate");
    assert_eq!(
        db.get_inventory(&b, machine_b)
            .await
            .expect("inv")
            .inventory
            .hostname,
        "PC-B"
    );
    assert!(
        db.get_enrollment_token(&b, token_b.id)
            .await
            .expect("jeton")
            .revoked_at
            .is_none()
    );
    assert_eq!(
        db.get_script(&b, script_b.id).await.expect("script").body,
        "Get-Process"
    );
    let entry = db.get_ip_entry(&b, ip_b.id).await.expect("ip");
    assert_eq!(entry.label, "bureau B");
    assert!(entry.expires_at.is_none());
    let results = db
        .list_command_results(&b, job_b.id, page())
        .await
        .expect("results");
    assert_eq!(results.items.len(), 1);
    assert!(results.items[0].stdout.is_empty());
    assert_eq!(results.items[0].status, ResultStatus::Pending);
    assert!(results.items[0].failure_reason.is_none());
    assert_eq!(
        db.list_command_result_states(&b, job_b.id)
            .await
            .expect("états")
            .len(),
        1
    );
    assert_eq!(
        db.command_results_snapshot(&b, job_b.id)
            .await
            .expect("instantané")
            .len(),
        1
    );

    // --- org_ai_access : le réglage de B ne se lit ni ne s'écrit avec la portée de A.
    db.set_ai_access(&b, true).await.expect("accès IA de B");
    assert!(
        !db.ai_access(&a).await.expect("accès IA de A"),
        "A lit le réglage d'accès des agents IA de B"
    );
    db.set_ai_access(&a, true).await.expect("accès IA de A");
    db.set_ai_access(&a, false).await.expect("accès IA de A");
    assert!(db.ai_access(&b).await.expect("accès IA de B"));
    assert!(!db.ai_access(&a).await.expect("accès IA de A"));
    // Les réglages complets (actions, dépannage visuel) aussi, dans les deux sens.
    let ai_b = AiAccessSettings {
        enabled: true,
        actions_enabled: true,
        desktop_enabled: true,
    };
    db.set_ai_access_settings(&b, ai_b)
        .await
        .expect("réglages IA de B");
    assert_eq!(
        db.ai_access_settings(&a).await.expect("réglages IA de A"),
        AiAccessSettings::default(),
        "A lit les réglages des agents IA de B"
    );
    db.set_ai_access_settings(
        &a,
        AiAccessSettings {
            enabled: true,
            ..AiAccessSettings::default()
        },
    )
    .await
    .expect("réglages IA de A");
    assert_eq!(
        db.ai_access_settings(&b).await.expect("réglages IA de B"),
        ai_b,
        "A a changé les réglages des agents IA de B"
    );
    db.set_ai_access_settings(&a, AiAccessSettings::default())
        .await
        .expect("réglages IA de A");
    covered.insert("org_ai_access");

    // --- agent_download_pages (ADR 0027) : la page de B ne se lit, ne se règle ni ne se régénère
    // avec la portée de A ; présentée, elle se rattache à B, jamais à A.
    let page_b = db
        .update_download_page(&b, true, PasswordChange::Keep)
        .await
        .expect("page de B");
    let slug_b = page_b.slug.clone().expect("identifiant de B");
    let page_a = db.download_page(&a).await.expect("page de A");
    assert!(
        page_a.slug.is_none() && !page_a.enabled,
        "A lit la page de B"
    );
    let page_a = db
        .update_download_page(&a, false, PasswordChange::Remove)
        .await
        .expect("page de A");
    assert_ne!(page_a.slug.as_deref(), Some(slug_b.as_str()));
    db.regenerate_download_page(&a)
        .await
        .expect("régénération de A");
    assert_eq!(
        db.download_page(&b).await.expect("page de B"),
        page_b,
        "A a changé la page de B"
    );
    let found = db
        .find_public_download_page(&slug_b)
        .await
        .expect("page de B présentée");
    assert_eq!(found.org, b.org_id().clone());
    assert!(!found.protected);
    assert_not_found(
        db.find_public_download_page(page_a.slug.as_deref().expect("identifiant de A"))
            .await,
        "page désactivée de A",
    );
    covered.insert("agent_download_pages");

    // --- ai_action_request : une demande d'agent IA de B ne se lit, ne se liste, ne se valide, ne
    // se refuse, ne se retire ni n'expire avec la portée de A ; A ne propose rien sur une machine,
    // un groupe ou un script de B.
    let request_b = db
        .create_ai_action_request(
            &b,
            NewAiActionRequest {
                client_id: "client-b".into(),
                reason: "Redémarrer le spouleur de B".into(),
                shell: Shell::PowerShell,
                context: ExecContext::System,
                timeout_secs: 60,
                script_id: Some(script_b.id),
                script_body: "Restart-Service Spooler".into(),
                parameters: Vec::new(),
                targets: AiActionTargets::Machines(vec![machine_b]),
            },
        )
        .await
        .expect("demande B")
        .id;
    assert_not_found(
        db.get_ai_action_request(&a, request_b).await,
        "get_ai_action_request",
    );
    // La même personne, membre des deux organisations, avec la portée de A : les requêtes qui
    // filtrent aussi la personne ne sont alors arrêtées que par le filtre d'organisation.
    let same_person_in_a = OrgScope::from_verified_claims(
        org_a.clone(),
        UserId::new(b.actor().id()).expect("personne de B"),
        OrgRole::Owner,
    );
    // Lecture de l'agent IA (issue #66), même avec le client OAuth de la demande de B.
    assert_not_found(
        db.get_agent_ai_action_request(&same_person_in_a, request_b, "client-b")
            .await,
        "get_agent_ai_action_request",
    );
    assert_not_found(
        db.reserve_ai_action_request(&same_person_in_a, request_b)
            .await,
        "reserve_ai_action_request",
    );
    assert_not_found(
        db.refuse_ai_action_request(&same_person_in_a, request_b, Some("non"))
            .await,
        "refuse_ai_action_request",
    );
    assert_not_found(
        db.cancel_ai_action_request(&same_person_in_a, request_b, "client-b")
            .await,
        "cancel_ai_action_request",
    );
    // Une demande de B en cours de validation et une session de bureau ouverte dans B : les états
    // qu'attendent la fin de validation, la clôture et le balayage du planificateur.
    let approving_b = db
        .create_ai_action_request(
            &b,
            NewAiActionRequest {
                client_id: "client-b".into(),
                reason: "Vider la file d'impression de B".into(),
                shell: Shell::PowerShell,
                context: ExecContext::System,
                timeout_secs: 60,
                script_id: None,
                script_body: "Get-Date".into(),
                parameters: Vec::new(),
                targets: AiActionTargets::Machines(vec![machine_b]),
            },
        )
        .await
        .expect("demande B à valider")
        .id;
    db.reserve_ai_action_request(&b, approving_b)
        .await
        .expect("réservation par B");
    let session_b = db
        .create_ai_desktop_request(
            &b,
            NewAiDesktopRequest {
                client_id: "client-b".into(),
                reason: "Dépanner le poste de B".into(),
                machine: machine_b,
                duration_minutes: 15,
            },
        )
        .await
        .expect("demande de session B")
        .id;
    db.reserve_ai_action_request(&b, session_b)
        .await
        .expect("réservation de la session par B");
    db.finish_ai_action_request(
        &b,
        session_b,
        AiActionOutcome::SessionOpened {
            session_id: uuid::Uuid::new_v4(),
        },
    )
    .await
    .expect("session de B ouverte");
    assert_not_found(
        db.finish_ai_action_request(
            &a,
            approving_b,
            AiActionOutcome::Approved {
                execution_id: job_b.id.0,
            },
        )
        .await,
        "finish_ai_action_request",
    );
    let listed = db
        .list_ai_action_requests(&a, &AiActionFilter::default(), page())
        .await
        .expect("list_ai_action_requests");
    assert!(listed.items.is_empty());
    let listed = db
        .list_ai_action_requests(
            &a,
            &AiActionFilter {
                client_id: Some("client-b".into()),
                ..AiActionFilter::default()
            },
            page(),
        )
        .await
        .expect("list_ai_action_requests (client de B)");
    assert!(listed.items.is_empty());
    // Deux jours plus tard, les trois écritures du balayage auraient chacune une ligne de B.
    assert_eq!(
        db.expire_ai_action_requests(&a, OffsetDateTime::now_utc() + Duration::days(2))
            .await
            .expect("expire A"),
        0
    );
    let propose_in_a = |targets: AiActionTargets, script_id| NewAiActionRequest {
        client_id: "client-a".into(),
        reason: "viser B".into(),
        shell: Shell::PowerShell,
        context: ExecContext::System,
        timeout_secs: 60,
        script_id,
        script_body: "Get-Date".into(),
        parameters: Vec::new(),
        targets,
    };
    assert_not_found(
        db.create_ai_action_request(
            &a,
            propose_in_a(AiActionTargets::Machines(vec![machine_b]), None),
        )
        .await,
        "create_ai_action_request (machine de B)",
    );
    assert_not_found(
        db.create_ai_action_request(&a, propose_in_a(AiActionTargets::Group(group_b.id), None))
            .await,
        "create_ai_action_request (groupe de B)",
    );
    assert_not_found(
        db.create_ai_action_request(
            &a,
            propose_in_a(
                AiActionTargets::Machines(vec![machine_a]),
                Some(script_b.id),
            ),
        )
        .await,
        "create_ai_action_request (script de B)",
    );
    // Lot B : session de dépannage visuel. A ne propose rien sur une machine de B et ne clôt pas la
    // session d'une demande de B.
    assert_not_found(
        db.create_ai_desktop_request(
            &a,
            NewAiDesktopRequest {
                client_id: "client-a".into(),
                reason: "voir l'écran de B".into(),
                machine: machine_b,
                duration_minutes: 15,
            },
        )
        .await,
        "create_ai_desktop_request (machine de B)",
    );
    assert!(
        !db.close_ai_desktop_session(&a, session_b, "fin", 0)
            .await
            .expect("close_ai_desktop_session depuis A")
    );
    assert!(
        db.ai_action_machines(&a, &[machine_b])
            .await
            .expect("ai_action_machines")
            .is_empty(),
        "ai_action_machines"
    );
    assert_eq!(
        db.ai_action_machines(&b, &[machine_b])
            .await
            .expect("ai_action_machines (témoin B)")
            .len(),
        1
    );
    assert_not_found(
        db.create_command_job_from(
            &a,
            NewCommandJob {
                shell: Shell::PowerShell,
                context: ExecContext::System,
                script: "whoami".into(),
                parameters: Vec::new(),
                script_id: None,
                timeout_secs: 60,
                max_output_bytes: 1024,
                machines: vec![machine_a],
            },
            Some(request_b),
        )
        .await,
        "create_command_job_from (demande de B)",
    );
    let intact = db
        .get_ai_action_request(&b, request_b)
        .await
        .expect("demande B intacte");
    assert_eq!(intact.status, AiActionStatus::Pending);
    assert!(intact.decided_by.is_none());
    let intact = db
        .get_ai_action_request(&b, approving_b)
        .await
        .expect("validation de B intacte");
    assert_eq!(intact.status, AiActionStatus::Approving);
    let intact = db
        .get_ai_action_request(&b, session_b)
        .await
        .expect("session de B intacte");
    assert_eq!(intact.status, AiActionStatus::Approved);
    assert!(intact.session_closed_at.is_none());
    covered.insert("ai_action_request");

    // --- org_terminal_recording : le réglage de B ne se lit ni ne s'écrit avec la portée de A.
    db.set_terminal_recording_enabled(&b, false)
        .await
        .expect("réglage de B");
    assert!(
        db.terminal_recording_enabled(&a)
            .await
            .expect("réglage de A"),
        "A lit le réglage d'enregistrement de B"
    );
    db.set_terminal_recording_enabled(&a, true)
        .await
        .expect("réglage de A");
    assert!(
        !db.terminal_recording_enabled(&b)
            .await
            .expect("réglage de B")
    );
    covered.insert("org_terminal_recording");

    // --- org_features : les interrupteurs de B ne se lisent ni ne s'écrivent avec la portée de A.
    let b_off = OrgFeatures {
        remote_control: false,
        files: false,
        ..OrgFeatures::default()
    };
    db.set_org_features(&b, b_off)
        .await
        .expect("interrupteurs de B");
    assert_eq!(
        db.org_features(&a).await.expect("interrupteurs de A"),
        OrgFeatures::default(),
        "A lit les interrupteurs de B"
    );
    db.set_org_features(
        &a,
        OrgFeatures {
            terminal: false,
            ..OrgFeatures::default()
        },
    )
    .await
    .expect("interrupteurs de A");
    assert_eq!(
        db.org_features(&b).await.expect("interrupteurs de B"),
        b_off,
        "A a changé les interrupteurs de B"
    );
    covered.insert("org_features");

    // --- terminal_recordings, terminal_recording_chunks : l'enregistrement de B (et son contenu) ne
    // se lit, ne se liste, ne s'étend ni ne se clôt avec la portée de A.
    let recording_b = uuid::Uuid::new_v4();
    db.create_terminal_recording(
        &b,
        &NewTerminalRecording {
            id: recording_b,
            machine_id: machine_b,
            opened_at: OffsetDateTime::now_utc(),
            shell: Shell::PowerShell,
            context: ExecContext::System,
            cols: 120,
            rows: 30,
        },
    )
    .await
    .expect("enregistrement B");
    // Créer dans A un enregistrement qui désigne la machine de B : refusé, rien n'est écrit (la table
    // n'a pas de clé étrangère vers les machines, c'est l'écriture qui le vérifie).
    let forged = uuid::Uuid::new_v4();
    assert_not_found(
        db.create_terminal_recording(
            &a,
            &NewTerminalRecording {
                id: forged,
                machine_id: machine_b,
                opened_at: OffsetDateTime::now_utc(),
                shell: Shell::PowerShell,
                context: ExecContext::System,
                cols: 120,
                rows: 30,
            },
        )
        .await,
        "create_terminal_recording",
    );
    assert_not_found(
        db.get_terminal_recording(&a, forged).await,
        "get_terminal_recording (enregistrement refusé)",
    );
    let progress_b = RecordingProgress {
        bytes_out: 6,
        bytes_in: 0,
        truncated: false,
    };
    db.append_terminal_recording_chunk(&b, recording_b, 0, b"secret-B\n", progress_b)
        .await
        .expect("lot B");
    assert_not_found(
        db.get_terminal_recording(&a, recording_b).await,
        "get_terminal_recording",
    );
    for after in [None, Some(0)] {
        assert_not_found(
            db.next_terminal_recording_chunk(&a, recording_b, after)
                .await,
            "next_terminal_recording_chunk",
        );
    }
    assert_not_found(
        db.append_terminal_recording_chunk(
            &a,
            recording_b,
            1,
            b"injection-A\n",
            RecordingProgress::default(),
        )
        .await,
        "append_terminal_recording_chunk",
    );
    assert_not_found(
        db.close_terminal_recording(&a, recording_b, RecordingProgress::default())
            .await,
        "close_terminal_recording",
    );
    for filter in [
        TerminalRecordingFilter::default(),
        TerminalRecordingFilter {
            machine_id: Some(machine_b),
            ..TerminalRecordingFilter::default()
        },
    ] {
        let listed = db
            .list_terminal_recordings(&a, &filter, page())
            .await
            .expect("list_terminal_recordings");
        assert!(listed.items.is_empty(), "A liste un enregistrement de B");
    }
    let intact = db
        .get_terminal_recording(&b, recording_b)
        .await
        .expect("enregistrement B intact");
    assert!(intact.closed_at.is_none());
    assert_eq!(intact.bytes_out, 6);
    assert_eq!(
        db.next_terminal_recording_chunk(&b, recording_b, None)
            .await
            .expect("lot B"),
        Some((0, b"secret-B\n".to_vec()))
    );
    covered.insert("terminal_recordings");
    covered.insert("terminal_recording_chunks");

    // --- Tâches planifiées (issue #98) et leurs passages en attente.
    scheduled_tasks_a_reach_nothing_of_b(
        &db,
        (&a, &b),
        (group_a.id, group_b.id),
        (machine_a, machine_b),
        script_b.id,
        lot5_b.window,
        &mut covered,
    )
    .await;

    // Un utilisateur de A, quel que soit son rôle, n'a pas plus d'accès : le cloisonnement ne dépend
    // pas des droits.
    lot5_b_is_intact(&db, &b, machine_b, &lot5_b).await;
    let campaign = db
        .get_agent_update_campaign(&b, campaign_b)
        .await
        .expect("campagne B");
    assert_eq!(campaign.status, CampaignStatus::Running);
    let targets = db
        .list_agent_update_targets(&b, campaign_b)
        .await
        .expect("cibles B");
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].status, UpdateTargetStatus::Sent);
    let admin_a = user_scope(&org_a, OrgRole::Admin);
    assert_not_found(
        db.get_machine(&admin_a, machine_b).await,
        "get_machine (admin de A)",
    );

    // --- organization_billing, device_usage_daily (ADR 0035) : A ne lit ni l'usage, ni l'état de B.
    billing_usage_of_b_is_unreachable(&db, (&a, &b)).await;
    covered.insert("organization_billing");
    covered.insert("device_usage_daily");

    // --- organization_contracts (issue #234) : la résiliation de B ne ferme pas A, et la suppression
    // des données de B à l'échéance ne touche à aucune donnée de A. En dernier : elle vide B.
    contract_end_of_b_spares_a(&db, (&a, &b), (machine_a, machine_b)).await;
    covered.insert("organization_contracts");

    let expected: BTreeSet<&str> = C3_TABLES.into_iter().collect();
    assert_eq!(
        covered, expected,
        "le test C3 doit couvrir exactement C3_TABLES"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn c3_meta_toute_table_avec_organization_id_est_couverte_par_le_test() {
    let db = database().await;
    let scoped = db
        .organization_scoped_tables()
        .await
        .expect("information_schema");
    let mut expected: Vec<String> = C3_TABLES.iter().map(|t| (*t).to_owned()).collect();
    expected.sort();
    assert_eq!(
        scoped, expected,
        "une table du schéma rmm porte organization_id sans être couverte par C3 (ou l'inverse) : \
         ajoutez-la au test c3_l_organisation_a_ne_voit_ni_ne_modifie_aucune_ressource_de_b"
    );
    // Et aucune table du schéma n'échappe au cloisonnement, hors les tables de l'INSTANCE
    // déclarées ici une à une (aucune donnée d'organisation, écriture réservée à l'administrateur
    // de l'instance, couverte par les tests de droits de l'API).
    let all: Vec<String> = db
        .schema_tables()
        .await
        .expect("pg_tables")
        .into_iter()
        .filter(|table| !INSTANCE_TABLES.contains(&table.as_str()))
        .collect();
    assert_eq!(
        all, scoped,
        "une table du schéma rmm n'a pas de colonne organization_id"
    );
}

/// Texte sans ses lignes de commentaire : un nom cité dans un commentaire ne vaut pas un appel.
fn without_comments(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Fonctions publiques de `dir` (et de ses sous-répertoires) qui reçoivent une portée
/// d'organisation, lues dans le code : aucune liste à tenir à la main.
fn scoped_functions(dir: &Path, found: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(dir).expect("répertoire des sources") {
        let path = entry.expect("entrée du répertoire").path();
        if path.is_dir() {
            scoped_functions(&path, found);
            continue;
        }
        if path.extension().is_none_or(|extension| extension != "rs") {
            continue;
        }
        let source = without_comments(&std::fs::read_to_string(&path).expect("source"));
        for (start, keyword) in source.match_indices("pub ") {
            let item = &source[start + keyword.len()..];
            let item = item.strip_prefix("async ").unwrap_or(item);
            let Some(item) = item.strip_prefix("fn ") else {
                continue;
            };
            let signature = item.split('{').next().unwrap_or_default();
            // Les paramètres seulement : rendre une portée n'est pas en recevoir une.
            let parameters = signature
                .rsplit_once(") ->")
                .map_or(signature, |(parameters, _)| parameters);
            if parameters.contains("OrgScope") {
                let name = item
                    .split(|c: char| !c.is_alphanumeric() && c != '_')
                    .next()
                    .unwrap_or_default();
                found.insert(name.to_owned());
            }
        }
    }
}

/// Pendant du méta-test des tables, pour les **fonctions** : une table déjà couverte peut recevoir une
/// nouvelle lecture ou écriture que rien n'éprouve. Toute fonction publique de la couche d'accès aux
/// données qui reçoit une portée d'organisation doit être appelée dans ce fichier.
///
/// Limite : l'appel est exigé, pas ce qu'il éprouve (portée de A sur une ressource de B), qui reste à
/// la relecture. Sans base : il tourne aussi dans le job `rust`.
#[test]
fn c3_meta_toute_fonction_a_portee_d_organisation_est_appelee_par_le_test() {
    let mut functions = BTreeSet::new();
    scoped_functions(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut functions,
    );
    // Témoins : le relevé lit bien les sources, sur une ou plusieurs lignes de paramètres.
    for witness in ["get_machine", "create_terminal_recording", "record_audit"] {
        assert!(
            functions.contains(witness),
            "relevé des fonctions défaillant : {witness} absente"
        );
    }
    let calls = without_comments(include_str!("c3_etancheite.rs"));
    let missing: Vec<&String> = functions
        .iter()
        .filter(|name| !calls.contains(&format!(".{name}(")))
        .collect();
    assert!(
        missing.is_empty(),
        "fonctions à portée d'organisation jamais appelées par le test C3 : {missing:?} ; ajoutez-les \
         à c3_l_organisation_a_ne_voit_ni_ne_modifie_aucune_ressource_de_b"
    );
}

/// Retrait d'urgence d'une version d'agent : opération de l'**instance**, à portée explicite. Le
/// catalogue est commun, donc le retrait clôt les machines qui attendent ou reçoivent ce binaire
/// dans **chaque** organisation (attendu), coupe leurs téléchargements, et l'écrit dans le journal
/// de chacune. Aucune route d'organisation ne peut le déclencher : `DELETE /agent-releases/{id}`
/// est réservée à l'administrateur de l'instance (403 pour tout rôle d'organisation, propriétaire
/// compris : `crates/server-api/tests/roles.rs` et `c3_http.rs`).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn c3_le_retrait_d_une_version_par_l_instance_clot_ses_cibles_dans_chaque_organisation() {
    let db = database().await;
    let (org_a, org_b) = (random_org(), random_org());
    let (a, b) = (owner(&org_a), owner(&org_b));
    let version = format!(
        "9.1.0-retrait.{}",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    );
    let release = db
        .publish_agent_release(
            &a,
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
                sha256: [0xd5; 32],
                size: 10,
            },
        )
        .await
        .expect("version publiée");

    // Dans chaque organisation : une machine dont l'ordre est parti (jeton valable), une en attente.
    let now = OffsetDateTime::now_utc();
    let mut campaigns = Vec::new();
    for (scope, token) in [(&a, [0xa1; 32]), (&b, [0xb1; 32])] {
        let group = group(&db, scope, "Postes").await;
        let sent = enrolled_machine(&db, scope, &group, "PC-ENVOI")
            .await
            .machine
            .id;
        let waiting = enrolled_machine(&db, scope, &group, "PC-ATTENTE")
            .await
            .machine
            .id;
        let campaign = db
            .create_agent_update_campaign(
                scope,
                NewCampaign {
                    name: "Retrait".into(),
                    version: version.clone(),
                    targets: CampaignTargets::Machines(vec![sent, waiting]),
                    batch_size: Some(1),
                    failure_threshold_percent: None,
                    rollback_after_secs: None,
                    deadline_hours: None,
                },
            )
            .await
            .expect("campagne");
        let system = OrgScope::system_for(scope.org_id().clone(), "c3");
        let claimed = db
            .claim_update_targets(
                &system,
                campaign.id,
                &[(sent, token)],
                now,
                now + Duration::hours(1),
            )
            .await
            .expect("réservation");
        assert_eq!(claimed.len(), 1);
        assert!(
            db.release_grant(campaign.id, sent, &token, now)
                .await
                .is_ok()
        );
        campaigns.push((scope.clone(), campaign.id, sent, token));
    }

    // L'administrateur de l'instance agit depuis l'organisation A.
    db.retire_agent_release(&a, release.id)
        .await
        .expect("retrait toujours possible");
    for (scope, id, sent, token) in &campaigns {
        let targets = db
            .list_agent_update_targets(scope, *id)
            .await
            .expect("cibles");
        assert_eq!(targets.len(), 2);
        for target in &targets {
            assert_eq!(target.status, UpdateTargetStatus::Cancelled, "{target:?}");
            assert!(
                target
                    .reason
                    .as_deref()
                    .is_some_and(|r| r.contains("retirée")),
                "{target:?}"
            );
        }
        assert_not_found(
            db.release_grant(*id, *sent, token, now).await,
            "release_grant après le retrait",
        );
        let campaign = db
            .get_agent_update_campaign(scope, *id)
            .await
            .expect("campagne");
        assert_eq!(campaign.status, CampaignStatus::Completed);
        assert_eq!(campaign.counts.cancelled, 2);
    }

    // Journal : le total chez l'acteur (A) ; dans B, une entrée système avec ses seules machines.
    let audit_a = db.list_audit(&a, page()).await.expect("audit A");
    let by_admin = audit_a
        .items
        .iter()
        .find(|e| e.action == "agent_release.retire")
        .expect("retrait journalisé dans A");
    assert_eq!(by_admin.actor_kind, "user");
    assert_eq!(by_admin.details["cancelled_targets"], 4);
    assert_eq!(by_admin.details["organizations"], 2);
    let audit_b = db.list_audit(&b, page()).await.expect("audit B");
    let in_b = audit_b
        .items
        .iter()
        .find(|e| e.action == "agent_release.retire")
        .expect("retrait journalisé dans B");
    assert_eq!(in_b.actor_kind, "system");
    assert_eq!(in_b.details["cancelled_targets"], 2);
    assert!(audit_b.items.iter().all(|e| e.organization_id == org_b));

    assert_not_found(
        db.retire_agent_release(&a, release.id).await,
        "second retrait",
    );
}

/// Suppression logique (ADR 0012) et réenrôlement d'une organisation à l'autre : une machine
/// retirée de B, dont le poste est réenrôlé par un jeton de A, devient une NOUVELLE machine de A.
/// L'historique de l'ancienne reste dans B, lisible par B seul ; A ne voit ni l'ancienne machine,
/// ni ses résultats, ni ses cibles ; B ne voit pas la nouvelle machine de A.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn c3_une_machine_retiree_de_b_et_reenrolee_dans_a_laisse_son_historique_a_b() {
    let db = database().await;
    let (org_a, org_b) = (random_org(), random_org());
    let (a, b) = (owner(&org_a), owner(&org_b));
    let group_a = group(&db, &a, "Siège").await;
    let group_b = group(&db, &b, "Comptabilité").await;
    let key = random_key();
    let secret_b = single_use_token(&db, &b, group_b.id).await;
    let old = db
        .enroll_agent(&secret_b, &key, &agent_info("PC-NOMADE"))
        .await
        .expect("enrôlement dans B");
    db.set_machine_status(&old.scope, old.machine.id, MachineStatus::Online, None)
        .await
        .expect("en ligne");
    let job_b = db
        .create_command_job(
            &b,
            NewCommandJob {
                shell: Shell::PowerShell,
                context: ExecContext::System,
                script: "hostname".into(),
                parameters: Vec::new(),
                script_id: None,
                timeout_secs: 60,
                max_output_bytes: 1024,
                machines: vec![old.machine.id],
            },
        )
        .await
        .expect("ordre B")
        .job;
    let now = OffsetDateTime::now_utc();
    let deployment_b = db
        .create_deployment(
            &b,
            NewDeployment {
                name: "Correctifs B".into(),
                payload: DeploymentPayload::WindowsUpdates(Vec::new()),
                targets: DeploymentTargets::Machines(vec![old.machine.id]),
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
        .expect("déploiement B");

    // Retrait dans B par la portée de A : refusé. Par B : accepté.
    assert_not_found(db.delete_machine(&a, old.machine.id).await, "retrait par A");
    db.delete_machine(&b, old.machine.id)
        .await
        .expect("retrait par B");

    let secret_a = single_use_token(&db, &a, group_a.id).await;
    let new = db
        .enroll_agent(&secret_a, &key, &agent_info("PC-NOMADE"))
        .await
        .expect("réenrôlement dans A");
    assert_ne!(new.machine.id, old.machine.id);
    assert_eq!(new.scope.org_id(), &org_a);
    let session = db
        .authenticate_agent(new.machine.agent_id)
        .await
        .expect("agent reconnu");
    assert_eq!(session.scope.org_id(), &org_a);

    // A : ni l'ancienne machine, ni l'historique de B.
    assert_not_found(db.get_machine(&a, old.machine.id).await, "ancienne machine");
    assert_not_found(
        db.get_command_result(&a, job_b.id, old.machine.id).await,
        "résultat de B",
    );
    assert_not_found(
        db.list_deployment_targets(&a, deployment_b.id, page())
            .await,
        "cibles du déploiement de B",
    );
    // Le nouvel agent, dans A, n'écrit rien sur l'ancienne machine de B.
    assert_not_found(
        db.set_machine_status(&new.scope, old.machine.id, MachineStatus::Online, None)
            .await,
        "état de l'ancienne machine",
    );

    // B : l'historique reste, sous le nom d'hôte, marqué « retirée » ; la nouvelle machine de A
    // n'apparaît pas.
    let result = db
        .get_command_result(&b, job_b.id, old.machine.id)
        .await
        .expect("historique de B");
    assert!(result.machine_deleted);
    assert_eq!(result.hostname.as_deref(), Some("PC-NOMADE"));
    let targets = db
        .list_deployment_targets(&b, deployment_b.id, page())
        .await
        .expect("cibles de B");
    assert_eq!(targets.items.len(), 1);
    assert!(targets.items.iter().all(|t| t.machine_deleted));
    let all = MachineFilter {
        include_disabled: true,
        ..MachineFilter::default()
    };
    assert!(
        db.list_machines(&b, &all, page())
            .await
            .expect("machines de B")
            .items
            .is_empty()
    );
    assert_not_found(
        db.get_machine(&b, new.machine.id).await,
        "nouvelle machine de A",
    );
}

/// Transfert d'une machine de A vers B (C4, issue #2) : ce que A attendait encore d'elle
/// (exécution, cibles de déploiement en attente ou en cours, cible de campagne) est clos dans la
/// même transaction et reste à A ; rien de A ne peut plus lui être envoyé ni servi, ni relancé. Le
/// transfert d'une machine visée par une campagne reste possible (clé étrangère de 0027).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn c3_une_machine_transferee_ne_recoit_plus_rien_de_son_ancienne_organisation() {
    const REASON: &str = "machine transférée vers une autre organisation";
    let db = database().await;
    let (org_a, org_b) = (random_org(), random_org());
    let (a, b) = (owner(&org_a), owner(&org_b));
    let group_a = group(&db, &a, "Siège").await;
    let group_b = group(&db, &b, "Filiale").await;
    let session = enrolled_machine(&db, &a, &group_a, "PC-TRANSFERT").await;
    let machine = session.machine.id;
    let now = OffsetDateTime::now_utc();

    // Paquet de A, avec son fichier.
    let package = db
        .create_package(
            &a,
            NewPackage {
                name: "Paquet Alpha".into(),
                description: String::new(),
            },
        )
        .await
        .expect("paquet A");
    let version = db
        .create_package_version(
            &a,
            package.id,
            NewPackageVersion {
                version: "1.0".into(),
                kind: PackageKind::Msi,
                install_args: Vec::new(),
                success_exit_codes: Vec::new(),
                timeout_secs: None,
                winget_id: None,
                winget_version: None,
                winget_source: None,
            },
        )
        .await
        .expect("version A");
    db.attach_package_file(
        &a,
        version.id,
        "alpha.msi",
        StoredFile {
            sha256: [0xa1; 32],
            size: 10,
        },
        1 << 30,
    )
    .await
    .expect("fichier A");

    // Déploiement en attente.
    let pending = db
        .create_deployment(&a, package_deployment(version.id, vec![machine], None), now)
        .await
        .expect("déploiement en attente");
    // Déploiement en cours, avec un jeton de téléchargement valable.
    let token_hash = [0x7e; 32];
    let running = db
        .create_deployment(&a, package_deployment(version.id, vec![machine], None), now)
        .await
        .expect("déploiement en cours");
    let claimed = db
        .claim_targets(
            &a,
            running.id,
            &[TargetClaim {
                machine_id: machine,
                download_token_hash: Some(token_hash),
            }],
            10,
            now,
            now + Duration::hours(1),
        )
        .await
        .expect("réservation");
    assert_eq!(claimed.len(), 1);
    db.artifact_grant(running.id, machine, &token_hash, now)
        .await
        .expect("téléchargement autorisé avant le transfert");
    // Déploiement terminé en échec (une seule tentative) : relançable avant le transfert.
    let failed = db
        .create_deployment(
            &a,
            NewDeployment {
                max_attempts: Some(1),
                ..package_deployment(version.id, vec![machine], None)
            },
            now,
        )
        .await
        .expect("déploiement en échec");
    db.claim_targets(
        &a,
        failed.id,
        &[TargetClaim {
            machine_id: machine,
            download_token_hash: None,
        }],
        10,
        now,
        now + Duration::hours(1),
    )
    .await
    .expect("réservation");
    assert_eq!(
        db.record_target_outcome(
            &a,
            failed.id,
            machine,
            Some(session.machine.agent_id),
            TargetOutcome::failure("échec"),
            now,
        )
        .await
        .expect("issue"),
        TargetStatus::Failed
    );
    // Exécution en attente et campagne de mise à jour.
    let job = db
        .create_command_job(
            &a,
            NewCommandJob {
                shell: Shell::PowerShell,
                context: ExecContext::System,
                script: "hostname".into(),
                parameters: Vec::new(),
                script_id: None,
                timeout_secs: 60,
                max_output_bytes: 1024,
                machines: vec![machine],
            },
        )
        .await
        .expect("ordre A")
        .job;
    let release = format!(
        "9.3.0-transfert.{}",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    );
    db.publish_agent_release(
        &a,
        NewAgentRelease {
            version: release.clone(),
            os_family: OsFamily::Windows,
            arch: Arch::X86_64,
            kind: rmm_server_core::repo::agent_updates::ReleaseKind::Binary,
            file_name: "rmm-agent.exe".into(),
            notes: String::new(),
            update_signature: None,
        },
        StoredFile {
            sha256: [0x7a; 32],
            size: 10,
        },
    )
    .await
    .expect("version publiée");
    let campaign = db
        .create_agent_update_campaign(
            &a,
            NewCampaign {
                name: "Campagne Alpha".into(),
                version: release,
                targets: CampaignTargets::Machines(vec![machine]),
                batch_size: None,
                failure_threshold_percent: None,
                rollback_after_secs: None,
                deadline_hours: None,
            },
        )
        .await
        .expect("campagne A");

    // Transfert : possible malgré la campagne.
    db.transfer_machine(&a, &b, machine, group_b.id)
        .await
        .expect("transfert d'une machine visée par une campagne");

    // Planificateur de A : plus aucun candidat, plus rien à réserver ni à servir.
    assert!(
        db.deployment_candidates(&a, pending.id)
            .await
            .expect("candidats")
            .is_empty(),
        "deployment_candidates"
    );
    assert!(
        db.claim_targets(
            &a,
            pending.id,
            &[TargetClaim {
                machine_id: machine,
                download_token_hash: None,
            }],
            10,
            now,
            now + Duration::hours(1),
        )
        .await
        .expect("réservation")
        .is_empty(),
        "claim_targets"
    );
    assert_not_found(
        db.artifact_grant(running.id, machine, &token_hash, now)
            .await,
        "artifact_grant après transfert",
    );
    assert!(
        db.campaign_candidates(&a, campaign.id)
            .await
            .expect("candidats de campagne")
            .is_empty(),
        "campaign_candidates"
    );
    // Relance par A : la cible en échec désigne une machine qui n'est plus à A.
    assert!(
        matches!(
            db.retry_deployment(&a, failed.id, None, now).await,
            Err(rmm_server_core::Error::Conflict(_))
        ),
        "retry_deployment"
    );

    // Historique de A : cibles closes, sous le motif du transfert ; l'échec reste un échec.
    for deployment in [pending.id, running.id] {
        let targets = db
            .list_deployment_targets(&a, deployment, page())
            .await
            .expect("cibles de A");
        assert_eq!(targets.items.len(), 1);
        assert_eq!(targets.items[0].status, TargetStatus::Cancelled);
        assert_eq!(targets.items[0].failure_reason.as_deref(), Some(REASON));
    }
    let targets = db
        .list_deployment_targets(&a, failed.id, page())
        .await
        .expect("cibles de A");
    assert_eq!(targets.items[0].status, TargetStatus::Failed);
    let result = db
        .get_command_result(&a, job.id, machine)
        .await
        .expect("résultat de A");
    assert_eq!(result.status, ResultStatus::Cancelled);
    assert_eq!(result.failure_reason.as_deref(), Some(REASON));
    let campaign_targets = db
        .list_agent_update_targets(&a, campaign.id)
        .await
        .expect("cibles de campagne de A");
    assert_eq!(campaign_targets.len(), 1);
    assert_eq!(campaign_targets[0].status, UpdateTargetStatus::Cancelled);
    assert_eq!(campaign_targets[0].reason.as_deref(), Some(REASON));
    // Rien de ce qu'est devenue la machine dans B.
    assert_eq!(campaign_targets[0].hostname, "");
    assert_eq!(
        db.get_agent_update_campaign(&a, campaign.id)
            .await
            .expect("campagne")
            .status,
        CampaignStatus::Completed
    );

    // B : la machine, sans rien du travail de A.
    db.get_machine(&b, machine).await.expect("machine dans B");
    assert_not_found(
        db.list_deployment_targets(&b, pending.id, page()).await,
        "cibles de A vues par B",
    );
    assert_not_found(
        db.get_command_result(&b, job.id, machine).await,
        "résultat de A vu par B",
    );

    // Fin de contrat de B, échue (issue #302) : la purge de B supprime la machine, pas
    // l'historique que A garde sur elle.
    use rmm_server_core::repo::retention::PurgeMode;
    let pool = {
        let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
        sqlx::PgPool::connect(&url).await.expect("connexion")
    };
    let before = history_on_machine(&pool, a.org_id(), machine).await;
    assert_eq!(
        before,
        vec![
            ("command_results", 1),
            ("deployment_targets", 3),
            ("agent_update_targets", 1),
        ]
    );
    sqlx::query(
        "INSERT INTO rmm.organization_contracts (organization_id, ended_at, ended_by, purge_due_at) \
         VALUES ($1, now() - interval '31 days', 'system:test', now() - interval '1 day')",
    )
    .bind(b.org_id().as_str())
    .execute(&pool)
    .await
    .expect("fin de contrat de B");

    // Une organisation résiliée ne reçoit plus de machine.
    let second = enrolled_machine(&db, &a, &group_a, "PC-TRANSFERT-2")
        .await
        .machine
        .id;
    assert!(
        matches!(
            db.transfer_machine(&a, &b, second, group_b.id).await,
            Err(rmm_server_core::Error::Conflict(_))
        ),
        "transfert vers une organisation résiliée"
    );
    db.get_machine(&a, second)
        .await
        .expect("la machine refusée reste à A");

    // Le mode test annonce exactement ce que la purge supprime, et rien de A.
    let rows_of_a = organization_rows(&pool, a.org_id()).await;
    let announced = db
        .purge_ended_organization(b.org_id(), now, PurgeMode::DryRun)
        .await
        .expect("mode test")
        .expect("B échue")
        .total();
    assert_eq!(announced, organization_rows(&pool, b.org_id()).await);
    let purged = db
        .purge_ended_organization(b.org_id(), now, PurgeMode::Apply)
        .await
        .expect("purge de B")
        .expect("B échue");
    assert_eq!(purged.total(), announced);
    assert_eq!(organization_rows(&pool, b.org_id()).await, 0);
    assert_not_found(db.get_machine(&b, machine).await, "machine de B supprimée");

    // A garde tout son historique sur la machine partie puis supprimée.
    assert_eq!(history_on_machine(&pool, a.org_id(), machine).await, before);
    assert_eq!(
        organization_rows(&pool, a.org_id()).await,
        rows_of_a,
        "rien de A n'est supprimé"
    );
    let result = db
        .get_command_result(&a, job.id, machine)
        .await
        .expect("résultat de A après la purge de B");
    assert_eq!(result.status, ResultStatus::Cancelled);
    let targets = db
        .list_deployment_targets(&a, failed.id, page())
        .await
        .expect("cibles de A après la purge de B");
    assert_eq!(targets.items.len(), 1);
    assert_eq!(targets.items[0].status, TargetStatus::Failed);
    assert_eq!(
        db.list_agent_update_targets(&a, campaign.id)
            .await
            .expect("cibles de campagne de A après la purge de B")
            .len(),
        1
    );
}

/// Lignes de toutes les tables d'organisation de `org` (`ORGANIZATION_TABLES`).
async fn organization_rows(pool: &sqlx::PgPool, org: &OrgId) -> u64 {
    let mut total = 0;
    for (table, column, _) in &rmm_server_core::repo::retention::ORGANIZATION_TABLES {
        let n: i64 = sqlx::query_scalar(&format!(
            "SELECT count(*) FROM rmm.{table} WHERE {column} = $1"
        ))
        .bind(org.as_str())
        .fetch_one(pool)
        .await
        .expect("compte");
        total += u64::try_from(n).expect("compte positif");
    }
    total
}

/// Historique de `org` sur une machine : résultats d'exécution, cibles de déploiement et de
/// campagne.
async fn history_on_machine(
    pool: &sqlx::PgPool,
    org: &OrgId,
    machine: MachineId,
) -> Vec<(&'static str, i64)> {
    let mut rows = Vec::new();
    for table in [
        "command_results",
        "deployment_targets",
        "agent_update_targets",
    ] {
        let n: i64 = sqlx::query_scalar(&format!(
            "SELECT count(*) FROM rmm.{table} WHERE organization_id = $1 AND machine_id = $2"
        ))
        .bind(org.as_str())
        .bind(machine.0)
        .fetch_one(pool)
        .await
        .expect("historique");
        rows.push((table, n));
    }
    rows
}

/// Secret d'un jeton d'enrôlement à usage unique.
async fn single_use_token(db: &Database, scope: &OrgScope, group: GroupId) -> String {
    db.create_enrollment_token(
        scope,
        NewEnrollmentToken {
            group_id: group,
            label: "jeton".into(),
            valid_for: Duration::hours(1),
            max_uses: 1,
        },
    )
    .await
    .expect("jeton")
    .1
    .expose()
    .to_owned()
}

/// Ressources du lot 5 créées dans B.
struct Lot5B {
    package: PackageId,
    version: PackageVersionId,
    window: MaintenanceWindowId,
    deployment: DeploymentId,
}

fn windows_update(id: &str) -> WindowsUpdate {
    WindowsUpdate {
        update_id: id.into(),
        revision: 1,
        title: format!("Correctif {id}"),
        kb_article_ids: vec!["5040000".into()],
        classification: Some("Security Updates".into()),
        severity: Some("Critical".into()),
        size_bytes: Some(1024),
        is_downloaded: false,
        reboot_required: true,
    }
}

fn package_deployment(
    version: PackageVersionId,
    machines: Vec<MachineId>,
    window: Option<MaintenanceWindowId>,
) -> NewDeployment {
    NewDeployment {
        name: "Déploiement".into(),
        payload: DeploymentPayload::Package(version),
        targets: DeploymentTargets::Machines(machines),
        start_at: None,
        expires_at: None,
        maintenance_window: window,
        max_concurrency: None,
        max_attempts: None,
        timeout_secs: None,
    }
}

async fn lot5_resources_of_b(db: &Database, b: &OrgScope, machine_b: MachineId) -> Lot5B {
    let now = OffsetDateTime::now_utc();
    let package = db
        .create_package(
            b,
            NewPackage {
                name: "Paquet Bravo".into(),
                description: String::new(),
            },
        )
        .await
        .expect("paquet B");
    let version = db
        .create_package_version(
            b,
            package.id,
            NewPackageVersion {
                version: "1.0".into(),
                kind: PackageKind::Msi,
                install_args: Vec::new(),
                success_exit_codes: Vec::new(),
                timeout_secs: None,
                winget_id: None,
                winget_version: None,
                winget_source: None,
            },
        )
        .await
        .expect("version B");
    db.attach_package_file(
        b,
        version.id,
        "bravo.msi",
        StoredFile {
            sha256: [0xb0; 32],
            size: 10,
        },
        1 << 30,
    )
    .await
    .expect("fichier B");
    let window = db
        .create_maintenance_window(
            b,
            NewMaintenanceWindow {
                name: "Nuit Bravo".into(),
                rule: WindowRule {
                    timezone: "Europe/Paris".into(),
                    days_mask: 0x7f,
                    start_minute: 22 * 60,
                    duration_minutes: 240,
                },
            },
        )
        .await
        .expect("fenêtre B");
    let deployment = db
        .create_deployment(
            b,
            package_deployment(version.id, vec![machine_b], Some(window.id)),
            now,
        )
        .await
        .expect("déploiement B");
    // La cible de B est réservée (`running`) : sans cela, les fonctions qui exigent une
    // installation en cours (relâche, étape, issue, échéance) échoueraient pour une autre raison
    // que le filtre d'organisation, et leurs assertions passeraient à vide.
    let claimed = db
        .claim_targets(
            b,
            deployment.id,
            &[TargetClaim {
                machine_id: machine_b,
                download_token_hash: Some(DEPLOYMENT_TOKEN_B),
            }],
            10,
            now,
            now + Duration::hours(1),
        )
        .await
        .expect("réservation B");
    assert_eq!(
        claimed.iter().map(|c| c.machine_id).collect::<Vec<_>>(),
        vec![machine_b]
    );
    db.store_pending_updates(b, machine_b, &[windows_update("upd-b")], now)
        .await
        .expect("correctifs B");
    Lot5B {
        package: package.id,
        version: version.id,
        window: window.id,
        deployment: deployment.id,
    }
}

/// `scopes` : propriétaire de A et agent de A ; `machines` : machine de A et machine de B ;
/// `agent_b` : la vraie clé de l'agent de B (seul le filtre d'organisation doit arrêter A).
async fn lot5_a_reaches_nothing_of_b(
    db: &Database,
    (a, agent_a): (&OrgScope, &OrgScope),
    (machine_a, machine_b): (MachineId, MachineId),
    (scope_b, group_b): (&OrgScope, GroupId),
    agent_b: AgentId,
    b: &Lot5B,
    covered: &mut BTreeSet<&'static str>,
) {
    let now = OffsetDateTime::now_utc();

    // --- packages
    assert_not_found(db.get_package(a, b.package).await, "get_package");
    assert_not_found(
        db.update_package(
            a,
            b.package,
            PackageUpdate {
                name: Some("piraté".into()),
                description: None,
            },
        )
        .await,
        "update_package",
    );
    assert_not_found(db.retire_package(a, b.package).await, "retire_package");
    assert!(
        db.list_packages(a, true, page())
            .await
            .expect("paquets")
            .items
            .is_empty()
    );
    let winget = NewPackageVersion {
        version: "24.08".into(),
        kind: PackageKind::Winget,
        install_args: Vec::new(),
        success_exit_codes: Vec::new(),
        timeout_secs: None,
        winget_id: Some("7zip.7zip".into()),
        winget_version: None,
        winget_source: None,
    };
    assert_not_found(
        db.create_package_version(a, b.package, winget.clone())
            .await,
        "create_package_version dans un paquet de B",
    );
    covered.insert("packages");

    // --- package_versions
    assert_not_found(
        db.get_package_version(a, b.version).await,
        "get_package_version",
    );
    assert!(
        db.list_package_versions(a, b.package, page())
            .await
            .expect("versions")
            .items
            .is_empty()
    );
    assert_not_found(
        db.attach_package_file(
            a,
            b.version,
            "pirate.msi",
            StoredFile {
                sha256: [0xa0; 32],
                size: 10,
            },
            1 << 30,
        )
        .await,
        "attach_package_file",
    );
    assert_not_found(
        db.update_package_version(
            a,
            b.version,
            PackageVersionUpdate {
                version: "6.6.6".into(),
                install_args: vec!["/pirate".into()],
                success_exit_codes: Vec::new(),
                timeout_secs: None,
                winget_id: None,
                winget_version: None,
                winget_source: None,
            },
        )
        .await,
        "update_package_version",
    );
    assert_not_found(
        db.retire_package_version(a, b.version).await,
        "retire_package_version",
    );
    assert_eq!(db.package_bytes_used(a).await.expect("quota"), 0);
    covered.insert("package_versions");

    // --- maintenance_windows
    assert_not_found(
        db.get_maintenance_window(a, b.window).await,
        "get_maintenance_window",
    );
    assert_not_found(
        db.update_maintenance_window(
            a,
            b.window,
            MaintenanceWindowUpdate {
                name: Some("piratée".into()),
                rule: None,
            },
        )
        .await,
        "update_maintenance_window",
    );
    assert_not_found(
        db.delete_maintenance_window(a, b.window).await,
        "delete_maintenance_window",
    );
    assert!(
        db.list_maintenance_windows(a, page())
            .await
            .expect("fenêtres")
            .items
            .is_empty()
    );
    covered.insert("maintenance_windows");

    // --- deployments : lecture, relance, annulation, et création à partir de ressources de B.
    let own_package = db
        .create_package(
            a,
            NewPackage {
                name: "Paquet Alpha".into(),
                description: String::new(),
            },
        )
        .await
        .expect("paquet A");
    let own_version = db
        .create_package_version(a, own_package.id, winget)
        .await
        .expect("version A");
    assert_not_found(db.get_deployment(a, b.deployment).await, "get_deployment");
    assert!(
        db.list_deployments(a, page())
            .await
            .expect("déploiements")
            .items
            .is_empty()
    );
    assert_not_found(
        db.retry_deployment(a, b.deployment, None, now).await,
        "retry_deployment",
    );
    assert_not_found(
        db.cancel_deployment(a, b.deployment, now).await,
        "cancel_deployment",
    );
    assert!(
        db.stoppable_targets(a, b.deployment)
            .await
            .expect("cibles à arrêter")
            .is_empty(),
        "stoppable_targets"
    );
    assert_not_found(
        db.create_deployment(a, package_deployment(b.version, vec![machine_a], None), now)
            .await,
        "create_deployment avec une version de B",
    );
    assert_not_found(
        db.create_deployment(
            a,
            package_deployment(own_version.id, vec![machine_a], Some(b.window)),
            now,
        )
        .await,
        "create_deployment avec une fenêtre de B",
    );
    assert_not_found(
        db.create_deployment(
            a,
            package_deployment(own_version.id, vec![machine_a, machine_b], None),
            now,
        )
        .await,
        "create_deployment sur une machine de B",
    );
    assert_not_found(
        db.create_deployment(
            a,
            NewDeployment {
                targets: DeploymentTargets::Group(group_b),
                ..package_deployment(own_version.id, Vec::new(), None)
            },
            now,
        )
        .await,
        "create_deployment sur un groupe de B",
    );
    assert_not_found(
        db.claim_targets(
            a,
            b.deployment,
            &[TargetClaim {
                machine_id: machine_b,
                download_token_hash: None,
            }],
            10,
            now,
            now + Duration::hours(1),
        )
        .await,
        "claim_targets",
    );
    // La cible de B du lot est réservée : il faut un déploiement de B encore en attente pour que
    // seul le filtre d'organisation puisse vider la liste vue de A.
    let waiting_b = db
        .create_deployment(
            scope_b,
            package_deployment(b.version, vec![machine_b], None),
            now,
        )
        .await
        .expect("déploiement de B en attente");
    assert_eq!(
        db.deployment_candidates(scope_b, waiting_b.id)
            .await
            .expect("candidats de B")
            .len(),
        1
    );
    assert!(
        db.deployment_candidates(a, waiting_b.id)
            .await
            .expect("candidats")
            .is_empty(),
        "deployment_candidates"
    );
    // Vise directement le filtre d'organisation de `expire_overdue_targets` : la cible de B est
    // `running` et son échéance est passée de loin. Sa sélection verrouillée est le seul filtre
    // (les écritures portent sur les lignes qu'elle rend) : sans lui, la cible de B serait close
    // et compterait ici (puis `lot5_b_is_intact` la trouverait close).
    assert_eq!(
        db.expire_overdue_targets(a, b.deployment, now + Duration::days(30))
            .await
            .expect("échéance"),
        0,
        "expire_overdue_targets"
    );
    assert_not_found(
        db.expire_pending_targets(a, b.deployment, &[machine_b], now + Duration::days(30))
            .await,
        "expire_pending_targets",
    );
    assert_not_found(
        db.refresh_deployment_status(a, b.deployment, now).await,
        "refresh_deployment_status",
    );
    // Dépôt des paquets (écouteur agents, sans portée) : le jeton de B ne sert ni avec un
    // déploiement de A, ni pour la machine de A.
    let own_deployment = db
        .create_deployment(
            a,
            package_deployment(own_version.id, vec![machine_a], None),
            now,
        )
        .await
        .expect("déploiement A");
    assert_not_found(
        db.artifact_grant(own_deployment.id, machine_b, &DEPLOYMENT_TOKEN_B, now)
            .await,
        "artifact_grant (jeton de B, déploiement de A)",
    );
    assert_not_found(
        db.artifact_grant(b.deployment, machine_a, &DEPLOYMENT_TOKEN_B, now)
            .await,
        "artifact_grant (jeton de B, machine de A)",
    );
    covered.insert("deployments");

    // --- deployment_targets (opérateur, et agent de A qui rapporterait pour B)
    assert_not_found(
        db.list_deployment_targets(a, b.deployment, page()).await,
        "list_deployment_targets",
    );
    assert_not_found(
        db.get_deployment_target(a, b.deployment, machine_b).await,
        "get_deployment_target",
    );
    for scope in [a, agent_a] {
        assert_not_found(
            db.release_target(scope, b.deployment, machine_b, "x", now)
                .await,
            "release_target",
        );
        assert_not_found(
            db.record_target_stage(scope, b.deployment, machine_b, agent_b, "installing")
                .await,
            "record_target_stage",
        );
        assert_not_found(
            db.record_stop_too_late(scope, b.deployment, machine_b, agent_b, now)
                .await,
            "record_stop_too_late",
        );
        assert_not_found(
            db.record_target_outcome(
                scope,
                b.deployment,
                machine_b,
                None,
                TargetOutcome::failure("piraté"),
                now,
            )
            .await,
            "record_target_outcome",
        );
        // Le résultat d'agent enregistré par la passerelle, avec la vraie clé de l'agent de B :
        // seul le filtre d'organisation l'arrête.
        let result = AgentMessage::PackageResult(PackageResult {
            deployment_id: b.deployment,
            status: InstallStatus::Succeeded {
                reboot_required: false,
            },
            exit_code: Some(0),
            started_at: now,
            duration_ms: 1,
            log_tail: "piraté".into(),
            attempt: None,
        });
        assert_eq!(
            db.record_agent_deployment_message(scope, machine_b, agent_b, &result, now)
                .await
                .expect("résultat d'agent"),
            None,
            "record_agent_deployment_message"
        );
    }
    covered.insert("deployment_targets");

    // --- deployment_events
    assert_not_found(
        db.list_deployment_events(a, b.deployment, page()).await,
        "list_deployment_events",
    );
    covered.insert("deployment_events");

    // --- machine_pending_updates
    assert_not_found(db.pending_updates(a, machine_b).await, "pending_updates");
    assert_not_found(
        db.store_pending_updates(a, machine_b, &[windows_update("pirate")], now)
            .await,
        "store_pending_updates",
    );
    // Le relevé tardif enregistré par la passerelle porte la portée de l'agent : ni la machine
    // d'une autre organisation, ni (garde de l'agent) une machine que cet agent ne tient pas.
    assert_not_found(
        db.store_pending_updates(agent_a, machine_b, &[windows_update("pirate")], now)
            .await,
        "store_pending_updates (agent)",
    );
    let impostor = OrgScope::for_agent(a.org_id().clone(), agent_b);
    assert_not_found(
        db.store_pending_updates(&impostor, machine_a, &[windows_update("pirate")], now)
            .await,
        "store_pending_updates (autre agent)",
    );
    assert_not_found(
        db.store_late_pending_updates(agent_a, machine_b, &[windows_update("pirate")], now)
            .await,
        "store_late_pending_updates",
    );
    // La machine de B a un relevé (« upd-b ») : A n'en apprend rien, pas même qu'il existe.
    assert_eq!(
        db.pending_update_ids(a, machine_b).await.expect("ids"),
        None
    );
    db.remove_pending_updates(a, machine_b, &["upd-b".to_owned()])
        .await
        .expect("suppression sans effet");
    covered.insert("machine_pending_updates");
}

/// Relevé quotidien des correctifs (#346, colonnes de `machines`) : la portée de A ne réserve, ne
/// relâche, ne met en échec ni ne voit le relevé d'une machine de B.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn c3_le_releve_quotidien_des_correctifs_de_b_echappe_a_a() {
    let db = database().await;
    let (org_a, org_b) = (random_org(), random_org());
    let (a, b) = (owner(&org_a), owner(&org_b));
    let group_b = group(&db, &b, "Comptabilité").await;
    let machine_b = enrolled_machine(&db, &b, &group_b, "PC-B").await.machine.id;
    db.set_machine_connected(&b, machine_b, "0.11.1", &[AgentCapability::WindowsUpdate])
        .await
        .expect("connexion B");
    let now = OffsetDateTime::now_utc();
    let is_due = async || {
        db.scheduler_due_update_scans(now)
            .await
            .expect("échéances")
            .into_iter()
            .find(|due| due.machine == machine_b)
            .map(|due| due.org)
    };
    assert_eq!(
        is_due().await,
        Some(org_b.clone()),
        "rendue avec son organisation"
    );

    let request = RequestId::new_random();
    assert!(
        !db.claim_update_scan(&a, machine_b, request, now)
            .await
            .expect("réservation par A")
    );
    assert!(
        !db.fail_update_scan(&a, machine_b, request, "agent", now)
            .await
            .expect("échec par A")
    );
    assert_not_found(
        db.reserve_manual_update_scan(&a, machine_b, request, now)
            .await,
        "reserve_manual_update_scan",
    );
    assert_eq!(is_due().await, Some(org_b.clone()));

    assert!(
        db.claim_update_scan(&b, machine_b, request, now)
            .await
            .expect("réservation par B")
    );
    db.release_update_scan(&a, machine_b, request)
        .await
        .expect("relâche sans effet");
    let updates_b = db
        .create_deployment(
            &b,
            NewDeployment {
                payload: DeploymentPayload::WindowsUpdates(vec!["upd-b".into()]),
                targets: DeploymentTargets::Machines(vec![machine_b]),
                ..package_deployment(PackageVersionId(uuid::Uuid::new_v4()), Vec::new(), None)
            },
            now,
        )
        .await
        .expect("déploiement de correctifs B");
    assert!(
        !db.drop_outdated_update_scan(&a, machine_b, updates_b.id)
            .await
            .expect("oubli sans effet")
    );
    // Ni A, ni un autre agent de B : la demande n'est lue que par l'agent de cette machine.
    let impostor = OrgScope::for_agent(org_b.clone(), AgentId::from_public_key(&random_key()));
    for scope in [&a, &impostor] {
        assert_eq!(
            db.update_scan_requested_at(scope, machine_b, request)
                .await
                .expect("demande"),
            None
        );
    }
    assert!(
        !db.fail_update_scan(&a, machine_b, request, "agent", now)
            .await
            .expect("échec par A")
    );
    assert!(
        db.machines_scanning_updates(&a)
            .await
            .expect("relevés de A")
            .is_empty()
    );
    assert!(
        db.machines_scanning_updates(&b)
            .await
            .expect("relevés de B")
            .contains(&machine_b),
        "la demande de B est intacte"
    );
    assert_eq!(
        db.pending_updates(&b, machine_b)
            .await
            .expect("correctifs de B")
            .last_failure,
        None
    );
    db.release_update_scan(&b, machine_b, request)
        .await
        .expect("relâche par B");
}

async fn lot5_b_is_intact(db: &Database, b: &OrgScope, machine_b: MachineId, res: &Lot5B) {
    let package = db.get_package(b, res.package).await.expect("paquet B");
    assert_eq!(package.name, "Paquet Bravo");
    assert!(package.retired_at.is_none());
    let version = db
        .get_package_version(b, res.version)
        .await
        .expect("version B");
    assert!(version.is_ready());
    assert_eq!(version.file.expect("fichier").sha256, [0xb0; 32]);
    assert_eq!(
        db.get_maintenance_window(b, res.window)
            .await
            .expect("fenêtre B")
            .name,
        "Nuit Bravo"
    );
    let deployment = db
        .get_deployment(b, res.deployment)
        .await
        .expect("déploiement B");
    assert!(deployment.status.is_active());
    assert_eq!(deployment.counts.running, 1);
    // La cible réservée de B est intacte : ni relâchée, ni avancée, ni close, ni échue.
    let target = db
        .get_deployment_target(b, res.deployment, machine_b)
        .await
        .expect("cible B");
    assert_eq!(target.status, TargetStatus::Running);
    assert_eq!(target.attempts, 1);
    assert!(target.stage.is_none());
    assert!(target.failure_reason.is_none());
    // Témoin du dépôt des paquets : le jeton de B sert toujours, pour B.
    let grant = db
        .artifact_grant(
            res.deployment,
            machine_b,
            &DEPLOYMENT_TOKEN_B,
            OffsetDateTime::now_utc(),
        )
        .await
        .expect("téléchargement de B intact");
    assert_eq!(&grant.org, b.org_id());
    let updates = db
        .pending_updates(b, machine_b)
        .await
        .expect("correctifs B");
    assert_eq!(updates.updates.len(), 1);
    assert!(
        !db.list_deployment_events(b, res.deployment, page())
            .await
            .expect("journal B")
            .items
            .is_empty()
    );
}

/// Campagne de mise à jour dans B, sur sa machine (Windows x86_64, agent 0.1.0), vers une version
/// publiée pour l'occasion (nom unique : le catalogue est partagé par les tests).
async fn agent_update_campaign_of_b(
    db: &Database,
    b: &OrgScope,
    machine_b: MachineId,
) -> (UpdateCampaignId, String) {
    let version = format!(
        "9.0.0-c3.{}",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    );
    db.publish_agent_release(
        b,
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
            sha256: [0xc3; 32],
            size: 10,
        },
    )
    .await
    .expect("version publiée");
    let campaign = db
        .create_agent_update_campaign(
            b,
            NewCampaign {
                name: "Campagne Bravo".into(),
                version: version.clone(),
                targets: CampaignTargets::Machines(vec![machine_b]),
                batch_size: None,
                failure_threshold_percent: None,
                rollback_after_secs: None,
                deadline_hours: None,
            },
        )
        .await
        .expect("campagne B");
    // La cible de B est en vol, avec un vrai jeton : sans cela, les rapports d'agent et le
    // téléchargement refusés à A le seraient pour une autre raison que le filtre d'organisation.
    let system_b = OrgScope::system_for(b.org_id().clone(), "c3");
    let now = OffsetDateTime::now_utc();
    let claimed = db
        .claim_update_targets(
            &system_b,
            campaign.id,
            &[(machine_b, CAMPAIGN_TOKEN_B)],
            now,
            now + Duration::hours(1),
        )
        .await
        .expect("réservation B");
    assert_eq!(claimed.len(), 1);
    (campaign.id, version)
}

/// Jeton de téléchargement (haché) de la cible de campagne de B.
const CAMPAIGN_TOKEN_B: [u8; 32] = [0xb8; 32];
/// Jeton de téléchargement (haché) de la cible de déploiement de B.
const DEPLOYMENT_TOKEN_B: [u8; 32] = [0xb7; 32];

/// Avec la portée de A (propriétaire, agent, système du planificateur), aucune lecture, liste,
/// écriture ni réservation n'atteint la campagne de B ou ses cibles.
async fn agent_updates_a_reach_nothing_of_b(
    db: &Database,
    (a, agent_a): (&OrgScope, &OrgScope),
    (machine_a, machine_b): (MachineId, MachineId),
    (b, group_b): (&OrgScope, GroupId),
    (campaign_b, version_b): (UpdateCampaignId, &str),
    covered: &mut BTreeSet<&'static str>,
) {
    let now = OffsetDateTime::now_utc();
    let system_a = OrgScope::system_for(a.org_id().clone(), "c3");

    // --- agent_update_campaigns
    assert_not_found(
        db.get_agent_update_campaign(a, campaign_b).await,
        "get_agent_update_campaign",
    );
    assert_not_found(
        db.cancel_agent_update_campaign(a, campaign_b).await,
        "cancel_agent_update_campaign",
    );
    assert_not_found(
        db.evaluate_campaign(&system_a, campaign_b, now).await,
        "evaluate_campaign",
    );
    let listed = db
        .list_agent_update_campaigns(a, page())
        .await
        .expect("campagnes A");
    assert!(listed.items.iter().all(|c| c.id != campaign_b));
    // Une campagne de A ne peut pas viser la machine de B (la version, elle, est de l'instance).
    assert_not_found(
        db.create_agent_update_campaign(
            a,
            NewCampaign {
                name: "pirate".into(),
                version: version_b.to_owned(),
                targets: CampaignTargets::Machines(vec![machine_a, machine_b]),
                batch_size: None,
                failure_threshold_percent: None,
                rollback_after_secs: None,
                deadline_hours: None,
            },
        )
        .await,
        "create_agent_update_campaign (machine de B)",
    );
    let campaigns_of_b = db
        .list_agent_update_campaigns(b, page())
        .await
        .expect("campagnes B")
        .items
        .len();
    assert_not_found(
        db.create_agent_update_campaign(
            a,
            NewCampaign {
                name: "pirate".into(),
                version: version_b.to_owned(),
                targets: CampaignTargets::Group(group_b),
                batch_size: None,
                failure_threshold_percent: None,
                rollback_after_secs: None,
                deadline_hours: None,
            },
        )
        .await,
        "create_agent_update_campaign (groupe de B)",
    );
    assert_eq!(
        db.list_agent_update_campaigns(b, page())
            .await
            .expect("campagnes B")
            .items
            .len(),
        campaigns_of_b
    );
    covered.insert("agent_update_campaigns");

    // --- agent_update_targets
    assert_not_found(
        db.list_agent_update_targets(a, campaign_b).await,
        "list_agent_update_targets",
    );
    // La cible de B de `campaign_b` est réservée : il faut une cible de B encore en attente pour
    // que seul le filtre d'organisation puisse vider la liste vue de A.
    let other_b = enrolled_machine(
        db,
        b,
        &db.get_group(b, group_b).await.expect("groupe B"),
        "PC-B-2",
    )
    .await
    .machine
    .id;
    let waiting_b = db
        .create_agent_update_campaign(
            b,
            NewCampaign {
                name: "Campagne Bravo en attente".into(),
                version: version_b.to_owned(),
                targets: CampaignTargets::Machines(vec![other_b]),
                batch_size: None,
                failure_threshold_percent: None,
                rollback_after_secs: None,
                deadline_hours: None,
            },
        )
        .await
        .expect("campagne B en attente");
    let system_b = OrgScope::system_for(b.org_id().clone(), "c3");
    assert_eq!(
        db.campaign_candidates(&system_b, waiting_b.id)
            .await
            .expect("candidats de B")
            .len(),
        1
    );
    assert!(
        db.campaign_candidates(&system_a, waiting_b.id)
            .await
            .expect("candidats")
            .is_empty(),
        "campaign_candidates"
    );
    assert_not_found(
        db.claim_update_targets(&system_a, campaign_b, &[(machine_b, [7; 32])], now, now)
            .await,
        "claim_update_targets",
    );
    db.release_update_target(&system_a, campaign_b, machine_b)
        .await
        .expect("remise en attente sans effet");
    assert_eq!(
        db.close_campaign_targets(&system_a, campaign_b, now, now + Duration::days(1))
            .await
            .expect("clôture sans effet"),
        0
    );
    // L'agent de A qui rapporterait pour la machine de B ne change rien.
    let downloading = UpdateStatus {
        version: version_b.to_owned(),
        state: UpdateState::Downloading,
    };
    assert!(
        !db.record_agent_update_status(agent_a, machine_b, &downloading, now)
            .await
            .expect("état")
    );
    let failure = AgentError {
        code: AgentErrorCode::Internal,
        message: "piraté".into(),
    };
    assert!(
        !db.record_agent_update_error(agent_a, machine_b, version_b, &failure, now)
            .await
            .expect("erreur d'agent"),
        "record_agent_update_error"
    );
    assert_not_found(
        db.release_grant(campaign_b, machine_b, &[7; 32], now).await,
        "release_grant (jeton inconnu)",
    );
    assert_not_found(
        db.release_grant(campaign_b, machine_a, &CAMPAIGN_TOKEN_B, now)
            .await,
        "release_grant (jeton de B, machine de A)",
    );
    covered.insert("agent_update_targets");
}

/// Tâches planifiées (issue #98) : une tâche de B, et le passage en attente qu'elle a créé, sont
/// introuvables pour A, qui ne peut pas non plus planifier avec le script, le groupe, la fenêtre ou
/// une machine de B, ni déclencher, envoyer, clore ou annuler un passage de B.
#[allow(clippy::too_many_arguments)]
async fn scheduled_tasks_a_reach_nothing_of_b(
    db: &Database,
    (a, b): (&OrgScope, &OrgScope),
    (group_a, group_b): (GroupId, GroupId),
    (machine_a, machine_b): (MachineId, MachineId),
    script_b: rmm_server_core::ScriptId,
    window_b: MaintenanceWindowId,
    covered: &mut BTreeSet<&'static str>,
) {
    let created = OffsetDateTime::now_utc();
    let script_a = db
        .create_script(
            a,
            NewScript {
                name: "Contrôle A".into(),
                description: String::new(),
                shell: Shell::PowerShell,
                body: "Get-Date".into(),
                parameters: Vec::new(),
            },
        )
        .await
        .expect("script A");
    let request = |script, targets, window| NewScheduledTask {
        name: "Contrôle quotidien".into(),
        script_id: script,
        targets,
        context: ExecContext::System,
        cron: "0 3 * * *".into(),
        timezone: "Europe/Paris".into(),
        catchup_minutes: 7 * 24 * 60,
        timeout_secs: 600,
        maintenance_window_id: window,
        enabled: true,
    };
    // Tâche de B sur la machine de B (hors ligne) : son passage reste en attente.
    let task_b = db
        .create_scheduled_task(
            b,
            request(script_b, ScheduledTargets::Machines(vec![machine_b]), None),
            created,
        )
        .await
        .expect("tâche B");
    let occurrence = task_b.next_run_at.expect("prochain passage");
    let system_b = OrgScope::system_for(b.org_id().clone(), "test");
    let Some(FireOutcome::Fired { job_id: job_b, .. }) = db
        .fire_scheduled_task(&system_b, task_b.id, occurrence)
        .await
        .expect("passage B")
    else {
        panic!("le passage de B devait créer une exécution");
    };

    // Lecture, liste, modification, suppression par A.
    assert_not_found(
        db.get_scheduled_task(a, task_b.id).await,
        "get_scheduled_task",
    );
    assert!(
        db.list_scheduled_tasks(a, page())
            .await
            .expect("tâches")
            .items
            .is_empty()
    );
    assert_not_found(
        db.update_scheduled_task(
            a,
            task_b.id,
            ScheduledTaskUpdate {
                cron: Some("*/5 * * * *".into()),
                ..ScheduledTaskUpdate::default()
            },
            created,
        )
        .await,
        "update_scheduled_task",
    );
    assert_not_found(
        db.delete_scheduled_task(a, task_b.id).await,
        "delete_scheduled_task",
    );
    assert!(
        db.list_command_jobs_filtered(a, None, Some(task_b.id), page())
            .await
            .expect("passages")
            .items
            .is_empty()
    );

    // Planifier avec une ressource de B.
    let mine = ScheduledTargets::Machines(vec![machine_a]);
    for (what, attempt) in [
        ("script de B", request(script_b, mine.clone(), None)),
        (
            "groupe de B",
            request(script_a.id, ScheduledTargets::Group(group_b), None),
        ),
        (
            "machine de B",
            request(
                script_a.id,
                ScheduledTargets::Machines(vec![machine_a, machine_b]),
                None,
            ),
        ),
        (
            "fenêtre de B",
            request(
                script_a.id,
                ScheduledTargets::Group(group_a),
                Some(window_b),
            ),
        ),
    ] {
        assert_not_found(
            db.create_scheduled_task(a, attempt, created).await,
            &format!("create_scheduled_task avec un(e) {what}"),
        );
    }

    // Modifier sa propre tâche avec une ressource de B : introuvable, et la tâche ne change pas.
    let task_a = db
        .create_scheduled_task(a, request(script_a.id, mine.clone(), None), created)
        .await
        .expect("tâche A");
    let before = db.get_scheduled_task(a, task_a.id).await.expect("tâche A");
    for (what, update) in [
        (
            "script de B",
            ScheduledTaskUpdate {
                script_id: Some(script_b),
                ..ScheduledTaskUpdate::default()
            },
        ),
        (
            "groupe de B",
            ScheduledTaskUpdate {
                targets: Some(ScheduledTargets::Group(group_b)),
                ..ScheduledTaskUpdate::default()
            },
        ),
        (
            "machine de B",
            ScheduledTaskUpdate {
                targets: Some(ScheduledTargets::Machines(vec![machine_a, machine_b])),
                ..ScheduledTaskUpdate::default()
            },
        ),
        (
            "fenêtre de B",
            ScheduledTaskUpdate {
                maintenance_window_id: Some(Some(window_b)),
                ..ScheduledTaskUpdate::default()
            },
        ),
    ] {
        assert_not_found(
            db.update_scheduled_task(a, task_a.id, update, created)
                .await,
            &format!("update_scheduled_task avec un(e) {what}"),
        );
        assert_eq!(
            db.get_scheduled_task(a, task_a.id).await.expect("tâche A"),
            before,
            "tâche A modifiée ({what})"
        );
    }

    // Le planificateur dans la portée de A ne touche rien de B.
    let system_a = OrgScope::system_for(a.org_id().clone(), "test");
    let later = occurrence + Duration::days(30);
    assert_eq!(
        db.fire_scheduled_task(&system_a, task_b.id, later)
            .await
            .expect("passage"),
        None,
        "fire_scheduled_task"
    );
    assert!(
        db.queued_commands(&system_a, occurrence)
            .await
            .expect("attentes")
            .iter()
            .all(|q| q.job_id != job_b),
        "queued_commands"
    );
    assert!(
        db.job_queued_commands(a, job_b)
            .await
            .expect("attentes de l'exécution")
            .is_empty(),
        "job_queued_commands"
    );
    assert!(
        !db.claim_queued_command(&system_a, job_b, machine_b, occurrence)
            .await
            .expect("réservation"),
        "claim_queued_command"
    );
    assert!(
        !db.fail_queued_command_unsupported(&system_a, job_b, machine_b, occurrence)
            .await
            .expect("échec pour agent trop ancien"),
        "fail_queued_command_unsupported"
    );
    // La remise en attente n'agit que sur un passage réservé : B réserve le sien d'abord.
    assert!(
        db.claim_queued_command(&system_b, job_b, machine_b, occurrence)
            .await
            .expect("réservation par B")
    );
    db.requeue_command(&system_a, job_b, machine_b)
        .await
        .expect("remise en attente sans effet");
    assert_eq!(
        db.get_command_result(b, job_b, machine_b)
            .await
            .expect("passage réservé de B")
            .status,
        ResultStatus::Pending,
        "requeue_command"
    );
    db.requeue_command(&system_b, job_b, machine_b)
        .await
        .expect("remise en attente par B");
    assert_eq!(
        db.expire_queued_commands(&system_a, later)
            .await
            .expect("échéance"),
        0,
        "expire_queued_commands"
    );
    assert_eq!(
        db.cancel_queued_commands(a, job_b)
            .await
            .expect("annulation"),
        0,
        "cancel_queued_commands"
    );

    // B est intact : la tâche, son prochain passage, son attente.
    let task = db.get_scheduled_task(b, task_b.id).await.expect("tâche B");
    assert_eq!(task.cron, "0 3 * * *");
    assert!(task.next_run_at.is_some_and(|next| next > occurrence));
    assert_eq!(
        db.get_command_result(b, job_b, machine_b)
            .await
            .expect("attente B")
            .status,
        ResultStatus::Queued
    );
    assert!(
        db.queued_commands(&system_b, occurrence)
            .await
            .expect("attentes B")
            .iter()
            .any(|q| q.job_id == job_b && q.machine_id == machine_b)
    );
    assert!(
        db.job_queued_commands(b, job_b)
            .await
            .expect("attentes de l'exécution B")
            .iter()
            .any(|q| q.machine_id == machine_b)
    );
    covered.insert("scheduled_tasks");
}

/// Usage facturable de B (ADR 0035) : ni son inscription au relevé, ni son historique, ni son compte
/// courant ne se lisent avec la portée de A.
async fn billing_usage_of_b_is_unreachable(db: &Database, (a, b): (&OrgScope, &OrgScope)) {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = sqlx::PgPool::connect(&url).await.expect("connexion");
    let day = time::macros::date!(2026 - 12 - 01);
    sqlx::query(
        "INSERT INTO rmm.organization_billing (organization_id, status, updated_by) \
         VALUES ($1, 'active', 'system:test')",
    )
    .bind(b.org_id().as_str())
    .execute(&pool)
    .await
    .expect("facturation de B");
    sqlx::query(
        "INSERT INTO rmm.device_usage_daily (organization_id, day, devices, by_os) \
         VALUES ($1, $2, 7, '{\"windows\": 7}')",
    )
    .bind(b.org_id().as_str())
    .bind(day)
    .execute(&pool)
    .await
    .expect("relevé de B");

    assert!(db.device_usage_tracked(b).await.expect("B"));
    assert!(!db.device_usage_tracked(a).await.expect("A"));
    assert!(
        db.device_usage_history(a, day, day)
            .await
            .expect("historique de A")
            .is_empty(),
        "A lit le relevé de B"
    );
    assert_eq!(
        db.device_usage_history(b, day, day)
            .await
            .expect("historique de B")
            .len(),
        1
    );
    // Le compte courant de A ne bouge pas quand B gagne une machine.
    let before = db.billable_devices(a).await.expect("A");
    let group_b = group(db, b, "Facturation").await;
    let added = enrolled_machine(db, b, &group_b, "PC-B-FACTURE").await;
    assert_eq!(db.billable_devices(a).await.expect("A"), before);
    db.delete_machine(b, added.machine.id)
        .await
        .expect("machine retirée");
}

/// Fin de contrat de B (échéance passée), puis passage de la purge : A reste ouverte et intacte.
async fn contract_end_of_b_spares_a(
    db: &Database,
    (a, b): (&OrgScope, &OrgScope),
    (machine_a, machine_b): (MachineId, MachineId),
) {
    use rmm_server_core::repo::retention::PurgeMode;

    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = sqlx::PgPool::connect(&url).await.expect("connexion");
    sqlx::query(
        "INSERT INTO rmm.organization_contracts (organization_id, ended_at, ended_by, purge_due_at) \
         VALUES ($1, now() - interval '31 days', 'system:test', now() - interval '1 day')",
    )
    .bind(b.org_id().as_str())
    .execute(&pool)
    .await
    .expect("fin de contrat de B");
    assert!(db.organization_closed(b.org_id()).await.expect("B"));
    assert!(!db.organization_closed(a.org_id()).await.expect("A"));
    let now = OffsetDateTime::now_utc();
    assert_eq!(
        db.purge_ended_organization(a.org_id(), now, PurgeMode::Apply)
            .await
            .expect("A"),
        None,
        "A n'est pas résiliée : rien n'est supprimé"
    );
    let audit_a_before = db.list_audit(a, page()).await.expect("audit A").items.len();
    let purged = db
        .purge_ended_organization(b.org_id(), now, PurgeMode::Apply)
        .await
        .expect("purge de B")
        .expect("B échue");
    assert!(purged.counts.get("machines").copied().unwrap_or(0) >= 1);
    for table in ["organization_billing", "device_usage_daily"] {
        assert_eq!(purged.counts.get(table).copied(), Some(1), "{table} de B");
    }
    assert!(!db.device_usage_tracked(b).await.expect("facturation de B"));

    db.get_machine(a, machine_a)
        .await
        .expect("machine de A intacte");
    assert_eq!(
        db.list_audit(a, page()).await.expect("audit A").items.len(),
        audit_a_before,
        "l'audit de A n'est pas touché"
    );
    assert_not_found(db.get_machine(b, machine_b).await, "machine de B supprimée");
    assert!(
        db.list_audit(b, page())
            .await
            .expect("audit B")
            .items
            .is_empty()
    );
    let contract = db
        .organization_contract(b.org_id())
        .await
        .expect("fin de contrat")
        .expect("la trace de la résiliation reste");
    assert!(contract.data_purged_at.is_some());
}
