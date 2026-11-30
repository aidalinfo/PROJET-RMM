//! Assistant `rmm-agent tray-helper`, lancé par le service sous le compte de l'utilisateur de la
//! console, avec l'environnement de sa session (`DBUS_SESSION_BUS_ADDRESS`, langue…).
//!
//! Fil principal : lit les états sur l'entrée standard et met l'icône à jour. Service du bus
//! (`ksni`, API bloquante : son propre fil) : publie le StatusNotifierItem et son menu ; un clic sur
//! « Terminer » ou « Tout terminer » écrit les demandes sur la sortie standard. Toutes les
//! [`REFRESH`], le menu est republié pour que les durées avancent. Quand le service ferme l'entrée,
//! l'icône est retirée et l'assistant s'arrête.
//!
//! Pas de bus de session, ou pas d'hôte StatusNotifier (bureau sans extension AppIndicator,
//! serveur sans bureau) : l'assistant s'arrête avec l'erreur, le service relance plus tard avec un
//! délai croissant.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ksni::blocking::TrayMethods;
use ksni::menu::StandardItem;
use ksni::{MenuItem, OfflineReason, ToolTip};
use rmm_desktop::tray::view::{self, Machine};
use rmm_desktop::tray::{HelperRequest, Lang, MAX_LINE, MenuState, decode_line, encode_line};
use rmm_protocol::ids::SessionId;

use super::{Action, Entry, icon_pixmaps, lang_from_env, menu, summary_notification};
use crate::desktop::consent::find_program;
use crate::session::USER_PATH;

/// Republication du menu (les durées sont à la minute).
pub const REFRESH: Duration = Duration::from_secs(30);

/// Sortie des demandes, partagée avec les clics du menu.
type Requests = Arc<Mutex<Box<dyn Write + Send>>>;

/// Instant présent, en secondes Unix.
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// `_` est la marque de raccourci de dbusmenu : doublé pour s'afficher tel quel.
fn menu_label(text: &str) -> String {
    text.replace('_', "__")
}

/// Écrit `request` pour le service.
fn send(requests: &Requests, request: &HelperRequest) {
    let line = match encode_line(request) {
        Ok(line) => line,
        Err(error) => {
            tracing::warn!(%error, "demande non encodée");
            return;
        }
    };
    let mut output = requests.lock().unwrap_or_else(PoisonError::into_inner);
    match output.write_all(&line).and_then(|()| output.flush()) {
        Ok(()) => tracing::info!(?request, "fin de session demandée par l'utilisateur"),
        Err(error) => tracing::warn!(%error, "demande non remise au service"),
    }
}

/// L'icône publiée sur le bus.
pub struct SessionsTray {
    state: MenuState,
    lang: Lang,
    requests: Requests,
}

impl SessionsTray {
    pub fn new(lang: Lang, requests: impl Write + Send + 'static) -> Self {
        Self {
            state: MenuState::default(),
            lang,
            requests: Arc::new(Mutex::new(Box::new(requests))),
        }
    }

    /// Demandes de fin pour `action`.
    pub fn act(&self, action: Action) {
        let sessions: Vec<SessionId> = match action {
            Action::End(session_id) => vec![session_id],
            Action::EndAll => self
                .state
                .sessions
                .iter()
                .map(|session| session.session_id)
                .collect(),
        };
        for session_id in sessions {
            send(&self.requests, &HelperRequest::EndSession { session_id });
        }
    }
}

impl ksni::Tray for SessionsTray {
    // Un clic gauche ouvre le menu : l'icône n'a pas de fenêtre.
    const MENU_ON_ACTIVATE: bool = true;

    fn id(&self) -> String {
        "rmm-agent".to_owned()
    }

    fn title(&self) -> String {
        view::popover(&self.state, self.lang, Machine::Linux).title
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        icon_pixmaps(view::icon(&self.state, self.lang).state)
            .into_iter()
            .map(|(size, data)| ksni::Icon {
                width: size,
                height: size,
                data,
            })
            .collect()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: view::icon(&self.state, self.lang).tooltip,
            ..ToolTip::default()
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        menu(&self.state, self.lang, now())
            .into_iter()
            .map(|entry| match entry {
                Entry::Separator => MenuItem::Separator,
                Entry::Label(text) => StandardItem {
                    label: menu_label(&text),
                    enabled: false,
                    ..StandardItem::default()
                }
                .into(),
                Entry::Action { label, action } => StandardItem {
                    label: menu_label(&label),
                    activate: Box::new(move |tray: &mut Self| tray.act(action)),
                    ..StandardItem::default()
                }
                .into(),
            })
            .collect()
    }

    fn watcher_offline(&self, reason: OfflineReason) -> bool {
        // Hôte redémarré (GNOME relancé…) : on reste, l'icône revient avec lui.
        tracing::warn!(?reason, "hôte StatusNotifier absent : icône en attente");
        true
    }
}

/// Affiche le récapitulatif d'une session finie par `notify-send`, s'il est installé.
fn notify(summary: &view::EndSummary) {
    let path = std::env::var("PATH").unwrap_or_else(|_| USER_PATH.to_owned());
    let Some(program) = find_program("notify-send", &path) else {
        tracing::debug!("notify-send absent : pas de récapitulatif");
        return;
    };
    let spawned = Command::new(program)
        .args(summary_notification(summary))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    match spawned {
        // Rend la main aussitôt ; attendu sur un fil pour ne pas laisser de zombie.
        Ok(mut child) => {
            std::thread::spawn(move || {
                if let Err(error) = child.wait() {
                    tracing::debug!(%error, "notify-send non attendu");
                }
            });
        }
        Err(error) => tracing::warn!(%error, "notify-send impossible"),
    }
}

/// Lit les états ligne à ligne jusqu'à la fin de `input` ; une ligne illisible est ignorée, une
/// ligne de plus de [`MAX_LINE`] octets arrête la lecture.
pub fn read_states(input: impl Read, mut on_state: impl FnMut(MenuState)) -> io::Result<()> {
    let mut reader = BufReader::new(input);
    let mut line = Vec::new();
    let limit = u64::try_from(MAX_LINE + 1).unwrap_or(u64::MAX);
    loop {
        line.clear();
        let read = reader.by_ref().take(limit).read_until(b'\n', &mut line)?;
        if read == 0 {
            return Ok(());
        }
        if line.len() > MAX_LINE {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "ligne d'état trop longue",
            ));
        }
        match decode_line::<MenuState>(&line) {
            Some(state) => on_state(state),
            None => tracing::warn!(bytes = line.len(), "ligne d'état illisible : ignorée"),
        }
    }
}

/// Point d'entrée : `states` (entrée standard), `requests` (sortie standard).
pub fn run_helper(
    states: impl Read + Send + 'static,
    requests: impl Write + Send + 'static,
) -> Result<(), String> {
    let lang = lang_from_env(|key| std::env::var(key).ok());
    let handle = SessionsTray::new(lang, requests)
        .spawn()
        .map_err(|error| format!("icône des sessions indisponible : {error}"))?;
    let handle = Arc::new(handle);
    tracing::info!(?lang, "icône des sessions publiée");

    // Les durées du menu avancent : republication périodique.
    let ticker = Arc::clone(&handle);
    std::thread::Builder::new()
        .name("icone-durees".into())
        .spawn(move || {
            loop {
                std::thread::sleep(REFRESH);
                if ticker.update(|_| ()).is_none() {
                    return;
                }
            }
        })
        .map_err(|error| format!("fil des durées impossible : {error}"))?;

    let read = read_states(states, |state| {
        let summaries = handle.update(|tray| {
            let summaries = view::ended(&tray.state, &state, now(), tray.lang);
            tray.state = state;
            summaries
        });
        // Le plus récent seulement, comme sous macOS.
        if let Some(summary) = summaries.and_then(|mut list| list.pop()) {
            notify(&summary);
        }
    });
    handle.shutdown().wait();
    match read {
        Ok(()) => {
            tracing::info!("entrée fermée par le service : icône retirée");
            Ok(())
        }
        Err(error) => Err(format!("lecture de l'état interrompue : {error}")),
    }
}

#[cfg(test)]
mod tests {
    use rmm_desktop::tray::MenuSession;
    use rmm_protocol::relay::ChannelKind;

    use super::*;

    /// Sortie partagée, relue par le test.
    #[derive(Clone, Default)]
    struct Shared(Arc<Mutex<Vec<u8>>>);

    impl Write for Shared {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().expect("verrou").extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn requests(output: &Shared) -> Vec<HelperRequest> {
        let written = output.0.lock().expect("verrou").clone();
        written
            .split_inclusive(|byte| *byte == b'\n')
            .map(|line| decode_line(line).expect("demande lisible"))
            .collect()
    }

    #[test]
    fn terminer_et_tout_terminer_ecrivent_les_demandes() {
        let output = Shared::default();
        let mut tray = SessionsTray::new(Lang::Fr, output.clone());
        let ids = [SessionId::new_random(), SessionId::new_random()];
        tray.state.sessions = ids
            .iter()
            .map(|&session_id| MenuSession {
                session_id,
                kind: ChannelKind::Terminal,
                operator: "tech".into(),
                started_at: 0,
            })
            .collect();

        tray.act(Action::End(ids[1]));
        assert_eq!(
            requests(&output),
            vec![HelperRequest::EndSession { session_id: ids[1] }]
        );
        tray.act(Action::EndAll);
        assert_eq!(requests(&output).len(), 3);
        assert_eq!(
            requests(&output)[1..],
            [
                HelperRequest::EndSession { session_id: ids[0] },
                HelperRequest::EndSession { session_id: ids[1] }
            ]
        );
    }

    #[test]
    fn le_menu_de_l_icone_suit_l_etat() {
        let mut tray = SessionsTray::new(Lang::En, io::sink());
        let items = ksni::Tray::menu(&tray);
        // Titre, deux lignes du vide, séparateur, pied.
        assert_eq!(items.len(), 5);
        tray.state.sessions.push(MenuSession {
            session_id: SessionId::new_random(),
            kind: ChannelKind::Desktop,
            operator: "j_p@x.fr".into(),
            started_at: now(),
        });
        let items = ksni::Tray::menu(&tray);
        let labels: Vec<String> = items
            .iter()
            .filter_map(|item| match item {
                MenuItem::Standard(item) => Some(item.label.clone()),
                _ => None,
            })
            .collect();
        assert!(
            labels
                .iter()
                .any(|label| label.contains("j__p@x.fr") && label.contains("Remote desktop")),
            "{labels:?}"
        );
        assert!(labels.contains(&"End".to_owned()));
        assert_eq!(ksni::Tray::icon_pixmap(&tray).len(), 4);
        assert!(
            ksni::Tray::tool_tip(&tray)
                .title
                .contains("can see your screen")
        );
    }

    #[test]
    fn sans_bus_de_session_l_assistant_s_arrete_avec_une_erreur() {
        // Le runner de CI n'a pas de bus de session : la publication échoue, sans panique.
        // SAFETY (test) : variable propre au processus de test, sans autre fil qui la lise ici.
        unsafe { std::env::set_var("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent/bus") };
        let error = run_helper(io::empty(), io::sink()).expect_err("pas de bus");
        assert!(
            error.starts_with("icône des sessions indisponible"),
            "{error}"
        );
    }

    #[test]
    fn les_etats_sont_lus_ligne_a_ligne() {
        let first = MenuState::default();
        let mut input = encode_line(&first).expect("ligne");
        input.extend_from_slice(b"illisible\n");
        input.extend(encode_line(&first).expect("ligne"));
        let mut seen = 0;
        read_states(input.as_slice(), |_| seen += 1).expect("lecture");
        assert_eq!(seen, 2);
        let long = vec![b'x'; MAX_LINE + 10];
        assert_eq!(
            read_states(long.as_slice(), |_| {})
                .expect_err("trop longue")
                .kind(),
            io::ErrorKind::InvalidData
        );
    }
}
