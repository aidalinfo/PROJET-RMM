//! Consentement de l'utilisateur avant une prise en main macOS (S9, lot 4 critère 7 ; mêmes modes
//! que sous Windows et Linux : `ask`, `notify`, `none`).
//!
//! Le dialogue est affiché **dans la session de l'utilisateur, sous son compte**, par `osascript`
//! (`display dialog`, programme du système, sans framework lié à l'agent), lancé comme les
//! commandes `LoggedOnUser` (`launchctl asuser <uid> sudo -n -H -u <nom>`). Les textes passent en
//! **arguments du script** (`on run argv`), jamais dans le source AppleScript : un nom de technicien
//! ne peut pas y injecter de code.
//!
//! - `ask` : boutons « Refuser » / « Accepter », 20 s pour répondre (`giving up after`) ; « Accepter »
//!   → la session s'ouvre ; « Refuser » (bouton d'annulation : code de sortie 1, erreur -128) →
//!   `consent_denied` ; délai écoulé (`gave up:true`) → `consent_timeout` ; dialogue impossible
//!   (osascript absent, session inaccessible) → refus, comme sous Windows et Linux ;
//! - `notify` : même dialogue avec un seul bouton « OK », qui se ferme seul au bout de 10 s et
//!   **n'est pas attendu** : la session s'ouvre tout de suite ; s'il ne peut pas s'afficher, c'est
//!   journalisé et la session s'ouvre (choix de l'administrateur du groupe, journalisé par le
//!   serveur).
//!
//! Le texte annonce le presse-papiers, relayé automatiquement dans les deux sens (comme sous
//! Windows).

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use rmm_protocol::messages::ChannelRefusal;
use rmm_protocol::relay::ConsentMode;

/// `osascript` du système.
pub const OSASCRIPT: &str = "/usr/bin/osascript";
/// Délai de réponse au dialogue.
pub const ASK_TIMEOUT: Duration = Duration::from_secs(20);
/// Durée d'affichage de l'annonce du mode `notify`.
pub const NOTIFY_SECONDS: u32 = 10;
/// Titre du dialogue.
pub const TITLE: &str = "Prise en main à distance / Remote control";
const ACCEPT: &str = "Accepter / Accept";
const REFUSE: &str = "Refuser / Refuse";

/// Ce qu'il faut faire avant d'ouvrir la session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsentStep {
    Proceed,
    Notify { message: String },
    Ask { message: String },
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
    match mode {
        ConsentMode::None => ConsentStep::Proceed,
        ConsentMode::Notify => ConsentStep::Notify {
            message: format!(
                "{name} prend la main sur ce Mac à distance : il voit votre écran, utilise votre \
                 clavier et votre souris, et le presse-papiers est partagé.\n\n{name} is taking \
                 remote control of this Mac: they can see your screen, use your keyboard and \
                 mouse, and the clipboard is shared."
            ),
        },
        ConsentMode::Ask => ConsentStep::Ask {
            message: format!(
                "{name} demande à prendre la main sur ce Mac : il verra votre écran, pourra \
                 utiliser votre clavier et votre souris, et le presse-papiers sera partagé. \
                 Acceptez-vous ?\n\n{name} asks to take remote control of this Mac: they will \
                 see your screen, be able to use your keyboard and mouse, and the clipboard will \
                 be shared. Do you accept?"
            ),
        },
    }
}

/// Arguments d'`osascript` pour `step` (`None` pour `Proceed`) : script AppleScript fixe, textes en
/// arguments (`item 1 of argv` : message, `item 2` : titre).
pub fn osascript_args(step: &ConsentStep) -> Option<Vec<OsString>> {
    let (script, message): (Vec<String>, &str) = match step {
        ConsentStep::Proceed => return None,
        ConsentStep::Ask { message } => (
            vec![
                "on run argv".to_owned(),
                format!(
                    "display dialog (item 1 of argv) with title (item 2 of argv) buttons \
                     {{\"{REFUSE}\", \"{ACCEPT}\"}} default button \"{ACCEPT}\" cancel button \
                     \"{REFUSE}\" giving up after {} with icon caution",
                    ASK_TIMEOUT.as_secs()
                ),
                "end run".to_owned(),
            ],
            message,
        ),
        ConsentStep::Notify { message } => (
            vec![
                "on run argv".to_owned(),
                format!(
                    "display dialog (item 1 of argv) with title (item 2 of argv) buttons \
                     {{\"OK\"}} default button \"OK\" giving up after {NOTIFY_SECONDS} with icon \
                     note"
                ),
                "end run".to_owned(),
            ],
            message,
        ),
    };
    let mut args = Vec::new();
    for line in script {
        args.push(OsString::from("-e"));
        args.push(OsString::from(line));
    }
    args.push(OsString::from("--"));
    args.push(OsString::from(message));
    args.push(OsString::from(TITLE));
    Some(args)
}

/// Programme et arguments complets : `osascript` (chemin `program`) et ses arguments.
pub fn dialog_command(program: &Path, step: &ConsentStep) -> Option<(OsString, Vec<OsString>)> {
    osascript_args(step).map(|args| (program.as_os_str().to_owned(), args))
}

/// Issue d'un dialogue `ask` : code de sortie d'`osascript` (`None` : tué, délai dépassé) et sa
/// sortie standard (`button returned:…, gave up:…`).
pub fn ask_outcome(code: Option<i32>, stdout: &str) -> Result<(), ChannelRefusal> {
    match code {
        Some(0) if stdout.contains("gave up:true") => Err(ChannelRefusal::ConsentTimeout),
        Some(0) if stdout.contains(&format!("button returned:{ACCEPT}")) => Ok(()),
        // Bouton d'annulation (« Refuser ») : erreur -128, code de sortie 1.
        Some(1) => Err(ChannelRefusal::ConsentDenied),
        Some(0) => Err(ChannelRefusal::ConsentDenied),
        None => Err(ChannelRefusal::ConsentTimeout),
        Some(_) => Err(no_dialog()),
    }
}

/// Le dialogue n'a pas pu s'afficher : refus (un consentement qui ne peut pas être demandé vaut
/// refus).
pub fn no_dialog() -> ChannelRefusal {
    ChannelRefusal::ConsentDenied
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_modes_donnent_leur_etape() {
        assert_eq!(plan(ConsentMode::None, "Alice"), ConsentStep::Proceed);
        let ConsentStep::Ask { message } = plan(ConsentMode::Ask, "Alice Martin") else {
            panic!("dialogue attendu");
        };
        assert!(message.contains("Alice Martin demande"));
        assert!(message.contains("presse-papiers"));
        assert!(message.contains("clipboard"));
        assert!(matches!(
            plan(ConsentMode::Notify, ""),
            ConsentStep::Notify { message } if message.starts_with("un technicien")
        ));
    }

    #[test]
    fn le_nom_du_technicien_n_entre_jamais_dans_le_script() {
        let hostile = "x\" & (do shell script \"id\") & \"";
        let step = plan(ConsentMode::Ask, hostile);
        let args = osascript_args(&step).expect("dialogue");
        let args: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        let separator = args.iter().position(|arg| arg == "--").expect("--");
        // Avant `--` : le script fixe ; après : le message puis le titre, en arguments.
        assert!(
            args[..separator]
                .iter()
                .all(|arg| !arg.contains("do shell script"))
        );
        assert!(args[separator + 1].contains(hostile));
        assert_eq!(args[separator + 2], TITLE);
        assert_eq!(args.len(), separator + 3);
        assert!(args[..separator].join(" ").contains("giving up after 20"));
        assert!(args[..separator].join(" ").contains("cancel button"));
    }

    #[test]
    fn les_controles_sont_retires_du_nom() {
        assert_eq!(display_name("Al\nice\u{7}"), "Alice");
        assert_eq!(display_name(&"é".repeat(200)).chars().count(), 80);
    }

    #[test]
    fn l_annonce_n_a_qu_un_bouton_et_rien_pour_aucun_consentement() {
        let args = osascript_args(&plan(ConsentMode::Notify, "Bob")).expect("annonce");
        let script = args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(script.contains("buttons {\"OK\"}"));
        assert!(!script.contains("cancel button"));
        assert_eq!(osascript_args(&ConsentStep::Proceed), None);
        let (program, _) =
            dialog_command(Path::new(OSASCRIPT), &plan(ConsentMode::Ask, "Bob")).expect("cmd");
        assert_eq!(program, OsString::from("/usr/bin/osascript"));
    }

    #[test]
    fn issues_du_dialogue() {
        assert_eq!(
            ask_outcome(
                Some(0),
                "button returned:Accepter / Accept, gave up:false\n"
            ),
            Ok(())
        );
        assert_eq!(
            ask_outcome(Some(0), "button returned:, gave up:true\n"),
            Err(ChannelRefusal::ConsentTimeout)
        );
        assert_eq!(ask_outcome(Some(1), ""), Err(ChannelRefusal::ConsentDenied));
        assert_eq!(ask_outcome(None, ""), Err(ChannelRefusal::ConsentTimeout));
        // Sortie inattendue : jamais une acceptation.
        assert_eq!(
            ask_outcome(Some(0), "button returned:OK"),
            Err(ChannelRefusal::ConsentDenied)
        );
        assert_eq!(ask_outcome(Some(127), ""), Err(no_dialog()));
    }
}
