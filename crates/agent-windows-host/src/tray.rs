//! Icône des sessions de techniciens, côté service Windows (ADR 0024) : ce que Windows fournit à
//! la supervision commune (`rmm_agent::tray`).
//!
//! - utilisateur : celui de la session interactive (console, sinon première session active), par
//!   son SID ;
//! - assistant : `rmm-agent.exe tray-helper`, ce même binaire, lancé avec le jeton de l'utilisateur
//!   sur son bureau (`CreateProcessAsUserW`), tubes standard compris ;
//! - poste : nom, adresse IPv4 principale, version de l'agent.

use std::io;
use std::os::windows::io::OwnedHandle;
use std::sync::Arc;

use async_trait::async_trait;
use rmm_agent::tray::{ConsoleSession, HelperProcess, Launched, TrayPlatform};
use rmm_agent_windows::exec::{
    console_user_key, spawn_user_helper, terminate_process, wait_process,
};
use rmm_agent_windows::tray::HELPER_COMMAND;
use rmm_desktop::tray::{Device, primary_address};

/// Plateforme de l'icône sous Windows.
#[derive(Debug, Default)]
pub struct WindowsTray;

/// Processus de l'assistant.
struct Helper(Arc<OwnedHandle>);

#[async_trait]
impl HelperProcess for Helper {
    async fn wait(&mut self) -> io::Result<()> {
        let process = Arc::clone(&self.0);
        tokio::task::spawn_blocking(move || wait_process(&process))
            .await
            .map_err(io::Error::other)
    }

    async fn kill(&mut self) -> io::Result<()> {
        terminate_process(&self.0).map_err(|error| io::Error::other(error.to_string()))
    }
}

impl TrayPlatform for WindowsTray {
    fn console_session(&self) -> Option<ConsoleSession> {
        console_user_key().map(|sid| ConsoleSession {
            name: sid.clone(),
            key: sid,
        })
    }

    fn launch(&self, _session: &ConsoleSession) -> Result<Launched, String> {
        let program = std::env::current_exe()
            .map_err(|error| format!("chemin du binaire illisible : {error}"))?;
        let command_line = format!("\"{}\" {HELPER_COMMAND}", program.display());
        let helper =
            spawn_user_helper(&program, &command_line).map_err(|error| error.to_string())?;
        Ok(Launched {
            stdin: Box::new(tokio::fs::File::from_std(helper.stdin)),
            stdout: Box::new(tokio::fs::File::from_std(helper.stdout)),
            stderr: Some(Box::new(tokio::fs::File::from_std(helper.stderr))),
            process: Box::new(Helper(Arc::new(helper.process))),
        })
    }

    fn device(&self) -> Device {
        let address = rmm_agent_windows::inventory::network()
            .ok()
            .and_then(|interfaces| primary_address(&interfaces, None))
            .map(|address| address.to_string());
        Device {
            name: rmm_agent_windows::inventory::hostname().unwrap_or_default(),
            address,
            agent_version: rmm_agent::AGENT_VERSION.to_owned(),
        }
    }
}
