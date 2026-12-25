//! Règles lexicales des chemins du transfert de fichiers (ADR 0008).
//!
//! L'agent tourne en `SYSTEM` (ou `root`) : un chemin ambigu est refusé plutôt qu'interprété. Ces
//! règles sont de pure syntaxe, sans accès au disque, pour que le serveur puisse refuser un chemin
//! avant tout envoi et qu'elles soient testées sous Linux pour les deux familles de systèmes.
//! L'agent y ajoute ce qui demande le disque : canonisation, refus des liens (voir `rmm-agent`).
//!
//! Windows : seuls les chemins de lecteur `X:\…` sont admis, avec `\` comme séparateur. Refusés :
//! chemins réseau (`\\serveur\partage` : le compte machine s'authentifierait auprès d'un tiers),
//! espaces de noms de périphériques (`\\?\`, `\\.\`), flux de données alternatifs (`fichier:flux`),
//! noms réservés (`CON`, `NUL`, `COM1`…, même suivis d'une extension), composants terminés par un
//! point ou une espace (Windows les retire en silence : deux noms pour un même fichier).
//!
//! Unix : chemins absolus, `/` comme séparateur, sans composant vide, `.` ni `..`.

/// Longueur maximale d'un chemin, en octets UTF-8.
pub const MAX_PATH_BYTES: usize = 4096;
/// Longueur maximale d'un nom de fichier, en octets UTF-8.
pub const MAX_NAME_BYTES: usize = 255;

/// Famille de systèmes, qui fixe la syntaxe des chemins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathFlavor {
    Unix,
    Windows,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    #[error("chemin vide")]
    Empty,
    #[error("chemin ou nom trop long")]
    TooLong,
    #[error("chemin non absolu")]
    NotAbsolute,
    #[error("chemin réseau refusé")]
    Network,
    #[error("espace de noms de périphériques refusé")]
    DeviceNamespace,
    #[error("composant `.` ou `..` refusé")]
    DotComponent,
    #[error("composant vide (séparateur doublé ou final)")]
    EmptyComponent,
    #[error("caractère interdit dans un nom")]
    ForbiddenCharacter,
    #[error("nom terminé par un point ou une espace")]
    TrailingDotOrSpace,
    #[error("nom de périphérique réservé")]
    ReservedName,
}

/// Noms réservés de Windows, comparés sans casse, avec ou sans extension.
const WINDOWS_RESERVED: [&str; 30] = [
    "CON", "PRN", "AUX", "NUL", "COM0", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
    "COM8", "COM9", "LPT0", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    "COM¹", "COM²", "COM³", "LPT¹", "LPT²", "LPT³",
];
const WINDOWS_RESERVED_CONSOLE: [&str; 2] = ["CONIN$", "CONOUT$"];

impl PathFlavor {
    /// Famille du système pour lequel ce code est compilé.
    pub const fn native() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else {
            Self::Unix
        }
    }

    pub const fn separator(self) -> char {
        match self {
            Self::Unix => '/',
            Self::Windows => '\\',
        }
    }

    /// Vérifie un chemin absolu.
    pub fn check_absolute(self, path: &str) -> Result<(), PathError> {
        if path.is_empty() {
            return Err(PathError::Empty);
        }
        if path.len() > MAX_PATH_BYTES {
            return Err(PathError::TooLong);
        }
        match self {
            Self::Unix => {
                let rest = path.strip_prefix('/').ok_or(PathError::NotAbsolute)?;
                if rest.is_empty() {
                    return Ok(());
                }
                rest.split('/').try_for_each(|name| self.check_name(name))
            }
            Self::Windows => {
                let rest = windows_drive_rest(path)?;
                if rest.is_empty() {
                    return Ok(());
                }
                rest.split('\\').try_for_each(|name| self.check_name(name))
            }
        }
    }

    /// Vérifie un nom de fichier seul (un composant de chemin).
    pub fn check_name(self, name: &str) -> Result<(), PathError> {
        if name.is_empty() {
            return Err(PathError::EmptyComponent);
        }
        if name.len() > MAX_NAME_BYTES {
            return Err(PathError::TooLong);
        }
        if name == "." || name == ".." {
            return Err(PathError::DotComponent);
        }
        match self {
            Self::Unix => {
                if name.contains(['/', '\0']) {
                    return Err(PathError::ForbiddenCharacter);
                }
            }
            Self::Windows => {
                let forbidden = |c: char| c < ' ' || "<>:\"/\\|?*".contains(c);
                if name.chars().any(forbidden) {
                    return Err(PathError::ForbiddenCharacter);
                }
                if name.ends_with(['.', ' ']) {
                    return Err(PathError::TrailingDotOrSpace);
                }
                let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
                let reserved = WINDOWS_RESERVED
                    .iter()
                    .any(|reserved| stem.eq_ignore_ascii_case(reserved))
                    || WINDOWS_RESERVED_CONSOLE
                        .iter()
                        .any(|reserved| name.eq_ignore_ascii_case(reserved));
                if reserved {
                    return Err(PathError::ReservedName);
                }
            }
        }
        Ok(())
    }

    /// Le chemin (déjà vérifié) est-il une racine (`/`, `C:\`) ?
    pub fn is_root(self, path: &str) -> bool {
        match self {
            Self::Unix => path == "/",
            Self::Windows => path.len() == 3 && windows_drive_rest(path).is_ok(),
        }
    }

    /// Sépare un chemin absolu (déjà vérifié) en répertoire parent et nom. `None` pour une racine.
    pub fn split(self, path: &str) -> Option<(&str, &str)> {
        if self.is_root(path) {
            return None;
        }
        let index = path.rfind(self.separator())?;
        let name = &path[index + 1..];
        let parent = match self {
            Self::Unix if index == 0 => "/",
            Self::Windows if index == 2 => &path[..3],
            Self::Unix | Self::Windows => &path[..index],
        };
        Some((parent, name))
    }

    /// Ajoute un nom (déjà vérifié) à un répertoire absolu.
    pub fn join(self, directory: &str, name: &str) -> String {
        let separator = self.separator();
        if directory.ends_with(separator) {
            format!("{directory}{name}")
        } else {
            format!("{directory}{separator}{name}")
        }
    }

    /// Deux chemins désignent-ils le même emplacement, à la casse près sous Windows ?
    pub fn same(self, left: &str, right: &str) -> bool {
        match self {
            Self::Unix => left == right,
            Self::Windows => left.to_lowercase() == right.to_lowercase(),
        }
    }

    /// Forme affichable d'un chemin canonique rendu par le système : sous Windows, retire le
    /// préfixe `\\?\` d'un chemin de lecteur, et refuse un chemin réseau ou un volume sans lettre.
    pub fn from_canonical(self, raw: &str) -> Result<String, PathError> {
        let display = match self {
            Self::Unix => raw,
            Self::Windows => match raw.strip_prefix(r"\\?\") {
                // `get` et non `rest[..4]` : dans `C:\École`, l'octet 4 est au milieu du « É », et
                // la découpe paniquerait.
                Some(rest)
                    if rest
                        .get(..4)
                        .is_some_and(|head| head.eq_ignore_ascii_case(r"UNC\")) =>
                {
                    return Err(PathError::Network);
                }
                Some(rest) => rest,
                None => raw,
            },
        };
        self.check_absolute(display)?;
        Ok(display.to_owned())
    }
}

/// `X:\reste` → `reste` ; refuse tout ce qui n'est pas un chemin de lecteur.
fn windows_drive_rest(path: &str) -> Result<&str, PathError> {
    if path.starts_with(r"\\?\") || path.starts_with(r"\\.\") || path.starts_with(r"\??\") {
        return Err(PathError::DeviceNamespace);
    }
    if path.starts_with(r"\\") || path.starts_with("//") {
        return Err(PathError::Network);
    }
    let bytes = path.as_bytes();
    let drive =
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    if !drive {
        return Err(PathError::NotAbsolute);
    }
    let rest = &path[3..];
    if rest.ends_with('\\') {
        return Err(PathError::EmptyComponent);
    }
    Ok(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNIX: PathFlavor = PathFlavor::Unix;
    const WINDOWS: PathFlavor = PathFlavor::Windows;

    #[test]
    fn les_chemins_unix_admis() {
        for path in [
            "/",
            "/tmp",
            "/home/marie/Bureau/rapport final.pdf",
            "/a/.cache/b",
        ] {
            assert_eq!(UNIX.check_absolute(path), Ok(()), "{path}");
        }
    }

    #[test]
    fn les_chemins_unix_refuses() {
        let cases = [
            ("", PathError::Empty),
            ("tmp/a", PathError::NotAbsolute),
            ("/tmp/../etc/shadow", PathError::DotComponent),
            ("/tmp/./a", PathError::DotComponent),
            ("/tmp//a", PathError::EmptyComponent),
            ("/tmp/", PathError::EmptyComponent),
            ("/tmp/a\0b", PathError::ForbiddenCharacter),
        ];
        for (path, error) in cases {
            assert_eq!(UNIX.check_absolute(path), Err(error), "{path:?}");
        }
        let long = format!("/{}", "a".repeat(MAX_NAME_BYTES + 1));
        assert_eq!(UNIX.check_absolute(&long), Err(PathError::TooLong));
        let deep = "/a".repeat(MAX_PATH_BYTES);
        assert_eq!(UNIX.check_absolute(&deep), Err(PathError::TooLong));
    }

    #[test]
    fn les_chemins_windows_admis() {
        for path in [
            r"C:\",
            r"c:\Users",
            r"D:\Données\rapport final.pdf",
            r"C:\Program Files (x86)\App\app.exe",
            r"C:\Users\marie\.ssh\config",
            r"C:\a\console.log",
            r"C:\a\CONFIG",
        ] {
            assert_eq!(WINDOWS.check_absolute(path), Ok(()), "{path}");
        }
    }

    #[test]
    fn les_chemins_windows_refuses() {
        let cases = [
            ("", PathError::Empty),
            (r"\\serveur\partage\a.txt", PathError::Network),
            ("//serveur/partage/a.txt", PathError::Network),
            (r"\\?\C:\Windows", PathError::DeviceNamespace),
            (r"\\.\PhysicalDrive0", PathError::DeviceNamespace),
            (r"\??\C:\Windows", PathError::DeviceNamespace),
            (r"C:Windows", PathError::NotAbsolute),
            (r"\Windows", PathError::NotAbsolute),
            ("C:/Windows", PathError::NotAbsolute),
            (r"C:\Windows/System32", PathError::ForbiddenCharacter),
            (r"C:\a\b.txt:flux", PathError::ForbiddenCharacter),
            (r"C:\a\b.txt::$DATA", PathError::ForbiddenCharacter),
            (r"C:\a\..\Windows", PathError::DotComponent),
            (r"C:\a\\b", PathError::EmptyComponent),
            (r"C:\a\", PathError::EmptyComponent),
            (r"C:\a\b.", PathError::TrailingDotOrSpace),
            (r"C:\a\b ", PathError::TrailingDotOrSpace),
            (r"C:\a\NUL", PathError::ReservedName),
            (r"C:\a\nul.txt", PathError::ReservedName),
            (r"C:\a\Com1.log", PathError::ReservedName),
            (r"C:\a\LPT9", PathError::ReservedName),
            (r"C:\a\com².txt", PathError::ReservedName),
            (r"C:\a\CONOUT$", PathError::ReservedName),
            (r"C:\a\con .txt", PathError::ReservedName),
            (r"C:\a\b?c", PathError::ForbiddenCharacter),
            ("C:\\a\\b\u{1}", PathError::ForbiddenCharacter),
        ];
        for (path, error) in cases {
            assert_eq!(WINDOWS.check_absolute(path), Err(error), "{path:?}");
        }
    }

    #[test]
    fn separer_et_joindre() {
        assert_eq!(UNIX.split("/"), None);
        assert_eq!(UNIX.split("/tmp"), Some(("/", "tmp")));
        assert_eq!(UNIX.split("/tmp/a.txt"), Some(("/tmp", "a.txt")));
        assert_eq!(UNIX.join("/", "tmp"), "/tmp");
        assert_eq!(UNIX.join("/tmp", "a.txt"), "/tmp/a.txt");

        assert_eq!(WINDOWS.split(r"C:\"), None);
        assert_eq!(WINDOWS.split(r"C:\Users"), Some((r"C:\", "Users")));
        assert_eq!(
            WINDOWS.split(r"C:\Users\marie"),
            Some((r"C:\Users", "marie"))
        );
        assert_eq!(WINDOWS.join(r"C:\", "Users"), r"C:\Users");
        assert_eq!(WINDOWS.join(r"C:\Users", "marie"), r"C:\Users\marie");
        assert!(WINDOWS.is_root(r"D:\"));
        assert!(!WINDOWS.is_root(r"D:\x"));
    }

    #[test]
    fn la_comparaison_suit_la_casse_du_systeme() {
        assert!(WINDOWS.same(r"C:\Users\Marie", r"c:\users\MARIE"));
        assert!(!WINDOWS.same(r"C:\Users\Marie", r"C:\Users\Marie2"));
        assert!(!UNIX.same("/home/Marie", "/home/marie"));
        assert!(UNIX.same("/home/marie", "/home/marie"));
    }

    #[test]
    fn la_forme_canonique_de_windows_perd_son_prefixe() {
        assert_eq!(
            WINDOWS.from_canonical(r"\\?\C:\Users\marie"),
            Ok(r"C:\Users\marie".to_owned())
        );
        assert_eq!(WINDOWS.from_canonical(r"\\?\C:\"), Ok(r"C:\".to_owned()));
        assert_eq!(
            WINDOWS.from_canonical(r"\\?\UNC\serveur\partage"),
            Err(PathError::Network)
        );
        assert_eq!(
            WINDOWS.from_canonical(r"\\?\Volume{0123}\x"),
            Err(PathError::NotAbsolute)
        );
        // Caractère de plusieurs octets à cheval sur la fin du préfixe comparé à `UNC\` (#73).
        for path in [r"C:\École", r"C:\文書\x", r"C:\😀"] {
            assert_eq!(
                WINDOWS.from_canonical(&format!(r"\\?\{path}")),
                Ok(path.to_owned())
            );
        }
        assert_eq!(
            WINDOWS.from_canonical(r"\\?\UNé"),
            Err(PathError::NotAbsolute)
        );
        assert_eq!(
            UNIX.from_canonical("/private/tmp"),
            Ok("/private/tmp".to_owned())
        );
    }
}
