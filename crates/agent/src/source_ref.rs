//! Décision « quel code source correspond à ce binaire ? » (issue #257, AGPL-3.0 §6).
//!
//! Fonction pure, partagée entre `build.rs` (qui l'appelle à la compilation, d'après les variables
//! d'environnement `GIT_COMMIT`, `SOURCE_REF`, `SOURCE_REPOSITORY`) et la bibliothèque (qui la
//! teste). Ce fichier n'a AUCUNE dépendance : `build.rs` l'inclut par `#[path]`.
//!
//! Contrat des variables :
//! - `GIT_COMMIT` : SHA du commit construit, 40 caractères hexadécimaux (facultatif hors release).
//! - `SOURCE_REF` : référence construite, par exemple `refs/tags/v0.17.8` ou `refs/heads/main`.
//! - `SOURCE_REPOSITORY` : URL https effective du dépôt (facultative ; sans elle, hors release,
//!   le dépôt n'est PAS déduit : jamais de repli silencieux vers le dépôt amont).
//!
//! Une construction est « release » quand `SOURCE_REF` commence par `refs/tags/v` : le tag doit alors
//! valoir `v<version>` et le commit être un SHA complet, sinon la compilation échoue.
#![allow(dead_code)]

/// Préfixe de `SOURCE_REF` d'une construction de release.
pub const RELEASE_REF_PREFIX: &str = "refs/tags/v";

/// Entrées de la décision (valeurs brutes des variables d'environnement).
#[derive(Debug, Clone, Copy)]
pub struct Inputs<'a> {
    /// `GIT_COMMIT`.
    pub commit: Option<&'a str>,
    /// `SOURCE_REF`.
    pub source_ref: Option<&'a str>,
    /// `SOURCE_REPOSITORY`.
    pub source_repository: Option<&'a str>,
    /// `CARGO_PKG_VERSION`.
    pub version: &'a str,
    /// `CARGO_PKG_REPOSITORY` (champ `repository` du workspace).
    pub package_repository: &'a str,
}

/// Source correspondant à une construction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// Construction de release : tag `v<version>` et commit exact.
    Release {
        repository: String,
        tag: String,
        commit: String,
    },
    /// Hors release, dépôt connu : arborescence et archive au commit exact (s'il est connu).
    Branch {
        repository: String,
        commit: Option<String>,
    },
    /// Hors release, dépôt non configuré : aucune adresse, éventuellement le commit exact.
    Unconfigured { commit: Option<String> },
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

/// SHA hexadécimal complet (40 caractères), mis en minuscules.
fn parse_commit(raw: &str) -> Result<String, String> {
    if raw.len() == 40 && raw.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(raw.to_ascii_lowercase())
    } else {
        Err(format!(
            "GIT_COMMIT doit être un SHA hexadécimal de 40 caractères, reçu « {raw} »"
        ))
    }
}

/// Dépôt : https uniquement, sans espace, guillemet ni caractère de contrôle ; barre finale retirée.
pub fn parse_repository(raw: &str) -> Result<String, String> {
    let url = raw.trim().trim_end_matches('/');
    let host = url.strip_prefix("https://").unwrap_or("");
    let invalid = host.is_empty()
        || url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '`' | '\\'));
    if invalid {
        return Err(format!(
            "SOURCE_REPOSITORY doit être une URL https sans espace ni guillemet, reçu « {raw} »"
        ));
    }
    Ok(url.to_owned())
}

/// Décide du source de la construction. Erreur = la compilation doit échouer.
pub fn decide(inputs: &Inputs<'_>) -> Result<Source, String> {
    let commit = non_empty(inputs.commit);
    let source_ref = non_empty(inputs.source_ref);
    let source_repository = non_empty(inputs.source_repository);

    if let Some(tag) = source_ref.and_then(|r| r.strip_prefix("refs/tags/"))
        && tag.starts_with('v')
    {
        let expected = format!("v{}", inputs.version);
        if tag != expected {
            return Err(format!(
                "construction de release : le tag « {tag} » (SOURCE_REF) ne correspond pas à la \
                 version {} du binaire (attendu « {expected} »)",
                inputs.version
            ));
        }
        let commit = commit
            .ok_or_else(|| {
                "construction de release : GIT_COMMIT (SHA du commit construit) est absent"
                    .to_owned()
            })
            .and_then(parse_commit)?;
        // Un fork qui construit son propre tag renseigne SOURCE_REPOSITORY ; à défaut, le dépôt
        // déclaré par le workspace.
        let repository = match source_repository {
            Some(raw) => parse_repository(raw)?,
            None => parse_repository(inputs.package_repository).map_err(|_| {
                "construction de release : le champ repository du workspace n'est pas une URL https"
                    .to_owned()
            })?,
        };
        return Ok(Source::Release {
            repository,
            tag: tag.to_owned(),
            commit,
        });
    }

    let commit = commit.map(parse_commit).transpose()?;
    match source_repository {
        Some(raw) => Ok(Source::Branch {
            repository: parse_repository(raw)?,
            commit,
        }),
        None => Ok(Source::Unconfigured { commit }),
    }
}

impl Source {
    /// Nature de la construction : `release`, `branch` ou `unconfigured`.
    pub fn kind(&self) -> &'static str {
        match self {
            Source::Release { .. } => "release",
            Source::Branch { .. } => "branch",
            Source::Unconfigured { .. } => "unconfigured",
        }
    }

    /// Reconstruit une source depuis les quatre champs sérialisés par `build.rs` (chaînes vides =
    /// absent). Une nature inconnue donne « non configuré ».
    pub fn from_parts(kind: &str, repository: &str, tag: &str, commit: &str) -> Source {
        let commit = (!commit.is_empty()).then(|| commit.to_owned());
        match (kind, commit) {
            ("release", Some(commit)) => Source::Release {
                repository: repository.to_owned(),
                tag: tag.to_owned(),
                commit,
            },
            ("branch", commit) => Source::Branch {
                repository: repository.to_owned(),
                commit,
            },
            (_, commit) => Source::Unconfigured { commit },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
    const REPO: &str = "https://github.com/aidalinfo/PROJET-RMM";

    fn inputs<'a>(
        commit: Option<&'a str>,
        source_ref: Option<&'a str>,
        source_repository: Option<&'a str>,
    ) -> Inputs<'a> {
        Inputs {
            commit,
            source_ref,
            source_repository,
            version: "0.17.8",
            package_repository: REPO,
        }
    }

    /// Message d'échec de la décision (le test échoue si elle réussit).
    fn failure(inputs: &Inputs<'_>) -> String {
        decide(inputs).expect_err("la décision devait échouer")
    }

    #[test]
    fn release_valide() {
        let source = decide(&inputs(Some(SHA), Some("refs/tags/v0.17.8"), None)).expect("release");
        assert_eq!(
            source,
            Source::Release {
                repository: REPO.into(),
                tag: "v0.17.8".into(),
                commit: SHA.into()
            }
        );
        assert_eq!(source.kind(), "release");
    }

    #[test]
    fn release_d_un_fork_utilise_son_depot() {
        let source = decide(&inputs(
            Some(SHA),
            Some("refs/tags/v0.17.8"),
            Some("https://example.org/fork/"),
        ))
        .expect("release");
        assert_eq!(
            source,
            Source::Release {
                repository: "https://example.org/fork".into(),
                tag: "v0.17.8".into(),
                commit: SHA.into()
            }
        );
    }

    #[test]
    fn release_avec_tag_different_de_la_version_echoue() {
        let error = failure(&inputs(Some(SHA), Some("refs/tags/v0.17.9"), None));
        assert!(
            error.contains("v0.17.9") && error.contains("v0.17.8"),
            "{error}"
        );
    }

    #[test]
    fn release_sans_sha_ou_avec_sha_invalide_echoue() {
        let absent = failure(&inputs(None, Some("refs/tags/v0.17.8"), None));
        assert!(absent.contains("GIT_COMMIT"), "{absent}");
        let court = failure(&inputs(Some("abc123"), Some("refs/tags/v0.17.8"), None));
        assert!(court.contains("40"), "{court}");
        let non_hexa = "z".repeat(40);
        assert!(decide(&inputs(Some(&non_hexa), Some("refs/tags/v0.17.8"), None)).is_err());
    }

    #[test]
    fn hors_release_avec_depot() {
        let source = decide(&inputs(
            Some(SHA),
            Some("refs/heads/main"),
            Some("https://example.org/fork"),
        ))
        .expect("branche");
        assert_eq!(
            source,
            Source::Branch {
                repository: "https://example.org/fork".into(),
                commit: Some(SHA.into())
            }
        );
    }

    #[test]
    fn hors_release_sans_depot_ne_se_replie_pas_sur_l_amont() {
        let source = decide(&inputs(Some(SHA), Some("refs/heads/main"), None)).expect("branche");
        assert_eq!(
            source,
            Source::Unconfigured {
                commit: Some(SHA.into())
            }
        );
        // Un tag qui ne commence pas par « v » n'est pas une release non plus.
        assert!(matches!(
            decide(&inputs(Some(SHA), Some("refs/tags/test"), None)),
            Ok(Source::Unconfigured { .. })
        ));
    }

    #[test]
    fn commit_inconnu_n_empeche_pas_la_construction_locale() {
        assert_eq!(
            decide(&inputs(None, None, None)).expect("local"),
            Source::Unconfigured { commit: None }
        );
        assert_eq!(
            decide(&inputs(Some("  "), None, Some(REPO))).expect("dépôt seul"),
            Source::Branch {
                repository: REPO.into(),
                commit: None
            }
        );
    }

    #[test]
    fn depot_invalide_echoue() {
        for bad in [
            "http://example.org/x",
            "git@github.com:a/b.git",
            "https://exa mple.org/x",
            "https://example.org/\"x",
            "https://",
            "ftp://example.org/x",
        ] {
            let error = failure(&inputs(Some(SHA), None, Some(bad)));
            assert!(error.contains("SOURCE_REPOSITORY"), "{bad} : {error}");
        }
    }

    #[test]
    fn les_parties_serialisees_redonnent_la_source() {
        for source in [
            Source::Release {
                repository: REPO.into(),
                tag: "v1.0.0".into(),
                commit: SHA.into(),
            },
            Source::Branch {
                repository: REPO.into(),
                commit: None,
            },
            Source::Unconfigured {
                commit: Some(SHA.into()),
            },
            Source::Unconfigured { commit: None },
        ] {
            let (repository, tag, commit) = match &source {
                Source::Release {
                    repository,
                    tag,
                    commit,
                } => (repository.as_str(), tag.as_str(), commit.as_str()),
                Source::Branch { repository, commit } => {
                    (repository.as_str(), "", commit.as_deref().unwrap_or(""))
                }
                Source::Unconfigured { commit } => ("", "", commit.as_deref().unwrap_or("")),
            };
            assert_eq!(
                Source::from_parts(source.kind(), repository, tag, commit),
                source
            );
        }
    }
}
