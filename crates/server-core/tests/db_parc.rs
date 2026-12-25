//! Comportement des dépôts contre une vraie base (job `rust-db`).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::net::IpAddr;
use std::time::Instant;

use common::*;
use rmm_protocol::command::{CommandFinished, CommandStatus, ExecContext, OutputStream, Shell};
use rmm_server_core::ip::IpDecision;
use rmm_server_core::repo::commands::{NewCommandJob, ResultCounts, ResultStatus};
use rmm_server_core::repo::enrollment::NewEnrollmentToken;
use rmm_server_core::repo::groups::ConsentMode;
use rmm_server_core::repo::inventory::SoftwareNameMatch;
use rmm_server_core::repo::ip_allowlist::{IpEntryUpdate, NewIpEntry};
use rmm_server_core::repo::machines::{MachineFilter, MachineStatus};
use rmm_server_core::{AuditEvent, Error, OrgScope, Outcome, PageRequest};
use time::{Duration, OffsetDateTime};

fn token_request(
    group: rmm_server_core::GroupId,
    max_uses: u32,
    valid_for: Duration,
) -> NewEnrollmentToken {
    NewEnrollmentToken {
        group_id: group,
        label: "jeton de test".into(),
        valid_for,
        max_uses,
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn s5_jeton_expire_revoque_ou_epuise_refuse() {
    let db = database().await;
    let scope = owner(&random_org());
    let g = group(&db, &scope, "Postes").await;

    // Épuisé : un usage, deux enrôlements.
    let (token, secret) = db
        .create_enrollment_token(&scope, token_request(g.id, 1, Duration::hours(1)))
        .await
        .expect("jeton");
    db.enroll_agent(secret.expose(), &random_key(), &agent_info("PC-1"))
        .await
        .expect("premier usage");
    assert!(matches!(
        db.enroll_agent(secret.expose(), &random_key(), &agent_info("PC-2"))
            .await,
        Err(Error::EnrollmentRefused)
    ));
    assert_eq!(
        db.get_enrollment_token(&scope, token.id)
            .await
            .expect("jeton")
            .use_count,
        1
    );

    // Révoqué.
    let (token, secret) = db
        .create_enrollment_token(&scope, token_request(g.id, 10, Duration::hours(1)))
        .await
        .expect("jeton");
    db.revoke_enrollment_token(&scope, token.id)
        .await
        .expect("révocation");
    assert!(matches!(
        db.enroll_agent(secret.expose(), &random_key(), &agent_info("PC-3"))
            .await,
        Err(Error::EnrollmentRefused)
    ));

    // Expiré.
    let (_, secret) = db
        .create_enrollment_token(&scope, token_request(g.id, 10, Duration::seconds(1)))
        .await
        .expect("jeton");
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    assert!(matches!(
        db.enroll_agent(secret.expose(), &random_key(), &agent_info("PC-4"))
            .await,
        Err(Error::EnrollmentRefused)
    ));

    // Inconnu.
    assert!(matches!(
        db.enroll_agent("rmm_enr_inconnu", &random_key(), &agent_info("PC-5"))
            .await,
        Err(Error::EnrollmentRefused)
    ));

    // Bornes de création.
    for bad in [
        token_request(g.id, 0, Duration::hours(1)),
        token_request(g.id, 1, Duration::days(31)),
        token_request(g.id, 1, Duration::ZERO),
    ] {
        assert!(matches!(
            db.create_enrollment_token(&scope, bad).await,
            Err(Error::Invalid(_))
        ));
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_consommation_d_un_jeton_est_atomique() {
    let db = database().await;
    let scope = owner(&random_org());
    let g = group(&db, &scope, "Postes").await;
    let (token, secret) = db
        .create_enrollment_token(&scope, token_request(g.id, 3, Duration::hours(1)))
        .await
        .expect("jeton");
    let mut tasks = Vec::new();
    for i in 0..12 {
        let db = db.clone();
        let secret = secret.expose().to_owned();
        tasks.push(tokio::spawn(async move {
            db.enroll_agent(&secret, &random_key(), &agent_info(&format!("PC-{i}")))
                .await
        }));
    }
    let mut ok = 0;
    for task in tasks {
        match task.await.expect("tâche") {
            Ok(_) => ok += 1,
            Err(Error::EnrollmentRefused) => {}
            Err(other) => panic!("erreur inattendue : {other:?}"),
        }
    }
    assert_eq!(ok, 3, "exactement max_uses enrôlements réussis");
    assert_eq!(
        db.get_enrollment_token(&scope, token.id)
            .await
            .expect("jeton")
            .use_count,
        3
    );
}

/// Deux organisations consomment leur jeton en même temps : chacune garde son plafond, et chaque
/// machine rejoint l'organisation et le groupe du jeton présenté, jamais ceux de l'autre.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn des_enrolements_concurrents_restent_dans_l_organisation_de_leur_jeton() {
    let db = database().await;
    let mut tenants = Vec::new();
    for prefix in ["A", "B"] {
        let scope = owner(&random_org());
        let g = group(&db, &scope, "Postes").await;
        let (token, secret) = db
            .create_enrollment_token(&scope, token_request(g.id, 3, Duration::hours(1)))
            .await
            .expect("jeton");
        tenants.push((prefix, scope, g.id, token.id, secret.expose().to_owned()));
    }
    let mut tasks = Vec::new();
    for i in 0..8 {
        for (prefix, scope, group_id, _, secret) in &tenants {
            let (db, secret, org, group_id) = (
                db.clone(),
                secret.clone(),
                scope.org_id().clone(),
                *group_id,
            );
            let hostname = format!("PC-{prefix}-{i}");
            tasks.push(tokio::spawn(async move {
                match db
                    .enroll_agent(&secret, &random_key(), &agent_info(&hostname))
                    .await
                {
                    Ok(session) => {
                        assert_eq!(session.scope.org_id(), &org, "{hostname} : organisation");
                        assert_eq!(session.machine.group_id, group_id, "{hostname} : groupe");
                    }
                    Err(Error::EnrollmentRefused) => {}
                    Err(other) => panic!("erreur inattendue : {other:?}"),
                }
            }));
        }
    }
    for task in tasks {
        task.await.expect("tâche");
    }
    for (prefix, scope, _, token, _) in &tenants {
        let used = db
            .get_enrollment_token(scope, *token)
            .await
            .expect("jeton")
            .use_count;
        assert_eq!(used, 3, "organisation {prefix} : plafond du jeton");
        let machines = db
            .list_machines(scope, &MachineFilter::default(), PageRequest::first(50))
            .await
            .expect("machines");
        assert_eq!(machines.items.len(), 3, "organisation {prefix} : machines");
        let own = format!("PC-{prefix}-");
        assert!(
            machines.items.iter().all(|m| m.hostname.starts_with(&own)),
            "organisation {prefix} : machine de l'autre organisation"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_agent_deja_enrole_ne_consomme_pas_d_usage_et_un_agent_desactive_est_refuse() {
    let db = database().await;
    let scope = owner(&random_org());
    let g = group(&db, &scope, "Postes").await;
    let (token, secret) = db
        .create_enrollment_token(&scope, token_request(g.id, 5, Duration::hours(1)))
        .await
        .expect("jeton");
    let key = random_key();
    let session = db
        .enroll_agent(secret.expose(), &key, &agent_info("PC-1"))
        .await
        .expect("enrôlement");
    assert_eq!(session.scope.org_id(), scope.org_id());
    assert!(matches!(
        db.enroll_agent(secret.expose(), &key, &agent_info("PC-1"))
            .await,
        Err(Error::Conflict(_))
    ));
    assert_eq!(
        db.get_enrollment_token(&scope, token.id)
            .await
            .expect("jeton")
            .use_count,
        1
    );

    let agent_id = session.machine.agent_id;
    let again = db.authenticate_agent(agent_id).await.expect("agent connu");
    assert_eq!(again.machine.id, session.machine.id);
    db.set_machine_disabled(&scope, session.machine.id, true)
        .await
        .expect("désactivation");
    assert!(matches!(
        db.authenticate_agent(agent_id).await,
        Err(Error::AgentRefused)
    ));
    db.set_machine_disabled(&scope, session.machine.id, false)
        .await
        .expect("réactivation");
    db.authenticate_agent(agent_id)
        .await
        .expect("agent réactivé");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn p4_cent_machines_filtrees_et_paginees() {
    let db = database().await;
    let scope = owner(&random_org());
    let compta = group(&db, &scope, "Comptabilité").await;
    let atelier = group(&db, &scope, "Atelier").await;
    let (_, secret) = db
        .create_enrollment_token(&scope, token_request(compta.id, 100, Duration::hours(1)))
        .await
        .expect("jeton");
    for i in 0..100 {
        let session = db
            .enroll_agent(
                secret.expose(),
                &random_key(),
                &agent_info(&format!("PC-{i:03}")),
            )
            .await
            .expect("enrôlement");
        if i % 4 == 0 {
            db.move_machine_to_group(&scope, session.machine.id, atelier.id)
                .await
                .expect("déplacement");
        }
        if i % 2 == 0 {
            db.set_machine_status(&scope, session.machine.id, MachineStatus::Online, None)
                .await
                .expect("statut");
        }
    }

    let started = Instant::now();
    let filter = MachineFilter {
        group_id: Some(atelier.id),
        status: Some(MachineStatus::Online),
        hostname_contains: Some("pc-0".into()),
        ..MachineFilter::default()
    };
    let page = db
        .list_machines(&scope, &filter, PageRequest::first(50))
        .await
        .expect("liste filtrée");
    let elapsed = started.elapsed();
    println!("P4 : liste filtrée de 100 machines en {elapsed:?}");
    assert!(
        elapsed < std::time::Duration::from_secs(2),
        "P4 : {elapsed:?}"
    );
    // i % 4 == 0 (atelier, et donc pair, en ligne), nom « PC-0xx » : i de 0 à 96 → 25 machines.
    assert_eq!(page.items.len(), 25);
    assert!(page.next_offset.is_none());
    assert!(
        page.items
            .windows(2)
            .all(|w| w[0].hostname <= w[1].hostname)
    );

    let all = MachineFilter::default();
    let first = db
        .list_machines(&scope, &all, PageRequest::first(40))
        .await
        .expect("p1");
    assert_eq!(first.items.len(), 40);
    assert_eq!(first.next_offset, Some(40));
    let last = db
        .list_machines(&scope, &all, PageRequest::new(40, 80))
        .await
        .expect("p3");
    assert_eq!(last.items.len(), 20);
    assert!(last.next_offset.is_none());

    // Compteurs des groupes : 25 à l'atelier, 75 en comptabilité ; un groupe vide compte 0, et
    // une autre organisation n'ajoute rien.
    let empty = group(&db, &scope, "Vide").await;
    assert_eq!(empty.machine_count, 0);
    let other = owner(&random_org());
    let other_group = group(&db, &other, "Atelier").await;
    enrolled_machine(&db, &other, &other_group, "PC-AUTRE").await;
    let counts: Vec<(String, u64)> = db
        .list_groups(&scope, PageRequest::first(10))
        .await
        .expect("groupes")
        .items
        .into_iter()
        .map(|g| (g.name, g.machine_count))
        .collect();
    assert_eq!(
        counts,
        [
            ("Atelier".to_owned(), 25),
            ("Comptabilité".to_owned(), 75),
            ("Vide".to_owned(), 0)
        ]
    );
    assert_eq!(
        db.get_group(&scope, atelier.id)
            .await
            .expect("groupe")
            .machine_count,
        25
    );

    // Un joker LIKE saisi par l'utilisateur ne vaut que pour lui-même.
    let joker = MachineFilter {
        hostname_contains: Some("%".into()),
        ..MachineFilter::default()
    };
    assert!(
        db.list_machines(&scope, &joker, PageRequest::first(10))
            .await
            .expect("l")
            .items
            .is_empty()
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn inventaire_quels_postes_ont_telle_version_de_tel_logiciel() {
    let db = database().await;
    let scope = owner(&random_org());
    let g = group(&db, &scope, "Postes").await;
    let pc1 = enrolled_machine(&db, &scope, &g, "PC-1").await.machine.id;
    let pc2 = enrolled_machine(&db, &scope, &g, "PC-2").await.machine.id;
    db.store_inventory(
        &scope,
        pc1,
        &inventory("PC-1", &[("7-Zip", "23.01"), ("Firefox", "120.0")]),
    )
    .await
    .expect("inventaire 1");
    db.store_inventory(&scope, pc2, &inventory("PC-2", &[("7-Zip", "24.08")]))
        .await
        .expect("inventaire 2");

    let hits = db
        .find_machines_with_software(&scope, "7-zip", Some("23.01"), PageRequest::default())
        .await
        .expect("recherche");
    assert_eq!(hits.items.len(), 1);
    assert_eq!(hits.items[0].machine_id, pc1);
    assert_eq!(hits.items[0].hostname, "PC-1");
    let all = db
        .find_machines_with_software(&scope, "7-Zip", None, PageRequest::default())
        .await
        .expect("recherche");
    assert_eq!(all.items.len(), 2);

    // Recherche partielle : fragment, sans distinction de casse ; les jokers de LIKE sont
    // littéraux, et le nom exact ne trouve pas un fragment.
    let partial = db
        .search_software(
            &scope,
            "zIp",
            SoftwareNameMatch::Contains,
            None,
            PageRequest::default(),
        )
        .await
        .expect("recherche partielle");
    assert_eq!(partial.items.len(), 2);
    assert!(partial.items.iter().all(|hit| hit.name == "7-Zip"));
    for (fragment, name_match) in [
        ("zip", SoftwareNameMatch::Exact),
        ("%", SoftwareNameMatch::Contains),
        ("7_zip", SoftwareNameMatch::Contains),
    ] {
        let none = db
            .search_software(&scope, fragment, name_match, None, PageRequest::default())
            .await
            .expect("recherche");
        assert!(none.items.is_empty(), "{fragment} {name_match:?}");
    }

    // Le nouvel inventaire remplace l'ancien.
    db.store_inventory(&scope, pc1, &inventory("PC-1", &[("Firefox", "121.0")]))
        .await
        .expect("inventaire 1 bis");
    let software = db
        .list_machine_software(&scope, pc1, PageRequest::default())
        .await
        .expect("logiciels");
    assert_eq!(software.items.len(), 1);
    assert_eq!(software.items[0].version.as_deref(), Some("121.0"));
    let snapshot = db.get_inventory(&scope, pc1).await.expect("instantané");
    assert_eq!(snapshot.inventory.software.len(), 1);
    let machine = db.get_machine(&scope, pc1).await.expect("machine");
    assert_eq!(machine.os_name.as_deref(), Some("Windows 11 Pro"));
    assert_eq!(machine.domain.as_deref(), Some("CLIENT"));
    assert_eq!(
        machine.ip_addresses,
        ["192.168.1.20"],
        "résumé de l'inventaire"
    );
    assert!(machine.logged_on_users.is_empty());
    assert_eq!(
        machine.capabilities, None,
        "pas encore de connexion : inconnues"
    );

    // Résumé de l'inventaire : utilisateurs connectés sans doublon, adresses hors boucle locale.
    let mut with_users = inventory("PC-1", &[]);
    with_users.logged_on_users = vec![
        "CLIENT\\alice".into(),
        " CLIENT\\alice ".into(),
        "bob".into(),
    ];
    with_users.network[0].addresses = vec![
        "127.0.0.1".parse().expect("ip"),
        "192.168.1.21".parse().expect("ip"),
        "fe80::1".parse().expect("ip"),
        "192.168.1.21".parse().expect("ip"),
    ];
    db.store_inventory(&scope, pc1, &with_users)
        .await
        .expect("inventaire 1 ter");
    let machine = db.get_machine(&scope, pc1).await.expect("machine");
    assert_eq!(machine.logged_on_users, ["CLIENT\\alice", "bob"]);
    assert_eq!(machine.ip_addresses, ["192.168.1.21", "fe80::1"]);
    assert!(machine.inventory_at.is_some());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn lot2_ordre_hors_ligne_signale_sortie_bornee_et_resultat() {
    let db = database().await;
    let scope = owner(&random_org());
    let g = group(&db, &scope, "Postes").await;
    let online = enrolled_machine(&db, &scope, &g, "PC-ON").await;
    let offline = enrolled_machine(&db, &scope, &g, "PC-OFF").await;
    db.set_machine_status(&scope, offline.machine.id, MachineStatus::Offline, None)
        .await
        .expect("hors ligne");

    let created = db
        .create_command_job(
            &scope,
            NewCommandJob {
                shell: Shell::PowerShell,
                context: ExecContext::LoggedOnUser,
                script: "Get-Process | Select-Object -First 5".into(),
                parameters: Vec::new(),
                script_id: None,
                timeout_secs: 60,
                max_output_bytes: 10,
                machines: vec![online.machine.id, offline.machine.id],
            },
        )
        .await
        .expect("ordre");
    assert_eq!(created.dispatch, vec![online.machine.id]);
    assert_eq!(created.offline, vec![offline.machine.id]);
    assert_eq!(created.job.context, ExecContext::LoggedOnUser);
    let job = created.job.id;

    // L'agent de la machine hors ligne ne peut pas écrire le résultat d'une autre machine.
    assert!(matches!(
        db.mark_command_running(
            &offline.scope,
            job,
            online.machine.id,
            OffsetDateTime::now_utc()
        )
        .await,
        Err(Error::NotFound)
    ));
    // Ni l'inventaire ni l'état d'une autre machine de la même organisation.
    assert!(matches!(
        db.store_inventory(&offline.scope, online.machine.id, &inventory("X", &[]))
            .await,
        Err(Error::NotFound)
    ));
    assert!(matches!(
        db.set_machine_status(
            &offline.scope,
            online.machine.id,
            MachineStatus::Offline,
            None
        )
        .await,
        Err(Error::NotFound)
    ));
    db.set_machine_status(
        &offline.scope,
        offline.machine.id,
        MachineStatus::Offline,
        None,
    )
    .await
    .expect("sa propre machine");
    let agent = &online.scope;
    let started = OffsetDateTime::now_utc();
    db.mark_command_running(agent, job, online.machine.id, started)
        .await
        .expect("démarré");
    let truncated = db
        .append_command_output(agent, job, online.machine.id, OutputStream::Stdout, "12345")
        .await
        .expect("sortie");
    assert!(!truncated);
    let truncated = db
        .append_command_output(
            agent,
            job,
            online.machine.id,
            OutputStream::Stderr,
            "abcdéfgh",
        )
        .await
        .expect("sortie");
    assert!(truncated, "10 octets au plus");
    db.finish_command(
        agent,
        online.machine.id,
        &CommandFinished {
            job_id: job,
            status: CommandStatus::Completed { exit_code: 3 },
            context: ExecContext::LoggedOnUser,
            started_at: started,
            duration_ms: 1234,
            output_truncated: false,
        },
    )
    .await
    .expect("fin");

    let result = db
        .get_command_result(&scope, job, online.machine.id)
        .await
        .expect("résultat");
    assert_eq!(result.status, ResultStatus::Completed);
    assert_eq!(result.exit_code, Some(3));
    assert_eq!(result.duration_ms, Some(1234));
    assert_eq!(result.stdout, "12345");
    // 5 octets restants : « abcdé » en ferait 6, la coupe tombe avant « é ».
    assert_eq!(result.stderr, "abcd");
    assert!(result.output_truncated);
    let other = db
        .get_command_result(&scope, job, offline.machine.id)
        .await
        .expect("résultat hors ligne");
    assert_eq!(other.status, ResultStatus::Offline);

    // Bilan de la liste des exécutions (#125) : code 3 = échec, la machine hors ligne à part.
    let counts = db
        .command_result_counts(&scope, &[job])
        .await
        .expect("bilan");
    assert_eq!(
        counts.get(&job).copied(),
        Some(ResultCounts {
            total: 2,
            succeeded: 0,
            failed: 1,
            active: 0,
            offline: 1,
            queued: 0,
            cancelled: 0,
        })
    );

    // Un résultat terminé ne se réécrit pas.
    assert!(matches!(
        db.mark_command_running(agent, job, online.machine.id, started)
            .await,
        Err(Error::NotFound)
    ));

    // L'audit nomme l'auteur, le contexte et les machines hors ligne.
    let audit = db
        .list_audit(&scope, PageRequest::default())
        .await
        .expect("audit");
    let entry = audit
        .items
        .iter()
        .find(|e| e.action == "command.run")
        .expect("entrée command.run");
    assert_eq!(entry.actor_kind, "user");
    assert_eq!(entry.details["context"], "logged_on_user");
    assert_eq!(entry.details["machines"], 2);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn s8_l_audit_est_ecrit_dans_la_transaction_de_l_action() {
    let db = database().await;
    let ip: IpAddr = "2001:db8::42".parse().expect("ip");
    let scope = owner(&random_org()).with_source_ip(ip);
    let g = db
        .create_group(&scope, "Serveurs", ConsentMode::None)
        .await
        .expect("groupe");
    let count = |items: &[rmm_server_core::AuditEntry]| items.len();
    let before = db
        .list_audit(&scope, PageRequest::default())
        .await
        .expect("audit");
    assert_eq!(count(&before.items), 1);
    let entry = &before.items[0];
    assert_eq!(entry.action, "group.create");
    assert_eq!(entry.target_id.as_deref(), Some(g.id.to_string().as_str()));
    assert_eq!(entry.outcome, Outcome::Success);
    assert_eq!(entry.source_ip, Some(ip));
    assert_eq!(entry.details["consent_mode"], "none");

    // Action échouée (nom en double) : pas d'entrée d'audit.
    assert!(matches!(
        db.create_group(&scope, "Serveurs", ConsentMode::Prompt)
            .await,
        Err(Error::Conflict(_))
    ));
    // Groupe non vide : suppression refusée, pas d'entrée.
    enrolled_machine(&db, &scope, &g, "SRV-1").await;
    let refused = db.delete_group(&scope, g.id).await;
    assert!(matches!(refused, Err(Error::Conflict(_))), "{refused:?}");
    let after = db
        .list_audit(&scope, PageRequest::first(200))
        .await
        .expect("audit");
    assert!(after.items.iter().all(|e| e.action != "group.delete"));
    assert_eq!(
        after
            .items
            .iter()
            .filter(|e| e.action == "group.create")
            .count(),
        1
    );

    // Refus et lectures sensibles : entrée autonome.
    db.record_audit(
        &scope,
        AuditEvent::new("eventlog.read_security")
            .target("machine", "m-1")
            .outcome(Outcome::Denied),
    )
    .await
    .expect("audit");
    let latest = db
        .list_audit(&scope, PageRequest::first(1))
        .await
        .expect("audit");
    assert_eq!(latest.items[0].action, "eventlog.read_security");
    assert_eq!(latest.items[0].outcome, Outcome::Denied);
    assert!(latest.next_offset.is_some());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn c4_changement_d_organisation_explicite_et_audite_des_deux_cotes() {
    let db = database().await;
    let (org_a, org_b) = (random_org(), random_org());
    let (a, b) = (owner(&org_a), owner(&org_b));
    let ga = group(&db, &a, "A").await;
    let gb = group(&db, &b, "B").await;
    let session = enrolled_machine(&db, &a, &ga, "PC-1").await;
    let machine = session.machine.id;
    db.store_inventory(&a, machine, &inventory("PC-1", &[("Outil", "1")]))
        .await
        .expect("inventaire");
    let job = db
        .create_command_job(
            &a,
            NewCommandJob {
                shell: Shell::Cmd,
                context: ExecContext::System,
                script: "ver".into(),
                parameters: Vec::new(),
                script_id: None,
                timeout_secs: 10,
                max_output_bytes: 100,
                machines: vec![machine],
            },
        )
        .await
        .expect("ordre")
        .job
        .id;

    db.transfer_machine(&a, &b, machine, gb.id)
        .await
        .expect("transfert");

    assert!(matches!(
        db.get_machine(&a, machine).await,
        Err(Error::NotFound)
    ));
    let moved = db.get_machine(&b, machine).await.expect("machine dans B");
    assert_eq!(moved.group_id, gb.id);
    // L'inventaire suit la machine ; l'historique d'exécution reste à A.
    assert_eq!(
        db.find_machines_with_software(&b, "Outil", None, PageRequest::default())
            .await
            .expect("b")
            .items
            .len(),
        1
    );
    assert!(
        db.find_machines_with_software(&a, "Outil", None, PageRequest::default())
            .await
            .expect("a")
            .items
            .is_empty()
    );
    assert_eq!(
        db.list_command_results(&a, job, PageRequest::default())
            .await
            .expect("a")
            .items
            .len(),
        1
    );
    // L'agent appartient désormais à B.
    let again = db
        .authenticate_agent(session.machine.agent_id)
        .await
        .expect("agent");
    assert_eq!(again.scope.org_id(), &org_b);

    let in_a = db
        .list_audit(&a, PageRequest::default())
        .await
        .expect("audit a");
    let in_b = db
        .list_audit(&b, PageRequest::default())
        .await
        .expect("audit b");
    assert!(
        in_a.items
            .iter()
            .any(|e| e.action == "machine.transfer_out")
    );
    assert!(in_b.items.iter().any(|e| e.action == "machine.transfer_in"));

    assert!(matches!(
        db.transfer_machine(&b, &b, machine, gb.id).await,
        Err(Error::Invalid(_))
    ));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn s14_liste_d_ip_par_organisation() {
    let db = database().await;
    let scope: OrgScope = owner(&random_org());
    let ip = |s: &str| -> IpAddr { s.parse().expect("ip") };

    assert_eq!(
        db.check_operator_ip(&scope, ip("203.0.113.7"))
            .await
            .expect("ip"),
        IpDecision::Unrestricted
    );
    for bad in ["10.0.0.1/24", "pas-une-ip", "10.0.0.0/33"] {
        let refused = db
            .add_ip_entry(
                &scope,
                NewIpEntry {
                    cidr: bad.into(),
                    label: "x".into(),
                    expires_at: None,
                },
            )
            .await;
        assert!(matches!(refused, Err(Error::Invalid(_))), "{bad}");
    }
    let office = db
        .add_ip_entry(
            &scope,
            NewIpEntry {
                cidr: "198.51.100.0/24".into(),
                label: "Bureau".into(),
                expires_at: None,
            },
        )
        .await
        .expect("entrée");
    assert_eq!(office.cidr.to_string(), "198.51.100.0/24");
    assert_eq!(
        db.check_operator_ip(&scope, ip("198.51.100.20"))
            .await
            .expect("ip"),
        IpDecision::Allowed
    );
    assert_eq!(
        db.check_operator_ip(&scope, ip("203.0.113.7"))
            .await
            .expect("ip"),
        IpDecision::Denied
    );

    // Modification du CIDR : validée comme à l'ajout, auditée avec l'ancien ; la décision suit.
    assert!(matches!(
        db.update_ip_entry(
            &scope,
            office.id,
            IpEntryUpdate {
                cidr: Some("198.51.100.1/24".into()),
                ..IpEntryUpdate::default()
            },
        )
        .await,
        Err(Error::Invalid(_))
    ));
    let moved = db
        .update_ip_entry(
            &scope,
            office.id,
            IpEntryUpdate {
                cidr: Some("203.0.113.0/24".into()),
                ..IpEntryUpdate::default()
            },
        )
        .await
        .expect("nouveau CIDR");
    assert_eq!(moved.cidr.to_string(), "203.0.113.0/24");
    assert_eq!(
        db.check_operator_ip(&scope, ip("203.0.113.7"))
            .await
            .expect("ip"),
        IpDecision::Allowed
    );
    let changed = db
        .list_audit(&scope, PageRequest::default())
        .await
        .expect("audit")
        .items
        .into_iter()
        .find(|e| e.action == "ip_allowlist.update")
        .expect("modification auditée");
    assert_eq!(changed.details["previous_cidr"], "198.51.100.0/24");
    assert_eq!(changed.details["cidr"], "203.0.113.0/24");
    assert_eq!(changed.details["catch_all"], false);
    db.update_ip_entry(
        &scope,
        office.id,
        IpEntryUpdate {
            cidr: Some("198.51.100.0/24".into()),
            ..IpEntryUpdate::default()
        },
    )
    .await
    .expect("CIDR d'origine");

    // Expiration : une liste dont toutes les entrées ont expiré ferme la console.
    db.update_ip_entry(
        &scope,
        office.id,
        IpEntryUpdate {
            expires_at: Some(Some(OffsetDateTime::now_utc() - Duration::minutes(1))),
            ..IpEntryUpdate::default()
        },
    )
    .await
    .expect("expiration");
    assert_eq!(
        db.check_operator_ip(&scope, ip("198.51.100.20"))
            .await
            .expect("ip"),
        IpDecision::Denied
    );

    // 0.0.0.0/0 est permis mais signalé dans l'audit (R11).
    db.add_ip_entry(
        &scope,
        NewIpEntry {
            cidr: "0.0.0.0/0".into(),
            label: "temporaire".into(),
            expires_at: Some(OffsetDateTime::now_utc() + Duration::hours(1)),
        },
    )
    .await
    .expect("entrée large");
    let audit = db
        .list_audit(&scope, PageRequest::default())
        .await
        .expect("audit");
    let catch_all = audit
        .items
        .iter()
        .find(|e| e.action == "ip_allowlist.add" && e.details["cidr"] == "0.0.0.0/0")
        .expect("entrée d'audit");
    assert_eq!(catch_all.details["catch_all"], true);
    assert!(catch_all.actor_id.starts_with("user_"));

    db.delete_ip_entry(&scope, office.id)
        .await
        .expect("suppression");
    assert!(audit_has(&db, &scope, "ip_allowlist.delete").await);
}

async fn audit_has(db: &rmm_server_core::Database, scope: &OrgScope, action: &str) -> bool {
    db.list_audit(scope, PageRequest::default())
        .await
        .expect("audit")
        .items
        .iter()
        .any(|e| e.action == action)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_demande_d_aide_est_unique_tant_qu_elle_est_ouverte_puis_close() {
    use rmm_protocol::help::HelpOrigin;
    use rmm_server_core::repo::help_requests::HelpCloseReason;

    let db = database().await;
    let scope = owner(&random_org());
    let atelier = group(&db, &scope, "Atelier").await;
    let agent = enrolled_machine(&db, &scope, &atelier, "TEL-1").await;
    let machine = agent.machine.id;
    let asking = MachineFilter {
        help_requested: true,
        ..MachineFilter::default()
    };

    // Première demande : ouverte, auditée ; la machine passe dans le filtre.
    let first = db
        .record_help_request(&agent.scope, machine, HelpOrigin::Home, Some("  Wi-Fi  "))
        .await
        .expect("demande")
        .expect("ouverte");
    assert_eq!(first.message.as_deref(), Some("Wi-Fi"));
    assert_eq!(first.origin, HelpOrigin::Home);
    assert!(first.closed_at.is_none());
    assert_eq!(db.count_machines(&scope, &asking).await.expect("compte"), 1);

    // Anti-rafale : une répétition pendant qu'elle est ouverte ne crée rien.
    assert_eq!(
        db.record_help_request(&agent.scope, machine, HelpOrigin::SessionEnd, None)
            .await
            .expect("répétition"),
        None
    );
    assert_eq!(
        db.list_help_requests(&scope, machine)
            .await
            .expect("historique")
            .len(),
        1
    );

    // Texte hors borne : refusé.
    let too_long = "x".repeat(rmm_protocol::help::MAX_HELP_MESSAGE_BYTES + 1);
    assert!(matches!(
        db.record_help_request(&agent.scope, machine, HelpOrigin::Home, Some(&too_long))
            .await,
        Err(Error::Invalid(_))
    ));

    // Close par un technicien : auditée, plus dans le filtre ; une seconde clôture ne trouve rien.
    let closed = db
        .close_help_request(&scope, machine, HelpCloseReason::Operator)
        .await
        .expect("clôture");
    assert_eq!(closed.id, first.id);
    assert_eq!(closed.close_reason, Some(HelpCloseReason::Operator));
    assert_eq!(closed.closed_by, Some(scope.actor().id()));
    assert_eq!(db.count_machines(&scope, &asking).await.expect("compte"), 0);
    assert!(matches!(
        db.close_help_request(&scope, machine, HelpCloseReason::Operator)
            .await,
        Err(Error::NotFound)
    ));
    let audit = db
        .list_audit(&scope, PageRequest::first(50))
        .await
        .expect("audit");
    let actions: Vec<&str> = audit.items.iter().map(|e| e.action.as_str()).collect();
    assert!(actions.contains(&"machine.help_request"), "{actions:?}");
    assert!(
        actions.contains(&"machine.help_request_close"),
        "{actions:?}"
    );

    // Une nouvelle demande peut s'ouvrir ; le retrait de la machine la clôt.
    let second = db
        .record_help_request(&agent.scope, machine, HelpOrigin::SessionEnd, None)
        .await
        .expect("nouvelle demande")
        .expect("ouverte");
    assert_ne!(second.id, first.id);
    db.delete_machine(&scope, machine).await.expect("retrait");
    let history = db
        .list_help_requests(&scope, machine)
        .await
        .expect("historique");
    assert_eq!(history.len(), 2);
    assert!(history.iter().all(|r| r.closed_at.is_some()));
    assert_eq!(
        history
            .iter()
            .find(|r| r.id == second.id)
            .and_then(|r| r.close_reason),
        Some(HelpCloseReason::MachineRemoved)
    );
}
