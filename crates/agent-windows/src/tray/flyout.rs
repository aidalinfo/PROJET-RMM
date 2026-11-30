//! Contenu du flyout Windows (maquette 1c) et des notifications (2b, 2e), sans rien de Windows.
//!
//! En-tête « Assistance à distance » et « N techniciens connectés à ce PC » ; une ligne par
//! session : pictogramme (rouge pour une prise en main), type de session, technicien et durée en
//! minutes, bouton « Arrêter » ; pied : poste, adresse et état de la connexion, et « Tout arrêter »
//! à partir de deux sessions.

use rmm_desktop::tray::view::{Glyph, Tint, duration_text, operator_name};
use rmm_desktop::tray::{Lang, MenuSession, MenuState};
use rmm_protocol::ids::SessionId;
use rmm_protocol::relay::ChannelKind;

/// Une ligne de session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub session_id: SessionId,
    pub glyph: Glyph,
    /// Pictogramme rouge : un technicien voit l'écran.
    pub alert: bool,
    pub title: String,
    /// Technicien ; la durée est ajoutée au dessin (`· 13 min`).
    pub operator: String,
    pub started_at: i64,
}

/// Contenu du flyout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flyout {
    pub title: String,
    pub subtitle: String,
    /// Texte quand aucune session n'est ouverte.
    pub empty: Option<String>,
    pub rows: Vec<Row>,
    pub stop_label: String,
    /// « Tout arrêter », à partir de deux sessions.
    pub stop_all: Option<String>,
    /// Pied : poste, adresse, état ; couleur du point.
    pub footer: (String, Tint),
}

/// Notification Windows (bulle de la zone de notification).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub text: String,
}

fn kind_title(kind: ChannelKind, lang: Lang) -> &'static str {
    match (kind, lang) {
        (ChannelKind::Desktop, Lang::Fr) => "Prise en main du bureau",
        (ChannelKind::Desktop, Lang::En) => "Remote desktop control",
        (ChannelKind::Terminal, Lang::Fr) => "Terminal",
        (ChannelKind::Terminal, Lang::En) => "Terminal",
        (ChannelKind::Files, Lang::Fr) => "Transfert de fichiers",
        (ChannelKind::Files, Lang::En) => "File transfer",
    }
}

fn glyph(kind: ChannelKind) -> Glyph {
    match kind {
        ChannelKind::Desktop => Glyph::Screen,
        ChannelKind::Terminal => Glyph::Terminal,
        ChannelKind::Files => Glyph::Files,
    }
}

/// Durée en minutes pour une ligne : « à l'instant », « 13 min », « 1 h 02 ».
pub fn minutes(seconds: i64, lang: Lang) -> String {
    let minutes = seconds.max(0) / 60;
    match (minutes, lang) {
        (0, Lang::Fr) => "à l'instant".to_owned(),
        (0, Lang::En) => "just now".to_owned(),
        (m, _) if m < 60 => format!("{m} min"),
        (m, _) => format!("{} h {:02}", m / 60, m % 60),
    }
}

/// Détail d'une ligne à l'instant `now` : « tech@exemple.fr · 13 min ».
pub fn row_detail(row: &Row, now: i64, lang: Lang) -> String {
    format!("{} · {}", row.operator, minutes(now - row.started_at, lang))
}

/// Contenu du flyout pour `state`.
pub fn flyout(state: &MenuState, lang: Lang) -> Flyout {
    let count = state.sessions.len();
    let title = match lang {
        Lang::Fr => "Assistance à distance",
        Lang::En => "Remote support",
    }
    .to_owned();
    let subtitle = match (lang, count) {
        (Lang::Fr, 0) => "Aucun technicien connecté à ce PC".to_owned(),
        (Lang::Fr, 1) => "1 session de technicien sur ce PC".to_owned(),
        (Lang::Fr, n) => format!("{n} sessions de techniciens sur ce PC"),
        (Lang::En, 0) => "No technician connected to this PC".to_owned(),
        (Lang::En, 1) => "1 technician session on this PC".to_owned(),
        (Lang::En, n) => format!("{n} technician sessions on this PC"),
    };
    let empty = (count == 0).then(|| {
        match lang {
            Lang::Fr => "Personne n'a accès à ce PC en ce moment.",
            Lang::En => "Nobody has access to this PC right now.",
        }
        .to_owned()
    });
    let rows = state
        .sessions
        .iter()
        .map(|session| Row {
            session_id: session.session_id,
            glyph: glyph(session.kind),
            alert: session.kind == ChannelKind::Desktop,
            title: kind_title(session.kind, lang).to_owned(),
            operator: operator_name(&session.operator, lang),
            started_at: session.started_at,
        })
        .collect();
    let (stop, stop_all) = match lang {
        Lang::Fr => ("Arrêter", "Tout arrêter"),
        Lang::En => ("Stop", "Stop all"),
    };

    let mut footer = state
        .device
        .as_ref()
        .map(|device| device.name.clone())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| {
            match lang {
                Lang::Fr => "Ce PC",
                Lang::En => "This PC",
            }
            .to_owned()
        });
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

    Flyout {
        title,
        subtitle,
        empty,
        rows,
        stop_label: stop.to_owned(),
        stop_all: (count >= 2).then(|| stop_all.to_owned()),
        footer: (footer, tint),
    }
}

/// Notifications de début (2b) pour les sessions présentes dans `after` et absentes de `before` :
/// prise en main et terminal (un transfert ne s'annonce pas).
pub fn started(before: &MenuState, after: &MenuState, lang: Lang) -> Vec<Notice> {
    after
        .sessions
        .iter()
        .filter(|session| session.kind != ChannelKind::Files)
        .filter(|session| !contains(before, session))
        .map(|session| {
            let name = operator_name(&session.operator, lang);
            match (session.kind, lang) {
                (ChannelKind::Desktop, Lang::Fr) => Notice {
                    title: "Prise en main démarrée".to_owned(),
                    text: format!("{name} voit et contrôle votre écran."),
                },
                (ChannelKind::Desktop, Lang::En) => Notice {
                    title: "Remote control started".to_owned(),
                    text: format!("{name} can see and control your screen."),
                },
                (_, Lang::Fr) => Notice {
                    title: "Terminal ouvert".to_owned(),
                    text: format!(
                        "{name} exécute des commandes en arrière-plan. Votre écran n'est pas visible."
                    ),
                },
                (_, Lang::En) => Notice {
                    title: "Terminal opened".to_owned(),
                    text: format!(
                        "{name} is running commands in the background. Your screen is not visible."
                    ),
                },
            }
        })
        .collect()
}

/// Notifications de fin (2e) pour les prises en main et terminaux disparus, à l'instant `now`.
pub fn ended(before: &MenuState, after: &MenuState, now: i64, lang: Lang) -> Vec<Notice> {
    before
        .sessions
        .iter()
        .filter(|session| session.kind != ChannelKind::Files)
        .filter(|session| !contains(after, session))
        .map(|session| {
            let name = operator_name(&session.operator, lang);
            let kind = kind_title(session.kind, lang);
            let duration = duration_text(now - session.started_at);
            match lang {
                Lang::Fr => Notice {
                    title: "Session terminée".to_owned(),
                    text: format!("{kind} — {name} n'a plus accès par cette session. Durée : {duration}."),
                },
                Lang::En => Notice {
                    title: "Session ended".to_owned(),
                    text: format!(
                        "{kind} — {name} no longer has access through this session. Duration: {duration}."
                    ),
                },
            }
        })
        .collect()
}

fn contains(state: &MenuState, session: &MenuSession) -> bool {
    state
        .sessions
        .iter()
        .any(|other| other.session_id == session.session_id)
}

/// Libellés du menu du clic droit : « Ouvrir », « Tout arrêter ».
pub fn context_menu(lang: Lang) -> (&'static str, &'static str) {
    match lang {
        Lang::Fr => ("Ouvrir", "Tout arrêter"),
        Lang::En => ("Open", "Stop all"),
    }
}

#[cfg(test)]
mod tests {
    use rmm_desktop::tray::Device;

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
                name: "PC-ACCUEIL".into(),
                address: Some("10.0.2.15".into()),
                agent_version: "0.2.4".into(),
            }),
        }
    }

    #[test]
    fn deux_sessions_donnent_deux_lignes_et_tout_arreter() {
        let desktop = session(ChannelKind::Desktop, "tech@aidalinfo.fr", 1_000);
        let terminal = session(ChannelKind::Terminal, "dev@pulsemyit.fr", 400);
        let model = flyout(&state(vec![desktop.clone(), terminal]), Lang::Fr);
        assert_eq!(model.subtitle, "2 sessions de techniciens sur ce PC");
        assert_eq!(model.stop_all.as_deref(), Some("Tout arrêter"));
        assert_eq!(model.empty, None);
        assert_eq!(model.rows.len(), 2);
        let first = &model.rows[0];
        assert_eq!(first.session_id, desktop.session_id);
        assert!(first.alert);
        assert_eq!(first.glyph, Glyph::Screen);
        assert_eq!(first.title, "Prise en main du bureau");
        assert_eq!(
            row_detail(first, 1_000 + 13 * 60 + 5, Lang::Fr),
            "tech@aidalinfo.fr · 13 min"
        );
        assert!(!model.rows[1].alert);
        assert_eq!(model.rows[1].title, "Terminal");
        assert_eq!(model.footer, ("PC-ACCUEIL · 10.0.2.15".into(), Tint::Green));
    }

    #[test]
    fn sans_session_et_hors_ligne() {
        let mut quiet = state(vec![]);
        quiet.connected = false;
        quiet.device = None;
        let model = flyout(&quiet, Lang::En);
        assert_eq!(model.subtitle, "No technician connected to this PC");
        assert_eq!(
            model.empty.as_deref(),
            Some("Nobody has access to this PC right now.")
        );
        assert_eq!(model.stop_all, None);
        assert_eq!(model.footer, ("This PC · offline".into(), Tint::Gray));
        // Une seule session : pas de « Tout arrêter ».
        let one = flyout(&state(vec![session(ChannelKind::Files, "", 0)]), Lang::Fr);
        assert_eq!(one.stop_all, None);
        assert_eq!(one.rows[0].operator, "Un technicien");
        assert_eq!(one.rows[0].glyph, Glyph::Files);
    }

    #[test]
    fn durees_en_minutes() {
        assert_eq!(minutes(30, Lang::Fr), "à l'instant");
        assert_eq!(minutes(30, Lang::En), "just now");
        assert_eq!(minutes(13 * 60 + 59, Lang::Fr), "13 min");
        assert_eq!(minutes(62 * 60, Lang::Fr), "1 h 02");
        assert_eq!(minutes(-10, Lang::Fr), "à l'instant");
    }

    #[test]
    fn debuts_et_fins_annonces_sauf_les_transferts() {
        let desktop = session(ChannelKind::Desktop, "tech@aidalinfo.fr", 100);
        let terminal = session(ChannelKind::Terminal, "dev@pulsemyit.fr", 100);
        let files = session(ChannelKind::Files, "dev@pulsemyit.fr", 100);
        let none = state(vec![]);
        let all = state(vec![desktop, terminal, files]);

        let starts = started(&none, &all, Lang::Fr);
        assert_eq!(starts.len(), 2);
        assert_eq!(starts[0].title, "Prise en main démarrée");
        assert_eq!(
            starts[0].text,
            "tech@aidalinfo.fr voit et contrôle votre écran."
        );
        assert_eq!(starts[1].title, "Terminal ouvert");
        assert!(starts[1].text.contains("Votre écran n'est pas visible"));
        assert!(started(&all, &all, Lang::Fr).is_empty());

        let ends = ended(&all, &none, 100 + 18 * 60 + 42, Lang::Fr);
        assert_eq!(ends.len(), 2);
        assert_eq!(ends[0].title, "Session terminée");
        assert_eq!(
            ends[0].text,
            "Prise en main du bureau — tech@aidalinfo.fr n'a plus accès par cette session. \
             Durée : 18 min 42 s."
        );
        assert_eq!(context_menu(Lang::En), ("Open", "Stop all"));
    }
}
