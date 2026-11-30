//! Icône de la barre des menus (ADR 0021) : `NSStatusItem` d'AppKit chargé à l'exécution, son menu,
//! et une classe Objective-C **déclarée à l'exécution** (`RMMStatusController`, sous-classe de
//! `NSObject`) qui reçoit deux messages sur le fil principal :
//!
//! - `rmmRefresh:` : redessine l'icône et le menu d'après [`MenuHost::model`] ; envoyé par le fil
//!   de lecture par `performSelectorOnMainThread:withObject:waitUntilDone:` (AppKit ne se touche
//!   que depuis le fil principal) ;
//! - `rmmEndSession:` : action des lignes « Mettre fin à cette session » ; l'identifiant de la
//!   session est l'objet représenté par la ligne (`representedObject`, une `NSString`).
//!
//! L'application est un « accessoire » (`NSApplicationActivationPolicyAccessory`) : pas d'icône dans
//! le Dock ni de menu d'application, seulement l'icône de la barre des menus.
//!
//! [`local_time`] (heure locale d'un instant, `localtime_r` de la libc) est ici parce que c'est du
//! code `unsafe`.

use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::{Arc, OnceLock};

use super::objc::{Id, NO, Objc, Sel, YES};
use super::{Library, LoadError, Loader, api, function};
use crate::menubar::{MenuEntry, MenuModel};

/// `NSApplicationActivationPolicyAccessory`.
const ACTIVATION_POLICY_ACCESSORY: isize = 1;
/// `NSVariableStatusItemLength`.
const VARIABLE_LENGTH: f64 = -1.0;
/// Nom de la classe déclarée à l'exécution.
const CONTROLLER_CLASS: &CStr = c"RMMStatusController";
/// Encodage Objective-C des deux méthodes : `void (id self, SEL _cmd, id argument)`.
const METHOD_TYPES: &CStr = c"v@:@";

/// Ce que l'icône montre, et ce que devient un clic.
pub trait MenuHost: Send + Sync + 'static {
    /// Icône et menu à afficher maintenant (appelé sur le fil principal).
    fn model(&self) -> MenuModel;
    /// L'utilisateur a demandé la fin de la session `session_id` (fil principal).
    fn end_session(&self, session_id: &str);
}

/// Fonctions du runtime qui déclarent une classe.
#[derive(Debug, Clone, Copy)]
struct ClassRuntime {
    allocate_class_pair: unsafe extern "C" fn(Id, *const c_char, usize) -> Id,
    register_class_pair: unsafe extern "C" fn(Id),
    add_method: unsafe extern "C" fn(Id, Sel, *const c_void, *const c_char) -> i8,
}

/// AppKit et le runtime, chargés ; rien n'est encore affiché.
#[derive(Debug, Clone, Copy)]
pub struct StatusBar {
    objc: Objc,
    classes: ClassRuntime,
}

/// Icône installée, lue par les méthodes de la classe déclarée (fonctions C sans contexte).
struct Installed {
    objc: Objc,
    host: Arc<dyn MenuHost>,
    /// `RMMStatusController` (jamais libéré : vit autant que le processus).
    controller: usize,
    /// `NSStatusItem` (retenu, jamais libéré).
    item: usize,
}

static INSTALLED: OnceLock<Installed> = OnceLock::new();

/// Demandes au fil principal, depuis n'importe quel fil.
#[derive(Debug, Clone, Copy)]
pub struct Notifier {
    objc: Objc,
    controller: usize,
    app: usize,
}

impl StatusBar {
    /// Charge AppKit et vérifie classes et méthodes avant tout appel (macOS 11 et suivants pour
    /// les symboles SF Symbols).
    pub fn load(loader: &mut dyn Loader) -> Result<Self, LoadError> {
        let objc = Objc::load(loader)?;
        api::load_appkit(loader)?;
        // SAFETY: signatures de `objc/runtime.h` (`Class` et `id` sont des pointeurs, `IMP` un
        // pointeur de fonction, `BOOL` un octet).
        let classes = unsafe {
            ClassRuntime {
                allocate_class_pair: function(loader, Library::Objc, "objc_allocateClassPair")?,
                register_class_pair: function(loader, Library::Objc, "objc_registerClassPair")?,
                add_method: function(loader, Library::Objc, "class_addMethod")?,
            }
        };
        for (class, method) in [
            (c"NSApplication", c"sharedApplication"),
            (c"NSStatusBar", c"systemStatusBar"),
            (
                c"NSImage",
                c"imageWithSystemSymbolName:accessibilityDescription:",
            ),
            (c"NSMenuItem", c"separatorItem"),
            (c"NSLocale", c"preferredLanguages"),
        ] {
            let found = objc.class(class)?;
            objc.require_class_method(found, class, method)?;
        }
        objc.class(c"NSMenu")?;
        Ok(Self { objc, classes })
    }

    /// Première langue préférée de l'utilisateur (`fr-FR`…), s'il y en a une.
    pub fn preferred_language(&self) -> Option<String> {
        let objc = self.objc;
        objc.pool(|| {
            let class = objc.class(c"NSLocale").ok()?;
            // SAFETY: `+[NSLocale preferredLanguages]` rend un NSArray de NSString (autoreleased) ;
            // `-firstObject` rend son premier élément ou nil.
            let first = unsafe {
                let languages = objc.send_id(class, objc.sel(c"preferredLanguages"));
                if languages.is_null() {
                    return None;
                }
                objc.send_id(languages, objc.sel(c"firstObject"))
            };
            objc.string_value(first)
        })
    }

    /// Crée l'application accessoire, la classe et l'icône, puis l'affiche une première fois.
    /// Une seule fois par processus. À appeler sur le fil principal.
    pub fn install(&self, host: Arc<dyn MenuHost>) -> Result<Notifier, LoadError> {
        let objc = self.objc;
        let (app, controller, item) = objc.pool(|| -> Result<(Id, Id, Id), LoadError> {
            let app_class = objc.class(c"NSApplication")?;
            // SAFETY: `+[NSApplication sharedApplication]` rend l'application (créée au premier
            // appel, sur le fil principal) ; `-setActivationPolicy:(NSInteger) -> BOOL`.
            let app = unsafe {
                let app = objc.send_id(app_class, objc.sel(c"sharedApplication"));
                if !app.is_null() {
                    objc.send_bool_isize(
                        app,
                        objc.sel(c"setActivationPolicy:"),
                        ACTIVATION_POLICY_ACCESSORY,
                    );
                }
                app
            };
            if app.is_null() {
                return Err(class_error("NSApplication (sharedApplication a rendu nil)"));
            }
            let controller = objc.new_object(self.controller_class()?)?;
            let bar_class = objc.class(c"NSStatusBar")?;
            // SAFETY: `+[NSStatusBar systemStatusBar]` puis
            // `-statusItemWithLength:(CGFloat) -> NSStatusItem *` (autoreleased : retenu aussitôt).
            let item = unsafe {
                let bar = objc.send_id(bar_class, objc.sel(c"systemStatusBar"));
                if bar.is_null() {
                    return Err(class_error("NSStatusBar (barre des menus absente)"));
                }
                objc.send_id_f64(bar, objc.sel(c"statusItemWithLength:"), VARIABLE_LENGTH)
            };
            if item.is_null() {
                return Err(class_error(
                    "NSStatusItem (statusItemWithLength: a rendu nil)",
                ));
            }
            Ok((app, controller, objc.retain(item)))
        })?;
        let installed = Installed {
            objc,
            host,
            controller: controller as usize,
            item: item as usize,
        };
        if INSTALLED.set(installed).is_err() {
            return Err(class_error("RMMStatusController (icône déjà installée)"));
        }
        refresh();
        Ok(Notifier {
            objc,
            controller: controller as usize,
            app: app as usize,
        })
    }

    /// Boucle d'événements d'AppKit (`-[NSApplication run]`) : ne rend la main qu'à l'arrêt de
    /// l'application. À appeler sur le fil principal, après [`StatusBar::install`].
    pub fn run(&self) -> Result<(), LoadError> {
        let objc = self.objc;
        let app_class = objc.class(c"NSApplication")?;
        // SAFETY: `+sharedApplication` (déjà créée par `install`) puis `-run` (void).
        unsafe {
            let app = objc.send_id(app_class, objc.sel(c"sharedApplication"));
            if app.is_null() {
                return Err(class_error("NSApplication (sharedApplication a rendu nil)"));
            }
            objc.send_void(app, objc.sel(c"run"));
        }
        Ok(())
    }

    /// Déclare `RMMStatusController` (ou la reprend si elle existe déjà).
    fn controller_class(&self) -> Result<Id, LoadError> {
        let objc = self.objc;
        let superclass = objc.class(c"NSObject")?;
        // SAFETY: `objc_allocateClassPair(Class, const char *, size_t)` ; rend NULL si le nom est
        // déjà pris.
        let class =
            unsafe { (self.classes.allocate_class_pair)(superclass, CONTROLLER_CLASS.as_ptr(), 0) };
        if class.is_null() {
            return objc.class(CONTROLLER_CLASS);
        }
        let refresh: extern "C" fn(Id, Sel, Id) = on_refresh;
        let end_session: extern "C" fn(Id, Sel, Id) = on_end_session;
        for (selector, implementation) in [
            (c"rmmRefresh:", refresh as *const c_void),
            (c"rmmEndSession:", end_session as *const c_void),
        ] {
            // SAFETY: `class_addMethod(Class, SEL, IMP, const char *types) -> BOOL` sur une classe
            // allouée et pas encore enregistrée ; l'implémentation a exactement la signature
            // décrite par `METHOD_TYPES` (`void (id, SEL, id)`).
            let added = unsafe {
                (self.classes.add_method)(
                    class,
                    objc.sel(selector),
                    implementation,
                    METHOD_TYPES.as_ptr(),
                )
            };
            if added == NO {
                return Err(LoadError::Selector {
                    class: CONTROLLER_CLASS.to_string_lossy().into_owned(),
                    selector: selector.to_string_lossy().into_owned(),
                });
            }
        }
        // SAFETY: classe allouée par `objc_allocateClassPair`, enregistrée une seule fois.
        unsafe { (self.classes.register_class_pair)(class) };
        Ok(class)
    }
}

impl Notifier {
    /// Redessine l'icône sur le fil principal (sans attendre).
    pub fn refresh(&self) {
        self.on_main_thread(self.controller, c"rmmRefresh:");
    }

    /// Arrête l'application (`-[NSApplication terminate:]` sur le fil principal).
    pub fn quit(&self) {
        self.on_main_thread(self.app, c"terminate:");
    }

    fn on_main_thread(&self, target: usize, selector: &CStr) {
        let objc = self.objc;
        objc.pool(|| {
            // SAFETY: `target` est un objet vivant pour toute la vie du processus (contrôleur ou
            // application, jamais libérés) ; `-performSelectorOnMainThread:withObject:
            // waitUntilDone:(SEL, id, BOOL)` de `NSObject` se demande depuis n'importe quel fil,
            // et la méthode visée prend un objet (nil ici).
            unsafe {
                objc.send_void_sel_id_bool(
                    target as Id,
                    objc.sel(c"performSelectorOnMainThread:withObject:waitUntilDone:"),
                    objc.sel(selector),
                    std::ptr::null_mut(),
                    NO,
                );
            }
        });
    }
}

/// Redessine l'icône (fil principal).
fn refresh() {
    let Some(installed) = INSTALLED.get() else {
        return;
    };
    let model = installed.host.model();
    let objc = installed.objc;
    objc.pool(|| {
        if let Err(error) = installed.apply(&model) {
            tracing::warn!(%error, "icône de la barre des menus non mise à jour");
        }
    });
}

/// `-[RMMStatusController rmmRefresh:]`.
extern "C" fn on_refresh(_this: Id, _cmd: Sel, _argument: Id) {
    refresh();
}

/// `-[RMMStatusController rmmEndSession:]` : `sender` est la ligne du menu cliquée.
extern "C" fn on_end_session(_this: Id, _cmd: Sel, sender: Id) {
    let Some(installed) = INSTALLED.get() else {
        return;
    };
    if sender.is_null() {
        return;
    }
    let objc = installed.objc;
    let session_id = objc.pool(|| {
        // SAFETY: `sender` est le NSMenuItem cliqué, vivant pendant l'action ;
        // `-representedObject` rend l'objet posé par `apply` (une NSString) ou nil.
        let represented = unsafe { objc.send_id(sender, objc.sel(c"representedObject")) };
        objc.string_value(represented)
    });
    if let Some(session_id) = session_id {
        installed.host.end_session(&session_id);
    }
}

impl Installed {
    /// Applique `model` : image (ou titre de repli), bulle d'aide, menu reconstruit. Dans une
    /// réserve d'objets, sur le fil principal.
    fn apply(&self, model: &MenuModel) -> Result<(), LoadError> {
        let objc = self.objc;
        let item = self.item as Id;
        // SAFETY: `item` est le NSStatusItem retenu par `install` ; `-button` rend son bouton
        // (NSStatusBarButton) ou nil.
        let button = unsafe { objc.send_id(item, objc.sel(c"button")) };
        if !button.is_null() {
            let image = self.symbol(model)?;
            let tooltip = ns_string(&objc, &model.tooltip)?;
            // SAFETY: `button` est vivant ; `-setImage:`, `-setTitle:`, `-setToolTip:` prennent un
            // objet (nil accepté pour l'image) ; `-setTemplate:(BOOL)` sur une NSImage.
            unsafe {
                if image.is_null() {
                    let title = ns_string(&objc, model.icon.fallback_title())?;
                    objc.send_void_id(button, objc.sel(c"setImage:"), std::ptr::null_mut());
                    objc.send_void_id(button, objc.sel(c"setTitle:"), title);
                } else {
                    objc.send_void_bool(image, objc.sel(c"setTemplate:"), YES);
                    objc.send_void_id(button, objc.sel(c"setImage:"), image);
                    objc.send_void_id(button, objc.sel(c"setTitle:"), objc.string(c"")?);
                }
                objc.send_void_id(button, objc.sel(c"setToolTip:"), tooltip);
            }
        }

        let menu = self.menu(model)?;
        // SAFETY: `-[NSStatusItem setMenu:]` retient le menu ; notre référence (alloc) est rendue
        // juste après.
        unsafe { objc.send_void_id(item, objc.sel(c"setMenu:"), menu) };
        objc.release(menu);
        Ok(())
    }

    /// Image SF Symbols de l'icône (autoreleased), ou nil si le symbole manque.
    fn symbol(&self, model: &MenuModel) -> Result<Id, LoadError> {
        let objc = self.objc;
        let class = objc.class(c"NSImage")?;
        let name = objc.string(model.icon.symbol())?;
        let description = ns_string(&objc, &model.tooltip)?;
        // SAFETY: `+[NSImage imageWithSystemSymbolName:accessibilityDescription:]` (deux NSString)
        // rend une image autoreleased, ou nil pour un symbole inconnu.
        Ok(unsafe {
            objc.send_id_id_id(
                class,
                objc.sel(c"imageWithSystemSymbolName:accessibilityDescription:"),
                name,
                description,
            )
        })
    }

    /// Menu de `model` (possédé : à libérer par l'appelant).
    fn menu(&self, model: &MenuModel) -> Result<Id, LoadError> {
        let objc = self.objc;
        let menu_class = objc.class(c"NSMenu")?;
        let item_class = objc.class(c"NSMenuItem")?;
        let empty = objc.string(c"")?;
        // SAFETY: `+alloc` puis `-initWithTitle:` (NSString) : menu possédé ;
        // `-setAutoenablesItems:(BOOL)` : l'état activé de chaque ligne est celui qu'on pose.
        let menu = unsafe {
            let allocated = objc.send_id(menu_class, objc.sel(c"alloc"));
            let menu = objc.send_id_id(allocated, objc.sel(c"initWithTitle:"), empty);
            if !menu.is_null() {
                objc.send_void_bool(menu, objc.sel(c"setAutoenablesItems:"), NO);
            }
            menu
        };
        if menu.is_null() {
            return Err(class_error("NSMenu (initWithTitle: a rendu nil)"));
        }
        for entry in &model.entries {
            let result = match entry {
                MenuEntry::Separator => {
                    // SAFETY: `+[NSMenuItem separatorItem]` (autoreleased) ; `-addItem:` le
                    // retient.
                    unsafe {
                        let separator = objc.send_id(item_class, objc.sel(c"separatorItem"));
                        if !separator.is_null() {
                            objc.send_void_id(menu, objc.sel(c"addItem:"), separator);
                        }
                    }
                    Ok(())
                }
                MenuEntry::Label(text) => self.add_item(menu, item_class, text, None),
                MenuEntry::EndSession { label, session_id } => {
                    self.add_item(menu, item_class, label, Some(&session_id.to_string()))
                }
            };
            if let Err(error) = result {
                objc.release(menu);
                return Err(error);
            }
        }
        Ok(menu)
    }

    /// Ajoute une ligne : texte non cliquable, ou action « Mettre fin » sur `session_id`.
    fn add_item(
        &self,
        menu: Id,
        item_class: Id,
        text: &str,
        session_id: Option<&str>,
    ) -> Result<(), LoadError> {
        let objc = self.objc;
        let title = ns_string(&objc, text)?;
        let key = objc.string(c"")?;
        let action = match session_id {
            Some(_) => objc.sel(c"rmmEndSession:"),
            None => std::ptr::null(),
        };
        // SAFETY: `+alloc` puis `-initWithTitle:action:keyEquivalent:(NSString, SEL, NSString)` :
        // ligne possédée (SEL nul : pas d'action).
        let line = unsafe {
            let allocated = objc.send_id(item_class, objc.sel(c"alloc"));
            objc.send_id_id_sel_id(
                allocated,
                objc.sel(c"initWithTitle:action:keyEquivalent:"),
                title,
                action,
                key,
            )
        };
        if line.is_null() {
            return Err(class_error(
                "NSMenuItem (initWithTitle:action:keyEquivalent: a rendu nil)",
            ));
        }
        let represented = match session_id {
            Some(id) => Some(ns_string(&objc, id)?),
            None => None,
        };
        // SAFETY: `line` est une ligne vivante que l'on possède ; `-setEnabled:(BOOL)`,
        // `-setTarget:` (référence faible : le contrôleur vit autant que le processus),
        // `-setRepresentedObject:` (retenu), `-setIndentationLevel:(NSInteger)`, puis
        // `-[NSMenu addItem:]` qui retient la ligne avant que notre référence soit rendue.
        unsafe {
            match represented {
                Some(represented) => {
                    objc.send_void_id(line, objc.sel(c"setTarget:"), self.controller as Id);
                    objc.send_void_id(line, objc.sel(c"setRepresentedObject:"), represented);
                    objc.send_void_isize(line, objc.sel(c"setIndentationLevel:"), 1);
                    objc.send_void_bool(line, objc.sel(c"setEnabled:"), YES);
                }
                None => objc.send_void_bool(line, objc.sel(c"setEnabled:"), NO),
            }
            objc.send_void_id(menu, objc.sel(c"addItem:"), line);
        }
        objc.release(line);
        Ok(())
    }
}

/// `NSString` (autoreleased) d'un texte quelconque ; un caractère nul est retiré.
fn ns_string(objc: &Objc, text: &str) -> Result<Id, LoadError> {
    let text = CString::new(text.replace('\0', ""))
        .map_err(|_| class_error("NSString (caractère nul)"))?;
    objc.string(&text)
}

fn class_error(detail: &str) -> LoadError {
    LoadError::Class {
        class: detail.to_owned(),
    }
}

/// Heure et minute locales de l'instant Unix `unix` (fuseau du poste), par `localtime_r`.
pub fn local_time(unix: i64) -> Option<(u8, u8)> {
    let time = libc::time_t::try_from(unix).ok()?;
    // SAFETY: `libc::tm` est une structure C de champs entiers et d'un pointeur : la valeur nulle
    // est valide.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: `localtime_r` lit `time` et écrit dans `tm`, deux emplacements valides et distincts
    // pour la durée de l'appel ; réentrant (pas d'état global partagé).
    let result = unsafe { libc::localtime_r(&time, &mut tm) };
    if result.is_null() {
        return None;
    }
    Some((
        u8::try_from(tm.tm_hour).ok()?,
        u8::try_from(tm.tm_min).ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::super::fake::FakeLoader;
    use super::*;

    #[test]
    fn hors_de_macos_appkit_est_introuvable() {
        let mut loader = super::super::DynamicLoader::new();
        let error = StatusBar::load(&mut loader).expect_err("pas d'AppKit sous Linux");
        assert!(error.to_string().contains("introuvable"), "{error}");
    }

    #[test]
    fn une_fonction_du_runtime_absente_est_nommee() {
        let mut loader = FakeLoader::default();
        loader
            .missing_symbols
            .insert("objc_allocateClassPair".into());
        let error = StatusBar::load(&mut loader).expect_err("symbole absent");
        assert!(
            error.to_string().contains("objc_allocateClassPair"),
            "{error}"
        );
    }

    #[test]
    fn l_heure_locale_d_un_instant_est_lisible() {
        let (hour, minute) = local_time(1_700_000_000).expect("heure");
        assert!(hour < 24 && minute < 60);
        // Les minutes ne dépendent pas du fuseau (à quelques fuseaux décalés de 30 ou 45 min près).
        assert!([13, 43, 58, 28].contains(&minute), "{minute}");
    }
}
