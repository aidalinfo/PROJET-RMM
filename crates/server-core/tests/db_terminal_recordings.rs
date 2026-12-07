//! Enregistrement du contenu des sessions terminal (ADR 0024) : réglage activé par défaut et audité,
//! lots dans l'ordre avec leurs compteurs, clôture, filtres de la liste, lots en ajout seul, purge de
//! rétention (lots compris).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use common::*;
use rmm_protocol::command::{ExecContext, Shell};
use rmm_server_core::repo::terminal_recordings::{
    NewTerminalRecording, RecordingProgress, TerminalRecordingFilter,
};
use rmm_server_core::{Database, MachineId, OrgId, OrgRole, OrgScope, PageRequest};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

fn recording(machine: MachineId, opened_at: OffsetDateTime) -> NewTerminalRecording {
    NewTerminalRecording {
        id: Uuid::new_v4(),
        machine_id: machine,
        opened_at,
        shell: Shell::Bash,
        context: ExecContext::LoggedOnUser,
        cols: 100,
        rows: 40,
    }
}

/// Connexion directe, pour vérifier ce que la couche d'accès ne permet pas (modifier un lot).
async fn sqlx_pool() -> sqlx::PgPool {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    sqlx::PgPool::connect(&url).await.expect("connexion")
}

/// Tous les lots d'un enregistrement, lus un à un comme la relecture de l'API.
async fn all_chunks(db: &Database, scope: &OrgScope, id: Uuid) -> Vec<Vec<u8>> {
    let mut chunks = Vec::new();
    let mut after = None;
    while let Some((seq, data)) = db
        .next_terminal_recording_chunk(scope, id, after)
        .await
        .expect("lot suivant")
    {
        chunks.push(data);
        after = Some(seq);
    }
    chunks
}

async fn audit_actions(db: &Database, org: &OrgId) -> Vec<(String, serde_json::Value)> {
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
async fn le_reglage_est_active_par_defaut_et_chaque_changement_est_audite() {
    let db = database().await;
    let org = random_org();
    let admin = user_scope(&org, OrgRole::Admin);
    assert!(
        db.terminal_recording_enabled(&admin)
            .await
            .expect("réglage")
    );
    db.set_terminal_recording_enabled(&admin, false)
        .await
        .expect("coupé");
    assert!(
        !db.terminal_recording_enabled(&admin)
            .await
            .expect("réglage")
    );
    db.set_terminal_recording_enabled(&admin, true)
        .await
        .expect("rétabli");
    assert!(
        db.terminal_recording_enabled(&admin)
            .await
            .expect("réglage")
    );
    let updates: Vec<serde_json::Value> = audit_actions(&db, &org)
        .await
        .into_iter()
        .filter(|(action, _)| action == "terminal_recording.update")
        .map(|(_, details)| details)
        .collect();
    // Du plus récent au plus ancien.
    assert_eq!(
        updates,
        [
            serde_json::json!({ "enabled": true, "previous": false }),
            serde_json::json!({ "enabled": false, "previous": true }),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_enregistrement_s_ecrit_par_lots_se_clot_et_se_relit_dans_l_ordre() {
    let db = database().await;
    let org = random_org();
    let scope = owner(&org);
    let group = group(&db, &scope, "Atelier").await;
    let machine = enrolled_machine(&db, &scope, &group, "PC-REC")
        .await
        .machine
        .id;
    let technician = user_scope(&org, OrgRole::Technician);
    let new = recording(machine, OffsetDateTime::now_utc());
    db.create_terminal_recording(&technician, &new)
        .await
        .expect("ouvert");

    // Lots écrits dans le désordre : la lecture suit `seq`.
    let progress = |out, input| RecordingProgress {
        bytes_out: out,
        bytes_in: input,
        truncated: false,
    };
    db.append_terminal_recording_chunk(&technician, new.id, 1, b"deux\n", progress(8, 2))
        .await
        .expect("lot 1");
    db.append_terminal_recording_chunk(&technician, new.id, 0, b"un\n", progress(4, 1))
        .await
        .expect("lot 0");
    assert_eq!(
        all_chunks(&db, &scope, new.id).await,
        vec![b"un\n".to_vec(), b"deux\n".to_vec()]
    );
    // Lecture lot par lot : après le dernier, plus rien ; après le premier, le second seul.
    assert_eq!(
        db.next_terminal_recording_chunk(&scope, new.id, Some(0))
            .await
            .expect("lot après 0"),
        Some((1, b"deux\n".to_vec()))
    );
    assert_eq!(
        db.next_terminal_recording_chunk(&scope, new.id, Some(1))
            .await
            .expect("après le dernier"),
        None
    );
    assert!(matches!(
        db.next_terminal_recording_chunk(&scope, Uuid::new_v4(), None)
            .await,
        Err(rmm_server_core::Error::NotFound)
    ));
    // Un même numéro de lot ne s'écrit pas deux fois.
    assert!(
        db.append_terminal_recording_chunk(&technician, new.id, 1, b"bis\n", progress(9, 2))
            .await
            .is_err()
    );

    let open = db
        .get_terminal_recording(&scope, new.id)
        .await
        .expect("métadonnées");
    assert_eq!(open.opened_by, technician.actor().id());
    assert_eq!(open.machine_name.as_deref(), Some("PC-REC"));
    assert_eq!((open.cols, open.rows), (100, 40));
    assert_eq!(open.shell, Shell::Bash);
    assert_eq!(open.context, ExecContext::LoggedOnUser);
    assert!(open.closed_at.is_none());

    db.close_terminal_recording(
        &technician,
        new.id,
        RecordingProgress {
            bytes_out: 12,
            bytes_in: 3,
            truncated: true,
        },
    )
    .await
    .expect("clos");
    let closed = db
        .get_terminal_recording(&scope, new.id)
        .await
        .expect("métadonnées");
    assert!(closed.closed_at.is_some());
    assert_eq!((closed.bytes_out, closed.bytes_in), (12, 3));
    assert!(closed.truncated);
    // Tronqué ne repasse jamais à faux.
    db.close_terminal_recording(&technician, new.id, progress(12, 3))
        .await
        .expect("clos de nouveau");
    assert!(
        db.get_terminal_recording(&scope, new.id)
            .await
            .expect("métadonnées")
            .truncated
    );

    // Écrire un lot n'est pas une action journalisée ; ni l'ouverture, ni la clôture.
    assert!(
        audit_actions(&db, &org)
            .await
            .iter()
            .all(|(action, _)| !action.starts_with("terminal"))
    );

    // Les lots sont en ajout seul.
    let pool = sqlx_pool().await;
    let updated =
        sqlx::query("UPDATE rmm.terminal_recording_chunks SET data = 'x' WHERE recording_id = $1")
            .bind(new.id)
            .execute(&pool)
            .await;
    assert!(updated.is_err(), "un lot ne se modifie pas");

    // Inconnu : introuvable.
    assert!(matches!(
        db.get_terminal_recording(&scope, Uuid::new_v4()).await,
        Err(rmm_server_core::Error::NotFound)
    ));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_liste_se_filtre_par_machine_utilisateur_et_dates() {
    let db = database().await;
    let org = random_org();
    let scope = owner(&org);
    let group = group(&db, &scope, "Siège").await;
    let pc1 = enrolled_machine(&db, &scope, &group, "PC-1")
        .await
        .machine
        .id;
    let pc2 = enrolled_machine(&db, &scope, &group, "PC-2")
        .await
        .machine
        .id;
    let alice = user_scope(&org, OrgRole::Technician);
    let now = OffsetDateTime::now_utc();
    let old = recording(pc1, now - Duration::days(3));
    let recent = recording(pc2, now - Duration::hours(1));
    db.create_terminal_recording(&alice, &old)
        .await
        .expect("ancien");
    db.create_terminal_recording(&scope, &recent)
        .await
        .expect("récent");

    let list = |filter: TerminalRecordingFilter| {
        let db = db.clone();
        let scope = scope.clone();
        async move {
            db.list_terminal_recordings(&scope, &filter, PageRequest::first(50))
                .await
                .expect("liste")
                .items
                .into_iter()
                .map(|r| r.id)
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(
        list(TerminalRecordingFilter::default()).await,
        [recent.id, old.id],
        "du plus récent au plus ancien"
    );
    assert_eq!(
        list(TerminalRecordingFilter {
            machine_id: Some(pc1),
            ..TerminalRecordingFilter::default()
        })
        .await,
        [old.id]
    );
    assert_eq!(
        list(TerminalRecordingFilter {
            opened_by: Some(alice.actor().id()),
            ..TerminalRecordingFilter::default()
        })
        .await,
        [old.id]
    );
    assert_eq!(
        list(TerminalRecordingFilter {
            since: Some(now - Duration::days(1)),
            ..TerminalRecordingFilter::default()
        })
        .await,
        [recent.id]
    );
    assert_eq!(
        list(TerminalRecordingFilter {
            until: Some(now - Duration::days(1)),
            ..TerminalRecordingFilter::default()
        })
        .await,
        [old.id]
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_purge_supprime_les_enregistrements_hors_retention_et_leurs_lots() {
    let db = database().await;
    let org = random_org();
    let scope = owner(&org);
    let group = group(&db, &scope, "Purge").await;
    let machine = enrolled_machine(&db, &scope, &group, "PC-PURGE")
        .await
        .machine
        .id;
    let now = OffsetDateTime::now_utc();
    let expired = recording(machine, now - Duration::days(400));
    let kept = recording(machine, now - Duration::days(10));
    for rec in [&expired, &kept] {
        db.create_terminal_recording(&scope, rec)
            .await
            .expect("ouvert");
        db.append_terminal_recording_chunk(
            &scope,
            rec.id,
            0,
            b"[0,\"o\",\"\"]\n",
            RecordingProgress::default(),
        )
        .await
        .expect("lot");
    }
    let deleted = db
        .purge_terminal_recordings_older_than(365)
        .await
        .expect("purge");
    assert!(deleted >= 1);
    assert!(matches!(
        db.get_terminal_recording(&scope, expired.id).await,
        Err(rmm_server_core::Error::NotFound)
    ));
    let pool = sqlx_pool().await;
    let orphan_chunks: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM rmm.terminal_recording_chunks WHERE recording_id = $1",
    )
    .bind(expired.id)
    .fetch_one(&pool)
    .await
    .expect("comptage");
    assert_eq!(orphan_chunks, 0, "les lots partent avec l'enregistrement");
    assert_eq!(all_chunks(&db, &scope, kept.id).await.len(), 1);
}
