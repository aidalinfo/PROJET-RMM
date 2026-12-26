//! Frameworks d'Apple chargés **à l'exécution** (ADR 0019) : la chaîne de construction compile
//! depuis Linux sans SDK et refuse tout binaire qui lie un framework (`finalize.sh`). Les fonctions
//! C sont résolues par `dlopen` + `dlsym` dans les frameworks de `/System/Library/Frameworks`
//! (cache partagé de dyld), les classes et messages Objective-C par le runtime (`libobjc`, dans
//! `/usr/lib`), les blocs sont construits à la main ([`block`]).
//!
//! **Tout le code `unsafe` du bureau distant macOS, de l'icône de la barre des menus
//! ([`statusbar`], ADR 0021) et de la lecture de la console ([`console`], [`accounts`]) est dans ce module**, chaque bloc avec son commentaire `// SAFETY:`.
//! Le reste n'appelle que des fonctions sûres.
//!
//! Le chargement passe par le trait [`Loader`] : [`DynamicLoader`] sur un Mac, un chargeur simulé
//! dans les tests. Un framework, un symbole ou une classe absents (macOS trop ancien) donnent une
//! [`LoadError`] explicite, jamais un plantage : **tous** les symboles d'un groupe sont résolus
//! avant le premier appel.

#![deny(clippy::undocumented_unsafe_blocks)]

pub mod accounts;
pub mod api;
pub mod block;
pub mod console;
pub mod events;
pub mod objc;
pub mod pasteboard;
pub mod popover;
pub mod screen;
pub mod statusbar;
pub mod tcc;

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_void};
use std::ptr::NonNull;

/// Bibliothèque ou framework du système.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Library {
    /// Runtime Objective-C.
    Objc,
    /// `libSystem` (blocs : `_NSConcreteStackBlock`).
    System,
    CoreFoundation,
    CoreGraphics,
    CoreMedia,
    CoreVideo,
    /// `AXIsProcessTrusted` (sous-framework HIServices).
    ApplicationServices,
    ScreenCaptureKit,
    /// `NSPasteboard`, `NSStatusBar`, `NSMenu`.
    AppKit,
    /// `SCDynamicStoreCopyConsoleUser`.
    SystemConfiguration,
}

impl Library {
    /// Chemin passé à `dlopen` (les frameworks sont dans le cache partagé de dyld : le fichier
    /// n'existe pas sur le disque, `dlopen` le trouve quand même).
    pub fn path(self) -> &'static str {
        match self {
            Self::Objc => "/usr/lib/libobjc.A.dylib",
            Self::System => "/usr/lib/libSystem.B.dylib",
            Self::CoreFoundation => {
                "/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation"
            }
            Self::CoreGraphics => "/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics",
            Self::CoreMedia => "/System/Library/Frameworks/CoreMedia.framework/CoreMedia",
            Self::CoreVideo => "/System/Library/Frameworks/CoreVideo.framework/CoreVideo",
            Self::ApplicationServices => {
                "/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices"
            }
            Self::ScreenCaptureKit => {
                "/System/Library/Frameworks/ScreenCaptureKit.framework/ScreenCaptureKit"
            }
            Self::AppKit => "/System/Library/Frameworks/AppKit.framework/AppKit",
            Self::SystemConfiguration => {
                "/System/Library/Frameworks/SystemConfiguration.framework/SystemConfiguration"
            }
        }
    }

    /// Nom court, pour les messages.
    pub fn name(self) -> &'static str {
        match self {
            Self::Objc => "libobjc",
            Self::System => "libSystem",
            Self::CoreFoundation => "CoreFoundation",
            Self::CoreGraphics => "CoreGraphics",
            Self::CoreMedia => "CoreMedia",
            Self::CoreVideo => "CoreVideo",
            Self::ApplicationServices => "ApplicationServices",
            Self::ScreenCaptureKit => "ScreenCaptureKit",
            Self::AppKit => "AppKit",
            Self::SystemConfiguration => "SystemConfiguration",
        }
    }
}

/// Échec du chargement d'une API du système.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LoadError {
    #[error("{library} introuvable ({detail}) : bureau distant indisponible sur ce système")]
    Library {
        library: &'static str,
        detail: String,
    },
    #[error("fonction {symbol} absente de {library} : version de macOS trop ancienne ?")]
    Symbol {
        library: &'static str,
        symbol: String,
    },
    #[error("classe Objective-C {class} absente : version de macOS trop ancienne ?")]
    Class { class: String },
    #[error("méthode {class} {selector} absente : version de macOS trop ancienne ?")]
    Selector { class: String, selector: String },
}

/// Résout un symbole d'une bibliothèque du système.
pub trait Loader {
    fn lookup(&mut self, library: Library, symbol: &str) -> Result<NonNull<c_void>, LoadError>;
}

/// Chargeur réel : `dlopen` (une fois par bibliothèque, jamais refermée : les frameworks restent
/// chargés pour la vie du processus) puis `dlsym`.
#[derive(Debug, Default)]
pub struct DynamicLoader {
    handles: HashMap<Library, usize>,
}

impl DynamicLoader {
    pub fn new() -> Self {
        Self::default()
    }

    fn handle(&mut self, library: Library) -> Result<NonNull<c_void>, LoadError> {
        if let Some(handle) = self
            .handles
            .get(&library)
            .and_then(|h| NonNull::new(*h as *mut c_void))
        {
            return Ok(handle);
        }
        let path = CString::new(library.path()).map_err(|_| LoadError::Library {
            library: library.name(),
            detail: "chemin invalide".into(),
        })?;
        // SAFETY: `path` est une chaîne C valide pour la durée de l'appel ; `dlopen` n'a pas
        // d'autre précondition.
        let handle = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        let Some(handle) = NonNull::new(handle) else {
            return Err(LoadError::Library {
                library: library.name(),
                detail: last_dl_error(),
            });
        };
        self.handles.insert(library, handle.as_ptr() as usize);
        Ok(handle)
    }
}

/// Dernier message de `dlerror`.
fn last_dl_error() -> String {
    // SAFETY: `dlerror` rend NULL ou une chaîne C valide jusqu'au prochain appel `dl*` de ce fil,
    // copiée aussitôt.
    let message = unsafe { libc::dlerror() };
    if message.is_null() {
        return "dlopen a échoué".to_owned();
    }
    // SAFETY: non NULL, terminée par un zéro (contrat de `dlerror`).
    unsafe { CStr::from_ptr(message) }
        .to_string_lossy()
        .into_owned()
}

impl Loader for DynamicLoader {
    fn lookup(&mut self, library: Library, symbol: &str) -> Result<NonNull<c_void>, LoadError> {
        let missing = || LoadError::Symbol {
            library: library.name(),
            symbol: symbol.to_owned(),
        };
        let name = CString::new(symbol).map_err(|_| missing())?;
        // `libSystem` est toujours chargée : ses symboles (dont ceux qu'elle réexporte, comme
        // `_NSConcreteStackBlock` de `libsystem_blocks`) se cherchent dans tout le processus.
        let handle = if library == Library::System {
            libc::RTLD_DEFAULT
        } else {
            self.handle(library)?.as_ptr()
        };
        // SAFETY: `handle` vient de `dlopen` (jamais refermé) ou vaut `RTLD_DEFAULT` ; `name` est
        // une chaîne C.
        let address = unsafe { libc::dlsym(handle, name.as_ptr()) };
        NonNull::new(address).ok_or_else(missing)
    }
}

/// Résout la fonction C `symbol` de `library` sous le type de pointeur de fonction `F`.
///
/// # Safety
///
/// `F` doit être un pointeur de fonction `unsafe extern "C" fn(…)` dont la signature est
/// **exactement** celle du symbole (types C de la documentation d'Apple).
pub unsafe fn function<F: Copy>(
    loader: &mut dyn Loader,
    library: Library,
    symbol: &str,
) -> Result<F, LoadError> {
    let address = loader.lookup(library, symbol)?;
    if size_of::<F>() != size_of::<*mut c_void>() {
        return Err(LoadError::Symbol {
            library: library.name(),
            symbol: format!("{symbol} (type de pointeur incorrect)"),
        });
    }
    // SAFETY: `F` est un pointeur de fonction de même taille qu'un pointeur (vérifié) et le
    // contrat de l'appelant garantit sa signature ; l'adresse est non nulle.
    Ok(unsafe { std::mem::transmute_copy::<*mut c_void, F>(&address.as_ptr()) })
}

/// Adresse de la variable globale `symbol` de `library` (constante exportée : `kCFBooleanTrue`,
/// `_NSConcreteStackBlock`…).
pub fn data(
    loader: &mut dyn Loader,
    library: Library,
    symbol: &str,
) -> Result<*const c_void, LoadError> {
    loader
        .lookup(library, symbol)
        .map(|address| address.as_ptr().cast_const())
}

#[cfg(test)]
pub mod fake {
    //! Chargeur simulé : seuls les symboles déclarés existent, à des adresses factices **jamais
    //! appelées** (les tests ne vérifient que la résolution).

    use std::collections::BTreeSet;

    use super::*;

    #[derive(Debug, Default)]
    pub struct FakeLoader {
        pub missing_libraries: BTreeSet<&'static str>,
        pub missing_symbols: BTreeSet<String>,
        pub looked_up: Vec<String>,
    }

    impl Loader for FakeLoader {
        fn lookup(&mut self, library: Library, symbol: &str) -> Result<NonNull<c_void>, LoadError> {
            self.looked_up.push(symbol.to_owned());
            if self.missing_libraries.contains(library.name()) {
                return Err(LoadError::Library {
                    library: library.name(),
                    detail: "absente (simulé)".into(),
                });
            }
            if self.missing_symbols.contains(symbol) {
                return Err(LoadError::Symbol {
                    library: library.name(),
                    symbol: symbol.to_owned(),
                });
            }
            Ok(NonNull::dangling())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::FakeLoader;
    use super::*;

    #[test]
    fn un_symbole_absent_est_une_erreur_explicite() {
        let mut loader = FakeLoader::default();
        loader
            .missing_symbols
            .insert("CGPreflightScreenCaptureAccess".into());
        // SAFETY: le pointeur résolu n'est jamais appelé.
        let result = unsafe {
            function::<unsafe extern "C" fn() -> bool>(
                &mut loader,
                Library::CoreGraphics,
                "CGPreflightScreenCaptureAccess",
            )
        };
        let error = result.expect_err("symbole absent");
        assert_eq!(
            error.to_string(),
            "fonction CGPreflightScreenCaptureAccess absente de CoreGraphics : version de macOS \
             trop ancienne ?"
        );
    }

    #[test]
    fn un_type_qui_n_est_pas_un_pointeur_est_refuse() {
        let mut loader = FakeLoader::default();
        // SAFETY: rien n'est appelé ; le type est refusé avant toute conversion.
        let result = unsafe { function::<[usize; 2]>(&mut loader, Library::CoreGraphics, "x") };
        assert!(matches!(result, Err(LoadError::Symbol { .. })));
    }

    #[test]
    fn hors_de_macos_les_frameworks_sont_introuvables() {
        // Sous Linux (CI), le chemin du framework n'existe pas : erreur, pas de plantage.
        let mut loader = DynamicLoader::new();
        let error = loader
            .lookup(Library::ScreenCaptureKit, "SCShareableContent")
            .expect_err("pas de ScreenCaptureKit sous Linux");
        assert!(
            error
                .to_string()
                .starts_with("ScreenCaptureKit introuvable"),
            "{error}"
        );
    }

    #[test]
    fn dlsym_resout_un_symbole_reel_de_la_libc() {
        // Le chargeur réel fonctionne : `getpid` de la libc chargée (sous Linux, par son nom).
        let name = CString::new("getpid").expect("nom");
        // SAFETY: RTLD_DEFAULT désigne les bibliothèques déjà chargées ; `name` est une chaîne C.
        let address = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
        assert!(!address.is_null());
    }
}
