//! Planificateur des déploiements (lot 5, CDC §4.3 mécanisme 11).
//!
//! Un passage ([`Scheduler::tick`]), pour chaque déploiement actif, toutes organisations :
//!
//! 1. clôt les installations dont le résultat n'est pas venu à l'échéance (agent coupé, message
//!    perdu, serveur redémarré) : échec explicite, relancé s'il reste des tentatives ;
//! 2. échéance du déploiement passée : les machines encore en attente sont closes (`offline` si
//!    elles n'ont pas été jointes) ;
//! 3. avant le début programmé, ou fenêtre de maintenance fermée (fuseau de la fenêtre) : rien ;
//! 4. sinon, réserve en base des machines **en ligne** dans la limite de la simultanéité du
//!    déploiement, du quota de son organisation et du plafond global, **puis** leur envoie l'ordre.
//!    Une machine hors ligne reste en attente : elle sera servie si elle revient pendant une
//!    ouverture.
//!
//! Partage entre organisations (#161, CDC §7.5) : une organisation ne tient jamais plus de
//! [`SchedulerConfig::max_running_per_org`] installations en cours, même seule sur l'instance (une
//! installation partie ne se reprend pas : seule une part toujours laissée libre garantit qu'une
//! organisation arrivée ensuite est servie au passage suivant). Les déploiements actifs sont
//! parcourus à tour de rôle entre organisations, les moins chargées d'abord ([`round_robin`]).
//!
//! Les résultats sont enregistrés par la passerelle **avant** d'être diffusés
//! ([`Database::record_agent_deployment_message`]) : un abonné en retard (`Lagged`) ne perd donc
//! rien. Le planificateur les reçoit ensuite par [`rmm_server_core::AgentHub::subscribe`]
//! ([`Scheduler::handle_event`]) : le même enregistrement, rejoué, ne change plus rien
//! (idempotent), et chaque résultat déclenche un passage (une place s'est libérée). L'échéance du
//! point 1 ne rattrape plus que les résultats jamais reçus. Tout l'état est en base ; une cible
//! réservée n'est jamais renvoyée, même après un redémarrage (pas de double installation).
//!
//! Chaque passage sert aussi les tâches planifiées ([`crate::scheduled`], issue #98) et clôt les
//! exécutions de commandes (lot 2) restées `pending` ou `running`
//! au-delà de leur délai et de [`COMMAND_RESULT_GRACE_SECS`] (agent muet, fin perdue).
//!
//! Le relevé quotidien des correctifs Windows ([`crate::update_scans`], issue #346) a son propre
//! intervalle. Une installation de correctifs attend la fin du relevé en cours sur la même machine.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use rmm_protocol::ids::DeploymentId;
use rmm_protocol::messages::{AgentMessage, Correlation, ServerMessage};
use rmm_protocol::package::{Artifact, InstallUpdates, PackageInstall, PackageSource};
use rmm_server_core::repo::deployments::{
    Deployment, DeploymentKind, SchedulerDeployment, TargetCandidate, TargetClaim, TargetOutcome,
    TargetStatus, UPDATES_NEVER_SCANNED_REASON, is_deployment_result, new_download_token,
};
use rmm_server_core::repo::packages::{PackageKind, PackageVersion};
use rmm_server_core::repo::retention::PurgeMode;
use rmm_server_core::repo::update_scans::scan_error_code;
use rmm_server_core::store::PackageStore;
use rmm_server_core::{
    AgentEvent, AgentHub, Database, Error, HostingMode, MachineId, OrgId, OrgScope, metrics,
};
use time::OffsetDateTime;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::Clock;
use crate::conservation::Conservation;
use crate::update_scans::{UPDATE_SCANS_PERIOD, UpdateScanLimits, UpdateScanReport};

pub use rmm_server_core::repo::deployments::{package_outcome, updates_outcome};

/// Marge accordée au-delà du délai d'une exécution de commande avant de la tenir pour perdue
/// (transport de la fin, file de l'agent).
pub const COMMAND_RESULT_GRACE_SECS: u32 = 300;

/// Réglages du planificateur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchedulerConfig {
    /// Intervalle entre deux passages (un résultat d'agent déclenche aussi un passage).
    pub tick: Duration,
    /// Plafond global d'installations en cours, tous déploiements confondus (P5).
    pub max_running: u32,
    /// Installations en cours au plus pour une même organisation, tous ses déploiements confondus
    /// (#161) : inférieur à [`Self::max_running`], il laisse toujours des places aux autres
    /// organisations. Égal, une organisation peut de nouveau prendre toutes les places.
    pub max_running_per_org: u32,
    /// Marge accordée au-delà du délai d'installation (téléchargement compris) avant de tenir une
    /// installation sans résultat pour échouée.
    pub result_grace: Duration,
    /// Base des URL de téléchargement, sans chemin : vide (URL relative `/packages/…`, résolue par
    /// l'agent contre l'adresse de son canal de contrôle : le dépôt est servi par l'écouteur
    /// agents) ou une origine `https://…`. Absente : les paquets à fichier (MSI, EXE, `.deb`,
    /// `.rpm`) ne peuvent pas être servis (échec explicite).
    pub artifact_base_url: Option<String>,
}

impl Default for SchedulerConfig {
    fn default() -> Self {
        Self {
            tick: Duration::from_secs(10),
            max_running: 50,
            max_running_per_org: 40,
            result_grace: Duration::from_secs(3600),
            artifact_base_url: None,
        }
    }
}

/// Bilan d'un passage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TickReport {
    /// Ordres remis aux agents.
    pub dispatched: u32,
    /// Ordres non remis (agent déconnecté entre-temps) : machines remises en attente.
    pub send_failed: u32,
    /// Installations sans résultat closes à l'échéance.
    pub overdue: u32,
    /// Machines en attente closes à l'échéance du déploiement.
    pub expired: u32,
    /// Déploiements dont le passage a échoué (journalisé).
    pub errors: u32,
    /// Exécutions de commandes closes en échec, faute de fin rapportée dans le délai et la marge.
    pub commands_expired: u32,
    /// Mises à jour d'agent envoyées (campagnes, mécanisme 7).
    pub updates_dispatched: u32,
    /// Campagnes de mise à jour arrêtées par leur seuil d'échecs.
    pub campaigns_stopped: u32,
    /// Campagnes de mise à jour arrivées à échéance (machines non terminées closes).
    pub campaigns_expired: u32,
    /// Demandes d'action d'agents IA passées `expired` à leur échéance (ADR 0022).
    pub ai_actions_expired: u32,
    /// Passages de tâches planifiées déclenchés (issue #98).
    pub scheduled_fired: u32,
    /// Passages de tâches planifiées sautés (fonctionnalité coupée, passage manqué, aucune machine).
    pub scheduled_skipped: u32,
    /// Ordres de passages planifiés remis aux agents.
    pub scheduled_dispatched: u32,
    /// Passages planifiés clos hors ligne à la fin de leur délai de rattrapage.
    pub scheduled_expired: u32,
}

/// Écart minimal entre deux passages déclenchés par des messages d'agents (#5) : une rafale de
/// résultats, d'erreurs de déploiement ou d'états de mise à jour ne provoque qu'un passage par
/// écart, quel que soit le nombre de messages ou d'agents.
pub const EVENT_TICK_SPACING: Duration = Duration::from_secs(1);

/// Passage à refaire après des messages d'agents : un drapeau plutôt qu'un passage par message.
/// Le premier message après un temps calme est servi tout de suite ; les suivants attendent
/// [`EVENT_TICK_SPACING`] après le dernier passage, et un seul passage les sert tous.
#[derive(Debug, Default)]
struct Rerun {
    due: Option<Instant>,
    last: Option<Instant>,
}

impl Rerun {
    /// Un message demande un passage.
    fn request(&mut self, now: Instant) {
        if self.due.is_none() {
            let earliest = self
                .last
                .map_or(now, |last| (last + EVENT_TICK_SPACING).max(now));
            self.due = Some(earliest);
        }
    }

    /// Un passage (quel qu'en soit le déclencheur) vient de finir : il a servi les demandes.
    fn ran(&mut self, now: Instant) {
        self.due = None;
        self.last = Some(now);
    }

    fn due(&self) -> Option<Instant> {
        self.due
    }
}

/// Période de la purge de rétention (journaux d'audit, enregistrements des terminaux, historique
/// des exécutions et des déploiements).
pub const RETENTION_PURGE_PERIOD: Duration = Duration::from_secs(3600);

/// Période des passages du relevé des appareils facturables (ADR 0035). Un seul écrit par jour : les
/// autres ne trouvent rien à faire, et rattrapent un passage en échec ou un serveur arrêté à minuit.
pub const DEVICE_USAGE_PERIOD: Duration = Duration::from_secs(3600);

/// Bilan d'une purge de conservation (historique et organisations résiliées, issue #234).
pub type RetentionReport = crate::conservation::ConservationReport;

/// Le planificateur.
pub struct Scheduler {
    db: Database,
    hub: Arc<dyn AgentHub>,
    clock: Arc<dyn Clock>,
    config: SchedulerConfig,
    /// Rétention des journaux d'audit, des enregistrements des terminaux et de l'historique des
    /// exécutions et des déploiements, en jours
    /// (`RMM_AUDIT_RETENTION_DAYS`) ; absente, rien n'est purgé.
    retention_days: Option<u32>,
    /// Mode test des purges (`RMM_RETENTION_DRY_RUN`).
    retention_mode: PurgeMode,
    /// Dépôt des fichiers de paquets, pour retirer ceux d'une organisation supprimée.
    package_store: Option<PackageStore>,
    /// Mode d'exploitation : le relevé des appareils facturables n'est fait qu'en mode hébergé.
    hosting: HostingMode,
    /// Bornes du relevé quotidien des correctifs Windows (issue #346).
    update_scans: UpdateScanLimits,
}

impl std::fmt::Debug for Scheduler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scheduler")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

/// Ordre préparé pour une machine réservée.
enum Prepared {
    Send(ServerMessage),
    /// Rien à envoyer : l'issue est déjà connue (aucun correctif en attente, dépôt non joignable…).
    Settle(TargetOutcome),
}

/// Ce qui est commun à toutes les machines d'un passage.
enum Plan {
    Package(Box<PackageVersion>),
    Updates,
    /// Le déploiement ne peut servir personne : l'échec est le même pour toutes les machines.
    Unservable(String),
}

/// Avancement d'une mise à jour d'agent (enregistré par la passerelle) : une place du lot a pu se
/// libérer, ou le seuil d'échecs être atteint.
fn is_update_report(message: &AgentMessage) -> bool {
    matches!(
        message,
        AgentMessage::UpdateStatus(_)
            | AgentMessage::Error {
                correlation: Correlation::Update(_),
                ..
            }
    )
}

/// Étiquette `result` de `rmm_deploy_installs_finished_total`.
fn finished_label(success: bool) -> &'static str {
    if success { "success" } else { "failure" }
}

/// Métriques d'un passage du planificateur.
fn count_tick(report: &TickReport, active: usize, running: u64) {
    metrics::DEPLOY_DEPLOYMENTS_ACTIVE.set(&[], i64::try_from(active).unwrap_or(i64::MAX));
    metrics::DEPLOY_INSTALLS_RUNNING.set(&[], i64::try_from(running).unwrap_or(i64::MAX));
    metrics::DEPLOY_INSTALLS_DISPATCHED.add(&["sent"], u64::from(report.dispatched));
    metrics::DEPLOY_INSTALLS_DISPATCHED.add(&["send_failed"], u64::from(report.send_failed));
    metrics::DEPLOY_INSTALLS_FINISHED.add(&["timeout"], u64::from(report.overdue));
    metrics::DEPLOY_INSTALLS_FINISHED.add(&["expired"], u64::from(report.expired));
    let result = if report.errors == 0 { "ok" } else { "error" };
    metrics::SCHEDULER_TICKS.inc(&[result]);
}

/// Installations en cours pendant un passage : le total (plafond global) et la part de chaque
/// organisation (#161), tenus à jour ensemble.
struct Running<'a> {
    total: &'a mut u64,
    by_org: &'a mut HashMap<OrgId, u64>,
}

impl Running<'_> {
    fn of(&self, org: &OrgId) -> u64 {
        self.by_org.get(org).copied().unwrap_or(0)
    }

    /// Installations closes (échéance) : leurs places sont rendues. Le total baisse d'autant que
    /// la part de l'organisation, pour rester leur somme.
    fn release(&mut self, org: &OrgId, count: u64) {
        if let Some(held) = self.by_org.get_mut(org) {
            let released = count.min(*held);
            *held -= released;
            *self.total = self.total.saturating_sub(released);
        }
    }

    /// Ordre remis : une place prise.
    fn take(&mut self, org: &OrgId) {
        *self.total += 1;
        *self.by_org.entry(org.clone()).or_insert(0) += 1;
    }
}

/// Ordre de parcours d'un passage (#161). Les annulés d'abord, dans l'ordre reçu : ils ne font que
/// clore leurs installations échues et rendent des places. Puis les actifs **à tour de rôle entre
/// organisations** : un déploiement de chaque organisation par tour, organisations les moins
/// chargées (installations en cours) d'abord, à égalité celle dont le déploiement est le plus
/// ancien ; dans une organisation, du plus ancien au plus récent. Sans état entre deux passages :
/// la charge de chaque organisation fait tourner l'ordre.
fn round_robin(
    deployments: Vec<SchedulerDeployment>,
    running: &HashMap<OrgId, u64>,
) -> Vec<SchedulerDeployment> {
    let mut ordered = Vec::with_capacity(deployments.len());
    let mut queues: Vec<VecDeque<SchedulerDeployment>> = Vec::new();
    let mut index: HashMap<OrgId, usize> = HashMap::new();
    for deployment in deployments {
        if !deployment.active {
            ordered.push(deployment);
            continue;
        }
        match index
            .get(&deployment.org)
            .and_then(|&at| queues.get_mut(at))
        {
            Some(queue) => queue.push_back(deployment),
            None => {
                index.insert(deployment.org.clone(), queues.len());
                queues.push(VecDeque::from([deployment]));
            }
        }
    }
    // Tri stable : à charge égale, l'ordre d'arrivée (le plus ancien déploiement) est gardé.
    queues.sort_by_key(|queue| {
        queue
            .front()
            .map_or(0, |d| running.get(&d.org).copied().unwrap_or(0))
    });
    loop {
        let mut served = false;
        for queue in &mut queues {
            if let Some(deployment) = queue.pop_front() {
                ordered.push(deployment);
                served = true;
            }
        }
        if !served {
            return ordered;
        }
    }
}

fn to_time(duration: Duration) -> time::Duration {
    time::Duration::try_from(duration).unwrap_or(time::Duration::MAX)
}

impl Scheduler {
    pub fn new(
        db: Database,
        hub: Arc<dyn AgentHub>,
        clock: Arc<dyn Clock>,
        config: SchedulerConfig,
    ) -> Self {
        Self {
            db,
            hub,
            clock,
            config,
            retention_days: None,
            retention_mode: PurgeMode::Apply,
            package_store: None,
            hosting: HostingMode::default(),
            update_scans: UpdateScanLimits::default(),
        }
    }

    /// Purge, au démarrage puis toutes les heures ([`RETENTION_PURGE_PERIOD`]), ce qui dépasse la
    /// rétention : journaux d'audit, enregistrements des sessions terminal (ADR 0011, 0024), et
    /// exécutions et déploiements terminés (issue #92).
    pub fn with_retention_days(mut self, days: u32) -> Self {
        self.retention_days = Some(days);
        self
    }

    /// Mode test des purges (`RMM_RETENTION_DRY_RUN`) : ce qui serait supprimé est compté et
    /// journalisé au journal de l'instance, rien n'est supprimé.
    pub fn with_retention_mode(mut self, mode: PurgeMode) -> Self {
        self.retention_mode = mode;
        self
    }

    /// Dépôt des fichiers de paquets : les fichiers d'une organisation supprimée à l'échéance de sa
    /// fin de contrat en sont retirés s'ils ne sont plus cités.
    pub fn with_package_store(mut self, store: PackageStore) -> Self {
        self.package_store = Some(store);
        self
    }

    /// Mode d'exploitation (`RMM_HOSTING_MODE`) : hébergé, le relevé quotidien des appareils
    /// facturables est fait au démarrage puis toutes les heures ([`DEVICE_USAGE_PERIOD`]).
    pub fn with_hosting(mut self, hosting: HostingMode) -> Self {
        self.hosting = hosting;
        self
    }

    /// Bornes du relevé quotidien des correctifs Windows ([`UpdateScanLimits::default`] sinon).
    pub fn with_update_scans(mut self, limits: UpdateScanLimits) -> Self {
        self.update_scans = limits;
        self
    }

    /// Un passage du relevé quotidien des correctifs Windows ([`crate::update_scans::tick`]).
    pub async fn scan_updates(&self) -> Result<UpdateScanReport, Error> {
        crate::update_scans::tick(
            &self.db,
            self.hub.as_ref(),
            self.update_scans,
            self.clock.now(),
        )
        .await
    }

    /// Relevé du jour des appareils facturables (ADR 0035). Rend le nombre d'organisations relevées ;
    /// en mode auto-hébergé, rien n'est lu ni écrit.
    pub async fn record_device_usage(&self) -> Result<u64, Error> {
        if !self.hosting.is_hosted() {
            return Ok(0);
        }
        self.db.record_daily_device_usage(self.clock.now()).await
    }

    /// Purge de conservation (maintenance système, toutes organisations) : historique, puis
    /// organisations résiliées dont l'échéance est passée ([`crate::conservation`]). Sans rétention
    /// réglée : rien.
    pub async fn purge_retention(&self) -> Result<RetentionReport, Error> {
        let Some(days) = self.retention_days else {
            return Ok(RetentionReport::default());
        };
        Conservation {
            retention_days: days,
            mode: self.retention_mode,
            store: self.package_store.clone(),
            hub: Some(Arc::clone(&self.hub)),
        }
        .run(&self.db, self.clock.now())
        .await
    }

    pub fn config(&self) -> &SchedulerConfig {
        &self.config
    }

    /// Un passage sur tous les déploiements actifs. L'échec d'un déploiement est journalisé et
    /// n'empêche pas les autres.
    pub async fn tick(&self) -> Result<TickReport, Error> {
        let now = self.clock.now();
        let mut report = TickReport::default();
        let mut org_running = self.db.scheduler_running_targets_by_org().await?;
        let mut running: u64 = org_running.values().sum();
        let deployments = round_robin(self.db.scheduler_active_deployments().await?, &org_running);
        // Les annulés parcourus pour clore leurs installations restantes ne sont pas actifs.
        let active_count = deployments.iter().filter(|d| d.active).count();
        for deployment in deployments {
            let id = deployment.id;
            let scope = OrgScope::system_for(deployment.org, "scheduler");
            let mut counts = Running {
                total: &mut running,
                by_org: &mut org_running,
            };
            if let Err(error) = self
                .tick_deployment(&scope, id, now, &mut counts, &mut report)
                .await
            {
                tracing::warn!(deployment_id = %id, %error, "passage du planificateur en échec");
                report.errors += 1;
            }
        }
        // Tâches planifiées (issue #98) : avant l'échéance des commandes, pour qu'une attente
        // envoyée dans ce tour compte son délai depuis maintenant.
        match crate::scheduled::tick(&self.db, self.hub.as_ref(), now).await {
            Ok(scheduled) => {
                report.scheduled_fired = scheduled.fired;
                report.scheduled_skipped = scheduled.skipped;
                report.scheduled_dispatched = scheduled.dispatched;
                report.scheduled_expired = scheduled.expired;
                report.send_failed += scheduled.send_failed;
                report.errors += scheduled.errors;
            }
            Err(error) => {
                tracing::warn!(%error, "passage des tâches planifiées impossible");
                report.errors += 1;
            }
        }
        self.expire_commands(now, &mut report).await;
        self.expire_ai_actions(now, &mut report).await;
        // Campagnes de mise à jour des agents (mécanisme 7) : même passage, même horloge.
        match crate::campaigns::tick(
            &self.db,
            self.hub.as_ref(),
            self.config.artifact_base_url.as_deref(),
            self.config.result_grace,
            now,
        )
        .await
        {
            Ok(campaigns) => {
                report.updates_dispatched = campaigns.dispatched;
                report.campaigns_stopped = campaigns.stopped;
                report.campaigns_expired = campaigns.expired;
                report.send_failed += campaigns.send_failed;
                report.errors += campaigns.errors;
            }
            Err(error) => {
                tracing::warn!(%error, "passage des campagnes de mise à jour impossible");
                report.errors += 1;
            }
        }
        if report.dispatched > 0
            || report.updates_dispatched > 0
            || report.campaigns_stopped > 0
            || report.campaigns_expired > 0
            || report.overdue > 0
            || report.expired > 0
            || report.commands_expired > 0
            || report.ai_actions_expired > 0
            || report.scheduled_fired > 0
            || report.scheduled_skipped > 0
            || report.scheduled_dispatched > 0
            || report.scheduled_expired > 0
        {
            tracing::info!(?report, "passage du planificateur");
        }
        count_tick(&report, active_count, running);
        Ok(report)
    }

    /// Clôt, dans chaque organisation concernée, les exécutions de commandes sans fin rapportée
    /// au-delà de leur délai et de [`COMMAND_RESULT_GRACE_SECS`].
    async fn expire_commands(&self, now: OffsetDateTime, report: &mut TickReport) {
        let orgs = match self
            .db
            .scheduler_overdue_command_orgs(now, COMMAND_RESULT_GRACE_SECS)
            .await
        {
            Ok(orgs) => orgs,
            Err(error) => {
                tracing::warn!(%error, "exécutions sans fin non recherchées");
                report.errors += 1;
                return;
            }
        };
        for org in orgs {
            let scope = OrgScope::system_for(org, "scheduler");
            match self
                .db
                .expire_overdue_commands(&scope, now, COMMAND_RESULT_GRACE_SECS)
                .await
            {
                Ok(closed) => report.commands_expired += closed,
                Err(error) => {
                    tracing::warn!(%error, "exécutions sans fin non closes");
                    report.errors += 1;
                }
            }
        }
    }

    /// Écrit `expired` (audité) sur les demandes d'action d'agents IA en attente échues, dans
    /// chaque organisation concernée. Elles se lisent déjà expirées avant ce passage.
    async fn expire_ai_actions(&self, now: OffsetDateTime, report: &mut TickReport) {
        let orgs = match self.db.scheduler_expired_ai_action_orgs(now).await {
            Ok(orgs) => orgs,
            Err(error) => {
                tracing::warn!(%error, "demandes d'agents IA échues non recherchées");
                report.errors += 1;
                return;
            }
        };
        for org in orgs {
            let scope = OrgScope::system_for(org, "scheduler");
            match self.db.expire_ai_action_requests(&scope, now).await {
                Ok(expired) => report.ai_actions_expired += expired,
                Err(error) => {
                    tracing::warn!(%error, "demandes d'agents IA échues non closes");
                    report.errors += 1;
                }
            }
        }
    }

    async fn tick_deployment(
        &self,
        scope: &OrgScope,
        id: DeploymentId,
        now: OffsetDateTime,
        running: &mut Running<'_>,
        report: &mut TickReport,
    ) -> Result<(), Error> {
        let org = scope.org_id();
        let overdue = self.db.expire_overdue_targets(scope, id, now).await?;
        report.overdue += overdue;
        running.release(org, u64::from(overdue));
        let deployment = self.db.get_deployment(scope, id).await?;
        if !deployment.status.is_active() {
            // Annulé avec des installations en cours : l'arrêt est redemandé à chaque passage, pour
            // un agent hors ligne au moment de l'annulation ou un ordre perdu.
            for (machine, agent) in self.db.stoppable_targets(scope, id).await? {
                if !self.hub.is_online(&agent) {
                    continue;
                }
                let order = ServerMessage::CancelDeployment { deployment_id: id };
                if let Err(error) = self.hub.send(&agent, order) {
                    tracing::info!(deployment_id = %id, machine_id = %machine, %error, "arrêt d'installation non remis");
                }
            }
            return Ok(());
        }
        if deployment.counts.pending == 0 {
            return self.db.refresh_deployment_status(scope, id, now).await;
        }
        if now < deployment.expires_at {
            // Pas encore commencé, ou hors de sa fenêtre : rien à lire de plus (issue #282, un
            // déploiement en attente ne coûte pas ses candidats à chaque passage).
            if now < deployment.start_at {
                return Ok(());
            }
            if let Some(window) = deployment.maintenance_window_id {
                let window = self.db.get_maintenance_window(scope, window).await?;
                if window.rule.open_at(now)?.is_none() {
                    return Ok(());
                }
            }
        }
        let candidates = self.db.deployment_candidates(scope, id).await?;
        if now >= deployment.expires_at {
            let offline: Vec<MachineId> = candidates
                .iter()
                .filter(|c| !self.reachable(c))
                .map(|c| c.machine_id)
                .collect();
            report.expired += self
                .db
                .expire_pending_targets(scope, id, &offline, now)
                .await?;
            return Ok(());
        }
        let global_room = u64::from(self.config.max_running).saturating_sub(*running.total);
        // Part de l'organisation (#161) : tous ses déploiements confondus, même seule.
        let org_room = u64::from(self.config.max_running_per_org).saturating_sub(running.of(org));
        let own_room = deployment
            .max_concurrency
            .saturating_sub(deployment.counts.running);
        let room = u32::try_from(global_room.min(org_room).min(u64::from(own_room))).unwrap_or(0);
        if room == 0 {
            return Ok(());
        }
        // Pas d'installation pendant un relevé (#346) : la machine attend sa fin (20 minutes au plus).
        let scanning = match deployment.kind {
            DeploymentKind::WindowsUpdates => self.db.machines_scanning_updates(scope).await?,
            DeploymentKind::Package => HashSet::new(),
        };
        let reachable: Vec<&TargetCandidate> = candidates
            .iter()
            .filter(|c| self.reachable(c) && !scanning.contains(&c.machine_id))
            .take(usize::try_from(room).unwrap_or(0))
            .collect();
        if reachable.is_empty() {
            return Ok(());
        }
        let plan = self.plan(scope, &deployment).await?;
        let needs_token = matches!(&plan, Plan::Package(v) if v.kind.needs_file());
        let mut tokens = HashMap::new();
        let mut claims = Vec::with_capacity(reachable.len());
        for candidate in &reachable {
            let hash = if needs_token {
                let (token, hash) = new_download_token()?;
                tokens.insert(candidate.machine_id, token);
                Some(hash)
            } else {
                None
            };
            claims.push(TargetClaim {
                machine_id: candidate.machine_id,
                download_token_hash: hash,
            });
        }
        let timeout = time::Duration::seconds(i64::from(deployment.timeout_secs));
        let deadline = now + timeout + to_time(self.config.result_grace);
        let claimed = self
            .db
            .claim_targets(scope, id, &claims, room, now, deadline)
            .await?;
        for claimed in claimed {
            let machine = claimed.machine_id;
            let Some(candidate) = reachable.iter().find(|c| c.machine_id == machine) else {
                continue;
            };
            let prepared = self
                .prepare(
                    scope,
                    &deployment,
                    &plan,
                    machine,
                    claimed.attempt,
                    tokens.get(&machine),
                )
                .await?;
            match prepared {
                Prepared::Send(message) => match self.hub.send(&candidate.agent_id, message) {
                    Ok(()) => {
                        report.dispatched += 1;
                        running.take(org);
                    }
                    Err(error) => {
                        tracing::info!(deployment_id = %id, machine_id = %machine, %error, "ordre de déploiement non remis");
                        report.send_failed += 1;
                        let status = self
                            .db
                            .release_target(scope, id, machine, &error.to_string(), now)
                            .await?;
                        if status == TargetStatus::Cancelled {
                            tracing::info!(deployment_id = %id, machine_id = %machine, "déploiement annulé entre-temps : machine close");
                        }
                    }
                },
                Prepared::Settle(outcome) => {
                    let label = finished_label(outcome.success);
                    self.db
                        .record_target_outcome(scope, id, machine, None, outcome, now)
                        .await?;
                    metrics::DEPLOY_INSTALLS_FINISHED.inc(&[label]);
                }
            }
        }
        Ok(())
    }

    /// Joignable : machine active et agent connecté (la passerelle fait foi, pas la colonne
    /// `status`).
    fn reachable(&self, candidate: &TargetCandidate) -> bool {
        !candidate.disabled && self.hub.is_online(&candidate.agent_id)
    }

    async fn plan(&self, scope: &OrgScope, deployment: &Deployment) -> Result<Plan, Error> {
        match deployment.kind {
            DeploymentKind::WindowsUpdates => Ok(Plan::Updates),
            DeploymentKind::Package => {
                let Some(version_id) = deployment.package_version_id else {
                    return Ok(Plan::Unservable(
                        "déploiement sans version de paquet".into(),
                    ));
                };
                let version = self.db.get_package_version(scope, version_id).await?;
                if !version.is_ready() {
                    return Ok(Plan::Unservable(
                        "version retirée du dépôt ou fichier absent".into(),
                    ));
                }
                if version.kind.needs_file() && self.config.artifact_base_url.is_none() {
                    return Ok(Plan::Unservable(
                        "dépôt des binaires non joignable par les agents (RMM_PACKAGES_PUBLIC_URL \
                         absente)"
                            .into(),
                    ));
                }
                Ok(Plan::Package(Box::new(version)))
            }
        }
    }

    async fn prepare(
        &self,
        scope: &OrgScope,
        deployment: &Deployment,
        plan: &Plan,
        machine: MachineId,
        attempt: u32,
        token: Option<&String>,
    ) -> Result<Prepared, Error> {
        match plan {
            Plan::Unservable(reason) => Ok(Prepared::Settle(TargetOutcome::failure(reason))),
            Plan::Updates => {
                let update_ids = if deployment.update_ids.is_empty() {
                    // Jamais relevé n'est pas « à jour » (issue #337) : échec explicite.
                    let Some(pending) = self.db.pending_update_ids(scope, machine).await? else {
                        return Ok(Prepared::Settle(TargetOutcome::failure(
                            UPDATES_NEVER_SCANNED_REASON,
                        )));
                    };
                    pending
                } else {
                    deployment.update_ids.clone()
                };
                if update_ids.is_empty() {
                    return Ok(Prepared::Settle(TargetOutcome {
                        success: true,
                        cancelled: false,
                        reboot_required: false,
                        exit_code: None,
                        failure_reason: None,
                        log_tail: "aucun correctif en attente relevé sur la machine".into(),
                        started_at: None,
                        update_results: None,
                        attempt: None,
                    }));
                }
                Ok(Prepared::Send(ServerMessage::InstallWindowsUpdates(
                    InstallUpdates {
                        deployment_id: deployment.id,
                        update_ids,
                        timeout_secs: deployment.timeout_secs,
                        attempt: Some(attempt),
                    },
                )))
            }
            Plan::Package(version) => {
                let source = match version.kind {
                    PackageKind::Winget => PackageSource::Winget {
                        id: version.winget_id.clone().unwrap_or_default(),
                        version: version.winget_version.clone(),
                        source: version.winget_source.clone(),
                    },
                    PackageKind::Msi | PackageKind::Exe | PackageKind::Deb | PackageKind::Rpm => {
                        let (Some(file), Some(base), Some(token)) = (
                            version.file.as_ref(),
                            self.config.artifact_base_url.as_deref(),
                            token,
                        ) else {
                            return Ok(Prepared::Settle(TargetOutcome::failure(
                                "fichier du paquet non servable",
                            )));
                        };
                        let artifact = Artifact {
                            url: format!(
                                "{}/packages/{}/{}/{}",
                                base.trim_end_matches('/'),
                                deployment.id,
                                machine,
                                token
                            ),
                            size: file.size,
                            sha256: file.sha256,
                        };
                        match version.kind {
                            PackageKind::Msi => PackageSource::Msi { artifact },
                            PackageKind::Deb => PackageSource::Deb { artifact },
                            PackageKind::Rpm => PackageSource::Rpm { artifact },
                            _ => PackageSource::Exe { artifact },
                        }
                    }
                };
                Ok(Prepared::Send(ServerMessage::InstallPackage(
                    PackageInstall {
                        deployment_id: deployment.id,
                        source,
                        args: version.install_args.clone(),
                        success_exit_codes: version.success_exit_codes.clone(),
                        timeout_secs: deployment.timeout_secs,
                        attempt: Some(attempt),
                    },
                )))
            }
        }
    }

    /// Traite un message d'agent. Rend `true` s'il a changé l'état d'un déploiement. Un résultat
    /// qui ne correspond à aucune installation en cours de cette machine (déjà enregistré par la
    /// passerelle, doublon, déjà échu, autre organisation, autre tentative) est ignoré : le même
    /// enregistrement que celui de la passerelle ([`Database::record_agent_deployment_message`]),
    /// rejoué, ne change rien.
    pub async fn handle_event(&self, event: &AgentEvent) -> Result<bool, Error> {
        let scope = OrgScope::system_for(event.org.clone(), "scheduler");
        if let AgentMessage::Error {
            correlation: Correlation::Request(request),
            error,
        } = &event.message
        {
            // Échec d'un relevé des correctifs, si l'erreur répond bien à sa demande (#346).
            let code = scan_error_code(&error.message);
            if self
                .db
                .fail_update_scan(&scope, event.machine, *request, &code, self.clock.now())
                .await?
            {
                tracing::info!(machine_id = %event.machine, code, "relevé des correctifs en échec : réessayé plus tard");
            }
            return Ok(false);
        }
        let recorded = self
            .db
            .record_agent_deployment_message(
                &scope,
                event.machine,
                event.agent,
                &event.message,
                self.clock.now(),
            )
            .await?;
        if recorded.is_none() && is_deployment_result(&event.message) {
            tracing::debug!(
                machine_id = %event.machine,
                "résultat de déploiement déjà enregistré ou sans installation en cours"
            );
        }
        Ok(recorded.is_some())
    }

    async fn tick_logged(&self) {
        if let Err(error) = self.tick().await {
            metrics::SCHEDULER_TICKS.inc(&["error"]);
            tracing::warn!(%error, "passage du planificateur impossible");
        }
    }

    /// Fait tourner le planificateur jusqu'à l'annulation de `shutdown` : un passage à chaque
    /// intervalle et après les résultats d'agents, regroupés ([`Rerun`]).
    pub async fn run(self: Arc<Self>, shutdown: CancellationToken) {
        let mut events = self.hub.subscribe();
        let mut events_open = true;
        let mut interval = tokio::time::interval(self.config.tick);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut rerun = Rerun::default();
        let mut retention = tokio::time::interval(RETENTION_PURGE_PERIOD);
        retention.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut usage = tokio::time::interval(DEVICE_USAGE_PERIOD);
        usage.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut update_scans =
            tokio::time::interval_at(Instant::now() + UPDATE_SCANS_PERIOD, UPDATE_SCANS_PERIOD);
        update_scans.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        tracing::info!(
            tick_secs = self.config.tick.as_secs(),
            max_running = self.config.max_running,
            max_running_per_org = self.config.max_running_per_org,
            "planificateur des déploiements démarré"
        );
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                received = events.recv(), if events_open => match received {
                    Ok(event) => match self.handle_event(&event).await {
                        // Résultat déjà enregistré par la passerelle : une place s'est libérée.
                        Ok(changed) => {
                            if changed
                                || is_deployment_result(&event.message)
                                || is_update_report(&event.message)
                            {
                                rerun.request(Instant::now());
                            }
                        }
                        Err(error) => {
                            tracing::warn!(%error, "résultat de déploiement non enregistré");
                        }
                    },
                    Err(RecvError::Lagged(lost)) => {
                        // Les résultats sont déjà en base (passerelle) : un passage suffit.
                        tracing::warn!(lost, "messages d'agents manqués par le planificateur");
                        rerun.request(Instant::now());
                    }
                    Err(RecvError::Closed) => {
                        tracing::warn!("flux des messages d'agents fermé");
                        events_open = false;
                    }
                },
                () = tokio::time::sleep_until(rerun.due().unwrap_or_else(Instant::now)), if rerun.due().is_some() => {
                    self.tick_logged().await;
                    rerun.ran(Instant::now());
                }
                _ = interval.tick() => {
                    self.tick_logged().await;
                    rerun.ran(Instant::now());
                }
                _ = retention.tick(), if self.retention_days.is_some() => {
                    match self.purge_retention().await {
                        Ok(report) if report.errors > 0 => {
                            tracing::warn!(errors = report.errors, "purge de conservation incomplète : reprise au passage suivant");
                        }
                        Ok(_) => {}
                        Err(error) => tracing::warn!(%error, "purge de conservation en échec"),
                    }
                }
                _ = update_scans.tick() => {
                    if let Err(error) = self.scan_updates().await {
                        tracing::warn!(%error, "relevé quotidien des correctifs Windows en échec : repris au passage suivant");
                    }
                }
                _ = usage.tick(), if self.hosting.is_hosted() => {
                    match self.record_device_usage().await {
                        Ok(0) => {}
                        Ok(organizations) => tracing::info!(organizations, "relevé des appareils facturables"),
                        Err(error) => tracing::warn!(%error, "relevé des appareils facturables en échec : repris au passage suivant"),
                    }
                }
            }
        }
        tracing::info!("planificateur des déploiements arrêté");
    }
}

#[cfg(test)]
mod tests {
    use rmm_protocol::package::{
        InstallStatus, InstallUpdatesResult, PackageResult, UpdateInstallResult,
    };

    use super::*;

    fn deployment(org: &str, active: bool) -> SchedulerDeployment {
        SchedulerDeployment {
            org: OrgId::new(org).expect("organisation"),
            id: DeploymentId::new_random(),
            active,
        }
    }

    #[test]
    fn les_deploiements_sont_parcourus_a_tour_de_role_entre_organisations() {
        // #161 : avant, du plus ancien au plus récent ; les trois déploiements de A passaient
        // avant celui de B.
        let a1 = deployment("org-a", true);
        let a2 = deployment("org-a", true);
        let b1 = deployment("org-b", true);
        let a3 = deployment("org-a", true);
        let c1 = deployment("org-c", true);
        let cancelled = deployment("org-a", false);
        let received = vec![
            cancelled.clone(),
            a1.clone(),
            a2.clone(),
            b1.clone(),
            a3.clone(),
            c1.clone(),
        ];
        let order = |running: &HashMap<OrgId, u64>| -> Vec<DeploymentId> {
            round_robin(received.clone(), running)
                .into_iter()
                .map(|d| d.id)
                .collect()
        };
        assert_eq!(
            order(&HashMap::new()),
            vec![cancelled.id, a1.id, b1.id, c1.id, a2.id, a3.id],
            "annulés d'abord, puis un déploiement par organisation et par tour"
        );
        // L'organisation la plus chargée passe après les autres.
        let loaded = HashMap::from([(a1.org.clone(), 25), (b1.org.clone(), 1)]);
        assert_eq!(
            order(&loaded),
            vec![cancelled.id, c1.id, b1.id, a1.id, a2.id, a3.id]
        );
    }

    #[test]
    fn la_part_d_une_organisation_est_tenue_a_jour_pendant_le_passage() {
        let a = OrgId::new("org-a").expect("organisation");
        let b = OrgId::new("org-b").expect("organisation");
        let mut total = 3;
        let mut by_org = HashMap::from([(a.clone(), 3)]);
        let mut running = Running {
            total: &mut total,
            by_org: &mut by_org,
        };
        running.take(&b);
        running.release(&a, 2);
        running.release(&b, 5);
        assert_eq!((running.of(&a), running.of(&b)), (1, 0));
        assert_eq!(total, 1);
    }

    #[test]
    fn une_rafale_de_messages_ne_demande_qu_un_passage_par_ecart() {
        // Avant (#5) : un passage complet par message ; mille messages, mille passages.
        let start = Instant::now();
        let mut rerun = Rerun::default();
        rerun.request(start);
        assert_eq!(rerun.due(), Some(start), "premier message : tout de suite");
        rerun.ran(start);
        let mut ticks = 1;
        let mut now = start;
        for i in 0..1000u64 {
            now = start + Duration::from_millis(i);
            rerun.request(now);
            if let Some(due) = rerun.due()
                && due <= now
            {
                rerun.ran(now);
                ticks += 1;
            }
        }
        // Une seconde de messages : le passage suivant est dû une seconde après le premier.
        assert_eq!(ticks, 1);
        assert_eq!(rerun.due(), Some(start + EVENT_TICK_SPACING));
        assert!(now < start + EVENT_TICK_SPACING);
    }

    #[test]
    fn un_passage_d_intervalle_sert_les_demandes_en_attente() {
        let start = Instant::now();
        let mut rerun = Rerun::default();
        rerun.ran(start);
        rerun.request(start + Duration::from_millis(10));
        assert!(rerun.due().is_some());
        rerun.ran(start + Duration::from_millis(20));
        assert_eq!(rerun.due(), None);
        // Après un temps calme, un message est servi sans attendre.
        let later = start + Duration::from_secs(5);
        rerun.request(later);
        assert_eq!(rerun.due(), Some(later));
    }

    fn result(status: InstallStatus, exit_code: Option<i32>) -> PackageResult {
        PackageResult {
            deployment_id: DeploymentId::new_random(),
            status,
            exit_code,
            started_at: OffsetDateTime::UNIX_EPOCH,
            duration_ms: 10,
            log_tail: "fin du journal".into(),
            attempt: None,
        }
    }

    #[test]
    fn la_tentative_du_resultat_passe_dans_l_issue() {
        let mut late = result(InstallStatus::TimedOut, None);
        assert_eq!(package_outcome(&late).attempt, None);
        late.attempt = Some(1);
        assert_eq!(package_outcome(&late).attempt, Some(1));
        let updates = InstallUpdatesResult {
            deployment_id: DeploymentId::new_random(),
            results: Vec::new(),
            reboot_required: false,
            started_at: OffsetDateTime::UNIX_EPOCH,
            duration_ms: 1,
            attempt: Some(4),
        };
        assert_eq!(updates_outcome(&updates).attempt, Some(4));
    }

    #[test]
    fn le_code_3010_signale_le_redemarrage_requis() {
        let outcome = package_outcome(&result(
            InstallStatus::Succeeded {
                reboot_required: false,
            },
            Some(3010),
        ));
        assert!(outcome.success && outcome.reboot_required);
        let outcome = package_outcome(&result(
            InstallStatus::Succeeded {
                reboot_required: false,
            },
            Some(0),
        ));
        assert!(outcome.success && !outcome.reboot_required);
        let outcome = package_outcome(&result(
            InstallStatus::Failed {
                reason: "code 1603".into(),
            },
            Some(1603),
        ));
        assert!(!outcome.success);
        assert_eq!(outcome.exit_code, Some(1603));
        assert_eq!(outcome.failure_reason.as_deref(), Some("code 1603"));
        assert!(!package_outcome(&result(InstallStatus::IntegrityError, None)).success);
    }

    #[test]
    fn des_correctifs_reussissent_ensemble_ou_echouent_en_le_disant() {
        let installed = |id: &str, status| UpdateInstallResult {
            update_id: id.into(),
            status,
            hresult: None,
        };
        let all_ok = InstallUpdatesResult {
            deployment_id: DeploymentId::new_random(),
            results: vec![installed(
                "a",
                InstallStatus::Succeeded {
                    reboot_required: true,
                },
            )],
            reboot_required: false,
            started_at: OffsetDateTime::UNIX_EPOCH,
            duration_ms: 1,
            attempt: None,
        };
        let outcome = updates_outcome(&all_ok);
        assert!(outcome.success && outcome.reboot_required);
        assert!(outcome.update_results.is_some());
        let mixed = InstallUpdatesResult {
            results: vec![
                installed(
                    "a",
                    InstallStatus::Succeeded {
                        reboot_required: false,
                    },
                ),
                installed(
                    "b",
                    InstallStatus::Failed {
                        reason: "0x80240022".into(),
                    },
                ),
            ],
            ..all_ok
        };
        let outcome = updates_outcome(&mixed);
        assert!(!outcome.success);
        assert_eq!(
            outcome.failure_reason.as_deref(),
            Some("1 correctif(s) en échec : b")
        );
    }
}
