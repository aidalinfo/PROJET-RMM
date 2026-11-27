//! Démon launchd de l'agent : définition (`/Library/LaunchDaemons/<étiquette>.plist`) et pilotage
//! par `launchctl`.
//!
//! Le démon tourne en root (tout plist de `/Library/LaunchDaemons` sans `UserName`), démarre au
//! chargement et au démarrage du poste (`RunAtLoad`), et launchd le relance s'il s'arrête
//! (`KeepAlive`, au plus une fois toutes les 10 s par défaut). Il écrit son journal dans
//! [`crate::LOG_DIR`] ([`crate::logfile`]) ; `StandardErrorPath` ne reçoit que ce qui précède
//! l'ouverture du journal (erreur de démarrage).
//!
//! Pilotage par les sous-commandes actuelles de `launchctl` (`bootstrap`, `bootout`, `enable`,
//! `print`), pas par `load`/`unload`, dépréciées.

use std::path::Path;
use std::process::{Command, Stdio};

use crate::session::LAUNCHCTL;

/// Fichier de `StandardErrorPath`, dans le répertoire des journaux.
pub const STDERR_FILE: &str = "launchd-stderr.log";
/// Délai laissé à l'agent entre `SIGTERM` et `SIGKILL` à l'arrêt du démon.
const EXIT_TIMEOUT_SECS: i64 = 30;

/// Ce que décrit le plist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonDefinition<'a> {
    pub label: &'a str,
    pub binary: &'a Path,
    pub config: &'a Path,
    pub log_dir: &'a Path,
}

/// Rend le plist XML du démon.
pub fn render_plist(definition: &DaemonDefinition<'_>) -> Result<Vec<u8>, plist::Error> {
    let text = |path: &Path| plist::Value::String(path.to_string_lossy().into_owned());
    let mut environment = plist::Dictionary::new();
    environment.insert(crate::LOG_DIR_ENV.to_owned(), text(definition.log_dir));
    let mut daemon = plist::Dictionary::new();
    daemon.insert("Label".into(), definition.label.into());
    daemon.insert(
        "ProgramArguments".into(),
        plist::Value::Array(vec![
            text(definition.binary),
            "run".into(),
            "--config".into(),
            text(definition.config),
        ]),
    );
    daemon.insert("RunAtLoad".into(), true.into());
    daemon.insert("KeepAlive".into(), true.into());
    daemon.insert("ExitTimeOut".into(), EXIT_TIMEOUT_SECS.into());
    daemon.insert("EnvironmentVariables".into(), environment.into());
    daemon.insert(
        "StandardErrorPath".into(),
        text(&definition.log_dir.join(STDERR_FILE)),
    );
    let mut bytes = Vec::new();
    plist::Value::Dictionary(daemon).to_writer_xml(&mut bytes)?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Gestionnaire de services (launchd ; remplacé dans les tests).
pub trait ServiceManager {
    /// launchd est-il là (`/bin/launchctl` présent) ?
    fn available(&self) -> bool;
    /// Charge et démarre le démon décrit par `plist` (`launchctl enable` puis `bootstrap`).
    fn bootstrap(&self, label: &str, plist: &Path) -> Result<(), String>;
    /// Arrête et décharge le démon s'il est chargé (`launchctl bootout`).
    fn bootout(&self, label: &str) -> Result<(), String>;
}

/// launchd réel, par `launchctl`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Launchd;

impl Launchd {
    fn launchctl(args: &[&str]) -> Result<(), String> {
        let output = Command::new(LAUNCHCTL)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("launchctl impossible : {error}"))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "launchctl {} : {} {}",
                args.join(" "),
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ))
        }
    }

    /// Le démon est-il chargé dans le domaine système ?
    fn loaded(label: &str) -> bool {
        Command::new(LAUNCHCTL)
            .args(["print", &format!("system/{label}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }
}

impl ServiceManager for Launchd {
    fn available(&self) -> bool {
        Path::new(LAUNCHCTL).exists()
    }

    fn bootstrap(&self, label: &str, plist: &Path) -> Result<(), String> {
        // Un `disable` antérieur (administrateur) empêcherait le chargement.
        Self::launchctl(&["enable", &format!("system/{label}")])?;
        Self::launchctl(&["bootstrap", "system", &plist.to_string_lossy()])
    }

    fn bootout(&self, label: &str) -> Result<(), String> {
        if !Self::loaded(label) {
            return Ok(());
        }
        Self::launchctl(&["bootout", &format!("system/{label}")])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_plist_du_demon_est_valide_et_complet() {
        let definition = DaemonDefinition {
            label: crate::LAUNCHD_LABEL,
            binary: Path::new(crate::BINARY_PATH),
            config: Path::new(crate::CONFIG_PATH),
            log_dir: Path::new(crate::LOG_DIR),
        };
        let bytes = render_plist(&definition).expect("plist");
        let text = String::from_utf8(bytes.clone()).expect("UTF-8");
        assert!(text.starts_with("<?xml"), "{text}");
        assert!(text.contains("<!DOCTYPE plist"), "{text}");

        let value = plist::Value::from_reader_xml(bytes.as_slice()).expect("relecture");
        let daemon = value.as_dictionary().expect("dictionnaire");
        let string = |key: &str| daemon.get(key).and_then(plist::Value::as_string);
        assert_eq!(string("Label"), Some("fr.aidalinfo.rmm-agent"));
        assert_eq!(
            daemon.get("RunAtLoad").and_then(plist::Value::as_boolean),
            Some(true)
        );
        assert_eq!(
            daemon.get("KeepAlive").and_then(plist::Value::as_boolean),
            Some(true)
        );
        let arguments: Vec<_> = daemon
            .get("ProgramArguments")
            .and_then(plist::Value::as_array)
            .expect("arguments")
            .iter()
            .filter_map(plist::Value::as_string)
            .collect();
        assert_eq!(
            arguments,
            [
                "/Library/Application Support/rmm-agent/bin/rmm-agent",
                "run",
                "--config",
                "/Library/Application Support/rmm-agent/agent.toml"
            ]
        );
        let environment = daemon
            .get("EnvironmentVariables")
            .and_then(plist::Value::as_dictionary)
            .expect("environnement");
        assert_eq!(
            environment
                .get("RMM_AGENT_LOG_DIR")
                .and_then(plist::Value::as_string),
            Some("/Library/Logs/rmm-agent")
        );
        assert_eq!(
            string("StandardErrorPath"),
            Some("/Library/Logs/rmm-agent/launchd-stderr.log")
        );
        // Pas de compte : le démon tourne en root.
        assert!(daemon.get("UserName").is_none());
    }

    #[test]
    fn les_caracteres_speciaux_sont_echappes() {
        let definition = DaemonDefinition {
            label: "a&b<c>",
            binary: Path::new("/opt/x & y/rmm-agent"),
            config: Path::new("/tmp/a.toml"),
            log_dir: Path::new("/tmp/logs"),
        };
        let bytes = render_plist(&definition).expect("plist");
        let text = String::from_utf8(bytes.clone()).expect("UTF-8");
        assert!(text.contains("a&amp;b&lt;c"), "{text}");
        let value = plist::Value::from_reader_xml(bytes.as_slice()).expect("relecture");
        assert_eq!(
            value
                .as_dictionary()
                .and_then(|daemon| daemon.get("Label"))
                .and_then(plist::Value::as_string),
            Some("a&b<c>")
        );
    }
}
