//! Identifiants des ressources du parc.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

macro_rules! resource_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub Uuid);

        impl $name {
            pub(crate) fn new_random() -> Self {
                Self(Uuid::new_v4())
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0, f)
            }
        }

        impl FromStr for $name {
            type Err = uuid::Error;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                Uuid::parse_str(text).map(Self)
            }
        }
    };
}

resource_id!(
    /// Groupe de machines.
    GroupId
);
resource_id!(
    /// Machine du parc (identifiant interne, distinct de l'identité cryptographique `AgentId`).
    MachineId
);
resource_id!(
    /// Jeton d'enrôlement.
    EnrollmentTokenId
);
resource_id!(
    /// Script de la bibliothèque.
    ScriptId
);
resource_id!(
    /// Tâche planifiée : script de la bibliothèque lancé à intervalle régulier (issue #98).
    ScheduledTaskId
);
resource_id!(
    /// Entrée d'une liste d'IP.
    IpEntryId
);
resource_id!(
    /// Paquet du dépôt (lot 5).
    PackageId
);
resource_id!(
    /// Version installable d'un paquet.
    PackageVersionId
);
resource_id!(
    /// Fenêtre de maintenance.
    MaintenanceWindowId
);
resource_id!(
    /// Version d'agent publiée (catalogue de l'instance, mécanisme 7).
    AgentReleaseId
);
resource_id!(
    /// Campagne de mise à jour des agents d'une organisation.
    UpdateCampaignId
);
resource_id!(
    /// Lien de téléchargement sans compte de l'APK Android (lot 13), propre à une organisation.
    AgentDownloadLinkId
);
