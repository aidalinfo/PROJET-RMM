//! Version de macOS : sortie de `sw_vers`.
//!
//! ```text
//! ProductName:        macOS
//! ProductVersion:     27.2.1
//! BuildVersion:       26B131
//! ```
//!
//! Les champs sont séparés de leur valeur par `:` et des tabulations (ici des espaces). Une
//! réponse rapide de sécurité ajoute `ProductVersionExtra` (ex. `(a)`), reprise dans la version.

/// Ce que dit `sw_vers`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SwVers {
    pub name: Option<String>,
    pub version: Option<String>,
    pub build: Option<String>,
}

impl SwVers {
    /// Nom du système (`macOS` si `sw_vers` n'a rien dit).
    pub fn name_or_default(&self) -> String {
        self.name.clone().unwrap_or_else(|| "macOS".to_owned())
    }

    /// `macOS 27.2.1 (26B131)`, ou ce qui en est connu.
    pub fn description(&self) -> String {
        let mut text = self.name_or_default();
        if let Some(version) = &self.version {
            text.push(' ');
            text.push_str(version);
        }
        if let Some(build) = &self.build {
            text.push_str(&format!(" ({build})"));
        }
        text
    }
}

/// Lit la sortie de `sw_vers`.
pub fn parse_sw_vers(text: &str) -> SwVers {
    let mut release = SwVers::default();
    let mut extra = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match key.trim() {
            "ProductName" => release.name = Some(value.to_owned()),
            "ProductVersion" => release.version = Some(value.to_owned()),
            "ProductVersionExtra" => extra = Some(value.to_owned()),
            "BuildVersion" => release.build = Some(value.to_owned()),
            _ => {}
        }
    }
    if let (Some(version), Some(extra)) = (&mut release.version, extra) {
        version.push(' ');
        version.push_str(&extra);
    }
    release
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

    #[test]
    fn la_sortie_reelle_de_sw_vers_est_lue() {
        let text = std::fs::read_to_string(format!("{FIXTURES}/sw_vers.txt")).expect("fixture");
        let release = parse_sw_vers(&text);
        assert_eq!(
            release,
            SwVers {
                name: Some("macOS".into()),
                version: Some("27.2.1".into()),
                build: Some("26B131".into()),
            }
        );
        assert_eq!(release.description(), "macOS 27.2.1 (26B131)");
    }

    #[test]
    fn la_reponse_rapide_de_securite_est_reprise_dans_la_version() {
        let text = "ProductName:\tmacOS\nProductVersion:\t26.3.1\n\
                    ProductVersionExtra:\t(a)\nBuildVersion:\t25D771280a\n";
        let release = parse_sw_vers(text);
        assert_eq!(release.version.as_deref(), Some("26.3.1 (a)"));
        assert_eq!(release.build.as_deref(), Some("25D771280a"));
    }

    #[test]
    fn une_sortie_vide_donne_des_champs_absents() {
        let release = parse_sw_vers("");
        assert_eq!(release, SwVers::default());
        assert_eq!(release.description(), "macOS");
    }
}
