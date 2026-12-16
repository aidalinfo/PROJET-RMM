//! Bureau distant de l'agent Linux, côté service (lot 9 ; décisions :
//! `docs/adr/0010-bureau-distant-x11.md`, `docs/adr/0025-bureau-distant-wayland.md`).
//!
//! 1. Session de la console (logind) : personne, écran de connexion ou console texte →
//!    `no_interactive_session` ; X11, ou Wayland de GNOME ou de KDE Plasma → suite ; **Wayland d'un
//!    autre compositeur → `wayland_session`** (non pris en charge).
//! 2. Consentement du groupe (`ask`, `notify`, `none`), affiché sous le compte de l'utilisateur
//!    ([`rmm_agent_linux::desktop::consent`]).
//! 3. Assistant `rmm-agent desktop-helper` lancé **sous le compte de l'utilisateur**, avec
//!    l'environnement de sa session ([`RunAs`]) : il capture, encode et injecte. Le service relaie
//!    ses tubes standard vers la jambe agent du relais ([`crate::desktop_helper`], commun avec
//!    macOS). La jambe ne s'ouvre qu'après son compte rendu de démarrage : un affichage
//!    indisponible (`DISPLAY` injoignable, cookie X refusé, compositeur qui refuse, PipeWire
//!    absent, session GNOME verrouillée…) est refusé avec sa cause
//!    (`display_unavailable`), au lieu d'une capture qui s'arrête sans motif.
//! 4. Tant que la session dure, la console est observée : si la session active change (fin de
//!    session, changement d'utilisateur), le bureau se ferme (`no_interactive_session`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use rmm_agent_linux::desktop::{HELPER_COMMAND, consent, wayland};
use rmm_agent_linux::session::{self, SessionPaths, SessionType, UserContext};
use rmm_protocol::messages::ChannelRefusal;
use rmm_protocol::relay::{DesktopParams, RelayOpen};
use tokio::process::Command;

use crate::desktop_helper::{self, ConsoleWatch, HELPER_STARTUP, failed};
use crate::exec::unix::RunAs;
use crate::platform::ChannelContext;
use crate::relay::RelayStats;

/// Attente d'un programme de notification (il rend la main aussitôt d'ordinaire).
const NOTIFY_WAIT: Duration = Duration::from_secs(5);

/// La session de la console permet-elle un bureau distant ? `env` : environnement de la session
/// (compositeur Wayland : `XDG_CURRENT_DESKTOP`…).
pub fn desktop_target(
    kind: &SessionType,
    env: &BTreeMap<String, String>,
) -> Result<(), ChannelRefusal> {
    match kind {
        SessionType::X11 => Ok(()),
        // GNOME et KDE Plasma ; les autres compositeurs n'ouvrent ni capture ni injection sans
        // dialogue (ADR 0025).
        SessionType::Wayland => wayland::compositor(|name| env.get(name).cloned())
            .map(|_| ())
            .ok_or(ChannelRefusal::WaylandSession),
        // Console texte, ou type inconnu : pas d'écran X à capturer.
        SessionType::Tty | SessionType::Other(_) => Err(ChannelRefusal::NoInteractiveSession),
    }
}

/// Applique le consentement `params` pour `user` ; `Err` : refus à rapporter.
async fn apply_consent(
    params: &DesktopParams,
    user: &UserContext,
    run_as: &RunAs,
) -> Result<(), ChannelRefusal> {
    let step = consent::plan(params.consent, &params.operator_name);
    let path = user
        .env
        .get("PATH")
        .cloned()
        .unwrap_or_else(|| session::USER_PATH.to_owned());
    let commands = consent::commands(&step, &|name| consent::find_program(name, &path));
    let asking = matches!(step, consent::ConsentStep::Ask { .. });
    match step {
        consent::ConsentStep::Proceed => return Ok(()),
        consent::ConsentStep::Ask { .. } if commands.is_empty() => return Err(consent::no_dialog()),
        consent::ConsentStep::Notify { .. } if commands.is_empty() => {
            tracing::warn!(user = %user.account.name, "aucun programme de notification : session ouverte sans annonce");
            return Ok(());
        }
        _ => {}
    }
    for dialog in commands {
        let mut command = Command::new(&dialog.program);
        command
            .args(&dialog.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        run_as
            .apply(&mut command)
            .map_err(|error| failed("consentement", error))?;
        if asking {
            command.kill_on_drop(true);
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                tracing::info!(program = %dialog.program.display(), %error, "dialogue non lancé : suivant");
                continue;
            }
        };
        if asking {
            let waited =
                tokio::time::timeout(consent::ASK_TIMEOUT + Duration::from_secs(2), child.wait())
                    .await;
            let code = match waited {
                Ok(Ok(status)) => status.code(),
                Ok(Err(error)) => return Err(failed("dialogue de consentement", error)),
                Err(_) => {
                    if let Err(error) = child.kill().await {
                        tracing::debug!(%error, "dialogue de consentement déjà fermé");
                    }
                    None
                }
            };
            tracing::info!(
                tool = dialog.tool.program(),
                ?code,
                "réponse au consentement"
            );
            return consent::ask_outcome(dialog.tool, code);
        }
        // Notification : on n'attend pas l'utilisateur.
        match tokio::time::timeout(NOTIFY_WAIT, child.wait()).await {
            Ok(Ok(status)) if status.success() => return Ok(()),
            Ok(Ok(status)) => {
                tracing::info!(
                    tool = dialog.tool.program(),
                    ?status,
                    "notification refusée : suivante"
                );
            }
            Ok(Err(error)) => tracing::info!(%error, "notification illisible : suivante"),
            // Toujours affichée (notification persistante) : c'est une réussite.
            Err(_) => return Ok(()),
        }
    }
    if asking {
        Err(consent::no_dialog())
    } else {
        tracing::warn!(user = %user.account.name, "notification impossible : session ouverte sans annonce");
        Ok(())
    }
}

/// Ouvre un bureau distant (X11, Wayland GNOME ou KDE) : consentement, assistant sous le compte de l'utilisateur, relais.
pub async fn open_desktop(
    relay: RelayOpen,
    params: DesktopParams,
    context: ChannelContext,
    sessions: SessionPaths,
    helper: PathBuf,
    run_as: impl Fn(&UserContext) -> RunAs,
    stats: Option<&RelayStats>,
) -> Result<(), ChannelRefusal> {
    let session_id = relay.session_id;
    let paths = sessions.clone();
    let user = tokio::task::spawn_blocking(move || session::logged_on_user(&paths))
        .await
        .map_err(|error| failed("lecture des sessions", error))?
        .map_err(|error| failed("lecture des sessions", error))?
        .ok_or(ChannelRefusal::NoInteractiveSession)?;
    if let Err(refusal) = desktop_target(&user.session.kind, &user.env) {
        tracing::info!(%session_id, kind = user.session.kind.as_str(), ?refusal, "bureau distant refusé");
        return Err(refusal);
    }
    let identity = run_as(&user);
    apply_consent(&params, &user, &identity).await?;

    let mut command = Command::new(&helper);
    command.arg(HELPER_COMMAND);
    identity
        .apply(&mut command)
        .map_err(|error| failed("assistant de bureau", error))?;
    let mut launched = desktop_helper::spawn(command, desktop_helper::Transport::Pipes)?;
    let images = match desktop_helper::await_startup(
        launched.images,
        &mut launched.child,
        HELPER_STARTUP,
    )
    .await
    {
        Ok(images) => images,
        Err(refusal) => {
            tracing::warn!(%session_id, kind = user.session.kind.as_str(), ?refusal, "bureau distant : assistant en échec");
            return Err(refusal);
        }
    };
    tracing::info!(
        %session_id,
        user = %user.account.name,
        session = %user.session.id,
        kind = user.session.kind.as_str(),
        "bureau distant : assistant lancé"
    );

    let initial = user.session.id.clone();
    let watch: ConsoleWatch = Arc::new(move || {
        session::console_session(&sessions)
            .ok()
            .flatten()
            .is_some_and(|session| session.id == initial)
    });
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

/// Binaire de l'agent en cours (l'assistant est ce même binaire).
pub fn current_binary() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| Path::new(rmm_agent_linux::BINARY_PATH).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn x11_et_wayland_gnome_ou_kde_ouvrent_un_bureau() {
        let none = BTreeMap::new();
        assert_eq!(desktop_target(&SessionType::X11, &none), Ok(()));
        for desktop in ["GNOME", "ubuntu:GNOME", "KDE"] {
            assert_eq!(
                desktop_target(
                    &SessionType::Wayland,
                    &env(&[("XDG_CURRENT_DESKTOP", desktop)])
                ),
                Ok(()),
                "{desktop}"
            );
        }
        // Autre compositeur, ou compositeur inconnu : refus explicite.
        assert_eq!(
            desktop_target(
                &SessionType::Wayland,
                &env(&[("XDG_CURRENT_DESKTOP", "sway")])
            ),
            Err(ChannelRefusal::WaylandSession)
        );
        assert_eq!(
            desktop_target(&SessionType::Wayland, &none),
            Err(ChannelRefusal::WaylandSession)
        );
        assert_eq!(
            desktop_target(&SessionType::Tty, &none),
            Err(ChannelRefusal::NoInteractiveSession)
        );
        assert_eq!(
            desktop_target(&SessionType::Other("mir".into()), &none),
            Err(ChannelRefusal::NoInteractiveSession)
        );
    }
}
