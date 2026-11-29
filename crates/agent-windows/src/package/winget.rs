//! winget en `SYSTEM` (décision D5, `docs/adr/0005-gestionnaire-de-paquets-windows.md`).
//!
//! winget est une application empaquetée (MSIX) qui n'est pas enregistrée pour le compte `SYSTEM` :
//! lancé tel quel par le service, `winget.exe` sort en `0xC0000135` (DLL introuvable). L'agent le
//! localise donc lui-même dans `C:\Program Files\WindowsApps` :
//! - `Microsoft.DesktopAppInstaller_<version>_<arch>__8wekyb3d8bbwe\winget.exe`, version la plus
//!   haute de l'architecture du poste ;
//! - ses dépendances de framework de la même architecture (`Microsoft.VCLibs.140.00.UWPDesktop`,
//!   `Microsoft.VCLibs.140.00`, `Microsoft.UI.Xaml.2.<n>`), placées **en tête du `PATH`** du
//!   processus winget, comme dans le test réel de l'ADR.
//!
//! Poste sans App Installer (Windows Server, LTSC, App Installer retiré) : erreur explicite
//! « winget absent », jamais un code `0xC0000135`.

use std::path::{Path, PathBuf};

use rmm_protocol::handshake::Arch;

use super::PackageError;
use crate::exec::CommandLine;
use crate::package::command::quote_arg;

/// Éditeur des paquets Microsoft du Store (suffixe des dossiers de `WindowsApps`).
pub const PUBLISHER_ID: &str = "8wekyb3d8bbwe";
/// Paquet qui porte `winget.exe`.
pub const APP_INSTALLER: &str = "Microsoft.DesktopAppInstaller";
/// Dépendances de framework de winget, nom exact.
pub const FRAMEWORKS: [&str; 2] = [
    "Microsoft.VCLibs.140.00.UWPDesktop",
    "Microsoft.VCLibs.140.00",
];
/// Dépendance de framework de winget, par préfixe (`Microsoft.UI.Xaml.2.8`, `2.7`…).
pub const UI_XAML_PREFIX: &str = "Microsoft.UI.Xaml.2.";
/// Nom affiché de la dépendance `UI.Xaml`.
const UI_XAML_LABEL: &str = "Microsoft.UI.Xaml.2.x";
/// Exécutable de winget dans le dossier d'App Installer.
pub const EXECUTABLE: &str = "winget.exe";
/// Code de sortie d'un processus dont une DLL est introuvable (`STATUS_DLL_NOT_FOUND`).
pub const STATUS_DLL_NOT_FOUND: u32 = 0xC000_0135;
/// Longueur maximale d'un identifiant ou d'une version winget.
const MAX_TOKEN_LEN: usize = 256;

/// Architecture des paquets MSIX, telle qu'elle figure dans le nom des dossiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageArch {
    X64,
    Arm64,
}

impl PackageArch {
    pub fn for_arch(arch: Arch) -> Self {
        match arch {
            Arch::X86_64 => Self::X64,
            Arch::Aarch64 => Self::Arm64,
        }
    }

    pub fn token(self) -> &'static str {
        match self {
            Self::X64 => "x64",
            Self::Arm64 => "arm64",
        }
    }
}

/// winget trouvé sur le poste.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WingetInstall {
    pub executable: PathBuf,
    /// Version d'App Installer (nom du dossier).
    pub version: String,
    /// Dossiers à placer en tête du `PATH` : dépendances de framework, puis App Installer.
    pub search_path: Vec<PathBuf>,
    /// Dépendances de framework introuvables (winget risque alors `0xC0000135`).
    pub missing: Vec<&'static str>,
}

/// winget inutilisable sur ce poste.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WingetError {
    #[error(
        "winget absent : App Installer ({APP_INSTALLER}, {arch}) introuvable dans {root} ; seul le \
         dépôt du serveur (MSI, EXE) est utilisable sur ce poste"
    )]
    Absent { root: String, arch: &'static str },
    #[error("winget absent : {root} illisible ({detail})")]
    Unreadable { root: String, detail: String },
    #[error("winget absent : {EXECUTABLE} manquant dans {dir}")]
    MissingExecutable { dir: String },
}

/// Dossier de `WindowsApps` décomposé : `<nom>_<version>_<arch>_<ressource>_<éditeur>`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Folder<'a> {
    name: &'a str,
    package: &'a str,
    version: Vec<u64>,
    version_text: &'a str,
    arch: &'a str,
    resource: &'a str,
    publisher: &'a str,
}

fn parse_folder(name: &str) -> Option<Folder<'_>> {
    let mut parts = name.rsplitn(4, '_');
    let publisher = parts.next()?;
    let resource = parts.next()?;
    let arch = parts.next()?;
    let (package, version_text) = parts.next()?.rsplit_once('_')?;
    let version = parse_version(version_text)?;
    Some(Folder {
        name,
        package,
        version,
        version_text,
        arch,
        resource,
        publisher,
    })
}

/// `1.29.379.0` → `[1, 29, 379, 0]` (de 1 à 4 nombres).
fn parse_version(text: &str) -> Option<Vec<u64>> {
    let numbers = text
        .split('.')
        .map(|part| part.parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()?;
    (1..=4).contains(&numbers.len()).then_some(numbers)
}

/// Dossiers retenus parmi le contenu de `WindowsApps`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// Dossier d'App Installer.
    pub app: String,
    pub version: String,
    /// Dossiers des dépendances de framework trouvées.
    pub frameworks: Vec<String>,
    pub missing: Vec<&'static str>,
}

/// Choisit, parmi les noms de dossiers de `WindowsApps`, App Installer et ses dépendances de
/// l'architecture `arch` (version la plus haute de chacun). `None` : App Installer absent.
pub fn select(names: &[String], arch: PackageArch) -> Option<Selection> {
    let folders: Vec<Folder<'_>> = names
        .iter()
        .filter_map(|name| parse_folder(name))
        .filter(|folder| {
            folder.publisher == PUBLISHER_ID
                && folder.resource.is_empty()
                && folder.arch == arch.token()
        })
        .collect();
    let newest = |package: &str| {
        folders
            .iter()
            .filter(|folder| folder.package == package)
            .max_by(|a, b| a.version.cmp(&b.version))
    };
    let app = newest(APP_INSTALLER)?;
    let mut frameworks = Vec::new();
    let mut missing = Vec::new();
    for framework in FRAMEWORKS {
        match newest(framework) {
            Some(folder) => frameworks.push(folder.name.to_owned()),
            None => missing.push(framework),
        }
    }
    let xaml = folders
        .iter()
        .filter_map(|folder| {
            let minor = folder.package.strip_prefix(UI_XAML_PREFIX)?;
            Some((minor.parse::<u64>().ok()?, folder))
        })
        .max_by(|(minor_a, a), (minor_b, b)| (minor_a, &a.version).cmp(&(minor_b, &b.version)));
    match xaml {
        Some((_, folder)) => frameworks.push(folder.name.to_owned()),
        None => missing.push(UI_XAML_LABEL),
    }
    Some(Selection {
        app: app.name.to_owned(),
        version: app.version_text.to_owned(),
        frameworks,
        missing,
    })
}

/// Localise winget sous `root` (`C:\Program Files\WindowsApps`).
pub fn locate(root: &Path, arch: PackageArch) -> Result<WingetInstall, WingetError> {
    let root_text = root.display().to_string();
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(WingetError::Absent {
                root: root_text,
                arch: arch.token(),
            });
        }
        Err(error) => {
            return Err(WingetError::Unreadable {
                root: root_text,
                detail: error.to_string(),
            });
        }
    };
    let names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    let selection = select(&names, arch).ok_or_else(|| WingetError::Absent {
        root: root_text,
        arch: arch.token(),
    })?;
    let app_dir = root.join(&selection.app);
    let executable = app_dir.join(EXECUTABLE);
    if !executable.is_file() {
        return Err(WingetError::MissingExecutable {
            dir: app_dir.display().to_string(),
        });
    }
    let mut search_path: Vec<PathBuf> = selection
        .frameworks
        .iter()
        .map(|name| root.join(name))
        .collect();
    search_path.push(app_dir);
    Ok(WingetInstall {
        executable,
        version: selection.version,
        search_path,
        missing: selection.missing,
    })
}

/// Identifiant ou version winget : un seul argument, sans espace, guillemet, contrôle ni tiret
/// initial (il deviendrait une option).
pub fn validate_token(token: &str) -> Result<(), PackageError> {
    let valid = !token.is_empty()
        && token.len() <= MAX_TOKEN_LEN
        && !token.starts_with('-')
        && !token
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '"');
    if valid {
        Ok(())
    } else {
        Err(PackageError::InvalidWingetToken(token.to_owned()))
    }
}

/// Source winget par défaut : le dépôt communautaire `winget` (ADR 0005, défaut X1). Sans
/// `--source`, winget interroge toutes ses sources et refuse de choisir dès que l'une d'elles est en
/// erreur (`0x8A15005E` quand la source `msstore` échoue sur son certificat, App Installer 1.21).
pub const DEFAULT_SOURCE: &str = "winget";

/// Options de `winget install` qui prennent une valeur dans l'argument suivant (`winget install
/// --help`, App Installer 1.2x), hors `--source`/`-s`. La valeur qui les suit n'est jamais une option :
/// `--override -s` passe `-s` à l'installeur, il ne choisit pas de source.
const VALUE_OPTIONS: [&str; 30] = [
    "-q",
    "--query",
    "-m",
    "--manifest",
    "--id",
    "--name",
    "--moniker",
    "-v",
    "--version",
    "--scope",
    "-a",
    "--architecture",
    "--installer-type",
    "-o",
    "--log",
    "--custom",
    "--override",
    "-l",
    "--location",
    "--locale",
    "--header",
    "--authentication-mode",
    "--authentication-account",
    "-r",
    "--rename",
    "--dependency-source",
    "--proxy",
    "--tag",
    "--cmd",
    "--command",
];

/// Les arguments de l'installeur précisent-ils déjà une source (`--source`, `-s`, `--source=…`) ?
/// Seulement en position d'option : la valeur d'une option à valeur ([`VALUE_OPTIONS`]) est sautée.
fn args_name_source(args: &[String]) -> bool {
    let mut tokens = args.iter();
    while let Some(arg) = tokens.next() {
        if arg == "--source" || arg == "-s" || arg.starts_with("--source=") {
            return true;
        }
        if VALUE_OPTIONS.contains(&arg.as_str()) {
            // Valeur de l'option, quelle qu'elle soit.
            tokens.next();
        }
    }
    false
}

/// `winget install --id <id> --exact [--source <source>] --scope machine --silent
/// --accept-source-agreements --accept-package-agreements --disable-interactivity [--version <v>]
/// [args…]`.
///
/// Source : celle du paquet (ex. `msstore`), sinon [`DEFAULT_SOURCE`] ; aucune quand `args` en
/// précise déjà une (contournement `install_args: ["--source", "winget"]` des versions créées avant
/// le correctif), pour ne pas la passer deux fois.
pub fn command_line(
    winget: &WingetInstall,
    id: &str,
    version: Option<&str>,
    source: Option<&str>,
    args: &[String],
) -> Result<CommandLine, PackageError> {
    validate_token(id)?;
    if let Some(version) = version {
        validate_token(version)?;
    }
    if let Some(source) = source {
        validate_token(source)?;
    }
    let application = winget.executable.display().to_string();
    super::command::check_path(&application)?;
    let mut line = format!("\"{application}\" install --id {id} --exact");
    if !args_name_source(args) {
        line.push_str(" --source ");
        line.push_str(source.unwrap_or(DEFAULT_SOURCE));
    }
    line.push_str(
        " --scope machine --silent --accept-source-agreements --accept-package-agreements \
         --disable-interactivity",
    );
    if let Some(version) = version {
        line.push_str(" --version ");
        line.push_str(version);
    }
    for arg in args {
        line.push(' ');
        line.push_str(&quote_arg(arg));
    }
    Ok(CommandLine {
        application,
        command_line: line,
    })
}

/// Bloc d'environnement Unicode du processus winget : celui du service, avec `search_path` en tête
/// du `PATH`. Variables triées sans tenir compte de la casse, comme l'exige Windows ; chaque
/// `nom=valeur` terminée par un zéro, le bloc par un second zéro.
pub fn environment_block(vars: Vec<(String, String)>, search_path: &[PathBuf]) -> Vec<u16> {
    let prefix: Vec<String> = search_path
        .iter()
        .map(|dir| dir.display().to_string())
        .collect();
    let prefix = prefix.join(";");
    let mut vars: Vec<(String, String)> = vars
        .into_iter()
        .filter(|(name, _)| !name.is_empty() && !name.contains('\0'))
        .collect();
    match vars
        .iter_mut()
        .find(|(name, _)| name.eq_ignore_ascii_case("path"))
    {
        Some((_, value)) if !value.is_empty() => *value = format!("{prefix};{value}"),
        Some((_, value)) => *value = prefix,
        None => vars.push(("Path".to_owned(), prefix)),
    }
    vars.sort_by_key(|(name, _)| name.to_uppercase());
    let mut block = Vec::new();
    for (name, value) in vars {
        block.extend(name.encode_utf16());
        block.push(u16::from(b'='));
        block.extend(value.encode_utf16().filter(|unit| *unit != 0));
        block.push(0);
    }
    block.push(0);
    block
}

/// Raison rendue quand winget sort en `0xC0000135` malgré la préparation du `PATH`.
pub fn dll_not_found_reason(winget: &WingetInstall) -> String {
    let mut reason = format!(
        "winget {} inutilisable en SYSTEM : DLL introuvable (0xC0000135)",
        winget.version
    );
    if !winget.missing.is_empty() {
        reason.push_str(" ; dépendances absentes : ");
        reason.push_str(&winget.missing.join(", "));
    }
    reason
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    /// Contenu de `WindowsApps` relevé sur la VM ARM64 de l'ADR 0005, complété de versions
    /// concurrentes, d'autres architectures et de dossiers de ressources.
    fn windows_apps() -> Vec<String> {
        names(&[
            "Microsoft.DesktopAppInstaller_1.29.379.0_arm64__8wekyb3d8bbwe",
            "Microsoft.DesktopAppInstaller_1.9.2.0_arm64__8wekyb3d8bbwe",
            "Microsoft.DesktopAppInstaller_1.30.1.0_x64__8wekyb3d8bbwe",
            "Microsoft.DesktopAppInstaller_1.29.379.0_neutral_~_8wekyb3d8bbwe",
            "Microsoft.DesktopAppInstaller_1.29.379.0_neutral_split.scale-100_8wekyb3d8bbwe",
            "Microsoft.VCLibs.140.00.UWPDesktop_14.0.33728.0_arm64__8wekyb3d8bbwe",
            "Microsoft.VCLibs.140.00.UWPDesktop_14.0.33728.0_x64__8wekyb3d8bbwe",
            "Microsoft.VCLibs.140.00_14.0.33519.0_arm64__8wekyb3d8bbwe",
            "Microsoft.VCLibs.140.00_14.0.30035.0_arm64__8wekyb3d8bbwe",
            "Microsoft.UI.Xaml.2.7_7.2208.15002.0_arm64__8wekyb3d8bbwe",
            "Microsoft.UI.Xaml.2.8_8.2310.30001.0_arm64__8wekyb3d8bbwe",
            "Microsoft.UI.Xaml.2.8_8.2310.30001.0_x64__8wekyb3d8bbwe",
            "Microsoft.UI.Xaml.2.10_8.1.0.0_arm64__autreediteur",
            "Microsoft.WindowsStore_22410.1401.4.0_arm64__8wekyb3d8bbwe",
            "Deleted",
            "MutableBackup",
        ])
    }

    #[test]
    fn winget_et_ses_dependances_de_la_bonne_architecture_sont_choisis() {
        let selection = select(&windows_apps(), PackageArch::Arm64).expect("winget présent");
        assert_eq!(
            selection.app, "Microsoft.DesktopAppInstaller_1.29.379.0_arm64__8wekyb3d8bbwe",
            "1.29 > 1.9 en comparaison numérique"
        );
        assert_eq!(selection.version, "1.29.379.0");
        assert_eq!(
            selection.frameworks,
            names(&[
                "Microsoft.VCLibs.140.00.UWPDesktop_14.0.33728.0_arm64__8wekyb3d8bbwe",
                "Microsoft.VCLibs.140.00_14.0.33519.0_arm64__8wekyb3d8bbwe",
                "Microsoft.UI.Xaml.2.8_8.2310.30001.0_arm64__8wekyb3d8bbwe",
            ])
        );
        assert!(selection.missing.is_empty());
    }

    #[test]
    fn une_dependance_absente_est_nommee() {
        let selection = select(&windows_apps(), PackageArch::X64).expect("winget présent");
        assert_eq!(selection.version, "1.30.1.0");
        assert_eq!(selection.missing, vec!["Microsoft.VCLibs.140.00"]);
        assert_eq!(selection.frameworks.len(), 2);
    }

    #[test]
    fn sans_app_installer_de_l_architecture_winget_est_absent() {
        let only_other_arch = names(&[
            "Microsoft.DesktopAppInstaller_1.29.379.0_x64__8wekyb3d8bbwe",
            "Microsoft.DesktopAppInstaller_1.29.379.0_neutral_~_8wekyb3d8bbwe",
        ]);
        assert_eq!(select(&only_other_arch, PackageArch::Arm64), None);
        assert_eq!(select(&[], PackageArch::X64), None);
    }

    #[test]
    fn les_noms_de_dossiers_sont_lus_par_la_droite() {
        let folder =
            parse_folder("Microsoft.VCLibs.140.00_14.0.33519.0_arm64__8wekyb3d8bbwe").expect("nom");
        assert_eq!(folder.package, "Microsoft.VCLibs.140.00");
        assert_eq!(folder.version, vec![14, 0, 33519, 0]);
        assert_eq!(folder.arch, "arm64");
        assert_eq!(folder.resource, "");
        assert_eq!(folder.publisher, PUBLISHER_ID);
        assert_eq!(parse_folder("Deleted"), None);
        assert_eq!(parse_folder("A_1.x_x64__p"), None);
        assert_eq!(parse_version("1.2.3.4.5"), None);
    }

    #[test]
    fn winget_est_localise_dans_un_vrai_repertoire() {
        let root = tempfile::tempdir().expect("répertoire");
        for name in windows_apps() {
            std::fs::create_dir(root.path().join(&name)).expect("dossier");
        }
        let app = root
            .path()
            .join("Microsoft.DesktopAppInstaller_1.29.379.0_arm64__8wekyb3d8bbwe");
        let error = locate(root.path(), PackageArch::Arm64).expect_err("exécutable manquant");
        assert!(matches!(error, WingetError::MissingExecutable { .. }));

        std::fs::write(app.join(EXECUTABLE), b"MZ").expect("winget.exe");
        let winget = locate(root.path(), PackageArch::Arm64).expect("winget");
        assert_eq!(winget.executable, app.join(EXECUTABLE));
        assert_eq!(winget.search_path.len(), 4);
        assert_eq!(winget.search_path.last(), Some(&app));

        let missing = root.path().join("absent");
        let error = locate(&missing, PackageArch::Arm64).expect_err("absent");
        assert!(error.to_string().starts_with("winget absent"), "{error}");
    }

    fn install() -> WingetInstall {
        WingetInstall {
            executable: PathBuf::from(
                r"C:\Program Files\WindowsApps\Microsoft.DesktopAppInstaller_1.29.379.0_arm64__8wekyb3d8bbwe\winget.exe",
            ),
            version: "1.29.379.0".into(),
            search_path: vec![
                PathBuf::from(r"C:\WA\VCLibs.UWPDesktop"),
                PathBuf::from(r"C:\WA\VCLibs"),
                PathBuf::from(r"C:\WA\App"),
            ],
            missing: vec![],
        }
    }

    #[test]
    fn la_ligne_de_commande_est_celle_de_l_adr() {
        let line = command_line(&install(), "7zip.7zip", None, None, &[]).expect("ligne");
        assert_eq!(line.application, install().executable.display().to_string());
        assert_eq!(
            line.command_line,
            format!(
                "\"{}\" install --id 7zip.7zip --exact --source winget --scope machine --silent \
                 --accept-source-agreements --accept-package-agreements --disable-interactivity",
                line.application
            )
        );
        let line = command_line(
            &install(),
            "Mozilla.Firefox",
            Some("128.0.3"),
            None,
            &["--override".into(), "/S /D=C:\\Firefox".into()],
        )
        .expect("ligne");
        assert!(
            line.command_line
                .ends_with(" --version 128.0.3 --override \"/S /D=C:\\Firefox\""),
            "{}",
            line.command_line
        );
    }

    #[test]
    fn un_identifiant_qui_injecterait_une_option_est_refuse() {
        for bad in ["", "7zip.7zip --source x", "--force", "a\"b", "a\nb"] {
            assert!(
                command_line(&install(), bad, None, None, &[]).is_err(),
                "{bad:?}"
            );
            assert!(
                command_line(&install(), "7zip.7zip", Some(bad), None, &[]).is_err(),
                "{bad:?}"
            );
            assert!(
                command_line(&install(), "7zip.7zip", None, Some(bad), &[]).is_err(),
                "{bad:?}"
            );
        }
    }

    /// Occurrences de `--source` (ou `-s`) dans une ligne de commande.
    fn source_options(line: &str) -> usize {
        line.split(' ')
            .filter(|token| *token == "--source" || *token == "-s")
            .count()
    }

    #[test]
    fn sans_source_precisee_winget_est_la_source() {
        let line = command_line(&install(), "Notepad++.Notepad++", None, None, &[]).expect("ligne");
        assert!(
            line.command_line
                .contains(" --id Notepad++.Notepad++ --exact --source winget --scope machine "),
            "{}",
            line.command_line
        );
        assert_eq!(source_options(&line.command_line), 1);
    }

    #[test]
    fn la_source_du_paquet_remplace_winget() {
        let line =
            command_line(&install(), "9NBLGGH4NNS1", None, Some("msstore"), &[]).expect("ligne");
        assert!(
            line.command_line.contains(" --exact --source msstore "),
            "{}",
            line.command_line
        );
        assert!(!line.command_line.contains("--source winget"));
        assert_eq!(source_options(&line.command_line), 1);
    }

    #[test]
    fn une_source_deja_dans_les_arguments_n_est_pas_doublee() {
        for args in [
            vec!["--source".to_owned(), "winget".to_owned()],
            vec!["-s".to_owned(), "msstore".to_owned()],
            vec!["--source=winget".to_owned()],
        ] {
            for source in [None, Some("msstore")] {
                let line = command_line(&install(), "Notepad++.Notepad++", None, source, &args)
                    .expect("ligne");
                let explicit = usize::from(!args[0].starts_with("--source="));
                assert_eq!(
                    source_options(&line.command_line),
                    explicit,
                    "{}",
                    line.command_line
                );
                assert!(
                    line.command_line.ends_with(&format!(" {}", args.join(" "))),
                    "{}",
                    line.command_line
                );
            }
        }
    }

    #[test]
    fn la_valeur_d_une_option_n_est_pas_prise_pour_une_source() {
        for args in [
            vec!["--override".to_owned(), "-s".to_owned()],
            vec!["--custom".to_owned(), "--source".to_owned()],
            vec!["-l".to_owned(), "--source=msstore".to_owned()],
        ] {
            let line = command_line(&install(), "7zip.7zip", None, None, &args).expect("ligne");
            assert!(
                line.command_line
                    .contains(" --exact --source winget --scope machine "),
                "{}",
                line.command_line
            );
            assert!(
                line.command_line.ends_with(&format!(" {}", args.join(" "))),
                "{}",
                line.command_line
            );
        }
        assert!(!args_name_source(&["--override".into(), "-s".into()]));
        assert!(args_name_source(&["-s".into(), "msstore".into()]));
        assert!(args_name_source(&["--source=winget".into()]));
        assert!(args_name_source(&[
            "--override".into(),
            "/S".into(),
            "-s".into(),
            "msstore".into()
        ]));
    }

    #[test]
    fn le_path_de_winget_commence_par_ses_dependances() {
        let vars = vec![
            ("windir".to_owned(), r"C:\Windows".to_owned()),
            (
                "Path".to_owned(),
                r"C:\Windows\system32;C:\Windows".to_owned(),
            ),
            ("ALLUSERSPROFILE".to_owned(), r"C:\ProgramData".to_owned()),
        ];
        let block = environment_block(vars, &install().search_path);
        assert_eq!(block.last(), Some(&0));
        assert_eq!(block[block.len() - 2], 0, "bloc terminé par deux zéros");
        let text = String::from_utf16(&block[..block.len() - 1]).expect("utf-16");
        let entries: Vec<&str> = text.split('\0').filter(|e| !e.is_empty()).collect();
        assert_eq!(
            entries,
            vec![
                r"ALLUSERSPROFILE=C:\ProgramData",
                r"Path=C:\WA\VCLibs.UWPDesktop;C:\WA\VCLibs;C:\WA\App;C:\Windows\system32;C:\Windows",
                r"windir=C:\Windows",
            ]
        );
        let without_path = environment_block(vec![], &install().search_path);
        let text = String::from_utf16(&without_path).expect("utf-16");
        assert!(text.starts_with(r"Path=C:\WA\VCLibs.UWPDesktop;C:\WA\VCLibs;C:\WA\App"));
    }

    #[test]
    fn la_raison_d_un_echec_de_chargement_nomme_les_dependances_absentes() {
        let mut winget = install();
        winget.missing = vec!["Microsoft.UI.Xaml.2.x"];
        let reason = dll_not_found_reason(&winget);
        assert!(reason.contains("0xC0000135"));
        assert!(reason.contains("Microsoft.UI.Xaml.2.x"));
    }
}
