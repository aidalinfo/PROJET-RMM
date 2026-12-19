//! Notices des composants tiers embarquées dans le binaire (issue #257, AGPL-3.0 §4 et §5).
//!
//! La chaîne de construction des binaires (`build/agent-*`) génère le fichier des notices tierces
//! (licences des crates liées au binaire) et en donne le chemin, **absolu** de préférence (ce script
//! s'exécute dans le répertoire du crate), par la variable d'environnement `RMM_THIRD_PARTY_NOTICES`.
//! Ce script le copie dans `$OUT_DIR/THIRD-PARTY-NOTICES.txt`, que `src/licences.rs` inclut par
//! `include_str!`.
//!
//! Sans la variable (construction de développement, `seve test`), un texte de repli est écrit : il
//! commence par la ligne marqueur [`MARKER`], que `licences::third_party_generated()` reconnaît pour
//! signaler un binaire dont les notices n'ont pas été générées. Si la variable est posée mais que le
//! fichier est illisible ou vide, la construction ÉCHOUE : jamais de binaire livré sans ses notices
//! par une erreur silencieuse.

use std::env;
use std::fs;
use std::path::PathBuf;

// Décision du code source correspondant : même fichier que la bibliothèque (testé là-bas).
#[path = "src/source_ref.rs"]
mod source_ref;

/// Première ligne du texte de repli.
const MARKER: &str = "NOTICES-TIERCES-NON-GENEREES";

const FILE_NAME: &str = "THIRD-PARTY-NOTICES.txt";
const ENV_NAME: &str = "RMM_THIRD_PARTY_NOTICES";

/// Lit les variables `GIT_COMMIT`, `SOURCE_REF`, `SOURCE_REPOSITORY`, décide du source (échec de la
/// compilation si une release est incohérente) et le transmet à la bibliothèque (`RMM_SOURCE_*`).
fn emit_source() -> Result<(), String> {
    for name in ["GIT_COMMIT", "SOURCE_REF", "SOURCE_REPOSITORY"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let read = |name: &str| env::var(name).ok();
    let (commit, source_ref, repository) = (
        read("GIT_COMMIT"),
        read("SOURCE_REF"),
        read("SOURCE_REPOSITORY"),
    );
    let version = env::var("CARGO_PKG_VERSION").map_err(|error| error.to_string())?;
    let package_repository = env::var("CARGO_PKG_REPOSITORY").unwrap_or_default();
    let source = source_ref::decide(&source_ref::Inputs {
        commit: commit.as_deref(),
        source_ref: source_ref.as_deref(),
        source_repository: repository.as_deref(),
        version: &version,
        package_repository: &package_repository,
    })?;
    let (repository, tag, commit) = match &source {
        source_ref::Source::Release {
            repository,
            tag,
            commit,
        } => (repository.as_str(), tag.as_str(), commit.as_str()),
        source_ref::Source::Branch { repository, commit } => {
            (repository.as_str(), "", commit.as_deref().unwrap_or(""))
        }
        source_ref::Source::Unconfigured { commit } => ("", "", commit.as_deref().unwrap_or("")),
    };
    println!("cargo:rustc-env=RMM_SOURCE_KIND={}", source.kind());
    println!("cargo:rustc-env=RMM_SOURCE_REPO={repository}");
    println!("cargo:rustc-env=RMM_SOURCE_TAG={tag}");
    println!("cargo:rustc-env=RMM_SOURCE_COMMIT={commit}");
    Ok(())
}

fn main() -> Result<(), String> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/source_ref.rs");
    emit_source()?;
    println!("cargo:rerun-if-env-changed={ENV_NAME}");
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").ok_or("OUT_DIR absent")?);
    let target = out_dir.join(FILE_NAME);

    let text = match env::var_os(ENV_NAME) {
        Some(path) if !path.is_empty() => {
            let path = PathBuf::from(path);
            println!("cargo:rerun-if-changed={}", path.display());
            let text = fs::read_to_string(&path).map_err(|error| {
                format!(
                    "{ENV_NAME} : lecture de {} impossible : {error}",
                    path.display()
                )
            })?;
            if text.trim().is_empty() {
                return Err(format!("{ENV_NAME} : {} est vide", path.display()));
            }
            if text.starts_with(MARKER) {
                return Err(format!(
                    "{ENV_NAME} : {} commence par le marqueur {MARKER}",
                    path.display()
                ));
            }
            text
        }
        _ => format!(
            "{MARKER}\n\
             Les notices des composants tiers n'ont pas été générées pour cette construction\n\
             (construction de développement : variable {ENV_NAME} absente). Les binaires livrés\n\
             par la chaîne de construction (build/agent-*) les embarquent ; la liste des composants et\n\
             de leurs licences se déduit de Cargo.lock, dans le dépôt, au tag de la version.\n"
        ),
    };
    fs::write(&target, text)
        .map_err(|error| format!("écriture de {} impossible : {error}", target.display()))
}
