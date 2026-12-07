//! Bibliothèque de scripts réutilisables (lot 2).

use rmm_protocol::command::{MAX_PARAMETERS, Shell, check_parameter_name, check_parameter_value};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::audit::AuditEvent;
use crate::db::Database;
use crate::error::{Error, Result};
use crate::ids::ScriptId;
use crate::page::{Page, PageRequest};
use crate::repo::commands::JobParameter;
use crate::repo::{clean_name, parse_shell, shell_str};
use crate::scope::OrgScope;

/// Taille maximale d'un script (corps), en octets.
pub const MAX_SCRIPT_BYTES: usize = 256 * 1024;
/// Longueur maximale de la description d'un paramètre, en caractères.
pub const MAX_PARAMETER_DESCRIPTION_CHARS: usize = 500;

/// Paramètre déclaré par un script de la bibliothèque (#97, ADR 0029) : variable d'environnement
/// que le script lit (`$NOM`, `$env:NOM`, `%NOM%`), avec sa valeur par défaut. Un paramètre
/// **secret** (clé Wi-Fi, jeton) n'a pas de valeur par défaut, sa valeur est saisie à chaque
/// lancement et n'est jamais conservée ni journalisée.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParameterSpec {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Valeur prise quand le lancement n'en donne pas ; sans elle, le paramètre est obligatoire.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    #[serde(default)]
    pub secret: bool,
}

/// Vérifie les paramètres déclarés d'un script : nombre, noms (réservés, doublons sans tenir compte
/// de la casse), description, valeur par défaut (absente pour un secret).
pub fn check_parameter_specs(specs: &[ParameterSpec]) -> Result<()> {
    if specs.len() > MAX_PARAMETERS {
        return Err(Error::Invalid(format!(
            "au plus {MAX_PARAMETERS} paramètres par script"
        )));
    }
    let mut seen = std::collections::HashSet::new();
    for spec in specs {
        check_parameter_name(&spec.name).map_err(|error| Error::Invalid(error.to_string()))?;
        if !seen.insert(spec.name.to_ascii_uppercase()) {
            return Err(Error::Invalid(format!(
                "paramètre « {} » déclaré deux fois (la casse ne compte pas)",
                spec.name
            )));
        }
        if spec.description.chars().count() > MAX_PARAMETER_DESCRIPTION_CHARS {
            return Err(Error::Invalid(format!(
                "description du paramètre « {} » : au plus {MAX_PARAMETER_DESCRIPTION_CHARS} \
                 caractères",
                spec.name
            )));
        }
        match (&spec.default, spec.secret) {
            (Some(_), true) => {
                return Err(Error::Invalid(format!(
                    "le paramètre secret « {} » n'a pas de valeur par défaut : elle serait \
                     conservée en clair",
                    spec.name
                )));
            }
            (Some(default), false) => check_parameter_value(&spec.name, default)
                .map_err(|error| Error::Invalid(error.to_string()))?,
            (None, _) => {}
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    pub id: ScriptId,
    pub name: String,
    pub description: String,
    pub shell: Shell,
    pub body: String,
    pub parameters: Vec<ParameterSpec>,
    pub created_by: String,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone)]
pub struct NewScript {
    pub name: String,
    pub description: String,
    pub shell: Shell,
    pub body: String,
    pub parameters: Vec<ParameterSpec>,
}

/// Modification : seuls les champs renseignés changent.
#[derive(Debug, Clone, Default)]
pub struct ScriptUpdate {
    pub name: Option<String>,
    pub description: Option<String>,
    pub shell: Option<Shell>,
    pub body: Option<String>,
    /// Remplace **toute** la liste des paramètres déclarés.
    pub parameters: Option<Vec<ParameterSpec>>,
}

#[derive(sqlx::FromRow)]
struct ScriptRow {
    id: Uuid,
    name: String,
    description: String,
    shell: String,
    body: String,
    parameters: sqlx::types::Json<Vec<ParameterSpec>>,
    created_by: String,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl TryFrom<ScriptRow> for Script {
    type Error = Error;

    fn try_from(row: ScriptRow) -> Result<Self> {
        Ok(Self {
            id: ScriptId(row.id),
            name: row.name,
            description: row.description,
            shell: parse_shell(&row.shell)?,
            body: row.body,
            parameters: row.parameters.0,
            created_by: row.created_by,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

const COLUMNS: &str =
    "id, name, description, shell, body, parameters, created_by, created_at, updated_at";

/// Noms des paramètres déclarés, pour l'audit (jamais de valeur).
fn parameter_names(specs: &[ParameterSpec]) -> Vec<&str> {
    specs.iter().map(|spec| spec.name.as_str()).collect()
}

/// Paramètres d'un passage **planifié** du script (#98) : leurs valeurs par défaut, toutes non
/// secrètes. Un secret ne peut pas être conservé jusqu'au passage, et personne n'est là pour saisir un
/// paramètre obligatoire : un tel script ne se planifie pas (le motif est rendu).
pub fn scheduled_parameters(
    specs: &[ParameterSpec],
) -> std::result::Result<Vec<JobParameter>, &'static str> {
    if specs.iter().any(|spec| spec.secret) {
        return Err(
            "script à paramètre secret : sa valeur ne peut pas être conservée jusqu'au passage",
        );
    }
    specs
        .iter()
        .map(|spec| {
            spec.default
                .clone()
                .map(|value| JobParameter {
                    name: spec.name.clone(),
                    value: Some(value),
                    secret: false,
                })
                .ok_or("script à paramètre obligatoire sans valeur par défaut")
        })
        .collect()
}

pub(crate) fn check_script_body(body: &str) -> Result<()> {
    if body.trim().is_empty() || body.len() > MAX_SCRIPT_BYTES {
        return Err(Error::Invalid(format!(
            "script : non vide et au plus {MAX_SCRIPT_BYTES} octets"
        )));
    }
    Ok(())
}

pub(crate) fn body_digest(body: &str) -> String {
    let digest = Sha256::digest(body.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

impl Database {
    pub async fn create_script(&self, scope: &OrgScope, script: NewScript) -> Result<Script> {
        let name = clean_name("nom du script", &script.name)?;
        check_script_body(&script.body)?;
        check_parameter_specs(&script.parameters)?;
        let mut tx = self.begin_write(scope).await?;
        let row: ScriptRow = sqlx::query_as(&format!(
            "INSERT INTO rmm.scripts (id, organization_id, name, description, shell, body, \
             parameters, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING {COLUMNS}"
        ))
        .bind(ScriptId::new_random().0)
        .bind(scope.org_id().as_str())
        .bind(&name)
        .bind(&script.description)
        .bind(shell_str(script.shell))
        .bind(&script.body)
        .bind(sqlx::types::Json(&script.parameters))
        .bind(scope.actor().id())
        .fetch_one(tx.conn())
        .await?;
        let created = Script::try_from(row)?;
        tx.commit(
            AuditEvent::new("script.create")
                .target("script", created.id)
                .details(json!({
                    "name": name,
                    "sha256": body_digest(&script.body),
                    "parameters": parameter_names(&created.parameters),
                })),
        )
        .await?;
        Ok(created)
    }

    pub async fn get_script(&self, scope: &OrgScope, id: ScriptId) -> Result<Script> {
        let row: ScriptRow = sqlx::query_as(&format!(
            "SELECT {COLUMNS} FROM rmm.scripts WHERE organization_id = $1 AND id = $2"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(self.pool())
        .await?
        .ok_or(Error::NotFound)?;
        row.try_into()
    }

    pub async fn list_scripts(&self, scope: &OrgScope, page: PageRequest) -> Result<Page<Script>> {
        let rows: Vec<ScriptRow> = sqlx::query_as(&format!(
            "SELECT {COLUMNS} FROM rmm.scripts WHERE organization_id = $1 \
             ORDER BY lower(name), id LIMIT $2 OFFSET $3"
        ))
        .bind(scope.org_id().as_str())
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .fetch_all(self.pool())
        .await?;
        let scripts = rows
            .into_iter()
            .map(Script::try_from)
            .collect::<Result<Vec<_>>>()?;
        Ok(page.into_page(scripts))
    }

    pub async fn update_script(
        &self,
        scope: &OrgScope,
        id: ScriptId,
        update: ScriptUpdate,
    ) -> Result<Script> {
        let name = update
            .name
            .as_deref()
            .map(|n| clean_name("nom du script", n))
            .transpose()?;
        if let Some(body) = &update.body {
            check_script_body(body)?;
        }
        if let Some(parameters) = &update.parameters {
            check_parameter_specs(parameters)?;
        }
        let mut tx = self.begin_write(scope).await?;
        let row: ScriptRow = sqlx::query_as(&format!(
            "UPDATE rmm.scripts SET name = coalesce($3, name), \
             description = coalesce($4, description), shell = coalesce($5, shell), \
             body = coalesce($6, body), parameters = coalesce($7, parameters), \
             updated_at = now() \
             WHERE organization_id = $1 AND id = $2 RETURNING {COLUMNS}"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .bind(name.as_deref())
        .bind(update.description.as_deref())
        .bind(update.shell.map(shell_str))
        .bind(update.body.as_deref())
        .bind(update.parameters.as_ref().map(sqlx::types::Json))
        .fetch_optional(tx.conn())
        .await?
        .ok_or(Error::NotFound)?;
        let script = Script::try_from(row)?;
        tx.commit(
            AuditEvent::new("script.update")
                .target("script", id)
                .details(json!({
                    "name": script.name,
                    "sha256": body_digest(&script.body),
                    "parameters": parameter_names(&script.parameters),
                })),
        )
        .await?;
        Ok(script)
    }

    pub async fn delete_script(&self, scope: &OrgScope, id: ScriptId) -> Result<()> {
        let mut tx = self.begin_write(scope).await?;
        let done = sqlx::query("DELETE FROM rmm.scripts WHERE organization_id = $1 AND id = $2")
            .bind(scope.org_id().as_str())
            .bind(id.0)
            .execute(tx.conn())
            .await?;
        if done.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        tx.commit(AuditEvent::new("script.delete").target("script", id))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str, default: Option<&str>, secret: bool) -> ParameterSpec {
        ParameterSpec {
            name: name.into(),
            description: String::new(),
            default: default.map(Into::into),
            secret,
        }
    }

    #[test]
    fn les_parametres_declares_sont_verifies() {
        assert!(check_parameter_specs(&[]).is_ok());
        assert!(
            check_parameter_specs(&[
                spec("DRY_RUN", Some("1"), false),
                spec("RESEAU", None, false),
                spec("WIFI_KEY", None, true),
            ])
            .is_ok()
        );
        for bad in [
            vec![spec("WIFI_KEY", Some("clair"), true)],
            vec![spec("A", None, false), spec("a", None, false)],
            vec![spec("PATH", None, false)],
            vec![spec("1A", None, false)],
            vec![spec("A", Some("x\0y"), false)],
            vec![ParameterSpec {
                description: "x".repeat(MAX_PARAMETER_DESCRIPTION_CHARS + 1),
                ..spec("A", None, false)
            }],
        ] {
            assert!(
                matches!(check_parameter_specs(&bad), Err(Error::Invalid(_))),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn seul_un_script_sans_secret_ni_obligatoire_se_planifie() {
        assert_eq!(scheduled_parameters(&[]), Ok(Vec::new()));
        assert_eq!(
            scheduled_parameters(&[spec("DRY_RUN", Some("1"), false)]),
            Ok(vec![JobParameter {
                name: "DRY_RUN".into(),
                value: Some("1".into()),
                secret: false,
            }])
        );
        assert!(scheduled_parameters(&[spec("WIFI_KEY", None, true)]).is_err());
        assert!(scheduled_parameters(&[spec("CIBLE", None, false)]).is_err());
    }

    #[test]
    fn un_parametre_secret_se_lit_sans_valeur_par_defaut() {
        let json = serde_json::to_value(spec("WIFI_KEY", None, true)).expect("json");
        assert_eq!(
            json,
            json!({"name": "WIFI_KEY", "description": "", "secret": true})
        );
        let lu: ParameterSpec =
            serde_json::from_value(json!({"name": "DRY_RUN"})).expect("lecture");
        assert_eq!(lu, spec("DRY_RUN", None, false));
    }
}
