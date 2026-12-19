//! Licence, avertissements, code source correspondant et notices tierces embarqués dans le binaire
//! (issue #257).
//!
//! Les binaires de l'agent sont distribués **nus** (`rmm-agent.exe` est l'installeur ; binaire Linux
//! autonome ; binaire macOS universel) : le texte de la licence AGPL-3.0-only, les mentions de
//! copyright et d'absence de garantie, la déclaration du code source correspondant (AGPL §6) et les
//! notices des composants tiers voyagent donc dans l'exécutable. Ils s'affichent avec la
//! sous-commande `licences` ([`full_text`]) et sont écrits sur le disque par `install`
//! ([`files`], [`write_to`]).
//!
//! Aucune URL en dur : le code source affiché vient de `build.rs` (variables `GIT_COMMIT`,
//! `SOURCE_REF`, `SOURCE_REPOSITORY`, voir `source_ref.rs`) ; seule une construction de release
//! (tag `v<version>`) retombe sur `CARGO_PKG_REPOSITORY` (champ `repository` du workspace). Hors
//! release sans dépôt configuré, le texte le dit et ne désigne JAMAIS le dépôt amont. Les textes de
//! `LICENSE` et `NOTICE` sont ceux de la racine du dépôt, inclus tels quels.
//!
//! Mise à jour automatique : [`refresh_installed`] (appelée au démarrage du service) réécrit les
//! fichiers installés par `install` quand le marqueur [`MARKER_NAME`] porte une autre version.

use std::io;
use std::path::Path;

pub use crate::source_ref::Source;

/// Première ligne du texte de repli des notices tierces (construction sans notices générées).
pub const THIRD_PARTY_MARKER: &str = "NOTICES-TIERCES-NON-GENEREES";

/// Texte de la licence GNU AGPL version 3 (fichier `LICENSE` de la racine du dépôt).
pub const LICENSE: &str = include_str!("../../../LICENSE");

/// Fichier `NOTICE` de la racine du dépôt (copyright, implémentations de référence, emprunts).
pub const NOTICE: &str = include_str!("../../../NOTICE");

/// Notices des composants tiers liés au binaire. Générées par la chaîne de construction
/// (`RMM_THIRD_PARTY_NOTICES`, voir `build.rs`) ; texte de repli commençant par
/// [`THIRD_PARTY_MARKER`] pour une construction de développement.
pub const THIRD_PARTY: &str = include_str!(concat!(env!("OUT_DIR"), "/THIRD-PARTY-NOTICES.txt"));

/// Nom du fichier marqueur écrit dans le dossier des licences installées.
pub const MARKER_NAME: &str = "VERSION";

/// Première ligne du marqueur : reconnaît un dossier posé par `install` (et non par un paquet).
pub const MARKER_HEADER: &str = "rmm-agent licences";

/// Source de CE binaire, décidée à la compilation par `build.rs`.
pub fn current_source() -> Source {
    Source::from_parts(
        env!("RMM_SOURCE_KIND"),
        env!("RMM_SOURCE_REPO"),
        env!("RMM_SOURCE_TAG"),
        env!("RMM_SOURCE_COMMIT"),
    )
}

/// Version de l'agent.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Copyright, absence de garantie et licence, en tête de chaque affichage.
pub const WARNING: &str = "\
Copyright (C) 2026 Aidalinfo / Pulse myIT

Ce programme est un logiciel libre : vous pouvez le redistribuer et le modifier selon les termes de
la licence GNU Affero General Public License, version 3 uniquement (AGPL-3.0-only), publiée par la
Free Software Foundation.

Ce programme est fourni SANS AUCUNE GARANTIE, sans même la garantie implicite de COMMERCIALISATION
ou d'ADAPTATION À UN USAGE PARTICULIER. Voir la licence GNU Affero General Public License pour plus
de détails (fichier LICENSE).

This program is free software: you can redistribute it and/or modify it under the terms of the GNU
Affero General Public License, version 3 only. This program is distributed in the hope that it will
be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
FITNESS FOR A PARTICULAR PURPOSE. See the GNU Affero General Public License for more details.
";

/// Tag Git de la version de ce binaire, seulement pour une construction de release.
pub fn tag() -> Option<String> {
    match current_source() {
        Source::Release { tag, .. } => Some(tag),
        _ => None,
    }
}

/// URL de l'arborescence du code source exact, si le dépôt est connu.
pub fn source_tree_url(source: &Source) -> Option<String> {
    match source {
        Source::Release {
            repository, tag, ..
        } => Some(format!("{repository}/tree/{tag}")),
        Source::Branch {
            repository,
            commit: Some(commit),
        } => Some(format!("{repository}/tree/{commit}")),
        Source::Branch {
            repository,
            commit: None,
        } => Some(repository.clone()),
        Source::Unconfigured { .. } => None,
    }
}

/// URL de l'archive du code source exact, si le dépôt et le commit (ou le tag) sont connus.
pub fn source_archive_url(source: &Source) -> Option<String> {
    match source {
        Source::Release {
            repository, tag, ..
        } => Some(format!("{repository}/archive/refs/tags/{tag}.tar.gz")),
        Source::Branch {
            repository,
            commit: Some(commit),
        } => Some(format!("{repository}/archive/{commit}.tar.gz")),
        _ => None,
    }
}

fn commit_of(source: &Source) -> Option<&str> {
    match source {
        Source::Release { commit, .. } => Some(commit),
        Source::Branch { commit, .. } | Source::Unconfigured { commit } => commit.as_deref(),
    }
}

/// Déclaration du code source correspondant (AGPL §6) pour CE binaire.
pub fn source() -> String {
    source_for(&current_source(), VERSION)
}

/// Déclaration du code source correspondant pour une `source` donnée (testable).
pub fn source_for(source: &Source, version: &str) -> String {
    let commit = commit_of(source).unwrap_or("inconnu");
    let mut text = format!(
        "\
CODE SOURCE CORRESPONDANT / CORRESPONDING SOURCE (AGPL-3.0 §6)

Programme  : rmm-agent
Version    : {version}
Commit     : {commit}
"
    );
    match source {
        Source::Release {
            repository, tag, ..
        } => {
            text.push_str(&format!(
                "Dépôt      : {repository}
Tag        : {tag}
Code source de cette version : {tree}
Archive de cette version     : {archive}

Le code source complet correspondant à ce binaire est celui du tag {tag} (commit {commit}) du
dépôt ci-dessus : vous pouvez le consulter, le télécharger, le modifier et le redistribuer selon
la licence.
",
                tree = source_tree_url(source).unwrap_or_default(),
                archive = source_archive_url(source).unwrap_or_default(),
            ));
        }
        Source::Branch { repository, .. } => {
            text.push_str(&format!(
                "Dépôt      : {repository}
Construction hors release (pas de tag de version).
Code source de cette construction : {tree}
",
                tree = source_tree_url(source).unwrap_or_default(),
            ));
            if let Some(archive) = source_archive_url(source) {
                text.push_str(&format!("Archive de cette construction     : {archive}\n"));
            } else {
                text.push_str("Commit inconnu : l'archive exacte ne peut pas être désignée.\n");
            }
        }
        Source::Unconfigured { .. } => {
            text.push_str(
                "Dépôt      : dépôt du source non configuré pour cette construction
Construction hors release : aucune adresse de dépôt n'a été donnée à la compilation
(SOURCE_REPOSITORY) et ce binaire ne désigne volontairement aucun dépôt par défaut.
Le code source correspondant est celui du commit indiqué ci-dessus ; demandez-le à la personne ou
à l'organisation qui vous a fourni ce binaire (AGPL-3.0 §6). `rmm-agent licences` affiche ce
texte, la licence et les notices embarquées.
",
            );
        }
    }
    text.push_str(
        "
Reconstruire le binaire : à ce commit, suivre docs/exploitation/binaires-agent.md et utiliser la
chaîne de construction du système concerné : build/agent-linux/Dockerfile (Linux),
build/agent-macos/Dockerfile (macOS), build/agent-windows/Dockerfile (Windows). Les versions des
outils et des dépendances sont figées (rust-toolchain.toml, Cargo.lock).

The complete corresponding source code of this binary is the one of the commit given above (see
the repository or the notice above when configured). To rebuild it, follow
docs/exploitation/binaires-agent.md and the build chain of your system (build/agent-linux,
build/agent-macos or build/agent-windows, Dockerfile) at that commit.
",
    );
    text
}

/// Contenu du fichier marqueur pour une `source` : version, commit, tag ou « non-release ».
pub fn marker_for(source: &Source, version: &str) -> String {
    let commit = commit_of(source).unwrap_or("inconnu");
    let tag = match source {
        Source::Release { tag, .. } => tag.as_str(),
        _ => "non-release",
    };
    format!("{MARKER_HEADER}\nversion: {version}\ncommit: {commit}\ntag: {tag}\n")
}

/// Marqueur de CE binaire.
pub fn marker() -> String {
    marker_for(&current_source(), VERSION)
}

/// Les notices tierces ont-elles été générées pour cette construction ? Faux pour le texte de
/// repli d'une construction de développement.
pub fn third_party_generated() -> bool {
    !THIRD_PARTY.starts_with(THIRD_PARTY_MARKER)
}

/// Les fichiers écrits par `install`, sous forme `(nom, contenu)` : `LICENSE`, `NOTICE`,
/// `COPYRIGHT` (avertissement), `SOURCE.txt`, `THIRD-PARTY-NOTICES.txt`. Sans le marqueur
/// ([`files_with_marker`]).
pub fn files() -> [(&'static str, String); 5] {
    [
        ("LICENSE", LICENSE.to_owned()),
        ("NOTICE", NOTICE.to_owned()),
        ("COPYRIGHT", WARNING.to_owned()),
        ("SOURCE.txt", source()),
        ("THIRD-PARTY-NOTICES.txt", THIRD_PARTY.to_owned()),
    ]
}

/// Les cinq fichiers de [`files`] puis le marqueur [`MARKER_NAME`] (écrit en dernier).
pub fn files_with_marker() -> Vec<(&'static str, String)> {
    let mut all: Vec<_> = files().into();
    all.push((MARKER_NAME, marker()));
    all
}

/// Texte complet affiché par `rmm-agent licences` : avertissement, licence, notice, code source,
/// notices tierces.
pub fn full_text() -> String {
    let separator = format!("\n{}\n\n", "=".repeat(78));
    [
        WARNING.to_owned(),
        format!("LICENSE\n\n{LICENSE}"),
        format!("NOTICE\n\n{NOTICE}"),
        source(),
        format!("THIRD-PARTY-NOTICES\n\n{THIRD_PARTY}"),
    ]
    .join(&separator)
}

/// Écrit les fichiers de [`files`] puis le marqueur dans `dir` (créé au besoin), en 0644 sous Unix,
/// de façon atomique (fichier temporaire voisin puis renommage). Idempotent : réécrire donne le même
/// résultat. Le marqueur vient en dernier : un dossier à moitié écrit reste « d'une autre version ».
pub fn write_to(dir: &Path) -> io::Result<()> {
    write_files(dir, &files_with_marker())
}

fn write_files(dir: &Path, files: &[(&'static str, String)]) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for (name, content) in files {
        write_file(&dir.join(name), content.as_bytes())?;
    }
    Ok(())
}

/// Résultat de [`refresh_installed`].
#[derive(Debug)]
pub enum Refresh {
    /// Le dossier n'existe pas : rien d'installé, rien à faire.
    Absent,
    /// Le marqueur est celui de ce binaire.
    UpToDate,
    /// Les fichiers d'une autre version ont été réécrits.
    Refreshed,
    /// Dossier sans notre marqueur (posé par un paquet .deb/.rpm) : laissé intact.
    PackageOwned,
    /// Réécriture impossible ; les anciens fichiers restent en place.
    Failed(io::Error),
}

/// Rafraîchit les fichiers installés dans `dir` après une mise à jour du binaire. Ne renvoie jamais
/// d'erreur : l'appelant journalise le résultat, et le service démarre quoi qu'il arrive.
pub fn refresh_installed(dir: &Path) -> Refresh {
    refresh_with(dir, &files_with_marker())
}

fn refresh_with(dir: &Path, files: &[(&'static str, String)]) -> Refresh {
    if !dir.is_dir() {
        return Refresh::Absent;
    }
    let current = files
        .iter()
        .find(|(name, _)| *name == MARKER_NAME)
        .map(|(_, content)| content.as_str())
        .unwrap_or_default();
    match std::fs::read_to_string(dir.join(MARKER_NAME)) {
        Ok(found) if found == current => Refresh::UpToDate,
        Ok(found) if found.starts_with(MARKER_HEADER) => match write_files(dir, files) {
            Ok(()) => Refresh::Refreshed,
            Err(error) => Refresh::Failed(error),
        },
        // Pas de marqueur (ou marqueur étranger) : le dossier appartient au gestionnaire de paquets.
        _ => Refresh::PackageOwned,
    }
}

/// Rafraîchit `dir` et journalise le résultat. Jamais fatal.
pub fn refresh_and_log(dir: &Path) {
    match refresh_installed(dir) {
        Refresh::Absent | Refresh::UpToDate => {}
        Refresh::Refreshed => {
            tracing::info!(dir = %dir.display(), version = VERSION, "licences et notices installées rafraîchies");
        }
        Refresh::PackageOwned => tracing::info!(
            dir = %dir.display(),
            "licences installées par un paquet : laissées intactes ; `rmm-agent licences` donne \
             celles du binaire en place"
        ),
        Refresh::Failed(error) => tracing::warn!(
            dir = %dir.display(), %error,
            "rafraîchissement des licences installées impossible ; `rmm-agent licences` donne \
             celles du binaire en place"
        ),
    }
}

fn write_file(path: &Path, content: &[u8]) -> io::Result<()> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temporary = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| {
        std::fs::write(&temporary, content)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Le masque de création (umask) a pu retirer des droits : on pose exactement 0644.
            std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o644))?;
        }
        std::fs::rename(&temporary, path)
    })();
    if result.is_err()
        && let Err(error) = std::fs::remove_file(&temporary)
        && error.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!(path = %temporary.display(), %error, "fichier temporaire non supprimé");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_dir(label: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or_default();
        std::env::temp_dir().join(format!(
            "rmm-licences-{label}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn la_licence_est_celle_de_la_racine_du_depot() {
        assert!(LICENSE.contains("GNU AFFERO GENERAL PUBLIC LICENSE"));
        assert!(LICENSE.contains("Version 3, 19 November 2007"));
        assert!(NOTICE.contains("Copyright (C) 2026 Aidalinfo / Pulse myIT"));
    }

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
    const REPO: &str = "https://github.com/aidalinfo/PROJET-RMM";

    fn release() -> Source {
        Source::Release {
            repository: REPO.into(),
            tag: "v0.17.8".into(),
            commit: SHA.into(),
        }
    }

    #[test]
    fn la_declaration_d_une_release_donne_tag_commit_et_archive() {
        let text = source_for(&release(), "0.17.8");
        assert!(text.contains(&format!("{REPO}/tree/v0.17.8")), "{text}");
        assert!(
            text.contains(&format!("{REPO}/archive/refs/tags/v0.17.8.tar.gz")),
            "{text}"
        );
        assert!(text.contains(&format!("Commit     : {SHA}")), "{text}");
        assert!(text.contains("docs/exploitation/binaires-agent.md"));
        assert!(text.contains("build/agent-linux/Dockerfile"));
    }

    #[test]
    fn la_declaration_hors_release_avec_depot_pointe_le_commit_exact() {
        let source = Source::Branch {
            repository: "https://example.org/fork".into(),
            commit: Some(SHA.into()),
        };
        let text = source_for(&source, "0.17.8");
        assert!(
            text.contains(&format!("https://example.org/fork/tree/{SHA}")),
            "{text}"
        );
        assert!(
            text.contains(&format!("https://example.org/fork/archive/{SHA}.tar.gz")),
            "{text}"
        );
        assert!(!text.contains("PROJET-RMM"), "{text}");
        assert!(!text.contains("/refs/tags/"), "{text}");
    }

    #[test]
    fn la_declaration_sans_depot_ne_designe_aucun_depot_amont() {
        let text = source_for(
            &Source::Unconfigured {
                commit: Some(SHA.into()),
            },
            "0.17.8",
        );
        assert!(
            text.contains("dépôt du source non configuré pour cette construction"),
            "{text}"
        );
        assert!(text.contains(SHA), "{text}");
        assert!(text.contains("rmm-agent licences"), "{text}");
        assert!(!text.contains("http"), "aucune adresse : {text}");
        assert!(!text.contains("PROJET-RMM"), "{text}");
    }

    #[test]
    fn la_declaration_sans_commit_dit_commit_inconnu() {
        let text = source_for(&Source::Unconfigured { commit: None }, "0.17.8");
        assert!(text.contains("Commit     : inconnu"), "{text}");
        let text = source_for(
            &Source::Branch {
                repository: "https://example.org/fork".into(),
                commit: None,
            },
            "0.17.8",
        );
        assert!(text.contains("Commit inconnu"), "{text}");
        assert!(text.contains("Commit     : inconnu"), "{text}");
    }

    #[test]
    fn la_construction_de_test_ne_se_replie_pas_sur_le_depot_amont() {
        // `seve test` compile sans SOURCE_REPOSITORY ni release : texte explicite, aucune adresse.
        if std::env::var_os("SOURCE_REF").is_none()
            && std::env::var_os("SOURCE_REPOSITORY").is_none()
        {
            let text = source();
            assert!(text.contains("non configuré"), "{text}");
            assert!(!text.contains("http"), "{text}");
            assert!(tag().is_none());
        }
    }

    #[test]
    fn le_marqueur_porte_version_commit_et_tag() {
        let marker = marker_for(&release(), "0.17.8");
        assert!(marker.starts_with(MARKER_HEADER));
        assert!(marker.contains("version: 0.17.8"));
        assert!(marker.contains(&format!("commit: {SHA}")));
        assert!(marker.contains("tag: v0.17.8"));
        let other = marker_for(&Source::Unconfigured { commit: None }, "0.17.8");
        assert!(other.contains("tag: non-release") && other.contains("commit: inconnu"));
    }

    #[test]
    fn l_avertissement_porte_copyright_garantie_et_licence() {
        assert!(WARNING.contains("Copyright (C) 2026 Aidalinfo / Pulse myIT"));
        assert!(WARNING.contains("SANS AUCUNE GARANTIE"));
        assert!(WARNING.contains("AGPL-3.0-only"));
    }

    #[test]
    fn le_texte_complet_assemble_toutes_les_parties() {
        let text = full_text();
        for part in [WARNING, LICENSE, NOTICE, THIRD_PARTY] {
            assert!(text.contains(part.trim()));
        }
        assert!(text.contains(&source()));
    }

    #[test]
    fn le_repli_des_notices_tierces_porte_le_marqueur() {
        // `seve test` construit sans `RMM_THIRD_PARTY_NOTICES` : texte de repli. Une construction
        // livrée (variable posée) a des notices générées et pas de marqueur.
        assert_eq!(
            third_party_generated(),
            !THIRD_PARTY.starts_with(THIRD_PARTY_MARKER)
        );
        if std::env::var_os("RMM_THIRD_PARTY_NOTICES").is_none() {
            assert!(!third_party_generated());
            assert_eq!(THIRD_PARTY.lines().next(), Some(THIRD_PARTY_MARKER));
        } else {
            assert!(third_party_generated());
        }
    }

    #[test]
    fn l_ecriture_cree_les_cinq_fichiers_et_le_marqueur_et_est_idempotente() {
        let base = unique_dir("ecriture");
        let dir = base.join("doc/rmm-agent");
        write_to(&dir).expect("écriture");
        write_to(&dir).expect("réécriture");
        for (name, content) in files() {
            let written = std::fs::read_to_string(dir.join(name)).expect("lecture");
            assert_eq!(written, content, "{name}");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(dir.join(name))
                    .expect("métadonnées")
                    .permissions()
                    .mode()
                    & 0o7777;
                assert_eq!(mode, 0o644, "{name}");
            }
        }
        let names: Vec<String> = std::fs::read_dir(&dir)
            .expect("liste")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 6, "cinq fichiers et le marqueur : {names:?}");
        assert_eq!(
            std::fs::read_to_string(dir.join(MARKER_NAME)).expect("marqueur"),
            marker()
        );
        assert_eq!(
            std::fs::read(dir.join("LICENSE")).expect("licence"),
            LICENSE.as_bytes()
        );
        std::fs::remove_dir_all(&base).expect("nettoyage");
    }

    fn stale_files(dir: &Path) {
        std::fs::create_dir_all(dir).expect("dossier");
        for (name, _) in files() {
            std::fs::write(dir.join(name), "ancienne version").expect("fichier");
        }
    }

    #[test]
    fn le_rafraichissement_reecrit_les_fichiers_quand_la_version_change() {
        let base = unique_dir("rafraichir");
        let dir = base.join("doc");
        stale_files(&dir);
        std::fs::write(
            dir.join(MARKER_NAME),
            format!("{MARKER_HEADER}\nversion: 0.0.1\ncommit: inconnu\ntag: non-release\n"),
        )
        .expect("marqueur");
        assert!(matches!(refresh_installed(&dir), Refresh::Refreshed));
        for (name, content) in files_with_marker() {
            assert_eq!(
                std::fs::read_to_string(dir.join(name)).expect("lecture"),
                content
            );
        }
        assert!(matches!(refresh_installed(&dir), Refresh::UpToDate));
        std::fs::remove_dir_all(&base).expect("nettoyage");
    }

    #[test]
    fn le_rafraichissement_laisse_intact_un_dossier_de_paquet_sans_marqueur() {
        let base = unique_dir("paquet");
        let dir = base.join("doc");
        stale_files(&dir);
        assert!(matches!(refresh_installed(&dir), Refresh::PackageOwned));
        for (name, _) in files() {
            assert_eq!(
                std::fs::read_to_string(dir.join(name)).expect("lecture"),
                "ancienne version"
            );
        }
        assert!(!dir.join(MARKER_NAME).exists());
        assert!(matches!(
            refresh_installed(&base.join("absent")),
            Refresh::Absent
        ));
        std::fs::remove_dir_all(&base).expect("nettoyage");
    }

    #[test]
    fn un_echec_d_ecriture_du_rafraichissement_n_est_pas_fatal() {
        let base = unique_dir("echec");
        let dir = base.join("doc");
        std::fs::create_dir_all(&dir).expect("dossier");
        std::fs::write(
            dir.join(MARKER_NAME),
            format!("{MARKER_HEADER}\nversion: 0.0.1\n"),
        )
        .expect("marqueur");
        // Un dossier à la place de LICENSE : le renommage atomique échoue.
        std::fs::create_dir_all(dir.join("LICENSE").join("x")).expect("obstacle");
        assert!(matches!(refresh_installed(&dir), Refresh::Failed(_)));
        // Journaliser le résultat ne panique pas et ne propage rien.
        refresh_and_log(&dir);
        let names: Vec<String> = std::fs::read_dir(&dir)
            .expect("liste")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            names.iter().all(|name| !name.ends_with(".tmp")),
            "{names:?}"
        );
        std::fs::remove_dir_all(&base).expect("nettoyage");
    }
}
