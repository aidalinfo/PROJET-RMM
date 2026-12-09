//! DLL système **facultatives**, chargées à la demande (issue #44).
//!
//! Une fonction appelée par le crate `windows` devient une entrée de la table d'imports du binaire :
//! si sa DLL manque, le chargeur de Windows refuse de lancer le processus avant même `main`
//! (`STATUS_DLL_NOT_FOUND`, 0xC0000135). Deux DLL utilisées par le bureau distant manquent sur
//! certaines éditions de Windows :
//!
//! - `sas.dll` (`SendSAS`, Ctrl+Alt+Suppr à distance) : absente de Windows Server Core, aucune
//!   fonctionnalité ne l'apporte ;
//! - `mfplat.dll` (Media Foundation, encodeur H.264) : absente de Server Core sans la fonctionnalité
//!   `Server-Media-Foundation` et de Windows N sans le Media Feature Pack.
//!
//! Leurs fonctions ne sont donc **jamais** appelées par le crate `windows` : elles sont résolues ici
//! (`LoadLibraryExW` limité à System32, puis `GetProcAddress`), et leur absence devient un repli
//! (tuiles JPEG, Ctrl+Alt+Suppr indisponible) au lieu d'un agent qui ne démarre pas. La chaîne de
//! construction refuse tout binaire qui importerait une DLL hors de la liste de celles présentes sur
//! Server Core (`build/agent-windows/check-imports.sh`).

/// DLL chargées à la demande : jamais dans la table d'imports du binaire.
pub const OPTIONAL_DLLS: [&str; 2] = [SAS_DLL, MEDIA_FOUNDATION_DLL];

/// `SendSAS`.
pub const SAS_DLL: &str = "sas.dll";

/// `MFStartup`, `MFTEnumEx`, `MFCreateMediaType`, `MFCreateMemoryBuffer`, `MFCreateSample`.
pub const MEDIA_FOUNDATION_DLL: &str = "mfplat.dll";

#[cfg(windows)]
pub(crate) use native::{RawProc, SystemLibrary};

#[cfg(windows)]
mod native {
    use std::ffi::CStr;

    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    use windows::core::{PCSTR, PCWSTR};

    use crate::SystemError;
    use crate::wide::to_wide;

    /// Adresse brute rendue par `GetProcAddress`, à convertir vers la signature exacte de la
    /// fonction (`std::mem::transmute`) par l'appelant.
    pub(crate) type RawProc = unsafe extern "system" fn() -> isize;

    /// DLL de System32 chargée pour toute la vie du processus.
    pub(crate) struct SystemLibrary {
        name: &'static str,
        module: HMODULE,
    }

    impl SystemLibrary {
        /// Charge `name` depuis System32 **seulement** (jamais depuis le dossier de l'agent, le
        /// dossier courant ni le `PATH` : pas de DLL substituée). Le module n'est jamais libéré :
        /// les adresses résolues restent valides tant que le processus vit.
        pub(crate) fn load(name: &'static str) -> Result<Self, SystemError> {
            let wide = to_wide(name);
            // SAFETY : chaîne UTF-16 terminée par un zéro, vivante pendant l'appel ; aucun fichier
            // ouvert passé (`None`).
            let module = unsafe {
                LoadLibraryExW(PCWSTR(wide.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
            }
            .map_err(|error| SystemError::from_windows("LoadLibraryExW", &error))?;
            Ok(Self { name, module })
        }

        /// Nom de la DLL, pour les journaux.
        pub(crate) fn name(&self) -> &'static str {
            self.name
        }

        /// Adresse de la fonction exportée `symbol`.
        pub(crate) fn symbol(&self, symbol: &'static CStr) -> Result<RawProc, SystemError> {
            // SAFETY : module chargé et jamais libéré ; nom ASCII terminé par un zéro (`CStr`).
            unsafe { GetProcAddress(self.module, PCSTR(symbol.as_ptr().cast())) }
                .ok_or_else(|| SystemError::last("GetProcAddress"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sources qui touchent aux DLL facultatives : aucune ne doit appeler leurs fonctions par le
    /// crate `windows` (import statique, l'agent ne démarrerait plus sur Server Core).
    const SOURCES: [(&str, &str); 2] = [
        (
            "desktop/native/service.rs",
            include_str!("desktop/native/service.rs"),
        ),
        (
            "desktop/native/encoder.rs",
            include_str!("desktop/native/encoder.rs"),
        ),
    ];

    /// Fonctions de `sas.dll` et `mfplat.dll` exposées par le crate `windows` et appelées par
    /// l'agent ; chacune doit passer par [`SystemLibrary`].
    const DYNAMIC_ONLY: [&str; 6] = [
        "SendSAS",
        "MFStartup",
        "MFTEnumEx",
        "MFCreateMediaType",
        "MFCreateMemoryBuffer",
        "MFCreateSample",
    ];

    /// Les `use windows::…` d'un fichier, réunis en un seul texte (les listes multi-lignes comprises).
    fn windows_imports(source: &str) -> String {
        let mut imports = String::new();
        let mut inside = false;
        for line in source.lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("use windows::") {
                inside = true;
            }
            if inside {
                imports.push_str(trimmed);
                imports.push('\n');
                if trimmed.ends_with(';') {
                    inside = false;
                }
            }
        }
        imports
    }

    fn mentions(text: &str, name: &str) -> bool {
        text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .any(|word| word == name)
    }

    #[test]
    fn optional_dll_functions_are_never_imported_from_the_windows_crate() {
        for (file, source) in SOURCES {
            let imports = windows_imports(source);
            for function in DYNAMIC_ONLY {
                assert!(
                    !mentions(&imports, function),
                    "{file} importe {function} par le crate `windows` : import statique de \
                     {OPTIONAL_DLLS:?}, l'agent ne démarrerait plus sur Server Core (issue #44)"
                );
                assert!(
                    !source.contains(&format!(
                        "windows::Win32::Media::MediaFoundation::{function}"
                    )) && !source.contains(&format!(
                        "windows::Win32::Security::Authentication::Identity::{function}"
                    )),
                    "{file} appelle {function} par son chemin complet dans le crate `windows`"
                );
            }
        }
    }

    #[test]
    fn the_import_parser_sees_multi_line_lists() {
        let source = "use windows::Win32::Media::MediaFoundation::{\n    IMFSample,\n    MFStartup,\n};\nfn f() {}\n";
        assert!(mentions(&windows_imports(source), "MFStartup"));
        assert!(!mentions(&windows_imports(source), "MFCreateSample"));
        assert!(!mentions("MFStartupFn", "MFStartup"));
    }

    #[test]
    fn the_optional_dlls_are_the_ones_refused_by_the_build_whitelist() {
        let whitelist = include_str!("../../../build/agent-windows/imports-autorisees.txt");
        let allowed: Vec<String> = whitelist
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(str::to_ascii_lowercase)
            .collect();
        for dll in OPTIONAL_DLLS {
            assert!(
                !allowed.iter().any(|allowed| allowed == dll),
                "{dll} est facultative : elle ne peut pas figurer dans la liste blanche des imports"
            );
        }
        for dll in ["kernel32.dll", "user32.dll", "advapi32.dll"] {
            assert!(allowed.iter().any(|allowed| allowed == dll), "{dll} manque");
        }
    }
}
