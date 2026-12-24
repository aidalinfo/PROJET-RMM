//! Géométrie du flyout (maquette 1c) : une liste de dessin et des zones cliquables, en pixels
//! **logiques** (96 ppp), mis à l'échelle du moniteur au dessin. Sans rien de Windows : le rendu
//! GDI ne fait qu'exécuter la liste ; les clics se résolvent ici ([`Layout::hit`]).
//!
//! Palette claire ou sombre selon le thème des applications de l'utilisateur
//! (`AppsUseLightTheme`), proche de la maquette et des contrôles Fluent de Windows 11.

use rmm_desktop::tray::Lang;
use rmm_desktop::tray::view::{Glyph, Tint};
use rmm_protocol::ids::SessionId;

use super::flyout::{Flyout, row_detail};

/// Largeur du flyout.
pub const WIDTH: i32 = 340;

/// Rectangle en pixels logiques.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    /// Mis à l'échelle (`scale` = ppp / 96), arrondi.
    pub fn scaled(&self, scale: f64) -> Self {
        let s = |v: i32| (f64::from(v) * scale).round() as i32;
        Self::new(s(self.x), s(self.y), s(self.w), s(self.h))
    }
}

/// Couleur d'un rôle, résolue par [`rgb`] selon le thème.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    /// Fond du flyout.
    Surface,
    /// Fond d'une ligne de session.
    Card,
    CardBorder,
    /// Bandeau du pied.
    Footer,
    Separator,
    Text,
    Secondary,
    /// Bouton ordinaire.
    Button,
    ButtonBorder,
    /// Bouton principal (« Tout arrêter », « OK »).
    Accent,
    OnAccent,
    Tint(Tint),
}

/// Graisse d'un texte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Semibold,
}

/// Police d'un texte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    /// Segoe UI Variable (repli : Segoe UI).
    Ui,
    /// Segoe Fluent Icons (repli : Segoe MDL2 Assets) : un caractère = un pictogramme.
    Icons,
}

/// Alignement horizontal d'un texte dans son rectangle (centré verticalement).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Élément de dessin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Paint {
    /// Rectangle plein, coins arrondis de `radius`.
    Fill {
        rect: Rect,
        radius: i32,
        color: Color,
    },
    /// Contour d'un pixel.
    Border {
        rect: Rect,
        radius: i32,
        color: Color,
    },
    Text {
        rect: Rect,
        text: String,
        /// Taille en points logiques.
        size: i32,
        weight: Weight,
        font: Font,
        color: Color,
        align: Align,
    },
}

/// Ce qu'un clic déclenche.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Stop(SessionId),
    StopAll,
}

/// Flyout prêt à dessiner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub width: i32,
    pub height: i32,
    pub paints: Vec<Paint>,
    pub hits: Vec<(Rect, Hit)>,
}

impl Layout {
    /// Action sous le point `(x, y)` (pixels logiques).
    pub fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        self.hits
            .iter()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, hit)| *hit)
    }
}

/// Caractère du pictogramme dans Segoe Fluent Icons / Segoe MDL2 Assets.
pub fn glyph_char(glyph: Glyph) -> char {
    match glyph {
        Glyph::Support => '\u{E95B}',  // Headset
        Glyph::Terminal => '\u{E756}', // CommandPrompt
        Glyph::Files => '\u{E8C8}',    // Copy
        Glyph::Screen => '\u{E7F4}',   // TVMonitor
        Glyph::Mouse => '\u{E962}',    // Mouse
        Glyph::Check => '\u{E73E}',    // CheckMark
    }
}

/// Couleur `(r, g, b)` d'un rôle, en thème sombre ou clair.
pub fn rgb(color: Color, dark: bool) -> (u8, u8, u8) {
    match (color, dark) {
        (Color::Surface, false) => (249, 249, 249),
        (Color::Surface, true) => (44, 44, 44),
        (Color::Card, false) => (255, 255, 255),
        (Color::Card, true) => (54, 54, 54),
        (Color::CardBorder, false) => (229, 229, 229),
        (Color::CardBorder, true) => (66, 66, 66),
        (Color::Footer, false) => (238, 238, 238),
        (Color::Footer, true) => (36, 36, 36),
        (Color::Separator, false) => (224, 224, 224),
        (Color::Separator, true) => (30, 30, 30),
        (Color::Text, false) => (27, 27, 27),
        (Color::Text, true) => (255, 255, 255),
        (Color::Secondary, false) => (96, 96, 96),
        (Color::Secondary, true) => (200, 200, 200),
        (Color::Button, false) => (251, 251, 251),
        (Color::Button, true) => (62, 62, 62),
        (Color::ButtonBorder, false) => (214, 214, 214),
        (Color::ButtonBorder, true) => (78, 78, 78),
        (Color::Accent, false) => (0, 95, 184),
        (Color::Accent, true) => (96, 205, 255),
        (Color::OnAccent, false) => (255, 255, 255),
        (Color::OnAccent, true) => (0, 0, 0),
        (Color::Tint(Tint::Red), _) => (209, 52, 56),
        (Color::Tint(Tint::Orange), _) => (247, 99, 12),
        (Color::Tint(Tint::Green), _) => (16, 137, 62),
        (Color::Tint(Tint::Gray), _) => (138, 138, 138),
        (Color::Tint(Tint::Blue), false) => (0, 95, 184),
        (Color::Tint(Tint::Blue), true) => (96, 205, 255),
    }
}

/// Bouton : fond, contour, libellé centré, zone cliquable.
fn button(
    paints: &mut Vec<Paint>,
    hits: &mut Vec<(Rect, Hit)>,
    rect: Rect,
    label: &str,
    primary: bool,
    hit: Hit,
) {
    let (fill, text) = if primary {
        (Color::Accent, Color::OnAccent)
    } else {
        (Color::Button, Color::Text)
    };
    paints.push(Paint::Fill {
        rect,
        radius: 4,
        color: fill,
    });
    if !primary {
        paints.push(Paint::Border {
            rect,
            radius: 4,
            color: Color::ButtonBorder,
        });
    }
    paints.push(Paint::Text {
        rect,
        text: label.to_owned(),
        size: 12,
        weight: Weight::Regular,
        font: Font::Ui,
        color: text,
        align: Align::Center,
    });
    hits.push((rect, hit));
}

fn text(rect: Rect, text: &str, size: i32, weight: Weight, color: Color) -> Paint {
    Paint::Text {
        rect,
        text: text.to_owned(),
        size,
        weight,
        font: Font::Ui,
        color,
        align: Align::Left,
    }
}

/// Largeur logique approximative d'un libellé de bouton (Segoe UI 12 pt : ~7 px par caractère).
fn button_width(label: &str) -> i32 {
    let chars = i32::try_from(label.chars().count()).unwrap_or(i32::MAX / 8);
    (chars * 7 + 24).clamp(64, 160)
}

/// Flyout des sessions à l'instant `now`.
pub fn sessions(model: &Flyout, now: i64, lang: Lang) -> Layout {
    let mut paints = vec![Paint::Fill {
        rect: Rect::new(0, 0, WIDTH, 0), // hauteur posée à la fin
        radius: 0,
        color: Color::Surface,
    }];
    let mut hits = Vec::new();

    // En-tête.
    paints.push(text(
        Rect::new(16, 14, WIDTH - 32, 20),
        &model.title,
        14,
        Weight::Semibold,
        Color::Text,
    ));
    paints.push(text(
        Rect::new(16, 35, WIDTH - 32, 16),
        &model.subtitle,
        12,
        Weight::Regular,
        Color::Secondary,
    ));
    let mut y = 62;

    // Lignes.
    let stop_width = button_width(&model.stop_label);
    if let Some(empty) = &model.empty {
        let card = Rect::new(8, y, WIDTH - 16, 44);
        paints.push(Paint::Fill {
            rect: card,
            radius: 6,
            color: Color::Card,
        });
        paints.push(Paint::Border {
            rect: card,
            radius: 6,
            color: Color::CardBorder,
        });
        paints.push(text(
            Rect::new(20, y + 14, WIDTH - 40, 16),
            empty,
            12,
            Weight::Regular,
            Color::Secondary,
        ));
        y += 44 + 4;
    }
    for row in &model.rows {
        let card = Rect::new(8, y, WIDTH - 16, 56);
        paints.push(Paint::Fill {
            rect: card,
            radius: 6,
            color: Color::Card,
        });
        paints.push(Paint::Border {
            rect: card,
            radius: 6,
            color: Color::CardBorder,
        });
        paints.push(Paint::Text {
            rect: Rect::new(18, y + 16, 24, 24),
            text: glyph_char(row.glyph).to_string(),
            size: 16,
            weight: Weight::Regular,
            font: Font::Icons,
            color: if row.alert {
                Color::Tint(Tint::Red)
            } else {
                Color::Secondary
            },
            align: Align::Center,
        });
        let stop = Rect::new(WIDTH - 18 - stop_width, y + 13, stop_width, 30);
        let text_width = stop.x - 52 - 8;
        paints.push(text(
            Rect::new(52, y + 9, text_width, 19),
            &row.title,
            13,
            Weight::Semibold,
            Color::Text,
        ));
        paints.push(text(
            Rect::new(52, y + 29, text_width, 17),
            &row_detail(row, now, lang),
            12,
            Weight::Regular,
            Color::Secondary,
        ));
        button(
            &mut paints,
            &mut hits,
            stop,
            &model.stop_label,
            false,
            Hit::Stop(row.session_id),
        );
        y += 56 + 4;
    }
    y += 4;

    // Pied.
    let footer = Rect::new(0, y, WIDTH, 56);
    paints.push(Paint::Fill {
        rect: footer,
        radius: 0,
        color: Color::Footer,
    });
    paints.push(Paint::Fill {
        rect: Rect::new(0, y, WIDTH, 1),
        radius: 0,
        color: Color::Separator,
    });
    let (label, tint) = &model.footer;
    paints.push(Paint::Fill {
        rect: Rect::new(16, y + 25, 7, 7),
        radius: 4,
        color: Color::Tint(*tint),
    });
    let mut label_width = WIDTH - 31 - 16;
    if let Some(stop_all) = &model.stop_all {
        let width = button_width(stop_all) + 16;
        let rect = Rect::new(WIDTH - 16 - width, y + 12, width, 32);
        button(&mut paints, &mut hits, rect, stop_all, true, Hit::StopAll);
        label_width = rect.x - 31 - 8;
    }
    paints.push(text(
        Rect::new(31, y + 20, label_width, 17),
        label,
        12,
        Weight::Regular,
        Color::Secondary,
    ));
    let height = y + 56;
    if let Some(Paint::Fill { rect, .. }) = paints.first_mut() {
        rect.h = height;
    }
    Layout {
        width: WIDTH,
        height,
        paints,
        hits,
    }
}

#[cfg(test)]
mod tests {
    use rmm_desktop::tray::{Device, MenuSession, MenuState};
    use rmm_protocol::relay::ChannelKind;

    use super::super::flyout::flyout;
    use super::*;

    fn state(kinds: &[ChannelKind]) -> MenuState {
        MenuState {
            sessions: kinds
                .iter()
                .map(|kind| MenuSession {
                    session_id: SessionId::new_random(),
                    kind: *kind,
                    operator: "tech@aidalinfo.fr".into(),
                    started_at: 0,
                })
                .collect(),
            connected: true,
            device: Some(Device {
                name: "PC-ACCUEIL".into(),
                address: Some("10.0.2.15".into()),
                agent_version: "0.3.0".into(),
            }),
        }
    }

    fn texts(layout: &Layout) -> Vec<&str> {
        layout
            .paints
            .iter()
            .filter_map(|paint| match paint {
                Paint::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn chaque_ligne_a_son_bouton_et_tout_arreter_est_dans_le_pied() {
        let state = state(&[ChannelKind::Desktop, ChannelKind::Terminal]);
        let model = flyout(&state, Lang::Fr);
        let layout = sessions(&model, 13 * 60, Lang::Fr);
        assert_eq!(layout.width, WIDTH);
        // En-tête 62 + deux lignes (56 + 4) + 4 + pied 56.
        assert_eq!(layout.height, 62 + 2 * 60 + 4 + 56);
        let all = texts(&layout);
        assert!(all.contains(&"Prise en main du bureau"));
        assert!(all.contains(&"tech@aidalinfo.fr · 13 min"));
        assert!(all.contains(&"Tout arrêter"));
        assert!(all.contains(&"PC-ACCUEIL · 10.0.2.15"));

        // Les boutons « Arrêter » visent chacun leur session.
        let stops: Vec<Hit> = layout
            .hits
            .iter()
            .map(|(_, hit)| *hit)
            .filter(|hit| matches!(hit, Hit::Stop(_)))
            .collect();
        assert_eq!(
            stops,
            vec![
                Hit::Stop(state.sessions[0].session_id),
                Hit::Stop(state.sessions[1].session_id)
            ]
        );
        let (first, _) = layout.hits[0];
        assert_eq!(
            layout.hit(first.x + 2, first.y + 2),
            Some(Hit::Stop(state.sessions[0].session_id))
        );
        assert_eq!(layout.hit(2, 2), None);
        assert!(layout.hits.iter().any(|(_, hit)| *hit == Hit::StopAll));
        // Rien ne dépasse le flyout.
        for paint in &layout.paints {
            let rect = match paint {
                Paint::Fill { rect, .. }
                | Paint::Border { rect, .. }
                | Paint::Text { rect, .. } => rect,
            };
            assert!(rect.x >= 0 && rect.x + rect.w <= WIDTH, "{paint:?}");
            assert!(rect.y >= 0 && rect.y + rect.h <= layout.height, "{paint:?}");
        }
    }

    #[test]
    fn sans_session_le_flyout_le_dit_sans_bouton() {
        let layout = sessions(&flyout(&state(&[]), Lang::Fr), 0, Lang::Fr);
        assert!(layout.hits.is_empty());
        assert!(texts(&layout).contains(&"Autres actions à distance non affichées ici."));
        assert_eq!(layout.height, 62 + 48 + 4 + 56);
    }

    #[test]
    fn mise_a_l_echelle_et_palettes() {
        assert_eq!(
            Rect::new(10, 20, 30, 40).scaled(1.5),
            Rect::new(15, 30, 45, 60)
        );
        assert_ne!(rgb(Color::Surface, false), rgb(Color::Surface, true));
        assert_ne!(rgb(Color::Text, false), rgb(Color::Text, true));
        assert_eq!(glyph_char(Glyph::Terminal), '\u{E756}');
    }
}
