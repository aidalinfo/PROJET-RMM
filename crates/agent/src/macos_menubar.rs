//! Icône de la barre des menus macOS, côté démon (décisions :
//! `docs/adr/0021-icone-barre-des-menus-macos.md`) : ce que macOS fournit à la supervision commune
//! ([`crate::tray`]).
//!
//! - utilisateur de la console : [`session::console_user`] (fenêtre de connexion : personne) ;
//! - assistant `rmm-agent menubar-helper`, lancé comme l'assistant de bureau (`launchctl asuser
//!   <uid> sudo -n -H -u <nom>`), après vérification que le compte peut exécuter le binaire ;
//! - poste : nom, adresse IPv4 de `en0` d'abord, version de l'agent.
//!
//! Ce module ne compile que pour macOS (analysé par clippy dans `build/agent-macos/`) ; la
//! supervision et le contenu affiché sont testés sous Linux.

use std::process::Stdio;

use rmm_agent_macos::menubar::{Device, HELPER_COMMAND, primary_address};
use rmm_agent_macos::session::{self, ConsoleUser, UserLaunch};
use tokio::process::Command;

use crate::macos_desktop::current_binary;
use crate::tray::{ConsoleSession, Launched, TrayPlatform};

/// Plateforme de l'icône sous macOS.
#[derive(Debug, Default)]
pub struct MacosTray;

impl TrayPlatform for MacosTray {
    fn console_session(&self) -> Option<ConsoleSession> {
        session::console_user().map(|user| ConsoleSession {
            key: format!("{}:{}", user.uid, user.name),
            name: user.name,
        })
    }

    fn launch(&self, console: &ConsoleSession) -> Result<Launched, String> {
        // L'utilisateur est relu : son UID et son groupe servent au lancement.
        let user: ConsoleUser = session::console_user()
            .filter(|user| user.name == console.name)
            .ok_or("l'utilisateur de la console a changé")?;
        let program = current_binary();
        if let Some(blocker) = session::launch_blocker(&program, &user) {
            return Err(blocker.to_string());
        }
        let launch = UserLaunch::new(&user, &program);
        let mut command = Command::new(&launch.program);
        command
            .args(&launch.args)
            .arg(HELPER_COMMAND)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let child = command
            .spawn()
            .map_err(|error| format!("lancement de {} : {error}", launch.program.display()))?;
        Launched::from_child(child)
    }

    fn device(&self) -> Device {
        let address = rmm_agent_macos::inventory::network::interfaces()
            .ok()
            .and_then(|interfaces| primary_address(&interfaces, Some("en0")))
            .map(|address| address.to_string());
        Device {
            name: rmm_agent_macos::inventory::hostname(),
            address,
            agent_version: crate::AGENT_VERSION.to_owned(),
        }
    }
}
