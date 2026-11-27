//! Logiciels installés : applications (`.app`) et paquets enregistrés par `pkgutil`.
//!
//! **Applications.** Chaque paquet `.app` de `/Applications` (et des sous-dossiers d'un niveau,
//! comme `/Applications/Utilities`) porte un `Contents/Info.plist`, en XML ou en binaire (environ
//! un sur cinq sur un poste relevé) : nom (`CFBundleDisplayName`, sinon `CFBundleName`, sinon le
//! nom du dossier) et version (`CFBundleShortVersionString`, sinon `CFBundleVersion`). Les
//! applications du système (`/System/Applications`) font partie de macOS et ne sont pas listées ;
//! celles des dossiers personnels (`~/Applications`) non plus dans cette phase.
//!
//! **Paquets.** `pkgutil --pkgs` liste les identifiants des paquets installés par `installer`
//! (dont ceux d'Apple : outils de développement, contenus) ; `pkgutil --pkg-info <id>` donne :
//!
//! ```text
//! package-id: com.microsoft.OneDrive
//! version: 26.213.1101
//! volume: /
//! location: Applications
//! install-time: 1795264854
//! ```
//!
//! Les reçus de `/var/db/receipts` ne suffisent pas : les paquets du système n'y sont pas (36 reçus
//! contre 91 paquets sur le poste relevé). `pkgutil` est l'interface documentée.

use std::path::{Path, PathBuf};

use rmm_protocol::inventory::InstalledSoftware;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::PKGUTIL;
use super::command::Tools;

/// Paquets lus au plus (chaque paquet coûte un lancement de `pkgutil`).
const MAX_PACKAGES: usize = 2000;
/// Applications lues au plus.
const MAX_APPLICATIONS: usize = 5000;

/// Applications des répertoires donnés, triées par chemin.
pub fn applications(dirs: &[PathBuf]) -> Vec<InstalledSoftware> {
    let mut bundles = Vec::new();
    for dir in dirs {
        find_bundles(dir, 1, &mut bundles);
    }
    bundles.sort();
    bundles.truncate(MAX_APPLICATIONS);
    bundles
        .iter()
        .filter_map(|bundle| read_bundle(bundle))
        .collect()
}

/// Ajoute à `found` les `.app` de `dir`, en descendant de `depth` niveaux dans les autres dossiers
/// (jamais dans un `.app`, jamais par un lien symbolique).
fn find_bundles(dir: &Path, depth: u32, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() {
            continue;
        }
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "app") {
            found.push(path);
        } else if depth > 0 {
            find_bundles(&path, depth - 1, found);
        }
    }
}

/// Nom et version d'une application, lus dans son `Info.plist`.
pub fn read_bundle(bundle: &Path) -> Option<InstalledSoftware> {
    let info = match plist::Value::from_file(bundle.join("Contents/Info.plist")) {
        Ok(info) => info,
        Err(error) => {
            tracing::debug!(bundle = %bundle.display(), %error, "Info.plist illisible");
            return None;
        }
    };
    let info = info.as_dictionary()?;
    let text = |key: &str| {
        info.get(key)
            .and_then(plist::Value::as_string)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let name = text("CFBundleDisplayName")
        .or_else(|| text("CFBundleName"))
        .or_else(|| {
            bundle
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })?;
    Some(InstalledSoftware {
        name,
        version: text("CFBundleShortVersionString").or_else(|| text("CFBundleVersion")),
        publisher: None,
        install_date: None,
    })
}

/// Fiche d'un paquet lue dans la sortie de `pkgutil --pkg-info`.
pub fn parse_pkg_info(text: &str) -> Option<InstalledSoftware> {
    let mut name = None;
    let mut version = None;
    let mut install_date = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "package-id" if !value.is_empty() => name = Some(value.to_owned()),
            "version" if !value.is_empty() => version = Some(value.to_owned()),
            "install-time" => {
                install_date = value
                    .parse::<i64>()
                    .ok()
                    .and_then(|seconds| OffsetDateTime::from_unix_timestamp(seconds).ok())
                    .and_then(|date| date.format(&Rfc3339).ok());
            }
            _ => {}
        }
    }
    Some(InstalledSoftware {
        name: name?,
        version,
        publisher: None,
        install_date,
    })
}

/// Paquets enregistrés (`pkgutil`), dans l'ordre de `pkgutil --pkgs`.
pub fn packages(tools: &dyn Tools) -> Vec<InstalledSoftware> {
    let Some(list) = tools.output(PKGUTIL, &["--pkgs"]) else {
        return Vec::new();
    };
    list.lines()
        .map(str::trim)
        .filter(|id| !id.is_empty() && !id.starts_with('-'))
        .take(MAX_PACKAGES)
        .map(|id| {
            let info = tools.output(PKGUTIL, &["--pkg-info", id]);
            // Paquet listé mais fiche illisible : on le garde, sans version.
            info.as_deref()
                .and_then(parse_pkg_info)
                .unwrap_or_else(|| InstalledSoftware {
                    name: id.to_owned(),
                    version: None,
                    publisher: None,
                    install_date: None,
                })
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!("{FIXTURES}/{name}")).expect("sortie de référence")
    }

    /// Crée `dir/name/Contents/Info.plist` avec `info`.
    pub(crate) fn fake_app(dir: &Path, name: &str, info: &str) -> PathBuf {
        let bundle = dir.join(name);
        std::fs::create_dir_all(bundle.join("Contents")).expect("paquet");
        std::fs::write(bundle.join("Contents/Info.plist"), info).expect("Info.plist");
        bundle
    }

    #[test]
    fn un_info_plist_xml_reel_donne_nom_et_version() {
        let dir = tempfile::tempdir().expect("répertoire");
        let bundle = fake_app(dir.path(), "Caffeine.app", &fixture("Caffeine-Info.plist"));
        let app = read_bundle(&bundle).expect("application");
        assert_eq!(app.name, "Caffeine");
        assert_eq!(app.version.as_deref(), Some("1.1.4"));
    }

    #[test]
    fn un_info_plist_binaire_est_lu() {
        let dir = tempfile::tempdir().expect("répertoire");
        let bundle = dir.path().join("Outil Métier.app");
        std::fs::create_dir_all(bundle.join("Contents")).expect("paquet");
        let mut info = plist::Dictionary::new();
        info.insert("CFBundleName".into(), "Outil".into());
        info.insert("CFBundleDisplayName".into(), "Outil Métier".into());
        info.insert("CFBundleVersion".into(), "4521".into());
        plist::Value::Dictionary(info)
            .to_file_binary(bundle.join("Contents/Info.plist"))
            .expect("plist binaire");
        let bytes = std::fs::read(bundle.join("Contents/Info.plist")).expect("lecture");
        assert!(bytes.starts_with(b"bplist00"), "plist binaire attendu");
        let app = read_bundle(&bundle).expect("application");
        assert_eq!(app.name, "Outil Métier");
        assert_eq!(app.version.as_deref(), Some("4521"));
    }

    #[test]
    fn les_applications_sont_cherchees_sur_un_niveau_de_sous_dossier() {
        let dir = tempfile::tempdir().expect("répertoire");
        let minimal = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
                       <key>CFBundleShortVersionString</key><string>2.0</string></dict></plist>";
        fake_app(dir.path(), "Zeta.app", minimal);
        fake_app(&dir.path().join("Utilities"), "Terminal Pro.app", minimal);
        fake_app(&dir.path().join("a/b"), "Trop Profond.app", minimal);
        // Un paquet sans Info.plist (application iOS enveloppée) est ignoré.
        std::fs::create_dir_all(dir.path().join("Enveloppee.app/Wrapper")).expect("paquet");
        let apps = applications(&[dir.path().to_owned()]);
        let names: Vec<_> = apps.iter().map(|app| app.name.as_str()).collect();
        assert_eq!(names, ["Terminal Pro", "Zeta"]);
        assert!(apps.iter().all(|app| app.version.as_deref() == Some("2.0")));
    }

    #[test]
    fn la_fiche_reelle_d_un_paquet_est_lue() {
        let package = parse_pkg_info(&fixture("pkgutil-pkg-info.txt")).expect("paquet");
        assert_eq!(package.name, "com.apple.pkg.CLTools_Executables");
        assert_eq!(package.version.as_deref(), Some("26.6.0.0.1781586589"));
        assert_eq!(
            package.install_date.as_deref(),
            Some("2026-10-02T11:44:48Z")
        );
        assert_eq!(parse_pkg_info("version: 1\n"), None);
    }

    /// `pkgutil` simulé : liste réelle d'un poste, fiche réelle pour un seul paquet.
    struct FakePkgutil;

    impl Tools for FakePkgutil {
        fn output(&self, program: &str, args: &[&str]) -> Option<String> {
            assert_eq!(program, PKGUTIL);
            match args {
                ["--pkgs"] => Some(fixture("pkgutil-pkgs.txt")),
                ["--pkg-info", "com.microsoft.OneDrive"] => {
                    Some(fixture("pkgutil-pkg-info-onedrive.txt"))
                }
                _ => None,
            }
        }
    }

    #[test]
    fn chaque_paquet_liste_par_pkgutil_est_inventorie() {
        let packages = packages(&FakePkgutil);
        assert_eq!(packages.len(), 9);
        assert_eq!(packages[0].name, "com.apple.pkg.CLTools_Executables");
        assert_eq!(packages[0].version, None);
        let onedrive = packages.last().expect("OneDrive");
        assert_eq!(onedrive.name, "com.microsoft.OneDrive");
        assert_eq!(onedrive.version.as_deref(), Some("26.213.1101"));
        assert_eq!(
            onedrive.install_date.as_deref(),
            Some("2026-11-21T12:40:54Z")
        );
    }
}
