//! Campagnes de mise à jour d'agent (mécanisme 7) contre une vraie base : historique jamais réécrit
//! par une tentative plus récente, échéance des campagnes, téléchargement refusé d'une version
//! retirée. Le retrait entre organisations est dans le test C3 (`c3_etancheite.rs`).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use common::*;
use rmm_protocol::handshake::{Arch, OsFamily};
use rmm_protocol::update::{UpdateState, UpdateStatus};
use rmm_server_core::repo::agent_updates::{
    AgentRelease, Campaign, CampaignStatus, CampaignTargets, DEFAULT_DEADLINE_HOURS,
    MAX_RUNNING_CAMPAIGNS_PER_ORG, NewAgentRelease, NewCampaign, ReleaseKind, UpdateTargetStatus,
};
use rmm_server_core::repo::machines::MachineStatus;
use rmm_server_core::store::StoredFile;
use rmm_server_core::{Database, Error, MachineId, OrgScope, PageRequest, UpdateCampaignId};
use time::{Duration, OffsetDateTime};

fn unique_version(prefix: &str) -> String {
    format!(
        "{prefix}.{}",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    )
}

async fn publish(db: &Database, scope: &OrgScope, version: &str, sha256: [u8; 32]) -> AgentRelease {
    db.publish_agent_release(
        scope,
        NewAgentRelease {
            version: version.to_owned(),
            os_family: OsFamily::Windows,
            arch: Arch::X86_64,
            kind: ReleaseKind::Binary,
            file_name: "rmm-agent.exe".into(),
            notes: String::new(),
            update_signature: None,
        },
        StoredFile { sha256, size: 10 },
    )
    .await
    .expect("version publiée")
}

fn campaign_for(version: &str, machine: MachineId, deadline_hours: Option<u32>) -> NewCampaign {
    NewCampaign {
        name: format!("Agent {version}"),
        version: version.to_owned(),
        targets: CampaignTargets::Machines(vec![machine]),
        batch_size: None,
        failure_threshold_percent: None,
        rollback_after_secs: None,
        deadline_hours,
    }
}

async fn target_status(
    db: &Database,
    scope: &OrgScope,
    id: UpdateCampaignId,
) -> UpdateTargetStatus {
    let targets = db
        .list_agent_update_targets(scope, id)
        .await
        .expect("cibles");
    assert_eq!(targets.len(), 1);
    targets[0].status
}

async fn claim(
    db: &Database,
    system: &OrgScope,
    campaign: &Campaign,
    machine: MachineId,
    token: [u8; 32],
    now: OffsetDateTime,
) {
    let claimed = db
        .claim_update_targets(
            system,
            campaign.id,
            &[(machine, token)],
            now,
            now + Duration::hours(1),
        )
        .await
        .expect("réservation");
    assert_eq!(claimed.len(), 1, "ordre parti");
}

/// Campagne 1 vers V réussie, rétrogradation, campagne 2 vers V qui revient en arrière : seule la
/// cible de la campagne 2 (tentative la plus récente) change ; celle de la campagne 1 reste
/// `succeeded`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_retour_arriere_ne_reecrit_pas_le_succes_d_une_campagne_passee() {
    let db = database().await;
    let org = random_org();
    let scope = owner(&org);
    let system = OrgScope::system_for(org.clone(), "test");
    let group = group(&db, &scope, "Postes").await;
    let agent = enrolled_machine(&db, &scope, &group, "PC-1").await;
    let machine = agent.machine.id;
    let version = unique_version("9.2.0-histoire");
    publish(&db, &scope, &version, [0xe1; 32]).await;
    let start = OffsetDateTime::now_utc();

    // Campagne 1 : ordre parti, la machine se reconnecte en V → réussie, campagne close.
    let first = db
        .create_agent_update_campaign(&scope, campaign_for(&version, machine, None))
        .await
        .expect("campagne 1");
    claim(&db, &system, &first, machine, [0x01; 32], start).await;
    db.set_machine_status(&system, machine, MachineStatus::Online, Some(&version))
        .await
        .expect("reconnexion en V");
    let closed = db
        .close_campaign_targets(&system, first.id, start, start - Duration::hours(1))
        .await
        .expect("clôture");
    assert_eq!(closed, 1);
    let first = db
        .evaluate_campaign(&system, first.id, start)
        .await
        .expect("évaluation");
    assert_eq!(first.status, CampaignStatus::Completed);
    assert_eq!(
        target_status(&db, &scope, first.id).await,
        UpdateTargetStatus::Succeeded
    );

    // Rétrogradation, puis campagne 2 vers la même version, qui revient en arrière.
    db.set_machine_status(&system, machine, MachineStatus::Online, Some("0.1.0"))
        .await
        .expect("rétrogradation");
    let second = db
        .create_agent_update_campaign(&scope, campaign_for(&version, machine, None))
        .await
        .expect("campagne 2");
    claim(
        &db,
        &system,
        &second,
        machine,
        [0x02; 32],
        start + Duration::seconds(10),
    )
    .await;
    let rolled_back = UpdateStatus {
        version: version.clone(),
        state: UpdateState::RolledBack {
            failed_version: version.clone(),
            reason: Some("délai dépassé".into()),
        },
    };
    assert!(
        db.record_agent_update_status(
            &agent.scope,
            machine,
            &rolled_back,
            start + Duration::seconds(20)
        )
        .await
        .expect("retour arrière")
    );
    assert_eq!(
        target_status(&db, &scope, second.id).await,
        UpdateTargetStatus::RolledBack
    );
    assert_eq!(
        target_status(&db, &scope, first.id).await,
        UpdateTargetStatus::Succeeded,
        "l'historique de la campagne 1 n'est pas réécrit"
    );

    // Un retour arrière tardif de la dernière tentative l'emporte encore sur son propre succès.
    let third_version = unique_version("9.2.1-tardif");
    publish(&db, &scope, &third_version, [0xe2; 32]).await;
    let third = db
        .create_agent_update_campaign(&scope, campaign_for(&third_version, machine, None))
        .await
        .expect("campagne 3");
    let later = start + Duration::seconds(30);
    claim(&db, &system, &third, machine, [0x03; 32], later).await;
    db.set_machine_status(
        &system,
        machine,
        MachineStatus::Online,
        Some(&third_version),
    )
    .await
    .expect("reconnexion");
    db.close_campaign_targets(&system, third.id, later, later - Duration::hours(1))
        .await
        .expect("clôture");
    assert_eq!(
        target_status(&db, &scope, third.id).await,
        UpdateTargetStatus::Succeeded
    );
    let late = UpdateStatus {
        version: third_version.clone(),
        state: UpdateState::RolledBack {
            failed_version: third_version.clone(),
            reason: None,
        },
    };
    assert!(
        db.record_agent_update_status(&agent.scope, machine, &late, later)
            .await
            .expect("retour arrière tardif")
    );
    assert_eq!(
        target_status(&db, &scope, third.id).await,
        UpdateTargetStatus::RolledBack
    );
}

/// Défaut n° 1 de la recette du gardien : un succès constaté à tort (candidat antérieur au champ
/// `on_probation`) clôt la campagne ; le retour arrière rapporté ensuite réécrit la cible et fait
/// jouer le seuil comme s'il était arrivé à temps (campagne `stopped`, arrêt journalisé). Sous le
/// seuil (100 %), la campagne reste close, décompte corrigé.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_retour_arriere_apres_la_cloture_fait_jouer_le_seuil() {
    let db = database().await;
    let org = random_org();
    let scope = owner(&org);
    let system = OrgScope::system_for(org.clone(), "test");
    let group = group(&db, &scope, "Postes").await;
    let start = OffsetDateTime::now_utc();

    for (threshold, expected) in [
        (None, CampaignStatus::Stopped),
        (Some(100), CampaignStatus::Completed),
    ] {
        let hostname = format!("PC-TARDIF-{}", threshold.unwrap_or(0));
        let agent = enrolled_machine(&db, &scope, &group, &hostname).await;
        let machine = agent.machine.id;
        let version = unique_version("9.5.0-tardif");
        publish(&db, &scope, &version, [0xe5; 32]).await;
        let campaign = db
            .create_agent_update_campaign(
                &scope,
                NewCampaign {
                    failure_threshold_percent: threshold,
                    ..campaign_for(&version, machine, None)
                },
            )
            .await
            .expect("campagne");
        claim(&db, &system, &campaign, machine, [0x08; 32], start).await;
        db.set_machine_status(&system, machine, MachineStatus::Online, Some(&version))
            .await
            .expect("connexion d'essai tenue pour installée");
        db.close_campaign_targets(&system, campaign.id, start, start - Duration::hours(1))
            .await
            .expect("clôture");
        let closed = db
            .evaluate_campaign(&system, campaign.id, start)
            .await
            .expect("évaluation");
        assert_eq!(closed.status, CampaignStatus::Completed);

        let late = UpdateStatus {
            version: version.clone(),
            state: UpdateState::RolledBack {
                failed_version: version.clone(),
                reason: None,
            },
        };
        let later = start + Duration::minutes(3);
        assert!(
            db.record_agent_update_status(&agent.scope, machine, &late, later)
                .await
                .expect("retour arrière tardif")
        );
        let after = db
            .get_agent_update_campaign(&scope, campaign.id)
            .await
            .expect("campagne");
        assert_eq!(after.status, expected, "seuil {threshold:?}");
        assert_eq!(after.counts.rolled_back, 1);
        assert_eq!(after.counts.succeeded, 0);
        assert_eq!(
            target_status(&db, &scope, campaign.id).await,
            UpdateTargetStatus::RolledBack
        );
        if expected == CampaignStatus::Stopped {
            assert!(
                after
                    .stop_reason
                    .as_deref()
                    .is_some_and(|r| r.contains("tardivement")),
                "{after:?}"
            );
        }
        // Un second rapport du même retour ne change plus rien.
        assert!(
            !db.record_agent_update_status(&agent.scope, machine, &late, later)
                .await
                .expect("rapport répété")
        );
    }
    let audit = db
        .list_audit(&scope, PageRequest::first(50))
        .await
        .expect("audit");
    let stops: Vec<_> = audit
        .items
        .iter()
        .filter(|e| e.action == "agent_update.campaign.stop")
        .collect();
    assert_eq!(stops.len(), 1, "un seul arrêt journalisé");
    assert_eq!(stops[0].details["late"], true);
}

/// Une machine hors ligne ne garde pas sa campagne ouverte : à l'échéance, la machine en attente
/// et celle en vol sont closes `cancelled` (jeton effacé : plus de téléchargement) et la campagne
/// passe `expired`, journalisée. Avant l'échéance, rien ne change.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_campagne_expire_a_son_echeance_et_clot_ses_machines_non_terminees() {
    let db = database().await;
    let org = random_org();
    let scope = owner(&org);
    let system = OrgScope::system_for(org.clone(), "test");
    let group = group(&db, &scope, "Postes").await;
    let offline = enrolled_machine(&db, &scope, &group, "PC-ABSENT")
        .await
        .machine
        .id;
    let sent = enrolled_machine(&db, &scope, &group, "PC-ENVOI")
        .await
        .machine
        .id;
    let version = unique_version("9.3.0-echeance");
    publish(&db, &scope, &version, [0xe3; 32]).await;

    // Échéance par défaut : 7 jours après la création.
    let default = db
        .create_agent_update_campaign(&scope, campaign_for(&version, offline, None))
        .await
        .expect("campagne par défaut");
    assert_eq!(
        default.deadline_at - default.created_at,
        Duration::hours(i64::from(DEFAULT_DEADLINE_HOURS))
    );
    // Bornes : 1 heure à 90 jours.
    for hours in [0, 2161] {
        assert!(
            matches!(
                db.create_agent_update_campaign(
                    &scope,
                    campaign_for(&version, offline, Some(hours))
                )
                .await,
                Err(Error::Invalid(_))
            ),
            "{hours} h"
        );
    }

    let campaign = db
        .create_agent_update_campaign(
            &scope,
            NewCampaign {
                targets: CampaignTargets::Machines(vec![offline, sent]),
                ..campaign_for(&version, offline, Some(2))
            },
        )
        .await
        .expect("campagne de deux heures");
    assert_eq!(
        campaign.deadline_at - campaign.created_at,
        Duration::hours(2)
    );
    let now = campaign.created_at;
    claim(&db, &system, &campaign, sent, [0x04; 32], now).await;

    let before = db
        .evaluate_campaign(&system, campaign.id, now + Duration::minutes(119))
        .await
        .expect("avant l'échéance");
    assert_eq!(before.status, CampaignStatus::Running);
    assert_eq!(before.counts.pending, 1);
    assert_eq!(before.counts.in_flight, 1);

    let after = db
        .evaluate_campaign(&system, campaign.id, campaign.deadline_at)
        .await
        .expect("à l'échéance");
    assert_eq!(after.status, CampaignStatus::Expired);
    assert_eq!(after.finished_at, Some(campaign.deadline_at));
    assert_eq!(after.counts.cancelled, 2);
    assert!(
        after
            .stop_reason
            .as_deref()
            .is_some_and(|r| r.contains("échéance")),
        "{after:?}"
    );
    let targets = db
        .list_agent_update_targets(&scope, campaign.id)
        .await
        .expect("cibles");
    assert!(
        targets
            .iter()
            .all(|t| t.status == UpdateTargetStatus::Cancelled),
        "{targets:?}"
    );
    assert_not_found(
        db.release_grant(campaign.id, sent, &[0x04; 32], now).await,
        "téléchargement après l'échéance",
    );
    // Plus rien à réserver ni à évaluer.
    assert!(
        db.claim_update_targets(&system, campaign.id, &[(offline, [0x05; 32])], now, now)
            .await
            .expect("réservation")
            .is_empty()
    );
    let audit = db
        .list_audit(&scope, PageRequest::first(50))
        .await
        .expect("audit");
    let expired = audit
        .items
        .iter()
        .find(|e| e.action == "agent_update.campaign.expire")
        .expect("expiration journalisée");
    assert_eq!(expired.details["cancelled_targets"], 2);
}

/// Défense en profondeur : même si une cible garde un jeton valable, une version retirée n'est
/// plus servie.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_version_retiree_n_est_plus_servie_meme_avec_un_jeton_valable() {
    let db = database().await;
    let org = random_org();
    let scope = owner(&org);
    let system = OrgScope::system_for(org.clone(), "test");
    let group = group(&db, &scope, "Postes").await;
    let machine = enrolled_machine(&db, &scope, &group, "PC-1")
        .await
        .machine
        .id;
    let version = unique_version("9.4.0-garde");
    let release = publish(&db, &scope, &version, [0xe4; 32]).await;
    let campaign = db
        .create_agent_update_campaign(&scope, campaign_for(&version, machine, None))
        .await
        .expect("campagne");
    let now = OffsetDateTime::now_utc();
    claim(&db, &system, &campaign, machine, [0x06; 32], now).await;
    assert!(
        db.release_grant(campaign.id, machine, &[0x06; 32], now)
            .await
            .is_ok()
    );

    // Retrait posé directement en base, cible laissée en vol avec son jeton.
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = sqlx::PgPool::connect(&url).await.expect("connexion");
    sqlx::query("UPDATE rmm.agent_releases SET retired_at = now() WHERE id = $1")
        .bind(release.id.0)
        .execute(&pool)
        .await
        .expect("retrait direct");
    assert_eq!(
        target_status(&db, &scope, campaign.id).await,
        UpdateTargetStatus::Sent
    );
    assert_not_found(
        db.release_grant(campaign.id, machine, &[0x06; 32], now)
            .await,
        "version retirée",
    );
}

/// #18 : une machine désactivée pendant une campagne ne télécharge plus le binaire, même avec un
/// jeton encore valable ; réactivée, elle reprend la mise à jour en vol.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_machine_desactivee_ne_telecharge_plus_le_binaire_de_l_agent() {
    let db = database().await;
    let org = random_org();
    let scope = owner(&org);
    let system = OrgScope::system_for(org.clone(), "test");
    let group = group(&db, &scope, "Postes").await;
    let machine = enrolled_machine(&db, &scope, &group, "PC-1")
        .await
        .machine
        .id;
    let version = unique_version("9.4.1-desactivee");
    publish(&db, &scope, &version, [0xe5; 32]).await;
    let campaign = db
        .create_agent_update_campaign(&scope, campaign_for(&version, machine, None))
        .await
        .expect("campagne");
    let now = OffsetDateTime::now_utc();
    claim(&db, &system, &campaign, machine, [0x07; 32], now).await;
    assert!(
        db.release_grant(campaign.id, machine, &[0x07; 32], now)
            .await
            .is_ok()
    );

    db.set_machine_disabled(&scope, machine, true)
        .await
        .expect("désactivation");
    assert_not_found(
        db.release_grant(campaign.id, machine, &[0x07; 32], now)
            .await,
        "machine désactivée",
    );

    db.set_machine_disabled(&scope, machine, false)
        .await
        .expect("réactivation");
    assert!(
        db.release_grant(campaign.id, machine, &[0x07; 32], now)
            .await
            .is_ok(),
        "réactivée, la mise à jour en vol reprend"
    );
}

/// Publie un fichier d'un type donné (ADR 0015 : paquets Linux à côté du binaire nu).
async fn publish_kind(
    db: &Database,
    scope: &OrgScope,
    version: &str,
    os_family: OsFamily,
    kind: ReleaseKind,
    sha256: [u8; 32],
) -> Result<AgentRelease, Error> {
    db.publish_agent_release(
        scope,
        NewAgentRelease {
            version: version.to_owned(),
            os_family,
            arch: Arch::X86_64,
            kind,
            file_name: format!("rmm-agent.{}", kind.as_str()),
            notes: String::new(),
            update_signature: None,
        },
        StoredFile { sha256, size: 10 },
    )
    .await
}

/// Installeurs (ADR 0015) : un `.deb` et un `.rpm` se publient à côté du binaire de la même version,
/// système et architecture ; un paquet Linux est refusé pour un autre système ; une version publiée
/// **seulement** en paquet n'est pas une cible de campagne ; une version retirée n'est plus
/// téléchargeable.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn les_paquets_linux_cotoient_le_binaire_sans_servir_aux_campagnes() {
    let db = database().await;
    let org = random_org();
    let scope = owner(&org);
    let group = group(&db, &scope, "Postes").await;
    let machine = enrolled_machine(&db, &scope, &group, "PC-1")
        .await
        .machine
        .id;

    let version = unique_version("9.5.0-paquets");
    let binary = publish_kind(
        &db,
        &scope,
        &version,
        OsFamily::Linux,
        ReleaseKind::Binary,
        [0xf1; 32],
    )
    .await
    .expect("binaire");
    let deb = publish_kind(
        &db,
        &scope,
        &version,
        OsFamily::Linux,
        ReleaseKind::Deb,
        [0xf2; 32],
    )
    .await
    .expect("paquet deb à côté du binaire");
    publish_kind(
        &db,
        &scope,
        &version,
        OsFamily::Linux,
        ReleaseKind::Rpm,
        [0xf3; 32],
    )
    .await
    .expect("paquet rpm à côté du binaire");
    assert_eq!(binary.kind, ReleaseKind::Binary);
    assert_eq!(deb.kind, ReleaseKind::Deb);
    assert!(
        matches!(
            publish_kind(
                &db,
                &scope,
                &version,
                OsFamily::Linux,
                ReleaseKind::Deb,
                [0xf4; 32]
            )
            .await,
            Err(Error::Conflict(_))
        ),
        "un seul deb par version, système et architecture"
    );
    assert!(
        matches!(
            publish_kind(
                &db,
                &scope,
                &version,
                OsFamily::Windows,
                ReleaseKind::Deb,
                [0xf5; 32]
            )
            .await,
            Err(Error::Invalid(_))
        ),
        "paquet deb refusé pour Windows"
    );

    // Lecture d'une version active (téléchargement de l'installeur).
    let read = db
        .get_active_agent_release(deb.id)
        .await
        .expect("version active");
    assert_eq!(read, deb);

    // Une version publiée seulement en paquet n'est pas une version de campagne.
    let only_packages = unique_version("9.5.1-paquets");
    publish_kind(
        &db,
        &scope,
        &only_packages,
        OsFamily::Linux,
        ReleaseKind::Deb,
        [0xf6; 32],
    )
    .await
    .expect("paquet seul");
    assert!(
        matches!(
            db.create_agent_update_campaign(&scope, campaign_for(&only_packages, machine, None))
                .await,
            Err(Error::Invalid(_))
        ),
        "campagne refusée : aucun binaire publié pour cette version"
    );

    // Retirée : introuvable pour le téléchargement.
    db.retire_agent_release(&scope, deb.id)
        .await
        .expect("retrait");
    assert_not_found(db.get_active_agent_release(deb.id).await, "paquet retiré");
}

/// Téléphone Android (lot 13, ADR 0020) : la base accepte la famille `android`, seul le binaire
/// (l'APK) se publie pour elle, et l'attente de la confirmation de l'utilisateur (`awaiting_user`)
/// est un état **en vol** : le jeton de téléchargement reste valable, la campagne ne se clôt pas ;
/// la reconnexion avec la version cible la conclut (`succeeded`), l'absence de résultat dans le
/// délai la fait échouer (`failed`).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_telephone_attend_la_confirmation_de_son_utilisateur_en_vol() {
    use rmm_protocol::handshake::AgentInfo;
    use rmm_server_core::repo::enrollment::NewEnrollmentToken;

    let db = database().await;
    let org = random_org();
    let scope = owner(&org);
    let system = OrgScope::system_for(org.clone(), "test");
    let group = group(&db, &scope, "Téléphones").await;
    let (_, secret) = db
        .create_enrollment_token(
            &scope,
            NewEnrollmentToken {
                group_id: group.id,
                label: "jeton téléphone".into(),
                valid_for: Duration::hours(1),
                max_uses: 1,
            },
        )
        .await
        .expect("jeton");
    let info = AgentInfo {
        os: OsFamily::Android,
        arch: Arch::Aarch64,
        os_version: "15".into(),
        ..agent_info("pixel-8")
    };
    let agent = db
        .enroll_agent(secret.expose(), &random_key(), &info)
        .await
        .expect("enrôlement d'un téléphone");
    let machine = agent.machine.id;
    assert_eq!(agent.machine.os_family, Some(OsFamily::Android));
    db.set_machine_status(&scope, machine, MachineStatus::Online, None)
        .await
        .expect("en ligne");

    // Seul le binaire (l'APK) se publie pour Android.
    let publish_apk = |version: String, sha256: [u8; 32]| {
        let db = db.clone();
        let scope = scope.clone();
        async move {
            db.publish_agent_release(
                &scope,
                NewAgentRelease {
                    version,
                    os_family: OsFamily::Android,
                    arch: Arch::Aarch64,
                    kind: ReleaseKind::Binary,
                    file_name: "rmm-agent.apk".into(),
                    notes: String::new(),
                    update_signature: None,
                },
                StoredFile { sha256, size: 10 },
            )
            .await
        }
    };
    let version = unique_version("9.6.0-android");
    publish_apk(version.clone(), [0xa1; 32])
        .await
        .expect("APK publié");
    assert!(
        matches!(
            publish_kind(
                &db,
                &scope,
                &version,
                OsFamily::Android,
                ReleaseKind::Deb,
                [0xa2; 32]
            )
            .await,
            Err(Error::Invalid(_))
        ),
        "paquet deb refusé pour Android"
    );

    // Ordre parti, APK vérifié, installation demandée à l'utilisateur.
    let campaign = db
        .create_agent_update_campaign(&scope, campaign_for(&version, machine, None))
        .await
        .expect("campagne");
    let start = OffsetDateTime::now_utc();
    claim(&db, &system, &campaign, machine, [0x0a; 32], start).await;
    for state in [
        UpdateState::Downloading,
        UpdateState::Verified,
        UpdateState::AwaitingUser,
    ] {
        let status = UpdateStatus {
            version: version.clone(),
            state,
        };
        assert!(
            db.record_agent_update_status(&agent.scope, machine, &status, start)
                .await
                .expect("avancement")
        );
    }
    assert_eq!(
        target_status(&db, &scope, campaign.id).await,
        UpdateTargetStatus::AwaitingUser
    );
    assert!(
        db.release_grant(campaign.id, machine, &[0x0a; 32], start)
            .await
            .is_ok(),
        "en vol : le jeton de téléchargement reste valable"
    );
    let evaluated = db
        .evaluate_campaign(&system, campaign.id, start)
        .await
        .expect("évaluation");
    assert_eq!(evaluated.status, CampaignStatus::Running);
    assert_eq!(evaluated.counts.in_flight, 1);

    // L'utilisateur a confirmé : le téléphone se reconnecte avec la version cible.
    db.set_machine_status(&system, machine, MachineStatus::Online, Some(&version))
        .await
        .expect("reconnexion");
    db.close_campaign_targets(&system, campaign.id, start, start - Duration::hours(1))
        .await
        .expect("clôture");
    assert_eq!(
        target_status(&db, &scope, campaign.id).await,
        UpdateTargetStatus::Succeeded
    );
    let closed = db
        .evaluate_campaign(&system, campaign.id, start)
        .await
        .expect("évaluation");
    assert_eq!(closed.status, CampaignStatus::Completed);

    // Sans confirmation dans le délai : échec, comme sur les autres systèmes.
    let next = unique_version("9.6.1-android");
    publish_apk(next.clone(), [0xa3; 32])
        .await
        .expect("APK suivant");
    let second = db
        .create_agent_update_campaign(&scope, campaign_for(&next, machine, None))
        .await
        .expect("campagne 2");
    let later = start + Duration::seconds(10);
    claim(&db, &system, &second, machine, [0x0b; 32], later).await;
    let awaiting = UpdateStatus {
        version: next.clone(),
        state: UpdateState::AwaitingUser,
    };
    assert!(
        db.record_agent_update_status(&agent.scope, machine, &awaiting, later)
            .await
            .expect("attente de l'utilisateur")
    );
    let deadline = later + Duration::hours(2);
    db.close_campaign_targets(&system, second.id, deadline, deadline - Duration::hours(1))
        .await
        .expect("clôture");
    assert_eq!(
        target_status(&db, &scope, second.id).await,
        UpdateTargetStatus::Failed
    );
}

/// Version Google Play de l'agent Android (ADR 0020, 03/12/2026) : connectée sans annoncer
/// `self_update`, elle est écartée de la campagne (`unsupported`, motif dédié) ; l'APK servi par le
/// serveur (qui l'annonce) et une machine jamais connectée (capacités inconnues) restent visés.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_agent_sans_auto_mise_a_jour_est_ecarte_de_la_campagne() {
    use rmm_protocol::handshake::AgentCapability;
    use rmm_server_core::repo::agent_updates::SELF_UPDATE_DECLINED;

    let db = database().await;
    let org = random_org();
    let scope = owner(&org);
    let group = group(&db, &scope, "Postes").await;
    let play = enrolled_machine(&db, &scope, &group, "PLAY-1")
        .await
        .machine
        .id;
    let served = enrolled_machine(&db, &scope, &group, "APK-1")
        .await
        .machine
        .id;
    let silent = enrolled_machine(&db, &scope, &group, "JAMAIS-1")
        .await
        .machine
        .id;
    db.set_machine_connected(
        &scope,
        play,
        "0.1.0",
        &[
            AgentCapability::Inventory,
            AgentCapability::Desktop,
            AgentCapability::HelpRequest,
        ],
    )
    .await
    .expect("connexion de la version Google Play");
    db.set_machine_connected(
        &scope,
        served,
        "0.1.0",
        &[AgentCapability::Inventory, AgentCapability::SelfUpdate],
    )
    .await
    .expect("connexion de la version serveur");

    let version = unique_version("9.7.0-play");
    publish(&db, &scope, &version, [0xb1; 32]).await;
    let campaign = db
        .create_agent_update_campaign(
            &scope,
            NewCampaign {
                targets: CampaignTargets::Machines(vec![play, served, silent]),
                ..campaign_for(&version, play, None)
            },
        )
        .await
        .expect("campagne");
    assert_eq!(campaign.counts.unsupported, 1);
    let targets = db
        .list_agent_update_targets(&scope, campaign.id)
        .await
        .expect("cibles");
    assert_eq!(targets.len(), 3);
    for target in &targets {
        if target.machine_id == play {
            assert_eq!(target.status, UpdateTargetStatus::Unsupported);
            assert_eq!(target.reason.as_deref(), Some(SELF_UPDATE_DECLINED));
        } else {
            assert_eq!(
                target.status,
                UpdateTargetStatus::Pending,
                "{:?}",
                target.machine_id
            );
        }
    }
}

/// Issue #282 : au-delà de [`MAX_RUNNING_CAMPAIGNS_PER_ORG`] campagnes en cours, une organisation
/// ne peut plus en créer ; une autre organisation n'en est pas gênée, et une campagne annulée
/// libère une place.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn les_campagnes_en_cours_sont_plafonnees_par_organisation() {
    let db = database().await;
    let (org_a, org_b) = (random_org(), random_org());
    let (a, b) = (owner(&org_a), owner(&org_b));
    let group_a = group(&db, &a, "Postes").await;
    let group_b = group(&db, &b, "Postes").await;
    let machine_a = enrolled_machine(&db, &a, &group_a, "PC-A").await.machine.id;
    let machine_b = enrolled_machine(&db, &b, &group_b, "PC-B").await.machine.id;
    let version = unique_version("9.4.0-plafond");
    publish(&db, &a, &version, [0xc2; 32]).await;

    let mut first = None;
    for _ in 0..MAX_RUNNING_CAMPAIGNS_PER_ORG {
        let campaign = db
            .create_agent_update_campaign(&a, campaign_for(&version, machine_a, None))
            .await
            .expect("campagne sous le plafond");
        assert_eq!(campaign.status, CampaignStatus::Running);
        first.get_or_insert(campaign.id);
    }
    assert!(
        matches!(
            db.create_agent_update_campaign(&a, campaign_for(&version, machine_a, None))
                .await,
            Err(Error::Rejected {
                code: "campaign_limit",
                ..
            })
        ),
        "la campagne de trop est refusée"
    );
    db.create_agent_update_campaign(&b, campaign_for(&version, machine_b, None))
        .await
        .expect("l'autre organisation n'est pas gênée");

    db.cancel_agent_update_campaign(&a, first.expect("une campagne"))
        .await
        .expect("annulation");
    db.create_agent_update_campaign(&a, campaign_for(&version, machine_a, None))
        .await
        .expect("une place libérée");
}
