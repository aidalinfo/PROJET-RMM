//! Skills servis par le serveur MCP (extension `io.modelcontextprotocol/skills`, SEP-2640).
//!
//! Les fichiers sont **embarqués dans le binaire** (`include_str!`) : l'image ne dépend d'aucun
//! dossier à côté. Le manifeste (empreinte `sha256:` et taille de chaque fichier) est calculé au
//! chargement sur les octets servis : il ne bouge qu'avec une modification volontaire d'un skill.
//!
//! Une URI ne se résout **que** par une recherche exacte dans le manifeste, jamais par un chemin :
//! rien hors des fichiers déclarés ne se lit, par construction.

use rmcp::model::{
    Resource, Skill, SkillFrontmatter, SkillResource, SkillResources, validate_skills,
};

/// Fichiers de chaque skill : `(nom du skill, [(chemin, contenu)])`, `SKILL.md` d'abord.
const SOURCES: &[(&str, &[(&str, &str)])] = &[(
    "rmm",
    &[("SKILL.md", include_str!("../../skills/rmm/SKILL.md"))],
)];

/// Un fichier servi : URI, contenu, type MIME et entrée du manifeste.
#[derive(Debug, Clone)]
pub(crate) struct SkillFile {
    pub uri: String,
    pub text: &'static str,
    pub mime_type: &'static str,
    pub manifest: SkillResource,
}

/// Catalogue en mémoire des skills du serveur.
#[derive(Debug, Clone)]
pub(crate) struct SkillCatalog {
    skills: Vec<Skill>,
    files: Vec<SkillFile>,
}

/// URI d'un fichier de skill.
pub(crate) fn skill_uri(skill: &str, path: &str) -> String {
    format!("skill://{skill}/{path}")
}

fn mime_type(path: &str) -> &'static str {
    match path.rsplit('.').next() {
        Some("md") => "text/markdown",
        Some("json") => "application/json",
        _ => "text/plain",
    }
}

/// Frontmatter YAML d'un `SKILL.md`, sous-ensemble lu : `clé: valeur` sur une ligne. `name` et
/// `description` sont obligatoires ; toute autre forme est refusée au chargement.
fn frontmatter(text: &str) -> Result<SkillFrontmatter, String> {
    let body = text
        .strip_prefix("---\n")
        .ok_or("SKILL.md sans frontmatter YAML")?;
    let end = body.find("\n---\n").ok_or("frontmatter non terminé")?;
    let mut name = None;
    let mut description = None;
    let mut extra = Vec::new();
    for line in body[..end].lines().filter(|line| !line.trim().is_empty()) {
        let (key, value) = line
            .split_once(':')
            .ok_or_else(|| format!("frontmatter illisible : « {line} »"))?;
        let key = key.trim();
        let value = value.trim().trim_matches('"').to_owned();
        if key.is_empty() || key.contains(char::is_whitespace) || value.is_empty() {
            return Err(format!("frontmatter illisible : « {line} »"));
        }
        match key {
            "name" => name = Some(value),
            "description" => description = Some(value),
            _ => extra.push((key.to_owned(), value)),
        }
    }
    let (Some(name), Some(description)) = (name, description) else {
        return Err("frontmatter : `name` et `description` obligatoires".to_owned());
    };
    Ok(extra.into_iter().fold(
        SkillFrontmatter::new(name, description),
        |fm, (key, value)| fm.with_field(key, value),
    ))
}

impl SkillCatalog {
    /// Catalogue des skills embarqués dans le binaire.
    pub(crate) fn embedded() -> Result<Self, String> {
        Self::from_sources(SOURCES)
    }

    fn from_sources(sources: &[(&str, &[(&'static str, &'static str)])]) -> Result<Self, String> {
        let mut skills = Vec::new();
        let mut files = Vec::new();
        for (name, sources) in sources {
            let Some((_, main)) = sources.iter().find(|(path, _)| *path == "SKILL.md") else {
                return Err(format!("{name} : SKILL.md manquant"));
            };
            let frontmatter = frontmatter(main)?;
            if frontmatter.name != *name {
                return Err(format!(
                    "{name} : le frontmatter s'appelle « {} »",
                    frontmatter.name
                ));
            }
            // SKILL.md d'abord, puis les fichiers d'appui dans l'ordre de la source.
            let ordered = sources
                .iter()
                .filter(|(path, _)| *path == "SKILL.md")
                .chain(sources.iter().filter(|(path, _)| *path != "SKILL.md"));
            let mut manifest = Vec::new();
            for &(path, text) in ordered {
                let uri = skill_uri(name, path);
                let entry = SkillResource::from_bytes(uri.clone(), text.as_bytes());
                manifest.push(entry.clone());
                files.push(SkillFile {
                    uri,
                    text,
                    mime_type: mime_type(path),
                    manifest: entry,
                });
            }
            skills.push(Skill::new(
                skill_uri(name, "SKILL.md"),
                frontmatter,
                SkillResources::Files(manifest),
            ));
        }
        validate_skills(&skills).map_err(|error| error.to_string())?;
        Ok(Self { skills, files })
    }

    /// Skills servis (`skills/list`).
    pub(crate) fn skills(&self) -> &[Skill] {
        &self.skills
    }

    /// Skill dont le `SKILL.md` est à `uri` (`skills/get`).
    pub(crate) fn skill(&self, uri: &str) -> Option<&Skill> {
        self.skills.iter().find(|skill| skill.uri == uri)
    }

    /// Fichier servi à `uri`, par recherche exacte (`resources/read`, `skill_read`).
    pub(crate) fn file(&self, uri: &str) -> Option<&SkillFile> {
        self.files.iter().find(|file| file.uri == uri)
    }

    /// Tous les fichiers servis.
    pub(crate) fn files(&self) -> &[SkillFile] {
        &self.files
    }

    /// Fichiers servis, en ressources (`resources/list`).
    pub(crate) fn resources(&self) -> Vec<Resource> {
        self.files
            .iter()
            .map(|file| {
                let name = file.uri.trim_start_matches("skill://").to_owned();
                Resource::new(file.uri.clone(), name)
                    .with_mime_type(file.mime_type)
                    .with_size(file.manifest.size)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_skill_embarque_est_valide_et_son_manifeste_exact() {
        let catalog = SkillCatalog::embedded().expect("skill embarqué valide");
        assert_eq!(catalog.skills().len(), 1);
        let skill = catalog.skill("skill://rmm/SKILL.md").expect("skill rmm");
        assert_eq!(skill.name(), "rmm");
        assert!(skill.validate().is_ok());
        let file = catalog
            .file("skill://rmm/SKILL.md")
            .expect("SKILL.md servi");
        file.manifest
            .verify(file.text.as_bytes())
            .expect("empreinte et taille du manifeste");
        assert!(file.manifest.digest.starts_with("sha256:"));
        assert_eq!(file.mime_type, "text/markdown");
        let SkillResources::Files(manifest) = &skill.resources else {
            panic!("manifeste attendu");
        };
        assert_eq!(manifest, std::slice::from_ref(&file.manifest));
        assert_eq!(catalog.resources().len(), 1);
    }

    #[test]
    fn une_uri_ne_se_resout_que_par_recherche_exacte() {
        let catalog = SkillCatalog::embedded().expect("catalogue");
        for uri in [
            "skill://rmm/../rmm/SKILL.md",
            "skill://rmm/skill.md",
            "skill://rmm/",
            "skill://autre/SKILL.md",
            "file:///etc/passwd",
        ] {
            assert!(catalog.file(uri).is_none(), "{uri}");
        }
        assert!(catalog.skill("skill://rmm/README.md").is_none());
    }

    #[test]
    fn un_frontmatter_incomplet_ou_mal_nomme_est_refuse() {
        assert!(frontmatter("pas de frontmatter").is_err());
        assert!(frontmatter("---\nname: rmm\n---\n").is_err());
        assert!(frontmatter("---\nname rmm\ndescription: x\n---\n").is_err());
        let fm = frontmatter("---\nname: x\ndescription: \"d\"\nlicense: AGPL\n---\ncorps")
            .expect("frontmatter");
        assert_eq!((fm.name.as_str(), fm.description.as_str()), ("x", "d"));
        assert_eq!(
            fm.extra.get("license"),
            Some(&serde_json::Value::from("AGPL"))
        );
        let wrong: &[(&str, &[(&str, &str)])] = &[(
            "rmm",
            &[("SKILL.md", "---\nname: autre\ndescription: d\n---\n")],
        )];
        assert!(SkillCatalog::from_sources(wrong).is_err());
    }
}
