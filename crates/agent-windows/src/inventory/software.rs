//! Logiciels installés, d'après les sous-clés de
//! `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall`, lues dans les vues 64 et 32 bits du
//! registre (un logiciel 32 bits s'enregistre sous `WOW6432Node`).
//!
//! On reprend la règle du panneau « Programmes et fonctionnalités » : une entrée sans
//! `DisplayName`, marquée `SystemComponent = 1`, rattachée à un parent (`ParentKeyName`) ou de type
//! mise à jour (`ReleaseType`) n'est pas un logiciel affiché.

use rmm_protocol::inventory::InstalledSoftware;

/// Valeurs utiles d'une sous-clé `Uninstall`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UninstallEntry {
    pub display_name: Option<String>,
    pub display_version: Option<String>,
    pub publisher: Option<String>,
    pub install_date: Option<String>,
    pub system_component: Option<u32>,
    pub parent_key_name: Option<String>,
    pub release_type: Option<String>,
}

/// Types de publication qui désignent une mise à jour et non un logiciel.
const UPDATE_RELEASE_TYPES: &[&str] = &["update", "hotfix", "security update", "update rollup"];

/// Liste dédoublonnée (même nom, même version, même éditeur) et triée par nom.
pub fn installed_software(
    entries: impl IntoIterator<Item = UninstallEntry>,
) -> Vec<InstalledSoftware> {
    let mut list: Vec<InstalledSoftware> = entries.into_iter().filter_map(to_software).collect();
    list.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.version.cmp(&b.version))
            .then_with(|| a.publisher.cmp(&b.publisher))
    });
    list.dedup_by(|a, b| {
        a.name.eq_ignore_ascii_case(&b.name) && a.version == b.version && a.publisher == b.publisher
    });
    list
}

fn to_software(entry: UninstallEntry) -> Option<InstalledSoftware> {
    let name = non_empty(entry.display_name)?;
    if entry.system_component == Some(1) || non_empty(entry.parent_key_name).is_some() {
        return None;
    }
    if let Some(kind) = non_empty(entry.release_type)
        && UPDATE_RELEASE_TYPES.contains(&kind.to_ascii_lowercase().as_str())
    {
        return None;
    }
    Some(InstalledSoftware {
        name,
        version: non_empty(entry.display_version),
        publisher: non_empty(entry.publisher),
        install_date: non_empty(entry.install_date).map(|date| normalize_install_date(&date)),
    })
}

fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

/// `InstallDate` est le plus souvent `AAAAMMJJ` : rendu `AAAA-MM-JJ`. Toute autre forme est
/// gardée telle quelle (le protocole la déclare libre).
pub fn normalize_install_date(raw: &str) -> String {
    let raw = raw.trim();
    let digits = raw.len() == 8 && raw.bytes().all(|b| b.is_ascii_digit());
    if digits {
        let (year, rest) = raw.split_at(4);
        let (month, day) = rest.split_at(2);
        let plausible =
            matches!(month.parse::<u8>(), Ok(1..=12)) && matches!(day.parse::<u8>(), Ok(1..=31));
        if plausible {
            return format!("{year}-{month}-{day}");
        }
    }
    raw.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, version: &str) -> UninstallEntry {
        UninstallEntry {
            display_name: Some(name.into()),
            display_version: Some(version.into()),
            publisher: Some("Éditeur".into()),
            install_date: Some("20261103".into()),
            ..UninstallEntry::default()
        }
    }

    #[test]
    fn les_composants_systeme_et_les_mises_a_jour_sont_ecartes() {
        let entries = vec![
            entry("7-Zip 24.09 (x64)", "24.09"),
            UninstallEntry {
                system_component: Some(1),
                ..entry("Microsoft Visual C++ 2022 X64 Minimum Runtime", "14.40")
            },
            UninstallEntry {
                parent_key_name: Some("OfficeProduct".into()),
                ..entry("Mise à jour d'Office", "1")
            },
            UninstallEntry {
                release_type: Some("Security Update".into()),
                ..entry("KB5005565", "1")
            },
            UninstallEntry {
                display_name: Some("  ".into()),
                ..UninstallEntry::default()
            },
            UninstallEntry::default(),
        ];
        let list = installed_software(entries);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "7-Zip 24.09 (x64)");
        assert_eq!(list[0].version.as_deref(), Some("24.09"));
        assert_eq!(list[0].publisher.as_deref(), Some("Éditeur"));
        assert_eq!(list[0].install_date.as_deref(), Some("2026-11-03"));
    }

    #[test]
    fn un_logiciel_present_dans_les_deux_vues_n_apparait_qu_une_fois() {
        let list = installed_software(vec![
            entry("Zoom", "6.2"),
            entry("Google Chrome", "131.0"),
            entry("google chrome", "131.0"),
            entry("Google Chrome", "130.0"),
        ]);
        let names: Vec<(&str, Option<&str>)> = list
            .iter()
            .map(|s| (s.name.as_str(), s.version.as_deref()))
            .collect();
        assert_eq!(
            names,
            vec![
                ("Google Chrome", Some("130.0")),
                ("Google Chrome", Some("131.0")),
                ("Zoom", Some("6.2")),
            ]
        );
    }

    #[test]
    fn la_date_d_installation_est_normalisee_si_elle_est_reconnue() {
        assert_eq!(normalize_install_date("20240131"), "2024-01-31");
        assert_eq!(normalize_install_date("20241399"), "20241399");
        assert_eq!(normalize_install_date("31/01/2024"), "31/01/2024");
        assert_eq!(normalize_install_date(" 20240131 "), "2024-01-31");
    }
}
