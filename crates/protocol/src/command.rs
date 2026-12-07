//! Exécution de commandes, mode « tâche ponctuelle » (CDC §4.3 mécanisme 6, lot 2, annexe C.6).
//!
//! Le mode interactif (terminal) passe par le relais : voir [`crate::relay::TerminalParams`].

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::ids::JobId;

/// Contexte d'exécution, **toujours explicite** dans l'ordre (CDC §4.3 mécanisme 6, lot 2 critère 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecContext {
    /// Compte du service de l'agent (`SYSTEM` sous Windows, `root` ailleurs).
    System,
    /// Utilisateur connecté à la session interactive. Échoue si personne n'est connecté.
    LoggedOnUser,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shell {
    #[serde(rename = "powershell")]
    PowerShell,
    Cmd,
    Sh,
    Bash,
}

/// Ordre d'exécution d'un script.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunCommand {
    pub job_id: JobId,
    pub shell: Shell,
    pub context: ExecContext,
    pub script: String,
    /// Au-delà, le processus et ses enfants sont terminés et l'exécution finit en `TimedOut`.
    pub timeout_secs: u32,
    /// Plafond de sortie capturée (stdout + stderr) ; le surplus est jeté et signalé.
    pub max_output_bytes: u64,
    /// Paramètres du script, passés en **variables d'environnement** de l'interpréteur (ADR 0029) :
    /// jamais dans sa ligne de commande, lisible par tous les comptes du poste (S11). Absent d'un
    /// ordre sans paramètre (trame inchangée) ; envoyé seulement à un agent qui annonce
    /// [`crate::handshake::AgentCapability::CommandParameters`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<ScriptParameter>,
}

/// Paramètre d'un script : variable d'environnement `name=value` de l'interpréteur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptParameter {
    pub name: String,
    pub value: ParameterValue,
}

/// Valeur d'un paramètre. Elle peut être secrète (clé Wi-Fi, jeton) : son `Debug` ne l'affiche
/// jamais, pour qu'aucun journal ne la reprenne par mégarde.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ParameterValue(String);

impl ParameterValue {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Valeur en clair, à ne passer qu'à l'interpréteur.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for ParameterValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ParameterValue(***)")
    }
}

/// Nombre maximal de paramètres d'un ordre.
pub const MAX_PARAMETERS: usize = 32;
/// Longueur maximale du nom d'un paramètre.
pub const MAX_PARAMETER_NAME_LEN: usize = 64;
/// Taille maximale de la valeur d'un paramètre, en octets.
pub const MAX_PARAMETER_VALUE_BYTES: usize = 4096;

/// Noms que l'interpréteur ou le système lisent pour eux-mêmes (recherche des programmes, fichiers
/// lus au démarrage du shell, répertoires temporaires…) : un paramètre ne les remplace pas.
/// Comparés sans tenir compte de la casse (Windows ne la distingue pas).
const RESERVED_NAMES: &[&str] = &[
    "PATH",
    "PATHEXT",
    "IFS",
    "ENV",
    "BASH_ENV",
    "BASHOPTS",
    "SHELLOPTS",
    "PS4",
    "CDPATH",
    "GLOBIGNORE",
    "HOME",
    "SHELL",
    "USER",
    "LOGNAME",
    "TMPDIR",
    "TEMP",
    "TMP",
    "PSMODULEPATH",
    "COMSPEC",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
];

/// Préfixes réservés : chargeur dynamique (`LD_PRELOAD`, `DYLD_INSERT_LIBRARIES`) et fonctions
/// exportées de bash.
const RESERVED_PREFIXES: &[&str] = &["LD_", "DYLD_", "BASH_FUNC_"];

/// Paramètre refusé.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParameterError {
    #[error("au plus {MAX_PARAMETERS} paramètres")]
    TooMany,
    #[error(
        "nom de paramètre invalide « {0} » : lettres ASCII, chiffres et `_`, sans chiffre en tête, \
         {MAX_PARAMETER_NAME_LEN} caractères au plus"
    )]
    InvalidName(String),
    #[error("nom de paramètre réservé « {0} » (variable lue par le système ou l'interpréteur)")]
    ReservedName(String),
    #[error("paramètre « {0} » donné deux fois (la casse ne compte pas)")]
    Duplicate(String),
    #[error(
        "valeur du paramètre « {0} » invalide : {MAX_PARAMETER_VALUE_BYTES} octets au plus, \
         sans caractère nul"
    )]
    InvalidValue(String),
}

/// Vérifie le nom d'un paramètre : `[A-Za-z_][A-Za-z0-9_]*`, hors noms et préfixes réservés.
pub fn check_parameter_name(name: &str) -> Result<(), ParameterError> {
    let mut chars = name.chars();
    let valid = name.len() <= MAX_PARAMETER_NAME_LEN
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !valid {
        return Err(ParameterError::InvalidName(name.to_owned()));
    }
    let upper = name.to_ascii_uppercase();
    if RESERVED_NAMES.contains(&upper.as_str())
        || RESERVED_PREFIXES
            .iter()
            .any(|prefix| upper.starts_with(prefix))
    {
        return Err(ParameterError::ReservedName(name.to_owned()));
    }
    Ok(())
}

/// Vérifie la valeur d'un paramètre (une variable d'environnement ne contient pas de caractère nul).
pub fn check_parameter_value(name: &str, value: &str) -> Result<(), ParameterError> {
    if value.len() > MAX_PARAMETER_VALUE_BYTES || value.contains('\0') {
        return Err(ParameterError::InvalidValue(name.to_owned()));
    }
    Ok(())
}

/// Vérifie les paramètres d'un ordre : nombre, noms, valeurs, doublons (sans tenir compte de la
/// casse). Appelée par le serveur avant l'envoi et par l'agent à la réception.
pub fn check_parameters(parameters: &[ScriptParameter]) -> Result<(), ParameterError> {
    if parameters.len() > MAX_PARAMETERS {
        return Err(ParameterError::TooMany);
    }
    let mut seen = std::collections::HashSet::new();
    for parameter in parameters {
        check_parameter_name(&parameter.name)?;
        check_parameter_value(&parameter.name, parameter.value.expose())?;
        if !seen.insert(parameter.name.to_ascii_uppercase()) {
            return Err(ParameterError::Duplicate(parameter.name.clone()));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputStream {
    Stdout,
    Stderr,
}

/// Morceau de sortie, envoyé au fil de l'eau. `seq` croît de 0 sans trou pour un `job_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandOutput {
    pub job_id: JobId,
    pub seq: u64,
    pub stream: OutputStream,
    /// Texte décodé en UTF-8 avec remplacement des séquences invalides.
    pub data: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CommandStatus {
    /// Le processus s'est terminé seul (quel que soit son code de retour).
    Completed { exit_code: i32 },
    /// Délai dépassé : processus et enfants terminés.
    TimedOut,
    /// Interrompu à la demande de la console : processus et enfants terminés.
    Cancelled,
    /// L'exécution n'a pas pu démarrer (interpréteur absent, aucun utilisateur connecté…).
    Failed { reason: String },
}

/// Fin d'une exécution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandFinished {
    pub job_id: JobId,
    pub status: CommandStatus,
    pub context: ExecContext,
    #[serde(with = "time::serde::rfc3339")]
    pub started_at: OffsetDateTime,
    pub duration_ms: u64,
    pub output_truncated: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_ordre_porte_son_contexte_en_clair() {
        let order = RunCommand {
            job_id: JobId::new_random(),
            shell: Shell::PowerShell,
            context: ExecContext::LoggedOnUser,
            script: "Get-Process | Select-Object -First 5".into(),
            timeout_secs: 60,
            max_output_bytes: 1 << 20,
            parameters: Vec::new(),
        };
        let json = serde_json::to_value(&order).expect("sérialisation");
        assert_eq!(json["context"], "logged_on_user");
        assert_eq!(json["shell"], "powershell");
        // Sans paramètre, la trame est celle des agents antérieurs.
        assert!(json.get("parameters").is_none());
        assert_eq!(
            serde_json::from_value::<RunCommand>(json).expect("lecture"),
            order
        );
    }

    #[test]
    fn un_ordre_sans_contexte_est_refuse() {
        let json = serde_json::json!({
            "job_id": JobId::new_random(),
            "shell": "powershell",
            "script": "whoami",
            "timeout_secs": 10,
            "max_output_bytes": 1024,
        });
        assert!(serde_json::from_value::<RunCommand>(json).is_err());
    }

    fn parameter(name: &str, value: &str) -> ScriptParameter {
        ScriptParameter {
            name: name.into(),
            value: ParameterValue::new(value),
        }
    }

    #[test]
    fn les_parametres_circulent_et_un_ordre_ancien_se_lit_sans() {
        let order = RunCommand {
            job_id: JobId::new_random(),
            shell: Shell::Bash,
            context: ExecContext::System,
            script: "echo \"$DRY_RUN\"".into(),
            timeout_secs: 60,
            max_output_bytes: 1024,
            parameters: vec![parameter("DRY_RUN", "1"), parameter("WIFI_KEY", "s3cr3t")],
        };
        let json = serde_json::to_value(&order).expect("sérialisation");
        assert_eq!(
            json["parameters"],
            serde_json::json!([
                {"name": "DRY_RUN", "value": "1"},
                {"name": "WIFI_KEY", "value": "s3cr3t"}
            ])
        );
        assert_eq!(
            serde_json::from_value::<RunCommand>(json).expect("lecture"),
            order
        );
        let ancien = serde_json::json!({
            "job_id": JobId::new_random(),
            "shell": "sh",
            "context": "system",
            "script": "id",
            "timeout_secs": 10,
            "max_output_bytes": 1024,
        });
        let lu = serde_json::from_value::<RunCommand>(ancien).expect("lecture");
        assert!(lu.parameters.is_empty());
    }

    #[test]
    fn la_valeur_d_un_parametre_n_apparait_pas_dans_le_debug() {
        let order = RunCommand {
            job_id: JobId::new_random(),
            shell: Shell::Sh,
            context: ExecContext::System,
            script: "true".into(),
            timeout_secs: 1,
            max_output_bytes: 1,
            parameters: vec![parameter("TOKEN", "jeton-tres-secret")],
        };
        let debug = format!("{order:?}");
        assert!(debug.contains("TOKEN"));
        assert!(!debug.contains("jeton-tres-secret"), "{debug}");
    }

    #[test]
    fn les_noms_de_parametres_sont_verifies() {
        for good in [
            "DRY_RUN",
            "DryRun",
            "_x",
            "a1",
            &"A".repeat(MAX_PARAMETER_NAME_LEN),
        ] {
            assert_eq!(check_parameter_name(good), Ok(()), "{good}");
        }
        for bad in [
            "",
            "1A",
            "A-B",
            "A B",
            "A=B",
            "é",
            &"A".repeat(MAX_PARAMETER_NAME_LEN + 1),
        ] {
            assert_eq!(
                check_parameter_name(bad),
                Err(ParameterError::InvalidName(bad.to_owned())),
                "{bad}"
            );
        }
        for reserved in [
            "PATH",
            "Path",
            "ld_preload",
            "DYLD_INSERT_LIBRARIES",
            "ComSpec",
            "IFS",
        ] {
            assert_eq!(
                check_parameter_name(reserved),
                Err(ParameterError::ReservedName(reserved.to_owned())),
                "{reserved}"
            );
        }
    }

    #[test]
    fn les_parametres_d_un_ordre_sont_verifies_ensemble() {
        assert_eq!(check_parameters(&[]), Ok(()));
        assert_eq!(
            check_parameters(&[parameter("A", "1"), parameter("B", "")]),
            Ok(())
        );
        assert_eq!(
            check_parameters(&[parameter("Name", "1"), parameter("NAME", "2")]),
            Err(ParameterError::Duplicate("NAME".into()))
        );
        assert_eq!(
            check_parameters(&[parameter("A", "x\0y")]),
            Err(ParameterError::InvalidValue("A".into()))
        );
        assert_eq!(
            check_parameters(&[parameter("A", &"x".repeat(MAX_PARAMETER_VALUE_BYTES + 1))]),
            Err(ParameterError::InvalidValue("A".into()))
        );
        let many: Vec<ScriptParameter> = (0..=MAX_PARAMETERS)
            .map(|i| parameter(&format!("P{i}"), "v"))
            .collect();
        assert_eq!(check_parameters(&many), Err(ParameterError::TooMany));
    }

    #[test]
    fn les_statuts_de_fin_sont_etiquetes() {
        let json = serde_json::to_value(CommandStatus::Completed { exit_code: 3 }).expect("json");
        assert_eq!(
            json,
            serde_json::json!({"status": "completed", "exit_code": 3})
        );
        let json = serde_json::to_value(CommandStatus::TimedOut).expect("json");
        assert_eq!(json, serde_json::json!({"status": "timed_out"}));
    }
}
