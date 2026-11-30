//! Icône de la barre des menus (décisions : `docs/adr/0021-icone-barre-des-menus-macos.md`).
//!
//! Tant qu'un utilisateur tient la console, le démon (root) garde dans sa session un **assistant**
//! (`rmm-agent menubar-helper`, [`helper`]) lancé comme l'assistant de bureau (`launchctl asuser
//! <uid> sudo -n -H -u <nom>`) et relié à lui par ses tubes standard :
//!
//! - entrée standard : l'état des sessions des techniciens ([`MenuState`]), une ligne JSON à chaque
//!   changement ;
//! - sortie standard : les demandes de l'utilisateur ([`HelperRequest`] : mettre fin à une
//!   session), une ligne JSON chacune ;
//! - sortie d'erreur : le journal de l'assistant.
//!
//! L'icône est toujours présente ; elle change quand un technicien est connecté (terminal, bureau,
//! transfert de fichiers). Un clic ouvre le **popover** ([`popover`] : une carte par session, son
//! technicien, son chrono, « Terminer », « Tout terminer », récapitulatif de fin) ; si AppKit n'a
//! pas tout ce qu'il faut, l'icône garde le **menu** ([`model`]) de la première version. Les textes suivent la langue préférée de l'utilisateur
//! (français, sinon anglais).
//!
//! Ce module est en Unix portable et testé sous Linux ([`model`], lignes du protocole) ; l'appel à
//! AppKit est dans `crate::desktop::ffi::statusbar`.

pub mod helper;
pub mod popover;

use std::ffi::CStr;

use rmm_protocol::ids::SessionId;
use rmm_protocol::relay::ChannelKind;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Sous-commande du binaire qui lance l'assistant de la barre des menus.
pub const HELPER_COMMAND: &str = "menubar-helper";
/// Longueur maximale d'une ligne du protocole, dans un sens comme dans l'autre (au-delà : ligne
/// refusée). Une ligne d'état tient seize sessions (plafond des canaux de l'agent) bien en deçà.
pub const MAX_LINE: usize = 64 * 1024;

/// Sessions ouvertes, envoyées par le démon à l'assistant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuState {
    pub sessions: Vec<MenuSession>,
    /// Canal de contrôle vers le serveur établi (absent : démon antérieur au champ, connecté).
    #[serde(default = "connected_by_default")]
    pub connected: bool,
    /// Poste et agent, affichés au pied du popover (absent : démon antérieur au champ).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<Device>,
}

impl Default for MenuState {
    fn default() -> Self {
        Self {
            sessions: Vec::new(),
            connected: true,
            device: None,
        }
    }
}

fn connected_by_default() -> bool {
    true
}

/// Le poste, vu par l'utilisateur.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    /// Nom du poste.
    pub name: String,
    /// Adresse IPv4 principale (absente : aucune interface active).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// Version de l'agent.
    pub agent_version: String,
}

/// Adresse IPv4 principale parmi `interfaces` : celle de `en0` d'abord (interface principale d'un
/// Mac), sinon la première adresse privée ou publique qui n'est ni de bouclage ni locale au lien.
pub fn primary_address(
    interfaces: &[rmm_protocol::inventory::NetworkInterface],
) -> Option<std::net::Ipv4Addr> {
    let usable = |interface: &rmm_protocol::inventory::NetworkInterface| {
        interface
            .addresses
            .iter()
            .filter_map(|address| match address {
                std::net::IpAddr::V4(v4) if !v4.is_loopback() && !v4.is_link_local() => Some(*v4),
                _ => None,
            })
            .next()
    };
    interfaces
        .iter()
        .find(|interface| interface.name == "en0")
        .and_then(usable)
        .or_else(|| interfaces.iter().find_map(usable))
}

/// Une session de technicien.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuSession {
    pub session_id: SessionId,
    pub kind: ChannelKind,
    /// Technicien (vide : inconnu).
    pub operator: String,
    /// Heure d'ouverture, en secondes Unix.
    pub started_at: i64,
}

/// Demande de l'utilisateur, envoyée par l'assistant au démon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HelperRequest {
    /// Mettre fin à la session `session_id` (clic sur « Mettre fin à cette session »).
    EndSession { session_id: SessionId },
}

#[cfg(test)]
mod state_tests {
    use super::*;
    use rmm_protocol::inventory::NetworkInterface;

    #[test]
    fn un_etat_d_un_demon_plus_ancien_reste_lisible() {
        let state: MenuState = decode_line(br#"{"sessions":[]}"#).expect("lisible");
        assert!(state.connected);
        assert_eq!(state.device, None);
        assert_eq!(state, MenuState::default());
    }

    #[test]
    fn l_adresse_principale_prefere_en0() {
        let interface = |name: &str, addresses: &[&str]| NetworkInterface {
            name: name.into(),
            mac_address: None,
            addresses: addresses
                .iter()
                .map(|a| a.parse().expect("adresse"))
                .collect(),
        };
        let interfaces = vec![
            interface("lo0", &["127.0.0.1", "::1"]),
            interface("utun3", &["10.8.0.2"]),
            interface("en0", &["fe80::1", "169.254.3.4", "192.168.1.20"]),
        ];
        assert_eq!(
            primary_address(&interfaces),
            Some("192.168.1.20".parse().expect("ipv4"))
        );
        assert_eq!(
            primary_address(&interfaces[..2]),
            Some("10.8.0.2".parse().expect("ipv4"))
        );
        assert_eq!(primary_address(&interfaces[..1]), None);
    }
}

/// Ligne du protocole : JSON suivi d'un saut de ligne.
pub fn encode_line<T: Serialize>(value: &T) -> Result<Vec<u8>, serde_json::Error> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    Ok(line)
}

/// Lit une ligne du protocole ; `None` : trop longue ou illisible (ignorée par l'appelant).
pub fn decode_line<T: DeserializeOwned>(line: &[u8]) -> Option<T> {
    if line.len() > MAX_LINE {
        return None;
    }
    serde_json::from_slice(line.trim_ascii()).ok()
}

/// Langue des textes de l'icône.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Fr,
    En,
}

impl Lang {
    /// Langue préférée de l'utilisateur (`fr`, `fr-FR`, `fr_CA`… → français ; le reste, ou rien,
    /// → anglais).
    pub fn from_tag(tag: Option<&str>) -> Self {
        match tag {
            Some(tag) if tag.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("fr")) => Self::Fr,
            _ => Self::En,
        }
    }
}

/// Aspect de l'icône.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// Aucun technicien connecté.
    Idle,
    /// Au moins une session ouverte.
    Active,
}

impl Icon {
    /// Symbole SF Symbols (`+[NSImage imageWithSystemSymbolName:accessibilityDescription:]`).
    pub fn symbol(self) -> &'static CStr {
        match self {
            Self::Idle => c"desktopcomputer",
            Self::Active => c"person.wave.2.fill",
        }
    }

    /// Titre affiché si le symbole manque.
    pub fn fallback_title(self) -> &'static str {
        match self {
            Self::Idle => "RMM",
            Self::Active => "● RMM",
        }
    }
}

/// Ligne du menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuEntry {
    /// Texte non cliquable.
    Label(String),
    /// « Mettre fin à cette session ».
    EndSession {
        label: String,
        session_id: SessionId,
    },
    Separator,
}

/// Ce que l'icône affiche.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuModel {
    pub icon: Icon,
    pub tooltip: String,
    pub entries: Vec<MenuEntry>,
}

/// Nom du technicien tel qu'affiché : caractères de contrôle retirés, 80 caractères au plus.
fn operator_name(operator: &str, lang: Lang) -> String {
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
        Lang::Fr => "un technicien".to_owned(),
        Lang::En => "a technician".to_owned(),
    }
}

fn kind_label(kind: ChannelKind, lang: Lang) -> &'static str {
    match (kind, lang) {
        (ChannelKind::Terminal, Lang::Fr) => "Terminal (ligne de commande)",
        (ChannelKind::Terminal, Lang::En) => "Terminal (command line)",
        (ChannelKind::Desktop, Lang::Fr) => "Prise en main du bureau",
        (ChannelKind::Desktop, Lang::En) => "Remote desktop control",
        (ChannelKind::Files, Lang::Fr) => "Transfert de fichiers",
        (ChannelKind::Files, Lang::En) => "File transfer",
    }
}

/// Menu et icône pour `state`. `clock` donne l'heure locale (`HH:MM`) d'un instant Unix, ou rien.
pub fn model(state: &MenuState, lang: Lang, clock: &dyn Fn(i64) -> Option<String>) -> MenuModel {
    let title = match lang {
        Lang::Fr => "Assistance à distance",
        Lang::En => "Remote support",
    };
    let mut entries = vec![MenuEntry::Label(title.to_owned())];
    if state.sessions.is_empty() {
        let idle = match lang {
            Lang::Fr => "Aucun technicien connecté",
            Lang::En => "No technician connected",
        };
        entries.push(MenuEntry::Label(idle.to_owned()));
        let tooltip = match lang {
            Lang::Fr => format!("{title} : {}", idle.to_lowercase()),
            Lang::En => format!("{title}: {}", idle.to_lowercase()),
        };
        return MenuModel {
            icon: Icon::Idle,
            tooltip,
            entries,
        };
    }

    let count = state.sessions.len();
    let summary = match (lang, count) {
        (Lang::Fr, 1) => "1 session de technicien en cours".to_owned(),
        (Lang::Fr, n) => format!("{n} sessions de techniciens en cours"),
        (Lang::En, 1) => "1 technician session in progress".to_owned(),
        (Lang::En, n) => format!("{n} technician sessions in progress"),
    };
    entries.push(MenuEntry::Label(summary.clone()));
    for session in &state.sessions {
        entries.push(MenuEntry::Separator);
        let name = operator_name(&session.operator, lang);
        let mut label = format!("{} — {name}", kind_label(session.kind, lang));
        if let Some(time) = clock(session.started_at) {
            let since = match lang {
                Lang::Fr => "depuis",
                Lang::En => "since",
            };
            label.push_str(&format!(" — {since} {time}"));
        }
        entries.push(MenuEntry::Label(label));
        let end = match lang {
            Lang::Fr => "Mettre fin à cette session",
            Lang::En => "End this session",
        };
        entries.push(MenuEntry::EndSession {
            label: end.to_owned(),
            session_id: session.session_id,
        });
    }
    let tooltip = match lang {
        Lang::Fr => format!("{title} : {summary}"),
        Lang::En => format!("{title}: {summary}"),
    };
    MenuModel {
        icon: Icon::Active,
        tooltip,
        entries,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(at: i64) -> Option<String> {
        Some(format!("{:02}:{:02}", (at / 3600) % 24, (at / 60) % 60))
    }

    fn session(kind: ChannelKind, operator: &str, at: i64) -> MenuSession {
        MenuSession {
            session_id: SessionId::new_random(),
            kind,
            operator: operator.into(),
            started_at: at,
        }
    }

    #[test]
    fn sans_session_l_icone_est_au_repos() {
        let model = model(&MenuState::default(), Lang::Fr, &clock);
        assert_eq!(model.icon, Icon::Idle);
        assert_eq!(
            model.entries,
            vec![
                MenuEntry::Label("Assistance à distance".into()),
                MenuEntry::Label("Aucun technicien connecté".into()),
            ]
        );
        assert_eq!(
            model.tooltip,
            "Assistance à distance : aucun technicien connecté"
        );
        assert!(
            !model
                .entries
                .iter()
                .any(|entry| matches!(entry, MenuEntry::EndSession { .. }))
        );
    }

    #[test]
    fn chaque_session_est_nommee_avec_son_technicien_et_une_fin() {
        let terminal = session(
            ChannelKind::Terminal,
            "alice@exemple.fr",
            14 * 3600 + 32 * 60,
        );
        let files = session(ChannelKind::Files, "", 15 * 3600);
        let state = MenuState {
            sessions: vec![terminal.clone(), files.clone()],
            ..MenuState::default()
        };
        let model = model(&state, Lang::Fr, &clock);
        assert_eq!(model.icon, Icon::Active);
        assert_eq!(
            model.tooltip,
            "Assistance à distance : 2 sessions de techniciens en cours"
        );
        assert_eq!(
            model.entries[2..],
            [
                MenuEntry::Separator,
                MenuEntry::Label(
                    "Terminal (ligne de commande) — alice@exemple.fr — depuis 14:32".into()
                ),
                MenuEntry::EndSession {
                    label: "Mettre fin à cette session".into(),
                    session_id: terminal.session_id,
                },
                MenuEntry::Separator,
                MenuEntry::Label("Transfert de fichiers — un technicien — depuis 15:00".into()),
                MenuEntry::EndSession {
                    label: "Mettre fin à cette session".into(),
                    session_id: files.session_id,
                },
            ]
        );
    }

    #[test]
    fn en_anglais_et_sans_horloge() {
        let desktop = session(ChannelKind::Desktop, "bob@example.com", 0);
        let state = MenuState {
            sessions: vec![desktop],
            ..MenuState::default()
        };
        let model = model(&state, Lang::En, &|_| None);
        assert_eq!(
            model.tooltip,
            "Remote support: 1 technician session in progress"
        );
        assert_eq!(
            model.entries[3],
            MenuEntry::Label("Remote desktop control — bob@example.com".into())
        );
        assert!(matches!(
            &model.entries[4],
            MenuEntry::EndSession { label, .. } if label == "End this session"
        ));
    }

    #[test]
    fn le_nom_du_technicien_est_nettoye() {
        assert_eq!(operator_name("Al\nice\u{7}", Lang::Fr), "Alice");
        assert_eq!(
            operator_name(&"é".repeat(200), Lang::Fr).chars().count(),
            80
        );
        assert_eq!(operator_name("  \t", Lang::En), "a technician");
    }

    #[test]
    fn la_langue_vient_de_la_preference_de_l_utilisateur() {
        assert_eq!(Lang::from_tag(Some("fr-FR")), Lang::Fr);
        assert_eq!(Lang::from_tag(Some("FR_ca")), Lang::Fr);
        assert_eq!(Lang::from_tag(Some("en-US")), Lang::En);
        assert_eq!(Lang::from_tag(Some("f")), Lang::En);
        assert_eq!(Lang::from_tag(None), Lang::En);
    }

    #[test]
    fn les_lignes_font_l_aller_retour_et_les_lignes_invalides_sont_ignorees() {
        let state = MenuState {
            sessions: vec![session(ChannelKind::Terminal, "alice", 42)],
            ..MenuState::default()
        };
        let line = encode_line(&state).expect("ligne");
        assert_eq!(line.last(), Some(&b'\n'));
        assert_eq!(decode_line::<MenuState>(&line), Some(state));

        let id = SessionId::new_random();
        let request = HelperRequest::EndSession { session_id: id };
        let line = encode_line(&request).expect("ligne");
        let json: serde_json::Value = serde_json::from_slice(&line).expect("json");
        assert_eq!(json["type"], "end_session");
        assert_eq!(json["session_id"], id.to_string());
        assert_eq!(decode_line::<HelperRequest>(&line), Some(request));

        assert_eq!(
            decode_line::<HelperRequest>(b"{\"type\":\"inconnu\"}"),
            None
        );
        assert_eq!(decode_line::<HelperRequest>(b"pas du json"), None);
        let long = vec![b' '; MAX_LINE + 1];
        assert_eq!(decode_line::<MenuState>(&long), None);
    }

    #[test]
    fn les_symboles_et_les_titres_de_repli_different() {
        assert_ne!(Icon::Idle.symbol(), Icon::Active.symbol());
        assert_ne!(Icon::Idle.fallback_title(), Icon::Active.fallback_title());
    }
}
