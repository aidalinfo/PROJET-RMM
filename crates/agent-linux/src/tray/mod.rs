//! Icône des sessions de techniciens dans la zone de notification (maquette « Barre système » 1d
//! et 1e ; décisions : `docs/adr/0023-icone-des-sessions-linux.md`).
//!
//! Le service garde sous le compte de l'utilisateur de la console l'assistant `rmm-agent
//! tray-helper` ([`helper`]), relié par ses tubes standard (protocole commun :
//! [`rmm_desktop::tray`]). L'assistant publie un **StatusNotifierItem** et son menu
//! (`com.canonical.dbusmenu`) sur le bus de session, par la caisse `ksni` (Rust pur, zbus) :
//!
//! - icône dessinée ici ([`icon_pixmaps`]) : bouée, pastille **orange** (terminal, fichiers) ou
//!   **rouge** (un technicien voit l'écran), grisée hors ligne ;
//! - menu ([`menu`]) : titre et nombre de sessions, une ligne par session (type, technicien, durée)
//!   suivie de « Terminer », « Tout terminer » dès deux sessions, poste et connexion ;
//! - fin d'une prise en main ou d'un terminal : notification du bureau (`notify-send`).
//!
//! Tout ce module est testé sous Linux, sauf l'appel au bus (assistant).

pub mod helper;

use rmm_desktop::tray::view::{self, IconState, Machine};
use rmm_desktop::tray::{Lang, MenuState};
use rmm_protocol::ids::SessionId;

/// Sous-commande du binaire qui lance l'assistant de l'icône.
pub const HELPER_COMMAND: &str = "tray-helper";

/// Langue de l'utilisateur d'après son environnement (`LC_ALL`, puis `LC_MESSAGES`, puis `LANG` ;
/// `fr_FR.UTF-8` → français, sinon anglais).
pub fn lang_from_env(get: impl Fn(&str) -> Option<String>) -> Lang {
    let tag = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(get)
        .find(|value| !value.is_empty() && value != "C" && value != "POSIX");
    Lang::from_tag(tag.as_deref())
}

/// Ce que fait une ligne cliquable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    End(SessionId),
    EndAll,
}

/// Ligne du menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// Texte non cliquable.
    Label(String),
    Action {
        label: String,
        action: Action,
    },
    Separator,
}

/// Durée courte d'une ligne du menu : `moins d'1 min`, `13 min`, `1 h 05`.
pub fn short_duration(seconds: i64, lang: Lang) -> String {
    let seconds = seconds.max(0);
    let (hours, minutes) = (seconds / 3600, (seconds / 60) % 60);
    if hours > 0 {
        format!("{hours} h {minutes:02}")
    } else if minutes > 0 {
        format!("{minutes} min")
    } else {
        match lang {
            Lang::Fr => "moins d'1 min".to_owned(),
            Lang::En => "under 1 min".to_owned(),
        }
    }
}

/// Menu pour `state` à l'instant `now` (secondes Unix).
pub fn menu(state: &MenuState, lang: Lang, now: i64) -> Vec<Entry> {
    let model = view::popover(state, lang, Machine::Linux);
    let mut header = model.title.clone();
    if let Some((badge, _)) = &model.badge {
        header.push_str(&format!(" — {badge}"));
    }
    let mut entries = vec![Entry::Label(header)];
    if let Some((title, detail)) = &model.empty {
        entries.push(Entry::Label(title.clone()));
        entries.push(Entry::Label(detail.clone()));
    }
    for card in &model.cards {
        entries.push(Entry::Separator);
        // Prise en main : le titre est le technicien, le sous-titre le type ; terminal et fichiers :
        // l'inverse. La ligne dit toujours le type d'abord.
        let (kind, operator) = if card.chips.is_empty() {
            (&card.title, &card.subtitle)
        } else {
            (&card.subtitle, &card.title)
        };
        let mut line = format!(
            "{kind} — {operator} — {}",
            short_duration(now - card.started_at, lang)
        );
        if let Some(note) = &card.note {
            line.push_str(&format!(" ({})", note.to_lowercase()));
        }
        entries.push(Entry::Label(line));
        entries.push(Entry::Action {
            label: card.end_label.clone(),
            action: Action::End(card.session_id),
        });
    }
    entries.push(Entry::Separator);
    if let Some(end_all) = &model.end_all {
        entries.push(Entry::Action {
            label: end_all.clone(),
            action: Action::EndAll,
        });
    }
    entries.push(Entry::Label(model.footer.0.clone()));
    entries
}

/// Couleur RGBA.
type Rgba = [u8; 4];

const RING: Rgba = [0xd8, 0xdb, 0xe0, 0xff];
const OUTLINE: Rgba = [0x2b, 0x2f, 0x36, 0xff];
const RED: Rgba = [0xe5, 0x39, 0x35, 0xff];
const ORANGE: Rgba = [0xf5, 0x9e, 0x0b, 0xff];

/// Tailles fournies au panneau (il choisit la plus proche de la sienne).
pub const ICON_SIZES: [i32; 4] = [16, 22, 32, 48];

/// Icône de `size` × `size` points pour `state`, en ARGB32 octets de poids fort d'abord (format
/// `IconPixmap` du StatusNotifierItem) : une bouée claire cerclée de sombre (lisible sur un panneau
/// clair comme sombre), pastille en bas à droite, moitié transparente hors ligne.
pub fn icon_argb(state: IconState, size: i32) -> Vec<u8> {
    let size = size.max(1);
    let side = f64::from(size);
    let center = side / 2.0;
    let outer = side * 0.46;
    let inner = side * 0.22;
    let badge = match state {
        IconState::Screen => Some(RED),
        IconState::Background => Some(ORANGE),
        IconState::Offline | IconState::Idle => None,
    };
    let (badge_x, badge_y, badge_r) = (side * 0.76, side * 0.76, side * 0.24);
    let alpha_scale = if state == IconState::Offline {
        0.45
    } else {
        1.0
    };
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            let distance = ((px - center).powi(2) + (py - center).powi(2)).sqrt();
            // Anneau : contour sombre d'un pixel (au moins), cœur clair, croix des sangles.
            let edge = (side / 16.0).max(1.0);
            let mut color: Option<Rgba> = if distance <= outer && distance >= inner {
                let near_edge = outer - distance < edge || distance - inner < edge;
                let strap = (px - center).abs() < side * 0.07 || (py - center).abs() < side * 0.07;
                Some(if near_edge || strap { OUTLINE } else { RING })
            } else {
                None
            };
            if let Some(dot) = badge {
                let from_badge = ((px - badge_x).powi(2) + (py - badge_y).powi(2)).sqrt();
                if from_badge <= badge_r {
                    color = Some(if badge_r - from_badge < edge {
                        OUTLINE
                    } else {
                        dot
                    });
                }
            }
            let [r, g, b, a] = color.unwrap_or([0, 0, 0, 0]);
            let a = (f64::from(a) * alpha_scale).round() as u8;
            data.extend_from_slice(&[a, r, g, b]);
        }
    }
    data
}

/// Les icônes de toutes les tailles de [`ICON_SIZES`].
pub fn icon_pixmaps(state: IconState) -> Vec<(i32, Vec<u8>)> {
    ICON_SIZES
        .iter()
        .map(|&size| (size, icon_argb(state, size)))
        .collect()
}

/// Arguments de `notify-send` pour le récapitulatif d'une session finie (2e) : titre, puis corps
/// (technicien, type, durée), sans passer par un interpréteur de commandes.
pub fn summary_notification(summary: &view::EndSummary) -> Vec<String> {
    let mut body = vec![summary.operator.clone(), summary.detail.clone()];
    for (name, value) in &summary.rows {
        body.push(format!("{name} : {value}"));
    }
    vec![
        "--app-name=rmm-agent".to_owned(),
        "--icon=dialog-information".to_owned(),
        "--".to_owned(),
        summary.title.clone(),
        body.join("\n"),
    ]
}

#[cfg(test)]
mod tests {
    use rmm_desktop::tray::{Device, MenuSession};
    use rmm_protocol::relay::ChannelKind;

    use super::*;

    fn session(kind: ChannelKind, operator: &str, at: i64) -> MenuSession {
        MenuSession {
            session_id: SessionId::new_random(),
            kind,
            operator: operator.into(),
            started_at: at,
        }
    }

    fn state(sessions: Vec<MenuSession>) -> MenuState {
        MenuState {
            sessions,
            connected: true,
            device: Some(Device {
                name: "ubuntu-ks".into(),
                address: Some("10.0.4.30".into()),
                agent_version: "0.2.4".into(),
            }),
        }
    }

    #[test]
    fn la_langue_vient_de_l_environnement() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |key: &str| {
                pairs
                    .iter()
                    .find(|(name, _)| *name == key)
                    .map(|(_, value)| (*value).to_owned())
            }
        };
        assert_eq!(lang_from_env(env(&[("LANG", "fr_FR.UTF-8")])), Lang::Fr);
        assert_eq!(
            lang_from_env(env(&[("LC_ALL", "en_US.UTF-8"), ("LANG", "fr_FR.UTF-8")])),
            Lang::En
        );
        assert_eq!(
            lang_from_env(env(&[("LC_ALL", "C"), ("LANG", "fr_BE.UTF-8")])),
            Lang::Fr
        );
        assert_eq!(lang_from_env(env(&[])), Lang::En);
    }

    #[test]
    fn sans_session_le_menu_le_dit() {
        let entries = menu(&state(vec![]), Lang::Fr, 0);
        assert_eq!(
            entries,
            vec![
                Entry::Label("Assistance à distance".into()),
                Entry::Label("Aucune session de technicien en cours".into()),
                Entry::Label("Autres actions à distance non affichées ici.".into()),
                Entry::Separator,
                Entry::Label("ubuntu-ks · 10.0.4.30".into()),
            ]
        );
    }

    #[test]
    fn chaque_session_a_sa_ligne_et_sa_fin_et_tout_terminer_des_deux() {
        let desktop = session(ChannelKind::Desktop, "tech@aidalinfo.fr", 1_000);
        let terminal = session(ChannelKind::Terminal, "dev@pulsemyit.fr", 0);
        let now = 1_000 + 13 * 60 + 4;
        let entries = menu(
            &state(vec![terminal.clone(), desktop.clone()]),
            Lang::Fr,
            now,
        );
        assert_eq!(
            entries[0],
            Entry::Label("Assistance à distance — 2 actives".into())
        );
        assert_eq!(
            entries[2],
            Entry::Label("Terminal — dev@pulsemyit.fr — 29 min (invisible à l'écran)".into())
        );
        assert_eq!(
            entries[3],
            Entry::Action {
                label: "Terminer".into(),
                action: Action::End(terminal.session_id)
            }
        );
        assert_eq!(
            entries[5],
            Entry::Label("Prise en main du bureau — tech@aidalinfo.fr — 13 min".into())
        );
        assert_eq!(
            entries[6],
            Entry::Action {
                label: "Terminer".into(),
                action: Action::End(desktop.session_id)
            }
        );
        assert!(entries.contains(&Entry::Action {
            label: "Tout terminer".into(),
            action: Action::EndAll
        }));

        // Une seule session : pas de « Tout terminer » ; hors ligne, le pied le dit.
        let mut one = state(vec![desktop]);
        one.connected = false;
        let entries = menu(&one, Lang::En, 1_000);
        assert!(!entries.iter().any(|entry| matches!(
            entry,
            Entry::Action {
                action: Action::EndAll,
                ..
            }
        )));
        assert_eq!(
            entries.last(),
            Some(&Entry::Label("ubuntu-ks · 10.0.4.30 · offline".into()))
        );
    }

    #[test]
    fn durees_courtes() {
        assert_eq!(short_duration(20, Lang::Fr), "moins d'1 min");
        assert_eq!(short_duration(784, Lang::Fr), "13 min");
        assert_eq!(short_duration(3_900, Lang::En), "1 h 05");
        assert_eq!(short_duration(-1, Lang::En), "under 1 min");
    }

    /// Pixel `(x, y)` d'une icône ARGB32 : `[a, r, g, b]`.
    fn pixel(data: &[u8], size: i32, x: i32, y: i32) -> [u8; 4] {
        let at = ((y * size + x) * 4) as usize;
        [data[at], data[at + 1], data[at + 2], data[at + 3]]
    }

    #[test]
    fn l_icone_a_sa_taille_et_sa_pastille() {
        for (size, data) in icon_pixmaps(IconState::Idle) {
            assert_eq!(data.len(), (size * size * 4) as usize);
        }
        let size = 32;
        let idle = icon_argb(IconState::Idle, size);
        // Coins transparents, anneau opaque.
        assert_eq!(pixel(&idle, size, 0, 0)[0], 0);
        assert_eq!(pixel(&idle, size, 16, 4)[0], 0xff);
        // Pastille : rouge pour l'écran, orange pour un terminal, rien au repos.
        let badge = (24, 24);
        let at_rest = pixel(&idle, size, badge.0, badge.1);
        assert_ne!(at_rest[1..], RED[..3]);
        assert_ne!(at_rest[1..], ORANGE[..3]);
        assert_eq!(
            pixel(&icon_argb(IconState::Screen, size), size, badge.0, badge.1),
            [0xff, RED[0], RED[1], RED[2]]
        );
        assert_eq!(
            pixel(
                &icon_argb(IconState::Background, size),
                size,
                badge.0,
                badge.1
            ),
            [0xff, ORANGE[0], ORANGE[1], ORANGE[2]]
        );
        // Hors ligne : à moitié transparente.
        let offline = icon_argb(IconState::Offline, size);
        assert!(pixel(&offline, size, 16, 4)[0] < 0x80);
    }

    #[test]
    fn le_recapitulatif_part_en_arguments() {
        let before = state(vec![session(ChannelKind::Desktop, "x\"; rm -rf ~", 0)]);
        let summaries = view::ended(&before, &state(vec![]), 125, Lang::Fr);
        let args = summary_notification(&summaries[0]);
        assert_eq!(args[2], "--");
        assert_eq!(args[3], "Session terminée");
        assert!(args[4].starts_with("x\"; rm -rf ~\n"));
        assert!(args[4].contains("Durée : 2 min 5 s"));
    }
}
