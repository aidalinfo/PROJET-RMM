//! Utilisateur de la console par `SCDynamicStoreCopyConsoleUser` (SystemConfiguration), pour
//! [`crate::session`] (issue #285).
//!
//! Le nom de compte et l'UID arrivent par une valeur CoreFoundation et un entier : aucune chaîne
//! libre (le nom complet du compte, par exemple) ne peut les masquer ni les imiter, contrairement au
//! texte affiché par `scutil`.

use std::ffi::{CStr, c_char, c_void};
use std::sync::OnceLock;

use super::{DynamicLoader, Library, LoadError, Loader, function};

/// `kCFStringEncodingUTF8`.
const ENCODING_UTF8: u32 = 0x0800_0100;
/// `kSCStatusNoKey` : la clé de la console est absente, donc aucune session.
const STATUS_NO_KEY: i32 = 1004;
/// Nom sous lequel l'agent ouvre le magasin de SystemConfiguration.
const STORE_NAME: &CStr = c"rmm-agent";
/// Taille du tampon du nom de compte, zéro final compris (un nom de compte tient en 255 octets).
const NAME_CAPACITY: usize = 1024;

/// Ce que le système dit de la console, **avant** tout contrôle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleRecord {
    pub name: String,
    pub uid: u32,
}

/// Lecture impossible de l'utilisateur de la console.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConsoleError {
    #[error(transparent)]
    Load(#[from] LoadError),
    #[error("SCDynamicStoreCreate a échoué, configd injoignable ? (SCError {0})")]
    Store(i32),
    #[error("SCDynamicStoreCopyConsoleUser n'a rien rendu (SCError {0})")]
    System(i32),
    #[error("nom de l'utilisateur de la console illisible (UTF-8, {NAME_CAPACITY} octets au plus)")]
    Name,
}

/// Fonctions de SystemConfiguration et de CoreFoundation utilisées ici.
#[derive(Debug, Clone, Copy)]
pub struct ConsoleApi {
    /// `CFStringRef CFStringCreateWithCString(CFAllocatorRef, const char *, CFStringEncoding)`.
    string_create: unsafe extern "C" fn(*const c_void, *const c_char, u32) -> *const c_void,
    /// `SCDynamicStoreRef SCDynamicStoreCreate(CFAllocatorRef, CFStringRef,
    /// SCDynamicStoreCallBack, SCDynamicStoreContext *)`, rappel et contexte toujours NULL ici.
    store_create: unsafe extern "C" fn(
        *const c_void,
        *const c_void,
        *const c_void,
        *const c_void,
    ) -> *const c_void,
    /// `CFStringRef SCDynamicStoreCopyConsoleUser(SCDynamicStoreRef, uid_t *, gid_t *)`.
    copy_console_user: unsafe extern "C" fn(*const c_void, *mut u32, *mut u32) -> *const c_void,
    /// `int SCError(void)` : code du dernier appel de ce fil.
    last_error: unsafe extern "C" fn() -> i32,
    /// `Boolean CFStringGetCString(CFStringRef, char *, CFIndex, CFStringEncoding)`.
    string_get_c_string: unsafe extern "C" fn(*const c_void, *mut c_char, isize, u32) -> u8,
    /// `void CFRelease(CFTypeRef)`.
    release: unsafe extern "C" fn(*const c_void),
}

impl ConsoleApi {
    pub fn load(loader: &mut dyn Loader) -> Result<Self, LoadError> {
        // SAFETY: signatures de `SCDynamicStore.h`, `SCDynamicStoreCopySpecific.h`,
        // `SystemConfiguration.h`, `CFString.h` et `CFBase.h`.
        unsafe {
            Ok(Self {
                string_create: function(
                    loader,
                    Library::CoreFoundation,
                    "CFStringCreateWithCString",
                )?,
                store_create: function(
                    loader,
                    Library::SystemConfiguration,
                    "SCDynamicStoreCreate",
                )?,
                copy_console_user: function(
                    loader,
                    Library::SystemConfiguration,
                    "SCDynamicStoreCopyConsoleUser",
                )?,
                last_error: function(loader, Library::SystemConfiguration, "SCError")?,
                string_get_c_string: function(
                    loader,
                    Library::CoreFoundation,
                    "CFStringGetCString",
                )?,
                release: function(loader, Library::CoreFoundation, "CFRelease")?,
            })
        }
    }

    /// Ouvre le magasin de SystemConfiguration, à rendre par `release`. Il est ouvert à part, et non
    /// laissé à `SCDynamicStoreCopyConsoleUser` : celle-ci, sans magasin, rend `kSCStatusNoKey` même
    /// quand configd est injoignable, et la panne passerait pour une console vide.
    fn open_store(&self) -> Result<*const c_void, ConsoleError> {
        let null = std::ptr::null();
        // SAFETY: allocateur NULL admis (celui par défaut) ; `STORE_NAME` est une chaîne C statique.
        let name = unsafe { (self.string_create)(null, STORE_NAME.as_ptr(), ENCODING_UTF8) };
        if name.is_null() {
            return Err(ConsoleError::Name);
        }
        // SAFETY: allocateur, rappel et contexte NULL admis ; `name` est une `CFStringRef` valide.
        let store = unsafe { (self.store_create)(null, name, null, null) };
        let error = if store.is_null() {
            // SAFETY: sans argument ; lu avant tout autre appel, sur le même fil.
            Some(unsafe { (self.last_error)() })
        } else {
            None
        };
        // SAFETY: notre référence, rendue une seule fois ; le magasin garde la sienne.
        unsafe { (self.release)(name) };
        error.map_or(Ok(store), |code| Err(ConsoleError::Store(code)))
    }

    /// Utilisateur de la console ; `None` : aucune session à la console.
    pub fn read(&self) -> Result<Option<ConsoleRecord>, ConsoleError> {
        // Valeur gardée si le système ne donne pas d'UID : `(uid_t)-1`, qui n'est jamais un compte.
        let mut uid = u32::MAX;
        let store = self.open_store()?;
        // SAFETY: `store` vient d'être ouvert ; un GID NULL est admis (« pas demandé ») ; `uid` est un
        // `uid_t` valide pendant l'appel.
        let string = unsafe { (self.copy_console_user)(store, &mut uid, std::ptr::null_mut()) };
        // SAFETY: sans argument ; lu avant tout autre appel, sur le même fil (sans objet si `string`
        // n'est pas nulle).
        let status = unsafe { (self.last_error)() };
        // SAFETY: rendu une seule fois, plus utilisé ensuite.
        unsafe { (self.release)(store) };
        if string.is_null() {
            return match status {
                STATUS_NO_KEY => Ok(None),
                code => Err(ConsoleError::System(code)),
            };
        }
        let mut buffer = [0u8; NAME_CAPACITY];
        // SAFETY: `string` est une `CFStringRef` non nulle dont nous sommes propriétaires (règle
        // « Copy ») ; le tampon fait `NAME_CAPACITY` octets, taille transmise.
        let copied = unsafe {
            (self.string_get_c_string)(
                string,
                buffer.as_mut_ptr().cast(),
                NAME_CAPACITY as isize,
                ENCODING_UTF8,
            )
        };
        // SAFETY: rendue une seule fois, plus utilisée ensuite.
        unsafe { (self.release)(string) };
        if copied == 0 {
            return Err(ConsoleError::Name);
        }
        let name = CStr::from_bytes_until_nul(&buffer)
            .ok()
            .and_then(|name| name.to_str().ok())
            .ok_or(ConsoleError::Name)?;
        Ok(Some(ConsoleRecord {
            name: name.to_owned(),
            uid,
        }))
    }
}

/// Lit l'utilisateur de la console du poste. Les fonctions sont résolues une fois pour la vie du
/// processus ; la valeur est relue à chaque appel.
pub fn read() -> Result<Option<ConsoleRecord>, ConsoleError> {
    static API: OnceLock<Result<ConsoleApi, LoadError>> = OnceLock::new();
    API.get_or_init(|| ConsoleApi::load(&mut DynamicLoader::new()))
        .clone()?
        .read()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::super::fake::FakeLoader;
    use super::*;

    thread_local! {
        static RELEASED: Cell<usize> = const { Cell::new(0) };
    }

    /// Magasin simulé.
    const STORE: &CStr = c"magasin";

    unsafe extern "C" fn create_string(
        _: *const c_void,
        text: *const c_char,
        encoding: u32,
    ) -> *const c_void {
        assert_eq!(encoding, ENCODING_UTF8);
        text.cast()
    }

    unsafe extern "C" fn open(
        _: *const c_void,
        name: *const c_void,
        _: *const c_void,
        _: *const c_void,
    ) -> *const c_void {
        assert!(!name.is_null());
        STORE.as_ptr().cast()
    }

    unsafe extern "C" fn cannot_open(
        _: *const c_void,
        _: *const c_void,
        _: *const c_void,
        _: *const c_void,
    ) -> *const c_void {
        std::ptr::null()
    }

    /// La « CFString » simulée est une chaîne C statique.
    unsafe extern "C" fn alice(store: *const c_void, uid: *mut u32, _: *mut u32) -> *const c_void {
        assert!(!store.is_null(), "le magasin ouvert est passé à l'appel");
        // SAFETY: `uid` est fourni par `read`.
        unsafe { *uid = 501 };
        c"alice".as_ptr().cast()
    }

    unsafe extern "C" fn without_uid(_: *const c_void, _: *mut u32, _: *mut u32) -> *const c_void {
        c"alice".as_ptr().cast()
    }

    unsafe extern "C" fn nobody(_: *const c_void, _: *mut u32, _: *mut u32) -> *const c_void {
        std::ptr::null()
    }

    unsafe extern "C" fn no_key() -> i32 {
        STATUS_NO_KEY
    }

    /// `kSCStatusNoStoreSession`.
    unsafe extern "C" fn no_session() -> i32 {
        2001
    }

    unsafe extern "C" fn copy_string(
        string: *const c_void,
        buffer: *mut c_char,
        size: isize,
        encoding: u32,
    ) -> u8 {
        assert_eq!(encoding, ENCODING_UTF8);
        // SAFETY: `string` est une des chaînes C statiques ci-dessus.
        let bytes = unsafe { CStr::from_ptr(string.cast()) }.to_bytes_with_nul();
        assert!(bytes.len() as isize <= size);
        // SAFETY: le tampon fait `size` octets, assez pour `bytes` (vérifié).
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr().cast(), buffer, bytes.len()) };
        1
    }

    unsafe extern "C" fn copy_fails(_: *const c_void, _: *mut c_char, _: isize, _: u32) -> u8 {
        0
    }

    unsafe extern "C" fn count_release(_: *const c_void) {
        RELEASED.set(RELEASED.get() + 1);
    }

    fn api() -> ConsoleApi {
        RELEASED.set(0);
        ConsoleApi {
            string_create: create_string,
            store_create: open,
            copy_console_user: alice,
            last_error: no_key,
            string_get_c_string: copy_string,
            release: count_release,
        }
    }

    #[test]
    fn le_nom_et_l_uid_sont_lus_et_tout_est_rendu() {
        assert_eq!(
            api().read(),
            Ok(Some(ConsoleRecord {
                name: "alice".into(),
                uid: 501
            }))
        );
        // Nom du magasin, magasin et nom de l'utilisateur.
        assert_eq!(RELEASED.get(), 3);
    }

    #[test]
    fn sans_session_a_la_console_rien_n_est_lu_ni_rendu() {
        let api = ConsoleApi {
            copy_console_user: nobody,
            ..api()
        };
        assert_eq!(api.read(), Ok(None));
        // Nom du magasin et magasin.
        assert_eq!(RELEASED.get(), 2);
    }

    #[test]
    fn un_magasin_injoignable_n_est_pas_une_console_vide() {
        // configd injoignable : le magasin ne s'ouvre pas, et la console n'est pas interrogée.
        let api = ConsoleApi {
            store_create: cannot_open,
            last_error: no_session,
            ..api()
        };
        assert_eq!(api.read(), Err(ConsoleError::Store(2001)));
        assert_eq!(RELEASED.get(), 1, "le nom du magasin est rendu");
    }

    #[test]
    fn une_panne_du_systeme_n_est_pas_une_console_vide() {
        let api = ConsoleApi {
            copy_console_user: nobody,
            last_error: no_session,
            ..api()
        };
        assert_eq!(api.read(), Err(ConsoleError::System(2001)));
    }

    #[test]
    fn un_nom_illisible_est_une_erreur_et_la_chaine_est_rendue() {
        let api = ConsoleApi {
            string_get_c_string: copy_fails,
            ..api()
        };
        assert_eq!(api.read(), Err(ConsoleError::Name));
        // Nom du magasin, magasin et nom de l'utilisateur.
        assert_eq!(RELEASED.get(), 3);
    }

    #[test]
    fn un_uid_absent_ne_devient_jamais_celui_d_un_compte() {
        let api = ConsoleApi {
            copy_console_user: without_uid,
            ..api()
        };
        let record = api.read().expect("lecture").expect("utilisateur");
        assert_eq!(record.uid, u32::MAX);
    }

    #[test]
    fn une_fonction_absente_est_nommee() {
        let mut loader = FakeLoader::default();
        ConsoleApi::load(&mut loader).expect("toutes les fonctions sont là");
        loader
            .missing_symbols
            .insert("SCDynamicStoreCopyConsoleUser".into());
        let error = ConsoleApi::load(&mut loader).expect_err("fonction absente");
        assert!(
            error
                .to_string()
                .contains("SCDynamicStoreCopyConsoleUser absente de SystemConfiguration"),
            "{error}"
        );
    }

    /// Sur un Mac seulement (ne tourne pas dans `seve test`) : les fonctions réelles se chargent.
    #[cfg(target_os = "macos")]
    #[test]
    fn la_console_reelle_se_lit() {
        read().expect("SystemConfiguration");
    }
}
