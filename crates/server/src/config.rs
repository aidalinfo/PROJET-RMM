//! Configuration de l'instance par variables d'environnement (E1), validée au démarrage.
//!
//! | Variable | Défaut | Rôle |
//! |---|---|---|
//! | `DATABASE_URL`, `RMM_DB_MAX_CONNECTIONS`, `RMM_TRUSTED_PROXIES`, `RMM_AUDIT_RETENTION_DAYS` | — | socle (`rmm-server-core`) |
//! | `RMM_AGENT_LISTEN` | `0.0.0.0:8443` | écouteur agents (TLS 1.3, ouvert à toute IP) |
//! | `RMM_OPERATOR_LISTEN` | `0.0.0.0:8080` | écouteur opérateur (sondes, console ; derrière le proxy inverse) |
//! | `RMM_METRICS_LISTEN` | vide (désactivé) | écouteur des métriques Prometheus (`GET /metrics`), sur une adresse interne jamais publiée |
//! | `RMM_DATA_DIR` | `/var/lib/rmm-server` | matériel cryptographique du serveur |
//! | `RMM_AGENT_TLS_CERT`, `RMM_AGENT_TLS_KEY` | vides | certificat fourni (PEM) ; sinon généré |
//! | `RMM_AGENT_TLS_HOSTNAMES` | `localhost` | noms du certificat généré, séparés par des virgules |
//! | `RMM_AGENT_HEARTBEAT_SECS` | `30` | intervalle des `Ping` aux agents |
//! | `RMM_AGENT_HANDSHAKE_TIMEOUT_SECS` | `15` | délai maximal d'une poignée de main |
//! | `RMM_AGENT_MAX_CONCURRENT_HANDSHAKES` | `32` | poignées de main menées en parallèle |
//! | `RMM_HOSTING_MODE` | `self-hosted` | mode d'exploitation : `hosted` active le relevé quotidien des appareils facturables et sa route de lecture ; la console lit la même variable (ADR 0035) |
//! | `RMM_LOG` | `info` | niveau des journaux (syntaxe `EnvFilter`) |
//! | `RMM_CONSOLE_JWKS_URL` | **obligatoire** sauf API désactivée | JWKS de la console (`https://<console>/api/auth/jwks`) ; absent : démarrage refusé. `http://` admis seulement vers une adresse de bouclage, privée ou un nom sans point (réseau compose : `http://console:3000/api/auth/jwks`) |
//! | `RMM_CONSOLE_JWKS_ALLOW_HTTP` | `false` | `true` : admet un JWKS en `http://` vers une adresse publique (déconseillé : un JWKS falsifié en chemin fait accepter de faux jetons) |
//! | `RMM_CONSOLE_JWKS_MAX_STALE_SECS` | `900` | âge maximal des clés de vérification quand le JWKS n'est plus lisible, compté depuis sa dernière lecture réussie (300 à 3600). Au-delà, les jetons sont refusés (`503 auth_unavailable`) : c'est la borne de prise d'effet du retrait d'une clé (ADR 0040) |
//! | `RMM_CONSOLE_API_DISABLED` | `false` | `true` : API de la console volontairement non montée (instance sans console) ; exclut `RMM_CONSOLE_JWKS_URL` |
//! | `RMM_JWT_ISSUER` | obligatoire avec le JWKS | `iss` attendu, égal au `jwt.issuer` de la console |
//! | `RMM_JWT_AUDIENCE` | `rmm-server` | `aud` attendu, égal au `jwt.audience` de la console |
//! | `RMM_MCP_RESOURCE` | vide (serveur MCP non monté) | URL publique du serveur MCP (`https://console.<domaine>/mcp`, ADR 0018) : audience des jetons d'accès OAuth émis par la console. Posée, `POST /mcp` est servi par l'écouteur opérateur |
//! | `RMM_MCP_ISSUER` | `RMM_JWT_ISSUER` | `iss` attendu des jetons d'accès MCP (émetteur OAuth de la console) |
//! | `RMM_MCP_ALLOWED_CIDRS` | vide (toute IP) | plages admises sur `/mcp`, séparées par des virgules ou des espaces. Ni la liste d'IP de l'instance ni celle des organisations ne s'appliquent au MCP (claude.ai et ChatGPT appellent depuis les serveurs de leur éditeur) |
//! | `RMM_MCP_ALLOWED_HOSTS` | hôte de `RMM_MCP_RESOURCE` | en-têtes `Host` admis sur `/mcp` (protection contre le rebinding DNS), séparés par des virgules |
//! | `RMM_AGENT_PUBLIC_URL` | vide | URL du plan agent donnée à l'installation (ex. `wss://agents.exemple.fr`) |
//! | `RMM_RELAY_PUBLIC_URL` | `/relay` | URL de la jambe agent du relais donnée aux agents. Par défaut le chemin `/relay`, que l'agent résout contre l'adresse de son canal de contrôle : la jambe agent passe par l'écouteur agents (`RMM_AGENT_LISTEN`), comme tout le plan agent. Une URL `wss://…` absolue ne sert que si le plan agent est publié sous un autre nom |
//! | `RMM_RELAY_MAX_SESSION_MINUTES` | `480` | durée de vie maximale d'une session du relais (terminal, bureau, fichiers), en minutes (1 à 10080, 7 jours) : la session est fermée à cette échéance, quoi qu'il s'y passe (#99). Défaut provisoire |
//! | `RMM_RELAY_IDLE_MINUTES` | `60` | une session terminal ou bureau sans aucune saisie d'un technicien depuis ce délai, en minutes, est fermée (1 à la durée maximale ; les transferts de fichiers n'y sont pas soumis, #99). Défaut provisoire |
//! | `RMM_RELAY_MAX_SESSIONS_PER_ORG` | `32` | sessions du relais (terminal, bureau, fichiers) ouvertes en même temps par une organisation, au plus (1 à 256, plafond global du relais) : au-delà, `503 relay_busy` |
//! | `RMM_PACKAGES_PUBLIC_URL` | vide | base des URL de téléchargement données aux agents. Vide : URL relative `/packages/…`, que l'agent résout contre l'adresse de son canal de contrôle (le dépôt est servi par l'écouteur agents). Une origine `https://…` ne sert que si le plan agent est publié sous un autre nom |
//! | `RMM_PACKAGES_DIR` | `RMM_DATA_DIR/packages` | fichiers des paquets (hors base, adressés par SHA-256) |
//! | `RMM_PACKAGES_MAX_BYTES` | `4294967296` | taille maximale d'un fichier de paquet |
//! | `RMM_PACKAGES_QUOTA_BYTES` | `53687091200` | quota du dépôt par organisation |
//! | `RMM_PACKAGES_DOWNLOAD_RATE` | `20971520` | débit global des téléchargements par les agents, en octets/s (`0` : sans limite) ; chaque organisation active en a une part égale (#160) |
//! | `RMM_PACKAGES_MAX_DOWNLOADS_PER_ORG` | `128` | téléchargements simultanés au plus par organisation (1 à 512, les places de l'écouteur) : au-delà, `503` ; une même cible en tient au plus 2 (#160) |
//! | `RMM_SCHEDULER_TICK_SECS` | `10` | intervalle des passages du planificateur |
//! | `RMM_DEPLOY_MAX_CONCURRENT` | `50` | installations en cours au plus, tous déploiements confondus |
//! | `RMM_DEPLOY_MAX_CONCURRENT_PER_ORG` | `RMM_DEPLOY_MAX_CONCURRENT` moins une réserve de 20 % arrondie au-dessus, au moins 1 place (`40` pour `50`) | installations en cours au plus pour une même organisation, tous ses déploiements confondus, même seule sur l'instance (1 à `RMM_DEPLOY_MAX_CONCURRENT`, #161). Inférieur au plafond global, il laisse toujours des places aux autres organisations |
//! | `RMM_DEPLOY_RESULT_GRACE_SECS` | `3600` | marge au-delà du délai d'installation avant de tenir une installation muette pour échouée |

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use rmm_server_auth::{
    DEFAULT_JWKS_MAX_STALE_AGE, JWKS_ALLOW_PUBLIC_HTTP_ENV, JWKS_CACHE_TTL, check_jwks_url,
};
use rmm_server_core::hosting::HOSTING_MODE_ENV;
use rmm_server_core::ip::{IpNet, parse_cidr};
use rmm_server_core::{HostingMode, ServerConfig};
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
    /// Écouteur des métriques (E3) ; absent : métriques non servies.
    pub metrics_listen: Option<SocketAddr>,
    /// URL de la jambe agent du relais envoyée aux agents : `/relay` (résolue par l'agent contre
    /// l'adresse de son canal de contrôle) ou une URL `wss://` imposée.
    pub relay_public_url: String,
    /// Sessions du relais ouvertes en même temps par une organisation, au plus.
    pub relay_max_sessions_per_org: usize,
    /// Durée de vie maximale d'une session du relais (#99).
    pub relay_max_session_duration: Duration,
    /// Délai d'inactivité d'une session terminal ou bureau du relais (#99).
    pub relay_idle_timeout: Duration,
    pub identity: IdentityFiles,
    pub gateway: GatewayConfig,
    /// Filtre des journaux (syntaxe `EnvFilter`).
    pub log: String,
    /// API de la console ; absente seulement si `RMM_CONSOLE_API_DISABLED=true`.
    pub api: Option<ApiSettings>,
    pub packages: PackagesSettings,
    pub scheduler: SchedulerConfig,
    /// Mode d'exploitation (`RMM_HOSTING_MODE`), auto-hébergé par défaut.
    pub hosting: HostingMode,
}

/// Dépôt de paquets (lot 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackagesSettings {
    /// Répertoire des fichiers.
    pub dir: PathBuf,
    /// Base des URL de téléchargement données aux agents, sans chemin : vide par défaut (URL
    /// relative `/packages/…`, que l'agent résout contre l'adresse de son canal de contrôle : le
    /// dépôt est servi par l'écouteur agents), ou une origine `https://…` imposée.
    pub public_url: String,
    pub max_file_bytes: u64,
    pub quota_bytes: u64,
    /// Octets par seconde, tous téléchargements confondus ; `0` : sans limite. Chaque
    /// organisation active en a une part égale.
    pub download_rate: u64,
    /// Téléchargements simultanés au plus par organisation (#160).
    pub max_downloads_per_org: usize,
}

/// Réglages de l'API de la console (`rmm-server-api`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiSettings {
    pub jwks_url: String,
    /// `RMM_CONSOLE_JWKS_ALLOW_HTTP` : JWKS en `http://` admis vers une adresse publique.
    pub jwks_allow_http: bool,
    /// `RMM_CONSOLE_JWKS_MAX_STALE_SECS` : âge maximal des clés en fonctionnement dégradé (ADR 0040).
    pub jwks_max_stale: Duration,
    pub issuer: String,
    pub audience: String,
    pub agent_public_url: Option<String>,
    /// Serveur MCP (ADR 0018) ; absent sans `RMM_MCP_RESOURCE`.
    pub mcp: Option<McpSettings>,
}

/// Réglages du serveur MCP (ADR 0018).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpSettings {
    /// URL publique de la ressource, audience des jetons d'accès (`https://console.<domaine>/mcp`).
    pub resource: String,
    /// Émetteur attendu des jetons d'accès.
    pub issuer: String,
    /// Document de la ressource protégée (RFC 9728) : origine de la ressource, puis
    /// `/.well-known/oauth-protected-resource`, puis son chemin.
    pub metadata_url: String,
    /// Plages admises sur `/mcp` ; vide : toute IP.
    pub allowed_cidrs: Vec<IpNet>,
    /// En-têtes `Host` admis.
    pub allowed_hosts: Vec<String>,
}

/// Origine (`https://hôte[:port]`), autorité et chemin d'une URL de ressource MCP.
fn split_resource(url: &str) -> Option<(&str, &str, &str)> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let scheme_len = url.len() - rest.len();
    let slash = rest.find('/')?;
    let (authority, path) = rest.split_at(slash);
    let valid_authority = !authority.is_empty()
        && !authority.contains('@')
        && authority
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'));
    let valid_path = path.len() > 1
        && !path.ends_with('/')
        && !path.contains(['?', '#', '"', ' ', '\\'])
        && path.is_ascii();
    (valid_authority && valid_path).then(|| (&url[..scheme_len + slash], authority, path))
}

/// Hôte d'une autorité `hôte[:port]` ou `[ipv6][:port]`.
fn authority_host(authority: &str) -> &str {
    if let Some(end) = authority.find(']') {
        return &authority[..=end];
    }
    authority.split(':').next().unwrap_or(authority)
}

/// Réglages du serveur MCP. Sans `RMM_MCP_RESOURCE`, il n'est pas monté ; ses autres variables
/// sont alors refusées (configuration contradictoire).
fn mcp_from_lookup(
    lookup: &impl Fn(&str) -> Option<String>,
    api_issuer: &str,
) -> Result<Option<McpSettings>, AppConfigError> {
    let Some(resource) = value(lookup, "RMM_MCP_RESOURCE") else {
        for name in [
            "RMM_MCP_ISSUER",
            "RMM_MCP_ALLOWED_CIDRS",
            "RMM_MCP_ALLOWED_HOSTS",
        ] {
            if value(lookup, name).is_some() {
                return Err(AppConfigError::Invalid {
                    name: "RMM_MCP_RESOURCE",
                    reason: format!("obligatoire avec {name}"),
                });
            }
        }
        return Ok(None);
    };
    let invalid_resource = || AppConfigError::Invalid {
        name: "RMM_MCP_RESOURCE",
        reason: "URL https:// avec un chemin attendue (ex. https://console.exemple.fr/mcp) ; \
                 http:// seulement vers localhost"
            .into(),
    };
    let (origin, authority, path) = split_resource(&resource).ok_or_else(invalid_resource)?;
    let host = authority_host(authority);
    let loopback = matches!(host, "localhost" | "127.0.0.1" | "[::1]");
    if resource.starts_with("http://") && !loopback {
        return Err(invalid_resource());
    }
    let metadata_url = format!("{origin}/.well-known/oauth-protected-resource{path}");
    let allowed_cidrs = value(lookup, "RMM_MCP_ALLOWED_CIDRS")
        .map(|list| {
            list.split([',', ' '])
                .map(str::trim)
                .filter(|cidr| !cidr.is_empty())
                .map(|cidr| {
                    parse_cidr(cidr).map_err(|error| AppConfigError::Invalid {
                        name: "RMM_MCP_ALLOWED_CIDRS",
                        reason: error.to_string(),
                    })
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?
        .unwrap_or_default();
    let allowed_hosts: Vec<String> = match value(lookup, "RMM_MCP_ALLOWED_HOSTS") {
        Some(list) => list
            .split(',')
            .map(str::trim)
            .filter(|host| !host.is_empty())
            .map(str::to_owned)
            .collect(),
        None => vec![authority.to_owned()],
    };
    if allowed_hosts.is_empty() {
        return Err(AppConfigError::Invalid {
            name: "RMM_MCP_ALLOWED_HOSTS",
            reason: "au moins un hôte attendu".into(),
        });
    }
    let issuer = value(lookup, "RMM_MCP_ISSUER").unwrap_or_else(|| api_issuer.to_owned());
    Ok(Some(McpSettings {
        resource,
        issuer,
        metadata_url,
        allowed_cidrs,
        allowed_hosts,
    }))
}

/// Plafond de `RMM_CONSOLE_JWKS_MAX_STALE_SECS` : au-delà, le retrait d'une clé n'aurait plus d'effet
/// dans un délai utile.
const JWKS_MAX_STALE_LIMIT: Duration = Duration::from_secs(3600);

/// Motif du refus de démarrer sans JWKS : il dit quoi faire.
const JWKS_REQUIRED: &str = "obligatoire (JWKS de la console, ex. http://console:3000/api/auth/jwks) ; RMM_CONSOLE_API_DISABLED=true pour une instance sans API de la console";

/// Réglages de l'API de la console. Sans `RMM_CONSOLE_JWKS_URL`, le démarrage est refusé : un
/// serveur sans API passerait inaperçu (sondes vertes, console en erreur). Seul
/// `RMM_CONSOLE_API_DISABLED=true` l'autorise, et il exclut un JWKS (configuration contradictoire).
fn api_from_lookup(
    lookup: &impl Fn(&str) -> Option<String>,
) -> Result<Option<ApiSettings>, AppConfigError> {
    let disabled = match value(lookup, "RMM_CONSOLE_API_DISABLED").as_deref() {
        None | Some("false" | "0") => false,
        Some("true" | "1") => true,
        Some(_) => {
            return Err(AppConfigError::Invalid {
                name: "RMM_CONSOLE_API_DISABLED",
                reason: "true ou false attendu".into(),
            });
        }
    };
    let jwks_url = value(lookup, "RMM_CONSOLE_JWKS_URL");
    let jwks_url = match (jwks_url, disabled) {
        (None, true) => return Ok(None),
        (Some(_), true) => {
            return Err(AppConfigError::Invalid {
                name: "RMM_CONSOLE_API_DISABLED",
                reason: "incompatible avec RMM_CONSOLE_JWKS_URL : retirer l'une des deux".into(),
            });
        }
        (None, false) => {
            return Err(AppConfigError::Invalid {
                name: "RMM_CONSOLE_JWKS_URL",
                reason: JWKS_REQUIRED.into(),
            });
        }
        (Some(url), false) => url,
    };
    let jwks_allow_http = match value(lookup, JWKS_ALLOW_PUBLIC_HTTP_ENV).as_deref() {
        None | Some("false" | "0") => false,
        Some("true" | "1") => true,
        Some(_) => {
            return Err(AppConfigError::Invalid {
                name: JWKS_ALLOW_PUBLIC_HTTP_ENV,
                reason: "true ou false attendu".into(),
            });
        }
    };
    // `http://` n'est admis que sur le réseau interne (ex. `http://console:3000`, compose), sauf
    // acceptation explicite : un JWKS falsifié en chemin ferait accepter de faux jetons.
    if let Err(error) = check_jwks_url(&jwks_url, jwks_allow_http) {
        return Err(AppConfigError::Invalid {
            name: "RMM_CONSOLE_JWKS_URL",
            reason: error.to_string(),
        });
    }
    let jwks_max_stale = Duration::from_secs(number(
        lookup,
        "RMM_CONSOLE_JWKS_MAX_STALE_SECS",
        DEFAULT_JWKS_MAX_STALE_AGE.as_secs(),
    )?);
    if !(JWKS_CACHE_TTL..=JWKS_MAX_STALE_LIMIT).contains(&jwks_max_stale) {
        return Err(AppConfigError::Invalid {
            name: "RMM_CONSOLE_JWKS_MAX_STALE_SECS",
            reason: format!(
                "de {} à {} secondes",
                JWKS_CACHE_TTL.as_secs(),
                JWKS_MAX_STALE_LIMIT.as_secs()
            ),
        });
    }
    let issuer = value(lookup, "RMM_JWT_ISSUER").ok_or(AppConfigError::Invalid {
        name: "RMM_JWT_ISSUER",
        reason: "obligatoire avec RMM_CONSOLE_JWKS_URL".into(),
    })?;
    let mcp = mcp_from_lookup(lookup, &issuer)?;
    Ok(Some(ApiSettings {
        jwks_url,
        jwks_allow_http,
        jwks_max_stale,
        issuer,
        audience: value(lookup, "RMM_JWT_AUDIENCE").unwrap_or_else(|| "rmm-server".to_owned()),
        agent_public_url: value(lookup, "RMM_AGENT_PUBLIC_URL"),
        mcp,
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
        let api = api_from_lookup(&lookup)?;
        let identity = identity_from_lookup(&lookup)?;
        let packages = packages_from_lookup(&lookup, &identity)?;
        let scheduler = scheduler_from_lookup(&lookup, Some(packages.public_url.clone()))?;
        let relay_public_url = match value(&lookup, "RMM_RELAY_PUBLIC_URL") {
            Some(url) if url.starts_with("wss://") || url.starts_with('/') => url,
            Some(_) => {
                return Err(AppConfigError::Invalid {
                    name: "RMM_RELAY_PUBLIC_URL",
                    reason: "URL wss:// ou chemin absolu (/relay) attendu".into(),
                });
            }
            None => rmm_server_relay::AGENT_LEG_PATH.to_owned(),
        };
        let relay_defaults = rmm_server_relay::RelayConfig::default();
        let relay_max_sessions_per_org = usize::try_from(number(
            &lookup,
            "RMM_RELAY_MAX_SESSIONS_PER_ORG",
            u64::try_from(relay_defaults.max_sessions_per_org).unwrap_or(u64::MAX),
        )?)
        .ok()
        .filter(|n| (1..=relay_defaults.max_sessions).contains(n))
        .ok_or_else(|| AppConfigError::Invalid {
            name: "RMM_RELAY_MAX_SESSIONS_PER_ORG",
            reason: format!("de 1 à {} sessions", relay_defaults.max_sessions),
        })?;
        let limit_minutes = rmm_server_relay::MAX_SESSION_DURATION_LIMIT.as_secs() / 60;
        let max_session_minutes = number(
            &lookup,
            "RMM_RELAY_MAX_SESSION_MINUTES",
            rmm_server_relay::DEFAULT_MAX_SESSION_DURATION.as_secs() / 60,
        )?;
        if !(1..=limit_minutes).contains(&max_session_minutes) {
            return Err(AppConfigError::Invalid {
                name: "RMM_RELAY_MAX_SESSION_MINUTES",
                reason: format!("de 1 à {limit_minutes} minutes"),
            });
        }
        let idle_minutes = number(
            &lookup,
            "RMM_RELAY_IDLE_MINUTES",
            rmm_server_relay::DEFAULT_IDLE_TIMEOUT.as_secs() / 60,
        )?;
        if !(1..=max_session_minutes).contains(&idle_minutes) {
            return Err(AppConfigError::Invalid {
                name: "RMM_RELAY_IDLE_MINUTES",
                reason: "de 1 minute à RMM_RELAY_MAX_SESSION_MINUTES".into(),
            });
        }
        let agent_listen = address(&lookup, "RMM_AGENT_LISTEN", "0.0.0.0:8443")?;
        let operator_listen = address(&lookup, "RMM_OPERATOR_LISTEN", "0.0.0.0:8080")?;
        let metrics_listen = match value(&lookup, "RMM_METRICS_LISTEN") {
            None => None,
            Some(_) => Some(address(&lookup, "RMM_METRICS_LISTEN", "")?),
        };
        // Un port partagé mettrait les métriques sur un plan publié (CDC §7.6) : refusé.
        if let Some(metrics) = metrics_listen
            && [agent_listen.port(), operator_listen.port()].contains(&metrics.port())
        {
            return Err(AppConfigError::Invalid {
                name: "RMM_METRICS_LISTEN",
                reason: "port distinct des écouteurs agents et opérateur attendu".into(),
            });
        }
        Ok(Self {
            core,
            agent_listen,
            operator_listen,
            metrics_listen,
            relay_public_url,
            relay_max_sessions_per_org,
            relay_max_session_duration: Duration::from_secs(max_session_minutes * 60),
            relay_idle_timeout: Duration::from_secs(idle_minutes * 60),
            identity,
            gateway,
            log: value(&lookup, "RMM_LOG").unwrap_or_else(|| "info".to_owned()),
            api,
            packages,
            scheduler,
            hosting: hosting_from_lookup(&lookup)?,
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
) -> Result<PackagesSettings, AppConfigError> {
    let public_url = match value(lookup, "RMM_PACKAGES_PUBLIC_URL") {
        Some(url) if url.starts_with("https://") => url.trim_end_matches('/').to_owned(),
        Some(_) => {
            return Err(AppConfigError::Invalid {
                name: "RMM_PACKAGES_PUBLIC_URL",
                reason: "URL https:// attendue".into(),
            });
        }
        // URL relative : même nom, même port, même certificat que le canal de contrôle.
        None => String::new(),
    };
    let max_file_bytes = number(lookup, "RMM_PACKAGES_MAX_BYTES", 4 << 30)?;
    let quota_bytes = number(lookup, "RMM_PACKAGES_QUOTA_BYTES", 50 << 30)?;
    if max_file_bytes == 0 || quota_bytes == 0 {
        return Err(AppConfigError::Invalid {
            name: "RMM_PACKAGES_MAX_BYTES",
            reason: "taille maximale et quota strictement positifs".into(),
        });
    }
    let max_downloads_per_org = usize::try_from(number(
        lookup,
        "RMM_PACKAGES_MAX_DOWNLOADS_PER_ORG",
        u64::try_from(rmm_server_tasks::DEFAULT_MAX_DOWNLOADS_PER_ORG).unwrap_or(u64::MAX),
    )?)
    .ok()
    .filter(|n| (1..=rmm_server_tasks::MAX_DOWNLOADS_PER_ORG_LIMIT).contains(n))
    .ok_or_else(|| AppConfigError::Invalid {
        name: "RMM_PACKAGES_MAX_DOWNLOADS_PER_ORG",
        reason: format!(
            "de 1 à {} téléchargements",
            rmm_server_tasks::MAX_DOWNLOADS_PER_ORG_LIMIT
        ),
    })?;
    Ok(PackagesSettings {
        dir: value(lookup, "RMM_PACKAGES_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| identity.data_dir.join("packages")),
        public_url,
        max_file_bytes,
        quota_bytes,
        download_rate: number(lookup, "RMM_PACKAGES_DOWNLOAD_RATE", 20 << 20)?,
        max_downloads_per_org,
    })
}

/// Mode d'exploitation. Une valeur inconnue est refusée : prise pour le défaut, elle arrêterait le
/// relevé d'un service hébergé sans bruit.
fn hosting_from_lookup(
    lookup: &impl Fn(&str) -> Option<String>,
) -> Result<HostingMode, AppConfigError> {
    match value(lookup, HOSTING_MODE_ENV) {
        None => Ok(HostingMode::default()),
        Some(text) => HostingMode::parse(&text).ok_or(AppConfigError::Invalid {
            name: HOSTING_MODE_ENV,
            reason: "self-hosted ou hosted attendu".into(),
        }),
    }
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
    // Part d'une organisation (#161) : par défaut le plafond global moins une réserve de 20 %
    // (au moins une place), pour qu'une organisation ne tienne jamais toutes les places quand une
    // autre arrive, sans trop réduire le débit d'une instance à une seule organisation.
    let max_running_per_org = number(
        lookup,
        "RMM_DEPLOY_MAX_CONCURRENT_PER_ORG",
        u64::from(default_max_running_per_org(max_running)),
    )?;
    let max_running_per_org = u32::try_from(max_running_per_org)
        .ok()
        .filter(|n| (1..=max_running).contains(n))
        .ok_or_else(|| AppConfigError::Invalid {
            name: "RMM_DEPLOY_MAX_CONCURRENT_PER_ORG",
            reason: format!("de 1 à {max_running} installations (RMM_DEPLOY_MAX_CONCURRENT)"),
        })?;
    Ok(SchedulerConfig {
        tick: Duration::from_secs(tick),
        max_running,
        max_running_per_org,
        result_grace: Duration::from_secs(grace),
        artifact_base_url,
    })
}

/// Part par défaut d'une organisation dans le plafond global (#161) : le plafond moins une réserve
/// de 20 % arrondie au-dessus (au moins une place), sans descendre sous une installation.
fn default_max_running_per_org(max_running: u32) -> u32 {
    max_running.saturating_sub(max_running.div_ceil(5)).max(1)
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

    /// Configuration lue telle quelle, sans complément.
    fn raw_config(vars: &[(&str, &str)]) -> Result<AppConfig, AppConfigError> {
        let map: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        AppConfig::from_lookup(|name| map.get(name).cloned())
    }

    /// Configuration de test : sans JWKS donné, l'API est explicitement désactivée (sinon le
    /// démarrage est refusé, cf. `sans_jwks_le_demarrage_est_refuse_sauf_api_desactivee`).
    fn config(vars: &[(&str, &str)]) -> Result<AppConfig, AppConfigError> {
        let mut all = vars.to_vec();
        if !vars.iter().any(|(k, _)| *k == "RMM_CONSOLE_JWKS_URL") {
            all.push(("RMM_CONSOLE_API_DISABLED", "true"));
        }
        raw_config(&all)
    }

    #[test]
    fn sans_jwks_le_demarrage_est_refuse_sauf_api_desactivee() {
        let err = raw_config(&[("DATABASE_URL", URL)]).expect_err("refus sans JWKS");
        assert!(
            matches!(
                err,
                AppConfigError::Invalid {
                    name: "RMM_CONSOLE_JWKS_URL",
                    ..
                }
            ),
            "{err}"
        );
        assert!(
            err.to_string().contains("RMM_CONSOLE_API_DISABLED"),
            "{err}"
        );

        for yes in ["true", "1"] {
            let cfg = raw_config(&[("DATABASE_URL", URL), ("RMM_CONSOLE_API_DISABLED", yes)])
                .expect("API désactivée explicitement");
            assert_eq!(cfg.api, None);
        }
        for no in ["false", "0"] {
            assert!(
                raw_config(&[("DATABASE_URL", URL), ("RMM_CONSOLE_API_DISABLED", no)]).is_err(),
                "{no} : JWKS toujours exigé"
            );
        }
        assert!(raw_config(&[("DATABASE_URL", URL), ("RMM_CONSOLE_API_DISABLED", "oui")]).is_err());
        let both = raw_config(&[
            ("DATABASE_URL", URL),
            ("RMM_CONSOLE_API_DISABLED", "true"),
            (
                "RMM_CONSOLE_JWKS_URL",
                "https://console.example/api/auth/jwks",
            ),
            ("RMM_JWT_ISSUER", "https://console.example"),
        ]);
        assert!(both.is_err(), "configuration contradictoire refusée");
    }

    #[test]
    fn le_mode_heberge_est_explicite() {
        for unset in [&[][..], &[("RMM_HOSTING_MODE", "  ")][..]] {
            let vars = [&[("DATABASE_URL", URL)], unset].concat();
            assert_eq!(
                config(&vars).expect("config").hosting,
                HostingMode::SelfHosted
            );
        }
        for mode in [HostingMode::SelfHosted, HostingMode::Hosted] {
            let cfg = config(&[("DATABASE_URL", URL), ("RMM_HOSTING_MODE", mode.as_str())]);
            assert_eq!(cfg.expect("config").hosting, mode);
        }
        assert!(config(&[("DATABASE_URL", URL), ("RMM_HOSTING_MODE", "saas")]).is_err());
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
        assert_eq!(cfg.metrics_listen, None, "métriques désactivées par défaut");
        assert_eq!(cfg.identity.data_dir, PathBuf::from(DEFAULT_DATA_DIR));
        assert!(cfg.identity.provided_tls.is_none());
        assert_eq!(cfg.gateway, GatewayConfig::default());
        assert_eq!(cfg.log, "info");
        assert_eq!(cfg.api, None);
        assert_eq!(
            cfg.packages.dir,
            PathBuf::from(DEFAULT_DATA_DIR).join("packages")
        );
        assert_eq!(cfg.packages.public_url, "", "URL relative /packages/…");
        assert_eq!(cfg.scheduler.max_running, 50);
        assert_eq!(cfg.scheduler.max_running_per_org, 40, "réserve de 20 %");
        assert_eq!(cfg.scheduler.artifact_base_url.as_deref(), Some(""));
        assert_eq!(cfg.packages.download_rate, 20 << 20);
        assert_eq!(cfg.packages.max_downloads_per_org, 128);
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
            ("RMM_DATA_DIR", "/srv/rmm"),
        ])
        .expect("config");
        // Servi par l'écouteur agents : URL relative, résolue par l'agent contre son canal de
        // contrôle, même quand l'URL publique du plan agent est connue.
        assert_eq!(derived.packages.public_url, "");
        assert_eq!(derived.scheduler.artifact_base_url.as_deref(), Some(""));
        assert_eq!(derived.packages.dir, PathBuf::from("/srv/rmm/packages"));

        let given = config(&[
            ("DATABASE_URL", URL),
            ("RMM_PACKAGES_PUBLIC_URL", "https://depot.example/"),
            ("RMM_PACKAGES_DIR", "/data/paquets"),
            ("RMM_PACKAGES_MAX_BYTES", "1048576"),
            ("RMM_PACKAGES_QUOTA_BYTES", "10485760"),
            ("RMM_PACKAGES_DOWNLOAD_RATE", "0"),
            ("RMM_PACKAGES_MAX_DOWNLOADS_PER_ORG", "16"),
            ("RMM_SCHEDULER_TICK_SECS", "5"),
            ("RMM_DEPLOY_MAX_CONCURRENT", "20"),
            ("RMM_DEPLOY_RESULT_GRACE_SECS", "900"),
        ])
        .expect("config");
        assert_eq!(
            given.packages,
            PackagesSettings {
                dir: PathBuf::from("/data/paquets"),
                public_url: "https://depot.example".into(),
                max_file_bytes: 1_048_576,
                quota_bytes: 10_485_760,
                download_rate: 0,
                max_downloads_per_org: 16,
            }
        );
        assert_eq!(given.scheduler.tick, Duration::from_secs(5));
        assert_eq!(given.scheduler.max_running, 20);
        assert_eq!(
            given.scheduler.max_running_per_org, 16,
            "suit le plafond global"
        );
        let odd =
            config(&[("DATABASE_URL", URL), ("RMM_DEPLOY_MAX_CONCURRENT", "7")]).expect("config");
        assert_eq!(
            odd.scheduler.max_running_per_org, 5,
            "réserve arrondie au-dessus"
        );
        let two =
            config(&[("DATABASE_URL", URL), ("RMM_DEPLOY_MAX_CONCURRENT", "2")]).expect("config");
        assert_eq!(
            two.scheduler.max_running_per_org, 1,
            "au moins une place réservée"
        );
        let single =
            config(&[("DATABASE_URL", URL), ("RMM_DEPLOY_MAX_CONCURRENT", "1")]).expect("config");
        assert_eq!(single.scheduler.max_running_per_org, 1);
        let per_org = config(&[
            ("DATABASE_URL", URL),
            ("RMM_DEPLOY_MAX_CONCURRENT", "20"),
            ("RMM_DEPLOY_MAX_CONCURRENT_PER_ORG", "20"),
        ])
        .expect("config");
        assert_eq!(per_org.scheduler.max_running_per_org, 20);
        for bad in ["0", "21", "beaucoup"] {
            assert!(
                config(&[
                    ("DATABASE_URL", URL),
                    ("RMM_DEPLOY_MAX_CONCURRENT", "20"),
                    ("RMM_DEPLOY_MAX_CONCURRENT_PER_ORG", bad),
                ])
                .is_err(),
                "{bad}"
            );
        }
        assert_eq!(given.scheduler.result_grace, Duration::from_secs(900));

        for (name, value) in [
            ("RMM_PACKAGES_PUBLIC_URL", "http://depot.example"),
            ("RMM_PACKAGES_MAX_BYTES", "0"),
            ("RMM_PACKAGES_MAX_DOWNLOADS_PER_ORG", "0"),
            ("RMM_PACKAGES_MAX_DOWNLOADS_PER_ORG", "513"),
            ("RMM_SCHEDULER_TICK_SECS", "0"),
            ("RMM_DEPLOY_MAX_CONCURRENT", "0"),
        ] {
            assert!(
                config(&[("DATABASE_URL", URL), (name, value)]).is_err(),
                "{name}={value}"
            );
        }
    }

    #[test]
    fn l_url_de_la_jambe_agent_passe_par_l_ecouteur_agents_ou_se_donne() {
        let cfg = config(&[("DATABASE_URL", URL)]).expect("config");
        assert_eq!(cfg.relay_public_url, "/relay", "chemin résolu par l'agent");

        let given = config(&[
            ("DATABASE_URL", URL),
            ("RMM_RELAY_PUBLIC_URL", "wss://relais.example/relay"),
        ])
        .expect("config");
        assert_eq!(given.relay_public_url, "wss://relais.example/relay");
        assert_eq!(cfg.relay_max_sessions_per_org, 32, "défaut documenté");
        let capped = config(&[
            ("DATABASE_URL", URL),
            ("RMM_RELAY_MAX_SESSIONS_PER_ORG", "8"),
        ])
        .expect("config");
        assert_eq!(capped.relay_max_sessions_per_org, 8);
        for bad in ["0", "257", "beaucoup"] {
            assert!(
                config(&[
                    ("DATABASE_URL", URL),
                    ("RMM_RELAY_MAX_SESSIONS_PER_ORG", bad)
                ])
                .is_err(),
                "{bad}"
            );
        }
        assert!(
            config(&[
                ("DATABASE_URL", URL),
                ("RMM_RELAY_PUBLIC_URL", "http://x/relay")
            ])
            .is_err()
        );
    }

    #[test]
    fn la_duree_maximale_et_l_inactivite_des_sessions_du_relais_se_reglent() {
        let cfg = config(&[("DATABASE_URL", URL)]).expect("config");
        assert_eq!(
            cfg.relay_max_session_duration,
            Duration::from_secs(8 * 3600)
        );
        assert_eq!(cfg.relay_idle_timeout, Duration::from_secs(3600));
        let set = config(&[
            ("DATABASE_URL", URL),
            ("RMM_RELAY_MAX_SESSION_MINUTES", "120"),
            ("RMM_RELAY_IDLE_MINUTES", "15"),
        ])
        .expect("config");
        assert_eq!(set.relay_max_session_duration, Duration::from_secs(7200));
        assert_eq!(set.relay_idle_timeout, Duration::from_secs(900));
        for (name, bad) in [
            ("RMM_RELAY_MAX_SESSION_MINUTES", "0"),
            ("RMM_RELAY_MAX_SESSION_MINUTES", "10081"),
            ("RMM_RELAY_IDLE_MINUTES", "0"),
            ("RMM_RELAY_IDLE_MINUTES", "481"),
            ("RMM_RELAY_IDLE_MINUTES", "jamais"),
        ] {
            assert!(
                config(&[("DATABASE_URL", URL), (name, bad)]).is_err(),
                "{name}={bad}"
            );
        }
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
    fn l_age_maximal_des_cles_jwks_est_borne() {
        let with = |age: Option<&str>| {
            let mut vars = vec![
                ("DATABASE_URL", URL),
                ("RMM_CONSOLE_JWKS_URL", "http://console:3000/api/auth/jwks"),
                ("RMM_JWT_ISSUER", "https://console.example"),
            ];
            vars.extend(age.map(|age| ("RMM_CONSOLE_JWKS_MAX_STALE_SECS", age)));
            config(&vars).map(|cfg| cfg.api.expect("API").jwks_max_stale.as_secs())
        };
        assert_eq!(with(None).expect("défaut"), 900);
        assert_eq!(with(Some("300")).expect("minimum"), 300);
        assert_eq!(with(Some("3600")).expect("maximum"), 3600);
        for refused in ["0", "299", "3601", "-1", "15min"] {
            let error = with(Some(refused)).expect_err(refused).to_string();
            assert!(error.contains("RMM_CONSOLE_JWKS_MAX_STALE_SECS"), "{error}");
        }
    }

    fn mcp_config(vars: &[(&str, &str)]) -> Result<Option<McpSettings>, AppConfigError> {
        let mut all = vec![
            ("DATABASE_URL", URL),
            ("RMM_CONSOLE_JWKS_URL", "http://console:3000/api/auth/jwks"),
            ("RMM_JWT_ISSUER", "https://console.example"),
        ];
        all.extend_from_slice(vars);
        config(&all).map(|cfg| cfg.api.and_then(|api| api.mcp))
    }

    #[test]
    fn sans_ressource_le_serveur_mcp_n_est_pas_monte() {
        assert_eq!(mcp_config(&[]).expect("config"), None);
        let contradictory = mcp_config(&[("RMM_MCP_ALLOWED_CIDRS", "10.0.0.0/8")]);
        assert!(
            matches!(
                contradictory,
                Err(AppConfigError::Invalid {
                    name: "RMM_MCP_RESOURCE",
                    ..
                })
            ),
            "{contradictory:?}"
        );
    }

    #[test]
    fn le_serveur_mcp_se_configure() {
        let mcp = mcp_config(&[("RMM_MCP_RESOURCE", "https://console.example/mcp")])
            .expect("config")
            .expect("MCP");
        assert_eq!(mcp.resource, "https://console.example/mcp");
        assert_eq!(mcp.issuer, "https://console.example");
        assert_eq!(
            mcp.metadata_url,
            "https://console.example/.well-known/oauth-protected-resource/mcp"
        );
        assert!(mcp.allowed_cidrs.is_empty());
        assert_eq!(mcp.allowed_hosts, ["console.example"]);

        let mcp = mcp_config(&[
            ("RMM_MCP_RESOURCE", "https://console.example:8443/mcp"),
            ("RMM_MCP_ISSUER", "https://console.example/api/auth"),
            ("RMM_MCP_ALLOWED_CIDRS", "160.79.104.0/23, 2600:1f00::/24"),
            ("RMM_MCP_ALLOWED_HOSTS", "console.example, rmm.example"),
        ])
        .expect("config")
        .expect("MCP");
        assert_eq!(mcp.issuer, "https://console.example/api/auth");
        assert_eq!(
            mcp.metadata_url,
            "https://console.example:8443/.well-known/oauth-protected-resource/mcp"
        );
        assert_eq!(mcp.allowed_cidrs.len(), 2);
        assert_eq!(mcp.allowed_hosts, ["console.example", "rmm.example"]);

        let local = mcp_config(&[("RMM_MCP_RESOURCE", "http://localhost:3000/mcp")])
            .expect("config")
            .expect("MCP");
        assert_eq!(local.allowed_hosts, ["localhost:3000"]);
    }

    #[test]
    fn une_configuration_mcp_invalide_refuse_le_demarrage() {
        for (name, vars) in [
            (
                "RMM_MCP_ALLOWED_CIDRS",
                vec![
                    ("RMM_MCP_RESOURCE", "https://console.example/mcp"),
                    ("RMM_MCP_ALLOWED_CIDRS", "10.0.0.1/8"),
                ],
            ),
            (
                "RMM_MCP_ALLOWED_CIDRS",
                vec![
                    ("RMM_MCP_RESOURCE", "https://console.example/mcp"),
                    ("RMM_MCP_ALLOWED_CIDRS", "pas-une-plage"),
                ],
            ),
            (
                "RMM_MCP_RESOURCE",
                vec![("RMM_MCP_RESOURCE", "http://console.example/mcp")],
            ),
            (
                "RMM_MCP_RESOURCE",
                vec![("RMM_MCP_RESOURCE", "https://console.example")],
            ),
            (
                "RMM_MCP_RESOURCE",
                vec![("RMM_MCP_RESOURCE", "https://console.example/mcp?x=1")],
            ),
            (
                "RMM_MCP_RESOURCE",
                vec![("RMM_MCP_RESOURCE", "console.example/mcp")],
            ),
        ] {
            let result = mcp_config(&vars);
            assert!(
                matches!(&result, Err(AppConfigError::Invalid { name: n, .. }) if *n == name),
                "{vars:?} : {result:?}"
            );
        }
    }

    #[test]
    fn un_jwks_en_clair_n_est_admis_que_sur_le_reseau_interne() {
        let with = |url: &str, allow: Option<&str>| {
            let mut vars = vec![
                ("DATABASE_URL", URL),
                ("RMM_CONSOLE_JWKS_URL", url),
                ("RMM_JWT_ISSUER", "https://console.example"),
            ];
            if let Some(allow) = allow {
                vars.push(("RMM_CONSOLE_JWKS_ALLOW_HTTP", allow));
            }
            config(&vars)
        };
        // Valeur de deploy/compose/docker-compose.yml, inchangée.
        let compose = with("http://console:3000/api/auth/jwks", None).expect("compose");
        let api = compose.api.expect("API");
        assert_eq!(api.jwks_url, "http://console:3000/api/auth/jwks");
        assert!(!api.jwks_allow_http);
        assert!(with("http://127.0.0.1:3000/api/auth/jwks", None).is_ok());

        let public = with("http://console.example/api/auth/jwks", None).expect_err("refus");
        assert!(
            matches!(
                public,
                AppConfigError::Invalid {
                    name: "RMM_CONSOLE_JWKS_URL",
                    ..
                }
            ),
            "{public}"
        );
        assert!(
            public.to_string().contains("RMM_CONSOLE_JWKS_ALLOW_HTTP"),
            "le refus dit comment l'accepter : {public}"
        );
        for no in ["false", "0"] {
            assert!(with("http://console.example/api/auth/jwks", Some(no)).is_err());
        }
        for yes in ["true", "1"] {
            let accepted = with("http://console.example/api/auth/jwks", Some(yes))
                .expect("acceptation explicite");
            assert!(accepted.api.expect("API").jwks_allow_http);
        }
        assert!(with("http://console.example/api/auth/jwks", Some("oui")).is_err());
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
    fn l_ecouteur_des_metriques_est_distinct_des_deux_plans() {
        let cfg = config(&[
            ("DATABASE_URL", URL),
            ("RMM_METRICS_LISTEN", "172.30.0.30:9464"),
        ])
        .expect("config");
        assert_eq!(
            cfg.metrics_listen,
            Some("172.30.0.30:9464".parse().expect("adresse"))
        );
        for value in ["0.0.0.0:8443", "127.0.0.1:8080", "9464"] {
            assert!(
                config(&[("DATABASE_URL", URL), ("RMM_METRICS_LISTEN", value)]).is_err(),
                "{value}"
            );
        }
    }

    #[test]
    fn l_erreur_ne_montre_pas_le_mot_de_passe_de_la_base() {
        let err = config(&[("DATABASE_URL", "mysql://u:secret-de-test@h/db")]).expect_err("refus");
        assert!(!err.to_string().contains("secret-de-test"));
    }
}
