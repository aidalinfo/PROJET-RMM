//! Déploiement de paquets et correctifs Windows (lot 5, CDC §6.2).

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::encoding::hex_sha256;
use crate::ids::DeploymentId;

/// Fichier que l'agent télécharge depuis le serveur, avec ce qu'il doit vérifier avant usage
/// (CDC §4.3 mécanisme 8 : taille et empreinte épinglées).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artifact {
    /// URL sur l'écouteur agents du serveur.
    pub url: String,
    pub size: u64,
    #[serde(with = "hex_sha256")]
    pub sha256: [u8; 32],
}

/// Ce qu'il faut installer et comment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PackageSource {
    /// Paquet Windows Installer, lancé par `msiexec /i … /qn /norestart`.
    Msi { artifact: Artifact },
    /// Installeur exécutable silencieux, lancé avec `args`.
    Exe { artifact: Artifact },
    /// Paquet du gestionnaire `winget` (identifiant exact, version et source facultatives).
    Winget {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<String>,
        /// Source winget (`--source`), ex. `msstore` pour une application du Microsoft Store.
        /// Absente : l'agent passe `--source winget` (ADR 0005, défaut X1). Ajout compatible : un
        /// agent plus ancien ignore le champ, un serveur plus ancien ne l'émet pas.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<String>,
    },
    /// Paquet Debian (agent Linux).
    Deb { artifact: Artifact },
    /// Paquet RPM (agent Linux).
    Rpm { artifact: Artifact },
    /// Paquet d'installation macOS (`.pkg`), lancé par `installer -pkg … -target /` (agent macOS).
    /// Ajout compatible : une variante de plus, que le serveur n'émet que vers un agent macOS.
    Pkg { artifact: Artifact },
}

/// Ordre d'installation d'un paquet sur une machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageInstall {
    pub deployment_id: DeploymentId,
    pub source: PackageSource,
    /// Arguments supplémentaires de l'installeur.
    #[serde(default)]
    pub args: Vec<String>,
    /// Codes de retour considérés comme un succès. Par défaut 0, et 3010 (succès, redémarrage requis).
    #[serde(default = "default_success_codes")]
    pub success_exit_codes: Vec<i32>,
    pub timeout_secs: u32,
    /// Tentative de cette machine dans le déploiement (1, 2, …). L'agent la recopie telle quelle
    /// dans son résultat : le serveur ignore un résultat tardif d'une tentative déjà close.
    /// Ajout compatible : absente d'un ordre d'un serveur ancien, l'agent n'en renvoie pas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<u32>,
}

fn default_success_codes() -> Vec<i32> {
    vec![0, REBOOT_REQUIRED_EXIT_CODE]
}

/// Code de retour Windows Installer « succès, redémarrage requis ».
pub const REBOOT_REQUIRED_EXIT_CODE: i32 = 3010;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum InstallStatus {
    Succeeded {
        reboot_required: bool,
    },
    Failed {
        reason: String,
    },
    TimedOut,
    /// L'empreinte ou la taille du fichier téléchargé ne correspond pas : rien n'a été exécuté.
    IntegrityError,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageResult {
    pub deployment_id: DeploymentId,
    pub status: InstallStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(with = "time::serde::rfc3339")]
    pub started_at: OffsetDateTime,
    pub duration_ms: u64,
    /// Fin du journal de l'installeur, bornée par l'agent.
    #[serde(default)]
    pub log_tail: String,
    /// Tentative de l'ordre, recopiée par l'agent (absente si l'ordre n'en portait pas).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<u32>,
}

/// Correctif Windows Update disponible ou installé.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowsUpdate {
    /// `UpdateID` de l'agent Windows Update.
    pub update_id: String,
    pub revision: u32,
    pub title: String,
    #[serde(default)]
    pub kb_article_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classification: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    pub is_downloaded: bool,
    pub reboot_required: bool,
}

/// Ordre d'installation de correctifs Windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallUpdates {
    pub deployment_id: DeploymentId,
    pub update_ids: Vec<String>,
    pub timeout_secs: u32,
    /// Tentative de cette machine dans le déploiement (1, 2, …). L'agent la recopie telle quelle
    /// dans son résultat : le serveur ignore un résultat tardif d'une tentative déjà close.
    /// Ajout compatible : absente d'un ordre d'un serveur ancien, l'agent n'en renvoie pas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateInstallResult {
    pub update_id: String,
    pub status: InstallStatus,
    /// `HResult` renvoyé par Windows Update pour ce correctif.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hresult: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallUpdatesResult {
    pub deployment_id: DeploymentId,
    pub results: Vec<UpdateInstallResult>,
    pub reboot_required: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub started_at: OffsetDateTime,
    pub duration_ms: u64,
    /// Tentative de l'ordre, recopiée par l'agent (absente si l'ordre n'en portait pas).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_codes_de_succes_par_defaut_incluent_le_redemarrage_requis() {
        let json = serde_json::json!({
            "deployment_id": DeploymentId::new_random(),
            "source": {"kind": "winget", "id": "7zip.7zip"},
            "timeout_secs": 600
        });
        let order: PackageInstall = serde_json::from_value(json).expect("lecture");
        assert_eq!(order.success_exit_codes, vec![0, 3010]);
        assert!(order.args.is_empty());
        assert_eq!(
            order.source,
            PackageSource::Winget {
                id: "7zip.7zip".into(),
                version: None,
                source: None
            }
        );
    }

    #[test]
    fn la_source_winget_est_facultative_et_omise_quand_absente() {
        let without = PackageSource::Winget {
            id: "7zip.7zip".into(),
            version: None,
            source: None,
        };
        let json = serde_json::to_value(&without).expect("json");
        assert!(json.get("source").is_none(), "pas de champ nul émis");
        let store = PackageSource::Winget {
            id: "9NBLGGH4NNS1".into(),
            version: None,
            source: Some("msstore".into()),
        };
        let json = serde_json::to_value(&store).expect("json");
        assert_eq!(json["source"], "msstore");
        let back: PackageSource = serde_json::from_value(json).expect("lecture");
        assert_eq!(back, store);
    }

    #[test]
    fn la_tentative_est_facultative_et_omise_quand_absente() {
        let id = DeploymentId::new_random();
        // Ordre d'un serveur qui ne connaît pas la tentative : lu sans erreur.
        let json = serde_json::json!({
            "deployment_id": id,
            "update_ids": ["u1"],
            "timeout_secs": 60
        });
        let order: InstallUpdates = serde_json::from_value(json).expect("lecture");
        assert_eq!(order.attempt, None);
        let json = serde_json::to_value(&order).expect("json");
        assert!(json.get("attempt").is_none(), "pas de champ nul émis");

        let result = PackageResult {
            deployment_id: id,
            status: InstallStatus::TimedOut,
            exit_code: None,
            started_at: OffsetDateTime::UNIX_EPOCH,
            duration_ms: 1,
            log_tail: String::new(),
            attempt: Some(2),
        };
        let json = serde_json::to_value(&result).expect("json");
        assert_eq!(json["attempt"], 2);
        assert_eq!(
            serde_json::from_value::<PackageResult>(json).expect("lecture"),
            result
        );
        let json = serde_json::json!({
            "deployment_id": id,
            "results": [],
            "reboot_required": false,
            "started_at": "2026-01-01T00:00:00Z",
            "duration_ms": 3
        });
        let result: InstallUpdatesResult = serde_json::from_value(json).expect("lecture");
        assert_eq!(result.attempt, None);
    }

    #[test]
    fn un_pkg_macos_s_etiquette_pkg() {
        let source = PackageSource::Pkg {
            artifact: Artifact {
                url: "https://agents.example/p/2".into(),
                size: 7,
                sha256: [0x01; 32],
            },
        };
        let json = serde_json::to_value(&source).expect("json");
        assert_eq!(json["kind"], "pkg");
        assert_eq!(json["artifact"]["size"], 7);
        assert_eq!(
            serde_json::from_value::<PackageSource>(json).expect("lecture"),
            source
        );
    }

    #[test]
    fn un_msi_porte_taille_et_empreinte() {
        let source = PackageSource::Msi {
            artifact: Artifact {
                url: "https://agents.example/p/1".into(),
                size: 42,
                sha256: [0xcd; 32],
            },
        };
        let json = serde_json::to_value(&source).expect("json");
        assert_eq!(json["kind"], "msi");
        assert_eq!(json["artifact"]["sha256"], "cd".repeat(32));
        assert_eq!(
            serde_json::from_value::<PackageSource>(json).expect("lecture"),
            source
        );
    }
}
