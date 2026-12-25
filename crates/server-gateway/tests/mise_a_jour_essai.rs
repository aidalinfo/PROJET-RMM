//! Auto-mise à jour (ADR 0007) vue par la passerelle et le planificateur, contre une vraie base :
//! la connexion du candidat **en période d'essai** ne vaut pas succès (défaut n° 1 de la recette
//! `docs/recette/retour-arriere-scm.md`) ; le succès vient de l'agent relancé après la bascule ; un
//! retour arrière après une connexion d'essai fait jouer le seuil ; un candidat antérieur au champ
//! `on_probation` garde l'ancien comportement, et son retour arrière tardif arrête quand même la
//! campagne déjà close.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use common::*;
use futures_util::SinkExt;
use rmm_agent::tls::WsStream;
use rmm_protocol::codec;
use rmm_protocol::handshake::{AgentCapability, AgentInfo, Arch, OsFamily};
use rmm_protocol::messages::AgentMessage;
use rmm_protocol::update::{UpdateState, UpdateStatus};
use rmm_server_core::repo::agent_updates::{
    Campaign, CampaignStatus, CampaignTargets, NewAgentRelease, NewCampaign, UpdateTargetStatus,
};
use rmm_server_core::repo::machines::MachineStatus;
use rmm_server_core::store::StoredFile;
use rmm_server_core::{Database, MachineId, OrgId, OrgRole, OrgScope, UserId};
use time::OffsetDateTime;
use tokio_tungstenite::tungstenite::Message;

/// Version de l'agent simulé à l'enrôlement (l'« ancien » agent).
const OLD: &str = "0.1.0-sim";

fn info(version: &str, on_probation: bool) -> AgentInfo {
    AgentInfo {
        agent_version: version.to_owned(),
        os: OsFamily::Linux,
        arch: Arch::X86_64,
        hostname: "PC-MAJ".into(),
        os_version: "simulé".into(),
        capabilities: vec![AgentCapability::SelfUpdate],
        on_probation,
    }
}

/// Une machine enrôlée par la passerelle, hors ligne, et une campagne vers une version publiée
/// dont l'ordre est parti (cible `sent`).
struct Setup {
    db: Database,
    gateway: TestGateway,
    _dir: tempfile::TempDir,
    system: OrgScope,
    agent: SimAgent,
    machine: MachineId,
    version: String,
    campaign: Campaign,
    now: OffsetDateTime,
}

impl Setup {
    async fn new() -> Self {
        let db = database(5).await;
        let dir = tempfile::tempdir().expect("répertoire");
        let gateway = TestGateway::start(dir.path(), None).await;
        let org = random_org();
        let system = system(&org);
        let group = group(&db, &system).await;
        let secret = token(&db, &system, &group, 1, time::Duration::hours(1)).await;
        let agent = SimAgent::new("PC-MAJ");
        let (ws, _) = agent
            .connect_with(
                &gateway.url(),
                gateway.fingerprint,
                Some(&secret),
                info(OLD, false),
            )
            .await
            .expect("enrôlement");
        let machine = machine_of(&db, agent.agent_id()).await.id;
        wait_status(&db, &system, machine, MachineStatus::Online).await;
        drop(ws);
        wait_status(&db, &system, machine, MachineStatus::Offline).await;

        let owner = owner(&org);
        let version = format!(
            "9.9.0-essai.{}",
            &uuid::Uuid::new_v4().simple().to_string()[..8]
        );
        db.publish_agent_release(
            &owner,
            NewAgentRelease {
                version: version.clone(),
                os_family: OsFamily::Linux,
                arch: Arch::X86_64,
                kind: rmm_server_core::repo::agent_updates::ReleaseKind::Binary,
                file_name: "rmm-agent".into(),
                notes: String::new(),
                update_signature: None,
            },
            StoredFile {
                sha256: [0xa7; 32],
                size: 10,
            },
        )
        .await
        .expect("version publiée");
        let campaign = db
            .create_agent_update_campaign(
                &owner,
                NewCampaign {
                    name: format!("Agent {version}"),
                    version: version.clone(),
                    targets: CampaignTargets::Machines(vec![machine]),
                    batch_size: None,
                    failure_threshold_percent: None,
                    rollback_after_secs: None,
                    deadline_hours: None,
                },
            )
            .await
            .expect("campagne");
        let now = OffsetDateTime::now_utc();
        // Jeton de téléchargement (haché) unique : la colonne l'est, les tests tournent ensemble.
        let token_hash = random_signing_key().verifying_key().to_bytes();
        let claimed = db
            .claim_update_targets(
                &system,
                campaign.id,
                &[(machine, token_hash)],
                now,
                now + time::Duration::hours(1),
            )
            .await
            .expect("réservation");
        assert_eq!(claimed.len(), 1, "ordre parti");
        Self {
            db,
            gateway,
            _dir: dir,
            system,
            agent,
            machine,
            version,
            campaign,
            now,
        }
    }

    async fn connect(&self, version: &str, on_probation: bool) -> WsStream {
        let (ws, _) = self
            .agent
            .connect_with(
                &self.gateway.url(),
                self.gateway.fingerprint,
                None,
                info(version, on_probation),
            )
            .await
            .expect("connexion");
        // L'état « en ligne » est la première écriture de la session : une fois lu, ce que la
        // passerelle enregistre de l'annonce l'est aussi.
        wait_status(&self.db, &self.system, self.machine, MachineStatus::Online).await;
        ws
    }

    async fn disconnect(&self, ws: WsStream) {
        drop(ws);
        wait_status(&self.db, &self.system, self.machine, MachineStatus::Offline).await;
    }

    async fn installed_version(&self) -> String {
        self.db
            .get_machine(&self.system, self.machine)
            .await
            .expect("machine")
            .agent_version
    }

    /// Un passage du planificateur : clôture des cibles (aucune n'est perdue), puis évaluation.
    async fn tick(&self) -> (u64, Campaign) {
        let closed = self
            .db
            .close_campaign_targets(
                &self.system,
                self.campaign.id,
                self.now,
                self.now - time::Duration::hours(1),
            )
            .await
            .expect("clôture");
        let campaign = self
            .db
            .evaluate_campaign(&self.system, self.campaign.id, self.now)
            .await
            .expect("évaluation");
        (closed, campaign)
    }

    async fn target_status(&self) -> UpdateTargetStatus {
        let targets = self
            .db
            .list_agent_update_targets(&self.system, self.campaign.id)
            .await
            .expect("cibles");
        assert_eq!(targets.len(), 1);
        targets[0].status
    }

    async fn campaign_status(&self) -> CampaignStatus {
        self.db
            .get_agent_update_campaign(&self.system, self.campaign.id)
            .await
            .expect("campagne")
            .status
    }
}

fn owner(org: &OrgId) -> OrgScope {
    let user = UserId::new(format!("user_{}", uuid::Uuid::new_v4().simple())).expect("user");
    OrgScope::from_verified_claims(org.clone(), user, OrgRole::Owner)
}

async fn wait_status(db: &Database, scope: &OrgScope, machine: MachineId, status: MachineStatus) {
    let what = format!("machine {}", status.as_str());
    eventually(&what, move || async move {
        let current = db.get_machine(scope, machine).await.expect("machine");
        current.status == status
    })
    .await;
}

/// Envoie un rapport de mise à jour sur la session, comme le fait l'ancien agent revenu.
async fn send_rolled_back(ws: &mut WsStream, version: &str) {
    let report = AgentMessage::UpdateStatus(UpdateStatus {
        version: version.to_owned(),
        state: UpdateState::RolledBack {
            failed_version: version.to_owned(),
            reason: Some("le nouvel agent n'a pas confirmé sa connexion après la bascule".into()),
        },
    });
    ws.send(Message::text(codec::encode(&report).expect("encodage")))
        .await
        .expect("envoi du rapport");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_connexion_d_essai_ne_vaut_pas_succes_seule_celle_de_l_agent_relance() {
    let setup = Setup::new().await;

    // Candidat en période d'essai : en ligne, mais sa version n'est pas installée.
    let ws = setup.connect(&setup.version, true).await;
    assert_eq!(setup.installed_version().await, OLD);
    let (closed, campaign) = setup.tick().await;
    assert_eq!(closed, 0, "la connexion d'essai ne clôt pas la cible");
    assert_eq!(campaign.status, CampaignStatus::Running);
    assert_eq!(campaign.counts.in_flight, 1);
    assert_eq!(setup.target_status().await, UpdateTargetStatus::Sent);
    // Bascule : l'ancien agent arrête le candidat.
    setup.disconnect(ws).await;

    // Agent relancé par le gestionnaire de services sur le nouveau binaire : succès.
    let ws = setup.connect(&setup.version, false).await;
    assert_eq!(setup.installed_version().await, setup.version);
    let (closed, campaign) = setup.tick().await;
    assert_eq!(closed, 1);
    assert_eq!(setup.target_status().await, UpdateTargetStatus::Succeeded);
    assert_eq!(campaign.status, CampaignStatus::Completed);
    drop(ws);
    setup.gateway.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_retour_arriere_apres_la_connexion_d_essai_arrete_la_campagne() {
    let setup = Setup::new().await;

    let ws = setup.connect(&setup.version, true).await;
    let (closed, campaign) = setup.tick().await;
    assert_eq!(closed, 0);
    assert_eq!(campaign.status, CampaignStatus::Running);
    setup.disconnect(ws).await;

    // Le nouveau binaire échoue sous le gestionnaire de services ; l'ancien agent, remis par le
    // gardien, se reconnecte dans son ancienne version et rapporte le retour arrière.
    let mut ws = setup.connect(OLD, false).await;
    assert_eq!(setup.installed_version().await, OLD);
    send_rolled_back(&mut ws, &setup.version).await;
    let waiting = &setup;
    eventually("cible en retour arrière", move || async move {
        waiting.target_status().await == UpdateTargetStatus::RolledBack
    })
    .await;
    let (_, campaign) = setup.tick().await;
    assert_eq!(campaign.status, CampaignStatus::Stopped);
    assert!(
        campaign
            .stop_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("seuil")),
        "{campaign:?}"
    );
    drop(ws);
    setup.gateway.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_candidat_sans_le_champ_garde_l_ancien_succes_que_le_retour_arriere_defait() {
    let setup = Setup::new().await;

    // Candidat antérieur au champ `on_probation` (absent = faux) : sa connexion d'essai est prise
    // pour l'agent installé, comme avant ce correctif.
    let ws = setup.connect(&setup.version, false).await;
    assert_eq!(setup.installed_version().await, setup.version);
    let (closed, campaign) = setup.tick().await;
    assert_eq!(closed, 1);
    assert_eq!(campaign.status, CampaignStatus::Completed);
    setup.disconnect(ws).await;

    // Le retour arrière rapporté ensuite réécrit la cible et arrête la campagne déjà close.
    let mut ws = setup.connect(OLD, false).await;
    send_rolled_back(&mut ws, &setup.version).await;
    let waiting = &setup;
    eventually(
        "campagne arrêtée par le retour arrière tardif",
        move || async move { waiting.campaign_status().await == CampaignStatus::Stopped },
    )
    .await;
    assert_eq!(setup.target_status().await, UpdateTargetStatus::RolledBack);
    let campaign = setup
        .db
        .get_agent_update_campaign(&setup.system, setup.campaign.id)
        .await
        .expect("campagne");
    assert!(
        campaign
            .stop_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("tardivement")),
        "{campaign:?}"
    );
    drop(ws);
    setup.gateway.stop().await;
}
