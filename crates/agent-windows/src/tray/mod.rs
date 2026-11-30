//! Icône des sessions de techniciens dans la zone de notification de Windows (maquette « Barre
//! système » : 1c flyout, 1e états de l'icône, 2b et 2e notifications ; décisions :
//! `docs/adr/0024-icone-des-sessions-windows.md`).
//!
//! Le service (`SYSTEM`, session 0) ne peut rien afficher : il garde dans la session de
//! l'utilisateur de la console un **assistant** `rmm-agent.exe tray-helper`, lancé avec le jeton de
//! cet utilisateur (`CreateProcessAsUserW`) et relié par ses tubes standard (protocole commun :
//! `rmm_desktop::tray`, supervision : `rmm_agent::tray`). L'assistant pose l'icône
//! (`Shell_NotifyIconW`), ouvre au clic gauche un **flyout** dessiné en GDI au-dessus de la barre
//! des tâches, propose au clic droit un menu court, et annonce le début d'une prise en main ou d'un
//! terminal et la fin d'une session par une notification Windows.
//!
//! - [`flyout`] : contenu du flyout (textes, lignes, boutons), sans rien de Windows ;
//! - [`layout`] : géométrie du flyout et liste de dessin, zones cliquables, palettes claire et
//!   sombre ;
//! - [`icon`] : pixels de l'icône (bouée, pastille orange ou rouge, grisée hors ligne) ;
//! - `native` (Windows seulement) : fenêtres, GDI, zone de notification.
//!
//! Tout sauf `native` est testé sous Linux.

pub mod flyout;
pub mod icon;
pub mod layout;
#[cfg(windows)]
mod native;

#[cfg(windows)]
pub use native::run_helper;

use rmm_desktop::tray::Lang;

/// Sous-commande du binaire qui lance l'assistant de l'icône.
pub const HELPER_COMMAND: &str = "tray-helper";

/// Langue d'après l'identifiant de langue de l'interface (`GetUserDefaultUILanguage`) : langue
/// primaire `LANG_FRENCH` (0x0C) → français, le reste → anglais.
pub fn lang_from_langid(langid: u16) -> Lang {
    if langid & 0x03ff == 0x0c {
        Lang::Fr
    } else {
        Lang::En
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_langue_vient_de_l_identifiant_windows() {
        assert_eq!(lang_from_langid(0x040c), Lang::Fr); // fr-FR
        assert_eq!(lang_from_langid(0x0c0c), Lang::Fr); // fr-CA
        assert_eq!(lang_from_langid(0x0409), Lang::En); // en-US
        assert_eq!(lang_from_langid(0x0407), Lang::En); // de-DE
    }
}
