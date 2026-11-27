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
//!    déploiement et du plafond global, **puis** leur envoie l'ordre. Une machine hors ligne reste en
//!    attente : elle sera servie si elle revient pendant une ouverture.
//!
//! Les résultats arrivent par [`rmm_server_core::AgentHub::subscribe`] ([`Scheduler::handle_event`]).
//! La passerelle ne les enregistre pas : un message perdu (`Lagged`) est rattrapé par l'échéance
//! du point 1. Tout l'état est en base ; une cible réservée n'est jamais renvoyée, même après un
//! redémarrage (pas de double installation).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use rmm_protocol::ids::DeploymentId;
use rmm_protocol::messages::{AgentMessage, Correlation, PackageStage, ServerMessage};
use rmm_protocol::package::{
    Artifact, InstallStatus, InstallUpdates, InstallUpdatesResult, PackageInstall, PackageResult,
    PackageSource, REBOOT_REQUIRED_EXIT_CODE,
};
use rmm_server_core::repo::deployments::{
    Deployment, DeploymentKind, TargetCandidate, TargetClaim, TargetOutcome, new_download_token,
};
use rmm_server_core::repo::packages::{PackageKind, PackageVersion};
use rmm_server_core::{AgentEvent, AgentHub, Database, Error, MachineId, OrgScope, metrics};
use time::OffsetDateTime;
use tokio::sync::broadcast::error::RecvError;
use tokio_util::sync::CancellationToken;

use crate::Clock;

/// Réglages du planificateur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchedulerConfig {
    /// Intervalle entre deux passages (un résultat d'agent déclenche aussi un passage).
    pub tick: Duration,
    /// Plafond global d'installations en cours, tous déploiements confondus (P5).
    pub max_running: u32,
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
}

/// Le planificateur.
pub struct Scheduler {
    db: Database,
    hub: Arc<dyn AgentHub>,
    clock: Arc<dyn Clock>,
    config: SchedulerConfig,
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

fn stage_str(stage: PackageStage) -> &'static str {
    match stage {
        PackageStage::Downloading => "downloading",
        PackageStage::Verifying => "verifying",
        PackageStage::Installing => "installing",
    }
}

/// Issue d'une installation de paquet rapportée par l'agent.
pub fn package_outcome(result: &PackageResult) -> TargetOutcome {
    let (success, reboot_required, reason) = match &result.status {
        InstallStatus::Succeeded { reboot_required } => (
            true,
            *reboot_required || result.exit_code == Some(REBOOT_REQUIRED_EXIT_CODE),
            None,
        ),
        InstallStatus::Failed { reason } => (false, false, Some(reason.clone())),
        InstallStatus::TimedOut => (
            false,
            false,
            Some("délai d'installation dépassé sur le poste".to_owned()),
        ),
        InstallStatus::IntegrityError => (
            false,
            false,
            Some(
                "fichier téléchargé altéré (taille ou empreinte) : rien n'a été exécuté".to_owned(),
            ),
        ),
    };
    TargetOutcome {
        success,
        reboot_required,
        exit_code: result.exit_code,
        failure_reason: reason,
        log_tail: result.log_tail.clone(),
        started_at: Some(result.started_at),
        update_results: None,
    }
}

fn install_status_str(status: &InstallStatus) -> String {
    match status {
        InstallStatus::Succeeded {
            reboot_required: true,
        } => "réussi, redémarrage requis".to_owned(),
        InstallStatus::Succeeded { .. } => "réussi".to_owned(),
        InstallStatus::Failed { reason } => format!("échec : {reason}"),
        InstallStatus::TimedOut => "délai dépassé".to_owned(),
        InstallStatus::IntegrityError => "intégrité".to_owned(),
    }
}

/// Issue d'une installation de correctifs : réussie si chaque correctif l'est.
pub fn updates_outcome(result: &InstallUpdatesResult) -> TargetOutcome {
    let failed: Vec<&str> = result
        .results
        .iter()
        .filter(|r| !matches!(r.status, InstallStatus::Succeeded { .. }))
        .map(|r| r.update_id.as_str())
        .collect();
    let reboot_required = result.reboot_required
        || result.results.iter().any(|r| {
            matches!(
                r.status,
                InstallStatus::Succeeded {
                    reboot_required: true
                }
            )
        });
    let log_tail = result
        .results
        .iter()
        .map(|r| {
            let hresult = r
                .hresult
                .map(|h| format!(" (HRESULT 0x{h:08x})"))
                .unwrap_or_default();
            format!(
                "{} : {}{hresult}",
                r.update_id,
                install_status_str(&r.status)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let failure_reason = (!failed.is_empty()).then(|| {
        format!(
            "{} correctif(s) en échec : {}",
            failed.len(),
            failed.join(", ")
        )
    });
    TargetOutcome {
        success: failed.is_empty(),
        reboot_required,
        exit_code: None,
        failure_reason,
        log_tail,
        started_at: Some(result.started_at),
        update_results: serde_json::to_value(&result.results).ok(),
    }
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
        }
    }

    pub fn config(&self) -> &SchedulerConfig {
        &self.config
    }

    /// Un passage sur tous les déploiements actifs. L'échec d'un déploiement est journalisé et
    /// n'empêche pas les autres.
    pub async fn tick(&self) -> Result<TickReport, Error> {
        let now = self.clock.now();
        let mut report = TickReport::default();
        let active = self.db.scheduler_active_deployments().await?;
        let mut running = self.db.scheduler_running_targets().await?;
        let active_count = active.len();
        for (org, id) in active {
            let scope = OrgScope::system_for(org, "scheduler");
            if let Err(error) = self
                .tick_deployment(&scope, id, now, &mut running, &mut report)
                .await
            {
                tracing::warn!(deployment_id = %id, %error, "passage du planificateur en échec");
                report.errors += 1;
            }
        }
        if report.dispatched > 0 || report.overdue > 0 || report.expired > 0 {
            tracing::info!(?report, "passage du planificateur");
        }
        count_tick(&report, active_count, running);
        Ok(report)
    }

    async fn tick_deployment(
        &self,
        scope: &OrgScope,
        id: DeploymentId,
        now: OffsetDateTime,
        running: &mut u64,
        report: &mut TickReport,
    ) -> Result<(), Error> {
        let overdue = self.db.expire_overdue_targets(scope, id, now).await?;
        report.overdue += overdue;
        *running = running.saturating_sub(u64::from(overdue));
        let deployment = self.db.get_deployment(scope, id).await?;
        if !deployment.status.is_active() {
            return Ok(());
        }
        if deployment.counts.pending == 0 {
            return self.db.refresh_deployment_status(scope, id, now).await;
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
        if now < deployment.start_at {
            return Ok(());
        }
        if let Some(window) = deployment.maintenance_window_id {
            let window = self.db.get_maintenance_window(scope, window).await?;
            if window.rule.open_at(now)?.is_none() {
                return Ok(());
            }
        }
        let global_room = u64::from(self.config.max_running).saturating_sub(*running);
        let own_room = deployment
            .max_concurrency
            .saturating_sub(deployment.counts.running);
        let room = u32::try_from(global_room.min(u64::from(own_room))).unwrap_or(0);
        if room == 0 {
            return Ok(());
        }
        let reachable: Vec<&TargetCandidate> = candidates
            .iter()
            .filter(|c| self.reachable(c))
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
        for machine in claimed {
            let Some(candidate) = reachable.iter().find(|c| c.machine_id == machine) else {
                continue;
            };
            let prepared = self
                .prepare(scope, &deployment, &plan, machine, tokens.get(&machine))
                .await?;
            match prepared {
                Prepared::Send(message) => match self.hub.send(&candidate.agent_id, message) {
                    Ok(()) => {
                        report.dispatched += 1;
                        *running += 1;
                    }
                    Err(error) => {
                        tracing::info!(deployment_id = %id, machine_id = %machine, %error, "ordre de déploiement non remis");
                        report.send_failed += 1;
                        self.db
                            .release_target(scope, id, machine, &error.to_string(), now)
                            .await?;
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
        token: Option<&String>,
    ) -> Result<Prepared, Error> {
        match plan {
            Plan::Unservable(reason) => Ok(Prepared::Settle(TargetOutcome::failure(reason))),
            Plan::Updates => {
                let update_ids = if deployment.update_ids.is_empty() {
                    self.db.pending_update_ids(scope, machine).await?
                } else {
                    deployment.update_ids.clone()
                };
                if update_ids.is_empty() {
                    return Ok(Prepared::Settle(TargetOutcome {
                        success: true,
                        reboot_required: false,
                        exit_code: None,
                        failure_reason: None,
                        log_tail: "aucun correctif en attente relevé sur la machine".into(),
                        started_at: None,
                        update_results: None,
                    }));
                }
                Ok(Prepared::Send(ServerMessage::InstallWindowsUpdates(
                    InstallUpdates {
                        deployment_id: deployment.id,
                        update_ids,
                        timeout_secs: deployment.timeout_secs,
                    },
                )))
            }
            Plan::Package(version) => {
                let source = match version.kind {
                    PackageKind::Winget => PackageSource::Winget {
                        id: version.winget_id.clone().unwrap_or_default(),
                        version: version.winget_version.clone(),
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
                    },
                )))
            }
        }
    }

    /// Traite un message d'agent. Rend `true` s'il a changé l'état d'un déploiement (un passage
    /// est alors utile : une place s'est libérée). Un résultat qui ne correspond à aucune
    /// installation en cours de cette machine (doublon, déjà échu, autre organisation) est ignoré.
    pub async fn handle_event(&self, event: &AgentEvent) -> Result<bool, Error> {
        let scope = OrgScope::system_for(event.org.clone(), "scheduler");
        let now = self.clock.now();
        let success = match &event.message {
            AgentMessage::PackageResult(result) => package_outcome(result).success,
            AgentMessage::WindowsUpdatesInstalled(result) => updates_outcome(result).success,
            _ => false,
        };
        let result = match &event.message {
            AgentMessage::PackageProgress {
                deployment_id,
                stage,
            } => {
                return match self
                    .db
                    .record_target_stage(
                        &scope,
                        *deployment_id,
                        event.machine,
                        event.agent,
                        stage_str(*stage),
                    )
                    .await
                {
                    Ok(()) | Err(Error::NotFound) => Ok(false),
                    Err(error) => Err(error),
                };
            }
            AgentMessage::PackageResult(result) => self
                .db
                .record_target_outcome(
                    &scope,
                    result.deployment_id,
                    event.machine,
                    Some(event.agent),
                    package_outcome(result),
                    now,
                )
                .await
                .map(|_| ()),
            AgentMessage::WindowsUpdatesInstalled(result) => {
                let recorded = self
                    .db
                    .record_target_outcome(
                        &scope,
                        result.deployment_id,
                        event.machine,
                        Some(event.agent),
                        updates_outcome(result),
                        now,
                    )
                    .await;
                if recorded.is_ok() {
                    let installed: Vec<String> = result
                        .results
                        .iter()
                        .filter(|r| matches!(r.status, InstallStatus::Succeeded { .. }))
                        .map(|r| r.update_id.clone())
                        .collect();
                    if !installed.is_empty() {
                        self.db
                            .remove_pending_updates(&scope, event.machine, &installed)
                            .await?;
                    }
                }
                recorded.map(|_| ())
            }
            AgentMessage::Error {
                correlation: Correlation::Deployment(deployment_id),
                error,
            } => self
                .db
                .record_target_outcome(
                    &scope,
                    *deployment_id,
                    event.machine,
                    Some(event.agent),
                    TargetOutcome::failure(format!(
                        "refus de l'agent ({:?}) : {}",
                        error.code, error.message
                    )),
                    now,
                )
                .await
                .map(|_| ()),
            _ => return Ok(false),
        };
        match result {
            Ok(()) => {
                metrics::DEPLOY_INSTALLS_FINISHED.inc(&[finished_label(success)]);
                Ok(true)
            }
            Err(Error::NotFound) => {
                tracing::debug!(
                    machine_id = %event.machine,
                    "résultat de déploiement sans installation en cours : ignoré"
                );
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }

    async fn tick_logged(&self) {
        if let Err(error) = self.tick().await {
            metrics::SCHEDULER_TICKS.inc(&["error"]);
            tracing::warn!(%error, "passage du planificateur impossible");
        }
    }

    /// Fait tourner le planificateur jusqu'à l'annulation de `shutdown` : un passage à chaque
    /// intervalle et après chaque résultat d'agent.
    pub async fn run(self: Arc<Self>, shutdown: CancellationToken) {
        let mut events = self.hub.subscribe();
        let mut events_open = true;
        let mut interval = tokio::time::interval(self.config.tick);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        tracing::info!(
            tick_secs = self.config.tick.as_secs(),
            max_running = self.config.max_running,
            "planificateur des déploiements démarré"
        );
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                received = events.recv(), if events_open => match received {
                    Ok(event) => match self.handle_event(&event).await {
                        Ok(true) => self.tick_logged().await,
                        Ok(false) => {}
                        Err(error) => {
                            tracing::warn!(%error, "résultat de déploiement non enregistré");
                        }
                    },
                    Err(RecvError::Lagged(lost)) => {
                        tracing::warn!(
                            lost,
                            "messages d'agents perdus par le planificateur : les installations \
                             concernées seront closes à leur échéance"
                        );
                    }
                    Err(RecvError::Closed) => {
                        tracing::warn!("flux des messages d'agents fermé");
                        events_open = false;
                    }
                },
                _ = interval.tick() => self.tick_logged().await,
            }
        }
        tracing::info!("planificateur des déploiements arrêté");
    }
}

#[cfg(test)]
mod tests {
    use rmm_protocol::package::UpdateInstallResult;

    use super::*;

    fn result(status: InstallStatus, exit_code: Option<i32>) -> PackageResult {
        PackageResult {
            deployment_id: DeploymentId::new_random(),
            status,
            exit_code,
            started_at: OffsetDateTime::UNIX_EPOCH,
            duration_ms: 10,
            log_tail: "fin du journal".into(),
        }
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
