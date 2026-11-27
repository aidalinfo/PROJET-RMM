//! Consentement de l'utilisateur avant une prise en main X11 (S9, lot 4 critère 7 ; mêmes modes
//! que sous Windows, ADR 0006 : `ask`, `notify`, `none`).
//!
//! Il n'y a pas, sous Linux, d'équivalent système de `WTSSendMessageW`. Le dialogue est affiché
//! **dans la session de l'utilisateur, sous son compte**, par un programme de dialogue standard du
//! bureau, cherché dans cet ordre :
//!
//! - `ask` : `zenity --question` (GNOME, et la plupart des bureaux GTK), puis `kdialog --yesno`
//!   (KDE) ; 20 s pour répondre (sous les 30 s de raccordement de l'agent au relais) ;
//! - `notify` : `notify-send` (libnotify, notification du bureau), puis `zenity --notification`,
//!   puis `kdialog --passivepopup`.
//!
//! **Aucun programme de dialogue en mode `ask` → refus** : un dialogue qui ne peut pas s'afficher
//! vaut refus (même règle que sous Windows). En mode `notify`, une notification impossible est
//! journalisée et la session s'ouvre (le mode a été choisi et journalisé par l'administrateur).
//!
//! Le presse-papiers n'est pas relayé sous Linux dans cette version : le texte ne l'annonce pas.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rmm_protocol::messages::ChannelRefusal;
use rmm_protocol::relay::ConsentMode;

/// Délai de réponse au dialogue.
pub const ASK_TIMEOUT: Duration = Duration::from_secs(20);
/// Code de sortie de `zenity` quand le délai `--timeout` est écoulé.
const ZENITY_TIMEOUT_EXIT: i32 = 5;
/// Durée d'affichage d'une notification passive (`kdialog`), en secondes.
const NOTIFY_SECONDS: u32 = 10;

/// Programme de dialogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Zenity,
    Kdialog,
    NotifySend,
}

impl Tool {
    pub fn program(self) -> &'static str {
        match self {
            Self::Zenity => "zenity",
            Self::Kdialog => "kdialog",
            Self::NotifySend => "notify-send",
        }
    }
}

/// Une commande à lancer sous le compte de l'utilisateur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogCommand {
    pub tool: Tool,
    pub program: PathBuf,
    pub args: Vec<String>,
}

/// Ce qu'il faut faire avant d'ouvrir la session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsentStep {
    Proceed,
    Notify { title: String, message: String },
    Ask { title: String, message: String },
}

/// Nom du technicien tel qu'affiché : caractères de contrôle retirés, 80 caractères au plus.
pub fn display_name(operator: &str) -> String {
    let cleaned: String = operator
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    if cleaned.trim().is_empty() {
        "un technicien / a technician".to_owned()
    } else {
        cleaned
    }
}

/// Texte et étape pour le mode `mode` et le technicien `operator`.
pub fn plan(mode: ConsentMode, operator: &str) -> ConsentStep {
    let name = display_name(operator);
    let title = "Prise en main à distance / Remote control".to_owned();
    match mode {
        ConsentMode::None => ConsentStep::Proceed,
        ConsentMode::Notify => ConsentStep::Notify {
            title,
            message: format!(
                "{name} prend la main sur ce poste à distance : il voit votre écran et utilise \
                 votre clavier et votre souris.\n\n{name} is taking remote control of this \
                 computer: they can see your screen and use your keyboard and mouse."
            ),
        },
        ConsentMode::Ask => ConsentStep::Ask {
            title,
            message: format!(
                "{name} demande à prendre la main sur ce poste : il verra votre écran et pourra \
                 utiliser votre clavier et votre souris. Acceptez-vous ?\n\n{name} asks to take \
                 remote control of this computer: they will see your screen and be able to use \
                 your keyboard and mouse. Do you accept?"
            ),
        },
    }
}

/// Programme `name` dans les répertoires de `path` (`PATH` de la session), s'il est exécutable.
pub fn find_program(name: &str, path: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    path.split(':')
        .filter(|dir| !dir.is_empty() && Path::new(dir).is_absolute())
        .map(|dir| Path::new(dir).join(name))
        .find(|candidate| {
            std::fs::metadata(candidate)
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        })
}

/// Commandes candidates, dans l'ordre de préférence, pour `step` (vide pour `Proceed`) ;
/// `locate` trouve un programme par son nom.
pub fn commands(
    step: &ConsentStep,
    locate: &dyn Fn(&str) -> Option<PathBuf>,
) -> Vec<DialogCommand> {
    let with = |tool: Tool, args: Vec<String>| {
        locate(tool.program()).map(|program| DialogCommand {
            tool,
            program,
            args,
        })
    };
    let timeout = ASK_TIMEOUT.as_secs().to_string();
    let candidates = match step {
        ConsentStep::Proceed => Vec::new(),
        ConsentStep::Ask { title, message } => vec![
            with(
                Tool::Zenity,
                vec![
                    "--question".into(),
                    format!("--title={title}"),
                    format!("--text={message}"),
                    "--no-markup".into(),
                    format!("--timeout={timeout}"),
                ],
            ),
            with(
                Tool::Kdialog,
                vec![
                    "--title".into(),
                    title.clone(),
                    "--yesno".into(),
                    message.clone(),
                ],
            ),
        ],
        ConsentStep::Notify { title, message } => vec![
            with(
                Tool::NotifySend,
                vec![
                    "--urgency=critical".into(),
                    "--".into(),
                    title.clone(),
                    message.clone(),
                ],
            ),
            with(
                Tool::Zenity,
                vec![
                    "--notification".into(),
                    format!("--text={title} : {message}"),
                ],
            ),
            with(
                Tool::Kdialog,
                vec![
                    "--title".into(),
                    title.clone(),
                    "--passivepopup".into(),
                    message.clone(),
                    NOTIFY_SECONDS.to_string(),
                ],
            ),
        ],
    };
    candidates.into_iter().flatten().collect()
}

/// Issue d'un dialogue `ask` : `exit_code` est `None` si le programme a été arrêté au délai (ou
/// tué par un signal).
pub fn ask_outcome(tool: Tool, exit_code: Option<i32>) -> Result<(), ChannelRefusal> {
    match (tool, exit_code) {
        (_, Some(0)) => Ok(()),
        (_, None) => Err(ChannelRefusal::ConsentTimeout),
        (Tool::Zenity, Some(ZENITY_TIMEOUT_EXIT)) => Err(ChannelRefusal::ConsentTimeout),
        // Non, fenêtre fermée : refus.
        (_, Some(1)) => Err(ChannelRefusal::ConsentDenied),
        (tool, Some(code)) => Err(ChannelRefusal::Failed {
            detail: format!(
                "dialogue de consentement ({}) en échec : code {code}",
                tool.program()
            ),
        }),
    }
}

/// Refus quand aucun programme de dialogue n'est installé dans la session (mode `ask`).
pub fn no_dialog() -> ChannelRefusal {
    ChannelRefusal::Failed {
        detail: "consentement impossible à demander : ni zenity ni kdialog dans la session de \
                 l'utilisateur"
            .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn everything(name: &str) -> Option<PathBuf> {
        Some(PathBuf::from("/usr/bin").join(name))
    }

    #[test]
    fn le_mode_choisit_l_etape_et_le_texte_nomme_le_technicien() {
        assert_eq!(plan(ConsentMode::None, "Alice"), ConsentStep::Proceed);
        let ConsentStep::Ask { message, .. } = plan(ConsentMode::Ask, "Alice\u{7}\n") else {
            panic!("demande attendue");
        };
        assert!(message.starts_with("Alice demande à prendre la main"));
        assert!(message.contains("Alice asks to take remote control"));
        assert!(
            !message.contains("copi"),
            "le presse-papiers n'est pas relayé"
        );
        let ConsentStep::Notify { message, .. } = plan(ConsentMode::Notify, "  ") else {
            panic!("notification attendue");
        };
        assert!(message.starts_with("un technicien / a technician prend la main"));
        assert_eq!(display_name(&"x".repeat(200)).len(), 80);
    }

    #[test]
    fn la_demande_preferere_zenity_puis_kdialog() {
        let step = plan(ConsentMode::Ask, "Alice");
        let all = commands(&step, &everything);
        assert_eq!(
            all.iter().map(|c| c.tool).collect::<Vec<_>>(),
            vec![Tool::Zenity, Tool::Kdialog]
        );
        assert_eq!(all[0].program, PathBuf::from("/usr/bin/zenity"));
        assert!(all[0].args.contains(&"--question".to_owned()));
        assert!(all[0].args.contains(&"--timeout=20".to_owned()));
        assert!(all[0].args.contains(&"--no-markup".to_owned()));

        let kde_only = commands(&step, &|name| {
            (name == "kdialog").then(|| everything(name))?
        });
        assert_eq!(kde_only.len(), 1);
        assert_eq!(kde_only[0].tool, Tool::Kdialog);
        assert!(commands(&step, &|_| None).is_empty());
        assert!(commands(&ConsentStep::Proceed, &everything).is_empty());
    }

    #[test]
    fn la_notification_prefere_notify_send() {
        let step = plan(ConsentMode::Notify, "Alice");
        let all = commands(&step, &everything);
        assert_eq!(
            all.iter().map(|c| c.tool).collect::<Vec<_>>(),
            vec![Tool::NotifySend, Tool::Zenity, Tool::Kdialog]
        );
        // Le texte ne peut pas être pris pour une option.
        assert_eq!(all[0].args[1], "--");
    }

    #[test]
    fn l_issue_du_dialogue_donne_le_refus_attendu() {
        assert_eq!(ask_outcome(Tool::Zenity, Some(0)), Ok(()));
        assert_eq!(
            ask_outcome(Tool::Zenity, Some(1)),
            Err(ChannelRefusal::ConsentDenied)
        );
        assert_eq!(
            ask_outcome(Tool::Zenity, Some(5)),
            Err(ChannelRefusal::ConsentTimeout)
        );
        assert_eq!(
            ask_outcome(Tool::Kdialog, None),
            Err(ChannelRefusal::ConsentTimeout)
        );
        assert_eq!(
            ask_outcome(Tool::Kdialog, Some(1)),
            Err(ChannelRefusal::ConsentDenied)
        );
        assert!(matches!(
            ask_outcome(Tool::Kdialog, Some(5)),
            Err(ChannelRefusal::Failed { .. })
        ));
        assert!(matches!(no_dialog(), ChannelRefusal::Failed { .. }));
    }

    #[test]
    fn un_programme_se_cherche_dans_le_path_et_doit_etre_executable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("répertoire");
        let program = dir.path().join("zenity");
        std::fs::write(&program, b"#!/bin/sh\n").expect("programme");
        let path = format!("relatif:{}:/inexistant", dir.path().display());
        assert_eq!(find_program("zenity", &path), None, "non exécutable");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("droits");
        assert_eq!(find_program("zenity", &path), Some(program));
        assert_eq!(find_program("kdialog", &path), None);
    }
}
