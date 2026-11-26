//! Test d'étanchéité C3 (CDC §7.5, S7, lot 1 critère 1), exécuté à chaque CI (job `rust-db`).
//!
//! Deux organisations A et B ; une ressource de **chaque type** dans B. Avec la portée de A, par
//! identifiant direct, chaque lecture, liste, mise à jour et suppression échoue (`NotFound`, jamais
//! `Forbidden`) ou ne voit rien. Le méta-test refuse toute table du schéma `rmm` qui porte une
//! colonne `organization_id` sans figurer ici : ajouter une ressource oblige à l'ajouter au test.

mod common;

use std::collections::BTreeSet;
use std::net::IpAddr;

use common::*;
use rmm_protocol::command::{CommandFinished, CommandStatus, ExecContext, OutputStream, Shell};
use rmm_server_core::ip::IpDecision;
use rmm_server_core::repo::commands::NewCommandJob;
use rmm_server_core::repo::enrollment::NewEnrollmentToken;
use rmm_server_core::repo::groups::{ConsentMode, GroupUpdate};
use rmm_server_core::repo::ip_allowlist::{IpEntryUpdate, NewIpEntry};
use rmm_server_core::repo::machines::{MachineFilter, MachineStatus};
use rmm_server_core::repo::scripts::{NewScript, ScriptUpdate};
use rmm_server_core::{AuditEvent, OrgRole, PageRequest};
use time::{Duration, OffsetDateTime};

/// Tables couvertes par le test C3. Le méta-test exige que ce soit exactement les tables du schéma
/// `rmm` qui portent `organization_id`.
const C3_TABLES: [&str; 10] = [
    "audit_log",
    "command_jobs",
    "command_results",
    "enrollment_tokens",
    "ip_allowlist_entries",
    "machine_groups",
    "machine_inventories",
    "machine_software",
    "machines",
    "scripts",
];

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
    }
    covered.insert("command_results");

    // --- ip_allowlist_entries
    assert_not_found(db.get_ip_entry(&a, ip_b.id).await, "get_ip_entry");
    assert_not_found(
        db.update_ip_entry(
            &a,
            ip_b.id,
            IpEntryUpdate {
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
    ];
    assert!(
        audit_a
            .items
            .iter()
            .all(|e| e.target_id.as_ref().is_none_or(|t| !b_targets.contains(t))),
        "une entrée d'audit de A cite une ressource de B"
    );
    covered.insert("audit_log");

    // --- B est intact : aucune tentative de A ne l'a modifié.
    let group = db.get_group(&b, group_b.id).await.expect("groupe B");
    assert_eq!(group.name, "Comptabilité");
    assert_eq!(group.consent_mode, ConsentMode::Prompt);
    let machine = db.get_machine(&b, machine_b).await.expect("machine B");
    assert_eq!(machine.group_id, group_b.id);
    assert_eq!(machine.status, MachineStatus::Online);
    assert!(machine.disabled_at.is_none());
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

    // Un utilisateur de A, quel que soit son rôle, n'a pas plus d'accès : le cloisonnement ne dépend
    // pas des droits.
    let admin_a = user_scope(&org_a, OrgRole::Admin);
    assert_not_found(
        db.get_machine(&admin_a, machine_b).await,
        "get_machine (admin de A)",
    );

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
    // Et aucune table du schéma n'échappe au cloisonnement.
    let all = db.schema_tables().await.expect("pg_tables");
    assert_eq!(
        all, scoped,
        "une table du schéma rmm n'a pas de colonne organization_id"
    );
}
