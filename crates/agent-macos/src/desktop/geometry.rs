//! Écrans d'un Mac, en **points** de l'espace global de CoreGraphics (origine en haut à gauche de
//! l'écran principal, `CGDisplayBounds`).
//!
//! Le bureau distant travaille en points, pas en pixels : l'espace des points est le seul qui soit
//! cohérent entre un écran Retina (2 pixels par point) et un écran externe (1 pixel par point), et
//! c'est celui des événements injectés (`CGEventCreateMouseEvent`). L'image est donc capturée à la
//! taille en points de chaque écran (ScreenCaptureKit réduit l'image Retina) : un pixel de l'image
//! reçue par le navigateur vaut un point du poste. Moitié moins de données qu'en pleine définition,
//! net pour l'assistance ; l'échelle de chaque écran est relevée et journalisée.

use rmm_desktop::geometry::{CaptureArea, Rect, Screen, number_screens};

/// Écran tel que relevé par CoreGraphics.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Display {
    /// `CGDirectDisplayID`.
    pub id: u32,
    /// Rectangle en points (`CGDisplayBounds`).
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Pixels par point (2 sur un écran Retina), d'après le mode d'affichage.
    pub scale: f64,
    /// Écran principal (`CGMainDisplayID`).
    pub main: bool,
}

impl Display {
    /// Rectangle en points entiers (les bornes d'un écran le sont ; arrondi par précaution).
    pub fn rect(&self) -> Rect {
        let round = |v: f64| v.round().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
        let size = |v: f64| v.round().clamp(0.0, f64::from(u32::MAX)) as u32;
        Rect::new(
            round(self.x),
            round(self.y),
            size(self.width),
            size(self.height),
        )
    }
}

/// Nom d'un écran, rendu au technicien.
pub fn display_name(id: u32) -> String {
    format!("display-{id}")
}

/// Écrans numérotés (principal d'abord) ; les écrans vides sont écartés.
pub fn screens(displays: &[Display]) -> Vec<Screen> {
    number_screens(
        displays
            .iter()
            .filter(|display| !display.rect().is_empty())
            .map(|display| Screen {
                index: 0,
                name: display_name(display.id),
                rect: display.rect(),
                primary: display.main,
            })
            .collect(),
    )
}

/// Écran qui porte le nom `name` (voir [`display_name`]).
pub fn display_of<'a>(displays: &'a [Display], name: &str) -> Option<&'a Display> {
    displays
        .iter()
        .find(|display| display_name(display.id) == name)
}

/// Partie d'un écran à copier dans l'image de la zone capturée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    /// Position de l'écran dans l'image de la zone (peut être négative si l'écran déborde).
    pub x: i64,
    pub y: i64,
}

/// Où placer l'image de l'écran `screen` dans celle de `area` ; `None` s'il n'y paraît pas.
pub fn placement(screen: &Rect, area: &CaptureArea) -> Option<Placement> {
    let a = &area.rect;
    let disjoint = screen.right() <= i64::from(a.x)
        || i64::from(screen.x) >= a.right()
        || screen.bottom() <= i64::from(a.y)
        || i64::from(screen.y) >= a.bottom();
    if disjoint || screen.is_empty() {
        return None;
    }
    Some(Placement {
        x: i64::from(screen.x) - i64::from(a.x),
        y: i64::from(screen.y) - i64::from(a.y),
    })
}

/// Position `(x, y)` de l'image reçue par le navigateur → point de l'espace global, borné à la
/// zone capturée.
pub fn to_point(x: u16, y: u16, area: &CaptureArea) -> (f64, f64) {
    let axis = |pos: u16, origin: i32, extent: u32| -> f64 {
        let max = i64::from(extent.max(1)) - 1;
        let local = (i64::from(pos) * i64::from(area.scale)).min(max);
        (i64::from(origin) + local) as f64
    };
    (
        axis(x, area.rect.x, area.rect.width),
        axis(y, area.rect.y, area.rect.height),
    )
}

#[cfg(test)]
mod tests {
    use rmm_desktop::geometry::capture_area;

    use super::*;

    /// MacBook Air (Retina, 1470 × 956 points) et un écran externe 1920 × 1080 à sa gauche.
    fn displays() -> Vec<Display> {
        vec![
            Display {
                id: 1,
                x: 0.0,
                y: 0.0,
                width: 1470.0,
                height: 956.0,
                scale: 2.0,
                main: true,
            },
            Display {
                id: 3,
                x: -1920.0,
                y: -124.0,
                width: 1920.0,
                height: 1080.0,
                scale: 1.0,
                main: false,
            },
        ]
    }

    #[test]
    fn les_ecrans_sont_en_points_principal_d_abord() {
        let screens = screens(&displays());
        assert_eq!(screens.len(), 2);
        assert_eq!(screens[0].name, "display-1");
        assert!(screens[0].primary);
        assert_eq!(screens[0].rect, Rect::new(0, 0, 1470, 956));
        assert_eq!(screens[1].rect, Rect::new(-1920, -124, 1920, 1080));
        assert_eq!(display_of(&displays(), "display-3").map(|d| d.id), Some(3));
    }

    #[test]
    fn un_ecran_vide_est_ecarte() {
        let mut all = displays();
        all[1].width = 0.0;
        assert_eq!(screens(&all).len(), 1);
    }

    #[test]
    fn chaque_ecran_est_place_dans_l_image_de_tous_les_ecrans() {
        let screens = screens(&displays());
        let all = capture_area(&screens, None).expect("tous");
        assert_eq!(all.rect, Rect::new(-1920, -124, 3390, 1080));
        assert_eq!(
            placement(&screens[0].rect, &all),
            Some(Placement { x: 1920, y: 124 })
        );
        assert_eq!(
            placement(&screens[1].rect, &all),
            Some(Placement { x: 0, y: 0 })
        );
        let only_main = capture_area(&screens, Some(0)).expect("principal");
        assert_eq!(
            placement(&screens[0].rect, &only_main),
            Some(Placement { x: 0, y: 0 })
        );
        assert_eq!(placement(&screens[1].rect, &only_main), None);
    }

    #[test]
    fn une_position_de_l_image_devient_un_point_du_poste() {
        let screens = screens(&displays());
        let external = capture_area(&screens, Some(1)).expect("externe");
        assert_eq!(to_point(0, 0, &external), (-1920.0, -124.0));
        assert_eq!(to_point(1919, 1079, &external), (-1.0, 955.0));
        // Hors de l'image : borné au bord de l'écran.
        assert_eq!(to_point(u16::MAX, u16::MAX, &external), (-1.0, 955.0));
        // Image réduite de moitié : un pixel de l'image vaut deux points.
        let all = CaptureArea {
            screen: None,
            rect: Rect::new(-1920, -124, 3390, 1080),
            scale: 2,
        };
        assert_eq!(to_point(1000, 100, &all), (80.0, 76.0));
    }
}
