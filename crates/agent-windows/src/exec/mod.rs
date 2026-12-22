//! Exécution d'un script, mode A (tâche ponctuelle, CDC lot 2 ; §4.3 mécanisme 6 ; annexe C.6).
//!
//! - Le script est écrit dans un **fichier temporaire** à l'ACL restreinte (`SYSTEM`,
//!   administrateurs, et en lecture seule l'utilisateur qui l'exécute), puis passé à l'interpréteur
//!   par son chemin : il n'apparaît jamais dans une ligne de commande (S11).
//! - PowerShell : `powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File <fichier>`,
//!   lancé par son chemin complet sous `System32` (jamais par le `PATH`).
//! - `cmd` : `cmd.exe /D /Q /S /C ""<fichier>""` (`/D` : pas d'`AutoRun` du registre).
//! - Le processus est créé **suspendu**, placé dans un **objet de travail** à
//!   `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, puis relancé : aucun enfant ne naît hors de l'objet, et
//!   délai dépassé ou annulation terminent **tout l'arbre** (lot 2, critère 3).
//! - Contexte `System` : le processus du service. Contexte `LoggedOnUser` : jeton de l'utilisateur de
//!   la session active (`WTSQueryUserToken`), échec explicite si personne n'est connecté.
//!
//! Ce module décrit ce qui se calcule sans le système (lignes de commande, encodage du script,
//! descendance d'un processus) ; `native` (Windows seulement) exécute.

pub mod decode;
pub mod environment;
#[cfg(windows)]
mod native;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub use rmm_protocol::command::{CommandStatus, ExecContext, OutputStream, ScriptParameter, Shell};
use time::OffsetDateTime;

#[cfg(windows)]
pub use native::run;
#[cfg(windows)]
pub(crate) use native::try_sessions;
#[cfg(windows)]
pub(crate) use native::{Job, USER_DESKTOP, UserSession, kill_tree, run_process, system_directory};
#[cfg(windows)]
pub use native::{
    UserHelper, console_user_key, spawn_user_helper, terminate_process, wait_process,
};

/// Taille de lecture des tubes, donc taille maximale d'un morceau de sortie.
pub const READ_CHUNK: usize = 8 * 1024;

/// Annulation demandée par la console ou par l'arrêt de l'agent, partagée entre fils d'exécution.
#[derive(Debug, Clone, Default)]
pub struct CancelFlag(Arc<AtomicBool>);

impl CancelFlag {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Ordre d'exécution, tel que le moteur Windows le reçoit.
#[derive(Debug, Clone)]
pub struct ExecRequest<'a> {
    pub shell: Shell,
    pub context: ExecContext,
    pub script: &'a str,
    pub timeout: Duration,
    /// Étiquette de l'exécution (identifiant de tâche), reprise dans le nom du fichier temporaire.
    pub label: &'a str,
    /// Paramètres, ajoutés à l'environnement de l'interpréteur ([`environment`]).
    pub parameters: &'a [ScriptParameter],
}

/// Fin d'une exécution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecOutcome {
    pub status: CommandStatus,
    pub started_at: OffsetDateTime,
    pub duration: Duration,
}

/// Interpréteur Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interpreter {
    PowerShell,
    Cmd,
}

/// Interpréteur absent de l'agent Windows (`sh`, `bash`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("interpréteur {0:?} absent de l'agent Windows")]
pub struct UnsupportedShell(pub Shell);

/// Chemin de fichier inutilisable dans une ligne de commande.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("chemin inutilisable dans une ligne de commande : {0:?}")]
pub struct UnsafePath(pub String);

/// Fin d'un processus lancé et suivi par l'agent (moteur Windows).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessEnd {
    /// Code de sortie brut (`DWORD`).
    Exited(u32),
    TimedOut,
    Cancelled,
    /// Le processus n'a pas pu être lancé ou suivi.
    Failed(String),
}

/// Ligne de commande d'un processus : programme (chemin complet) et ligne complète (programme
/// compris, entre guillemets).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandLine {
    pub application: String,
    pub command_line: String,
}

/// Préambule PowerShell : sortie en UTF-8, que l'agent décode comme telle. Sans lui, PowerShell
/// 5.1 écrit dans la page de code OEM du poste quand sa sortie est redirigée.
///
/// Il s'insère **sans saut de ligne** (les numéros de ligne des erreurs restent ceux du script) :
/// en tête du script, ou juste après son bloc `param(...)` s'il en a un, car `param` et les
/// attributs de script (`[CmdletBinding()]`) doivent ouvrir le fichier (#96). Si le `param` est
/// suivi de blocs nommés (`begin`, `process`…), aucune instruction ne peut les précéder : le
/// préambule entre dans le premier, juste après son `{`. Limite connue : un script qui commence
/// par `using` sans bloc `param` garde le préambule en ligne 1.
const POWERSHELL_PREAMBLE: &str = "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); \
     $OutputEncoding = [System.Text.UTF8Encoding]::new($false); ";

/// Préambule `cmd` : pas d'écho des commandes, page de code UTF-8.
const CMD_PREAMBLE: &str = "@echo off\r\nchcp 65001 >nul\r\n";

impl Interpreter {
    pub fn for_shell(shell: Shell) -> Result<Self, UnsupportedShell> {
        match shell {
            Shell::PowerShell => Ok(Self::PowerShell),
            Shell::Cmd => Ok(Self::Cmd),
            Shell::Sh | Shell::Bash => Err(UnsupportedShell(shell)),
        }
    }

    /// Extension du fichier de script.
    pub fn extension(self) -> &'static str {
        match self {
            Self::PowerShell => "ps1",
            Self::Cmd => "cmd",
        }
    }

    /// Contenu du fichier de script.
    ///
    /// PowerShell : UTF-8 **avec** BOM (sans lui, PowerShell 5.1 lit le fichier dans la page de code
    /// ANSI). `cmd` : UTF-8 sans BOM (il casserait la première ligne), fins de ligne CRLF (`cmd` lit
    /// mal les étiquettes et `goto` d'un fichier en LF seul).
    pub fn encode_script(self, script: &str) -> Vec<u8> {
        match self {
            Self::PowerShell => {
                let at = powershell_preamble_position(script);
                let mut bytes = vec![0xEF, 0xBB, 0xBF];
                bytes.extend_from_slice(&script.as_bytes()[..at]);
                if at > 0 {
                    bytes.push(b' ');
                }
                bytes.extend_from_slice(POWERSHELL_PREAMBLE.as_bytes());
                bytes.extend_from_slice(&script.as_bytes()[at..]);
                bytes
            }
            Self::Cmd => {
                let mut text = String::from(CMD_PREAMBLE);
                text.push_str(&to_crlf(script));
                text.into_bytes()
            }
        }
    }

    /// Ligne de commande, à partir du répertoire système (`C:\Windows\System32`) et du chemin du
    /// fichier de script. Le chemin ne doit contenir ni guillemet ni caractère de contrôle.
    pub fn command_line(self, system_dir: &str, script: &str) -> Result<CommandLine, UnsafePath> {
        for path in [system_dir, script] {
            if path.is_empty() || path.chars().any(|c| c == '"' || c.is_control()) {
                return Err(UnsafePath(path.to_owned()));
            }
        }
        let system_dir = system_dir.trim_end_matches('\\');
        Ok(match self {
            Self::PowerShell => {
                let application = format!(r"{system_dir}\WindowsPowerShell\v1.0\powershell.exe");
                let command_line = format!(
                    "\"{application}\" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass \
                     -File \"{script}\""
                );
                CommandLine {
                    application,
                    command_line,
                }
            }
            Self::Cmd => {
                let application = format!(r"{system_dir}\cmd.exe");
                // `/S` : `cmd` retire le premier et le dernier guillemet de ce qui suit `/C`, il reste
                // donc `"<fichier>"`, quel que soit le contenu du chemin.
                let command_line = format!("\"{application}\" /D /Q /S /C \"\"{script}\"\"");
                CommandLine {
                    application,
                    command_line,
                }
            }
        })
    }
}

/// Position d'insertion du préambule PowerShell (voir `POWERSHELL_PREAMBLE`) : après le bloc
/// `param(...)` qui ouvre le script (précédé de commentaires, `#Requires`, instructions `using` et
/// attributs de script), ou après le `{` du premier bloc nommé qui le suit. 0 si le script n'a pas
/// de bloc `param` en tête, ou si son en-tête ne se lit pas : le préambule reste alors en tête.
fn powershell_preamble_position(script: &str) -> usize {
    powershell_param_end(script)
        .map(|end| named_block_start(script, end).unwrap_or(end))
        .unwrap_or(0)
}

/// Fin du bloc `param(...)` qui ouvre le script, juste après sa parenthèse fermante.
fn powershell_param_end(script: &str) -> Option<usize> {
    let mut i = 0;
    loop {
        let start = skip_trivia(script, i)?;
        let rest = &script[start..];
        if rest.starts_with('[') {
            // Attribut de script ; une conversion de type (`[int]$x`) ou un appel statique
            // (`[Console]::…`) n'est suivi d'aucun `param` : le parcours s'arrête au tour suivant.
            i = skip_group(script, start)?;
        } else if let Some(word) = keyword(rest, "using") {
            i = start + word + rest[word..].find('\n').unwrap_or(rest.len() - word);
        } else {
            let word = keyword(rest, "param")?;
            let open = skip_trivia(script, start + word)?;
            if !script[open..].starts_with('(') {
                return None;
            }
            return skip_group(script, open);
        }
    }
}

/// Position juste après le `{` du bloc nommé (`begin`, `process`…) qui suit le `param`, s'il y en a.
fn named_block_start(script: &str, param_end: usize) -> Option<usize> {
    let start = skip_trivia(script, param_end)?;
    let rest = &script[start..];
    let word = ["begin", "process", "end", "dynamicparam", "clean"]
        .iter()
        .find_map(|name| keyword(rest, name))?;
    let open = skip_trivia(script, start + word)?;
    script[open..].starts_with('{').then_some(open + 1)
}

/// Longueur du mot-clé `word` (casse ignorée) au début de `text`, s'il y est en entier.
fn keyword(text: &str, word: &str) -> Option<usize> {
    let head = text.get(..word.len())?;
    let next = text[word.len()..].chars().next();
    let whole = !next.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-');
    (head.eq_ignore_ascii_case(word) && whole).then_some(word.len())
}

/// Saute blancs, BOM, commentaires de ligne (`#Requires` compris) et blocs `<# … #>`.
/// `None` si un bloc de commentaire n'est pas fermé.
fn skip_trivia(script: &str, mut i: usize) -> Option<usize> {
    loop {
        let rest = &script[i..];
        if let Some(body) = rest.strip_prefix("<#") {
            i += 2 + body.find("#>")? + 2;
        } else if rest.starts_with('#') {
            i += rest.find('\n').unwrap_or(rest.len());
        } else if let Some(c) = rest
            .chars()
            .next()
            .filter(|c| c.is_whitespace() || *c == '\u{FEFF}')
        {
            i += c.len_utf8();
        } else {
            return Some(i);
        }
    }
}

/// Guillemets simples, typographiques compris (PowerShell les accepte).
fn is_single_quote(c: char) -> bool {
    matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}')
}

/// Guillemets doubles, typographiques compris.
fn is_double_quote(c: char) -> bool {
    matches!(c, '"' | '\u{201C}' | '\u{201D}' | '\u{201E}')
}

/// Même famille de guillemets que `open`.
fn same_quote(open: char, c: char) -> bool {
    if is_double_quote(open) {
        is_double_quote(c)
    } else {
        is_single_quote(c)
    }
}

/// Fin d'un groupe `(…)`, `[…]` ou `{…}` ouvert en `start`, imbrications, chaînes et commentaires
/// compris. `None` s'il n'est pas fermé ou mal imbriqué.
fn skip_group(script: &str, start: usize) -> Option<usize> {
    let mut closers: Vec<char> = Vec::new();
    let mut i = start;
    loop {
        let rest = &script[i..];
        let c = rest.chars().next()?;
        match c {
            '(' | '[' | '{' => {
                closers.push(match c {
                    '(' => ')',
                    '[' => ']',
                    _ => '}',
                });
                i += 1;
            }
            ')' | ']' | '}' => {
                if closers.pop()? != c {
                    return None;
                }
                i += 1;
                if closers.is_empty() {
                    return Some(i);
                }
            }
            '`' => {
                i += 1;
                i += script[i..].chars().next()?.len_utf8();
            }
            '#' => i = skip_trivia(script, i)?,
            '<' if rest.starts_with("<#") => i = skip_trivia(script, i)?,
            '@' if rest[1..]
                .chars()
                .next()
                .is_some_and(|q| is_single_quote(q) || is_double_quote(q)) =>
            {
                i = skip_here_string(script, i)?;
            }
            c if is_single_quote(c) || is_double_quote(c) => i = skip_string(script, i)?,
            c => i += c.len_utf8(),
        }
    }
}

/// Fin d'une chaîne `'…'` ou `"…"` ouverte en `start` (guillemet doublé : échappement ; accent
/// grave : échappement dans une chaîne double).
fn skip_string(script: &str, start: usize) -> Option<usize> {
    let open = script[start..].chars().next()?;
    let body = start + open.len_utf8();
    let mut chars = script[body..].char_indices().peekable();
    while let Some((k, c)) = chars.next() {
        if c == '`' && is_double_quote(open) {
            chars.next();
        } else if same_quote(open, c) {
            if chars.peek().is_some_and(|&(_, n)| same_quote(open, n)) {
                chars.next();
            } else {
                return Some(body + k + c.len_utf8());
            }
        }
    }
    None
}

/// Fin d'une here-string `@'…'@` ou `@"…"@` ouverte en `start` : rien d'autre que des blancs sur
/// la ligne d'ouverture, fermeture en début de ligne.
fn skip_here_string(script: &str, start: usize) -> Option<usize> {
    let open = script[start + 1..].chars().next()?;
    let body = start + 1 + open.len_utf8();
    let first_line_end = body + script[body..].find('\n')?;
    if !script[body..first_line_end].trim().is_empty() {
        return None;
    }
    let mut line = first_line_end + 1;
    loop {
        let mut chars = script[line..].chars();
        if let (Some(q), Some('@')) = (chars.next(), chars.next())
            && same_quote(open, q)
        {
            return Some(line + q.len_utf8() + 1);
        }
        line += script[line..].find('\n')? + 1;
    }
}

/// Remplace les fins de ligne LF seules par CRLF.
fn to_crlf(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 16);
    let mut previous = '\0';
    for c in text.chars() {
        if c == '\n' && previous != '\r' {
            out.push('\r');
        }
        out.push(c);
        previous = c;
    }
    out
}

/// Nom du fichier temporaire d'une exécution : étiquette réduite aux caractères sûrs, plus un
/// suffixe unique.
pub fn script_file_name(label: &str, unique: u64, interpreter: Interpreter) -> String {
    let label: String = label
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(64)
        .collect();
    format!("job-{label}-{unique:016x}.{}", interpreter.extension())
}

/// Descendants de `root` (sans lui), d'après une liste `(pid, pid du parent)` : secours quand le
/// processus n'a pas pu être placé dans l'objet de travail. Les plus profonds d'abord.
pub fn descendants(root: u32, processes: &[(u32, u32)]) -> Vec<u32> {
    let mut found: Vec<u32> = Vec::new();
    let mut frontier = vec![root];
    while let Some(parent) = frontier.pop() {
        for &(pid, ppid) in processes {
            if ppid == parent && pid != root && pid != 0 && !found.contains(&pid) {
                found.push(pid);
                frontier.push(pid);
            }
        }
    }
    found.reverse();
    found
}

/// Code de retour Windows (`DWORD`) vers celui du protocole : même motif binaire (un `NTSTATUS`
/// comme `0xC000013A` devient négatif, comme l'affiche `cmd`).
pub fn exit_code(raw: u32) -> i32 {
    i32::from_ne_bytes(raw.to_ne_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSTEM32: &str = r"C:\Windows\System32";
    const SCRIPT: &str = r"C:\ProgramData\rmm\jobs\job-abc-0000000000000001.ps1";

    #[test]
    fn powershell_est_lance_par_son_chemin_avec_le_fichier_et_jamais_le_script() {
        let line = Interpreter::PowerShell
            .command_line(SYSTEM32, SCRIPT)
            .expect("ligne");
        assert_eq!(
            line.application,
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"
        );
        assert_eq!(
            line.command_line,
            format!(
                "\"{}\" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"{SCRIPT}\"",
                line.application
            )
        );
        assert!(!line.command_line.contains("Get-Process"));
    }

    #[test]
    fn cmd_desactive_autorun_et_garde_le_chemin_entre_guillemets() {
        let script = r"C:\ProgramData\rmm\jobs\job-abc-01.cmd";
        let line = Interpreter::Cmd
            .command_line(&format!("{SYSTEM32}\\"), script)
            .expect("ligne");
        assert_eq!(line.application, r"C:\Windows\System32\cmd.exe");
        assert_eq!(
            line.command_line,
            format!("\"C:\\Windows\\System32\\cmd.exe\" /D /Q /S /C \"\"{script}\"\"")
        );
    }

    #[test]
    fn un_chemin_avec_guillemet_ou_controle_est_refuse() {
        for bad in ["C:\\a\"b.ps1", "C:\\a\nb.ps1", ""] {
            assert_eq!(
                Interpreter::PowerShell.command_line(SYSTEM32, bad),
                Err(UnsafePath(bad.to_owned()))
            );
        }
    }

    #[test]
    fn sh_et_bash_ne_sont_pas_des_interpreteurs_windows() {
        assert_eq!(
            Interpreter::for_shell(Shell::PowerShell),
            Ok(Interpreter::PowerShell)
        );
        assert_eq!(Interpreter::for_shell(Shell::Cmd), Ok(Interpreter::Cmd));
        assert_eq!(
            Interpreter::for_shell(Shell::Bash),
            Err(UnsupportedShell(Shell::Bash))
        );
        assert_eq!(
            Interpreter::for_shell(Shell::Sh),
            Err(UnsupportedShell(Shell::Sh))
        );
    }

    #[test]
    fn le_script_powershell_est_en_utf8_avec_bom_et_preambule_sur_la_premiere_ligne() {
        let bytes = Interpreter::PowerShell.encode_script("Write-Output 'é'\nexit 3");
        assert_eq!(&bytes[..3], &[0xEF, 0xBB, 0xBF]);
        let text = std::str::from_utf8(&bytes[3..]).expect("utf-8");
        assert!(text.starts_with("[Console]::OutputEncoding"));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines.len(),
            2,
            "le préambule ne décale pas les numéros de ligne"
        );
        assert!(lines[0].ends_with("Write-Output 'é'"));
        assert_eq!(lines[1], "exit 3");
    }

    /// Texte du script PowerShell encodé, sans BOM.
    fn powershell_text(script: &str) -> String {
        let bytes = Interpreter::PowerShell.encode_script(script);
        assert_eq!(&bytes[..3], &[0xEF, 0xBB, 0xBF]);
        String::from_utf8(bytes[3..].to_vec()).expect("utf-8")
    }

    /// Le préambule est inséré juste après `prefix`, sans rien changer d'autre ni décaler de ligne.
    fn assert_preamble_after(script: &str, prefix: &str) {
        assert!(script.starts_with(prefix), "préfixe absent de {script:?}");
        let text = powershell_text(script);
        let expected = format!("{prefix} {POWERSHELL_PREAMBLE}{}", &script[prefix.len()..]);
        assert_eq!(text, expected);
        assert_eq!(text.lines().count(), script.lines().count());
    }

    #[test]
    fn le_preambule_suit_le_bloc_param_avec_attributs_aide_et_requires() {
        let prefix = "#Requires -Version 5.1\r\n\
             <#\r\n.SYNOPSIS\r\n  Exemple : param($x) dans l'aide.\r\n#>\r\n\
             [CmdletBinding(SupportsShouldProcess)]\r\n\
             [OutputType([string])]\r\n\
             param(\r\n\
             \x20   [Parameter(Mandatory)] [string] $Name, # nom (obligatoire)\r\n\
             \x20   [string] $A = 'a)b''c',\r\n\
             \x20   [string] $B = \"x]y `\" \"\" $(Get-Date)\",\r\n\
             \x20   [hashtable] $C = @{ a = (1); b = { param($z) $z } },\r\n\
             \x20   [string] $D = \u{2018}typo)\u{2019}\r\n\
             )";
        assert_preamble_after(&format!("{prefix}\r\nWrite-Output $Name\r\nexit 3"), prefix);
    }

    #[test]
    fn le_mot_cle_param_se_lit_sans_casse_et_avant_un_saut_de_ligne() {
        assert_preamble_after("PARAM($x)\nWrite-Output $x", "PARAM($x)");
        assert_preamble_after("param\n(\n  $x\n)\n$x", "param\n(\n  $x\n)");
        assert_preamble_after("\u{FEFF}param()\n'ok'", "\u{FEFF}param()");
    }

    #[test]
    fn les_instructions_using_precedent_le_bloc_param() {
        assert_preamble_after(
            "using namespace System.Text\nparam([string] $s)\n$s",
            "using namespace System.Text\nparam([string] $s)",
        );
    }

    #[test]
    fn une_here_string_dans_le_bloc_param_est_traversee() {
        let prefix = "param(\n  [string] $T = @'\n) ] } ' \"\n'@\n)";
        assert_preamble_after(&format!("{prefix}\n$T"), prefix);
    }

    #[test]
    fn le_preambule_entre_dans_le_premier_bloc_nomme() {
        assert_preamble_after(
            "[CmdletBinding()]\nparam($x)\nbegin {\n  'b'\n}\nprocess { $_ }",
            "[CmdletBinding()]\nparam($x)\nbegin {",
        );
        assert_preamble_after(
            "param()\n# commentaire\nProcess\n{\n$_\n}",
            "param()\n# commentaire\nProcess\n{",
        );
    }

    #[test]
    fn sans_bloc_param_en_tete_le_preambule_reste_en_ligne_1() {
        for script in [
            "",
            "[int]$x = 1\nparam($y)",
            "[Console]::WriteLine('a')",
            "$param = 1",
            "Parameters\n",
            "Write-Output 'param()'",
            "param(\n  $x = '(\n",
            "param($x]",
            "<# non fermé\nparam()",
            "using namespace System.Text\n'a'",
        ] {
            let text = powershell_text(script);
            assert_eq!(text, format!("{POWERSHELL_PREAMBLE}{script}"), "{script:?}");
        }
    }

    #[test]
    fn le_script_cmd_est_en_crlf_sans_bom() {
        let bytes = Interpreter::Cmd.encode_script("echo a\nset X=é\r\necho b");
        let text = String::from_utf8(bytes).expect("utf-8");
        assert!(text.starts_with("@echo off\r\nchcp 65001 >nul\r\n"));
        assert!(text.ends_with("echo a\r\nset X=é\r\necho b"));
        assert!(!text.replace("\r\n", "").contains('\n'));
    }

    #[test]
    fn le_nom_du_fichier_temporaire_ne_garde_que_des_caracteres_surs() {
        assert_eq!(
            script_file_name("6f1c..\\x/../y", 255, Interpreter::Cmd),
            "job-6f1cxy-00000000000000ff.cmd"
        );
    }

    #[test]
    fn la_descendance_suit_les_parents_sans_boucler() {
        let processes = [
            (10, 1),
            (11, 10),
            (12, 11),
            (13, 10),
            (20, 1),
            (30, 12),
            (12, 30),
        ];
        let mut found = descendants(10, &processes);
        let position = |pid: u32| found.iter().position(|&p| p == pid).expect("présent");
        assert!(
            position(30) < position(12),
            "les plus profonds d'abord : {found:?}"
        );
        assert!(
            position(12) < position(11),
            "les plus profonds d'abord : {found:?}"
        );
        found.sort_unstable();
        assert_eq!(found, vec![11, 12, 13, 30]);
        assert!(descendants(99, &processes).is_empty());
    }

    #[test]
    fn un_code_ntstatus_devient_negatif() {
        assert_eq!(exit_code(0), 0);
        assert_eq!(exit_code(3), 3);
        assert_eq!(exit_code(0xC000_013A), -1_073_741_510);
    }

    #[test]
    fn l_annulation_est_partagee() {
        let flag = CancelFlag::new();
        let other = flag.clone();
        assert!(!other.is_cancelled());
        flag.cancel();
        assert!(other.is_cancelled());
    }
}
