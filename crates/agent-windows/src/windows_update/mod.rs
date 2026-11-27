//! Correctifs Windows : liste des correctifs en attente et **déclenchement de leur installation**
//! (lot 5, critère 4 ; CDC §4.3 mécanisme 10 : l'installation est absente de la référence, elle
//! est conçue ici).
//!
//! Mécanisme : l'API COM de l'agent Windows Update (WUA, `wuapi.dll`), appelée directement par le
//! service — aucun script, aucun module PowerShell (S2) :
//! 1. `IUpdateSession` (identifiant client [`CLIENT_APPLICATION_ID`]) ;
//! 2. `IUpdateSearcher::Search("IsInstalled=0 and IsHidden=0")` : correctifs applicables non
//!    installés et non masqués, sur la source configurée du poste (Windows Update ou WSUS) ;
//! 3. installation : les correctifs demandés sont recherchés à nouveau (un identifiant absent de la
//!    recherche est rendu en échec « introuvable »), leurs **CLUF acceptés** (`IUpdate::AcceptEula`,
//!    voir ci-dessous), téléchargés (`IUpdateDownloader`) s'ils ne le sont pas déjà, puis installés
//!    (`IUpdateInstaller`, mode silencieux forcé par `IUpdateInstaller2::ForceQuiet`) ;
//! 4. résultat par correctif (`IUpdateInstallationResult` : code de résultat, `HResult`,
//!    redémarrage requis) et redémarrage requis global. **L'agent ne redémarre jamais le poste.**
//!
//! **Acceptation des CLUF.** Certains correctifs (pilotes, Service Packs, outils) portent un contrat
//! de licence qui doit être accepté avant installation ; en `SYSTEM`, personne ne peut le faire de
//! façon interactive. L'agent l'accepte donc lui-même, au nom de l'organisation qui a déclenché
//! l'installation depuis la console : déclencher l'installation d'un correctif vaut acceptation de
//! son contrat. Chaque acceptation est journalisée (identifiant et titre du correctif).
//!
//! **Délai.** `Download` et `Install` de WUA sont synchrones et ne s'interrompent pas : au-delà du
//! délai de l'ordre, l'agent rend `TimedOut` pour chaque correctif demandé, mais le service Windows
//! Update poursuit l'opération en cours (voir `agent-windows-host`).
//!
//! Ce module décrit ce qui se calcule sans le système (interprétation des codes, rapprochement des
//! identifiants) ; `native` (Windows seulement) appelle WUA.

#[cfg(windows)]
mod native;

use std::collections::HashSet;

use rmm_protocol::package::{InstallStatus, UpdateInstallResult};

#[cfg(windows)]
pub use native::{install, list};

/// Critère de recherche des correctifs en attente.
pub const SEARCH_CRITERIA: &str = "IsInstalled=0 and IsHidden=0";
/// Identifiant client déclaré à Windows Update (visible dans ses journaux).
pub const CLIENT_APPLICATION_ID: &str = "rmm-agent";
/// Type de catégorie qui porte la classification (« Mises à jour de sécurité »…).
pub const CLASSIFICATION_CATEGORY_TYPE: &str = "UpdateClassification";

/// `OperationResultCode` de WUA.
pub mod result_code {
    pub const NOT_STARTED: i32 = 0;
    pub const IN_PROGRESS: i32 = 1;
    pub const SUCCEEDED: i32 = 2;
    pub const SUCCEEDED_WITH_ERRORS: i32 = 3;
    pub const FAILED: i32 = 4;
    pub const ABORTED: i32 = 5;
}

/// Résultat d'une installation de correctifs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallOutcome {
    /// Un résultat par identifiant demandé, dans l'ordre de la demande (doublons retirés).
    pub results: Vec<UpdateInstallResult>,
    pub reboot_required: bool,
}

/// Vrai si un `OperationResultCode` est un succès (complet ou partiel).
pub fn is_success(code: i32) -> bool {
    matches!(
        code,
        result_code::SUCCEEDED | result_code::SUCCEEDED_WITH_ERRORS
    )
}

/// Statut d'un correctif d'après son code de résultat et son `HResult`.
pub fn update_status(code: i32, hresult: i32, reboot_required: bool) -> InstallStatus {
    if is_success(code) {
        return InstallStatus::Succeeded { reboot_required };
    }
    let what = match code {
        result_code::NOT_STARTED => "installation non commencée",
        result_code::IN_PROGRESS => "installation inachevée",
        result_code::ABORTED => "installation interrompue",
        _ => "installation en échec",
    };
    InstallStatus::Failed {
        reason: format!("{what} ({})", hresult_text(hresult)),
    }
}

/// `HResult` en hexadécimal (`0x80240022`), forme sous laquelle Microsoft documente les codes WUA.
pub fn hresult_text(hresult: i32) -> String {
    format!("{:#010X}", u32::from_ne_bytes(hresult.to_ne_bytes()))
}

/// Taille d'un `DECIMAL` COM (`MaxDownloadSize`) en octets, si c'est un entier positif représentable.
pub fn decimal_to_u64(hi32: u32, lo64: u64, scale: u8, sign: u8) -> Option<u64> {
    (hi32 == 0 && scale == 0 && sign == 0).then_some(lo64)
}

/// Identifiants demandés, sans doublon ni vide, dans l'ordre de la demande.
pub fn requested_ids(ids: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    ids.iter()
        .map(|id| id.trim())
        .filter(|id| !id.is_empty())
        .filter(|id| seen.insert(id.to_ascii_lowercase()))
        .map(str::to_owned)
        .collect()
}

/// Vrai si deux `UpdateID` (GUID) désignent le même correctif.
pub fn same_id(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Résultat d'un identifiant demandé qui n'est pas parmi les correctifs en attente.
pub fn not_found(update_id: &str) -> UpdateInstallResult {
    UpdateInstallResult {
        update_id: update_id.to_owned(),
        status: InstallStatus::Failed {
            reason: "correctif introuvable parmi les correctifs en attente (déjà installé, \
                     masqué ou inconnu de ce poste)"
                .into(),
        },
        hresult: None,
    }
}

/// Résultats d'une installation dont le délai est dépassé.
pub fn timed_out(ids: &[String]) -> Vec<UpdateInstallResult> {
    requested_ids(ids)
        .into_iter()
        .map(|update_id| UpdateInstallResult {
            update_id,
            status: InstallStatus::TimedOut,
            hresult: None,
        })
        .collect()
}

/// Résultat d'échec d'un correctif, avec le `HResult` de l'opération.
pub fn failed(
    update_id: &str,
    reason: impl Into<String>,
    hresult: Option<i32>,
) -> UpdateInstallResult {
    UpdateInstallResult {
        update_id: update_id.to_owned(),
        status: InstallStatus::Failed {
            reason: reason.into(),
        },
        hresult,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_codes_de_resultat_donnent_le_statut_du_correctif() {
        assert_eq!(
            update_status(result_code::SUCCEEDED, 0, true),
            InstallStatus::Succeeded {
                reboot_required: true
            }
        );
        assert_eq!(
            update_status(result_code::SUCCEEDED_WITH_ERRORS, 0, false),
            InstallStatus::Succeeded {
                reboot_required: false
            }
        );
        // WU_E_INSTALL_NOT_ALLOWED
        let failed = update_status(result_code::FAILED, 0x8024_002F_u32 as i32, false);
        assert_eq!(
            failed,
            InstallStatus::Failed {
                reason: "installation en échec (0x8024002F)".into()
            }
        );
        assert!(matches!(
            update_status(result_code::ABORTED, 0, false),
            InstallStatus::Failed { reason } if reason.starts_with("installation interrompue")
        ));
        assert!(!is_success(result_code::IN_PROGRESS));
        assert!(!is_success(result_code::NOT_STARTED));
    }

    #[test]
    fn une_taille_decimale_n_est_retenue_que_si_entiere_et_positive() {
        assert_eq!(decimal_to_u64(0, 1_234_567, 0, 0), Some(1_234_567));
        assert_eq!(decimal_to_u64(1, 5, 0, 0), None);
        assert_eq!(decimal_to_u64(0, 5, 2, 0), None);
        assert_eq!(decimal_to_u64(0, 5, 0, 0x80), None);
    }

    #[test]
    fn les_identifiants_demandes_sont_dedoublonnes_dans_l_ordre() {
        let ids = vec![
            "B0F6C5A1-0000-0000-0000-000000000001".to_owned(),
            " ".to_owned(),
            "a3c2e1d0-0000-0000-0000-000000000002".to_owned(),
            "b0f6c5a1-0000-0000-0000-000000000001".to_owned(),
        ];
        assert_eq!(
            requested_ids(&ids),
            vec![
                "B0F6C5A1-0000-0000-0000-000000000001".to_owned(),
                "a3c2e1d0-0000-0000-0000-000000000002".to_owned(),
            ]
        );
        assert!(same_id(
            "b0f6c5a1-0000-0000-0000-000000000001",
            "B0F6C5A1-0000-0000-0000-000000000001"
        ));
        let late = timed_out(&ids);
        assert_eq!(late.len(), 2);
        assert!(late.iter().all(|r| r.status == InstallStatus::TimedOut));
        let missing = not_found("x");
        assert!(matches!(missing.status, InstallStatus::Failed { .. }));
        assert_eq!(missing.hresult, None);
    }
}
