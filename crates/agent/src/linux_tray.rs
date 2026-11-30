//! Icône des sessions de l'agent Linux, côté service (décisions :
//! `docs/adr/0023-icone-des-sessions-linux.md`) : ce que Linux fournit à la supervision commune
//! ([`crate::tray`]).
//!
//! - utilisateur de la console : session active de `seat0` selon logind, **graphique** seulement
//!   (X11 ou Wayland : une console texte n'a pas de zone de notification) ;
//! - assistant `rmm-agent tray-helper` lancé sous le compte de l'utilisateur, avec l'environnement
//!   de sa session (bus de session, langue), comme l'assistant de bureau ;
//! - poste : nom, première adresse IPv4 utile, version de l'agent.

use std::path::PathBuf;
use std::process::Stdio;

use rmm_agent_linux::session::{self, SessionPaths, SessionType};
use rmm_agent_linux::tray::HELPER_COMMAND;
use rmm_desktop::tray::{Device, primary_address};
use tokio::process::Command;

use crate::linux::run_as;
use crate::tray::{ConsoleSession, Launched, TrayPlatform};

/// Plateforme de l'icône sous Linux.
#[derive(Debug)]
pub struct LinuxTray {
    paths: SessionPaths,
    binary: PathBuf,
}

impl LinuxTray {
    /// Sessions du système, binaire en cours.
    pub fn new() -> Self {
        Self {
            paths: SessionPaths::system(),
            binary: crate::linux_desktop::current_binary(),
        }
    }
}

impl Default for LinuxTray {
    fn default() -> Self {
        Self::new()
    }
}

/// Une session qui peut afficher une icône.
fn graphical(kind: &SessionType) -> bool {
    matches!(kind, SessionType::X11 | SessionType::Wayland)
}

impl TrayPlatform for LinuxTray {
    fn console_session(&self) -> Option<ConsoleSession> {
        let session = session::console_session(&self.paths).ok().flatten()?;
        graphical(&session.kind).then(|| ConsoleSession {
            key: format!("{}:{}", session.uid, session.id),
            name: session.user,
        })
    }

    fn launch(&self, console: &ConsoleSession) -> Result<Launched, String> {
        let user = session::logged_on_user(&self.paths)
            .map_err(|error| error.to_string())?
            .filter(|user| format!("{}:{}", user.session.uid, user.session.id) == console.key)
            .ok_or("la session de la console a changé")?;
        let mut command = Command::new(&self.binary);
        command
            .arg(HELPER_COMMAND)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        run_as(&user)
            .apply(&mut command)
            .map_err(|error| format!("identité de l'utilisateur : {error}"))?;
        let child = command
            .spawn()
            .map_err(|error| format!("lancement de {} : {error}", self.binary.display()))?;
        Launched::from_child(child)
    }

    fn device(&self) -> Device {
        let address = rmm_agent_linux::inventory::network::interfaces()
            .ok()
            .and_then(|interfaces| primary_address(&interfaces, None))
            .map(|address| address.to_string());
        Device {
            name: rmm_agent_linux::inventory::hostname(),
            address,
            agent_version: crate::AGENT_VERSION.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seule_une_session_graphique_a_une_icone() {
        assert!(graphical(&SessionType::X11));
        assert!(graphical(&SessionType::Wayland));
        assert!(!graphical(&SessionType::Tty));
        assert!(!graphical(&SessionType::Other("mir".into())));
    }

    #[test]
    fn sans_logind_personne_n_a_d_icone() {
        let dir = tempfile::tempdir().expect("répertoire");
        let tray = LinuxTray {
            paths: SessionPaths {
                logind: dir.path().join("absent"),
                proc: dir.path().join("proc"),
                runtime: dir.path().join("user"),
            },
            binary: PathBuf::from("/bin/false"),
        };
        assert_eq!(tray.console_session(), None);
        let device = tray.device();
        assert!(!device.name.is_empty());
        assert_eq!(device.agent_version, crate::AGENT_VERSION);
    }
}
