//! Terminal interactif Windows (lot 2, mode B de l'annexe C.6) : **pseudo-console ConPTY**.
//!
//! - PowerShell interactif (`powershell.exe -NoLogo -NoProfile`) ou `cmd.exe /D`, lancés par leur
//!   chemin complet sous `System32`, jamais par le `PATH`.
//! - Pseudo-console créée par `CreatePseudoConsole`, attachée au processus par l'attribut
//!   `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE` ; redimensionnement par `ResizePseudoConsole`.
//! - Processus créé **suspendu**, placé dans un **objet de travail** à `KILL_ON_JOB_CLOSE`, puis
//!   relancé : la fin de session termine tout l'arbre.
//! - Contexte explicite : `System` (le service) ou `LoggedOnUser` (jeton de la session active,
//!   échec explicite si personne n'est connecté).
//!
//! Ce module décrit ce qui se calcule sans le système (lignes de commande, tailles) ; `native`
//! (Windows seulement) crée et pilote la pseudo-console.

#[cfg(windows)]
mod native;

use rmm_protocol::command::Shell;

#[cfg(windows)]
pub use native::PseudoTerminal;

/// Bornes d'une pseudo-console, en colonnes comme en lignes.
pub const MAX_DIMENSION: u16 = 1000;

/// Interpréteur absent du terminal Windows (`sh`, `bash`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("interpréteur {0:?} absent du terminal Windows")]
pub struct UnsupportedShell(pub Shell);

/// Programme et ligne de commande d'un terminal interactif.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalCommand {
    pub application: String,
    pub command_line: String,
}

/// Ligne de commande du shell interactif, à partir du répertoire système (`C:\Windows\System32`).
pub fn command(shell: Shell, system_dir: &str) -> Result<TerminalCommand, UnsupportedShell> {
    let system_dir = system_dir.trim_end_matches('\\');
    let (application, arguments) = match shell {
        Shell::PowerShell => (
            format!(r"{system_dir}\WindowsPowerShell\v1.0\powershell.exe"),
            "-NoLogo -NoProfile",
        ),
        // `/D` : pas d'`AutoRun` du registre.
        Shell::Cmd => (format!(r"{system_dir}\cmd.exe"), "/D"),
        Shell::Sh | Shell::Bash => return Err(UnsupportedShell(shell)),
    };
    let command_line = format!("\"{application}\" {arguments}");
    Ok(TerminalCommand {
        application,
        command_line,
    })
}

/// Taille de pseudo-console bornée à `1..=MAX_DIMENSION` (`COORD` est en `i16`).
pub fn console_size(cols: u16, rows: u16) -> (i16, i16) {
    let clamp = |value: u16| value.clamp(1, MAX_DIMENSION) as i16;
    (clamp(cols), clamp(rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powershell_et_cmd_sont_lances_par_leur_chemin_complet() {
        let ps = command(Shell::PowerShell, r"C:\Windows\System32\").expect("powershell");
        assert_eq!(
            ps.application,
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"
        );
        assert_eq!(
            ps.command_line,
            r#""C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile"#
        );
        let cmd = command(Shell::Cmd, r"C:\Windows\System32").expect("cmd");
        assert_eq!(cmd.command_line, r#""C:\Windows\System32\cmd.exe" /D"#);
        assert_eq!(
            command(Shell::Bash, r"C:\Windows\System32"),
            Err(UnsupportedShell(Shell::Bash))
        );
    }

    #[test]
    fn la_taille_est_bornee() {
        assert_eq!(console_size(120, 30), (120, 30));
        assert_eq!(console_size(0, 5000), (1, 1000));
    }
}
