//! Distribution et version, lues dans `/etc/os-release` (repli `/usr/lib/os-release`), et liste des
//! distributions **nommément supportées** (CDC §9.3 ; liste publique dans
//! `docs/exploitation/agent-linux.md`).

/// Contenu utile de `os-release`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct OsRelease {
    pub id: Option<String>,
    pub id_like: Option<String>,
    pub name: Option<String>,
    pub version: Option<String>,
    pub version_id: Option<String>,
    pub pretty_name: Option<String>,
}

/// Distributions supportées : identifiant `ID` et versions (`VERSION_ID`, ou son numéro majeur pour
/// les familles Red Hat, dont `VERSION_ID` vaut par exemple `9.6`). Fedora : les deux versions
/// maintenues par le projet Fedora (environ 13 mois chacune), à suivre à chaque version publiée.
pub const SUPPORTED: &[(&str, &[&str])] = &[
    ("debian", &["12", "13"]),
    ("ubuntu", &["24.04", "26.04"]),
    ("rocky", &["9"]),
    ("almalinux", &["9"]),
    ("fedora", &["44", "45"]),
];

impl OsRelease {
    pub fn read() -> Self {
        ["/etc/os-release", "/usr/lib/os-release"]
            .iter()
            .find_map(|path| std::fs::read_to_string(path).ok())
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    /// Analyse le format `CLÉ=valeur` (valeurs éventuellement entre guillemets).
    pub fn parse(text: &str) -> Self {
        let mut release = Self::default();
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = unquote(value.trim());
            if value.is_empty() {
                continue;
            }
            match key.trim() {
                "ID" => release.id = Some(value),
                "ID_LIKE" => release.id_like = Some(value),
                "NAME" => release.name = Some(value),
                "VERSION" => release.version = Some(value),
                "VERSION_ID" => release.version_id = Some(value),
                "PRETTY_NAME" => release.pretty_name = Some(value),
                _ => {}
            }
        }
        release
    }

    pub fn pretty_name(&self) -> String {
        self.pretty_name
            .clone()
            .or_else(|| self.name.clone())
            .unwrap_or_else(|| "Linux".to_owned())
    }

    /// Distribution et version dans la liste publique des distributions supportées.
    pub fn is_supported(&self) -> bool {
        let (Some(id), Some(version)) = (self.id.as_deref(), self.version_id.as_deref()) else {
            return false;
        };
        let major = version.split('.').next().unwrap_or(version);
        SUPPORTED.iter().any(|(supported_id, versions)| {
            *supported_id == id
                && versions
                    .iter()
                    .any(|supported| *supported == version || *supported == major)
        })
    }
}

fn unquote(value: &str) -> String {
    let stripped = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
        .unwrap_or(value);
    stripped.replace("\\\"", "\"").replace("\\\\", "\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_release_est_lu_avec_ses_guillemets() {
        let release = OsRelease::parse(
            "# commentaire\nPRETTY_NAME=\"Debian GNU/Linux 12 (bookworm)\"\nNAME=\"Debian GNU/Linux\"\n\
             VERSION_ID=\"12\"\nVERSION=\"12 (bookworm)\"\nID=debian\n",
        );
        assert_eq!(release.id.as_deref(), Some("debian"));
        assert_eq!(release.name.as_deref(), Some("Debian GNU/Linux"));
        assert_eq!(release.version.as_deref(), Some("12 (bookworm)"));
        assert_eq!(release.version_id.as_deref(), Some("12"));
        assert_eq!(release.pretty_name(), "Debian GNU/Linux 12 (bookworm)");
        assert!(release.is_supported());
    }

    #[test]
    fn os_release_sans_pretty_name_retombe_sur_name() {
        let release = OsRelease::parse("NAME=Alpine\nID=alpine\nVERSION_ID=3.20.0\n");
        assert_eq!(release.pretty_name(), "Alpine");
        assert!(!release.is_supported());
        assert_eq!(OsRelease::default().pretty_name(), "Linux");
    }

    #[test]
    fn la_liste_des_distributions_supportees_est_appliquee() {
        let supported = [
            "ID=debian\nVERSION_ID=\"13\"",
            "ID=ubuntu\nVERSION_ID=\"24.04\"",
            "ID=ubuntu\nVERSION_ID=\"26.04\"",
            "ID=\"rocky\"\nID_LIKE=\"rhel centos fedora\"\nVERSION_ID=\"9.6\"",
            "ID=\"almalinux\"\nVERSION_ID=\"9.5\"",
            "ID=fedora\nVERSION_ID=44",
            "ID=fedora\nVERSION_ID=45",
        ];
        for text in supported {
            assert!(OsRelease::parse(text).is_supported(), "{text}");
        }
        let unsupported = [
            "ID=debian\nVERSION_ID=\"11\"",
            "ID=ubuntu\nVERSION_ID=\"22.04\"",
            "ID=ubuntu\nVERSION_ID=\"25.10\"",
            "ID=rocky\nVERSION_ID=\"8.10\"",
            "ID=rocky\nVERSION_ID=\"10.0\"",
            "ID=fedora\nVERSION_ID=43",
            "ID=fedora\nVERSION_ID=46",
            "ID=debian",
        ];
        for text in unsupported {
            assert!(!OsRelease::parse(text).is_supported(), "{text}");
        }
    }
}
