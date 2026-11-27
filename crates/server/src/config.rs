//! Configuration de l'instance par variables d'environnement (E1), validée au démarrage.
//!
//! | Variable | Défaut | Rôle |
//! |---|---|---|
//! | `DATABASE_URL`, `RMM_DB_MAX_CONNECTIONS`, `RMM_TRUSTED_PROXIES`, `RMM_AUDIT_RETENTION_DAYS` | — | socle (`rmm-server-core`) |
//! | `RMM_AGENT_LISTEN` | `0.0.0.0:8443` | écouteur agents (TLS 1.3, ouvert à toute IP) |
//! | `RMM_OPERATOR_LISTEN` | `0.0.0.0:8080` | écouteur opérateur (sondes, console ; derrière le proxy inverse) |
//! | `RMM_DATA_DIR` | `/var/lib/rmm-server` | matériel cryptographique du serveur |
//! | `RMM_AGENT_TLS_CERT`, `RMM_AGENT_TLS_KEY` | vides | certificat fourni (PEM) ; sinon généré |
//! | `RMM_AGENT_TLS_HOSTNAMES` | `localhost` | noms du certificat généré, séparés par des virgules |
//! | `RMM_AGENT_HEARTBEAT_SECS` | `30` | intervalle des `Ping` aux agents |
//! | `RMM_AGENT_HANDSHAKE_TIMEOUT_SECS` | `15` | délai maximal d'une poignée de main |
//! | `RMM_AGENT_MAX_CONCURRENT_HANDSHAKES` | `32` | poignées de main menées en parallèle |
//! | `RMM_LOG` | `info` | niveau des journaux (syntaxe `EnvFilter`) |
//! | `RMM_CONSOLE_JWKS_URL` | vide | JWKS de la console (`https://<console>/api/auth/jwks`) ; vide : API de la console non montée |
//! | `RMM_JWT_ISSUER` | obligatoire avec le JWKS | `iss` attendu, égal au `jwt.issuer` de la console |
//! | `RMM_JWT_AUDIENCE` | `rmm-server` | `aud` attendu, égal au `jwt.audience` de la console |
//! | `RMM_AGENT_PUBLIC_URL` | vide | URL du plan agent donnée à l'installation (ex. `wss://agents.exemple.fr`) |
//! | `RMM_RELAY_LISTEN` | `0.0.0.0:8444` | écouteur de la jambe agent du relais (plan agent : TLS 1.3, même certificat, ouvert à toute IP) |
//! | `RMM_RELAY_PUBLIC_URL` | déduite | URL de cet écouteur vue des agents (ex. `wss://agents.exemple.fr:8444/relay`) ; à défaut, l'hôte de `RMM_AGENT_PUBLIC_URL` avec le port de `RMM_RELAY_LISTEN` |
//! | `RMM_PACKAGES_LISTEN` | `0.0.0.0:8445` | écouteur du dépôt des binaires (plan agent : TLS 1.3, même certificat, ouvert à toute IP) |
//! | `RMM_PACKAGES_PUBLIC_URL` | déduite | URL de cet écouteur vue des agents (ex. `https://agents.exemple.fr:8445`) ; à défaut, l'hôte de `RMM_AGENT_PUBLIC_URL` avec le port de `RMM_PACKAGES_LISTEN` |
//! | `RMM_PACKAGES_DIR` | `RMM_DATA_DIR/packages` | fichiers des paquets (hors base, adressés par SHA-256) |
//! | `RMM_PACKAGES_MAX_BYTES` | `4294967296` | taille maximale d'un fichier de paquet |
//! | `RMM_PACKAGES_QUOTA_BYTES` | `53687091200` | quota du dépôt par organisation |
//! | `RMM_PACKAGES_DOWNLOAD_RATE` | `20971520` | débit global des téléchargements par les agents, en octets/s (`0` : sans limite) |
//! | `RMM_SCHEDULER_TICK_SECS` | `10` | intervalle des passages du planificateur |
//! | `RMM_DEPLOY_MAX_CONCURRENT` | `50` | installations en cours au plus, tous déploiements confondus |
//! | `RMM_DEPLOY_RESULT_GRACE_SECS` | `3600` | marge au-delà du délai d'installation avant de tenir une installation muette pour échouée |

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use rmm_server_core::ServerConfig;
use rmm_server_gateway::{GatewayConfig, IdentityFiles};
use rmm_server_tasks::SchedulerConfig;

/// Répertoire des données par défaut.
pub const DEFAULT_DATA_DIR: &str = "/var/lib/rmm-server";

/// Configuration invalide. Le message nomme la variable ; jamais la valeur d'un secret.
#[derive(Debug, thiserror::Error)]
pub enum AppConfigError {
    #[error(transparent)]
    Core(#[from] rmm_server_core::ConfigError),
    #[error("variable {name} invalide : {reason}")]
    Invalid { name: &'static str, reason: String },
    #[error("réglage de la passerelle : {0}")]
    Gateway(#[from] rmm_server_gateway::ConfigError),
}

/// Configuration complète de l'instance.
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub core: ServerConfig,
    pub agent_listen: SocketAddr,
    pub operator_listen: SocketAddr,
    /// Écouteur de la jambe agent du relais (plan agent).
    pub relay_listen: SocketAddr,
    /// URL de la jambe agent envoyée aux agents ; `None` si elle ne peut pas être établie
    /// (terminal interactif indisponible).
    pub relay_public_url: Option<String>,
    pub identity: IdentityFiles,
    pub gateway: GatewayConfig,
    /// Filtre des journaux (syntaxe `EnvFilter`).
    pub log: String,
    /// API de la console ; absente si aucun JWKS n'est configuré.
    pub api: Option<ApiSettings>,
    /// Écouteur du dépôt des binaires (plan agent).
    pub packages_listen: SocketAddr,
    pub packages: PackagesSettings,
    pub scheduler: SchedulerConfig,
}

/// Dépôt de paquets (lot 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackagesSettings {
    /// Répertoire des fichiers.
    pub dir: PathBuf,
    /// URL du dépôt des binaires vue des agents (`https://…`), sans chemin ; `None` si elle ne
    /// peut pas être établie (paquets MSI et EXE impossibles à servir).
    pub public_url: Option<String>,
    pub max_file_bytes: u64,
    pub quota_bytes: u64,
    /// Octets par seconde, tous téléchargements confondus ; `0` : sans limite.
    pub download_rate: u64,
}

/// Réglages de l'API de la console (`rmm-server-api`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiSettings {
    pub jwks_url: String,
    pub issuer: String,
    pub audience: String,
    pub agent_public_url: Option<String>,
}

fn api_from_lookup(
    lookup: &impl Fn(&str) -> Option<String>,
) -> Result<Option<ApiSettings>, AppConfigError> {
    let Some(jwks_url) = value(lookup, "RMM_CONSOLE_JWKS_URL") else {
        return Ok(None);
    };
    if !(jwks_url.starts_with("https://") || jwks_url.starts_with("http://")) {
        return Err(AppConfigError::Invalid {
            name: "RMM_CONSOLE_JWKS_URL",
            reason: "URL http(s) attendue".into(),
        });
    }
    let issuer = value(lookup, "RMM_JWT_ISSUER").ok_or(AppConfigError::Invalid {
        name: "RMM_JWT_ISSUER",
        reason: "obligatoire avec RMM_CONSOLE_JWKS_URL".into(),
    })?;
    Ok(Some(ApiSettings {
        jwks_url,
        issuer,
        audience: value(lookup, "RMM_JWT_AUDIENCE").unwrap_or_else(|| "rmm-server".to_owned()),
        agent_public_url: value(lookup, "RMM_AGENT_PUBLIC_URL"),
    }))
}

impl AppConfig {
    /// Lit l'environnement du processus.
    pub fn from_env() -> Result<Self, AppConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Lit la configuration à travers `lookup` (l'environnement, ou une table en test).
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, AppConfigError> {
        let core = ServerConfig::from_lookup(&lookup)?;
        let heartbeat = number(&lookup, "RMM_AGENT_HEARTBEAT_SECS", 30)?;
        let handshake_timeout = number(&lookup, "RMM_AGENT_HANDSHAKE_TIMEOUT_SECS", 15)?;
        let handshakes = number(&lookup, "RMM_AGENT_MAX_CONCURRENT_HANDSHAKES", 32)?;
        let gateway = GatewayConfig {
            heartbeat: Duration::from_secs(heartbeat),
            handshake_timeout: Duration::from_secs(handshake_timeout),
            max_concurrent_handshakes: usize::try_from(handshakes).unwrap_or(usize::MAX),
            ..GatewayConfig::default()
        };
        gateway.validate()?;
        let relay_listen = address(&lookup, "RMM_RELAY_LISTEN", "0.0.0.0:8444")?;
        let api = api_from_lookup(&lookup)?;
        let identity = identity_from_lookup(&lookup)?;
        let packages_listen = address(&lookup, "RMM_PACKAGES_LISTEN", "0.0.0.0:8445")?;
        let packages = packages_from_lookup(&lookup, &identity, api.as_ref(), packages_listen)?;
        let scheduler = scheduler_from_lookup(&lookup, packages.public_url.clone())?;
        let relay_public_url = match value(&lookup, "RMM_RELAY_PUBLIC_URL") {
            Some(url) if url.starts_with("wss://") => Some(url),
            Some(_) => {
                return Err(AppConfigError::Invalid {
                    name: "RMM_RELAY_PUBLIC_URL",
                    reason: "URL wss:// attendue".into(),
                });
            }
            None => api
                .as_ref()
                .and_then(|api| api.agent_public_url.as_deref())
                .and_then(|url| relay_url_from_agent_url(url, relay_listen.port())),
        };
        Ok(Self {
            core,
            agent_listen: address(&lookup, "RMM_AGENT_LISTEN", "0.0.0.0:8443")?,
            operator_listen: address(&lookup, "RMM_OPERATOR_LISTEN", "0.0.0.0:8080")?,
            relay_listen,
            relay_public_url,
            identity,
            gateway,
            log: value(&lookup, "RMM_LOG").unwrap_or_else(|| "info".to_owned()),
            api,
            packages_listen,
            packages,
            scheduler,
        })
    }
}

/// Emplacement du matériel cryptographique seulement (sous-commande `cert-fingerprint`, qui n'a
/// pas besoin de la base).
pub fn identity_from_lookup(
    lookup: &impl Fn(&str) -> Option<String>,
) -> Result<IdentityFiles, AppConfigError> {
    let data_dir = value(lookup, "RMM_DATA_DIR").unwrap_or_else(|| DEFAULT_DATA_DIR.to_owned());
    let cert = value(lookup, "RMM_AGENT_TLS_CERT");
    let key = value(lookup, "RMM_AGENT_TLS_KEY");
    let provided_tls = match (cert, key) {
        (Some(cert), Some(key)) => Some((PathBuf::from(cert), PathBuf::from(key))),
        (None, None) => None,
        _ => {
            return Err(AppConfigError::Invalid {
                name: "RMM_AGENT_TLS_CERT",
                reason: "RMM_AGENT_TLS_CERT et RMM_AGENT_TLS_KEY vont ensemble".into(),
            });
        }
    };
    let hostnames = value(lookup, "RMM_AGENT_TLS_HOSTNAMES")
        .map(|names| {
            names
                .split(',')
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Ok(IdentityFiles {
        data_dir: PathBuf::from(data_dir),
        provided_tls,
        hostnames,
    })
}

fn packages_from_lookup(
    lookup: &impl Fn(&str) -> Option<String>,
    identity: &IdentityFiles,
    api: Option<&ApiSettings>,
    listen: SocketAddr,
) -> Result<PackagesSettings, AppConfigError> {
    let public_url = match value(lookup, "RMM_PACKAGES_PUBLIC_URL") {
        Some(url) if url.starts_with("https://") => Some(url.trim_end_matches('/').to_owned()),
        Some(_) => {
            return Err(AppConfigError::Invalid {
                name: "RMM_PACKAGES_PUBLIC_URL",
                reason: "URL https:// attendue".into(),
            });
        }
        None => api
            .and_then(|api| api.agent_public_url.as_deref())
            .and_then(agent_host)
            .map(|host| format!("https://{host}:{}", listen.port())),
    };
    let max_file_bytes = number(lookup, "RMM_PACKAGES_MAX_BYTES", 4 << 30)?;
    let quota_bytes = number(lookup, "RMM_PACKAGES_QUOTA_BYTES", 50 << 30)?;
    if max_file_bytes == 0 || quota_bytes == 0 {
        return Err(AppConfigError::Invalid {
            name: "RMM_PACKAGES_MAX_BYTES",
            reason: "taille maximale et quota strictement positifs".into(),
        });
    }
    Ok(PackagesSettings {
        dir: value(lookup, "RMM_PACKAGES_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| identity.data_dir.join("packages")),
        public_url,
        max_file_bytes,
        quota_bytes,
        download_rate: number(lookup, "RMM_PACKAGES_DOWNLOAD_RATE", 20 << 20)?,
    })
}

fn scheduler_from_lookup(
    lookup: &impl Fn(&str) -> Option<String>,
    artifact_base_url: Option<String>,
) -> Result<SchedulerConfig, AppConfigError> {
    let tick = number(lookup, "RMM_SCHEDULER_TICK_SECS", 10)?;
    let max_running = number(lookup, "RMM_DEPLOY_MAX_CONCURRENT", 50)?;
    let grace = number(lookup, "RMM_DEPLOY_RESULT_GRACE_SECS", 3600)?;
    if tick == 0 || tick > 3600 {
        return Err(AppConfigError::Invalid {
            name: "RMM_SCHEDULER_TICK_SECS",
            reason: "de 1 à 3600 secondes".into(),
        });
    }
    let max_running = u32::try_from(max_running)
        .ok()
        .filter(|n| (1..=10_000).contains(n))
        .ok_or_else(|| AppConfigError::Invalid {
            name: "RMM_DEPLOY_MAX_CONCURRENT",
            reason: "de 1 à 10000 installations".into(),
        })?;
    Ok(SchedulerConfig {
        tick: Duration::from_secs(tick),
        max_running,
        result_grace: Duration::from_secs(grace),
        artifact_base_url,
    })
}

/// Hôte (avec crochets pour une adresse v6) d'une URL `wss://hôte[:port][/…]`.
fn agent_host(agent_url: &str) -> Option<&str> {
    let rest = agent_url.strip_prefix("wss://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = match authority.rsplit_once(':') {
        // `[v6]:port` ou `hôte:port` ; une adresse v6 nue entre crochets n'a pas de port.
        Some((host, port)) if !port.contains(']') => host,
        _ => authority,
    };
    (!host.is_empty()).then_some(host)
}

/// URL de la jambe agent déduite de l'URL publique du plan agent : même hôte, port de l'écouteur
/// du relais, chemin `/relay`.
fn relay_url_from_agent_url(agent_url: &str, port: u16) -> Option<String> {
    agent_host(agent_url).map(|host| format!("wss://{host}:{port}/relay"))
}

/// Valeur non vide d'une variable.
fn value(lookup: &impl Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    lookup(name)
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

fn number(
    lookup: &impl Fn(&str) -> Option<String>,
    name: &'static str,
    default: u64,
) -> Result<u64, AppConfigError> {
    match value(lookup, name) {
        None => Ok(default),
        Some(text) => text.parse().map_err(|_| AppConfigError::Invalid {
            name,
            reason: "nombre entier positif attendu".into(),
        }),
    }
}

fn address(
    lookup: &impl Fn(&str) -> Option<String>,
    name: &'static str,
    default: &str,
) -> Result<SocketAddr, AppConfigError> {
    let text = value(lookup, name).unwrap_or_else(|| default.to_owned());
    text.parse().map_err(|_| AppConfigError::Invalid {
        name,
        reason: "adresse:port attendu (ex. 0.0.0.0:8443)".into(),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    const URL: &str = "postgres://rmm:secret-de-test@db:5432/rmm";

    fn config(vars: &[(&str, &str)]) -> Result<AppConfig, AppConfigError> {
        let map: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        AppConfig::from_lookup(|name| map.get(name).cloned())
    }

    #[test]
    fn les_valeurs_par_defaut_s_appliquent() {
        let cfg = config(&[("DATABASE_URL", URL)]).expect("config");
        assert_eq!(
            cfg.agent_listen,
            "0.0.0.0:8443".parse::<SocketAddr>().expect("adresse")
        );
        assert_eq!(
            cfg.operator_listen,
            "0.0.0.0:8080".parse::<SocketAddr>().expect("adresse")
        );
        assert_ne!(cfg.agent_listen.port(), cfg.operator_listen.port());
        assert_eq!(cfg.identity.data_dir, PathBuf::from(DEFAULT_DATA_DIR));
        assert!(cfg.identity.provided_tls.is_none());
        assert_eq!(cfg.gateway, GatewayConfig::default());
        assert_eq!(cfg.log, "info");
        assert_eq!(cfg.api, None);
        assert_eq!(cfg.packages_listen.port(), 8445);
        assert_eq!(
            cfg.packages.dir,
            PathBuf::from(DEFAULT_DATA_DIR).join("packages")
        );
        assert_eq!(cfg.packages.public_url, None);
        assert_eq!(cfg.scheduler.max_running, 50);
        assert_eq!(cfg.scheduler.artifact_base_url, None);
    }

    #[test]
    fn le_depot_de_paquets_et_le_planificateur_se_configurent() {
        let derived = config(&[
            ("DATABASE_URL", URL),
            (
                "RMM_CONSOLE_JWKS_URL",
                "https://console.example/api/auth/jwks",
            ),
            ("RMM_JWT_ISSUER", "https://console.example"),
            ("RMM_AGENT_PUBLIC_URL", "wss://agents.example:8443/agent"),
            ("RMM_PACKAGES_LISTEN", "0.0.0.0:9445"),
            ("RMM_DATA_DIR", "/srv/rmm"),
        ])
        .expect("config");
        assert_eq!(
            derived.packages.public_url.as_deref(),
            Some("https://agents.example:9445")
        );
        assert_eq!(
            derived.scheduler.artifact_base_url,
            derived.packages.public_url
        );
        assert_eq!(derived.packages.dir, PathBuf::from("/srv/rmm/packages"));

        let given = config(&[
            ("DATABASE_URL", URL),
            ("RMM_PACKAGES_PUBLIC_URL", "https://depot.example/"),
            ("RMM_PACKAGES_DIR", "/data/paquets"),
            ("RMM_PACKAGES_MAX_BYTES", "1048576"),
            ("RMM_PACKAGES_QUOTA_BYTES", "10485760"),
            ("RMM_PACKAGES_DOWNLOAD_RATE", "0"),
            ("RMM_SCHEDULER_TICK_SECS", "5"),
            ("RMM_DEPLOY_MAX_CONCURRENT", "20"),
            ("RMM_DEPLOY_RESULT_GRACE_SECS", "900"),
        ])
        .expect("config");
        assert_eq!(
            given.packages,
            PackagesSettings {
                dir: PathBuf::from("/data/paquets"),
                public_url: Some("https://depot.example".into()),
                max_file_bytes: 1_048_576,
                quota_bytes: 10_485_760,
                download_rate: 0,
            }
        );
        assert_eq!(given.scheduler.tick, Duration::from_secs(5));
        assert_eq!(given.scheduler.max_running, 20);
        assert_eq!(given.scheduler.result_grace, Duration::from_secs(900));

        for (name, value) in [
            ("RMM_PACKAGES_PUBLIC_URL", "http://depot.example"),
            ("RMM_PACKAGES_MAX_BYTES", "0"),
            ("RMM_SCHEDULER_TICK_SECS", "0"),
            ("RMM_DEPLOY_MAX_CONCURRENT", "0"),
            ("RMM_PACKAGES_LISTEN", "8445"),
        ] {
            assert!(
                config(&[("DATABASE_URL", URL), (name, value)]).is_err(),
                "{name}={value}"
            );
        }
    }

    #[test]
    fn l_url_de_la_jambe_agent_se_deduit_ou_se_donne() {
        let cfg = config(&[("DATABASE_URL", URL)]).expect("config");
        assert_eq!(cfg.relay_listen.port(), 8444);
        assert_eq!(cfg.relay_public_url, None, "rien pour la déduire");

        let derived = config(&[
            ("DATABASE_URL", URL),
            (
                "RMM_CONSOLE_JWKS_URL",
                "https://console.example/api/auth/jwks",
            ),
            ("RMM_JWT_ISSUER", "https://console.example"),
            ("RMM_AGENT_PUBLIC_URL", "wss://agents.example:8443/agent"),
            ("RMM_RELAY_LISTEN", "0.0.0.0:9444"),
        ])
        .expect("config");
        assert_eq!(
            derived.relay_public_url.as_deref(),
            Some("wss://agents.example:9444/relay")
        );
        assert_eq!(
            relay_url_from_agent_url("wss://[2001:db8::1]:8443", 8444).as_deref(),
            Some("wss://[2001:db8::1]:8444/relay")
        );
        assert_eq!(
            relay_url_from_agent_url("wss://[2001:db8::1]", 8444).as_deref(),
            Some("wss://[2001:db8::1]:8444/relay")
        );

        let given = config(&[
            ("DATABASE_URL", URL),
            ("RMM_RELAY_PUBLIC_URL", "wss://relais.example/relay"),
        ])
        .expect("config");
        assert_eq!(
            given.relay_public_url.as_deref(),
            Some("wss://relais.example/relay")
        );
        assert!(
            config(&[
                ("DATABASE_URL", URL),
                ("RMM_RELAY_PUBLIC_URL", "http://x/relay")
            ])
            .is_err()
        );
    }

    #[test]
    fn l_api_de_la_console_se_configure() {
        let cfg = config(&[
            ("DATABASE_URL", URL),
            (
                "RMM_CONSOLE_JWKS_URL",
                "https://console.example/api/auth/jwks",
            ),
            ("RMM_JWT_ISSUER", "https://console.example"),
            ("RMM_AGENT_PUBLIC_URL", "wss://agents.example"),
        ])
        .expect("config");
        let api = cfg.api.expect("API");
        assert_eq!(api.audience, "rmm-server");
        assert_eq!(api.issuer, "https://console.example");
        assert_eq!(
            api.agent_public_url.as_deref(),
            Some("wss://agents.example")
        );
        let without_issuer = config(&[
            ("DATABASE_URL", URL),
            (
                "RMM_CONSOLE_JWKS_URL",
                "https://console.example/api/auth/jwks",
            ),
        ]);
        assert!(without_issuer.is_err());
        let bad_url = config(&[
            ("DATABASE_URL", URL),
            ("RMM_CONSOLE_JWKS_URL", "console.example"),
            ("RMM_JWT_ISSUER", "https://console.example"),
        ]);
        assert!(bad_url.is_err());
    }

    #[test]
    fn les_variables_sont_lues() {
        let cfg = config(&[
            ("DATABASE_URL", URL),
            ("RMM_AGENT_LISTEN", "127.0.0.1:9443"),
            ("RMM_OPERATOR_LISTEN", "[::1]:9080"),
            ("RMM_DATA_DIR", "/srv/rmm"),
            ("RMM_AGENT_TLS_CERT", "/etc/rmm/agents.crt"),
            ("RMM_AGENT_TLS_KEY", "/etc/rmm/agents.key"),
            ("RMM_AGENT_TLS_HOSTNAMES", "agents.example, 203.0.113.7,"),
            ("RMM_AGENT_HEARTBEAT_SECS", "20"),
            ("RMM_AGENT_HANDSHAKE_TIMEOUT_SECS", "5"),
            ("RMM_AGENT_MAX_CONCURRENT_HANDSHAKES", "8"),
            ("RMM_LOG", "debug,sqlx=warn"),
        ])
        .expect("config");
        assert_eq!(cfg.agent_listen.port(), 9443);
        assert!(cfg.operator_listen.is_ipv6());
        assert_eq!(cfg.identity.data_dir, PathBuf::from("/srv/rmm"));
        assert_eq!(
            cfg.identity.provided_tls,
            Some((
                PathBuf::from("/etc/rmm/agents.crt"),
                PathBuf::from("/etc/rmm/agents.key")
            ))
        );
        assert_eq!(cfg.identity.hostnames, ["agents.example", "203.0.113.7"]);
        assert_eq!(cfg.gateway.heartbeat, Duration::from_secs(20));
        assert_eq!(cfg.gateway.handshake_timeout, Duration::from_secs(5));
        assert_eq!(cfg.gateway.max_concurrent_handshakes, 8);
        assert_eq!(cfg.log, "debug,sqlx=warn");
    }

    #[test]
    fn les_valeurs_invalides_sont_refusees_au_demarrage() {
        assert!(matches!(config(&[]), Err(AppConfigError::Core(_))));
        let invalid = [
            ("RMM_AGENT_LISTEN", "8443"),
            ("RMM_AGENT_HEARTBEAT_SECS", "0"),
            ("RMM_AGENT_HEARTBEAT_SECS", "trente"),
            ("RMM_AGENT_MAX_CONCURRENT_HANDSHAKES", "0"),
            ("RMM_AGENT_TLS_CERT", "/etc/rmm/agents.crt"),
        ];
        for (name, value) in invalid {
            assert!(
                config(&[("DATABASE_URL", URL), (name, value)]).is_err(),
                "{name}={value}"
            );
        }
    }

    #[test]
    fn l_erreur_ne_montre_pas_le_mot_de_passe_de_la_base() {
        let err = config(&[("DATABASE_URL", "mysql://u:secret-de-test@h/db")]).expect_err("refus");
        assert!(!err.to_string().contains("secret-de-test"));
    }
}
