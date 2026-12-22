//! Relevé quotidien des correctifs Windows (issue #346) : chaque machine Windows active est
//! interrogée environ toutes les 24 heures, sans action du technicien. Lecture seule : le seul ordre
//! envoyé est `ListWindowsUpdates`.
//!
//! Un passage ([`tick`]), sur son propre intervalle ([`UPDATE_SCANS_PERIOD`]), toutes organisations :
//!
//! 1. clôt en échec les demandes restées sans réponse ;
//! 2. choisit parmi les machines dues **et jointes**, dans la limite de [`UpdateScanLimits`]
//!    (envois par passage, demandes en cours au total et par organisation) ;
//! 3. réserve chacune en base **puis** lui envoie l'ordre.
//!
//! Le débit constant étale le parc : ni un démarrage du serveur ni une reconnexion de masse ne
//! provoque de pic. Une machine hors ligne reste due et sera servie à son retour. Tout l'état est en
//! base : un redémarrage ne redemande rien de ce qui est récent ou en cours.
//!
//! La réponse n'est pas attendue ici : la passerelle enregistre le relevé comme tout relevé que
//! personne n'attend (issue #337), l'erreur éventuelle arrive par
//! [`crate::Scheduler::handle_event`].

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use rmm_protocol::ids::RequestId;
use rmm_protocol::messages::ServerMessage;
use rmm_server_core::repo::update_scans::DueUpdateScan;
use rmm_server_core::{AgentHub, Database, Error, OrgId, OrgScope};
use time::OffsetDateTime;

/// Intervalle entre deux passages. Le premier vient un intervalle après le démarrage, le temps que
/// les agents se reconnectent.
pub const UPDATE_SCANS_PERIOD: Duration = Duration::from_secs(60);

/// Bornes des relevés demandés par le planificateur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpdateScanLimits {
    /// Demandes envoyées au plus par passage.
    pub per_pass: usize,
    /// Demandes en cours au plus, toutes organisations.
    pub max_running: u64,
    /// Demandes en cours au plus pour une organisation : inférieur à [`Self::max_running`], il laisse
    /// toujours des places aux autres (comme #161).
    pub max_running_per_org: u64,
}

impl Default for UpdateScanLimits {
    /// 5 par minute : 7 200 machines par jour au plus.
    fn default() -> Self {
        Self {
            per_pass: 5,
            max_running: 20,
            max_running_per_org: 10,
        }
    }
}

/// Bilan d'un passage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UpdateScanReport {
    /// Relevés demandés.
    pub requested: u32,
    /// Ordres non remis (agent déconnecté entre-temps) : machines toujours dues.
    pub send_failed: u32,
    /// Demandes sans réponse closes en échec.
    pub expired: u64,
}

/// Machines à interroger dans ce passage : à tour de rôle entre organisations, les moins chargées
/// d'abord, dans l'ordre reçu au sein de chacune.
fn select(
    due: Vec<DueUpdateScan>,
    running: &HashMap<OrgId, u64>,
    limits: UpdateScanLimits,
) -> Vec<DueUpdateScan> {
    // Une organisation ne compte que pour son plafond : ses relevés manuels, sans borne, ne
    // privent pas les autres.
    let total: u64 = running
        .values()
        .map(|held| (*held).min(limits.max_running_per_org))
        .sum();
    let room = usize::try_from(limits.max_running.saturating_sub(total))
        .unwrap_or(usize::MAX)
        .min(limits.per_pass);
    let mut queues: Vec<(u64, VecDeque<DueUpdateScan>)> = Vec::new();
    let mut index: HashMap<OrgId, usize> = HashMap::new();
    for scan in due {
        let at = *index.entry(scan.org.clone()).or_insert_with(|| {
            queues.push((
                running.get(&scan.org).copied().unwrap_or(0),
                VecDeque::new(),
            ));
            queues.len() - 1
        });
        if let Some((_, queue)) = queues.get_mut(at) {
            queue.push_back(scan);
        }
    }
    let mut selected = Vec::new();
    while selected.len() < room {
        // Tri stable : à charge égale, l'organisation de la machine due depuis le plus longtemps.
        queues.sort_by_key(|(held, _)| *held);
        let next = queues
            .iter_mut()
            .filter(|(held, _)| *held < limits.max_running_per_org)
            .find_map(|(held, queue)| {
                let scan = queue.pop_front()?;
                *held += 1;
                Some(scan)
            });
        match next {
            Some(scan) => selected.push(scan),
            None => break,
        }
    }
    selected
}

/// Un passage sur tout le parc.
pub async fn tick(
    db: &Database,
    hub: &dyn AgentHub,
    limits: UpdateScanLimits,
    now: OffsetDateTime,
) -> Result<UpdateScanReport, Error> {
    let mut report = UpdateScanReport {
        expired: db.scheduler_expire_update_scans(now).await?,
        ..UpdateScanReport::default()
    };
    let running = db.scheduler_running_update_scans().await?;
    let mut due = db.scheduler_due_update_scans(now).await?;
    // La passerelle fait foi, pas la colonne `status`.
    due.retain(|scan| hub.is_online(&scan.agent));
    for scan in select(due, &running, limits) {
        let scope = OrgScope::system_for(scan.org, "scheduler");
        let request_id = RequestId::new_random();
        if !db
            .claim_update_scan(&scope, scan.machine, request_id, now)
            .await?
        {
            continue;
        }
        match hub.send(
            &scan.agent,
            ServerMessage::ListWindowsUpdates { request_id },
        ) {
            Ok(()) => report.requested += 1,
            Err(error) => {
                tracing::info!(machine_id = %scan.machine, %error, "relevé des correctifs non demandé : machine toujours due");
                report.send_failed += 1;
                db.release_update_scan(&scope, scan.machine, request_id)
                    .await?;
            }
        }
    }
    if report != UpdateScanReport::default() {
        tracing::info!(?report, "relevé quotidien des correctifs Windows");
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use rmm_protocol::ids::AgentId;
    use rmm_server_core::MachineId;

    use super::*;

    fn org(name: &str) -> OrgId {
        OrgId::new(name).expect("organisation")
    }

    fn due(name: &str, count: u8) -> Vec<DueUpdateScan> {
        (0..count)
            .map(|n| DueUpdateScan {
                org: org(name),
                machine: MachineId(uuid::Uuid::from_u128(u128::from(n))),
                agent: AgentId::from_public_key(&[n; 32]),
            })
            .collect()
    }

    fn orgs(selected: &[DueUpdateScan]) -> Vec<&str> {
        selected.iter().map(|s| s.org.as_str()).collect()
    }

    const LIMITS: UpdateScanLimits = UpdateScanLimits {
        per_pass: 4,
        max_running: 10,
        max_running_per_org: 6,
    };

    #[test]
    fn un_passage_n_envoie_que_sa_part_a_tour_de_role() {
        let mut all = due("org-a", 50);
        all.extend(due("org-b", 1));
        let selected = select(all, &HashMap::new(), LIMITS);
        assert_eq!(orgs(&selected), ["org-a", "org-b", "org-a", "org-a"]);
    }

    #[test]
    fn les_demandes_en_cours_bornent_le_total_et_chaque_organisation() {
        let held = |a, b| HashMap::from([(org("org-a"), a), (org("org-b"), b)]);
        // Une place au total.
        assert_eq!(select(due("org-a", 9), &held(3, 6), LIMITS).len(), 1);
        assert!(select(due("org-a", 9), &held(4, 6), LIMITS).is_empty());
        // A est à son plafond : ses machines attendent, celle de C passe.
        let mut all = due("org-a", 9);
        all.extend(due("org-c", 1));
        assert_eq!(orgs(&select(all, &held(6, 0), LIMITS)), ["org-c"]);
        assert_eq!(select(due("org-a", 9), &held(5, 0), LIMITS).len(), 1);
        // Cent relevés manuels dans B n'arrêtent pas A.
        assert_eq!(select(due("org-a", 9), &held(0, 100), LIMITS).len(), 4);
    }
}
