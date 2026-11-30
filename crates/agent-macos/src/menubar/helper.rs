//! Assistant de la barre des menus (`rmm-agent menubar-helper`), lancé par le démon dans la session
//! graphique de l'utilisateur de la console et sous son compte, comme l'assistant de bureau.
//!
//! Fil principal : AppKit (icône, menu, boucle d'événements). Fil `barre-etat` : lit l'état envoyé
//! par le démon sur l'entrée standard et demande au fil principal de redessiner. Un clic sur
//! « Mettre fin à cette session » écrit une [`HelperRequest`] sur la sortie standard. Quand le démon
//! ferme l'entrée (arrêt, mise à jour, changement d'utilisateur), l'assistant s'arrête.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use rmm_protocol::ids::SessionId;

use super::popover::{EndSummary, ended};
use super::{HelperRequest, Lang, MAX_LINE, MenuModel, MenuState, decode_line, encode_line, model};
use crate::desktop::ffi::statusbar::{MenuHost, StatusBar, local_time};
use crate::desktop::ffi::{DynamicLoader, Loader};

/// Délai laissé à AppKit pour s'arrêter de lui-même après la fermeture de l'entrée.
const QUIT_GRACE: Duration = Duration::from_secs(2);

/// Point d'entrée : `states` (entrée standard), `requests` (sortie standard). Ne rend la main
/// qu'en cas d'échec au démarrage ; sinon le processus s'arrête quand le démon ferme l'entrée.
pub fn run_helper(
    states: impl Read + Send + 'static,
    requests: impl Write + Send + 'static,
) -> Result<(), String> {
    run_helper_with(&mut DynamicLoader::new(), states, requests)
}

/// [`run_helper`] avec le chargeur `loader` (chargeur simulé dans les tests).
pub fn run_helper_with(
    loader: &mut dyn Loader,
    states: impl Read + Send + 'static,
    requests: impl Write + Send + 'static,
) -> Result<(), String> {
    let bar = StatusBar::load(loader)
        .map_err(|error| format!("icône de la barre des menus indisponible : {error}"))?;
    let lang = Lang::from_tag(bar.preferred_language().as_deref());
    let host = Arc::new(Host::new(lang, requests));
    let notifier = bar
        .install(Arc::clone(&host) as Arc<dyn MenuHost>)
        .map_err(|error| format!("icône de la barre des menus impossible à créer : {error}"))?;
    tracing::info!(?lang, "icône de la barre des menus installée");

    std::thread::Builder::new()
        .name("barre-etat".into())
        .spawn(move || {
            let read = read_states(states, |state| {
                host.set(state);
                notifier.refresh();
            });
            match read {
                Ok(()) => tracing::info!("entrée fermée par le démon : arrêt de l'icône"),
                Err(error) => tracing::warn!(%error, "lecture de l'état interrompue : arrêt"),
            }
            notifier.quit();
            std::thread::sleep(QUIT_GRACE);
            std::process::exit(0);
        })
        .map_err(|error| format!("fil de lecture impossible : {error}"))?;

    bar.run().map_err(|error| error.to_string())
}

/// Lit les états ligne à ligne jusqu'à la fin de `input`. Une ligne illisible est ignorée
/// (journalisée) ; une ligne de plus de [`MAX_LINE`] octets arrête la lecture.
pub fn read_states(input: impl Read, mut on_state: impl FnMut(MenuState)) -> io::Result<()> {
    let mut reader = BufReader::new(input);
    let mut line = Vec::new();
    loop {
        line.clear();
        let limit = u64::try_from(MAX_LINE + 1).unwrap_or(u64::MAX);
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

/// État affiché et canal des demandes vers le démon.
pub struct Host {
    lang: Lang,
    state: Mutex<MenuState>,
    /// Récapitulatif de la dernière session finie, pas encore montré.
    summary: Mutex<Option<EndSummary>>,
    requests: Mutex<Box<dyn Write + Send>>,
}

impl Host {
    pub fn new(lang: Lang, requests: impl Write + Send + 'static) -> Self {
        Self {
            lang,
            state: Mutex::default(),
            summary: Mutex::default(),
            requests: Mutex::new(Box::new(requests)),
        }
    }

    /// Remplace l'état affiché ; une prise en main ou un terminal disparus donnent un
    /// récapitulatif (le plus récent l'emporte).
    pub fn set(&self, state: MenuState) {
        let mut current = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(summary) = ended(&current, &state, now(), self.lang).pop() {
            *self.summary.lock().unwrap_or_else(PoisonError::into_inner) = Some(summary);
        }
        *current = state;
    }

    fn request(&self, request: &HelperRequest) {
        let line = match encode_line(request) {
            Ok(line) => line,
            Err(error) => {
                tracing::warn!(%error, "demande non encodée");
                return;
            }
        };
        let mut requests = self.requests.lock().unwrap_or_else(PoisonError::into_inner);
        match requests.write_all(&line).and_then(|()| requests.flush()) {
            Ok(()) => tracing::info!(?request, "fin de session demandée par l'utilisateur"),
            Err(error) => tracing::warn!(%error, "demande de fin non remise au démon"),
        }
    }
}

/// Instant présent, en secondes Unix.
fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Heure locale `HH:MM` d'un instant Unix.
fn clock(unix: i64) -> Option<String> {
    local_time(unix).map(|(hour, minute)| format!("{hour:02}:{minute:02}"))
}

impl MenuHost for Host {
    fn model(&self) -> MenuModel {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        model(&state, self.lang, &clock)
    }

    fn end_session(&self, session_id: &str) {
        let Ok(session_id) = session_id.parse::<SessionId>() else {
            tracing::warn!(
                session_id,
                "identifiant de session illisible : demande ignorée"
            );
            return;
        };
        self.request(&HelperRequest::EndSession { session_id });
    }

    fn state(&self) -> (MenuState, Lang) {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        (state.clone(), self.lang)
    }

    fn take_summary(&self) -> Option<EndSummary> {
        self.summary
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    fn end_all(&self) {
        let sessions: Vec<SessionId> = self
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .sessions
            .iter()
            .map(|session| session.session_id)
            .collect();
        for session_id in sessions {
            self.request(&HelperRequest::EndSession { session_id });
        }
    }
}

#[cfg(test)]
mod tests {
    use rmm_protocol::relay::ChannelKind;

    use super::super::MenuSession;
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

    #[test]
    fn sans_appkit_l_assistant_s_arrete_avec_une_erreur_explicite() {
        let error = run_helper_with(&mut DynamicLoader::new(), io::empty(), io::sink())
            .expect_err("pas d'AppKit sous Linux");
        assert!(
            error.starts_with("icône de la barre des menus indisponible"),
            "{error}"
        );
    }

    #[test]
    fn un_clic_ecrit_la_demande_de_fin_pour_le_demon() {
        let output = Shared::default();
        let host = Host::new(Lang::Fr, output.clone());
        let id = SessionId::new_random();
        host.end_session(&id.to_string());
        host.end_session("pas-un-identifiant");
        let written = output.0.lock().expect("verrou").clone();
        let lines: Vec<&[u8]> = written.split_inclusive(|byte| *byte == b'\n').collect();
        assert_eq!(lines.len(), 1, "seule la demande valide part");
        assert_eq!(
            decode_line::<HelperRequest>(lines[0]),
            Some(HelperRequest::EndSession { session_id: id })
        );
    }

    #[test]
    fn l_etat_recu_change_le_menu() {
        let host = Host::new(Lang::En, io::sink());
        assert_eq!(host.model().icon, super::super::Icon::Idle);
        host.set(MenuState {
            sessions: vec![MenuSession {
                session_id: SessionId::new_random(),
                kind: ChannelKind::Terminal,
                operator: "alice".into(),
                started_at: 0,
            }],
            ..MenuState::default()
        });
        assert_eq!(host.model().icon, super::super::Icon::Active);
    }

    #[test]
    fn les_etats_sont_lus_ligne_a_ligne() {
        let first = MenuState::default();
        let second = MenuState {
            sessions: vec![MenuSession {
                session_id: SessionId::new_random(),
                kind: ChannelKind::Files,
                operator: "bob".into(),
                started_at: 10,
            }],
            ..MenuState::default()
        };
        let mut input = encode_line(&first).expect("ligne");
        input.extend_from_slice(b"illisible\n");
        input.extend(encode_line(&second).expect("ligne"));
        let mut seen = Vec::new();
        read_states(input.as_slice(), |state| seen.push(state)).expect("lecture");
        assert_eq!(seen, vec![first, second]);

        // Une ligne démesurée arrête la lecture.
        let long = vec![b'x'; MAX_LINE + 10];
        let error = read_states(long.as_slice(), |_| {}).expect_err("trop longue");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }
}
