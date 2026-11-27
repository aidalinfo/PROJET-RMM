//! Écrans du poste et rectangles de capture, dans le repère du bureau virtuel de Windows (pixels
//! physiques : l'assistant se déclare sensible au DPI de chaque écran). Portable.

use rmm_protocol::desktop::{ALL_SCREENS, MAX_SCREENS, ScreenInfo};

/// Plus grande image encodée : limite du niveau 5.1 de H.264. Au-delà (plusieurs écrans assemblés),
/// l'image est réduite de moitié.
pub const MAX_ENCODE_WIDTH: u32 = 4096;
pub const MAX_ENCODE_HEIGHT: u32 = 2304;

/// Rectangle en pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> i64 {
        i64::from(self.x) + i64::from(self.width)
    }

    pub fn bottom(&self) -> i64 {
        i64::from(self.y) + i64::from(self.height)
    }

    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// Plus petit rectangle qui contient les deux.
    pub fn union(&self, other: &Self) -> Self {
        if self.is_empty() {
            return *other;
        }
        if other.is_empty() {
            return *self;
        }
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = self.right().max(other.right());
        let bottom = self.bottom().max(other.bottom());
        Self {
            x,
            y,
            width: u32::try_from(right - i64::from(x)).unwrap_or(u32::MAX),
            height: u32::try_from(bottom - i64::from(y)).unwrap_or(u32::MAX),
        }
    }
}

/// Un écran du poste.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    pub index: u8,
    pub name: String,
    pub rect: Rect,
    pub primary: bool,
}

impl Screen {
    pub fn info(&self) -> ScreenInfo {
        ScreenInfo {
            index: self.index,
            name: self.name.clone(),
            x: self.rect.x,
            y: self.rect.y,
            width: self.rect.width,
            height: self.rect.height,
            primary: self.primary,
        }
    }
}

/// Bureau virtuel : tous les écrans.
pub fn virtual_desktop(screens: &[Screen]) -> Rect {
    screens
        .iter()
        .fold(Rect::default(), |acc, screen| acc.union(&screen.rect))
}

/// Écrans triés (principal d'abord, puis de gauche à droite) et numérotés, au plus
/// [`MAX_SCREENS`].
pub fn number_screens(mut screens: Vec<Screen>) -> Vec<Screen> {
    screens.sort_by_key(|screen| (!screen.primary, screen.rect.x, screen.rect.y));
    screens.truncate(MAX_SCREENS);
    for (index, screen) in screens.iter_mut().enumerate() {
        screen.index = u8::try_from(index).unwrap_or(u8::MAX);
    }
    screens
}

/// Ce qui est capturé : un écran, ou tous les écrans assemblés.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureArea {
    /// Écran choisi (`None` : tous).
    pub screen: Option<u8>,
    /// Rectangle capturé dans le bureau virtuel.
    pub rect: Rect,
    /// Facteur de réduction de l'image encodée (1 ou 2).
    pub scale: u32,
}

impl CaptureArea {
    /// Valeur du champ « écran » de l'en-tête vidéo.
    pub fn screen_code(&self) -> u8 {
        self.screen.unwrap_or(ALL_SCREENS)
    }

    /// Taille de l'image encodée : réduite, puis ramenée à des dimensions paires (H.264 en 4:2:0).
    pub fn encoded_size(&self) -> (u32, u32) {
        let even = |v: u32| (v / self.scale) & !1;
        (even(self.rect.width).max(2), even(self.rect.height).max(2))
    }
}

/// Zone à capturer pour le choix `selection` ; un écran disparu revient à l'écran principal.
pub fn capture_area(screens: &[Screen], selection: Option<u8>) -> Option<CaptureArea> {
    let (screen, rect) = match selection {
        Some(index) => match screens.iter().find(|s| s.index == index) {
            Some(screen) => (Some(index), screen.rect),
            None => {
                let primary = screens.iter().find(|s| s.primary).or(screens.first())?;
                (Some(primary.index), primary.rect)
            }
        },
        None => (None, virtual_desktop(screens)),
    };
    if rect.is_empty() {
        return None;
    }
    let scale = if rect.width > MAX_ENCODE_WIDTH || rect.height > MAX_ENCODE_HEIGHT {
        2
    } else {
        1
    };
    Some(CaptureArea {
        screen,
        rect,
        scale,
    })
}

/// Position `(x, y)` en pixels de l'image reçue par le navigateur → coordonnées absolues
/// normalisées (0 à 65535) sur le bureau virtuel, pour `SendInput` avec `MOUSEEVENTF_ABSOLUTE |
/// MOUSEEVENTF_VIRTUALDESK`.
pub fn to_absolute(x: u16, y: u16, area: &CaptureArea, desktop: &Rect) -> (i32, i32) {
    let axis = |pos: u16, origin: i32, extent: u32, d_origin: i32, d_extent: u32| -> i32 {
        let max = i64::from(extent.max(1)) - 1;
        let local = (i64::from(pos) * i64::from(area.scale)).min(max);
        let absolute = i64::from(origin) + local - i64::from(d_origin);
        let span = (i64::from(d_extent) - 1).max(1);
        let value = (absolute * 65535 + span / 2) / span;
        i32::try_from(value.clamp(0, 65535)).unwrap_or(0)
    };
    (
        axis(x, area.rect.x, area.rect.width, desktop.x, desktop.width),
        axis(y, area.rect.y, area.rect.height, desktop.y, desktop.height),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screens() -> Vec<Screen> {
        number_screens(vec![
            Screen {
                index: 0,
                name: "DISPLAY2".into(),
                rect: Rect::new(1920, 0, 1280, 1024),
                primary: false,
            },
            Screen {
                index: 0,
                name: "DISPLAY1".into(),
                rect: Rect::new(0, 0, 1920, 1080),
                primary: true,
            },
        ])
    }

    #[test]
    fn les_ecrans_sont_numerotes_principal_d_abord_et_le_bureau_les_contient_tous() {
        let screens = screens();
        assert_eq!(screens[0].name, "DISPLAY1");
        assert_eq!((screens[0].index, screens[1].index), (0, 1));
        assert_eq!(virtual_desktop(&screens), Rect::new(0, 0, 3200, 1080));
        assert_eq!(screens[1].info().x, 1920);
    }

    #[test]
    fn la_zone_capturee_suit_le_choix_de_l_ecran() {
        let screens = screens();
        let second = capture_area(&screens, Some(1)).expect("écran 2");
        assert_eq!(second.rect, Rect::new(1920, 0, 1280, 1024));
        assert_eq!((second.screen_code(), second.scale), (1, 1));
        let all = capture_area(&screens, None).expect("tous");
        assert_eq!(all.rect, Rect::new(0, 0, 3200, 1080));
        assert_eq!(all.screen_code(), ALL_SCREENS);
        // Un écran débranché : retour à l'écran principal.
        let gone = capture_area(&screens, Some(5)).expect("principal");
        assert_eq!(gone.screen, Some(0));
        assert!(capture_area(&[], None).is_none());
    }

    #[test]
    fn une_zone_trop_grande_est_reduite_et_les_dimensions_sont_paires() {
        let wide = vec![
            Screen {
                index: 0,
                name: "A".into(),
                rect: Rect::new(0, 0, 2560, 1441),
                primary: true,
            },
            Screen {
                index: 1,
                name: "B".into(),
                rect: Rect::new(2560, 0, 2560, 1441),
                primary: false,
            },
        ];
        let all = capture_area(&wide, None).expect("tous");
        assert_eq!(all.scale, 2);
        assert_eq!(all.encoded_size(), (2560, 720));
        let one = capture_area(&wide, Some(0)).expect("un");
        assert_eq!(one.encoded_size(), (2560, 1440));
    }

    #[test]
    fn la_position_du_navigateur_devient_une_position_absolue_du_bureau_virtuel() {
        let screens = screens();
        let desktop = virtual_desktop(&screens);
        let first = capture_area(&screens, Some(0)).expect("écran 1");
        assert_eq!(to_absolute(0, 0, &first, &desktop), (0, 0));
        // Coin bas droit de l'écran 1 : x = 1919 sur 3199.
        assert_eq!(
            to_absolute(1919, 1079, &first, &desktop),
            ((1919 * 65535 + 1599) / 3199, 65535)
        );
        let second = capture_area(&screens, Some(1)).expect("écran 2");
        assert_eq!(to_absolute(1279, 0, &second, &desktop).0, 65535);
        // Hors de l'image : borné au bord.
        assert_eq!(to_absolute(u16::MAX, u16::MAX, &second, &desktop).0, 65535);
        // Image réduite de moitié : une position de l'image vaut deux pixels du poste.
        let half = CaptureArea {
            screen: None,
            rect: desktop,
            scale: 2,
        };
        assert_eq!(
            to_absolute(800, 0, &half, &desktop).0,
            to_absolute(1600, 0, &first, &desktop).0
        );
    }
}
