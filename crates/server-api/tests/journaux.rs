//! Journaux d'événements (lot 3) : filtres transmis à l'agent, pagination par curseur, droit
//! distinct pour *Security* (critère 5) et lecture auditée (S8), export CSV et JSON avec les champs
//! d'origine (critère 4), machine hors ligne.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use axum::http::StatusCode;
use common::*;
use rmm_protocol::eventlog::{EventLevel, EventLogName, EventLogQuery};
use rmm_protocol::messages::ServerMessage;
use rmm_server_core::repo::machines::MachineStatus;
use serde_json::Value;

fn queries(app: &TestApp, fleet: &Fleet) -> Vec<EventLogQuery> {
    app.hub
        .sent_to(&fleet.agent())
        .into_iter()
        .filter_map(|m| match m {
            ServerMessage::EventLogQuery { query, .. } => Some(query),
            _ => None,
        })
        .collect()
}

fn seed(app: &TestApp, count: u64) {
    let records = (1..=count)
        .map(|id| {
            let level = if id % 3 == 0 {
                EventLevel::Error
            } else {
                EventLevel::Information
            };
            event_record(id, level, &format!("événement {id}, \"cité\""))
        })
        .collect();
    app.hub.set_event_records(records);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_page_est_lue_chez_l_agent_avec_ses_filtres_et_son_curseur() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    seed(&app, 120);
    let token = app.token(&f.org, &random_user(), "viewer");
    let id = f.machine.id;

    let first = app
        .get(
            &format!(
                "/machines/{id}/event-logs?log=system&levels=error,critical&providers=Disk,\
                 Service%20Control%20Manager&event_ids=7036,41&since=2026-11-25T00:00:00Z&\
                 until=2026-11-27T00:00:00Z&page_size=50"
            ),
            &token,
        )
        .await;
    first.expect(StatusCode::OK);
    let page = first.json();
    assert_eq!(page["records"].as_array().expect("records").len(), 50);
    assert_eq!(page["records"][0]["record_id"], 120);
    assert_eq!(page["next_cursor"], 71);
    assert_eq!(page["page_size"], 50);

    let sent = queries(&app, &f);
    assert_eq!(sent.len(), 1);
    let query = &sent[0];
    assert_eq!(query.log, EventLogName::System);
    assert_eq!(query.page_size, 50);
    assert_eq!(
        query.filter.levels,
        vec![EventLevel::Error, EventLevel::Critical]
    );
    assert_eq!(
        query.filter.providers,
        vec!["Disk", "Service Control Manager"]
    );
    assert_eq!(query.filter.event_ids, vec![7036, 41]);
    assert!(query.filter.since.is_some() && query.filter.until.is_some());

    let next = app
        .get(
            &format!("/machines/{id}/event-logs?log=system&page_size=50&cursor=71"),
            &token,
        )
        .await;
    next.expect(StatusCode::OK);
    assert_eq!(next.json()["records"][0]["record_id"], 70);
    assert_eq!(
        queries(&app, &f)[1].cursor.map(|c| c.before_record_id),
        Some(71)
    );

    // Une taille démesurée est bornée par l'agent (lot 3 critère 3).
    let big = app
        .get(
            &format!("/machines/{id}/event-logs?log=application&page_size=50000"),
            &token,
        )
        .await;
    big.expect(StatusCode::OK);
    assert!(big.json()["page_size"].as_u64().expect("taille") <= 1000);

    // Canal applicatif.
    let channel = app
        .get(
            &format!(
                "/machines/{id}/event-logs?log=channel&channel=Microsoft-Windows-PowerShell/Operational"
            ),
            &token,
        )
        .await;
    channel.expect(StatusCode::OK);
    assert_eq!(
        queries(&app, &f).last().expect("requête").log,
        EventLogName::Channel("Microsoft-Windows-PowerShell/Operational".into())
    );

    // Filtres invalides : 400, rien n'est envoyé à l'agent.
    let before = queries(&app, &f).len();
    for bad in [
        "log=system&levels=grave",
        "log=system&event_ids=abc",
        "log=system&since=hier",
        "log=channel",
        "log=system&channel=Autre",
        "log=inconnu",
    ] {
        let resp = app
            .get(&format!("/machines/{id}/event-logs?{bad}"), &token)
            .await;
        resp.expect(StatusCode::BAD_REQUEST);
    }
    assert_eq!(queries(&app, &f).len(), before);
}

/// Lot 3 critère 5 : *Security* exige un droit distinct, et chaque lecture est auditée.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_journal_security_exige_son_droit_et_sa_lecture_est_auditee() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    seed(&app, 10);
    let id = f.machine.id;
    let uri = format!("/machines/{id}/event-logs?log=security");

    for role in ["viewer", "technician"] {
        let token = app.token(&f.org, &random_user(), role);
        // Les autres journaux lui sont ouverts…
        app.get(&format!("/machines/{id}/event-logs?log=system"), &token)
            .await
            .expect(StatusCode::OK);
        // … pas Security, ni en lecture ni en export.
        let resp = app.get(&uri, &token).await;
        resp.expect(StatusCode::FORBIDDEN);
        assert_eq!(resp.code(), "forbidden");
        app.get(
            &format!("/machines/{id}/event-logs/export?format=csv&log=security"),
            &token,
        )
        .await
        .expect(StatusCode::FORBIDDEN);
    }
    assert!(
        queries(&app, &f)
            .iter()
            .all(|q| q.log != EventLogName::Security),
        "aucune requête Security ne doit partir vers l'agent"
    );

    let admin = random_user();
    let token = app.token(&f.org, &admin, "admin");
    let resp = app.get(&uri, &token).await;
    resp.expect(StatusCode::OK);
    assert_eq!(
        resp.json()["records"].as_array().expect("records").len(),
        10
    );

    let audit = app
        .db
        .list_audit(&f.scope, rmm_server_core::PageRequest::first(200))
        .await
        .expect("audit")
        .items;
    let reads: Vec<_> = audit
        .iter()
        .filter(|e| e.action == "eventlog.security.read")
        .collect();
    let denied = reads
        .iter()
        .filter(|e| e.outcome == rmm_server_core::Outcome::Denied)
        .count();
    assert_eq!(denied, 4, "deux rôles × lecture et export refusés");
    let success = reads
        .iter()
        .find(|e| e.outcome == rmm_server_core::Outcome::Success)
        .expect("lecture réussie auditée");
    assert_eq!(success.actor_id, admin);
    assert_eq!(success.target_id.as_deref(), Some(id.to_string().as_str()));
    assert_eq!(success.details["records"], 10);
    assert_eq!(
        success.source_ip.map(|ip| ip.to_string()).as_deref(),
        Some(PEER)
    );
}

/// Lot 3 critère 5 : un canal libre qui nomme le journal *Security* (casse, blancs) est ce journal :
/// même droit, même audit, et l'agent ne reçoit jamais de canal libre qu'il ramènerait à Security.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_canal_libre_nommant_security_exige_le_meme_droit() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    seed(&app, 10);
    let id = f.machine.id;
    let variants = ["security", "SECURITY", "%20Security%20", "Security"];

    for role in ["viewer", "technician"] {
        let token = app.token(&f.org, &random_user(), role);
        for channel in variants {
            let resp = app
                .get(
                    &format!("/machines/{id}/event-logs?log=channel&channel={channel}"),
                    &token,
                )
                .await;
            resp.expect(StatusCode::FORBIDDEN);
            assert_eq!(resp.code(), "forbidden", "{role} {channel}");
            app.get(
                &format!(
                    "/machines/{id}/event-logs/export?format=csv&log=channel&channel={channel}"
                ),
                &token,
            )
            .await
            .expect(StatusCode::FORBIDDEN);
        }
    }
    assert!(
        queries(&app, &f).is_empty(),
        "aucune requête ne doit partir vers l'agent"
    );
    let denied = app
        .db
        .list_audit(&f.scope, rmm_server_core::PageRequest::first(200))
        .await
        .expect("audit")
        .items
        .into_iter()
        .filter(|e| {
            e.action == "eventlog.security.read" && e.outcome == rmm_server_core::Outcome::Denied
        })
        .count();
    assert_eq!(
        denied,
        2 * variants.len() * 2,
        "rôles × variantes × lecture et export"
    );

    // Avec le droit : l'agent reçoit le journal Security, et la lecture est auditée.
    let token = app.token(&f.org, &random_user(), "admin");
    app.get(
        &format!("/machines/{id}/event-logs?log=channel&channel=%20security"),
        &token,
    )
    .await
    .expect(StatusCode::OK);
    let sent = queries(&app, &f);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].log, EventLogName::Security);
    let audit = app
        .db
        .list_audit(&f.scope, rmm_server_core::PageRequest::first(200))
        .await
        .expect("audit")
        .items;
    assert!(
        audit.iter().any(|e| e.action == "eventlog.security.read"
            && e.outcome == rmm_server_core::Outcome::Success),
        "lecture réussie auditée"
    );
}

/// Lot 3 critère 4 : export CSV et JSON avec les champs d'origine, audité.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn l_export_csv_et_json_garde_les_champs_d_origine() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    seed(&app, 1_500);
    let id = f.machine.id;
    let token = app.token(&f.org, &random_user(), "technician");

    let json = app
        .get(
            &format!("/machines/{id}/event-logs/export?format=json&log=system&max_records=1200"),
            &token,
        )
        .await;
    json.expect(StatusCode::OK);
    assert!(
        json.headers["content-type"]
            .to_str()
            .expect("type")
            .starts_with("application/json")
    );
    assert!(
        json.headers["content-disposition"]
            .to_str()
            .expect("disposition")
            .contains("attachment; filename=\"PC-01-System.json\"")
    );
    let records: Vec<Value> = serde_json::from_slice(&json.body).expect("tableau JSON");
    assert_eq!(records.len(), 1200, "deux pages de l'agent (1000 + 200)");
    let first = &records[0];
    for field in [
        "record_id",
        "log",
        "provider",
        "event_id",
        "level",
        "time_created",
        "computer",
        "message",
        "raw_xml",
    ] {
        assert!(first.get(field).is_some(), "champ {field} absent");
    }
    assert_eq!(first["record_id"], 1500);
    assert_eq!(
        first["raw_xml"],
        "<Event><System><EventRecordID>1500</EventRecordID></System></Event>"
    );
    let pages = queries(&app, &f);
    assert_eq!(pages.len(), 2);
    assert!(pages.iter().all(|q| q.page_size <= 1000));

    let csv = app
        .get(
            &format!(
                "/machines/{id}/event-logs/export?format=csv&log=system&levels=error&max_records=5"
            ),
            &token,
        )
        .await;
    csv.expect(StatusCode::OK);
    assert!(
        csv.headers["content-type"]
            .to_str()
            .expect("type")
            .starts_with("text/csv")
    );
    let text = csv.text();
    let mut lines = text.split("\r\n");
    assert_eq!(
        lines.next(),
        Some(
            "record_id,log,provider,event_id,level,time_created,computer,user_sid,task,keywords,message,raw_xml,reduced"
        )
    );
    let row = lines.next().expect("ligne");
    assert!(
        row.starts_with("1500,System,Service Control Manager,7036,"),
        "{row}"
    );
    assert!(row.contains("\"événement 1500, \"\"cité\"\"\""), "{row}");
    assert_eq!(text.matches("\r\n").count(), 6, "en-tête + 5 événements");

    let audit = audit_actions(&app, &f.scope).await;
    assert_eq!(
        audit
            .iter()
            .filter(|(a, _, _)| a == "eventlog.export")
            .count(),
        2
    );
}

/// #104 : un événement que l'agent n'a pas su analyser arrive réduit, date illisible. Le serveur
/// relaie ses marqueurs à la console et à l'export, et un événement complet (ou d'un agent qui ne
/// connaît pas ces marqueurs) reste marqué complet.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_evenement_reduit_est_relaye_avec_ses_marqueurs() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    let complete = event_record(1, EventLevel::Information, "complet");
    let reduced = rmm_protocol::eventlog::EventRecord {
        provider: "Test".into(),
        event_id: 0,
        time_created: time::OffsetDateTime::UNIX_EPOCH,
        message: None,
        raw_xml: "<Event><System><EventRecordID>2</EventRecordID>".into(),
        reduced: true,
        time_unknown: true,
        ..event_record(2, EventLevel::Information, "")
    };
    app.hub.set_event_records(vec![complete, reduced]);
    // Technicien : lecture et export.
    let token = app.token(&f.org, &random_user(), "technician");
    let id = f.machine.id;

    let page = app
        .get(&format!("/machines/{id}/event-logs?log=system"), &token)
        .await;
    page.expect(StatusCode::OK);
    let page = page.json();
    let records = page["records"].as_array().expect("records");
    assert_eq!(records.len(), 2);
    assert_eq!(records[0]["record_id"], 2);
    assert_eq!(records[0]["reduced"], true);
    assert_eq!(records[0]["time_unknown"], true);
    assert_eq!(records[0]["provider"], "Test");
    assert_eq!(records[1]["record_id"], 1);
    assert_eq!(records[1]["reduced"], false);
    assert_eq!(records[1]["time_unknown"], false);

    let csv = app
        .get(
            &format!("/machines/{id}/event-logs/export?format=csv&log=system"),
            &token,
        )
        .await;
    csv.expect(StatusCode::OK);
    let text = csv.text();
    let row = text.split("\r\n").nth(1).expect("ligne");
    assert!(
        row.starts_with("2,System,Test,0,information,,PC-01,"),
        "{row}"
    );
    assert!(row.ends_with(",true"), "{row}");
    assert!(!row.contains("1970"), "{row}");

    let json = app
        .get(
            &format!("/machines/{id}/event-logs/export?format=json&log=system"),
            &token,
        )
        .await;
    json.expect(StatusCode::OK);
    let exported: Vec<Value> = serde_json::from_slice(&json.body).expect("tableau JSON");
    assert_eq!(exported[0]["reduced"], true);
    assert_eq!(exported[0]["time_unknown"], true);
    assert!(
        exported[1].get("reduced").is_none(),
        "complet : pas de marqueur"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_machine_hors_ligne_est_signalee() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    app.hub.set_online(f.agent(), false);
    app.db
        .set_machine_status(&f.scope, f.machine.id, MachineStatus::Offline, None)
        .await
        .expect("hors ligne");
    let token = app.token(&f.org, &random_user(), "admin");
    let resp = app
        .get(
            &format!("/machines/{}/event-logs?log=system", f.machine.id),
            &token,
        )
        .await;
    resp.expect(StatusCode::CONFLICT);
    assert_eq!(resp.code(), "machine_offline");
    // Lecture Security échouée : auditée comme échec.
    let resp = app
        .get(
            &format!("/machines/{}/event-logs?log=security", f.machine.id),
            &token,
        )
        .await;
    resp.expect(StatusCode::CONFLICT);
    let audit = app
        .db
        .list_audit(&f.scope, rmm_server_core::PageRequest::first(50))
        .await
        .expect("audit")
        .items;
    assert!(
        audit.iter().any(|e| e.action == "eventlog.security.read"
            && e.outcome == rmm_server_core::Outcome::Failure)
    );
}

/// Journal absent ou désactivé sur le poste : l'agent répond `not_found` ; l'API rend
/// `409 log_unavailable` avec le message de l'agent, et non une panne `agent_error`. Les autres
/// erreurs de l'agent restent `502 agent_error`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_journal_desactive_chez_l_agent_est_signale_log_unavailable() {
    use rmm_protocol::messages::{AgentError, AgentErrorCode};

    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    let token = app.token(&f.org, &random_user(), "admin");
    let message = "journal Microsoft-Windows-PowerShell/Operational désactivé sur ce poste";
    app.hub.set_event_log_error(Some(AgentError {
        code: AgentErrorCode::NotFound,
        message: message.into(),
    }));
    for uri in [
        format!(
            "/machines/{}/event-logs?log=channel&channel=Microsoft-Windows-PowerShell/Operational",
            f.machine.id
        ),
        format!(
            "/machines/{}/event-logs/export?format=csv&log=system",
            f.machine.id
        ),
    ] {
        let resp = app.get(&uri, &token).await;
        resp.expect(StatusCode::CONFLICT);
        assert_eq!(resp.code(), "log_unavailable", "{uri}");
        assert_eq!(resp.json()["message"], message, "{uri}");
    }

    app.hub.set_event_log_error(Some(AgentError {
        code: AgentErrorCode::Internal,
        message: "EvtQuery a échoué".into(),
    }));
    let resp = app
        .get(
            &format!("/machines/{}/event-logs?log=system", f.machine.id),
            &token,
        )
        .await;
    resp.expect(StatusCode::BAD_GATEWAY);
    assert_eq!(resp.code(), "agent_error");
}

/// Décision du commanditaire (2026-11-27) : `ForwardedEvents` (événements transférés d'autres
/// postes, *Security* compris) exige le droit de *Security* et sa lecture est auditée de même,
/// quelle que soit l'écriture du nom (blancs, casse). Rien ne part vers l'agent sans le droit.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn forwarded_events_exige_le_droit_de_security_et_sa_lecture_est_auditee() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    seed(&app, 5);
    let id = f.machine.id;
    let variants = [
        "ForwardedEvents",
        "forwardedevents",
        "Forwarded%20Events",
        "%20FORWARDED%20EVENTS%20",
    ];

    for role in ["viewer", "technician"] {
        let token = app.token(&f.org, &random_user(), role);
        for channel in variants {
            let resp = app
                .get(
                    &format!("/machines/{id}/event-logs?log=channel&channel={channel}"),
                    &token,
                )
                .await;
            resp.expect(StatusCode::FORBIDDEN);
            assert_eq!(resp.code(), "forbidden", "{role} {channel}");
            app.get(
                &format!(
                    "/machines/{id}/event-logs/export?format=csv&log=channel&channel={channel}"
                ),
                &token,
            )
            .await
            .expect(StatusCode::FORBIDDEN);
        }
    }
    assert!(
        queries(&app, &f).is_empty(),
        "aucune requête ne doit partir vers l'agent"
    );
    let denied = app
        .db
        .list_audit(&f.scope, rmm_server_core::PageRequest::first(200))
        .await
        .expect("audit")
        .items
        .into_iter()
        .filter(|e| {
            e.action == "eventlog.security.read" && e.outcome == rmm_server_core::Outcome::Denied
        })
        .count();
    assert_eq!(
        denied,
        2 * variants.len() * 2,
        "rôles × variantes × lecture et export"
    );

    // Avec le droit : lecture et export acceptés, nom canonique transmis, lectures auditées.
    let token = app.token(&f.org, &random_user(), "admin");
    app.get(
        &format!("/machines/{id}/event-logs?log=channel&channel=Forwarded%20Events"),
        &token,
    )
    .await
    .expect(StatusCode::OK);
    app.get(
        &format!(
            "/machines/{id}/event-logs/export?format=json&log=channel&channel=forwardedevents"
        ),
        &token,
    )
    .await
    .expect(StatusCode::OK);
    let sent = queries(&app, &f);
    assert!(!sent.is_empty());
    assert!(
        sent.iter()
            .all(|q| q.log == EventLogName::Channel("ForwardedEvents".into())),
        "{sent:?}"
    );
    let granted: Vec<_> = app
        .db
        .list_audit(&f.scope, rmm_server_core::PageRequest::first(200))
        .await
        .expect("audit")
        .items
        .into_iter()
        .filter(|e| {
            e.action == "eventlog.security.read" && e.outcome == rmm_server_core::Outcome::Success
        })
        .collect();
    assert_eq!(granted.len(), 2, "lecture et export audités");
    assert!(
        granted
            .iter()
            .all(|e| e.details["log"] == "ForwardedEvents"),
        "{granted:?}"
    );

    // Un autre canal libre n'exige pas ce droit.
    let viewer = app.token(&f.org, &random_user(), "viewer");
    app.get(
        &format!(
            "/machines/{id}/event-logs?log=channel&channel=Microsoft-Windows-PowerShell/Operational"
        ),
        &viewer,
    )
    .await
    .expect(StatusCode::OK);
}

// ---------------------------------------------------------------- #114 : export borné

/// Échecs d'export audités (`eventlog.export`, `failure`), avec le code d'erreur.
async fn export_failures(app: &TestApp, f: &Fleet) -> Vec<String> {
    app.db
        .list_audit(&f.scope, rmm_server_core::PageRequest::first(200))
        .await
        .expect("audit")
        .items
        .into_iter()
        .filter(|e| e.action == "eventlog.export" && e.outcome == rmm_server_core::Outcome::Failure)
        .map(|e| e.details["error"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// #114 : un agent qui gonfle chaque page (1 Mio de XML, curseurs qui reculent bien) n'accumule pas
/// en mémoire au-delà du volume maximal ; l'export échoue, audité.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_export_s_arrete_au_volume_maximal_quel_que_soit_l_agent() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    app.hub.set_rogue_event_log(Some(RogueEventLog {
        raw_xml_bytes: 1024 * 1024,
        ..RogueEventLog::default()
    }));
    let token = app.token(&f.org, &random_user(), "viewer");
    let id = f.machine.id;

    let resp = app
        .get(
            &format!("/machines/{id}/event-logs/export?format=json&log=system&max_records=50"),
            &token,
        )
        .await;
    resp.expect(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(resp.json()["code"], "export_too_large");
    let pages = queries(&app, &f).len();
    let most = EXPORT_MAX_BYTES / (1024 * 1024) + 1;
    assert!(pages <= most, "{pages} pages lues, {most} au plus");
    assert_eq!(export_failures(&app, &f).await, vec!["export_too_large"]);
}

/// #151 : l'agent borne ses pages en octets et peut en rendre de plus courtes que demandé, avec un
/// curseur. L'export continue jusqu'au nombre demandé, sans prendre une page courte pour la fin.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_export_continue_apres_une_page_plus_courte_que_demande() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    app.hub.set_rogue_event_log(Some(RogueEventLog::default()));
    let token = app.token(&f.org, &random_user(), "viewer");
    let id = f.machine.id;

    let resp = app
        .get(
            &format!("/machines/{id}/event-logs/export?format=json&log=system&max_records=5"),
            &token,
        )
        .await;
    resp.expect(StatusCode::OK);
    let records: Vec<Value> = serde_json::from_slice(&resp.body).expect("tableau JSON");
    assert_eq!(records.len(), 5);
    assert_eq!(queries(&app, &f).len(), 5, "un événement par page");
}

/// #114 (scénario de l'audit) : un agent qui rend toujours le même curseur ne fait pas tourner
/// l'export : la page est refusée dès qu'elle ne recule pas.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_curseur_qui_ne_recule_pas_arrete_l_export() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    app.hub.set_rogue_event_log(Some(RogueEventLog {
        same_cursor: true,
        ..RogueEventLog::default()
    }));
    let token = app.token(&f.org, &random_user(), "viewer");
    let id = f.machine.id;

    let resp = app
        .get(
            &format!("/machines/{id}/event-logs/export?format=csv&log=system&max_records=50"),
            &token,
        )
        .await;
    resp.expect(StatusCode::BAD_GATEWAY);
    assert_eq!(resp.json()["code"], "agent_unexpected_reply");
    assert_eq!(queries(&app, &f).len(), 2, "arrêt à la deuxième page");
    assert_eq!(
        export_failures(&app, &f).await,
        vec!["agent_unexpected_reply"]
    );
}

/// #114 : une page plus longue que la taille demandée (1 001 événements pour 1 000) est refusée, à
/// l'export comme à la lecture.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_page_plus_longue_que_demande_est_refusee() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    app.hub.set_rogue_event_log(Some(RogueEventLog {
        records: 1_001,
        ..RogueEventLog::default()
    }));
    let token = app.token(&f.org, &random_user(), "viewer");
    let id = f.machine.id;

    let resp = app
        .get(
            &format!("/machines/{id}/event-logs/export?format=json&log=system"),
            &token,
        )
        .await;
    resp.expect(StatusCode::BAD_GATEWAY);
    assert_eq!(resp.json()["code"], "agent_unexpected_reply");
    let sent = queries(&app, &f);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].page_size, 1_000);
    assert_eq!(
        export_failures(&app, &f).await,
        vec!["agent_unexpected_reply"]
    );

    app.hub.set_rogue_event_log(Some(RogueEventLog {
        records: 11,
        ..RogueEventLog::default()
    }));
    let read = app
        .get(
            &format!("/machines/{id}/event-logs?log=system&page_size=10"),
            &token,
        )
        .await;
    read.expect(StatusCode::BAD_GATEWAY);
    assert_eq!(read.json()["code"], "agent_unexpected_reply");
}

/// #114 : un agent lent ne garde pas un export ouvert au-delà de sa durée maximale.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_export_s_arrete_a_sa_duree_maximale() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    app.hub.set_rogue_event_log(Some(RogueEventLog {
        delay: std::time::Duration::from_millis(400),
        ..RogueEventLog::default()
    }));
    let token = app.token(&f.org, &random_user(), "viewer");
    let id = f.machine.id;

    let started = std::time::Instant::now();
    let resp = app
        .get(
            &format!("/machines/{id}/event-logs/export?format=csv&log=system&max_records=20"),
            &token,
        )
        .await;
    let elapsed = started.elapsed();
    resp.expect(StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(resp.json()["code"], "export_timeout");
    assert!(
        elapsed < EXPORT_TIMEOUT + std::time::Duration::from_secs(1),
        "{elapsed:?}"
    );
    assert_eq!(export_failures(&app, &f).await, vec!["export_timeout"]);
}

/// #114 : un seul export à la fois par machine ; le second est refusé (audité), une autre machine
/// n'est pas gênée, et la machine se libère à la fin du premier.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn deux_exports_simultanes_sur_une_machine_le_second_est_refuse() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    let other = fleet(&app, "PC-02").await;
    app.hub.set_rogue_event_log(Some(RogueEventLog {
        delay: std::time::Duration::from_millis(300),
        ..RogueEventLog::default()
    }));
    let token = app.token(&f.org, &random_user(), "viewer");
    let other_token = app.token(&other.org, &random_user(), "viewer");
    let uri = |id| format!("/machines/{id}/event-logs/export?format=csv&log=system&max_records=4");
    let (id, other_id) = (f.machine.id, other.machine.id);
    let (here, there) = (uri(id), uri(other_id));

    let (first, second, elsewhere) = tokio::join!(
        app.get(&here, &token),
        async {
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            app.get(&here, &token).await
        },
        async {
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            app.get(&there, &other_token).await
        },
    );
    first.expect(StatusCode::OK);
    assert_eq!(
        first.text().matches("\r\n").count(),
        5,
        "en-tête + 4 événements"
    );
    second.expect(StatusCode::CONFLICT);
    assert_eq!(second.json()["code"], "export_in_progress");
    elsewhere.expect(StatusCode::OK);
    assert_eq!(export_failures(&app, &f).await, vec!["export_in_progress"]);

    app.hub.set_rogue_event_log(None);
    seed(&app, 3);
    app.get(&here, &token).await.expect(StatusCode::OK);
}

/// #303 : au-delà de deux exports simultanés, une organisation est refusée (`exports_busy`, audité),
/// quelle que soit la machine ; une autre organisation obtient encore la dernière place de
/// l'instance, puis l'instance pleine refuse tout le monde. Les places se rendent à la fin.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn les_exports_simultanes_sont_plafonnes_par_organisation_et_pour_l_instance() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    let mut machines = vec![f.machine.clone()];
    machines.extend(enroll(&app, &f.scope, &f.group, &["PC-02".into(), "PC-03".into()]).await);
    let other = fleet(&app, "PC-B1").await;
    let late = fleet(&app, "PC-C1").await;
    // Un export dont la requête est chez l'agent tient sa place : la barrière la lui fait garder
    // jusqu'à ce que les refus attendus soient tombés. Une seule page suffit (4 événements demandés),
    // l'échéance de l'export n'est donc pas relue après l'ouverture.
    let gate = ReplyGate::new();
    app.hub.set_rogue_event_log(Some(RogueEventLog {
        records: 4,
        gate: Some(gate.clone()),
        ..RogueEventLog::default()
    }));
    let token = app.token(&f.org, &random_user(), "viewer");
    let other_token = app.token(&other.org, &random_user(), "viewer");
    let late_token = app.token(&late.org, &random_user(), "viewer");
    let uri = |id| format!("/machines/{id}/event-logs/export?format=csv&log=system&max_records=4");
    let (first, second, third) = (
        uri(machines[0].id),
        uri(machines[1].id),
        uri(machines[2].id),
    );
    let (elsewhere, latest) = (uri(other.machine.id), uri(late.machine.id));

    let refusals = async {
        // Deux places prises sur trois : seul le plafond de l'organisation peut refuser le troisième.
        gate.arrivals(2).await;
        let a3 = app.get(&third, &token).await;
        let (b1, c1) = tokio::join!(app.get(&elsewhere, &other_token), async {
            // L'autre organisation a pris la dernière place : l'instance est pleine.
            gate.arrivals(3).await;
            let c1 = app.get(&latest, &late_token).await;
            gate.open();
            c1
        });
        (a3, b1, c1)
    };
    // Garde-fou, pas un ordonnancement : un export refusé ou admis à tort laisserait la barrière
    // fermée ; le test échoue alors au lieu de bloquer le job.
    let (a1, a2, (a3, b1, c1)) = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        tokio::join!(app.get(&first, &token), app.get(&second, &token), refusals)
    })
    .await
    .expect("places prises puis refus attendus, barrière ouverte");
    a1.expect(StatusCode::OK);
    a2.expect(StatusCode::OK);
    a3.expect(StatusCode::CONFLICT);
    assert_eq!(a3.json()["code"], "exports_busy");
    b1.expect(StatusCode::OK);
    c1.expect(StatusCode::CONFLICT);
    assert_eq!(c1.json()["code"], "exports_busy");
    assert_eq!(export_failures(&app, &f).await, vec!["exports_busy"]);
    assert_eq!(export_failures(&app, &late).await, vec!["exports_busy"]);

    // Places rendues : la troisième machine s'exporte.
    app.hub.set_rogue_event_log(None);
    seed(&app, 3);
    app.get(&third, &token).await.expect(StatusCode::OK);
}
