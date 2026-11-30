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
//! Depuis la maquette « Barre système » (ADR 0021, 1b), un clic sur l'icône ouvre un **popover**
//! ([`super::popover`]) : `rmmToggle:` (bouton de l'icône), `rmmButton:` (boutons du popover, par
//! leur identifiant), `rmmTick:` (minuterie d'une seconde : chronos, fermeture du récapitulatif).
//! Si une classe ou méthode du popover manque, l'icône garde le menu.
//!
//! L'application est un « accessoire » (`NSApplicationActivationPolicyAccessory`) : pas d'icône dans
//! le Dock ni de menu d'application, seulement l'icône de la barre des menus.
//!
//! [`local_time`] (heure locale d'un instant, `localtime_r` de la libc) est ici parce que c'est du
//! code `unsafe`.

use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use super::objc::{Id, NO, Objc, Sel, YES};
use super::popover::{Content, Popover, PopoverKit};
use super::{Library, LoadError, Loader, api, function};
use crate::menubar::popover::{EndSummary, IconState, Machine, SUMMARY_SECONDS, icon};
use crate::menubar::{Lang, MenuEntry, MenuModel, MenuState};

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
    /// État courant et langue (popover).
    fn state(&self) -> (MenuState, Lang);
    /// Récapitulatif d'une session finie, à montrer une fois.
    fn take_summary(&self) -> Option<EndSummary>;
    /// « Tout terminer ».
    fn end_all(&self);
}

/// Instant présent, en secondes Unix.
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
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
    /// Popover disponible (sinon : menu).
    popover: Option<PopoverKit>,
}

/// Icône installée, lue par les méthodes de la classe déclarée (fonctions C sans contexte).
struct Installed {
    objc: Objc,
    host: Arc<dyn MenuHost>,
    /// `RMMStatusController` (jamais libéré : vit autant que le processus).
    controller: usize,
    /// `NSStatusItem` (retenu, jamais libéré).
    item: usize,
    /// Popover (absent : menu).
    popover: Option<Popover>,
    /// Fermeture automatique du récapitulatif affiché (secondes Unix).
    summary_until: Mutex<Option<i64>>,
    /// Image PNG du popover écrite à chaque rendu (`RMM_MENUBAR_SNAPSHOT`, aide au réglage).
    snapshot: Option<String>,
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
        let popover = match PopoverKit::load(loader, objc) {
            Ok(kit) => Some(kit),
            Err(error) => {
                tracing::warn!(%error, "popover indisponible : l'icône garde le menu");
                None
            }
        };
        Ok(Self {
            objc,
            classes,
            popover,
        })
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
        let popover = match self.popover.map(PopoverKit::create) {
            Some(Ok(popover)) => {
                objc.pool(|| self.attach(item, controller));
                Some(popover)
            }
            Some(Err(error)) => {
                tracing::warn!(%error, "popover impossible à créer : l'icône garde le menu");
                None
            }
            None => None,
        };
        let installed = Installed {
            objc,
            host,
            controller: controller as usize,
            item: item as usize,
            popover,
            summary_until: Mutex::default(),
            snapshot: std::env::var("RMM_MENUBAR_SNAPSHOT").ok(),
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

    /// Le bouton de l'icône ouvre le popover ; minuterie d'une seconde. Dans une réserve.
    fn attach(&self, item: Id, controller: Id) {
        let objc = self.objc;
        let Ok(timer_class) = objc.class(c"NSTimer") else {
            return;
        };
        // SAFETY: `item` est le NSStatusItem retenu, `controller` le contrôleur (jamais libéré) ;
        // `-button`, `-setTarget:` (objet), `-setAction:` (SEL) ;
        // `+scheduledTimerWithTimeInterval:target:selector:userInfo:repeats:` (retenu par la
        // boucle d'événements, qui retient aussi sa cible).
        unsafe {
            let button = objc.send_id(item, objc.sel(c"button"));
            if !button.is_null() {
                objc.send_void_id(button, objc.sel(c"setTarget:"), controller);
                objc.send_void_sel(button, objc.sel(c"setAction:"), objc.sel(c"rmmToggle:"));
            }
            objc.send_id_f64_id_sel_id_bool(
                timer_class,
                objc.sel(c"scheduledTimerWithTimeInterval:target:selector:userInfo:repeats:"),
                1.0,
                controller,
                objc.sel(c"rmmTick:"),
                std::ptr::null_mut(),
                YES,
            );
        }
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
        let toggle: extern "C" fn(Id, Sel, Id) = on_toggle;
        let button: extern "C" fn(Id, Sel, Id) = on_button;
        let tick: extern "C" fn(Id, Sel, Id) = on_tick;
        for (selector, implementation) in [
            (c"rmmRefresh:", refresh as *const c_void),
            (c"rmmEndSession:", end_session as *const c_void),
            (c"rmmToggle:", toggle as *const c_void),
            (c"rmmButton:", button as *const c_void),
            (c"rmmTick:", tick as *const c_void),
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
    let objc = installed.objc;
    objc.pool(|| {
        let result = match &installed.popover {
            Some(popover) => installed.refresh_popover(popover),
            None => installed.apply(&installed.host.model()),
        };
        if let Err(error) = result {
            tracing::warn!(%error, "icône de la barre des menus non mise à jour");
        }
    });
}

/// `-[RMMStatusController rmmToggle:]` : clic sur l'icône.
extern "C" fn on_toggle(_this: Id, _cmd: Sel, _sender: Id) {
    let Some(installed) = INSTALLED.get() else {
        return;
    };
    let Some(popover) = &installed.popover else {
        return;
    };
    installed.objc.pool(|| {
        if popover.is_shown() {
            popover.close();
            return;
        }
        installed.clear_summary();
        if let Err(error) = installed.show_sessions(popover) {
            tracing::warn!(%error, "popover non affiché");
        }
    });
}

/// `-[RMMStatusController rmmButton:]` : bouton du popover, selon son identifiant.
extern "C" fn on_button(_this: Id, _cmd: Sel, sender: Id) {
    let Some(installed) = INSTALLED.get() else {
        return;
    };
    if sender.is_null() {
        return;
    }
    let objc = installed.objc;
    let identifier = objc.pool(|| {
        // SAFETY: `sender` est le NSButton cliqué ; `-identifier` rend la NSString posée par le
        // popover, ou nil.
        let identifier = unsafe { objc.send_id(sender, objc.sel(c"identifier")) };
        objc.string_value(identifier)
    });
    match identifier.as_deref() {
        Some("end-all") => installed.host.end_all(),
        Some("ok") => {
            installed.clear_summary();
            if let Some(popover) = &installed.popover {
                popover.close();
            }
        }
        Some(session_id) => installed.host.end_session(session_id),
        None => {}
    }
}

/// `-[RMMStatusController rmmTick:]` : chaque seconde.
extern "C" fn on_tick(_this: Id, _cmd: Sel, _timer: Id) {
    let Some(installed) = INSTALLED.get() else {
        return;
    };
    let Some(popover) = &installed.popover else {
        return;
    };
    let now = now();
    installed.objc.pool(|| {
        let until = *installed
            .summary_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if until.is_some_and(|until| now >= until) {
            installed.clear_summary();
            popover.close();
        } else if popover.is_shown() {
            popover.tick(now);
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
    fn clear_summary(&self) {
        *self
            .summary_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn summary_shown(&self) -> bool {
        self.summary_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    fn button(&self) -> Id {
        let objc = self.objc;
        // SAFETY: `item` est le NSStatusItem retenu ; `-button` rend son bouton ou nil.
        unsafe { objc.send_id(self.item as Id, objc.sel(c"button")) }
    }

    /// Rend les sessions dans le popover et l'affiche.
    fn show_sessions(&self, popover: &Popover) -> Result<(), LoadError> {
        self.render_sessions(popover)?;
        let button = self.button();
        if button.is_null() {
            return Err(class_error("NSStatusBarButton (absent)"));
        }
        popover.show(button)
    }

    fn render_sessions(&self, popover: &Popover) -> Result<(), LoadError> {
        let (state, lang) = self.host.state();
        let model = crate::menubar::popover::popover(&state, lang, Machine::Mac);
        popover.render(
            Content::Sessions(&model),
            self.controller as Id,
            self.objc.sel(c"rmmButton:"),
            now(),
        )?;
        if let Some(path) = &self.snapshot
            && let Err(error) = popover.snapshot(path)
        {
            tracing::warn!(%error, "image du popover non écrite");
        }
        Ok(())
    }

    /// Icône, puis récapitulatif à montrer, ou popover ouvert mis à jour.
    fn refresh_popover(&self, popover: &Popover) -> Result<(), LoadError> {
        let (state, lang) = self.host.state();
        let status = icon(&state, lang);
        let button = self.button();
        if !button.is_null() {
            let objc = self.objc;
            let kit = popover.kit();
            let image = status_image(&objc, &status.tooltip)?;
            let tooltip = ns_string(&objc, &status.tooltip)?;
            // SAFETY: `button` vivant ; `-setImage:`, `-setToolTip:` (objets) ; `-setTemplate:`
            // (BOOL) sur une NSImage.
            unsafe {
                if !image.is_null() {
                    objc.send_void_bool(image, objc.sel(c"setTemplate:"), YES);
                    objc.send_void_id(button, objc.sel(c"setImage:"), image);
                }
                objc.send_void_id(button, objc.sel(c"setToolTip:"), tooltip);
            }
            let badge = status
                .badge
                .as_ref()
                .map(|(text, tint)| (text.as_str(), *tint));
            if image.is_null() && badge.is_none() {
                kit.set_badge(button, Some(("RMM", crate::menubar::popover::Tint::Gray)))?;
            } else {
                kit.set_badge(button, badge)?;
            }
            kit.set_disabled_look(button, status.state == IconState::Offline);
        }

        if let Some(summary) = self.host.take_summary() {
            popover.render(
                Content::Summary(&summary),
                self.controller as Id,
                self.objc.sel(c"rmmButton:"),
                now(),
            )?;
            if let Some(path) = &self.snapshot
                && let Err(error) = popover.snapshot(path)
            {
                tracing::warn!(%error, "image du popover non écrite");
            }
            *self
                .summary_until
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(now() + SUMMARY_SECONDS);
            if !popover.is_shown() && !button.is_null() {
                popover.show(button)?;
            }
            return Ok(());
        }
        if (popover.is_shown() && !self.summary_shown()) || self.snapshot.is_some() {
            self.render_sessions(popover)?;
        }
        Ok(())
    }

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

/// Symboles SF Symbols de l'icône, du préféré au repli.
const STATUS_SYMBOLS: [&CStr; 2] = [c"lifepreserver", c"desktopcomputer"];

/// Image de l'icône : le premier symbole connu de [`STATUS_SYMBOLS`] (autoreleased), ou nil.
fn status_image(objc: &Objc, description: &str) -> Result<Id, LoadError> {
    let class = objc.class(c"NSImage")?;
    let description = ns_string(objc, description)?;
    for symbol in STATUS_SYMBOLS {
        let name = objc.string(symbol)?;
        // SAFETY: `+[NSImage imageWithSystemSymbolName:accessibilityDescription:]` (deux
        // NSString) rend une image autoreleased, ou nil pour un symbole inconnu.
        let image = unsafe {
            objc.send_id_id_id(
                class,
                objc.sel(c"imageWithSystemSymbolName:accessibilityDescription:"),
                name,
                description,
            )
        };
        if !image.is_null() {
            return Ok(image);
        }
    }
    Ok(std::ptr::null_mut())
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
