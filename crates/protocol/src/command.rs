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
        };
        let json = serde_json::to_value(&order).expect("sérialisation");
        assert_eq!(json["context"], "logged_on_user");
        assert_eq!(json["shell"], "powershell");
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
