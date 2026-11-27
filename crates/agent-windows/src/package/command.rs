//! Lignes de commande des installeurs (MSI, EXE), sans appel au système.
//!
//! - MSI : `"<System32>\msiexec.exe" /i "<fichier>" /qn /norestart /L*v "<journal>" <args…>`,
//!   `msiexec` lancé par son chemin complet (jamais par le `PATH`) ; les propriétés `NOM=valeur`
//!   avec espaces sont écrites `NOM="valeur"`, la forme que lit `msiexec`.
//! - EXE : `"<fichier>" <args…>`, chaque argument cité selon les règles de `CommandLineToArgvW`.
//!
//! Les arguments viennent de la définition du paquet sur le serveur ; ils ne sont jamais
//! journalisés ni repris dans un message d'erreur (ils peuvent porter une clé de licence).

use std::path::Path;

use super::PackageError;
use crate::exec::CommandLine;

/// Nombre maximal d'arguments supplémentaires.
pub const MAX_ARGS: usize = 64;
/// Longueur maximale cumulée des arguments (la ligne de commande Windows est bornée à 32 767
/// caractères).
pub const MAX_ARGS_BYTES: usize = 8 * 1024;

/// Refuse un chemin inutilisable dans une ligne de commande (guillemet, contrôle, vide).
pub fn check_path(path: &str) -> Result<(), PackageError> {
    if path.is_empty() || path.chars().any(|c| c == '"' || c.is_control()) {
        return Err(PackageError::UnsafePath(path.to_owned()));
    }
    Ok(())
}

/// Refuse des arguments trop nombreux, trop longs ou porteurs de caractères de contrôle (un saut de
/// ligne ou un zéro couperait la ligne de commande). Le message ne cite pas l'argument.
pub fn validate_args(args: &[String]) -> Result<(), PackageError> {
    if args.len() > MAX_ARGS {
        return Err(PackageError::InvalidArgument(format!(
            "{} arguments, au plus {MAX_ARGS}",
            args.len()
        )));
    }
    let total: usize = args.iter().map(String::len).sum();
    if total > MAX_ARGS_BYTES {
        return Err(PackageError::InvalidArgument(format!(
            "{total} octets d'arguments, au plus {MAX_ARGS_BYTES}"
        )));
    }
    if let Some(index) = args
        .iter()
        .position(|arg| arg.chars().any(char::is_control))
    {
        return Err(PackageError::InvalidArgument(format!(
            "l'argument n° {} contient un caractère de contrôle",
            index + 1
        )));
    }
    Ok(())
}

/// Cite un argument selon les règles de `CommandLineToArgvW` (et du CRT Microsoft) : entre
/// guillemets s'il contient un blanc ou un guillemet, guillemets internes échappés, barres obliques
/// inverses doublées devant un guillemet.
pub fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

/// Argument de `msiexec` : une propriété `NOM=valeur` dont la valeur a des blancs ou des guillemets
/// devient `NOM="valeur"` (guillemets internes doublés) ; le reste est cité comme ailleurs.
pub fn msi_arg(arg: &str) -> String {
    if let Some((name, value)) = arg.split_once('=') {
        let is_property = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
        if is_property {
            if !value.is_empty() && !value.contains([' ', '\t', '"']) {
                return arg.to_owned();
            }
            return format!("{name}=\"{}\"", value.replace('"', "\"\""));
        }
    }
    quote_arg(arg)
}

/// Ligne de commande d'une installation MSI silencieuse, sans redémarrage, journal verbeux.
pub fn msi_command_line(
    system_dir: &str,
    package: &Path,
    log: &Path,
    args: &[String],
) -> Result<CommandLine, PackageError> {
    let package = package.display().to_string();
    let log = log.display().to_string();
    for path in [system_dir, &package, &log] {
        check_path(path)?;
    }
    validate_args(args)?;
    let application = format!(r"{}\msiexec.exe", system_dir.trim_end_matches('\\'));
    let mut line = format!("\"{application}\" /i \"{package}\" /qn /norestart /L*v \"{log}\"");
    for arg in args {
        line.push(' ');
        line.push_str(&msi_arg(arg));
    }
    Ok(CommandLine {
        application,
        command_line: line,
    })
}

/// Ligne de commande d'un installeur exécutable : le fichier vérifié, puis ses arguments.
pub fn exe_command_line(package: &Path, args: &[String]) -> Result<CommandLine, PackageError> {
    let application = package.display().to_string();
    check_path(&application)?;
    validate_args(args)?;
    let mut line = format!("\"{application}\"");
    for arg in args {
        line.push(' ');
        line.push_str(&quote_arg(arg));
    }
    Ok(CommandLine {
        application,
        command_line: line,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSTEM32: &str = r"C:\Windows\System32";

    /// Découpage d'une ligne de commande selon les règles de `CommandLineToArgvW` (hors premier
    /// argument), pour vérifier que la citation fait l'aller-retour.
    fn split(line: &str) -> Vec<String> {
        let mut args = Vec::new();
        let mut current = String::new();
        let mut in_quotes = false;
        let mut has_arg = false;
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '\\' {
                let start = i;
                while i < chars.len() && chars[i] == '\\' {
                    i += 1;
                }
                let count = i - start;
                if i < chars.len() && chars[i] == '"' {
                    current.extend(std::iter::repeat_n('\\', count / 2));
                    if count % 2 == 1 {
                        current.push('"');
                        i += 1;
                    }
                } else {
                    current.extend(std::iter::repeat_n('\\', count));
                }
                has_arg = true;
                continue;
            }
            if c == '"' {
                in_quotes = !in_quotes;
                has_arg = true;
            } else if (c == ' ' || c == '\t') && !in_quotes {
                if has_arg {
                    args.push(std::mem::take(&mut current));
                    has_arg = false;
                }
            } else {
                current.push(c);
                has_arg = true;
            }
            i += 1;
        }
        if has_arg {
            args.push(current);
        }
        args
    }

    #[test]
    fn la_citation_fait_l_aller_retour() {
        let cases = [
            "simple",
            "avec espace",
            "",
            r"C:\Program Files\App\",
            r#"dit "bonjour""#,
            r#"a\\"b"#,
            r"\\serveur\partage",
            "tab\tulation",
        ];
        for case in cases {
            let quoted = quote_arg(case);
            assert_eq!(split(&quoted), vec![case.to_owned()], "{case:?} → {quoted}");
        }
        assert_eq!(quote_arg("/S"), "/S");
        assert_eq!(quote_arg(r"C:\a b\"), r#""C:\a b\\""#);
    }

    #[test]
    fn la_ligne_msi_est_silencieuse_sans_redemarrage_et_journalisee() {
        let line = msi_command_line(
            &format!("{SYSTEM32}\\"),
            Path::new(r"C:\ProgramData\rmm\packages\d1\package.msi"),
            Path::new(r"C:\ProgramData\rmm\packages\d1\install.log"),
            &[
                "ALLUSERS=1".into(),
                "INSTALLDIR=C:\\Program Files\\Démo".into(),
                "COMMENT=dit \"oui\"".into(),
                "/l*".into(),
            ],
        )
        .expect("ligne");
        assert_eq!(line.application, r"C:\Windows\System32\msiexec.exe");
        assert_eq!(
            line.command_line,
            "\"C:\\Windows\\System32\\msiexec.exe\" /i \
             \"C:\\ProgramData\\rmm\\packages\\d1\\package.msi\" /qn /norestart /L*v \
             \"C:\\ProgramData\\rmm\\packages\\d1\\install.log\" ALLUSERS=1 \
             INSTALLDIR=\"C:\\Program Files\\Démo\" COMMENT=\"dit \"\"oui\"\"\" /l*"
        );
    }

    #[test]
    fn la_ligne_exe_cite_ses_arguments() {
        let line = exe_command_line(
            Path::new(r"C:\ProgramData\rmm\packages\d1\package.exe"),
            &["/S".into(), "/D=C:\\Program Files\\App".into()],
        )
        .expect("ligne");
        assert_eq!(
            line.application,
            r"C:\ProgramData\rmm\packages\d1\package.exe"
        );
        assert_eq!(
            split(&line.command_line),
            vec![
                line.application.clone(),
                "/S".to_owned(),
                "/D=C:\\Program Files\\App".to_owned()
            ]
        );
    }

    #[test]
    fn des_arguments_dangereux_sont_refuses_sans_etre_cites() {
        let secret = "LICENCE=abc\r\n& calc.exe".to_owned();
        let error = exe_command_line(Path::new(r"C:\p.exe"), &[secret]).expect_err("refus");
        assert!(!error.to_string().contains("abc"), "{error}");
        let many: Vec<String> = (0..=MAX_ARGS).map(|i| i.to_string()).collect();
        assert!(validate_args(&many).is_err());
        assert!(validate_args(&["x".repeat(MAX_ARGS_BYTES + 1)]).is_err());
        assert!(exe_command_line(Path::new("C:\\a\"b.exe"), &[]).is_err());
        assert!(msi_command_line("", Path::new(r"C:\p.msi"), Path::new(r"C:\l"), &[]).is_err());
    }
}
