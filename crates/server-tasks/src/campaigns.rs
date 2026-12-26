//! Déploiement progressif des mises à jour d'agent (CDC §4.3 mécanisme 7 ; ADR 0007).
//!
//! Un passage, pour chaque campagne en cours, toutes organisations :
//!
//! 1. clôt les machines dont l'issue est connue (reconnectée avec la version cible : `succeeded`)
//!    ou perdue (envoyée depuis plus de deux délais de retour arrière et la marge de résultat, sans
//!    nouvelle : `failed`) ;
//! 2. fait **expirer** la campagne arrivée à son échéance (`deadline_at`) : ses machines non
//!    terminées, hors ligne comprises, sont closes et elle passe `expired` ; sinon, **arrête** la
//!    campagne si la part d'échecs (refus, retours arrière, absences de résultat)
//!    dépasse son seuil sur au moins un lot ([`exceeds_threshold`]) : les machines en attente sont
//!    closes, celles en vol vont à leur terme ; ou la clôt si tout est terminé ;
//! 3. sinon, réserve en base des machines **en ligne**, au plus la taille de lot moins celles déjà
//!    en vol, **puis** leur envoie l'ordre `UpdateAgent`, avec une URL de téléchargement à jeton
//!    (`/packages/agent/{campagne}/{machine}/{jeton}`, servie par l'écouteur agents).
//!
//! La fermeture de la session par l'agent après `verified` est attendue (période d'essai du nouvel
//! agent) : elle ne compte jamais comme un échec. Le verdict est la reconnexion avec la nouvelle
//! version, ou un `rolled_back`.
//!
//! [`exceeds_threshold`]: rmm_server_core::repo::agent_updates::exceeds_threshold

use std::collections::HashMap;
use std::time::Duration;

use rmm_protocol::messages::ServerMessage;
use rmm_protocol::package::Artifact;
use rmm_protocol::update::AgentUpdate;
use rmm_server_core::repo::agent_updates::{CampaignStatus, SchedulerCampaign};
use rmm_server_core::repo::deployments::new_download_token;
use rmm_server_core::{AgentHub, Database, Error, OrgScope};
use time::OffsetDateTime;

/// Bilan d'un passage sur les campagnes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CampaignReport {
    /// Ordres `UpdateAgent` remis.
    pub dispatched: u32,
    /// Ordres non remis (agent déconnecté entre la réservation et l'envoi) : machines remises en
    /// attente.
    pub send_failed: u32,
    /// Campagnes arrêtées par le seuil d'échecs pendant ce passage.
    pub stopped: u32,
    /// Campagnes arrivées à échéance pendant ce passage.
    pub expired: u32,
    /// Campagnes dont le passage a échoué (journalisé).
    pub errors: u32,
}

fn to_time(duration: Duration) -> time::Duration {
    time::Duration::try_from(duration).unwrap_or(time::Duration::MAX)
}

/// Délai au-delà duquel une machine en vol sans nouvelle est tenue pour échouée : deux délais de
/// retour arrière (essai, puis confirmation après la bascule) et la marge de résultat.
pub fn lost_after(rollback_after_secs: u32, result_grace: Duration) -> time::Duration {
    time::Duration::seconds(i64::from(rollback_after_secs) * 2) + to_time(result_grace)
}

/// Un passage sur toutes les campagnes en cours.
pub async fn tick(
    db: &Database,
    hub: &dyn AgentHub,
    artifact_base_url: Option<&str>,
    result_grace: Duration,
    now: OffsetDateTime,
) -> Result<CampaignReport, Error> {
    let mut report = CampaignReport::default();
    for campaign in db.scheduler_running_campaigns().await? {
        let id = campaign.id;
        let scope = OrgScope::system_for(campaign.org.clone(), "agent-updates");
        if let Err(error) = tick_campaign(
            db,
            hub,
            &scope,
            &campaign,
            artifact_base_url,
            result_grace,
            now,
            &mut report,
        )
        .await
        {
            tracing::warn!(campaign_id = %id, %error, "passage d'une campagne de mise à jour en échec");
            report.errors += 1;
        }
    }
    Ok(report)
}

#[allow(clippy::too_many_arguments)]
async fn tick_campaign(
    db: &Database,
    hub: &dyn AgentHub,
    scope: &OrgScope,
    campaign: &SchedulerCampaign,
    artifact_base_url: Option<&str>,
    result_grace: Duration,
    now: OffsetDateTime,
    report: &mut CampaignReport,
) -> Result<(), Error> {
    let lost = lost_after(campaign.rollback_after_secs, result_grace);
    db.close_campaign_targets(scope, campaign.id, now, now - lost)
        .await?;
    let state = db.evaluate_campaign(scope, campaign.id, now).await?;
    match state.status {
        CampaignStatus::Running => {}
        CampaignStatus::Stopped => {
            tracing::warn!(
                campaign_id = %campaign.id,
                reason = state.stop_reason.as_deref().unwrap_or_default(),
                "campagne de mise à jour arrêtée"
            );
            report.stopped += 1;
            return Ok(());
        }
        CampaignStatus::Expired => {
            tracing::info!(
                campaign_id = %campaign.id,
                reason = state.stop_reason.as_deref().unwrap_or_default(),
                "campagne de mise à jour arrivée à échéance"
            );
            report.expired += 1;
            return Ok(());
        }
        CampaignStatus::Completed | CampaignStatus::Cancelled => return Ok(()),
    }
    let free = state.batch_size.saturating_sub(state.counts.in_flight);
    if free == 0 || state.counts.pending == 0 {
        return Ok(());
    }
    let Some(base) = artifact_base_url else {
        tracing::warn!(
            campaign_id = %campaign.id,
            "dépôt des binaires non configuré : la campagne attend"
        );
        return Ok(());
    };
    let mut tokens = HashMap::new();
    let mut claims = Vec::new();
    for candidate in db.campaign_candidates(scope, campaign.id).await? {
        if claims.len() >= usize::try_from(free).unwrap_or(usize::MAX) {
            break;
        }
        if candidate.disabled || !hub.is_online(&candidate.agent_id) {
            continue;
        }
        let (token, hash) = new_download_token()?;
        tokens.insert(candidate.machine_id, (candidate.agent_id, token));
        claims.push((candidate.machine_id, hash));
    }
    if claims.is_empty() {
        return Ok(());
    }
    let dispatches = db
        .claim_update_targets(scope, campaign.id, &claims, now, now + lost)
        .await?;
    for dispatch in dispatches {
        let Some((agent, token)) = tokens.get(&dispatch.machine_id) else {
            continue;
        };
        let order = ServerMessage::UpdateAgent(AgentUpdate {
            version: campaign.version.clone(),
            artifact: Artifact {
                url: format!(
                    "{}/packages/agent/{}/{}/{}",
                    base.trim_end_matches('/'),
                    campaign.id,
                    dispatch.machine_id,
                    token
                ),
                size: dispatch.size,
                sha256: dispatch.sha256,
            },
            signature: dispatch.update_signature,
            rollback_after_secs: campaign.rollback_after_secs,
        });
        match hub.send(agent, order) {
            Ok(()) => {
                tracing::info!(
                    campaign_id = %campaign.id,
                    machine_id = %dispatch.machine_id,
                    version = %campaign.version,
                    "mise à jour d'agent envoyée"
                );
                report.dispatched += 1;
            }
            Err(error) => {
                tracing::info!(
                    campaign_id = %campaign.id,
                    machine_id = %dispatch.machine_id,
                    %error,
                    "mise à jour d'agent non remise : machine remise en attente"
                );
                db.release_update_target(scope, campaign.id, dispatch.machine_id)
                    .await?;
                report.send_failed += 1;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_machine_sans_nouvelle_est_perdue_apres_deux_delais_et_la_marge() {
        assert_eq!(
            lost_after(300, Duration::from_secs(600)),
            time::Duration::seconds(1200)
        );
        assert_eq!(lost_after(30, Duration::ZERO), time::Duration::seconds(60));
    }
}
