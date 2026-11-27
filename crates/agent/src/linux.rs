//! Plateforme Linux minimale : inventaire de base, commandes `sh`/`bash` et terminal interactif
//! (PTY).
//!
//! L'agent Linux complet (lot 9) viendra plus tard ; ce module couvre ce dont le cœur et ses tests ont
//! besoin, avec de vraies données du système.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use rmm_protocol::command::{CommandFinished, CommandStatus, ExecContext, RunCommand, Shell};
use rmm_protocol::handshake::{AgentCapability, Arch, OsFamily};
use rmm_protocol::inventory::{Inventory, NetworkInterface, OsInfo};
use rmm_protocol::messages::{AgentErrorCode, ChannelRefusal};
use rmm_protocol::relay::{ChannelParams, RelayOpen};
use time::OffsetDateTime;

use crate::exec;
use crate::platform::{
    ChannelContext, CommandContext, Platform, PlatformError, SystemDescription, current_arch,
};
use crate::relay::RelayStats;

/// Plateforme Linux.
#[derive(Debug)]
pub struct LinuxPlatform {
    arch: Arch,
    relay_stats: Option<Arc<RelayStats>>,
}

impl LinuxPlatform {
    /// Échoue si l'architecture n'est pas connue du protocole.
    pub fn new() -> Result<Self, PlatformError> {
        let arch = current_arch().ok_or_else(|| {
            PlatformError::unsupported(&format!("architecture {}", std::env::consts::ARCH))
        })?;
        Ok(Self {
            arch,
            relay_stats: None,
        })
    }

    /// Compte les trames envoyées par les jambes du relais (tests de multiplexage).
    pub fn with_relay_stats(mut self, stats: Arc<RelayStats>) -> Self {
        self.relay_stats = Some(stats);
        self
    }
}

#[async_trait]
impl Platform for LinuxPlatform {
    fn describe(&self) -> SystemDescription {
        let release = OsRelease::read();
        SystemDescription {
            os: OsFamily::Linux,
            arch: self.arch,
            hostname: hostname(),
            os_version: release.pretty_name(),
        }
    }

    fn capabilities(&self) -> Vec<AgentCapability> {
        vec![
            AgentCapability::Inventory,
            AgentCapability::Command,
            AgentCapability::Terminal,
        ]
    }

    async fn inventory(&self) -> Result<Inventory, PlatformError> {
        let arch = self.arch;
        tokio::task::spawn_blocking(move || collect_inventory(arch))
            .await
            .map_err(|error| PlatformError::internal(format!("collecte interrompue : {error}")))?
    }

    async fn run_command(
        &self,
        order: RunCommand,
        context: CommandContext,
    ) -> Result<CommandFinished, PlatformError> {
        let interpreter = match order.shell {
            Shell::Sh => Path::new("/bin/sh"),
            Shell::Bash => Path::new("/bin/bash"),
            Shell::PowerShell | Shell::Cmd => {
                return Err(PlatformError::new(
                    AgentErrorCode::Unsupported,
                    format!("interpréteur {:?} absent de l'agent Linux", order.shell),
                ));
            }
        };
        if order.context == ExecContext::LoggedOnUser {
            // Lot 9 : l'exécution dans la session de l'utilisateur connecté viendra avec l'agent
            // Linux complet. Le contexte reste explicite dans la réponse.
            let started_at = OffsetDateTime::now_utc();
            return Ok(context.output.finish(
                CommandStatus::Failed {
                    reason:
                        "exécution en tant qu'utilisateur connecté non prise en charge sous Linux"
                            .into(),
                },
                order.context,
                started_at,
                std::time::Duration::ZERO,
            ));
        }
        Ok(exec::unix::run_script(&order, interpreter, context).await)
    }

    async fn open_channel(
        &self,
        relay: RelayOpen,
        params: ChannelParams,
        context: ChannelContext,
    ) -> Result<(), ChannelRefusal> {
        let ChannelParams::Terminal(terminal) = params else {
            return Err(ChannelRefusal::Unsupported);
        };
        let shell = match terminal.shell {
            Shell::Sh => Path::new("/bin/sh"),
            Shell::Bash => Path::new("/bin/bash"),
            Shell::PowerShell | Shell::Cmd => return Err(ChannelRefusal::Unsupported),
        };
        if terminal.context == ExecContext::LoggedOnUser {
            // Lot 9 : comme pour les commandes, pas de session d'utilisateur sous Linux pour
            // l'instant ; le refus est explicite.
            return Err(ChannelRefusal::Failed {
                detail: "terminal en tant qu'utilisateur connecté non pris en charge sous Linux"
                    .into(),
            });
        }
        let process = crate::pty::spawn(shell, terminal.cols, terminal.rows).map_err(|error| {
            ChannelRefusal::Failed {
                detail: format!("lancement de {} impossible : {error}", shell.display()),
            }
        })?;
        tracing::info!(
            session_id = %relay.session_id,
            shell = %shell.display(),
            context = ?terminal.context,
            "terminal interactif lancé"
        );
        crate::relay::run_terminal(relay, context, process, self.relay_stats.as_deref()).await
    }
}

fn hostname() -> String {
    ["/proc/sys/kernel/hostname", "/etc/hostname"]
        .iter()
        .find_map(|path| {
            std::fs::read_to_string(path)
                .ok()
                .map(|text| text.trim().to_owned())
                .filter(|name| !name.is_empty())
        })
        .unwrap_or_else(|| "inconnu".to_owned())
}

fn kernel_release() -> String {
    std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|text| text.trim().to_owned())
        .unwrap_or_default()
}

/// Contenu utile de `/etc/os-release`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct OsRelease {
    pub name: Option<String>,
    pub version: Option<String>,
    pub version_id: Option<String>,
    pub pretty_name: Option<String>,
}

impl OsRelease {
    pub fn read() -> Self {
        ["/etc/os-release", "/usr/lib/os-release"]
            .iter()
            .find_map(|path| std::fs::read_to_string(path).ok())
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    /// Analyse le format `CLÉ=valeur` (valeurs éventuellement entre guillemets).
    pub fn parse(text: &str) -> Self {
        let mut release = Self::default();
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = unquote(value.trim());
            if value.is_empty() {
                continue;
            }
            match key.trim() {
                "NAME" => release.name = Some(value),
                "VERSION" => release.version = Some(value),
                "VERSION_ID" => release.version_id = Some(value),
                "PRETTY_NAME" => release.pretty_name = Some(value),
                _ => {}
            }
        }
        release
    }

    pub fn pretty_name(&self) -> String {
        self.pretty_name
            .clone()
            .or_else(|| self.name.clone())
            .unwrap_or_else(|| "Linux".to_owned())
    }
}

fn unquote(value: &str) -> String {
    let stripped = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
        .unwrap_or(value);
    stripped.replace("\\\"", "\"").replace("\\\\", "\\")
}

fn collect_inventory(arch: Arch) -> Result<Inventory, PlatformError> {
    let release = OsRelease::read();
    Ok(Inventory {
        collected_at: OffsetDateTime::now_utc(),
        hostname: hostname(),
        domain: None,
        os: OsInfo {
            family: OsFamily::Linux,
            name: release.name.clone().unwrap_or_else(|| "Linux".to_owned()),
            version: release
                .version
                .clone()
                .or_else(|| release.version_id.clone())
                .unwrap_or_default(),
            build: kernel_release(),
            arch,
        },
        hardware: None,
        disks: Vec::new(),
        network: network_interfaces()?,
        logged_on_users: Vec::new(),
        boot_time: boot_time(),
        software: Vec::new(),
    })
}

fn network_interfaces() -> Result<Vec<NetworkInterface>, PlatformError> {
    let addresses = nix::ifaddrs::getifaddrs().map_err(|error| {
        PlatformError::internal(format!("interfaces réseau illisibles : {error}"))
    })?;
    let mut interfaces: BTreeMap<String, NetworkInterface> = BTreeMap::new();
    for entry in addresses {
        let interface = interfaces
            .entry(entry.interface_name.clone())
            .or_insert_with(|| NetworkInterface {
                name: entry.interface_name.clone(),
                mac_address: None,
                addresses: Vec::new(),
            });
        let Some(address) = entry.address else {
            continue;
        };
        if let Some(v4) = address.as_sockaddr_in() {
            interface.addresses.push(IpAddr::V4(v4.ip()));
        } else if let Some(v6) = address.as_sockaddr_in6() {
            interface.addresses.push(IpAddr::V6(v6.ip()));
        } else if let Some(link) = address.as_link_addr()
            && let Some(mac) = link.addr()
            && mac != [0u8; 6]
        {
            interface.mac_address = Some(
                mac.iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<Vec<_>>()
                    .join(":"),
            );
        }
    }
    Ok(interfaces.into_values().collect())
}

fn boot_time() -> Option<OffsetDateTime> {
    let stat = std::fs::read_to_string("/proc/stat").ok()?;
    let seconds = stat
        .lines()
        .find_map(|line| line.strip_prefix("btime "))?
        .trim()
        .parse::<i64>()
        .ok()?;
    OffsetDateTime::from_unix_timestamp(seconds).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_release_est_lu_avec_ses_guillemets() {
        let release = OsRelease::parse(
            "# commentaire\nPRETTY_NAME=\"Debian GNU/Linux 12 (bookworm)\"\nNAME=\"Debian GNU/Linux\"\n\
             VERSION_ID=\"12\"\nVERSION=\"12 (bookworm)\"\nID=debian\n",
        );
        assert_eq!(release.name.as_deref(), Some("Debian GNU/Linux"));
        assert_eq!(release.version.as_deref(), Some("12 (bookworm)"));
        assert_eq!(release.version_id.as_deref(), Some("12"));
        assert_eq!(release.pretty_name(), "Debian GNU/Linux 12 (bookworm)");
    }

    #[test]
    fn os_release_sans_pretty_name_retombe_sur_name() {
        let release = OsRelease::parse("NAME=Alpine\nVERSION_ID=3.20.0\n");
        assert_eq!(release.pretty_name(), "Alpine");
    }

    #[test]
    fn l_inventaire_reel_est_coherent() {
        let arch = current_arch().expect("architecture connue");
        let inventory = collect_inventory(arch).expect("inventaire");
        assert!(!inventory.hostname.is_empty());
        assert_eq!(inventory.os.family, OsFamily::Linux);
        assert!(!inventory.os.build.is_empty(), "version du noyau attendue");
        assert!(
            inventory
                .network
                .iter()
                .flat_map(|interface| &interface.addresses)
                .any(IpAddr::is_loopback),
            "l'interface de bouclage doit apparaître : {:?}",
            inventory.network
        );
    }
}
