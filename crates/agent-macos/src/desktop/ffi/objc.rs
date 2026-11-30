//! Runtime Objective-C chargé à l'exécution (`libobjc.A.dylib`) : classes, sélecteurs, envoi de
//! messages, réserves d'objets (`autoreleasepool`).
//!
//! `objc_msgSend` n'a pas de signature propre : on l'appelle sous la signature C exacte de la
//! méthode visée (arguments `id self, SEL _cmd, …`). Les fonctions `send_*` ci-dessous en couvrent
//! chacune une ; **aucune ne rend de structure** (sur x86_64, une structure de plus de 16 octets
//! passerait par `objc_msgSend_stret`) : les rectangles des écrans viennent de `CGDisplayBounds`,
//! une fonction C. Un `BOOL` est un `i8` (x86_64 : `signed char` ; arm64 : `bool`, un octet, 0 ou 1).

use std::ffi::{CStr, c_char, c_void};

use super::{Library, LoadError, Loader, function};

/// Objet Objective-C (`id`), classe comprise.
pub type Id = *mut c_void;
/// Sélecteur (`SEL`).
pub type Sel = *const c_void;

/// `YES` / `NO`.
pub const YES: i8 = 1;
pub const NO: i8 = 0;

/// Fonctions du runtime.
#[derive(Debug, Clone, Copy)]
pub struct Objc {
    get_class: unsafe extern "C" fn(*const c_char) -> Id,
    register_name: unsafe extern "C" fn(*const c_char) -> Sel,
    msg_send: unsafe extern "C" fn(),
    pool_push: unsafe extern "C" fn() -> *mut c_void,
    pool_pop: unsafe extern "C" fn(*mut c_void),
}

/// Déclare une méthode d'envoi de message sous une signature donnée.
macro_rules! sender {
    ($(#[$doc:meta])* $name:ident ( $($arg:ident : $ty:ty),* ) $(-> $ret:ty)?) => {
        $(#[$doc])*
        ///
        /// # Safety
        ///
        /// `receiver` doit être un objet (ou une classe) vivant qui répond à `sel`, et la méthode
        /// doit avoir exactement cette signature.
        pub unsafe fn $name(&self, receiver: Id, sel: Sel $(, $arg: $ty)*) $(-> $ret)? {
            // SAFETY: `objc_msgSend` s'appelle sous la signature de la méthode visée (contrat de
            // l'appelant) ; les deux types de pointeur de fonction ont la même taille.
            let imp = unsafe {
                std::mem::transmute::<
                    unsafe extern "C" fn(),
                    unsafe extern "C" fn(Id, Sel $(, $ty)*) $(-> $ret)?,
                >(self.msg_send)
            };
            // SAFETY: contrat de l'appelant (objet vivant, signature exacte).
            unsafe { imp(receiver, sel $(, $arg)*) }
        }
    };
}

impl Objc {
    /// Résout les fonctions du runtime.
    pub fn load(loader: &mut dyn Loader) -> Result<Self, LoadError> {
        // SAFETY: signatures de `objc/runtime.h` et `objc/message.h` ; `objc_msgSend` est gardé
        // sous un type neutre et n'est appelé que par les fonctions `send_*`.
        unsafe {
            Ok(Self {
                get_class: function(loader, Library::Objc, "objc_getClass")?,
                register_name: function(loader, Library::Objc, "sel_registerName")?,
                msg_send: function(loader, Library::Objc, "objc_msgSend")?,
                pool_push: function(loader, Library::Objc, "objc_autoreleasePoolPush")?,
                pool_pop: function(loader, Library::Objc, "objc_autoreleasePoolPop")?,
            })
        }
    }

    /// Classe `name` ; erreur explicite si elle n'existe pas (framework absent, macOS ancien).
    pub fn class(&self, name: &CStr) -> Result<Id, LoadError> {
        // SAFETY: `name` est une chaîne C ; `objc_getClass` rend NULL pour une classe inconnue.
        let class = unsafe { (self.get_class)(name.as_ptr()) };
        if class.is_null() {
            return Err(LoadError::Class {
                class: name.to_string_lossy().into_owned(),
            });
        }
        Ok(class)
    }

    /// Sélecteur `name`.
    pub fn sel(&self, name: &CStr) -> Sel {
        // SAFETY: `name` est une chaîne C ; un sélecteur est enregistré s'il n'existe pas encore.
        unsafe { (self.register_name)(name.as_ptr()) }
    }

    /// Vérifie que `class` (une classe) répond à la méthode de classe `selector`.
    pub(crate) fn require_class_method(
        &self,
        class: Id,
        class_name: &CStr,
        selector: &CStr,
    ) -> Result<(), LoadError> {
        let responds = self.sel(c"respondsToSelector:");
        let wanted = self.sel(selector);
        // SAFETY: `class` est une classe vivante (rendue par `objc_getClass`) ; toute classe
        // racine `NSObject` répond à `respondsToSelector:(SEL) -> BOOL`.
        let answer = unsafe { self.send_bool_ptr(class, responds, wanted) };
        if answer == NO {
            return Err(LoadError::Selector {
                class: class_name.to_string_lossy().into_owned(),
                selector: selector.to_string_lossy().into_owned(),
            });
        }
        Ok(())
    }

    /// Exécute `body` dans une réserve d'objets (`@autoreleasepool`) : les objets rendus
    /// « autoreleased » par les méthodes de classe y sont libérés à la sortie.
    pub fn pool<T>(&self, body: impl FnOnce() -> T) -> T {
        // SAFETY: push et pop appariés sur le même fil, dans l'ordre.
        let token = unsafe { (self.pool_push)() };
        let result = body();
        // SAFETY: `token` vient du push ci-dessus, sur ce fil.
        unsafe { (self.pool_pop)(token) };
        result
    }

    /// `[object release]`.
    pub(crate) fn release(&self, object: Id) {
        if object.is_null() {
            return;
        }
        let sel = self.sel(c"release");
        // SAFETY: `object` est un objet vivant que l'appelant possède (une référence de moins).
        unsafe { self.send_void(object, sel) };
    }

    /// `[object retain]`.
    pub(crate) fn retain(&self, object: Id) -> Id {
        if object.is_null() {
            return object;
        }
        let sel = self.sel(c"retain");
        // SAFETY: `object` est un objet vivant ; `retain` rend le même objet.
        unsafe { self.send_id(object, sel) }
    }

    /// `[[class alloc] init]` (objet possédé, à libérer par [`Objc::release`]).
    pub(crate) fn new_object(&self, class: Id) -> Result<Id, LoadError> {
        let alloc = self.sel(c"alloc");
        let init = self.sel(c"init");
        // SAFETY: `class` est une classe vivante ; `alloc` puis `init` rendent un objet possédé.
        let object = unsafe {
            let allocated = self.send_id(class, alloc);
            self.send_id(allocated, init)
        };
        if object.is_null() {
            return Err(LoadError::Class {
                class: "(init a rendu nil)".into(),
            });
        }
        Ok(object)
    }

    /// Chaîne `NSString` (autoreleased : à utiliser dans une [`Objc::pool`]).
    pub fn string(&self, text: &CStr) -> Result<Id, LoadError> {
        let class = self.class(c"NSString")?;
        let sel = self.sel(c"stringWithUTF8String:");
        // SAFETY: `+[NSString stringWithUTF8String:(const char *)]` ; `text` est une chaîne C.
        let string = unsafe { self.send_id_cstr(class, sel, text.as_ptr()) };
        if string.is_null() {
            return Err(LoadError::Class {
                class: "NSString (UTF-8 invalide)".into(),
            });
        }
        Ok(string)
    }

    /// Texte d'une `NSString` (`None` : nil).
    pub(crate) fn string_value(&self, string: Id) -> Option<String> {
        if string.is_null() {
            return None;
        }
        let sel = self.sel(c"UTF8String");
        // SAFETY: `string` est une NSString vivante ; `UTF8String` rend une chaîne C valide tant
        // que la chaîne vit (copiée aussitôt) ou NULL.
        let bytes = unsafe { self.send_cstr(string, sel) };
        if bytes.is_null() {
            return None;
        }
        // SAFETY: non NULL, terminée par un zéro.
        Some(
            unsafe { CStr::from_ptr(bytes) }
                .to_string_lossy()
                .into_owned(),
        )
    }

    /// Description d'une `NSError` : domaine, code et message.
    pub(crate) fn describe_error(&self, error: Id) -> (i64, String) {
        if error.is_null() {
            return (0, "erreur inconnue".to_owned());
        }
        // SAFETY: `error` est une NSError vivante (`-code` : NSInteger,
        // `-localizedDescription` : NSString).
        let (code, text) = unsafe {
            (
                self.send_isize(error, self.sel(c"code")),
                self.send_id(error, self.sel(c"localizedDescription")),
            )
        };
        (
            code as i64,
            self.string_value(text)
                .unwrap_or_else(|| "sans description".into()),
        )
    }

    sender!(
        /// Méthode sans argument qui rend rien.
        send_void()
    );
    sender!(
        /// Méthode sans argument qui rend un objet.
        send_id() -> Id
    );
    sender!(
        /// Méthode à un objet qui rend un objet (`stringForType:`).
        send_id_id(a: Id) -> Id
    );
    sender!(
        /// Méthode à un objet qui rend rien (`getShareableContentWithCompletionHandler:`).
        send_void_id(a: Id)
    );
    sender!(
        /// Méthode à deux objets qui rend un objet (`initWithDisplay:excludingWindows:`).
        send_id_id_id(a: Id, b: Id) -> Id
    );
    sender!(
        /// Méthode à trois objets qui rend rien (`captureSampleBufferWithFilter:configuration:completionHandler:`).
        send_void_id_id_id(a: Id, b: Id, c: Id)
    );
    sender!(
        /// Méthode sans argument qui rend un `NSInteger` / `NSUInteger` (`count`, `changeCount`).
        send_isize() -> isize
    );
    sender!(
        /// Méthode sans argument qui rend un `uint32_t` (`displayID`).
        send_u32() -> u32
    );
    sender!(
        /// Méthode à un `NSUInteger` qui rend un objet (`objectAtIndex:`).
        send_id_usize(index: usize) -> Id
    );
    sender!(
        /// Méthode à un `size_t` qui rend rien (`setWidth:`, `setHeight:`).
        send_void_usize(value: usize)
    );
    sender!(
        /// Méthode à un `BOOL` qui rend rien (`setShowsCursor:`).
        send_void_bool(value: i8)
    );
    sender!(
        /// Méthode à un `uint32_t` qui rend rien (`setPixelFormat:`).
        send_void_u32(value: u32)
    );
    sender!(
        /// Méthode à un pointeur qui rend un `BOOL` (`respondsToSelector:`).
        send_bool_ptr(value: *const c_void) -> i8
    );
    sender!(
        /// Méthode à deux objets qui rend un `BOOL` (`setString:forType:`).
        send_bool_id_id(a: Id, b: Id) -> i8
    );
    sender!(
        /// Méthode à une chaîne C qui rend un objet (`stringWithUTF8String:`).
        send_id_cstr(text: *const c_char) -> Id
    );
    sender!(
        /// Méthode sans argument qui rend une chaîne C (`UTF8String`).
        send_cstr() -> *const c_char
    );
    sender!(
        /// Méthode à un `NSInteger` qui rend un `BOOL` (`setActivationPolicy:`).
        send_bool_isize(value: isize) -> i8
    );
    sender!(
        /// Méthode à un `NSInteger` qui rend rien (`setIndentationLevel:`).
        send_void_isize(value: isize)
    );
    sender!(
        /// Méthode à un `CGFloat` qui rend un objet (`statusItemWithLength:`).
        send_id_f64(value: f64) -> Id
    );
    sender!(
        /// Méthode (objet, sélecteur, objet) qui rend un objet
        /// (`initWithTitle:action:keyEquivalent:`).
        send_id_id_sel_id(a: Id, b: Sel, c: Id) -> Id
    );
    sender!(
        /// Méthode (sélecteur, objet, `BOOL`) qui rend rien
        /// (`performSelectorOnMainThread:withObject:waitUntilDone:`).
        send_void_sel_id_bool(a: Sel, b: Id, c: i8)
    );
    sender!(
        /// Méthode sans argument qui rend un `BOOL` (`isShown`).
        send_bool() -> i8
    );
    sender!(
        /// Méthode à un `CGFloat` qui rend rien (`setSpacing:`, `setCornerRadius:`).
        send_void_f64(value: f64)
    );
    sender!(
        /// Méthode à deux `CGFloat` qui rend un objet (`systemFontOfSize:weight:`).
        send_id_f64_f64(a: f64, b: f64) -> Id
    );
    sender!(
        /// Méthode (objet, `CGFloat`) qui rend un objet (`constraintEqualToAnchor:constant:`).
        send_id_id_f64(a: Id, b: f64) -> Id
    );
    sender!(
        /// Méthode (tableau C d'objets, nombre) qui rend un objet (`arrayWithObjects:count:`).
        send_id_ptr_usize(objects: *const Id, count: usize) -> Id
    );
    sender!(
        /// Méthode (objets, clés, nombre) qui rend un objet (`dictionaryWithObjects:forKeys:count:`).
        send_id_ptr_ptr_usize(objects: *const Id, keys: *const Id, count: usize) -> Id
    );
    sender!(
        /// Méthode (objet, objet, sélecteur) qui rend un objet (`buttonWithTitle:target:action:`).
        send_id_id_id_sel(a: Id, b: Id, c: Sel) -> Id
    );
    sender!(
        /// Méthode à un sélecteur qui rend rien (`setAction:`).
        send_void_sel(a: Sel)
    );
    sender!(
        /// Méthode (`float`, `NSInteger`) qui rend rien (`setContentHuggingPriority:forOrientation:`).
        send_void_f32_isize(a: f32, b: isize)
    );
    sender!(
        /// Méthode à un `NSSize` qui rend rien (`setContentSize:`, `setFrameSize:`).
        send_void_size(size: super::api::CGSize)
    );
    sender!(
        /// Méthode sans argument qui rend un `NSSize` (`fittingSize`). Seize octets : rendus en
        /// registres sur arm64 comme sur x86_64 (pas de `objc_msgSend_stret`).
        send_size() -> super::api::CGSize
    );
    sender!(
        /// Méthode à un `NSEdgeInsets` qui rend rien (`setEdgeInsets:`).
        send_void_insets(insets: EdgeInsets)
    );
    sender!(
        /// Méthode (`NSRect`, objet, `NSInteger`) qui rend rien
        /// (`showRelativeToRect:ofView:preferredEdge:`). Structure en argument : sans risque.
        send_void_rect_id_isize(rect: super::api::CGRect, view: Id, edge: isize)
    );
    sender!(
        /// Méthode à un `NSRect` qui rend un objet (`bitmapImageRepForCachingDisplayInRect:`).
        send_id_rect(rect: super::api::CGRect) -> Id
    );
    sender!(
        /// Méthode (`NSRect`, objet) qui rend rien (`cacheDisplayInRect:toBitmapImageRep:`).
        send_void_rect_id(rect: super::api::CGRect, a: Id)
    );
    sender!(
        /// Méthode (`NSUInteger`, objet) qui rend un objet (`representationUsingType:properties:`).
        send_id_usize_id(a: usize, b: Id) -> Id
    );
    sender!(
        /// Méthode (objet, `BOOL`) qui rend un `BOOL` (`writeToFile:atomically:`).
        send_bool_id_bool(a: Id, b: i8) -> i8
    );
    sender!(
        /// Méthode (`NSTimeInterval`, objet, sélecteur, objet, `BOOL`) qui rend un objet
        /// (`scheduledTimerWithTimeInterval:target:selector:userInfo:repeats:`).
        #[allow(clippy::too_many_arguments)] // la signature de la méthode Objective-C
        send_id_f64_id_sel_id_bool(a: f64, b: Id, c: Sel, d: Id, e: i8) -> Id
    );
}

/// `NSEdgeInsets` (haut, gauche, bas, droite).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgeInsets {
    pub top: f64,
    pub left: f64,
    pub bottom: f64,
    pub right: f64,
}

#[cfg(test)]
mod tests {
    use super::super::fake::FakeLoader;
    use super::*;

    #[test]
    fn le_runtime_absent_est_une_erreur_explicite() {
        let mut loader = FakeLoader::default();
        loader.missing_libraries.insert("libobjc");
        let error = Objc::load(&mut loader).expect_err("libobjc absent");
        assert!(
            error.to_string().starts_with("libobjc introuvable"),
            "{error}"
        );

        let mut loader = FakeLoader::default();
        loader
            .missing_symbols
            .insert("objc_autoreleasePoolPush".into());
        let error = Objc::load(&mut loader).expect_err("symbole absent");
        assert!(
            error.to_string().contains("objc_autoreleasePoolPush"),
            "{error}"
        );
    }

    #[test]
    fn messages_d_erreur_des_classes_et_methodes() {
        let class = LoadError::Class {
            class: "SCScreenshotManager".into(),
        };
        assert_eq!(
            class.to_string(),
            "classe Objective-C SCScreenshotManager absente : version de macOS trop ancienne ?"
        );
        let selector = LoadError::Selector {
            class: "SCScreenshotManager".into(),
            selector: "captureSampleBufferWithFilter:configuration:completionHandler:".into(),
        };
        assert!(
            selector
                .to_string()
                .contains("captureSampleBufferWithFilter")
        );
    }
}
