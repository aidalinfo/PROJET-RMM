//! Pixels de l'icône de la zone de notification (maquette 1e) : une bouée monochrome (sombre sur
//! une barre des tâches claire, blanche sur une sombre), une pastille **orange** (session sans
//! écran) ou **rouge** (un technicien voit l'écran) en bas à droite, détourée d'un liseré
//! transparent, et une icône à 40 % d'opacité hors ligne. Lissage par suréchantillonnage 4 × 4.
//!
//! Sortie : BGRA non prémultiplié, ligne du haut d'abord, prête pour `CreateIconIndirect`.

use rmm_desktop::tray::view::{IconState, Tint};

use super::layout::{Color, rgb};

/// Suréchantillonnage par axe.
const SAMPLES: u32 = 4;

/// Couverture (0 à 1) d'un pixel par une forme, estimée sur `SAMPLES` × `SAMPLES` points.
fn coverage(px: u32, py: u32, size: f64, inside: &dyn Fn(f64, f64) -> bool) -> f64 {
    let mut hits = 0u32;
    for sy in 0..SAMPLES {
        for sx in 0..SAMPLES {
            let x = (f64::from(px) + (f64::from(sx) + 0.5) / f64::from(SAMPLES)) / size;
            let y = (f64::from(py) + (f64::from(sy) + 0.5) / f64::from(SAMPLES)) / size;
            if inside(x, y) {
                hits += 1;
            }
        }
    }
    f64::from(hits) / f64::from(SAMPLES * SAMPLES)
}

/// Bouée : anneau entre deux rayons, coupé de quatre encoches en diagonale. Coordonnées en
/// fraction de la taille.
fn buoy(x: f64, y: f64) -> bool {
    let (dx, dy) = (x - 0.46, y - 0.46);
    let distance = (dx * dx + dy * dy).sqrt();
    if !(0.19..=0.40).contains(&distance) {
        return false;
    }
    // Encoches : bandes étroites le long des deux diagonales.
    let along_main = (dx - dy).abs() / std::f64::consts::SQRT_2;
    let along_anti = (dx + dy).abs() / std::f64::consts::SQRT_2;
    along_main > 0.045 && along_anti > 0.045
}

/// Centre et rayon de la pastille.
const DOT: (f64, f64, f64) = (0.78, 0.78, 0.2);
/// Liseré transparent autour de la pastille.
const DOT_RING: f64 = 0.07;

fn in_dot(x: f64, y: f64) -> bool {
    let (cx, cy, r) = DOT;
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

fn in_dot_ring(x: f64, y: f64) -> bool {
    let (cx, cy, r) = DOT;
    (x - cx).powi(2) + (y - cy).powi(2) <= (r + DOT_RING).powi(2)
}

/// Pixels BGRA (`size` × `size`) de l'icône dans l'état `state`, pour une barre des tâches claire
/// (`light_taskbar`) ou sombre.
pub fn pixels(size: u32, state: IconState, light_taskbar: bool) -> Vec<u8> {
    let glyph = if light_taskbar {
        (32u8, 32u8, 32u8)
    } else {
        (255u8, 255u8, 255u8)
    };
    let badge = match state {
        IconState::Screen => Some(rgb(Color::Tint(Tint::Red), !light_taskbar)),
        IconState::Background => Some(rgb(Color::Tint(Tint::Orange), !light_taskbar)),
        IconState::Offline | IconState::Idle => None,
    };
    let opacity = if state == IconState::Offline {
        0.4
    } else {
        1.0
    };
    let side = f64::from(size);
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let mut color = glyph;
            let alpha = match badge {
                Some(badge) => {
                    let dot = coverage(px, py, side, &in_dot);
                    let ring = coverage(px, py, side, &in_dot_ring);
                    let body = coverage(px, py, side, &|x, y| buoy(x, y) && !in_dot_ring(x, y));
                    if dot > 0.0 {
                        color = badge;
                        dot
                    } else {
                        // Liseré : la bouée s'efface autour de la pastille.
                        body * (1.0 - ring)
                    }
                }
                None => coverage(px, py, side, &buoy),
            };
            let alpha = (alpha * opacity * 255.0).round().clamp(0.0, 255.0) as u8;
            out.extend_from_slice(&[color.2, color.1, color.0, alpha]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(data: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    }

    #[test]
    fn la_bouee_est_opaque_sur_l_anneau_et_transparente_au_centre() {
        let size = 32;
        let data = pixels(size, IconState::Idle, true);
        assert_eq!(data.len(), (size * size * 4) as usize);
        // Centre de la bouée : vide ; sur l'anneau (à gauche du centre) : plein, couleur sombre.
        assert_eq!(pixel(&data, size, 15, 15)[3], 0);
        let ring = pixel(&data, size, 5, 15);
        assert!(ring[3] > 200, "{ring:?}");
        assert_eq!(&ring[..3], &[32, 32, 32]);
        // Barre des tâches sombre : bouée blanche.
        let dark = pixels(size, IconState::Idle, false);
        assert_eq!(&pixel(&dark, size, 5, 15)[..3], &[255, 255, 255]);
    }

    #[test]
    fn la_pastille_suit_l_etat() {
        let size = 32;
        let at_dot = |state| pixel(&pixels(size, state, true), size, 25, 25);
        let (r, g, b) = rgb(Color::Tint(Tint::Red), false);
        assert_eq!(at_dot(IconState::Screen), [b, g, r, 255]);
        let (r, g, b) = rgb(Color::Tint(Tint::Orange), false);
        assert_eq!(at_dot(IconState::Background), [b, g, r, 255]);
        // Au repos : pas de pastille à cet endroit (hors de l'anneau).
        assert_eq!(at_dot(IconState::Idle)[3], 0);
    }

    #[test]
    fn hors_ligne_l_icone_est_estompee() {
        let size = 32;
        let normal = pixel(&pixels(size, IconState::Idle, true), size, 5, 15)[3];
        let offline = pixel(&pixels(size, IconState::Offline, true), size, 5, 15)[3];
        assert!(offline < normal / 2, "{offline} / {normal}");
        assert!(offline > 0);
    }

    #[test]
    fn toutes_les_tailles_courantes() {
        for size in [16, 20, 24, 32, 40, 48] {
            assert_eq!(
                pixels(size, IconState::Screen, false).len(),
                (size * size * 4) as usize
            );
        }
    }
}
