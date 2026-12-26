//! Entrées du technicien → actions du service d'accessibilité Android (ADR 0020).
//!
//! Le navigateur envoie les événements pointeur ordinaires du bureau distant, en pixels de l'image
//! reçue. Un téléphone n'a ni souris ni clavier physique : on en fait des **gestes**
//! (`dispatchGesture` côté Java), décrits par un trait (points en fraction de l'écran, 0 à 1) et une
//! durée.
//!
//! - bouton gauche enfoncé → début du trait ; déplacements → points ; relâché → le geste part, avec
//!   la durée réellement écoulée : un clic court donne un **toucher**, un bouton tenu sans bouger un
//!   **appui long**, un déplacement un **glisser** ;
//! - bouton droit → appui long au point visé ;
//! - bouton « précédent » de la souris → Retour ; bouton du milieu → Accueil ;
//! - molette → court balayage vertical ;
//! - `mobile_action` (Retour, Accueil, Récents, Notifications) et `type_text` passent tels quels ;
//! - touches (outil `desktop_key` d'un agent IA ; la visionneuse de la console n'en envoie pas pour
//!   un téléphone) : Échap → Retour, comme un clavier physique branché au téléphone ; Entrée,
//!   Retour arrière, Suppr, Tab et flèches → touche d'édition rejouée dans le champ actif
//!   ([`EditKey`]) ; les autres (lettres, modificateurs) sont ignorées : le texte passe par
//!   `type_text`.
//!
//! Le geste est envoyé au relâchement : un trait unique, que toutes les versions d'Android rejouent
//! (pas de trait continu `continueStroke`). Le technicien voit donc l'effet d'un glisser à la fin
//! du mouvement, pas pendant.

use std::time::{Duration, Instant};

use rmm_protocol::desktop::{DesktopControl, MobileAction, MouseButton};

/// Nombre maximal de points d'un trait (au-delà, un point sur deux est retiré).
pub const MAX_POINTS: usize = 128;
/// Durée minimale d'un geste : un toucher plus court est ignoré par certains systèmes.
pub const MIN_DURATION: Duration = Duration::from_millis(50);
/// Durée maximale d'un geste (Android en accepte 60 s ; au-delà de 10 s, c'est une erreur).
pub const MAX_DURATION: Duration = Duration::from_secs(10);
/// Durée de l'appui long du bouton droit.
pub const LONG_PRESS: Duration = Duration::from_millis(800);
/// Durée d'un balayage de molette.
pub const WHEEL_DURATION: Duration = Duration::from_millis(150);
/// Course d'un cran de molette, en fraction de la hauteur de l'écran.
pub const WHEEL_STEP: f32 = 0.15;
/// Course maximale d'un balayage de molette.
pub const WHEEL_MAX: f32 = 0.6;
/// Écart minimal entre deux points gardés (fraction de l'écran).
const MIN_STEP: f32 = 0.002;

/// Point de l'écran, en fraction de sa largeur et de sa hauteur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    fn distance(self, other: Self) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

/// Geste à rejouer : un trait et sa durée.
#[derive(Debug, Clone, PartialEq)]
pub struct Gesture {
    pub points: Vec<Point>,
    pub duration: Duration,
}

/// Touche d'édition rejouée dans le champ actif.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EditKey {
    Enter,
    Backspace,
    Delete,
    Tab,
    Up,
    Down,
    Left,
    Right,
}

/// Ce que le service d'accessibilité doit faire.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Gesture(Gesture),
    Global(MobileAction),
    Text(String),
    Key(EditKey),
}

/// Touche enfoncée (`KeyboardEvent.code`) → action, s'il y en a une.
fn key_action(code: &str) -> Option<Action> {
    let edit = match code {
        "Escape" | "BrowserBack" => return Some(Action::Global(MobileAction::Back)),
        "Enter" | "NumpadEnter" => EditKey::Enter,
        "Backspace" => EditKey::Backspace,
        "Delete" => EditKey::Delete,
        "Tab" => EditKey::Tab,
        "ArrowUp" => EditKey::Up,
        "ArrowDown" => EditKey::Down,
        "ArrowLeft" => EditKey::Left,
        "ArrowRight" => EditKey::Right,
        _ => return None,
    };
    Some(Action::Key(edit))
}

/// Trait en cours (bouton gauche enfoncé).
#[derive(Debug, Clone)]
struct Stroke {
    points: Vec<Point>,
    started: Instant,
}

/// Assemble les événements pointeur en gestes.
#[derive(Debug, Default)]
pub struct GestureBuilder {
    stroke: Option<Stroke>,
    last: Option<Point>,
}

/// Position en pixels de l'image (largeur `extent`) → fraction de l'écran, au centre du pixel.
pub fn fraction(position: u16, extent: u32) -> f32 {
    if extent == 0 {
        return 0.5;
    }
    let value = (f32::from(position) + 0.5) / extent as f32;
    value.clamp(0.0, 1.0)
}

impl GestureBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Vrai si un trait est en cours.
    pub fn in_stroke(&self) -> bool {
        self.stroke.is_some()
    }

    /// Traite une entrée ; `image` est la taille de l'image vue par le technicien. Rend l'action à
    /// faire, s'il y en a une.
    pub fn handle(
        &mut self,
        control: &DesktopControl,
        image: (u32, u32),
        now: Instant,
    ) -> Option<Action> {
        let point = |x: u16, y: u16| Point {
            x: fraction(x, image.0),
            y: fraction(y, image.1),
        };
        match control {
            DesktopControl::PointerMove { x, y, .. } => {
                let p = point(*x, *y);
                self.last = Some(p);
                if let Some(stroke) = &mut self.stroke {
                    push_point(&mut stroke.points, p);
                }
                None
            }
            DesktopControl::PointerButton {
                button, down, x, y, ..
            } => {
                let p = point(*x, *y);
                self.last = Some(p);
                self.button(*button, *down, p, now)
            }
            DesktopControl::Wheel { dy, .. } => self.wheel(*dy),
            DesktopControl::MobileAction { action, .. } => Some(Action::Global(*action)),
            DesktopControl::TypeText { text, .. } => Some(Action::Text(text.clone())),
            // Une touche agit quand elle est enfoncée ; le relâchement ne fait rien.
            DesktopControl::Key {
                code, down: true, ..
            } => key_action(code),
            DesktopControl::ReleaseAll => {
                self.stroke = None;
                None
            }
            _ => None,
        }
    }

    fn button(
        &mut self,
        button: MouseButton,
        down: bool,
        p: Point,
        now: Instant,
    ) -> Option<Action> {
        match (button, down) {
            (MouseButton::Left, true) => {
                self.stroke = Some(Stroke {
                    points: vec![p],
                    started: now,
                });
                None
            }
            (MouseButton::Left, false) => {
                let mut stroke = self.stroke.take()?;
                push_point(&mut stroke.points, p);
                let duration = now
                    .saturating_duration_since(stroke.started)
                    .clamp(MIN_DURATION, MAX_DURATION);
                Some(Action::Gesture(Gesture {
                    points: stroke.points,
                    duration,
                }))
            }
            (MouseButton::Right, true) => Some(Action::Gesture(Gesture {
                points: vec![p],
                duration: LONG_PRESS,
            })),
            (MouseButton::Back, true) => Some(Action::Global(MobileAction::Back)),
            (MouseButton::Middle, true) => Some(Action::Global(MobileAction::Home)),
            _ => None,
        }
    }

    /// Molette (unités Windows, 120 par cran, positif = vers le haut) → balayage vertical depuis
    /// la dernière position du pointeur : faire défiler vers le haut, c'est glisser le doigt vers
    /// le bas.
    fn wheel(&mut self, dy: i16) -> Option<Action> {
        if dy == 0 {
            return None;
        }
        let notches = (f32::from(dy.unsigned_abs()) / 120.0).max(1.0);
        let travel = (notches * WHEEL_STEP).min(WHEEL_MAX);
        let start = self.last.unwrap_or(Point { x: 0.5, y: 0.5 });
        let direction = if dy > 0 { 1.0 } else { -1.0 };
        // Départ ramené dans l'écran pour que le trait entier y tienne.
        let from_y = if direction > 0.0 {
            start.y.clamp(0.05, 0.95 - travel)
        } else {
            start.y.clamp(0.05 + travel, 0.95)
        };
        let x = start.x.clamp(0.05, 0.95);
        Some(Action::Gesture(Gesture {
            points: vec![
                Point { x, y: from_y },
                Point {
                    x,
                    y: from_y + direction * travel,
                },
            ],
            duration: WHEEL_DURATION,
        }))
    }
}

/// Ajoute un point s'il s'écarte assez du précédent ; un trait trop long perd un point sur deux
/// (le premier et le dernier sont gardés).
fn push_point(points: &mut Vec<Point>, p: Point) {
    if points
        .last()
        .is_some_and(|last| last.distance(p) < MIN_STEP)
    {
        return;
    }
    points.push(p);
    if points.len() > MAX_POINTS {
        let last = points.len() - 1;
        let kept: Vec<Point> = points
            .iter()
            .enumerate()
            .filter(|(index, _)| index % 2 == 0 || *index == last)
            .map(|(_, p)| *p)
            .collect();
        *points = kept;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE: (u32, u32) = (540, 1200);

    fn button(button: MouseButton, down: bool, x: u16, y: u16) -> DesktopControl {
        DesktopControl::PointerButton {
            button,
            down,
            x,
            y,
            input_seq: 1,
        }
    }

    fn mv(x: u16, y: u16) -> DesktopControl {
        DesktopControl::PointerMove { x, y, input_seq: 1 }
    }

    fn gesture(action: Option<Action>) -> Gesture {
        match action {
            Some(Action::Gesture(gesture)) => gesture,
            other => panic!("geste attendu, reçu {other:?}"),
        }
    }

    #[test]
    fn les_coordonnees_sont_des_fractions_de_l_image() {
        assert!((fraction(0, 540) - 0.5 / 540.0).abs() < 1e-6);
        assert!((fraction(539, 540) - 539.5 / 540.0).abs() < 1e-6);
        assert_eq!(fraction(2000, 540), 1.0, "hors image : ramené au bord");
        assert_eq!(fraction(10, 0), 0.5);
    }

    #[test]
    fn un_clic_court_est_un_toucher() {
        let mut builder = GestureBuilder::new();
        let t0 = Instant::now();
        assert_eq!(
            builder.handle(&button(MouseButton::Left, true, 270, 600), IMAGE, t0),
            None
        );
        assert!(builder.in_stroke());
        let tap = gesture(builder.handle(
            &button(MouseButton::Left, false, 270, 600),
            IMAGE,
            t0 + Duration::from_millis(10),
        ));
        assert_eq!(tap.points.len(), 1);
        assert!((tap.points[0].x - 270.5 / 540.0).abs() < 1e-6);
        assert!((tap.points[0].y - 600.5 / 1200.0).abs() < 1e-6);
        assert_eq!(tap.duration, MIN_DURATION);
        assert!(!builder.in_stroke());
    }

    #[test]
    fn un_bouton_tenu_sans_bouger_est_un_appui_long() {
        let mut builder = GestureBuilder::new();
        let t0 = Instant::now();
        builder.handle(&button(MouseButton::Left, true, 100, 100), IMAGE, t0);
        let long = gesture(builder.handle(
            &button(MouseButton::Left, false, 100, 100),
            IMAGE,
            t0 + Duration::from_millis(900),
        ));
        assert_eq!(long.points.len(), 1);
        assert_eq!(long.duration, Duration::from_millis(900));
        // Plafond : un bouton oublié enfoncé ne donne pas un geste de plusieurs minutes.
        builder.handle(&button(MouseButton::Left, true, 100, 100), IMAGE, t0);
        let capped = gesture(builder.handle(
            &button(MouseButton::Left, false, 100, 100),
            IMAGE,
            t0 + Duration::from_secs(120),
        ));
        assert_eq!(capped.duration, MAX_DURATION);
    }

    #[test]
    fn un_glisser_garde_le_trajet() {
        let mut builder = GestureBuilder::new();
        let t0 = Instant::now();
        builder.handle(&button(MouseButton::Left, true, 270, 1000), IMAGE, t0);
        builder.handle(&mv(270, 800), IMAGE, t0);
        builder.handle(&mv(270, 800), IMAGE, t0); // doublon ignoré
        builder.handle(&mv(270, 400), IMAGE, t0);
        let swipe = gesture(builder.handle(
            &button(MouseButton::Left, false, 270, 200),
            IMAGE,
            t0 + Duration::from_millis(300),
        ));
        assert_eq!(swipe.points.len(), 4);
        assert!(swipe.points[0].y > swipe.points[3].y, "vers le haut");
        assert_eq!(swipe.duration, Duration::from_millis(300));
    }

    #[test]
    fn un_trait_tres_long_est_allege() {
        let mut builder = GestureBuilder::new();
        let t0 = Instant::now();
        builder.handle(&button(MouseButton::Left, true, 0, 0), IMAGE, t0);
        for i in 0..1000u16 {
            builder.handle(&mv(i % 540, i), IMAGE, t0);
        }
        let stroke = gesture(builder.handle(
            &button(MouseButton::Left, false, 539, 1199),
            IMAGE,
            t0 + Duration::from_secs(1),
        ));
        assert!(stroke.points.len() <= MAX_POINTS);
        let last = stroke.points.last().expect("dernier point");
        assert!(
            (last.x - 539.5 / 540.0).abs() < 1e-6,
            "le dernier point est gardé"
        );
    }

    #[test]
    fn deplacement_sans_bouton_et_relache_orphelin_ne_font_rien() {
        let mut builder = GestureBuilder::new();
        let t0 = Instant::now();
        assert_eq!(builder.handle(&mv(10, 10), IMAGE, t0), None);
        assert_eq!(
            builder.handle(&button(MouseButton::Left, false, 10, 10), IMAGE, t0),
            None
        );
        builder.handle(&button(MouseButton::Left, true, 10, 10), IMAGE, t0);
        assert_eq!(builder.handle(&DesktopControl::ReleaseAll, IMAGE, t0), None);
        assert_eq!(
            builder.handle(&button(MouseButton::Left, false, 10, 10), IMAGE, t0),
            None,
            "le trait a été abandonné"
        );
    }

    #[test]
    fn boutons_droit_milieu_et_precedent() {
        let mut builder = GestureBuilder::new();
        let t0 = Instant::now();
        let long = gesture(builder.handle(&button(MouseButton::Right, true, 5, 5), IMAGE, t0));
        assert_eq!(long.duration, LONG_PRESS);
        assert_eq!(
            builder.handle(&button(MouseButton::Right, false, 5, 5), IMAGE, t0),
            None
        );
        assert_eq!(
            builder.handle(&button(MouseButton::Back, true, 5, 5), IMAGE, t0),
            Some(Action::Global(MobileAction::Back))
        );
        assert_eq!(
            builder.handle(&button(MouseButton::Middle, true, 5, 5), IMAGE, t0),
            Some(Action::Global(MobileAction::Home))
        );
        assert_eq!(
            builder.handle(&button(MouseButton::Forward, true, 5, 5), IMAGE, t0),
            None
        );
    }

    #[test]
    fn la_molette_devient_un_balayage_qui_tient_dans_l_ecran() {
        let mut builder = GestureBuilder::new();
        let t0 = Instant::now();
        builder.handle(&mv(270, 1190), IMAGE, t0);
        let up = gesture(builder.handle(
            &DesktopControl::Wheel {
                dx: 0,
                dy: 120,
                input_seq: 1,
            },
            IMAGE,
            t0,
        ));
        assert_eq!(up.points.len(), 2);
        assert!(
            up.points[1].y > up.points[0].y,
            "défiler vers le haut : doigt vers le bas"
        );
        assert!(up.points.iter().all(|p| (0.0..=1.0).contains(&p.y)));
        let down = gesture(builder.handle(
            &DesktopControl::Wheel {
                dx: 0,
                dy: -1200,
                input_seq: 1,
            },
            IMAGE,
            t0,
        ));
        assert!(down.points[1].y < down.points[0].y);
        assert!(((down.points[0].y - down.points[1].y) - WHEEL_MAX).abs() < 1e-6);
        assert!(down.points.iter().all(|p| (0.0..=1.0).contains(&p.y)));
        assert_eq!(
            builder.handle(
                &DesktopControl::Wheel {
                    dx: 120,
                    dy: 0,
                    input_seq: 1
                },
                IMAGE,
                t0
            ),
            None
        );
    }

    #[test]
    fn actions_systeme_et_texte_passent_tels_quels() {
        let mut builder = GestureBuilder::new();
        let t0 = Instant::now();
        assert_eq!(
            builder.handle(
                &DesktopControl::MobileAction {
                    action: MobileAction::Notifications,
                    input_seq: 3
                },
                IMAGE,
                t0
            ),
            Some(Action::Global(MobileAction::Notifications))
        );
        assert_eq!(
            builder.handle(
                &DesktopControl::TypeText {
                    text: "bonjour".into(),
                    input_seq: 4
                },
                IMAGE,
                t0
            ),
            Some(Action::Text("bonjour".into()))
        );
    }

    #[test]
    fn echap_est_retour_et_les_touches_d_edition_vont_au_champ_actif() {
        let mut builder = GestureBuilder::new();
        let t0 = Instant::now();
        let mut key = |code: &str, down: bool| {
            builder.handle(
                &DesktopControl::Key {
                    code: code.into(),
                    down,
                    input_seq: 5,
                    num_lock: None,
                },
                IMAGE,
                t0,
            )
        };
        assert_eq!(
            key("Escape", true),
            Some(Action::Global(MobileAction::Back))
        );
        assert_eq!(key("Escape", false), None, "le relâchement ne fait rien");
        for (code, edit) in [
            ("Enter", EditKey::Enter),
            ("NumpadEnter", EditKey::Enter),
            ("Backspace", EditKey::Backspace),
            ("Delete", EditKey::Delete),
            ("Tab", EditKey::Tab),
            ("ArrowUp", EditKey::Up),
            ("ArrowDown", EditKey::Down),
            ("ArrowLeft", EditKey::Left),
            ("ArrowRight", EditKey::Right),
        ] {
            assert_eq!(key(code, true), Some(Action::Key(edit)), "{code}");
            assert_eq!(key(code, false), None, "{code}");
        }
        for ignored in ["KeyA", "ShiftLeft", "ControlLeft", "MetaLeft", "F5", "Home"] {
            assert_eq!(
                key(ignored, true),
                None,
                "{ignored} : le texte passe par type_text"
            );
        }
    }
}
