//! Configuration par variables d'environnement (E1), validée au démarrage.
//!
//! | Variable | Défaut | Rôle |
//! |---|---|---|
//! | `DATABASE_URL` | obligatoire | URL PostgreSQL (`postgres://…`) — secret, jamais journalisée |
//! | `RMM_DB_MAX_CONNECTIONS` | `10` | taille du pool (1 à 200) |
//! | `RMM_TRUSTED_PROXIES` | vide | proxys inverses de confiance, CIDR séparés par des virgules (S14) |
//! | `RMM_AUDIT_RETENTION_DAYS` | `365` | rétention de l'historique (audit, enregistrements, exécutions…), en jours (1 à 3650) (S8) |
//! | `RMM_RETENTION_DRY_RUN` | `false` | mode test des purges : ce qui serait supprimé est journalisé, rien n'est supprimé (#234) |

use std::fmt;
use std::str::FromStr;

use sqlx::postgres::PgConnectOptions;

use crate::ip::{InvalidCidr, TrustedProxies};

/// Configuration invalide. Le message nomme la variable, jamais sa valeur quand elle est secrète.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("variable {0} manquante")]
    Missing(&'static str),
    #[error("variable {name} invalide : {reason}")]
    Invalid { name: &'static str, reason: String },
}

/// Valeur secrète : `Debug` et `Display` ne l'affichent pas.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[secret masqué]")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[secret masqué]")
    }
}

/// Connexion à PostgreSQL.
#[derive(Debug, Clone)]
pub struct DatabaseConfig {
    url: Secret,
    max_connections: u32,
}

impl DatabaseConfig {
    pub fn new(url: impl Into<String>, max_connections: u32) -> Result<Self, ConfigError> {
        let url = url.into();
        let invalid = |reason: &str| ConfigError::Invalid {
            name: "DATABASE_URL",
            reason: reason.to_owned(),
        };
        if !(url.starts_with("postgres://") || url.starts_with("postgresql://")) {
            return Err(invalid("schéma postgres:// ou postgresql:// attendu"));
        }
        // L'erreur de sqlx peut citer l'URL : on ne la propage pas.
        PgConnectOptions::from_str(&url).map_err(|_| invalid("URL illisible"))?;
        if !(1..=200).contains(&max_connections) {
            return Err(ConfigError::Invalid {
                name: "RMM_DB_MAX_CONNECTIONS",
                reason: "entre 1 et 200".into(),
            });
        }
        Ok(Self {
            url: Secret::new(url),
            max_connections,
        })
    }

    pub(crate) fn url(&self) -> &Secret {
        &self.url
    }

    pub fn max_connections(&self) -> u32 {
        self.max_connections
    }
}

/// Configuration du socle serveur.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub database: DatabaseConfig,
    pub trusted_proxies: TrustedProxies,
    pub audit_retention_days: u32,
    /// Mode test des purges de conservation (`RMM_RETENTION_DRY_RUN`, issue #234).
    pub retention_dry_run: bool,
}

impl ServerConfig {
    /// Lit l'environnement du processus.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Lit la configuration à travers `lookup` (l'environnement, ou une table en test).
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let url = lookup("DATABASE_URL")
            .filter(|v| !v.trim().is_empty())
            .ok_or(ConfigError::Missing("DATABASE_URL"))?;
        let max_connections = parse_number(&lookup, "RMM_DB_MAX_CONNECTIONS", 10)?;
        let database = DatabaseConfig::new(url, max_connections)?;
        let trusted_proxies = TrustedProxies::parse(
            &lookup("RMM_TRUSTED_PROXIES").unwrap_or_default(),
        )
        .map_err(|InvalidCidr(item)| ConfigError::Invalid {
            name: "RMM_TRUSTED_PROXIES",
            reason: format!("CIDR invalide : {item:?}"),
        })?;
        let audit_retention_days = parse_number(&lookup, "RMM_AUDIT_RETENTION_DAYS", 365)?;
        if !(1..=3650).contains(&audit_retention_days) {
            return Err(ConfigError::Invalid {
                name: "RMM_AUDIT_RETENTION_DAYS",
                reason: "entre 1 et 3650".into(),
            });
        }
        let retention_dry_run = parse_bool(&lookup, "RMM_RETENTION_DRY_RUN")?;
        Ok(Self {
            database,
            trusted_proxies,
            audit_retention_days,
            retention_dry_run,
        })
    }

    /// Résumé sans secret, pour le journal de démarrage.
    pub fn log_summary(&self) {
        tracing::info!(
            db_max_connections = self.database.max_connections,
            trusted_proxies = self.trusted_proxies.networks().len(),
            audit_retention_days = self.audit_retention_days,
            retention_dry_run = self.retention_dry_run,
            "configuration chargée"
        );
    }
}

/// Booléen : `true`/`1`/`yes`/`on` ou `false`/`0`/`no`/`off` (absent ou vide : `false`).
fn parse_bool(
    lookup: &impl Fn(&str) -> Option<String>,
    name: &'static str,
) -> Result<bool, ConfigError> {
    match lookup(name)
        .map(|v| v.trim().to_ascii_lowercase())
        .as_deref()
    {
        None | Some("") | Some("false" | "0" | "no" | "off") => Ok(false),
        Some("true" | "1" | "yes" | "on") => Ok(true),
        Some(_) => Err(ConfigError::Invalid {
            name,
            reason: "true ou false attendu".into(),
        }),
    }
}

fn parse_number(
    lookup: &impl Fn(&str) -> Option<String>,
    name: &'static str,
    default: u32,
) -> Result<u32, ConfigError> {
    match lookup(name) {
        None => Ok(default),
        Some(value) if value.trim().is_empty() => Ok(default),
        Some(value) => value.trim().parse().map_err(|_| ConfigError::Invalid {
            name,
            reason: "nombre entier positif attendu".into(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn config(vars: &[(&str, &str)]) -> Result<ServerConfig, ConfigError> {
        let map: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        ServerConfig::from_lookup(|name| map.get(name).cloned())
    }

    const URL: &str = "postgres://rmm:motdepasse-tres-secret@db:5432/rmm";

    #[test]
    fn les_valeurs_par_defaut_s_appliquent() {
        let cfg = config(&[("DATABASE_URL", URL)]).expect("config");
        assert_eq!(cfg.database.max_connections(), 10);
        assert_eq!(cfg.audit_retention_days, 365);
        assert!(!cfg.retention_dry_run);
        assert!(cfg.trusted_proxies.networks().is_empty());
    }

    #[test]
    fn la_configuration_ne_montre_jamais_le_mot_de_passe() {
        let cfg = config(&[("DATABASE_URL", URL)]).expect("config");
        let shown = format!("{cfg:?}");
        assert!(!shown.contains("motdepasse-tres-secret"), "{shown}");
        assert!(shown.contains("[secret masqué]"));
        let err = config(&[("DATABASE_URL", "mysql://u:motdepasse-tres-secret@h/db")])
            .expect_err("refus");
        assert!(!err.to_string().contains("motdepasse-tres-secret"));
    }

    #[test]
    fn les_valeurs_invalides_sont_refusees_au_demarrage() {
        assert_eq!(
            config(&[]).err(),
            Some(ConfigError::Missing("DATABASE_URL"))
        );
        assert!(config(&[("DATABASE_URL", URL), ("RMM_DB_MAX_CONNECTIONS", "0")]).is_err());
        assert!(config(&[("DATABASE_URL", URL), ("RMM_DB_MAX_CONNECTIONS", "dix")]).is_err());
        assert!(config(&[("DATABASE_URL", URL), ("RMM_AUDIT_RETENTION_DAYS", "0")]).is_err());
        assert!(config(&[("DATABASE_URL", URL), ("RMM_TRUSTED_PROXIES", "10.0.0.1/8")]).is_err());
    }

    #[test]
    fn le_mode_test_des_purges_se_lit() {
        let on =
            config(&[("DATABASE_URL", URL), ("RMM_RETENTION_DRY_RUN", "true")]).expect("config");
        assert!(on.retention_dry_run);
        let off = config(&[("DATABASE_URL", URL), ("RMM_RETENTION_DRY_RUN", "0")]).expect("config");
        assert!(!off.retention_dry_run);
        assert!(
            config(&[
                ("DATABASE_URL", URL),
                ("RMM_RETENTION_DRY_RUN", "peut-être")
            ])
            .is_err()
        );
    }

    #[test]
    fn les_proxys_de_confiance_se_lisent() {
        let cfg = config(&[
            ("DATABASE_URL", URL),
            ("RMM_TRUSTED_PROXIES", "10.0.0.0/24, 2001:db8::1"),
        ])
        .expect("config");
        assert_eq!(cfg.trusted_proxies.networks().len(), 2);
    }
}
