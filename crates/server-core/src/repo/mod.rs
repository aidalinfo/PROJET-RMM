//! Dépôts : une fonction par opération, chacune exige une [`crate::OrgScope`] et filtre par son
//! organisation dans la requête elle-même (C2). Une ressource d'une autre organisation est
//! introuvable ([`crate::Error::NotFound`]), jamais « interdite ».
//!
//! Les droits (« ce rôle peut-il ? ») ne sont pas vérifiés ici : la couche API appelle
//! [`crate::OrgScope::require`] avant d'agir. Ici, on garantit le cloisonnement et l'audit.

pub mod agent_updates;
pub mod commands;
pub mod deployments;
pub mod enrollment;
pub mod groups;
pub mod inventory;
pub mod ip_allowlist;
pub mod machines;
pub mod maintenance;
pub mod packages;
pub mod scripts;
pub mod updates;

use rmm_protocol::command::{ExecContext, Shell};
use rmm_protocol::handshake::{Arch, OsFamily};

use crate::error::{Result, unexpected};
use crate::scope::{Actor, OrgScope};

pub(crate) fn os_family_str(os: OsFamily) -> &'static str {
    match os {
        OsFamily::Windows => "windows",
        OsFamily::Linux => "linux",
        OsFamily::Macos => "macos",
    }
}

pub(crate) fn parse_os_family(value: &str) -> Result<OsFamily> {
    match value {
        "windows" => Ok(OsFamily::Windows),
        "linux" => Ok(OsFamily::Linux),
        "macos" => Ok(OsFamily::Macos),
        other => Err(unexpected("os_family", other)),
    }
}

pub(crate) fn arch_str(arch: Arch) -> &'static str {
    match arch {
        Arch::X86_64 => "x86_64",
        Arch::Aarch64 => "aarch64",
    }
}

pub(crate) fn parse_arch(value: &str) -> Result<Arch> {
    match value {
        "x86_64" => Ok(Arch::X86_64),
        "aarch64" => Ok(Arch::Aarch64),
        other => Err(unexpected("arch", other)),
    }
}

pub(crate) fn shell_str(shell: Shell) -> &'static str {
    match shell {
        Shell::PowerShell => "powershell",
        Shell::Cmd => "cmd",
        Shell::Sh => "sh",
        Shell::Bash => "bash",
    }
}

pub(crate) fn parse_shell(value: &str) -> Result<Shell> {
    match value {
        "powershell" => Ok(Shell::PowerShell),
        "cmd" => Ok(Shell::Cmd),
        "sh" => Ok(Shell::Sh),
        "bash" => Ok(Shell::Bash),
        other => Err(unexpected("shell", other)),
    }
}

pub(crate) fn context_str(context: ExecContext) -> &'static str {
    match context {
        ExecContext::System => "system",
        ExecContext::LoggedOnUser => "logged_on_user",
    }
}

pub(crate) fn parse_context(value: &str) -> Result<ExecContext> {
    match value {
        "system" => Ok(ExecContext::System),
        "logged_on_user" => Ok(ExecContext::LoggedOnUser),
        other => Err(unexpected("context", other)),
    }
}

/// Nom saisi par un humain : 1 à 200 caractères, sans caractère de contrôle, espaces de bord retirés.
pub(crate) fn clean_name(kind: &str, value: &str) -> Result<String> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 200 || value.chars().any(char::is_control) {
        return Err(crate::Error::Invalid(format!(
            "{kind} : 1 à 200 caractères imprimables attendus"
        )));
    }
    Ok(value.to_owned())
}

/// Clé de l'agent quand la portée est celle d'un agent : il n'écrit que pour sa propre machine
/// (défense en profondeur à l'intérieur de son organisation). `None` pour un utilisateur ou le
/// système.
pub(crate) fn agent_key(scope: &OrgScope) -> Option<Vec<u8>> {
    match scope.actor() {
        Actor::Agent(agent) => Some(agent.as_bytes().to_vec()),
        Actor::User(_) | Actor::System(_) => None,
    }
}
