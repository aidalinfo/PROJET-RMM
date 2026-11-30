//! Popover de l'icône (maquette « Barre système » 1b et 2e, ADR 0021) : `NSPopover` dont la vue est
//! construite en Auto Layout (`NSStackView`), à partir d'un [`PopoverModel`] ou d'un
//! [`EndSummary`]. Fil principal seulement.
//!
//! - Couleurs **système** seulement (`labelColor`, `systemRedColor`…) : elles suivent le mode clair
//!   ou sombre. Fonds arrondis par `NSBox` « custom » (`fillColor`, `cornerRadius`), pas par un
//!   calque.
//! - Aucune méthode qui rend une structure de plus de seize octets (`frame`, `bounds`) : sur
//!   x86_64 elle passerait par `objc_msgSend_stret`. `fittingSize` (seize octets) est sûr.
//! - Les boutons portent leur cible et leur action (`rmmButton:` du contrôleur) et un identifiant
//!   (`end-all`, `ok`, ou l'identifiant de la session).
//! - Les champs du chrono sont gardés (adresse et heure d'ouverture) pour la mise à jour de chaque
//!   seconde ; la liste est remplacée **avant** que l'ancienne vue soit libérée.

use std::ffi::{CStr, CString};
use std::sync::Mutex;

use super::api::{CGRect, CGSize};
use super::objc::{EdgeInsets, Id, NO, Objc, Sel, YES};
use super::{Library, LoadError, Loader, api, data};
use crate::menubar::popover::{Avatar, Card, EndSummary, Glyph, PopoverModel, Tint, elapsed};

/// Largeur du popover (maquette : 360 points).
const WIDTH: f64 = 360.0;
/// Marges intérieures gauche et droite du popover.
const SIDE: f64 = 12.0;
/// `NSUserInterfaceLayoutOrientation`.
const HORIZONTAL: isize = 0;
const VERTICAL: isize = 1;
/// `NSLayoutAttribute` (alignement d'une pile).
const ALIGN_CENTER_Y: isize = 10;
const ALIGN_LEADING: isize = 5;
/// `NSStackViewDistributionFill`.
const DISTRIBUTION_FILL: isize = 0;
/// `NSBoxCustom`, `NSBoxSeparator`, `NSNoTitle`.
const BOX_CUSTOM: usize = 4;
const BOX_SEPARATOR: usize = 2;
const NO_TITLE: usize = 0;
/// `NSPopoverBehaviorTransient`.
const TRANSIENT: isize = 1;
/// `NSRectEdgeMinY` : sous l'icône.
const EDGE_MIN_Y: isize = 1;
/// `NSControlSizeSmall`.
const CONTROL_SMALL: usize = 1;
/// `NSLineBreakByTruncatingTail`.
const TRUNCATE_TAIL: usize = 4;
/// `NSTextAlignmentCenter` : 2 sous x86_64, 1 sous arm64 (valeurs d'iOS).
#[cfg(target_arch = "x86_64")]
const TEXT_CENTER: isize = 2;
#[cfg(not(target_arch = "x86_64"))]
const TEXT_CENTER: isize = 1;
/// `NSBitmapImageFileTypePNG`.
const PNG: usize = 4;
/// Graisses (`NSFontWeight`).
const REGULAR: f64 = 0.0;
const MEDIUM: f64 = 0.23;
const SEMIBOLD: f64 = 0.3;
/// Priorité basse (`NSLayoutPriorityDefaultLow` = 250) : l'élément s'étire dans sa rangée.
const LOW_PRIORITY: f32 = 250.0;
/// Priorité haute (`NSLayoutPriorityDefaultHigh` = 750) : l'élément garde sa largeur.
const HIGH_PRIORITY: f32 = 750.0;

/// Classes et symboles AppKit du popover, vérifiés au chargement.
#[derive(Debug, Clone, Copy)]
pub struct PopoverKit {
    objc: Objc,
    /// `NSForegroundColorAttributeName`, `NSFontAttributeName` (constantes `NSString *`).
    foreground_key: Id,
    font_key: Id,
}

// SAFETY: `foreground_key` et `font_key` sont des constantes immortelles d'AppKit ; le reste est
// fait de pointeurs de fonction. Utilisé sur le fil principal seulement.
unsafe impl Send for PopoverKit {}
// SAFETY: idem.
unsafe impl Sync for PopoverKit {}

/// Popover installé, et les champs du chrono.
pub struct Popover {
    kit: PopoverKit,
    popover: usize,
    chronos: Mutex<Vec<(usize, i64)>>,
}

impl PopoverKit {
    /// Vérifie classes et méthodes (macOS 11 et suivants) ; une absence → repli sur le menu.
    pub fn load(loader: &mut dyn Loader, objc: Objc) -> Result<Self, LoadError> {
        api::load_appkit(loader)?;
        for (class, method) in [
            (c"NSStackView", c"stackViewWithViews:"),
            (c"NSTextField", c"labelWithString:"),
            (c"NSButton", c"buttonWithTitle:target:action:"),
            (c"NSImageView", c"imageViewWithImage:"),
            (c"NSFont", c"systemFontOfSize:weight:"),
            (c"NSFont", c"monospacedDigitSystemFontOfSize:weight:"),
            (c"NSColor", c"systemRedColor"),
            (c"NSColor", c"secondaryLabelColor"),
            (
                c"NSImageSymbolConfiguration",
                c"configurationWithPointSize:weight:",
            ),
            (c"NSArray", c"arrayWithObjects:count:"),
            (c"NSDictionary", c"dictionaryWithObjects:forKeys:count:"),
            (
                c"NSTimer",
                c"scheduledTimerWithTimeInterval:target:selector:userInfo:repeats:",
            ),
        ] {
            let found = objc.class(class)?;
            objc.require_class_method(found, class, method)?;
        }
        for (class, method) in [
            (c"NSPopover", c"showRelativeToRect:ofView:preferredEdge:"),
            (c"NSBox", c"setFillColor:"),
            (c"NSImageView", c"setContentTintColor:"),
            (c"NSImage", c"imageWithSymbolConfiguration:"),
            (c"NSView", c"widthAnchor"),
            (c"NSStatusBarButton", c"setAppearsDisabled:"),
        ] {
            require_instance_method(&objc, class, method)?;
        }
        objc.class(c"NSViewController")?;
        let key = |loader: &mut dyn Loader, name: &str| -> Result<Id, LoadError> {
            let address = data(loader, Library::AppKit, name)?;
            // SAFETY: `address` est l'adresse d'une constante `NSString * const` exportée par
            // AppKit (chargé, jamais déchargé) : on lit le pointeur qu'elle contient.
            Ok(unsafe { *address.cast::<Id>() })
        };
        Ok(Self {
            objc,
            foreground_key: key(loader, "NSForegroundColorAttributeName")?,
            font_key: key(loader, "NSFontAttributeName")?,
        })
    }

    pub fn objc(&self) -> Objc {
        self.objc
    }

    /// Pastille colorée « ● 2 » à droite de l'image de l'icône (titre attribué), ou rien.
    pub(crate) fn set_badge(
        &self,
        button: Id,
        badge: Option<(&str, Tint)>,
    ) -> Result<(), LoadError> {
        let objc = self.objc;
        let title = match badge {
            Some((text, tint)) => self.attributed(&format!(" {text}"), tint, 11.0, SEMIBOLD)?,
            None => {
                let class = objc.class(c"NSAttributedString")?;
                let empty = objc.string(c"")?;
                // SAFETY: chaîne attribuée vide, possédée puis rendue à la réserve.
                unsafe {
                    let allocated = objc.send_id(class, objc.sel(c"alloc"));
                    let string = objc.send_id_id(allocated, objc.sel(c"initWithString:"), empty);
                    autorelease(&objc, string)
                }
            }
        };
        // SAFETY: `button` est le NSStatusBarButton vivant ; `-setAttributedTitle:` (objet),
        // `-setImagePosition:` (`NSImageLeft` = 2).
        unsafe {
            objc.send_void_id(button, objc.sel(c"setAttributedTitle:"), title);
            objc.send_void_usize(button, objc.sel(c"setImagePosition:"), 2);
        }
        Ok(())
    }

    /// Chaîne attribuée (autoreleased) : `text` en couleur `tint`, police système.
    fn attributed(&self, text: &str, tint: Tint, size: f64, weight: f64) -> Result<Id, LoadError> {
        self.attributed_with(text, self.tint(tint)?, size, weight)
    }

    fn attributed_with(
        &self,
        text: &str,
        color: Id,
        size: f64,
        weight: f64,
    ) -> Result<Id, LoadError> {
        let objc = self.objc;
        let font = self.font(size, weight, true)?;
        let keys = [self.foreground_key, self.font_key];
        let values = [color, font];
        let dictionary_class = objc.class(c"NSDictionary")?;
        let string_class = objc.class(c"NSAttributedString")?;
        let text = ns_string(&objc, text)?;
        // SAFETY: `+dictionaryWithObjects:forKeys:count:` lit deux tableaux C de deux objets
        // vivants ; `+alloc` / `-initWithString:attributes:` rend une chaîne possédée, rendue à la
        // réserve (`autorelease`).
        Ok(unsafe {
            let attributes = objc.send_id_ptr_ptr_usize(
                dictionary_class,
                objc.sel(c"dictionaryWithObjects:forKeys:count:"),
                values.as_ptr(),
                keys.as_ptr(),
                2,
            );
            let allocated = objc.send_id(string_class, objc.sel(c"alloc"));
            let string = objc.send_id_id_id(
                allocated,
                objc.sel(c"initWithString:attributes:"),
                text,
                attributes,
            );
            autorelease(&objc, string)
        })
    }

    /// Icône grisée (hors ligne) ou normale.
    pub(crate) fn set_disabled_look(&self, button: Id, disabled: bool) {
        let objc = self.objc;
        // SAFETY: `-[NSStatusBarButton setAppearsDisabled:(BOOL)]` (vérifiée au chargement).
        unsafe {
            objc.send_void_bool(
                button,
                objc.sel(c"setAppearsDisabled:"),
                if disabled { YES } else { NO },
            );
        }
    }

    /// Crée le popover (transitoire : il se ferme quand on clique ailleurs).
    pub fn create(self) -> Result<Popover, LoadError> {
        let objc = self.objc;
        let class = objc.class(c"NSPopover")?;
        let popover = objc.new_object(class)?;
        // SAFETY: `-setBehavior:(NSPopoverBehavior)` et `-setAnimates:(BOOL)` sur le popover que
        // l'on possède (jamais libéré : vit autant que le processus).
        unsafe {
            objc.send_void_isize(popover, objc.sel(c"setBehavior:"), TRANSIENT);
            objc.send_void_bool(popover, objc.sel(c"setAnimates:"), YES);
        }
        Ok(Popover {
            kit: self,
            popover: popover as usize,
            chronos: Mutex::default(),
        })
    }

    fn color(&self, name: &CStr) -> Result<Id, LoadError> {
        let class = self.objc.class(c"NSColor")?;
        // SAFETY: méthode de classe de NSColor sans argument qui rend une couleur (autoreleased).
        let color = unsafe { self.objc.send_id(class, self.objc.sel(name)) };
        if color.is_null() {
            return Err(class_error("NSColor (couleur système absente)"));
        }
        Ok(color)
    }

    fn tint(&self, tint: Tint) -> Result<Id, LoadError> {
        self.color(match tint {
            Tint::Red => c"systemRedColor",
            Tint::Orange => c"systemOrangeColor",
            Tint::Green => c"systemGreenColor",
            Tint::Gray => c"systemGrayColor",
            Tint::Blue => c"systemBlueColor",
        })
    }

    /// `color` avec l'opacité `alpha`.
    fn faded(&self, color: Id, alpha: f64) -> Id {
        // SAFETY: `-[NSColor colorWithAlphaComponent:(CGFloat)]` rend une couleur autoreleased.
        unsafe {
            self.objc
                .send_id_f64(color, self.objc.sel(c"colorWithAlphaComponent:"), alpha)
        }
    }

    fn font(&self, size: f64, weight: f64, digits: bool) -> Result<Id, LoadError> {
        let class = self.objc.class(c"NSFont")?;
        let method = if digits {
            c"monospacedDigitSystemFontOfSize:weight:"
        } else {
            c"systemFontOfSize:weight:"
        };
        // SAFETY: `+[NSFont systemFontOfSize:weight:]` (et sa variante à chiffres fixes) prend
        // deux CGFloat et rend une police autoreleased.
        Ok(unsafe {
            self.objc
                .send_id_f64_f64(class, self.objc.sel(method), size, weight)
        })
    }
}

/// Vérifie que les instances de `class` répondent à `selector`.
fn require_instance_method(objc: &Objc, class: &CStr, selector: &CStr) -> Result<(), LoadError> {
    let found = objc.class(class)?;
    let wanted = objc.sel(selector);
    // SAFETY: `+[NSObject instancesRespondToSelector:(SEL)] -> BOOL` sur une classe vivante.
    let answer =
        unsafe { objc.send_bool_ptr(found, objc.sel(c"instancesRespondToSelector:"), wanted) };
    if answer == NO {
        return Err(LoadError::Selector {
            class: class.to_string_lossy().into_owned(),
            selector: selector.to_string_lossy().into_owned(),
        });
    }
    Ok(())
}

/// Rend `object` (possédé) à la réserve d'objets en cours, et le rend.
///
/// # Safety
///
/// `object` est nul ou un objet vivant possédé par l'appelant ; une réserve est ouverte.
unsafe fn autorelease(objc: &Objc, object: Id) -> Id {
    if object.is_null() {
        return object;
    }
    // SAFETY: contrat de l'appelant.
    unsafe { objc.send_id(object, objc.sel(c"autorelease")) }
}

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

/// Construction des vues (dans une réserve, sur le fil principal).
struct Builder<'a> {
    kit: &'a PopoverKit,
    target: Id,
    action: Sel,
    chronos: Vec<(usize, i64)>,
    now: i64,
}

impl Builder<'_> {
    fn objc(&self) -> Objc {
        self.kit.objc
    }

    fn label(
        &self,
        text: &str,
        size: f64,
        weight: f64,
        color: &CStr,
        digits: bool,
    ) -> Result<Id, LoadError> {
        let objc = self.objc();
        let class = objc.class(c"NSTextField")?;
        let text = ns_string(&objc, text)?;
        let font = self.kit.font(size, weight, digits)?;
        let color = self.kit.color(color)?;
        // SAFETY: `+[NSTextField labelWithString:]` rend un champ non éditable (autoreleased) ;
        // `-setFont:`, `-setTextColor:` (objets), `-setLineBreakMode:` (NSUInteger).
        let label = unsafe {
            let label = objc.send_id_id(class, objc.sel(c"labelWithString:"), text);
            if !label.is_null() {
                objc.send_void_id(label, objc.sel(c"setFont:"), font);
                objc.send_void_id(label, objc.sel(c"setTextColor:"), color);
                objc.send_void_usize(label, objc.sel(c"setLineBreakMode:"), TRUNCATE_TAIL);
            }
            label
        };
        if label.is_null() {
            return Err(class_error("NSTextField (labelWithString: a rendu nil)"));
        }
        Ok(label)
    }

    /// Pile de `views`.
    fn stack(
        &self,
        orientation: isize,
        spacing: f64,
        alignment: isize,
        views: &[Id],
    ) -> Result<Id, LoadError> {
        let objc = self.objc();
        let array_class = objc.class(c"NSArray")?;
        let stack_class = objc.class(c"NSStackView")?;
        // SAFETY: `+arrayWithObjects:count:` lit `views.len()` objets vivants ;
        // `+stackViewWithViews:` rend une pile autoreleased ; setters à un NSInteger ou un
        // CGFloat ; `-setTranslatesAutoresizingMaskIntoConstraints:(BOOL)`.
        let stack = unsafe {
            let array = objc.send_id_ptr_usize(
                array_class,
                objc.sel(c"arrayWithObjects:count:"),
                views.as_ptr(),
                views.len(),
            );
            let stack = objc.send_id_id(stack_class, objc.sel(c"stackViewWithViews:"), array);
            if !stack.is_null() {
                objc.send_void_isize(stack, objc.sel(c"setOrientation:"), orientation);
                objc.send_void_f64(stack, objc.sel(c"setSpacing:"), spacing);
                objc.send_void_isize(stack, objc.sel(c"setAlignment:"), alignment);
                objc.send_void_isize(stack, objc.sel(c"setDistribution:"), DISTRIBUTION_FILL);
                objc.send_void_bool(
                    stack,
                    objc.sel(c"setTranslatesAutoresizingMaskIntoConstraints:"),
                    NO,
                );
            }
            stack
        };
        if stack.is_null() {
            return Err(class_error("NSStackView (stackViewWithViews: a rendu nil)"));
        }
        Ok(stack)
    }

    fn insets(&self, stack: Id, top: f64, left: f64, bottom: f64, right: f64) {
        let objc = self.objc();
        // SAFETY: `-[NSStackView setEdgeInsets:(NSEdgeInsets)]`, structure passée en argument.
        unsafe {
            objc.send_void_insets(
                stack,
                objc.sel(c"setEdgeInsets:"),
                EdgeInsets {
                    top,
                    left,
                    bottom,
                    right,
                },
            );
        }
    }

    /// L'élément s'étire dans sa rangée horizontale (priorité d'ajustement basse).
    fn stretch(&self, view: Id) {
        self.hug(view, LOW_PRIORITY);
    }

    /// Priorité d'ajustement horizontal de `view` à son contenu.
    fn hug(&self, view: Id, priority: f32) {
        let objc = self.objc();
        // SAFETY: `-setContentHuggingPriority:(NSLayoutPriority, un float)
        // forOrientation:(NSInteger)`.
        unsafe {
            objc.send_void_f32_isize(
                view,
                objc.sel(c"setContentHuggingPriority:forOrientation:"),
                priority,
                HORIZONTAL,
            );
        }
    }

    /// Contrainte `anchor(view) == constant`, activée.
    fn fix(&self, view: Id, anchor: &CStr, constant: f64) {
        let objc = self.objc();
        // SAFETY: `-widthAnchor` / `-heightAnchor` rendent une ancre ;
        // `-constraintEqualToConstant:(CGFloat)` une contrainte ; `-setActive:(BOOL)`.
        unsafe {
            let anchor = objc.send_id(view, objc.sel(anchor));
            let constraint =
                objc.send_id_f64(anchor, objc.sel(c"constraintEqualToConstant:"), constant);
            if !constraint.is_null() {
                objc.send_void_bool(constraint, objc.sel(c"setActive:"), YES);
            }
        }
    }

    /// Contrainte `anchor(view) == anchor(other) + constant`, activée.
    fn pin(&self, view: Id, other: Id, anchor: &CStr, constant: f64) {
        let objc = self.objc();
        // SAFETY: ancres de même axe de deux vues de la même hiérarchie ;
        // `-constraintEqualToAnchor:constant:(id, CGFloat)` ; `-setActive:(BOOL)`.
        unsafe {
            let first = objc.send_id(view, objc.sel(anchor));
            let second = objc.send_id(other, objc.sel(anchor));
            let constraint = objc.send_id_id_f64(
                first,
                objc.sel(c"constraintEqualToAnchor:constant:"),
                second,
                constant,
            );
            if !constraint.is_null() {
                objc.send_void_bool(constraint, objc.sel(c"setActive:"), YES);
            }
        }
    }

    /// Fond arrondi (`NSBox` custom) qui contient `content`, à `padding` de ses bords.
    fn card(
        &self,
        content: Id,
        fill: Id,
        border: Option<Id>,
        radius: f64,
        padding: f64,
    ) -> Result<Id, LoadError> {
        let objc = self.objc();
        let class = objc.class(c"NSBox")?;
        // SAFETY: `+alloc` / `-init` rend une boîte possédée, rendue à la réserve ; setters à un
        // NSUInteger, un objet, un CGFloat ou un BOOL ; `-addSubview:` retient `content`.
        let boxed = unsafe {
            let allocated = objc.send_id(class, objc.sel(c"alloc"));
            let boxed = autorelease(&objc, objc.send_id(allocated, objc.sel(c"init")));
            if boxed.is_null() {
                return Err(class_error("NSBox (init a rendu nil)"));
            }
            objc.send_void_usize(boxed, objc.sel(c"setBoxType:"), BOX_CUSTOM);
            objc.send_void_usize(boxed, objc.sel(c"setTitlePosition:"), NO_TITLE);
            objc.send_void_id(boxed, objc.sel(c"setFillColor:"), fill);
            objc.send_void_f64(boxed, objc.sel(c"setCornerRadius:"), radius);
            match border {
                Some(color) => {
                    objc.send_void_id(boxed, objc.sel(c"setBorderColor:"), color);
                    objc.send_void_f64(boxed, objc.sel(c"setBorderWidth:"), 1.0);
                }
                None => objc.send_void_f64(boxed, objc.sel(c"setBorderWidth:"), 0.0),
            }
            objc.send_void_bool(
                boxed,
                objc.sel(c"setTranslatesAutoresizingMaskIntoConstraints:"),
                NO,
            );
            objc.send_void_bool(
                content,
                objc.sel(c"setTranslatesAutoresizingMaskIntoConstraints:"),
                NO,
            );
            objc.send_void_id(boxed, objc.sel(c"addSubview:"), content);
            boxed
        };
        self.pin(content, boxed, c"leadingAnchor", padding);
        self.pin(boxed, content, c"trailingAnchor", padding);
        self.pin(content, boxed, c"topAnchor", padding);
        self.pin(boxed, content, c"bottomAnchor", padding);
        Ok(boxed)
    }

    /// Image d'un symbole SF Symbols à `size` points, teintée de `color`.
    fn symbol(&self, name: &CStr, size: f64, color: Id) -> Result<Id, LoadError> {
        let objc = self.objc();
        let image_class = objc.class(c"NSImage")?;
        let config_class = objc.class(c"NSImageSymbolConfiguration")?;
        let view_class = objc.class(c"NSImageView")?;
        let name = objc.string(name)?;
        // SAFETY: `+imageWithSystemSymbolName:accessibilityDescription:` (nil accepté pour la
        // description) ; `+configurationWithPointSize:weight:(CGFloat, CGFloat)` ;
        // `-imageWithSymbolConfiguration:` ; `+imageViewWithImage:` ; `-setContentTintColor:`.
        let view = unsafe {
            let image = objc.send_id_id_id(
                image_class,
                objc.sel(c"imageWithSystemSymbolName:accessibilityDescription:"),
                name,
                std::ptr::null_mut(),
            );
            if image.is_null() {
                return Err(class_error("NSImage (symbole SF Symbols inconnu)"));
            }
            let config = objc.send_id_f64_f64(
                config_class,
                objc.sel(c"configurationWithPointSize:weight:"),
                size,
                REGULAR,
            );
            let image = objc.send_id_id(image, objc.sel(c"imageWithSymbolConfiguration:"), config);
            let view = objc.send_id_id(view_class, objc.sel(c"imageViewWithImage:"), image);
            if !view.is_null() {
                objc.send_void_id(view, objc.sel(c"setContentTintColor:"), color);
            }
            view
        };
        if view.is_null() {
            return Err(class_error("NSImageView (imageViewWithImage: a rendu nil)"));
        }
        Ok(view)
    }

    /// Rond (ou carré arrondi) de `side` points avec `inner` centré dedans.
    fn badge_view(&self, inner: Id, fill: Id, side: f64, radius: f64) -> Result<Id, LoadError> {
        let objc = self.objc();
        let class = objc.class(c"NSBox")?;
        // SAFETY: comme `card` : boîte possédée rendue à la réserve, `inner` ajouté en sous-vue.
        let boxed = unsafe {
            let allocated = objc.send_id(class, objc.sel(c"alloc"));
            let boxed = autorelease(&objc, objc.send_id(allocated, objc.sel(c"init")));
            if boxed.is_null() {
                return Err(class_error("NSBox (init a rendu nil)"));
            }
            objc.send_void_usize(boxed, objc.sel(c"setBoxType:"), BOX_CUSTOM);
            objc.send_void_usize(boxed, objc.sel(c"setTitlePosition:"), NO_TITLE);
            objc.send_void_id(boxed, objc.sel(c"setFillColor:"), fill);
            objc.send_void_f64(boxed, objc.sel(c"setCornerRadius:"), radius);
            objc.send_void_f64(boxed, objc.sel(c"setBorderWidth:"), 0.0);
            objc.send_void_bool(
                boxed,
                objc.sel(c"setTranslatesAutoresizingMaskIntoConstraints:"),
                NO,
            );
            objc.send_void_bool(
                inner,
                objc.sel(c"setTranslatesAutoresizingMaskIntoConstraints:"),
                NO,
            );
            objc.send_void_id(boxed, objc.sel(c"addSubview:"), inner);
            boxed
        };
        self.fix(boxed, c"widthAnchor", side);
        self.fix(boxed, c"heightAnchor", side);
        self.pin(inner, boxed, c"centerXAnchor", 0.0);
        self.pin(inner, boxed, c"centerYAnchor", 0.0);
        Ok(boxed)
    }

    fn avatar(&self, avatar: &Avatar) -> Result<Id, LoadError> {
        match avatar {
            Avatar::Initials(letters) => {
                let label = self.label(letters, 12.0, SEMIBOLD, c"systemBlueColor", false)?;
                let objc = self.objc();
                // SAFETY: `-[NSTextField setAlignment:(NSTextAlignment)]`.
                unsafe { objc.send_void_isize(label, objc.sel(c"setAlignment:"), TEXT_CENTER) };
                let fill = self.kit.faded(self.kit.tint(Tint::Blue)?, 0.15);
                self.badge_view(label, fill, 32.0, 16.0)
            }
            Avatar::Symbol(glyph) => {
                let symbol = self.symbol(
                    sf_symbol(*glyph),
                    14.0,
                    self.kit.color(c"windowBackgroundColor")?,
                )?;
                let fill = self.kit.color(c"labelColor")?;
                self.badge_view(symbol, fill, 32.0, 16.0)
            }
        }
    }

    /// Bouton ; `style` : ordinaire, texte rouge, ou fond rouge (prise en main en cours).
    fn button(&self, title: &str, identifier: &str, style: ButtonStyle) -> Result<Id, LoadError> {
        let objc = self.objc();
        let class = objc.class(c"NSButton")?;
        let title_text = title.to_owned();
        let title = ns_string(&objc, title)?;
        let identifier = ns_string(&objc, identifier)?;
        let font = self.kit.font(12.0, MEDIUM, false)?;
        // SAFETY: `+buttonWithTitle:target:action:(NSString, id, SEL)` rend un bouton autoreleased
        // (la cible, le contrôleur, vit autant que le processus) ; `-setIdentifier:` (NSString),
        // `-setControlSize:` (NSUInteger), `-setFont:`, `-setContentTintColor:` (objets).
        let button = unsafe {
            let button = objc.send_id_id_id_sel(
                class,
                objc.sel(c"buttonWithTitle:target:action:"),
                title,
                self.target,
                self.action,
            );
            if !button.is_null() {
                objc.send_void_id(button, objc.sel(c"setIdentifier:"), identifier);
                objc.send_void_usize(button, objc.sel(c"setControlSize:"), CONTROL_SMALL);
                objc.send_void_id(button, objc.sel(c"setFont:"), font);
                match style {
                    ButtonStyle::Plain => {}
                    ButtonStyle::RedText => {
                        let text = self.kit.attributed(&title_text, Tint::Red, 12.0, MEDIUM)?;
                        objc.send_void_id(button, objc.sel(c"setAttributedTitle:"), text);
                    }
                    ButtonStyle::RedFill => {
                        objc.send_void_id(
                            button,
                            objc.sel(c"setBezelColor:"),
                            self.kit.tint(Tint::Red)?,
                        );
                        let white = self.kit.color(c"whiteColor")?;
                        let text = self
                            .kit
                            .attributed_with(&title_text, white, 12.0, SEMIBOLD)?;
                        objc.send_void_id(button, objc.sel(c"setAttributedTitle:"), text);
                    }
                }
            }
            button
        };
        if button.is_null() {
            return Err(class_error("NSButton (buttonWithTitle: a rendu nil)"));
        }
        Ok(button)
    }

    fn separator(&self) -> Result<Id, LoadError> {
        let objc = self.objc();
        let class = objc.class(c"NSBox")?;
        // SAFETY: boîte possédée rendue à la réserve, type séparateur (NSUInteger).
        unsafe {
            let allocated = objc.send_id(class, objc.sel(c"alloc"));
            let boxed = autorelease(&objc, objc.send_id(allocated, objc.sel(c"init")));
            if boxed.is_null() {
                return Err(class_error("NSBox (init a rendu nil)"));
            }
            objc.send_void_usize(boxed, objc.sel(c"setBoxType:"), BOX_SEPARATOR);
            Ok(boxed)
        }
    }

    /// Point coloré de `side` points.
    fn dot(&self, tint: Tint, side: f64) -> Result<Id, LoadError> {
        let objc = self.objc();
        let class = objc.class(c"NSView")?;
        let fill = self.kit.tint(tint)?;
        // SAFETY: vue vide possédée rendue à la réserve.
        let empty = unsafe {
            let allocated = objc.send_id(class, objc.sel(c"alloc"));
            autorelease(&objc, objc.send_id(allocated, objc.sel(c"init")))
        };
        if empty.is_null() {
            return Err(class_error("NSView (init a rendu nil)"));
        }
        self.badge_view(empty, fill, side, side / 2.0)
    }

    /// Chrono d'une carte, mis à jour chaque seconde.
    fn chrono(&mut self, started_at: i64) -> Result<Id, LoadError> {
        let label = self.label(
            &elapsed(self.now - started_at),
            12.0,
            MEDIUM,
            c"secondaryLabelColor",
            true,
        )?;
        self.chronos.push((label as usize, started_at));
        Ok(label)
    }

    /// Titre, sous-titre et note éventuelle empilés, étirés dans leur rangée.
    fn titles(
        &self,
        title: &str,
        subtitle: &str,
        note: Option<&str>,
        size: f64,
    ) -> Result<Id, LoadError> {
        let mut lines = vec![
            self.label(title, size, SEMIBOLD, c"labelColor", false)?,
            self.label(subtitle, 12.0, REGULAR, c"secondaryLabelColor", false)?,
        ];
        if let Some(note) = note {
            lines.push(self.label(note, 11.0, REGULAR, c"tertiaryLabelColor", false)?);
        }
        let column = self.stack(VERTICAL, 1.0, ALIGN_LEADING, &lines)?;
        self.stretch(column);
        Ok(column)
    }

    /// Colonne dont chaque rangée occupe toute la largeur.
    fn column(&self, spacing: f64, rows: &[Id]) -> Result<Id, LoadError> {
        let column = self.stack(VERTICAL, spacing, ALIGN_LEADING, rows)?;
        for &row in rows {
            self.pin(row, column, c"widthAnchor", 0.0);
        }
        Ok(column)
    }

    fn session_card(&mut self, card: &Card) -> Result<Id, LoadError> {
        let avatar = self.avatar(&card.avatar)?;
        let titles = self.titles(&card.title, &card.subtitle, card.note.as_deref(), 13.0)?;
        let chrono = self.chrono(card.started_at)?;
        let id = card.session_id.to_string();
        let content = if card.chips.is_empty() {
            let end = self.button(&card.end_label, &id, ButtonStyle::RedText)?;
            self.stack(
                HORIZONTAL,
                10.0,
                ALIGN_CENTER_Y,
                &[avatar, titles, chrono, end],
            )?
        } else {
            let head = self.stack(HORIZONTAL, 10.0, ALIGN_CENTER_Y, &[avatar, titles, chrono])?;
            let mut chips = Vec::new();
            for chip in &card.chips {
                let icon =
                    self.symbol(sf_symbol(chip.glyph), 11.0, self.kit.color(c"labelColor")?)?;
                let label = self.label(&chip.label, 11.0, REGULAR, c"labelColor", false)?;
                let row = self.stack(HORIZONTAL, 4.0, ALIGN_CENTER_Y, &[icon, label])?;
                let fill = self.kit.color(c"controlBackgroundColor")?;
                let border = self.kit.color(c"separatorColor")?;
                self.hug(row, HIGH_PRIORITY);
                let chip = self.card(row, fill, Some(border), 6.0, 4.0)?;
                self.hug(chip, HIGH_PRIORITY);
                chips.push(chip);
            }
            let spacer = self.label("", 11.0, REGULAR, c"labelColor", false)?;
            self.hug(spacer, 1.0);
            chips.push(spacer);
            let end = self.button(&card.end_label, &id, ButtonStyle::RedFill)?;
            chips.push(end);
            let chips = self.stack(HORIZONTAL, 6.0, ALIGN_CENTER_Y, &chips)?;
            self.column(10.0, &[head, chips])?
        };
        let fill = self.kit.faded(self.kit.color(c"labelColor")?, 0.05);
        self.card(content, fill, None, 10.0, 12.0)
    }

    fn header(&self, model: &PopoverModel) -> Result<Id, LoadError> {
        let white = self.kit.color(c"whiteColor")?;
        let symbol = self.symbol(sf_symbol(Glyph::Support), 16.0, white)?;
        let icon = self.badge_view(symbol, self.kit.tint(Tint::Blue)?, 30.0, 8.0)?;
        let titles = self.titles(&model.title, &model.subtitle, None, 14.0)?;
        let mut row = vec![icon, titles];
        if let Some((text, tint)) = &model.badge {
            let dot = self.dot(*tint, 6.0)?;
            let label = self.label(text, 11.0, SEMIBOLD, tint_name(*tint), false)?;
            let pill = self.stack(HORIZONTAL, 5.0, ALIGN_CENTER_Y, &[dot, label])?;
            let fill = self.kit.faded(self.kit.tint(*tint)?, 0.12);
            row.push(self.card(pill, fill, None, 9.0, 4.0)?);
        }
        self.stack(HORIZONTAL, 10.0, ALIGN_CENTER_Y, &row)
    }

    fn footer(&self, model: &PopoverModel) -> Result<Id, LoadError> {
        let (text, tint) = &model.footer;
        let dot = self.dot(*tint, 7.0)?;
        let label = self.label(text, 12.0, REGULAR, c"secondaryLabelColor", false)?;
        self.stretch(label);
        let mut row = vec![dot, label];
        if let Some(end_all) = &model.end_all {
            row.push(self.button(end_all, "end-all", ButtonStyle::RedText)?);
        }
        self.stack(HORIZONTAL, 8.0, ALIGN_CENTER_Y, &row)
    }

    /// Vue entière du popover.
    fn content(&mut self, model: &PopoverModel) -> Result<Id, LoadError> {
        let mut rows = vec![self.header(model)?];
        if let Some((title, detail)) = &model.empty {
            let title = self.label(title, 13.0, SEMIBOLD, c"labelColor", false)?;
            let detail = self.label(detail, 12.0, REGULAR, c"secondaryLabelColor", false)?;
            let column = self.stack(VERTICAL, 2.0, ALIGN_LEADING, &[title, detail])?;
            let fill = self.kit.faded(self.kit.color(c"labelColor")?, 0.05);
            rows.push(self.card(column, fill, None, 10.0, 12.0)?);
        }
        for card in &model.cards {
            rows.push(self.session_card(card)?);
        }
        rows.push(self.separator()?);
        rows.push(self.footer(model)?);
        self.root(&rows)
    }

    /// Récapitulatif de fin (2e).
    fn summary(&self, summary: &EndSummary) -> Result<Id, LoadError> {
        let white = self.kit.color(c"whiteColor")?;
        let check = self.symbol(sf_symbol(Glyph::Check), 14.0, white)?;
        let icon = self.badge_view(check, self.kit.tint(Tint::Green)?, 30.0, 15.0)?;
        let titles = self.titles(
            &summary.title,
            &summary.operator,
            Some(&summary.detail),
            14.0,
        )?;
        let head = self.stack(HORIZONTAL, 10.0, ALIGN_CENTER_Y, &[icon, titles])?;
        let mut rows = vec![head];
        for (name, value) in &summary.rows {
            let name = self.label(name, 12.0, REGULAR, c"secondaryLabelColor", false)?;
            self.stretch(name);
            let value = self.label(value, 12.0, MEDIUM, c"labelColor", false)?;
            rows.push(self.stack(HORIZONTAL, 8.0, ALIGN_CENTER_Y, &[name, value])?);
        }
        let spacer = self.label("", 12.0, REGULAR, c"labelColor", false)?;
        self.stretch(spacer);
        let ok = self.button(&summary.ok_label, "ok", ButtonStyle::Plain)?;
        rows.push(self.stack(HORIZONTAL, 8.0, ALIGN_CENTER_Y, &[spacer, ok])?);
        self.root(&rows)
    }

    /// Pile racine, à la largeur du popover ; chaque rangée en occupe toute la largeur utile.
    fn root(&self, rows: &[Id]) -> Result<Id, LoadError> {
        let root = self.stack(VERTICAL, 8.0, ALIGN_LEADING, rows)?;
        self.insets(root, 14.0, SIDE, 12.0, SIDE);
        self.fix(root, c"widthAnchor", WIDTH);
        for &row in rows {
            self.pin(row, root, c"widthAnchor", -2.0 * SIDE);
        }
        Ok(root)
    }
}

/// Aspect d'un bouton.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ButtonStyle {
    Plain,
    RedText,
    RedFill,
}

/// Symbole SF Symbols d'un pictogramme.
pub(crate) fn sf_symbol(glyph: Glyph) -> &'static CStr {
    match glyph {
        Glyph::Support => c"lifepreserver",
        Glyph::Terminal => c"terminal",
        Glyph::Files => c"doc.on.doc",
        Glyph::Screen => c"display",
        Glyph::Mouse => c"computermouse",
        Glyph::Check => c"checkmark",
    }
}

fn tint_name(tint: Tint) -> &'static CStr {
    match tint {
        Tint::Red => c"systemRedColor",
        Tint::Orange => c"systemOrangeColor",
        Tint::Green => c"systemGreenColor",
        Tint::Gray => c"systemGrayColor",
        Tint::Blue => c"systemBlueColor",
    }
}

/// Ce que le popover affiche.
pub enum Content<'a> {
    Sessions(&'a PopoverModel),
    Summary(&'a EndSummary),
}

impl Popover {
    pub fn kit(&self) -> &PopoverKit {
        &self.kit
    }

    fn id(&self) -> Id {
        self.popover as Id
    }

    /// Le popover est-il affiché ?
    pub fn is_shown(&self) -> bool {
        let objc = self.kit.objc;
        // SAFETY: `-[NSPopover isShown] -> BOOL` sur le popover possédé.
        unsafe { objc.send_bool(self.id(), objc.sel(c"isShown")) != NO }
    }

    /// Remplace le contenu. `target`/`action` : cible des boutons. Dans une réserve, sur le fil
    /// principal.
    pub(crate) fn render(
        &self,
        content: Content<'_>,
        target: Id,
        action: Sel,
        now: i64,
    ) -> Result<(), LoadError> {
        let objc = self.kit.objc;
        let mut builder = Builder {
            kit: &self.kit,
            target,
            action,
            chronos: Vec::new(),
            now,
        };
        let root = match content {
            Content::Sessions(model) => builder.content(model)?,
            Content::Summary(summary) => builder.summary(summary)?,
        };
        let class = objc.class(c"NSViewController")?;
        // SAFETY: `-fittingSize` rend un NSSize (seize octets, en registres) ; contrôleur de vue
        // possédé, sa vue posée, puis confié au popover (`-setContentViewController:` le retient)
        // et rendu à la réserve ; `-setContentSize:(NSSize)`.
        unsafe {
            let size = objc.send_size(root, objc.sel(c"fittingSize"));
            let allocated = objc.send_id(class, objc.sel(c"alloc"));
            let controller = autorelease(&objc, objc.send_id(allocated, objc.sel(c"init")));
            if controller.is_null() {
                return Err(class_error("NSViewController (init a rendu nil)"));
            }
            objc.send_void_id(controller, objc.sel(c"setView:"), root);
            // Les anciens champs du chrono disparaissent avec l'ancienne vue : liste remplacée
            // avant de la libérer.
            *self
                .chronos
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = builder.chronos;
            objc.send_void_id(
                self.id(),
                objc.sel(c"setContentViewController:"),
                controller,
            );
            if size.width > 0.0 && size.height > 0.0 {
                objc.send_void_size(self.id(), objc.sel(c"setContentSize:"), size);
            }
        }
        Ok(())
    }

    /// Affiche le popover sous `button` (l'application est d'abord activée : sans cela, un
    /// popover transitoire d'une application accessoire se referme mal).
    pub(crate) fn show(&self, button: Id) -> Result<(), LoadError> {
        let objc = self.kit.objc;
        let app_class = objc.class(c"NSApplication")?;
        let zero = CGRect {
            origin: api::CGPoint { x: 0.0, y: 0.0 },
            size: CGSize {
                width: 0.0,
                height: 0.0,
            },
        };
        // SAFETY: `+sharedApplication`, `-activateIgnoringOtherApps:(BOOL)` ;
        // `-showRelativeToRect:ofView:preferredEdge:` avec un rectangle nul (la doc : les bornes
        // de la vue sont alors utilisées), le bouton vivant de l'icône, `NSRectEdgeMinY`.
        unsafe {
            let app = objc.send_id(app_class, objc.sel(c"sharedApplication"));
            objc.send_void_bool(app, objc.sel(c"activateIgnoringOtherApps:"), YES);
            objc.send_void_rect_id_isize(
                self.id(),
                objc.sel(c"showRelativeToRect:ofView:preferredEdge:"),
                zero,
                button,
                EDGE_MIN_Y,
            );
        }
        Ok(())
    }

    pub fn close(&self) {
        let objc = self.kit.objc;
        // SAFETY: `-[NSPopover performClose:]` (objet, nil accepté).
        unsafe {
            objc.send_void_id(self.id(), objc.sel(c"performClose:"), std::ptr::null_mut());
        }
    }

    /// Met les chronos à l'heure `now`.
    pub fn tick(&self, now: i64) {
        let objc = self.kit.objc;
        let chronos = self
            .chronos
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for &(label, started_at) in chronos.iter() {
            let Ok(text) = ns_string(&objc, &elapsed(now - started_at)) else {
                continue;
            };
            // SAFETY: `label` est un NSTextField de la vue affichée (la liste est remplacée avant
            // toute libération de vue) ; `-setStringValue:` (NSString).
            unsafe { objc.send_void_id(label as Id, objc.sel(c"setStringValue:"), text) };
        }
    }

    /// Image PNG du contenu à `path` (aide au réglage : `RMM_MENUBAR_SNAPSHOT`).
    pub fn snapshot(&self, path: &str) -> Result<(), LoadError> {
        let objc = self.kit.objc;
        let path = ns_string(&objc, path)?;
        // SAFETY: vue du contrôleur du popover ; `-fittingSize` (NSSize en registres),
        // `-setFrameSize:(NSSize)`, `-layoutSubtreeIfNeeded`, puis
        // `-bitmapImageRepForCachingDisplayInRect:(NSRect)` et
        // `-cacheDisplayInRect:toBitmapImageRep:(NSRect, id)` (structures en argument),
        // `-representationUsingType:properties:(NSUInteger, NSDictionary)`,
        // `-writeToFile:atomically:(NSString, BOOL) -> BOOL`.
        unsafe {
            let controller = objc.send_id(self.id(), objc.sel(c"contentViewController"));
            let view = objc.send_id(controller, objc.sel(c"view"));
            if view.is_null() {
                return Err(class_error("NSPopover (sans vue)"));
            }
            let size = objc.send_size(view, objc.sel(c"fittingSize"));
            objc.send_void_size(view, objc.sel(c"setFrameSize:"), size);
            objc.send_void(view, objc.sel(c"layoutSubtreeIfNeeded"));
            let rect = CGRect {
                origin: api::CGPoint { x: 0.0, y: 0.0 },
                size,
            };
            let bitmap = objc.send_id_rect(
                view,
                objc.sel(c"bitmapImageRepForCachingDisplayInRect:"),
                rect,
            );
            if bitmap.is_null() {
                return Err(class_error("NSBitmapImageRep (vue vide)"));
            }
            objc.send_void_rect_id(
                view,
                objc.sel(c"cacheDisplayInRect:toBitmapImageRep:"),
                rect,
                bitmap,
            );
            let dictionary_class = objc.class(c"NSDictionary")?;
            let empty = objc.send_id(dictionary_class, objc.sel(c"dictionary"));
            let png = objc.send_id_usize_id(
                bitmap,
                objc.sel(c"representationUsingType:properties:"),
                PNG,
                empty,
            );
            if png.is_null()
                || objc.send_bool_id_bool(png, objc.sel(c"writeToFile:atomically:"), path, YES)
                    == NO
            {
                return Err(class_error("NSBitmapImageRep (PNG non écrit)"));
            }
        }
        Ok(())
    }
}
