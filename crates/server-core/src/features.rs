//! Fonctionnalités activables par organisation (ADR 0026).
//!
//! Un interrupteur coupé retire les capacités de sa fonctionnalité à **tous** les rôles de
//! l'organisation, owner compris : [`crate::OrgScope::can`] exige à la fois le rôle ([`decide`]) et
//! l'interrupteur ([`OrgFeatures::allows`]). Le point de décision reste unique ; [`decide`] reste
//! une table pure des rôles.
//!
//! Toutes les fonctionnalités sont **activées par défaut** : une organisation sans réglage n'a rien
//! perdu. Les capacités de gestion (membres, enrôlement, réglages…) ne dépendent d'aucun
//! interrupteur : l'owner peut toujours rallumer ce qu'il a coupé.
//!
//! [`decide`]: crate::authz::decide

use crate::authz::Capability;

/// Fonctionnalité qu'une organisation peut couper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrgFeature {
    /// Prise en main du bureau (lot 4), dépannage visuel des agents IA compris.
    RemoteControl,
    /// Terminal interactif (lot 2).
    Terminal,
    /// Commandes ponctuelles et bibliothèque de scripts (lot 2).
    Scripts,
    /// Transfert de fichiers (lot 6).
    Files,
    /// Paquets et correctifs (lot 5).
    Packages,
    /// Journaux d'événements, *Security* compris (lot 3).
    EventLogs,
}

impl OrgFeature {
    pub const ALL: [OrgFeature; 6] = [
        Self::RemoteControl,
        Self::Terminal,
        Self::Scripts,
        Self::Files,
        Self::Packages,
        Self::EventLogs,
    ];

    /// Fonctionnalité dont dépend la capacité, s'il y en a une. `match` exhaustif sans joker :
    /// ajouter une capacité oblige à dire si un interrupteur la coupe.
    pub fn of(capability: Capability) -> Option<OrgFeature> {
        use Capability::*;
        match capability {
            RemoteControl => Some(Self::RemoteControl),
            OpenTerminal => Some(Self::Terminal),
            RunCommands | ManageScripts => Some(Self::Scripts),
            TransferFiles => Some(Self::Files),
            ManagePackages | InstallPatches => Some(Self::Packages),
            ReadEventLogs | ReadSecurityLog => Some(Self::EventLogs),
            ViewMachines
            | ManageMachines
            | ManageEnrollment
            | ManageIpAllowlist
            | ViewAudit
            | ManageMembers
            | ManageBilling
            | ManageAiAccess
            | ManageTerminalRecording
            | ManageDownloadPage
            | ManageFeatures => None,
        }
    }

    /// Nom stable, écrit dans le journal d'audit et dans les erreurs de l'API.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RemoteControl => "remote_control",
            Self::Terminal => "terminal",
            Self::Scripts => "scripts",
            Self::Files => "files",
            Self::Packages => "packages",
            Self::EventLogs => "event_logs",
        }
    }
}

/// Interrupteurs d'une organisation. [`Default`] : tout activé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrgFeatures {
    pub remote_control: bool,
    pub terminal: bool,
    pub scripts: bool,
    pub files: bool,
    pub packages: bool,
    pub event_logs: bool,
}

impl Default for OrgFeatures {
    fn default() -> Self {
        Self {
            remote_control: true,
            terminal: true,
            scripts: true,
            files: true,
            packages: true,
            event_logs: true,
        }
    }
}

impl OrgFeatures {
    pub fn enabled(&self, feature: OrgFeature) -> bool {
        match feature {
            OrgFeature::RemoteControl => self.remote_control,
            OrgFeature::Terminal => self.terminal,
            OrgFeature::Scripts => self.scripts,
            OrgFeature::Files => self.files,
            OrgFeature::Packages => self.packages,
            OrgFeature::EventLogs => self.event_logs,
        }
    }

    /// Fonctionnalité coupée dont dépend la capacité, s'il y en a une.
    pub fn blocking(&self, capability: Capability) -> Option<OrgFeature> {
        OrgFeature::of(capability).filter(|feature| !self.enabled(*feature))
    }

    /// L'organisation laisse-t-elle passer cette capacité ?
    pub fn allows(&self, capability: Capability) -> bool {
        self.blocking(capability).is_none()
    }

    /// Fonctionnalités activées ici et coupées dans `next` : celles dont il faut fermer les
    /// sessions ouvertes.
    pub fn switched_off(&self, next: &OrgFeatures) -> Vec<OrgFeature> {
        OrgFeature::ALL
            .into_iter()
            .filter(|feature| self.enabled(*feature) && !next.enabled(*feature))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn par_defaut_toutes_les_capacites_passent() {
        let features = OrgFeatures::default();
        for capability in Capability::ALL {
            assert!(features.allows(capability), "{capability:?}");
        }
    }

    #[test]
    fn chaque_interrupteur_coupe_ses_capacites_et_elles_seules() {
        for feature in OrgFeature::ALL {
            let mut features = OrgFeatures::default();
            match feature {
                OrgFeature::RemoteControl => features.remote_control = false,
                OrgFeature::Terminal => features.terminal = false,
                OrgFeature::Scripts => features.scripts = false,
                OrgFeature::Files => features.files = false,
                OrgFeature::Packages => features.packages = false,
                OrgFeature::EventLogs => features.event_logs = false,
            }
            assert!(!features.enabled(feature));
            for capability in Capability::ALL {
                let expected = OrgFeature::of(capability) != Some(feature);
                assert_eq!(
                    features.allows(capability),
                    expected,
                    "{feature:?} × {capability:?}"
                );
            }
        }
    }

    #[test]
    fn la_gestion_ne_depend_d_aucun_interrupteur() {
        // Sinon un owner pourrait se retirer le droit de rallumer.
        for capability in [
            Capability::ViewMachines,
            Capability::ManageMembers,
            Capability::ManageFeatures,
        ] {
            assert_eq!(OrgFeature::of(capability), None, "{capability:?}");
        }
    }

    #[test]
    fn chaque_fonctionnalite_coupe_au_moins_une_capacite() {
        for feature in OrgFeature::ALL {
            assert!(
                Capability::ALL
                    .into_iter()
                    .any(|capability| OrgFeature::of(capability) == Some(feature)),
                "{feature:?}"
            );
        }
    }

    #[test]
    fn seules_les_fonctionnalites_qui_s_eteignent_sont_rendues() {
        let before = OrgFeatures {
            terminal: false,
            ..OrgFeatures::default()
        };
        let after = OrgFeatures {
            remote_control: false,
            files: false,
            ..OrgFeatures::default()
        };
        assert_eq!(
            before.switched_off(&after),
            vec![OrgFeature::RemoteControl, OrgFeature::Files]
        );
        assert_eq!(after.switched_off(&before), vec![OrgFeature::Terminal]);
    }
}
