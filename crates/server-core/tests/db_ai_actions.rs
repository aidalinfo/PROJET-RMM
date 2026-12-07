//! Demandes d'action des agents IA (MCP v2, ADR 0022) : bornes, réservation concurrente, refus,
//! retrait, expiration, audit (script intégral), origine des exécutions, réglages emboîtés.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use common::*;
use rmm_protocol::command::{ExecContext, Shell};
use rmm_server_core::repo::ai_access::AiAccessSettings;
use rmm_server_core::repo::ai_actions::{
    AiActionFilter, AiActionKind, AiActionOutcome, AiActionStatus, AiActionTargets,
    MAX_PENDING_PER_USER, MAX_PROPOSALS_PER_HOUR, NewAiActionRequest, NewAiDesktopRequest,
};
use rmm_server_core::repo::commands::NewCommandJob;
use rmm_server_core::repo::scripts::NewScript;
use rmm_server_core::{Error, MachineId, OrgRole, OrgScope, PageRequest};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// Client OAuth des propositions de ces tests.
const CLIENT: &str = "client-de-test";

fn proposal(targets: AiActionTargets) -> NewAiActionRequest {
    NewAiActionRequest {
        client_id: CLIENT.into(),
        reason: "Le spouleur est planté : le redémarrer".into(),
        shell: Shell::PowerShell,
        context: ExecContext::System,
        timeout_secs: 60,
        script_id: None,
        script_body: "Restart-Service Spooler -Force".into(),
        parameters: Vec::new(),
        targets,
    }
}

fn code<T: std::fmt::Debug>(result: Result<T, Error>) -> String {
    match result {
        Err(Error::Rejected { code, .. }) => code.to_owned(),
        Err(Error::Invalid(_)) => "invalid".to_owned(),
        Err(Error::NotFound) => "not_found".to_owned(),
        Err(Error::Forbidden(_)) => "forbidden".to_owned(),
        other => format!("{other:?}"),
    }
}

async fn audit(
    db: &rmm_server_core::Database,
    org: &rmm_server_core::OrgId,
) -> Vec<(String, serde_json::Value)> {
    db.list_audit(
        &OrgScope::system_for(org.clone(), "test"),
        PageRequest::first(200),
    )
    .await
    .expect("audit")
    .items
    .into_iter()
    .map(|e| (e.action, e.details))
    .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_proposition_est_bornee_figee_et_auditee() {
    let db = database().await;
    let org = random_org();
    let admin = owner(&org);
    let g = group(&db, &admin, "Compta").await;
    let machine = enrolled_machine(&db, &admin, &g, "PC-COMPTA-02")
        .await
        .machine
        .id;
    let tech = user_scope(&org, OrgRole::Technician);

    // 51 machines : refusé avant toute lecture.
    let many: Vec<MachineId> = (0..51).map(|_| MachineId(Uuid::new_v4())).collect();
    assert_eq!(
        code(
            db.create_ai_action_request(&tech, proposal(AiActionTargets::Machines(many)))
                .await
        ),
        "invalid"
    );
    // Justification vide ou trop longue, script trop long : refusés.
    let mut empty = proposal(AiActionTargets::Machines(vec![machine]));
    empty.reason = "   ".into();
    assert_eq!(
        code(db.create_ai_action_request(&tech, empty).await),
        "invalid"
    );
    let mut long = proposal(AiActionTargets::Machines(vec![machine]));
    long.reason = "x".repeat(2_001);
    assert_eq!(
        code(db.create_ai_action_request(&tech, long).await),
        "invalid"
    );
    let mut big = proposal(AiActionTargets::Machines(vec![machine]));
    big.script_body = "x".repeat(64 * 1024 + 1);
    assert_eq!(
        code(db.create_ai_action_request(&tech, big).await),
        "invalid"
    );

    // Groupe : déplié à la proposition.
    let by_group = db
        .create_ai_action_request(&tech, proposal(AiActionTargets::Group(g.id)))
        .await
        .expect("proposition par groupe");
    assert_eq!(by_group.machine_ids, vec![machine]);
    assert_eq!(by_group.status, AiActionStatus::Pending);
    assert!(by_group.expires_at > OffsetDateTime::now_utc() + Duration::minutes(14));
    assert_eq!(
        by_group.script_sha256.as_deref().map(str::len),
        Some(64),
        "empreinte SHA-256 en hexadécimal"
    );

    // Audit : script intégral, justification, machines.
    let entries = audit(&db, &org).await;
    let proposed = entries
        .iter()
        .find(|(action, _)| action == "ai_action.proposed")
        .map(|(_, details)| details.clone())
        .expect("ai_action.proposed");
    assert_eq!(proposed["script"], "Restart-Service Spooler -Force");
    assert_eq!(proposed["reason"], "Le spouleur est planté : le redémarrer");
    assert_eq!(proposed["request_id"], by_group.id.to_string());
    assert_eq!(proposed["machine_ids"][0], machine.0.to_string());

    // 10 en attente au plus par personne et par organisation : la 11e est refusée.
    for _ in 1..MAX_PENDING_PER_USER {
        db.create_ai_action_request(&tech, proposal(AiActionTargets::Machines(vec![machine])))
            .await
            .expect("proposition");
    }
    assert_eq!(
        code(
            db.create_ai_action_request(&tech, proposal(AiActionTargets::Machines(vec![machine])))
                .await
        ),
        "too_many_pending"
    );
    // Une autre personne a sa propre borne.
    let other = user_scope(&org, OrgRole::Technician);
    db.create_ai_action_request(&other, proposal(AiActionTargets::Machines(vec![machine])))
        .await
        .expect("autre personne");
    // Retirer une demande libère une place.
    db.cancel_ai_action_request(&tech, by_group.id, CLIENT)
        .await
        .expect("retrait");
    db.create_ai_action_request(&tech, proposal(AiActionTargets::Machines(vec![machine])))
        .await
        .expect("place libérée");

    let mine = db
        .list_ai_action_requests(
            &tech,
            &AiActionFilter {
                requested_by: Some(by_group.requested_by.clone()),
                client_id: None,
                status: Some(AiActionStatus::Pending),
            },
            PageRequest::first(200),
        )
        .await
        .expect("liste");
    assert_eq!(mine.items.len(), 10);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn deux_validations_concurrentes_une_seule_reserve() {
    let db = database().await;
    let org = random_org();
    let admin = owner(&org);
    let g = group(&db, &admin, "Siège").await;
    let machine = enrolled_machine(&db, &admin, &g, "PC-01").await.machine.id;
    let tech = user_scope(&org, OrgRole::Technician);
    for _ in 0..5 {
        let request = db
            .create_ai_action_request(&tech, proposal(AiActionTargets::Machines(vec![machine])))
            .await
            .expect("proposition");
        let (first, second) = tokio::join!(
            db.reserve_ai_action_request(&tech, request.id),
            db.reserve_ai_action_request(&tech, request.id)
        );
        let wins = [first.is_ok(), second.is_ok()]
            .iter()
            .filter(|ok| **ok)
            .count();
        assert_eq!(wins, 1, "une seule réservation doit gagner");
        let loser = if first.is_ok() { second } else { first };
        assert_eq!(code(loser), "already_decided");
        db.finish_ai_action_request(
            &tech,
            request.id,
            AiActionOutcome::Refused {
                code: "machines_changed",
                note: "test".into(),
            },
        )
        .await
        .expect("fin");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_demande_n_est_visible_que_du_client_oauth_qui_l_a_proposee() {
    // Issue #66 : même personne, deux clients OAuth A et B.
    let db = database().await;
    let org = random_org();
    let admin = owner(&org);
    let g = group(&db, &admin, "Siège").await;
    let machine = enrolled_machine(&db, &admin, &g, "PC-01").await.machine.id;
    let tech = user_scope(&org, OrgRole::Technician);
    let mut by_a = proposal(AiActionTargets::Machines(vec![machine]));
    by_a.client_id = "client-a".into();
    let request_a = db
        .create_ai_action_request(&tech, by_a)
        .await
        .expect("proposition de A");
    let mut by_b = proposal(AiActionTargets::Machines(vec![machine]));
    by_b.client_id = "client-b".into();
    let request_b = db
        .create_ai_action_request(&tech, by_b)
        .await
        .expect("proposition de B");

    // Lecture : seul le client qui a proposé la retrouve.
    assert_eq!(
        db.get_agent_ai_action_request(&tech, request_a.id, "client-a")
            .await
            .expect("A lit sa demande")
            .id,
        request_a.id
    );
    assert_eq!(
        code(
            db.get_agent_ai_action_request(&tech, request_a.id, "client-b")
                .await
        ),
        "not_found"
    );
    // Une autre personne avec le bon client : introuvable aussi.
    assert_eq!(
        code(
            db.get_agent_ai_action_request(&admin, request_a.id, "client-a")
                .await
        ),
        "not_found"
    );

    // Liste : la personne et le client.
    for (client, expected) in [
        ("client-a", vec![request_a.id]),
        ("client-b", vec![request_b.id]),
        ("client-c", vec![]),
    ] {
        let listed: Vec<Uuid> = db
            .list_ai_action_requests(
                &tech,
                &AiActionFilter {
                    requested_by: Some(request_a.requested_by.clone()),
                    client_id: Some(client.into()),
                    status: None,
                },
                PageRequest::first(200),
            )
            .await
            .expect("liste")
            .items
            .into_iter()
            .map(|request| request.id)
            .collect();
        assert_eq!(listed, expected, "{client}");
    }

    // Retrait par B de la demande de A : introuvable, et elle reste en attente.
    assert_eq!(
        code(
            db.cancel_ai_action_request(&tech, request_a.id, "client-b")
                .await
        ),
        "not_found"
    );
    assert_eq!(
        db.get_ai_action_request(&tech, request_a.id)
            .await
            .expect("lecture")
            .status,
        AiActionStatus::Pending
    );
    // A la retire.
    assert_eq!(
        db.cancel_ai_action_request(&tech, request_a.id, "client-a")
            .await
            .expect("retrait par A")
            .status,
        AiActionStatus::Cancelled
    );

    // La console (la personne) refuse la demande de B, quel que soit le client.
    assert_eq!(
        db.refuse_ai_action_request(&tech, request_b.id, None)
            .await
            .expect("refus dans la console")
            .status,
        AiActionStatus::Refused
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn seule_la_personne_pour_qui_l_agent_agit_tranche() {
    let db = database().await;
    let org = random_org();
    let admin = owner(&org);
    let g = group(&db, &admin, "Siège").await;
    let machine = enrolled_machine(&db, &admin, &g, "PC-01").await.machine.id;
    let tech = user_scope(&org, OrgRole::Technician);
    let request = db
        .create_ai_action_request(&tech, proposal(AiActionTargets::Machines(vec![machine])))
        .await
        .expect("proposition");

    // Un autre membre, même propriétaire : ni validation ni refus (interdit), ni retrait
    // (introuvable) ; la demande reste en attente.
    assert_eq!(
        code(db.reserve_ai_action_request(&admin, request.id).await),
        "forbidden"
    );
    assert_eq!(
        code(db.refuse_ai_action_request(&admin, request.id, None).await),
        "forbidden"
    );
    assert_eq!(
        code(
            db.cancel_ai_action_request(&admin, request.id, CLIENT)
                .await
        ),
        "not_found"
    );
    let still = db
        .get_ai_action_request(&admin, request.id)
        .await
        .expect("lecture");
    assert_eq!(still.status, AiActionStatus::Pending);

    // La personne refuse, avec un motif rendu à l'agent ; ensuite, plus rien ne change.
    let refused = db
        .refuse_ai_action_request(&tech, request.id, Some("Pas sur ce poste"))
        .await
        .expect("refus");
    assert_eq!(refused.status, AiActionStatus::Refused);
    assert_eq!(refused.decision_note.as_deref(), Some("Pas sur ce poste"));
    assert_eq!(
        code(db.reserve_ai_action_request(&tech, request.id).await),
        "already_decided"
    );
    assert_eq!(
        code(db.cancel_ai_action_request(&tech, request.id, CLIENT).await),
        "already_decided"
    );
    assert!(
        audit(&db, &org)
            .await
            .iter()
            .any(|(action, details)| action == "ai_action.refused"
                && details["decision_note"] == "Pas sur ce poste")
    );

    // Validation : réservée puis approuvée avec l'exécution créée, dont l'origine est la demande et
    // dont l'audit porte le script intégral.
    let request = db
        .create_ai_action_request(&tech, proposal(AiActionTargets::Machines(vec![machine])))
        .await
        .expect("proposition");
    let reserved = db
        .reserve_ai_action_request(&tech, request.id)
        .await
        .expect("réservation");
    assert_eq!(reserved.status, AiActionStatus::Approving);
    let created = db
        .create_command_job_from(
            &tech,
            NewCommandJob {
                shell: Shell::PowerShell,
                context: ExecContext::System,
                script: reserved.script_body.clone().expect("script"),
                parameters: Vec::new(),
                script_id: None,
                timeout_secs: 60,
                max_output_bytes: 1024,
                machines: reserved.machine_ids.clone(),
            },
            Some(request.id),
        )
        .await
        .expect("exécution");
    assert_eq!(created.job.ai_action_request_id, Some(request.id));
    let approved = db
        .finish_ai_action_request(
            &tech,
            request.id,
            AiActionOutcome::Approved {
                execution_id: created.job.id.0,
            },
        )
        .await
        .expect("approuvée");
    assert_eq!(approved.status, AiActionStatus::Approved);
    assert_eq!(approved.execution_id, Some(created.job.id.0));
    let entries = audit(&db, &org).await;
    let run = entries
        .iter()
        .find(|(action, _)| action == "command.run")
        .map(|(_, details)| details.clone())
        .expect("command.run");
    assert_eq!(run["script"], "Restart-Service Spooler -Force");
    assert_eq!(run["ai_action_request_id"], request.id.to_string());
    assert!(
        entries
            .iter()
            .any(|(action, _)| action == "ai_action.approved")
    );

    // Une exécution de la console porte aussi son script intégral, sans origine.
    let console = db
        .create_command_job(
            &tech,
            NewCommandJob {
                shell: Shell::PowerShell,
                context: ExecContext::LoggedOnUser,
                script: "Get-Date".into(),
                parameters: Vec::new(),
                script_id: None,
                timeout_secs: 60,
                max_output_bytes: 1024,
                machines: vec![machine],
            },
        )
        .await
        .expect("exécution console");
    assert_eq!(console.job.ai_action_request_id, None);
    let entries = audit(&db, &org).await;
    assert!(
        entries
            .iter()
            .any(|(action, details)| action == "command.run"
                && details["script"] == "Get-Date"
                && details["ai_action_request_id"].is_null())
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_demande_echue_expire_et_le_planificateur_l_ecrit() {
    let db = database().await;
    let org = random_org();
    let admin = owner(&org);
    let g = group(&db, &admin, "Siège").await;
    let machine = enrolled_machine(&db, &admin, &g, "PC-01").await.machine.id;
    let tech = user_scope(&org, OrgRole::Technician);
    let request = db
        .create_ai_action_request(&tech, proposal(AiActionTargets::Machines(vec![machine])))
        .await
        .expect("proposition");
    let system = OrgScope::system_for(org.clone(), "scheduler");

    // Avant l'échéance : rien.
    assert_eq!(
        db.expire_ai_action_requests(&system, OffsetDateTime::now_utc())
            .await
            .expect("passage"),
        0
    );
    let later = OffsetDateTime::now_utc() + Duration::minutes(16);
    assert!(
        db.scheduler_expired_ai_action_orgs(later)
            .await
            .expect("organisations")
            .contains(&org)
    );
    assert_eq!(
        db.expire_ai_action_requests(&system, later)
            .await
            .expect("passage"),
        1
    );
    let expired = db
        .get_ai_action_request(&tech, request.id)
        .await
        .expect("lecture");
    assert_eq!(expired.status, AiActionStatus::Expired);
    assert_eq!(
        code(db.reserve_ai_action_request(&tech, request.id).await),
        "expired"
    );
    assert!(
        audit(&db, &org)
            .await
            .iter()
            .any(|(action, details)| action == "ai_action.expired"
                && details["request_id"] == request.id.to_string())
    );
}

/// Lot B : une validation restée `approving` (arrêt brutal entre la réservation et la fin) est
/// passée `refused` (`interrupted`) par le planificateur au bout de 2 minutes, et auditée.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_validation_interrompue_est_refusee_par_le_planificateur() {
    let db = database().await;
    let org = random_org();
    let admin = owner(&org);
    let g = group(&db, &admin, "Siège").await;
    let machine = enrolled_machine(&db, &admin, &g, "PC-01").await.machine.id;
    let tech = user_scope(&org, OrgRole::Technician);
    let request = db
        .create_ai_action_request(&tech, proposal(AiActionTargets::Machines(vec![machine])))
        .await
        .expect("proposition");
    db.reserve_ai_action_request(&tech, request.id)
        .await
        .expect("réservée");
    let system = OrgScope::system_for(org.clone(), "scheduler");
    // Moins de 2 minutes : la validation est peut-être en cours, rien ne bouge.
    db.expire_ai_action_requests(&system, OffsetDateTime::now_utc() + Duration::seconds(60))
        .await
        .expect("passage");
    assert_eq!(
        db.get_ai_action_request(&tech, request.id)
            .await
            .expect("lecture")
            .status,
        AiActionStatus::Approving
    );
    let later = OffsetDateTime::now_utc() + Duration::minutes(3);
    assert!(
        db.scheduler_expired_ai_action_orgs(later)
            .await
            .expect("organisations")
            .contains(&org)
    );
    db.expire_ai_action_requests(&system, later)
        .await
        .expect("passage");
    let refused = db
        .get_ai_action_request(&tech, request.id)
        .await
        .expect("lecture");
    assert_eq!(refused.status, AiActionStatus::Refused);
    assert!(
        refused
            .decision_note
            .as_deref()
            .is_some_and(|note| note.contains("interrompue"))
    );
    assert!(
        audit(&db, &org)
            .await
            .iter()
            .any(|(action, details)| action == "ai_action.refused"
                && details["request_id"] == request.id.to_string()
                && details["refusal_code"] == "interrupted")
    );
    // Plus rien à reprendre ensuite.
    assert!(
        !db.scheduler_expired_ai_action_orgs(later)
            .await
            .expect("organisations")
            .contains(&org)
    );
}

/// Lot B : une session de dépannage visuel se propose sur une machine de l'organisation, de 5 à 30
/// minutes, et sa fin s'enregistre une seule fois.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_session_de_depannage_se_propose_et_se_clot_une_fois() {
    let db = database().await;
    let org = random_org();
    let admin = owner(&org);
    let g = group(&db, &admin, "Siège").await;
    let machine = enrolled_machine(&db, &admin, &g, "PC-01").await.machine.id;
    let tech = user_scope(&org, OrgRole::Technician);
    let desktop = |minutes: u32| NewAiDesktopRequest {
        client_id: CLIENT.into(),
        reason: "Voir la fenêtre d'erreur".into(),
        machine,
        duration_minutes: minutes,
    };
    for minutes in [4, 31] {
        assert_eq!(
            code(db.create_ai_desktop_request(&tech, desktop(minutes)).await),
            "invalid"
        );
    }
    let request = db
        .create_ai_desktop_request(&tech, desktop(5))
        .await
        .expect("proposition");
    assert_eq!(request.kind, AiActionKind::DesktopSession);
    assert_eq!(request.duration_minutes, Some(5));
    assert_eq!(request.machine_ids, vec![machine]);
    assert_eq!(request.script_body, None);
    // Pas encore validée : rien à clore.
    assert!(
        !db.close_ai_desktop_session(&tech, request.id, "fin", 0)
            .await
            .expect("clôture")
    );
    db.reserve_ai_action_request(&tech, request.id)
        .await
        .expect("réservée");
    let approved = db
        .finish_ai_action_request(
            &tech,
            request.id,
            AiActionOutcome::SessionOpened {
                session_id: Uuid::new_v4(),
            },
        )
        .await
        .expect("validée");
    assert_eq!(approved.status, AiActionStatus::Approved);
    assert_eq!(approved.execution_id, None);
    assert!(
        db.close_ai_desktop_session(&tech, request.id, "échéance", 4)
            .await
            .expect("clôture")
    );
    assert!(
        !db.close_ai_desktop_session(&tech, request.id, "encore", 0)
            .await
            .expect("clôture unique")
    );
    let closed = db
        .get_ai_action_request(&tech, request.id)
        .await
        .expect("lecture");
    assert!(closed.session_closed_at.is_some());
    let entries = audit(&db, &org).await;
    let closes: Vec<_> = entries
        .iter()
        .filter(|(action, _)| action == "desktop.ai_session.close")
        .collect();
    assert_eq!(closes.len(), 1);
    assert_eq!(closes[0].1["actions"], 4);
    assert_eq!(closes[0].1["reason"], "échéance");
    // Une autre organisation ne la voit pas et ne la clôt pas.
    let other = user_scope(&random_org(), OrgRole::Technician);
    assert_eq!(
        code(db.get_ai_action_request(&other, request.id).await),
        "not_found"
    );
}

/// Lot B : une session validée dont le serveur a perdu la trace (redémarrage) est close par le
/// planificateur une minute après son échéance, motif `interrupted`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_session_orpheline_est_close_par_le_planificateur() {
    let db = database().await;
    let org = random_org();
    let admin = owner(&org);
    let g = group(&db, &admin, "Siège").await;
    let machine = enrolled_machine(&db, &admin, &g, "PC-01").await.machine.id;
    let tech = user_scope(&org, OrgRole::Technician);
    let request = db
        .create_ai_desktop_request(
            &tech,
            NewAiDesktopRequest {
                client_id: CLIENT.into(),
                reason: "Voir la fenêtre d'erreur".into(),
                machine,
                duration_minutes: 5,
            },
        )
        .await
        .expect("proposition");
    db.reserve_ai_action_request(&tech, request.id)
        .await
        .expect("réservée");
    db.finish_ai_action_request(
        &tech,
        request.id,
        AiActionOutcome::SessionOpened {
            session_id: Uuid::new_v4(),
        },
    )
    .await
    .expect("validée");
    let system = OrgScope::system_for(org.clone(), "scheduler");
    // Pendant la session : rien.
    db.expire_ai_action_requests(&system, OffsetDateTime::now_utc() + Duration::minutes(3))
        .await
        .expect("passage");
    assert!(
        db.get_ai_action_request(&tech, request.id)
            .await
            .expect("lecture")
            .session_closed_at
            .is_none()
    );
    db.expire_ai_action_requests(&system, OffsetDateTime::now_utc() + Duration::minutes(7))
        .await
        .expect("passage");
    assert!(
        db.get_ai_action_request(&tech, request.id)
            .await
            .expect("lecture")
            .session_closed_at
            .is_some()
    );
    assert!(
        audit(&db, &org)
            .await
            .iter()
            .any(|(action, details)| action == "desktop.ai_session.close"
                && details["request_id"] == request.id.to_string()
                && details["reason"] == "interrupted")
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn les_reglages_d_acces_sont_emboites_et_audites() {
    let db = database().await;
    let org = random_org();
    let admin = owner(&org);
    assert_eq!(
        db.ai_access_settings(&admin).await.expect("réglages"),
        AiAccessSettings::default()
    );
    let refused = db
        .set_ai_access_settings(
            &admin,
            AiAccessSettings {
                enabled: true,
                actions_enabled: false,
                desktop_enabled: true,
            },
        )
        .await;
    assert_eq!(code(refused), "invalid");
    let all = AiAccessSettings {
        enabled: true,
        actions_enabled: true,
        desktop_enabled: true,
    };
    db.set_ai_access_settings(&admin, all).await.expect("tout");
    assert_eq!(db.ai_access_settings(&admin).await.expect("réglages"), all);
    // Couper la lecture coupe le reste.
    db.set_ai_access(&admin, false)
        .await
        .expect("lecture coupée");
    assert_eq!(
        db.ai_access_settings(&admin).await.expect("réglages"),
        AiAccessSettings::default()
    );
    let entries = audit(&db, &org).await;
    assert!(
        entries
            .iter()
            .any(|(action, details)| action == "ai_access.update"
                && details["settings"]["actions_enabled"] == false
                && details["previous_settings"]["actions_enabled"] == true)
    );
    // Le script de la bibliothèque d'une proposition doit exister dans l'organisation.
    let g = group(&db, &admin, "Siège").await;
    let machine = enrolled_machine(&db, &admin, &g, "PC-01").await.machine.id;
    let script = db
        .create_script(
            &admin,
            NewScript {
                name: "Spouleur".into(),
                description: String::new(),
                shell: Shell::PowerShell,
                body: "Restart-Service Spooler".into(),
                parameters: Vec::new(),
            },
        )
        .await
        .expect("script");
    let mut from_library = proposal(AiActionTargets::Machines(vec![machine]));
    from_library.script_id = Some(script.id);
    let request = db
        .create_ai_action_request(&admin, from_library)
        .await
        .expect("proposition");
    assert_eq!(request.script_id, Some(script.id));
}

async fn sqlx_pool() -> sqlx::PgPool {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    sqlx::PgPool::connect(&url).await.expect("connexion")
}

/// Issue #89 : une boucle proposition / retrait ne libère pas de place indéfiniment. Au-delà de
/// 30 propositions dans l'heure, tous états confondus, la suivante est refusée
/// (`too_many_requests`), même sans aucune demande en attente.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_boucle_proposition_retrait_est_plafonnee_dans_l_heure() {
    let db = database().await;
    let org = random_org();
    let admin = owner(&org);
    let g = group(&db, &admin, "Siège").await;
    let machine = enrolled_machine(&db, &admin, &g, "PC-01").await.machine.id;
    let tech = user_scope(&org, OrgRole::Technician);
    for _ in 0..MAX_PROPOSALS_PER_HOUR {
        let request = db
            .create_ai_action_request(&tech, proposal(AiActionTargets::Machines(vec![machine])))
            .await
            .expect("proposition");
        db.cancel_ai_action_request(&tech, request.id, CLIENT)
            .await
            .expect("retrait");
    }
    assert_eq!(
        code(
            db.create_ai_action_request(&tech, proposal(AiActionTargets::Machines(vec![machine])))
                .await
        ),
        "too_many_requests"
    );
    // Les sessions de dépannage visuel partagent la borne.
    assert_eq!(
        code(
            db.create_ai_desktop_request(
                &tech,
                NewAiDesktopRequest {
                    client_id: CLIENT.into(),
                    reason: "Voir l'écran".into(),
                    machine,
                    duration_minutes: 15,
                },
            )
            .await
        ),
        "too_many_requests"
    );
    // Une autre personne a sa propre borne.
    let other = user_scope(&org, OrgRole::Technician);
    db.create_ai_action_request(&other, proposal(AiActionTargets::Machines(vec![machine])))
        .await
        .expect("autre personne");
    // Passée l'heure, la personne peut de nouveau proposer.
    sqlx::query(
        "UPDATE rmm.ai_action_request SET created_at = created_at - interval '61 minutes' \
         WHERE organization_id = $1",
    )
    .bind(org.as_str())
    .execute(&sqlx_pool().await)
    .await
    .expect("vieillissement");
    db.create_ai_action_request(&tech, proposal(AiActionTargets::Machines(vec![machine])))
        .await
        .expect("une heure plus tard");
}

/// Issue #89 : la purge de rétention supprime les demandes closes plus vieilles que la rétention,
/// jamais une demande en attente ni une demande récente.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_retention_purge_les_demandes_closes_anciennes() {
    let db = database().await;
    let org = random_org();
    let admin = owner(&org);
    let g = group(&db, &admin, "Siège").await;
    let machine = enrolled_machine(&db, &admin, &g, "PC-01").await.machine.id;
    let tech = user_scope(&org, OrgRole::Technician);
    let new = || proposal(AiActionTargets::Machines(vec![machine]));
    let old_closed = db.create_ai_action_request(&tech, new()).await.expect("1");
    db.cancel_ai_action_request(&tech, old_closed.id, CLIENT)
        .await
        .expect("retrait");
    let old_pending = db.create_ai_action_request(&tech, new()).await.expect("2");
    let recent_closed = db.create_ai_action_request(&tech, new()).await.expect("3");
    db.cancel_ai_action_request(&tech, recent_closed.id, CLIENT)
        .await
        .expect("retrait");
    let pool = sqlx_pool().await;
    sqlx::query(
        "UPDATE rmm.ai_action_request SET created_at = now() - interval '400 days' \
         WHERE id = ANY($1)",
    )
    .bind(vec![old_closed.id, old_pending.id])
    .execute(&pool)
    .await
    .expect("vieillissement");

    let deleted = db
        .purge_ai_action_requests_older_than(365)
        .await
        .expect("purge");
    assert!(deleted >= 1);
    assert!(matches!(
        db.get_ai_action_request(&tech, old_closed.id).await,
        Err(Error::NotFound)
    ));
    db.get_ai_action_request(&tech, old_pending.id)
        .await
        .expect("une demande en attente reste");
    db.get_ai_action_request(&tech, recent_closed.id)
        .await
        .expect("une demande récente reste");
}
