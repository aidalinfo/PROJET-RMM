//! Modèle d'autorisation (CDC §4.3 mécanisme 4, S10, lot 1 critère 2).
//!
//! Le principe repris de la référence, pas ses valeurs : un type énuméré de capacités et **un point
//! de décision unique**, [`decide`]. Aucune autre fonction du produit ne décide d'un droit.

use crate::scope::OrgRole;

/// Ce qu'un membre peut faire dans une organisation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capability {
    /// Voir les machines, leur inventaire, les groupes, les exécutions passées.
    ViewMachines,
    /// Créer, renommer, déplacer, désactiver, supprimer machines et groupes.
    ManageMachines,
    /// Lancer une commande ponctuelle (lot 2).
    RunCommands,
    /// Ouvrir un terminal interactif (lot 2).
    OpenTerminal,
    /// Lire les journaux d'événements, sauf *Security* (lot 3).
    ReadEventLogs,
    /// Lire le journal *Security* : droit distinct (lot 3 critère 5).
    ReadSecurityLog,
    /// Prendre la main sur le bureau (lot 4).
    RemoteControl,
    /// Gérer et déployer les paquets (lot 5).
    ManagePackages,
    /// Installer les correctifs (lot 5).
    InstallPatches,
    /// Transférer des fichiers (lot 6).
    TransferFiles,
    /// Gérer la bibliothèque de scripts (lot 2).
    ManageScripts,
    /// Créer et révoquer les jetons d'enrôlement (S5).
    ManageEnrollment,
    /// Gérer la liste d'IP du plan opérateur (S14).
    ManageIpAllowlist,
    /// Lire le journal d'audit (S8).
    ViewAudit,
    /// Gérer les membres et leurs droits (S10).
    ManageMembers,
    /// Gérer l'abonnement (lot 12).
    ManageBilling,
    /// Ouvrir ou fermer l'organisation aux agents IA (serveur MCP, ADR 0018).
    ManageAiAccess,
    /// Activer ou couper l'enregistrement du contenu des sessions terminal (ADR 0024).
    ManageTerminalRecording,
    /// Régler la page publique de téléchargement de l'agent Android (ADR 0027).
    ManageDownloadPage,
    /// Activer ou couper les fonctionnalités de l'organisation (ADR 0026).
    ManageFeatures,
}

impl Capability {
    pub const ALL: [Capability; 20] = [
        Self::ViewMachines,
        Self::ManageMachines,
        Self::RunCommands,
        Self::OpenTerminal,
        Self::ReadEventLogs,
        Self::ReadSecurityLog,
        Self::RemoteControl,
        Self::ManagePackages,
        Self::InstallPatches,
        Self::TransferFiles,
        Self::ManageScripts,
        Self::ManageEnrollment,
        Self::ManageIpAllowlist,
        Self::ViewAudit,
        Self::ManageMembers,
        Self::ManageBilling,
        Self::ManageAiAccess,
        Self::ManageTerminalRecording,
        Self::ManageDownloadPage,
        Self::ManageFeatures,
    ];
}

/// Résultat de [`decide`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny,
}

/// Point de décision unique : le rôle `role` donne-t-il la capacité `capability` ?
///
/// Les `match` sont exhaustifs, sans joker : ajouter une capacité ou un rôle oblige à trancher ici,
/// et le test exhaustif (table écrite en clair) oblige à le dire une seconde fois. D'où l'exception
/// au lint `match_like_matches_macro` : `matches!` accepterait un joker implicite.
#[allow(clippy::match_like_matches_macro)]
pub fn decide(role: OrgRole, capability: Capability) -> Decision {
    use Capability::*;
    let allowed = match role {
        OrgRole::Owner => true,
        OrgRole::Admin => match capability {
            ManageBilling => false,
            ViewMachines
            | ManageMachines
            | RunCommands
            | OpenTerminal
            | ReadEventLogs
            | ReadSecurityLog
            | RemoteControl
            | ManagePackages
            | InstallPatches
            | TransferFiles
            | ManageScripts
            | ManageEnrollment
            | ManageIpAllowlist
            | ViewAudit
            | ManageMembers
            | ManageAiAccess
            | ManageTerminalRecording
            | ManageDownloadPage
            | ManageFeatures => true,
        },
        // Moindre privilège (S10) : ni les droits, ni la liste d'IP, ni l'audit, ni le journal
        // Security, ni la structure du parc.
        OrgRole::Technician => match capability {
            ViewMachines | RunCommands | OpenTerminal | ReadEventLogs | RemoteControl
            | ManagePackages | InstallPatches | TransferFiles | ManageScripts
            | ManageEnrollment => true,
            ManageMachines
            | ReadSecurityLog
            | ManageIpAllowlist
            | ViewAudit
            | ManageMembers
            | ManageBilling
            | ManageAiAccess
            | ManageTerminalRecording
            | ManageDownloadPage
            | ManageFeatures => false,
        },
        OrgRole::Viewer => match capability {
            ViewMachines | ReadEventLogs => true,
            ManageMachines
            | RunCommands
            | OpenTerminal
            | ReadSecurityLog
            | RemoteControl
            | ManagePackages
            | InstallPatches
            | TransferFiles
            | ManageScripts
            | ManageEnrollment
            | ManageIpAllowlist
            | ViewAudit
            | ManageMembers
            | ManageBilling
            | ManageAiAccess
            | ManageTerminalRecording
            | ManageDownloadPage
            | ManageFeatures => false,
        },
    };
    if allowed {
        Decision::Allow
    } else {
        Decision::Deny
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const O: bool = true;
    const N: bool = false;

    /// Table attendue, écrite en clair. Colonnes : owner, admin, technician, viewer.
    const EXPECTED: [(Capability, [bool; 4]); 20] = [
        (Capability::ViewMachines, [O, O, O, O]),
        (Capability::ManageMachines, [O, O, N, N]),
        (Capability::RunCommands, [O, O, O, N]),
        (Capability::OpenTerminal, [O, O, O, N]),
        (Capability::ReadEventLogs, [O, O, O, O]),
        (Capability::ReadSecurityLog, [O, O, N, N]),
        (Capability::RemoteControl, [O, O, O, N]),
        (Capability::ManagePackages, [O, O, O, N]),
        (Capability::InstallPatches, [O, O, O, N]),
        (Capability::TransferFiles, [O, O, O, N]),
        (Capability::ManageScripts, [O, O, O, N]),
        (Capability::ManageEnrollment, [O, O, O, N]),
        (Capability::ManageIpAllowlist, [O, O, N, N]),
        (Capability::ViewAudit, [O, O, N, N]),
        (Capability::ManageMembers, [O, O, N, N]),
        (Capability::ManageBilling, [O, N, N, N]),
        (Capability::ManageAiAccess, [O, O, N, N]),
        (Capability::ManageTerminalRecording, [O, O, N, N]),
        (Capability::ManageDownloadPage, [O, O, N, N]),
        (Capability::ManageFeatures, [O, O, N, N]),
    ];

    const ROLES: [OrgRole; 4] = [
        OrgRole::Owner,
        OrgRole::Admin,
        OrgRole::Technician,
        OrgRole::Viewer,
    ];

    #[test]
    fn chaque_couple_role_capacite_est_conforme_a_la_table() {
        let mut checked = 0;
        for (capability, row) in EXPECTED {
            for (role, expected) in ROLES.into_iter().zip(row) {
                let want = if expected {
                    Decision::Allow
                } else {
                    Decision::Deny
                };
                assert_eq!(decide(role, capability), want, "{role:?} × {capability:?}");
                checked += 1;
            }
        }
        assert_eq!(checked, Capability::ALL.len() * OrgRole::ALL.len());
    }

    #[test]
    fn la_table_couvre_chaque_capacite_une_fois() {
        assert_eq!(EXPECTED.len(), Capability::ALL.len());
        for capability in Capability::ALL {
            let n = EXPECTED.iter().filter(|(c, _)| *c == capability).count();
            assert_eq!(n, 1, "{capability:?} doit figurer une fois dans la table");
        }
        for role in OrgRole::ALL {
            assert!(ROLES.contains(&role));
        }
    }

    #[test]
    fn un_technicien_ne_peut_pas_modifier_les_droits() {
        assert_eq!(
            decide(OrgRole::Technician, Capability::ManageMembers),
            Decision::Deny
        );
    }

    #[test]
    fn les_roles_sont_emboites() {
        for capability in Capability::ALL {
            for pair in [
                (OrgRole::Owner, OrgRole::Admin),
                (OrgRole::Admin, OrgRole::Technician),
                (OrgRole::Technician, OrgRole::Viewer),
            ] {
                if decide(pair.1, capability) == Decision::Allow {
                    assert_eq!(
                        decide(pair.0, capability),
                        Decision::Allow,
                        "{pair:?} {capability:?}"
                    );
                }
            }
        }
    }
}
