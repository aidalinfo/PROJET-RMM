//! Auto-mise à jour de l'agent, avec retour arrière (CDC §4.3 mécanisme 7 ; S6 ; annexe C.5).
//!
//! Déroulé : le serveur propose une version ([`AgentUpdate`]) ; l'agent télécharge le binaire,
//! vérifie taille et empreinte (et la signature quand le lot 8 sera livré), bascule atomiquement,
//! redémarre, puis le nouvel agent se reconnecte. S'il ne se reconnecte pas dans
//! [`AgentUpdate::rollback_after_secs`], le superviseur de l'agent remet l'ancien binaire.

use serde::{Deserialize, Serialize};

use crate::package::Artifact;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentUpdate {
    pub version: String,
    pub artifact: Artifact,
    /// Signature détachée du binaire. Toujours absente dans cette livraison (lot 8 reporté) : le
    /// point d'accroche existe, la vérification est désactivée tant qu'aucune politique de
    /// signature n'est configurée côté agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    /// Délai accordé au nouvel agent pour se reconnecter avant retour arrière.
    pub rollback_after_secs: u32,
}

/// Avancement rapporté par l'agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum UpdateState {
    Downloading,
    /// Taille et empreinte vérifiées ; bascule imminente.
    Verified,
    /// Refusé avant toute bascule (empreinte, taille, signature) : l'ancien binaire reste en place.
    Rejected {
        reason: String,
    },
    /// Le nouvel agent ne s'est pas reconnecté à temps : l'ancien binaire a été remis.
    RolledBack {
        failed_version: String,
        /// Cause constatée par l'agent (« délai dépassé », « arrêt avant connexion »…), lisible et
        /// sans donnée sensible. Absente des agents antérieurs : champ facultatif.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateStatus {
    pub version: String,
    #[serde(flatten)]
    pub state: UpdateState,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_statut_de_mise_a_jour_est_a_plat() {
        let status = UpdateStatus {
            version: "0.2.0".into(),
            state: UpdateState::RolledBack {
                failed_version: "0.2.0".into(),
                reason: None,
            },
        };
        let json = serde_json::to_value(&status).expect("json");
        assert_eq!(
            json,
            serde_json::json!({"version": "0.2.0", "state": "rolled_back", "failed_version": "0.2.0"})
        );
        assert_eq!(
            serde_json::from_value::<UpdateStatus>(json).expect("lecture"),
            status
        );

        let with_reason = UpdateStatus {
            version: "0.2.0".into(),
            state: UpdateState::RolledBack {
                failed_version: "0.2.0".into(),
                reason: Some("délai dépassé".into()),
            },
        };
        let json = serde_json::to_value(&with_reason).expect("json");
        assert_eq!(json["reason"], "délai dépassé");
        assert_eq!(
            serde_json::from_value::<UpdateStatus>(json).expect("lecture"),
            with_reason
        );
    }

    #[test]
    fn une_mise_a_jour_sans_signature_se_lit() {
        let json = serde_json::json!({
            "version": "0.2.0",
            "artifact": {"url": "https://agents.example/u", "size": 10, "sha256": "00".repeat(32)},
            "rollback_after_secs": 120
        });
        let update: AgentUpdate = serde_json::from_value(json).expect("lecture");
        assert_eq!(update.signature, None);
    }
}
