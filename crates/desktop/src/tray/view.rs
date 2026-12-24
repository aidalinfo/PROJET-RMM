//! Contenu affiché par l'icône (maquette « Barre système » : 1b popover macOS, 1c flyout Windows,
//! 1d menu Linux, 1e états, 2e récapitulatif ; ADR 0021), sans rien d'un système : chaque agent le
//! rend avec ses moyens (AppKit, Win32, StatusNotifierItem) et traduit les [`Glyph`].
//!
//! - icône : au repos, pastille **orange** pour une session sans écran (terminal, fichiers),
//!   **rouge** dès qu'un technicien voit l'écran (prioritaire), grisée hors ligne ;
//! - une carte par session : prise en main (initiales, puces « Écran » et « Contrôle »), terminal et
//!   transfert signalés « invisible à l'écran » ; chrono en direct ; « Terminer », et « Tout
//!   terminer » à partir de deux sessions ;
//! - pied : nom du poste, adresse, état de la connexion, version de l'agent ;
//! - récapitulatif à la fin d'une prise en main ou d'un terminal (jamais d'un transfert).
//!
//! Ce que la maquette montre et que le produit ne fait pas n'est pas affiché : enregistrement de
//! session (hors v1, CDC R2), suspension du contrôle, messagerie, demande d'assistance (N1).

use rmm_protocol::ids::SessionId;
use rmm_protocol::relay::ChannelKind;

use super::{Lang, MenuSession, MenuState};

/// Système du poste : il nomme la machine dans les textes (« ce Mac », « ce PC »).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Machine {
    Mac,
    Windows,
    Linux,
}

impl Machine {
    fn this(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Mac, Lang::Fr) => "ce Mac",
            (Self::Mac, Lang::En) => "this Mac",
            (Self::Windows, Lang::Fr) => "ce PC",
            (Self::Windows, Lang::En) => "this PC",
            (Self::Linux, Lang::Fr) => "ce poste",
            (Self::Linux, Lang::En) => "this computer",
        }
    }
}

/// Pictogramme, traduit par chaque système (SF Symbols, glyphes Segoe, noms d'icônes freedesktop).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    /// Assistance à distance (icône de l'agent).
    Support,
    Terminal,
    Files,
    Screen,
    Mouse,
    Check,
}

/// État de l'icône (1e), du plus prioritaire au moins prioritaire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconState {
    /// Un technicien voit et contrôle l'écran : pastille rouge.
    Screen,
    /// Session sans écran (terminal, fichiers) : pastille orange.
    Background,
    /// Serveur injoignable : icône grisée.
    Offline,
    /// Agent connecté, aucune session.
    Idle,
}

/// Couleur d'une pastille ou d'un accent (couleurs système de macOS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tint {
    Red,
    Orange,
    Green,
    Gray,
    Blue,
}

/// Icône de la barre des menus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusIcon {
    pub state: IconState,
    /// Pastille à côté de l'icône (« ● 2 ») et sa couleur ; absente au repos.
    pub badge: Option<(String, Tint)>,
    pub tooltip: String,
}

/// Avatar d'une carte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Avatar {
    /// Initiales sur un rond teinté (prise en main).
    Initials(String),
    /// Pictogramme sur un rond sombre (terminal, fichiers).
    Symbol(Glyph),
}

/// Puce de droits (« Écran », « Contrôle »).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chip {
    pub glyph: Glyph,
    pub label: String,
}

/// Carte d'une session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub session_id: SessionId,
    pub avatar: Avatar,
    pub title: String,
    pub subtitle: String,
    /// Troisième ligne discrète (« invisible à l'écran » d'un terminal ou d'un transfert).
    pub note: Option<String>,
    /// Puces (prise en main seulement) ; une carte sans puce est compacte (une ligne).
    pub chips: Vec<Chip>,
    /// Ouverture, en secondes Unix : le chrono en part.
    pub started_at: i64,
    pub end_label: String,
}

/// Contenu du popover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PopoverModel {
    pub title: String,
    pub subtitle: String,
    /// Pastille « 2 actives » de l'en-tête et sa couleur.
    pub badge: Option<(String, Tint)>,
    /// Texte quand aucune session n'est ouverte (titre, détail).
    pub empty: Option<(String, String)>,
    pub cards: Vec<Card>,
    /// « Tout terminer », à partir de deux sessions.
    pub end_all: Option<String>,
    /// Pied : texte et couleur du point d'état de la connexion.
    pub footer: (String, Tint),
}

/// Récapitulatif d'une session finie (2e).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndSummary {
    pub title: String,
    /// Technicien.
    pub operator: String,
    pub detail: String,
    /// Lignes « libellé — valeur ».
    pub rows: Vec<(String, String)>,
    pub ok_label: String,
}

/// Durée affichée par l'auto-fermeture du récapitulatif.
pub const SUMMARY_SECONDS: i64 = 10;

/// Sessions qui montrent l'écran à un technicien.
fn sees_screen(session: &MenuSession) -> bool {
    session.kind == ChannelKind::Desktop
}

/// État de l'icône pour `state`.
pub fn icon(state: &MenuState, lang: Lang) -> StatusIcon {
    let count = state.sessions.len();
    let (icon_state, tint) = if state.sessions.iter().any(sees_screen) {
        (IconState::Screen, Some(Tint::Red))
    } else if count > 0 {
        (IconState::Background, Some(Tint::Orange))
    } else if !state.connected {
        (IconState::Offline, None)
    } else {
        (IconState::Idle, None)
    };
    let title = title(lang);
    let detail = match (icon_state, lang) {
        (IconState::Screen, Lang::Fr) => "un technicien voit votre écran".to_owned(),
        (IconState::Screen, Lang::En) => "a technician can see your screen".to_owned(),
        (IconState::Background, _) => active_label(count, lang),
        (IconState::Offline, Lang::Fr) => "serveur injoignable".to_owned(),
        (IconState::Offline, Lang::En) => "server unreachable".to_owned(),
        (IconState::Idle, _) => idle_title(lang).to_lowercase(),
    };
    let tooltip = match lang {
        Lang::Fr => format!("{title} : {detail}"),
        Lang::En => format!("{title}: {detail}"),
    };
    StatusIcon {
        state: icon_state,
        badge: tint.map(|tint| (format!("● {count}"), tint)),
        tooltip,
    }
}

fn title(lang: Lang) -> &'static str {
    match lang {
        Lang::Fr => "Assistance à distance",
        Lang::En => "Remote support",
    }
}

fn active_label(count: usize, lang: Lang) -> String {
    match (lang, count) {
        (Lang::Fr, 1) => "1 session en cours".to_owned(),
        (Lang::Fr, n) => format!("{n} sessions en cours"),
        (Lang::En, 1) => "1 session in progress".to_owned(),
        (Lang::En, n) => format!("{n} sessions in progress"),
    }
}

/// Titre affiché quand le registre des sessions est vide. Il ne dit rien de plus que ce que le
/// registre sait : les scripts et les opérations de fichiers par le canal de contrôle n'y sont pas
/// inscrits (#289, ADR 0021).
pub fn idle_title(lang: Lang) -> &'static str {
    match lang {
        Lang::Fr => "Aucune session de technicien en cours",
        Lang::En => "No technician session in progress",
    }
}

/// Détail affiché sous [`idle_title`]. Une seule ligne du flyout Windows : au plus
/// [`IDLE_DETAIL_MAX`] caractères.
pub fn idle_detail(lang: Lang) -> &'static str {
    match lang {
        Lang::Fr => "Autres actions à distance non affichées ici.",
        Lang::En => "Other remote actions are not shown here.",
    }
}

/// Longueur que le flyout Windows (une ligne, coupée au-delà) affiche en entier.
pub const IDLE_DETAIL_MAX: usize = 48;

/// Nom du technicien tel qu'affiché : caractères de contrôle retirés, 80 caractères au plus.
pub fn operator_name(operator: &str, lang: Lang) -> String {
    let cleaned: String = operator
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    let cleaned = cleaned.trim();
    if !cleaned.is_empty() {
        return cleaned.to_owned();
    }
    match lang {
        Lang::Fr => "Un technicien".to_owned(),
        Lang::En => "A technician".to_owned(),
    }
}

/// Initiales d'un technicien d'après son adresse : `thomas.martin@…` → `TM`, `tech@…` → `TE`.
pub fn initials(operator: &str) -> String {
    let local = operator.split('@').next().unwrap_or_default();
    let words: Vec<&str> = local
        .split(['.', '_', '-', ' ', '+'])
        .filter(|word| !word.is_empty())
        .collect();
    let letters: String = match words.as_slice() {
        [] => "?".to_owned(),
        [single] => single
            .chars()
            .filter(|c| c.is_alphanumeric())
            .take(2)
            .collect(),
        [first, .., last] => first.chars().take(1).chain(last.chars().take(1)).collect(),
    };
    let letters = letters.to_uppercase();
    if letters.is_empty() {
        "?".to_owned()
    } else {
        letters
    }
}

/// Chrono : `mm:ss`, puis `h:mm:ss` au-delà d'une heure ; une durée négative vaut zéro.
pub fn elapsed(seconds: i64) -> String {
    let seconds = seconds.max(0);
    let (hours, minutes, secs) = (seconds / 3600, (seconds / 60) % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes:02}:{secs:02}")
    }
}

/// Durée en toutes lettres : `42 s`, `18 min 42 s`, `1 h 02 min`.
pub fn duration_text(seconds: i64) -> String {
    let seconds = seconds.max(0);
    let (hours, minutes, secs) = (seconds / 3600, (seconds / 60) % 60, seconds % 60);
    if hours > 0 {
        format!("{hours} h {minutes:02} min")
    } else if minutes > 0 {
        format!("{minutes} min {secs} s")
    } else {
        format!("{secs} s")
    }
}

fn kind_label(kind: ChannelKind, lang: Lang) -> &'static str {
    match (kind, lang) {
        (ChannelKind::Terminal, Lang::Fr) => "Terminal",
        (ChannelKind::Terminal, Lang::En) => "Terminal",
        (ChannelKind::Desktop, Lang::Fr) => "Prise en main du bureau",
        (ChannelKind::Desktop, Lang::En) => "Remote desktop control",
        (ChannelKind::Files, Lang::Fr) => "Transfert de fichiers",
        (ChannelKind::Files, Lang::En) => "File transfer",
    }
}

fn card(session: &MenuSession, lang: Lang) -> Card {
    let name = operator_name(&session.operator, lang);
    let end_label = match lang {
        Lang::Fr => "Terminer",
        Lang::En => "End",
    }
    .to_owned();
    if sees_screen(session) {
        let (screen, control) = match lang {
            Lang::Fr => ("Écran", "Contrôle"),
            Lang::En => ("Screen", "Control"),
        };
        return Card {
            session_id: session.session_id,
            avatar: Avatar::Initials(initials(&session.operator)),
            title: name,
            subtitle: kind_label(session.kind, lang).to_owned(),
            note: None,
            chips: vec![
                Chip {
                    glyph: Glyph::Screen,
                    label: screen.to_owned(),
                },
                Chip {
                    glyph: Glyph::Mouse,
                    label: control.to_owned(),
                },
            ],
            started_at: session.started_at,
            end_label,
        };
    }
    let symbol = match session.kind {
        ChannelKind::Files => Glyph::Files,
        ChannelKind::Terminal | ChannelKind::Desktop => Glyph::Terminal,
    };
    let hidden = match lang {
        Lang::Fr => "Invisible à l'écran",
        Lang::En => "Not visible on screen",
    };
    Card {
        session_id: session.session_id,
        avatar: Avatar::Symbol(symbol),
        title: kind_label(session.kind, lang).to_owned(),
        subtitle: name,
        note: Some(hidden.to_owned()),
        chips: Vec::new(),
        started_at: session.started_at,
        end_label,
    }
}

/// Contenu du popover pour `state`.
pub fn popover(state: &MenuState, lang: Lang, machine: Machine) -> PopoverModel {
    let this = machine.this(lang);
    let this_capitalized = capitalize(this);
    let count = state.sessions.len();
    let subtitle = match &state.device {
        Some(device) if !device.agent_version.is_empty() => match lang {
            Lang::Fr | Lang::En => format!("Agent {} · {this}", device.agent_version),
        },
        _ => this_capitalized.clone(),
    };
    let badge = (count > 0).then(|| {
        let tint = if state.sessions.iter().any(sees_screen) {
            Tint::Red
        } else {
            Tint::Orange
        };
        let text = match (lang, count) {
            (Lang::Fr, 1) => "1 active".to_owned(),
            (Lang::Fr, n) => format!("{n} actives"),
            (Lang::En, n) => format!("{n} active"),
        };
        (text, tint)
    });
    let empty = (count == 0).then(|| (idle_title(lang).to_owned(), idle_detail(lang).to_owned()));
    let end_all = (count >= 2).then(|| {
        match lang {
            Lang::Fr => "Tout terminer",
            Lang::En => "End all",
        }
        .to_owned()
    });

    let device_name = state
        .device
        .as_ref()
        .map(|device| device.name.clone())
        .filter(|name| !name.is_empty());
    let mut footer = device_name.unwrap_or(this_capitalized);
    if let Some(address) = state.device.as_ref().and_then(|d| d.address.as_ref()) {
        footer.push_str(&format!(" · {address}"));
    }
    let tint = if state.connected {
        Tint::Green
    } else {
        footer.push_str(match lang {
            Lang::Fr => " · hors ligne",
            Lang::En => " · offline",
        });
        Tint::Gray
    };

    PopoverModel {
        title: title(lang).to_owned(),
        subtitle,
        badge,
        empty,
        cards: state
            .sessions
            .iter()
            .map(|session| card(session, lang))
            .collect(),
        end_all,
        footer: (footer, tint),
    }
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Récapitulatifs des sessions présentes dans `before` et absentes de `after` (prises en main et
/// terminaux seulement), à l'instant `now`.
pub fn ended(before: &MenuState, after: &MenuState, now: i64, lang: Lang) -> Vec<EndSummary> {
    before
        .sessions
        .iter()
        .filter(|session| session.kind != ChannelKind::Files)
        .filter(|session| {
            !after
                .sessions
                .iter()
                .any(|kept| kept.session_id == session.session_id)
        })
        .map(|session| {
            let name = operator_name(&session.operator, lang);
            let kind = kind_label(session.kind, lang);
            let (title, detail, duration_label, type_label) = match lang {
                Lang::Fr => (
                    "Session terminée",
                    "L'accès de cette session est coupé.",
                    "Durée",
                    "Type",
                ),
                Lang::En => (
                    "Session ended",
                    "Access through this session is closed.",
                    "Duration",
                    "Type",
                ),
            };
            EndSummary {
                title: title.to_owned(),
                operator: name,
                detail: detail.to_owned(),
                rows: vec![
                    (type_label.to_owned(), kind.to_owned()),
                    (
                        duration_label.to_owned(),
                        duration_text(now - session.started_at),
                    ),
                ],
                ok_label: "OK".to_owned(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::Device;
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
                name: "MBP-KStein".into(),
                address: Some("10.0.4.21".into()),
                agent_version: "0.2.3".into(),
            }),
        }
    }

    #[test]
    fn l_icone_suit_la_session_la_plus_sensible() {
        let idle = icon(&state(vec![]), Lang::Fr);
        assert_eq!(idle.state, IconState::Idle);
        assert_eq!(idle.badge, None);
        assert_eq!(
            idle.tooltip,
            "Assistance à distance : aucune session de technicien en cours"
        );

        let terminal = session(ChannelKind::Terminal, "dev@pulsemyit.fr", 0);
        let background = icon(&state(vec![terminal.clone()]), Lang::Fr);
        assert_eq!(background.state, IconState::Background);
        assert_eq!(background.badge, Some(("● 1".into(), Tint::Orange)));

        let desktop = session(ChannelKind::Desktop, "tech@aidalinfo.fr", 0);
        let screen = icon(&state(vec![terminal, desktop]), Lang::En);
        assert_eq!(screen.state, IconState::Screen);
        assert_eq!(screen.badge, Some(("● 2".into(), Tint::Red)));
        assert_eq!(
            screen.tooltip,
            "Remote support: a technician can see your screen"
        );

        let mut offline = state(vec![]);
        offline.connected = false;
        assert_eq!(icon(&offline, Lang::Fr).state, IconState::Offline);
    }

    #[test]
    fn une_prise_en_main_a_ses_puces_et_un_terminal_est_dit_invisible() {
        let desktop = session(ChannelKind::Desktop, "thomas.martin@aidalinfo.fr", 100);
        let terminal = session(ChannelKind::Terminal, "dev@pulsemyit.fr", 50);
        let model = popover(
            &state(vec![terminal.clone(), desktop.clone()]),
            Lang::Fr,
            Machine::Mac,
        );
        assert_eq!(model.badge, Some(("2 actives".into(), Tint::Red)));
        assert_eq!(model.end_all.as_deref(), Some("Tout terminer"));
        assert_eq!(model.empty, None);

        let first = &model.cards[0];
        assert_eq!(first.session_id, terminal.session_id);
        assert_eq!(first.avatar, Avatar::Symbol(Glyph::Terminal));
        assert_eq!(first.title, "Terminal");
        assert_eq!(first.subtitle, "dev@pulsemyit.fr");
        assert_eq!(first.note.as_deref(), Some("Invisible à l'écran"));
        assert!(first.chips.is_empty());

        let second = &model.cards[1];
        assert_eq!(second.avatar, Avatar::Initials("TM".into()));
        assert_eq!(second.title, "thomas.martin@aidalinfo.fr");
        assert_eq!(second.subtitle, "Prise en main du bureau");
        assert_eq!(second.note, None);
        let labels: Vec<&str> = second.chips.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["Écran", "Contrôle"]);
        assert_eq!(second.end_label, "Terminer");
        assert_eq!(second.started_at, 100);

        assert_eq!(model.footer, ("MBP-KStein · 10.0.4.21".into(), Tint::Green));
        assert_eq!(model.subtitle, "Agent 0.2.3 · ce Mac");
    }

    #[test]
    fn sans_session_le_popover_le_dit_et_hors_ligne_le_pied_aussi() {
        let mut quiet = state(vec![]);
        quiet.connected = false;
        quiet.device = None;
        let model = popover(&quiet, Lang::En, Machine::Mac);
        assert_eq!(model.badge, None);
        assert_eq!(model.end_all, None);
        assert_eq!(
            model.empty,
            Some((
                "No technician session in progress".into(),
                "Other remote actions are not shown here.".into()
            ))
        );
        assert_eq!(model.footer, ("This Mac · offline".into(), Tint::Gray));
        assert_eq!(model.subtitle, "This Mac");

        // Une seule session : pas de « Tout terminer », pastille orange pour un transfert.
        let files = popover(
            &state(vec![session(ChannelKind::Files, "", 0)]),
            Lang::Fr,
            Machine::Windows,
        );
        assert_eq!(files.end_all, None);
        assert_eq!(files.badge, Some(("1 active".into(), Tint::Orange)));
        assert_eq!(files.cards[0].avatar, Avatar::Symbol(Glyph::Files));
        assert_eq!(files.cards[0].subtitle, "Un technicien");
    }

    /// #289 : le registre ne voit ni les scripts ni les opérations de fichiers par le canal de
    /// contrôle ; sans session, l'icône ne conclut donc pas que personne n'agit sur le poste.
    #[test]
    fn sans_session_l_icone_n_assure_pas_que_personne_n_agit() {
        for lang in [Lang::Fr, Lang::En] {
            for machine in [Machine::Mac, Machine::Windows, Machine::Linux] {
                let quiet = state(vec![]);
                let model = popover(&quiet, lang, machine);
                let (title, detail) = model.empty.expect("vide");
                let shown = format!("{title} {detail} {}", icon(&quiet, lang).tooltip);
                for claim in [
                    "Personne",
                    "Nobody",
                    "technicien connecté",
                    "technician connected",
                ] {
                    assert!(!shown.contains(claim), "{claim} : {shown}");
                }
                assert!(detail.chars().count() <= IDLE_DETAIL_MAX, "{detail}");
            }
        }
    }

    #[test]
    fn chaque_systeme_nomme_sa_machine() {
        let mut quiet = state(vec![]);
        quiet.device = None;
        let windows = popover(&quiet, Lang::Fr, Machine::Windows);
        assert_eq!(windows.subtitle, "Ce PC");
        assert_eq!(
            windows.empty.expect("vide").1,
            "Autres actions à distance non affichées ici."
        );
        assert_eq!(windows.footer.0, "Ce PC");
        let linux = popover(&quiet, Lang::En, Machine::Linux);
        assert_eq!(linux.subtitle, "This computer");
    }

    #[test]
    fn initiales_chrono_et_durees() {
        assert_eq!(initials("thomas.martin@aidalinfo.fr"), "TM");
        assert_eq!(initials("tech@aidalinfo.fr"), "TE");
        assert_eq!(initials("j_p-dupont@x.fr"), "JD");
        assert_eq!(initials(""), "?");
        assert_eq!(initials("@x.fr"), "?");

        assert_eq!(elapsed(0), "00:00");
        assert_eq!(elapsed(784), "13:04");
        assert_eq!(elapsed(3_723), "1:02:03");
        assert_eq!(elapsed(-5), "00:00");

        assert_eq!(duration_text(42), "42 s");
        assert_eq!(duration_text(18 * 60 + 42), "18 min 42 s");
        assert_eq!(duration_text(3_720), "1 h 02 min");
    }

    #[test]
    fn la_fin_d_une_prise_en_main_ou_d_un_terminal_est_resumee_pas_celle_d_un_transfert() {
        let desktop = session(ChannelKind::Desktop, "tech@aidalinfo.fr", 1_000);
        let terminal = session(ChannelKind::Terminal, "dev@pulsemyit.fr", 1_500);
        let files = session(ChannelKind::Files, "dev@pulsemyit.fr", 1_600);
        let before = state(vec![desktop.clone(), terminal.clone(), files]);
        let after = state(vec![terminal]);
        let summaries = ended(&before, &after, 1_000 + 18 * 60 + 42, Lang::Fr);
        assert_eq!(
            summaries.len(),
            1,
            "seule la prise en main est finie et résumée"
        );
        let summary = &summaries[0];
        assert_eq!(summary.title, "Session terminée");
        assert_eq!(summary.operator, "tech@aidalinfo.fr");
        assert_eq!(summary.detail, "L'accès de cette session est coupé.");
        assert_eq!(
            summary.rows,
            vec![
                ("Type".into(), "Prise en main du bureau".into()),
                ("Durée".into(), "18 min 42 s".into()),
            ]
        );
        assert!(ended(&after, &after, 0, Lang::Fr).is_empty());
    }
}
