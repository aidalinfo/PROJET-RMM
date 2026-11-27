//! [`System`] de Windows : répertoire de travail à l'ACL restreinte, processus dans un objet de
//! travail (moteur de `exec`), winget sous `C:\Program Files\WindowsApps`.

use std::path::{Path, PathBuf};
use std::time::Instant;

use rmm_protocol::handshake::Arch;

use super::winget::{self, PackageArch, WingetError, WingetInstall};
use super::{System, WORK_DIR};
use crate::acl;
use crate::exec::{CancelFlag, CommandLine, ProcessEnd, run_process, system_directory};

/// Implémentation Windows de [`System`].
#[derive(Debug, Clone, Copy)]
pub struct WindowsSystem {
    arch: PackageArch,
}

impl WindowsSystem {
    pub fn new(arch: Arch) -> Self {
        Self {
            arch: PackageArch::for_arch(arch),
        }
    }
}

/// `C:\Program Files\WindowsApps` (dossier des programmes natifs, même pour un agent x86_64 sur un
/// poste ARM64).
fn windows_apps() -> PathBuf {
    std::env::var_os("ProgramW6432")
        .or_else(|| std::env::var_os("ProgramFiles"))
        .map_or_else(|| PathBuf::from(r"C:\Program Files"), PathBuf::from)
        .join("WindowsApps")
}

impl System for WindowsSystem {
    fn work_dir(&self, name: &str) -> Result<PathBuf, String> {
        // Chaque niveau (`rmm`, `packages`, `<déploiement>`) est vérifié ou créé : jamais un
        // répertoire d'un autre propriétaire ni une jonction.
        let dir = Path::new(crate::DATA_DIR).join(WORK_DIR).join(name);
        acl::ensure_private_dir(&dir).map_err(|error| error.to_string())?;
        Ok(dir)
    }

    fn system_dir(&self) -> Result<String, String> {
        system_directory().map_err(|error| error.to_string())
    }

    fn locate_winget(&self) -> Result<WingetInstall, WingetError> {
        winget::locate(&windows_apps(), self.arch)
    }

    fn environment(&self) -> Vec<(String, String)> {
        std::env::vars_os()
            .map(|(name, value)| {
                (
                    name.to_string_lossy().into_owned(),
                    value.to_string_lossy().into_owned(),
                )
            })
            .collect()
    }

    fn run(
        &self,
        line: &CommandLine,
        environment: Option<&[u16]>,
        deadline: Instant,
        cancel: &CancelFlag,
        output: &mut dyn FnMut(&[u8]),
    ) -> ProcessEnd {
        run_process(
            line,
            None,
            environment,
            deadline,
            cancel,
            &mut |_stream, bytes| output(bytes),
        )
        .unwrap_or_else(ProcessEnd::Failed)
    }
}
