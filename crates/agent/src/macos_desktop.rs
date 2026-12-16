//! Bureau distant de l'agent macOS, côté démon (lot 10, phase 2 ; décisions :
//! `docs/adr/0019-bureau-distant-macos.md`).
//!
//! 1. Utilisateur de la console (`scutil`) : personne ou fenêtre de connexion →
//!    `no_interactive_session` (pas de capture de la fenêtre de connexion dans cette phase).
//! 2. Consentement du groupe (`ask`, `notify`, `none`) : dialogue `osascript` dans la session de
//!    l'utilisateur ([`rmm_agent_macos::desktop::consent`]).
//! 3. Avant tout (consentement compris), le binaire doit être exécutable par ce compte : un
//!    répertoire fermé au-dessus de lui donne `helper_launch_failed`
//!    ([`rmm_agent_macos::session::launch_blocker`]), pas un assistant qui s'arrête sans rien dire.
//!    Assistant `rmm-agent desktop-helper` lancé dans cette session et sous ce compte (`launchctl
//!    asuser <uid> sudo -n -H -u <nom>`, comme les commandes `LoggedOnUser`), relié par une paire
//!    de sockets Unix en entrée et sortie standard ([`crate::desktop_helper`], commun avec Linux) :
//!    l'assistant vérifie que le pair est root avant tout appel TCC (#52, ADR 0033). Son compte
//!    rendu de démarrage dit si une autorisation TCC manque (`screen_recording_denied`,
//!    `accessibility_denied`).
//! 4. Tant que la session dure, la console est observée : si l'utilisateur de la console change
//!    (déconnexion, changement rapide d'utilisateur), le bureau se ferme.
//!
//! Ce module ne compile que pour macOS (analysé par clippy dans `build/agent-macos/`) ; la logique
//! testable est dans `rmm-agent-macos` et `crate::desktop_helper`, testés sous Linux.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use rmm_agent_macos::desktop::{HELPER_COMMAND, consent};
use rmm_agent_macos::session::{self, ConsoleUser, UserLaunch};
use rmm_protocol::messages::{ChannelRefusal, DisplayFailure};
use rmm_protocol::relay::{DesktopParams, RelayOpen};
use tokio::process::Command;

use crate::desktop_helper::{self, ConsoleWatch, HELPER_STARTUP, display_unavailable, failed};
use crate::platform::ChannelContext;
use crate::relay::RelayStats;

/// Marge laissée à `osascript` au-delà de son propre délai (`giving up after`).
const DIALOG_GRACE: Duration = Duration::from_secs(5);

/// Commande lancée dans la session de `user` : `launchctl asuser … sudo … -- <program> <args>`.
fn user_command(user: &ConsoleUser, program: &Path, args: &[std::ffi::OsString]) -> Command {
    let launch = UserLaunch::new(user, program);
    let mut command = Command::new(&launch.program);
    command.args(&launch.args).args(args);
    command
}

/// Applique le consentement `params` pour `user` ; `Err` : refus à rapporter.
async fn apply_consent(params: &DesktopParams, user: &ConsoleUser) -> Result<(), ChannelRefusal> {
    let step = consent::plan(params.consent, &params.operator_name);
    let Some(args) = consent::osascript_args(&step) else {
        return Ok(());
    };
    let mut command = user_command(user, Path::new(consent::OSASCRIPT), &args);
    command.stdin(Stdio::null()).stderr(Stdio::null());
    match step {
        consent::ConsentStep::Proceed => Ok(()),
        consent::ConsentStep::Notify { .. } => {
            // Annonce : on n'attend pas l'utilisateur (le dialogue se ferme seul).
            command.stdout(Stdio::null());
            if let Err(error) = command.spawn() {
                tracing::warn!(user = %user.name, %error, "annonce impossible : session ouverte sans annonce");
            }
            Ok(())
        }
        consent::ConsentStep::Ask { .. } => {
            command.stdout(Stdio::piped()).kill_on_drop(true);
            let child = match command.spawn() {
                Ok(child) => child,
                Err(error) => {
                    tracing::warn!(user = %user.name, %error, "dialogue de consentement impossible");
                    return Err(consent::no_dialog());
                }
            };
            let waited = tokio::time::timeout(
                consent::ASK_TIMEOUT + DIALOG_GRACE,
                child.wait_with_output(),
            )
            .await;
            let (code, stdout) = match waited {
                Ok(Ok(output)) => (
                    output.status.code(),
                    String::from_utf8_lossy(&output.stdout).into_owned(),
                ),
                Ok(Err(error)) => return Err(failed("dialogue de consentement", error)),
                // Délai dépassé : le dialogue est tué avec son processus (`kill_on_drop`).
                Err(_) => (None, String::new()),
            };
            tracing::info!(?code, "réponse au consentement");
            consent::ask_outcome(code, &stdout)
        }
    }
}

/// Ouvre un bureau distant macOS : consentement, assistant dans la session de l'utilisateur,
/// relais.
pub async fn open_desktop(
    relay: RelayOpen,
    params: DesktopParams,
    context: ChannelContext,
    stats: Option<&RelayStats>,
) -> Result<(), ChannelRefusal> {
    let session_id = relay.session_id;
    let user = tokio::task::spawn_blocking(session::console_user)
        .await
        .map_err(|error| failed("lecture de la console", error))?
        .ok_or(ChannelRefusal::NoInteractiveSession)?;
    // Binaire inaccessible à l'utilisateur : refus clair, sans lui demander un consentement voué à
    // l'échec.
    let program = current_binary();
    if let Some(blocker) = session::launch_blocker(&program, &user) {
        tracing::warn!(%session_id, %blocker, "bureau distant macOS : assistant impossible à lancer");
        return Err(display_unavailable(
            DisplayFailure::HelperLaunchFailed,
            blocker.to_string(),
        ));
    }
    apply_consent(&params, &user).await?;

    let command = user_command(&user, &program, &[std::ffi::OsString::from(HELPER_COMMAND)]);
    let mut launched = desktop_helper::spawn(command, desktop_helper::Transport::SocketPair)?;
    let images =
        match desktop_helper::await_startup(launched.images, &mut launched.child, HELPER_STARTUP)
            .await
        {
            Ok(images) => images,
            Err(refusal) => {
                tracing::warn!(%session_id, ?refusal, "bureau distant macOS : assistant en échec");
                return Err(refusal);
            }
        };
    tracing::info!(%session_id, user = %user.name, "bureau distant macOS : assistant lancé");

    let initial = user.uid;
    let watch: ConsoleWatch =
        Arc::new(move || session::console_user().is_some_and(|now| now.uid == initial));
    desktop_helper::relay(
        relay,
        context,
        stats,
        launched.child,
        images,
        launched.controls,
        watch,
    )
    .await
}

/// Binaire de l'agent en cours (l'assistant est ce même binaire, celui qui porte les
/// autorisations TCC).
pub fn current_binary() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from(rmm_agent_macos::BINARY_PATH))
}
