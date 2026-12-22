//! État partagé des gestionnaires : base, vérificateur de jetons, passerelle des agents, relais,
//! dépôt de paquets, configuration.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use rmm_server_auth::{AuthError, Claims, JwksFetcher, JwksVerifier, McpClaims};
use rmm_server_core::ip::TrustedProxies;
use rmm_server_core::store::PackageStore;
use rmm_server_core::{AgentHub, Database, HostingMode};
use rmm_server_relay::Relay;
use time::OffsetDateTime;

/// Vérification d'un jeton Better Auth, en objet (le vérificateur de `rmm-server-auth` est générique
/// sur sa source de JWKS).
pub trait TokenVerifier: Send + Sync + 'static {
    fn verify<'a>(
        &'a self,
        token: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Claims, AuthError>> + Send + 'a>>;
}

impl<F: JwksFetcher + 'static> TokenVerifier for JwksVerifier<F> {
    fn verify<'a>(
        &'a self,
        token: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Claims, AuthError>> + Send + 'a>> {
        Box::pin(JwksVerifier::verify(self, token))
    }
}

/// Vérification d'un jeton d'accès du serveur MCP (ADR 0018), en objet. Le vérificateur est un
/// second `JwksVerifier` sur le même JWKS, configuré avec l'émetteur OAuth et la ressource MCP.
pub trait McpTokenVerifier: Send + Sync + 'static {
    fn verify_mcp<'a>(
        &'a self,
        token: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<McpClaims, AuthError>> + Send + 'a>>;
}

impl<F: JwksFetcher + 'static> McpTokenVerifier for JwksVerifier<F> {
    fn verify_mcp<'a>(
        &'a self,
        token: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<McpClaims, AuthError>> + Send + 'a>> {
        Box::pin(JwksVerifier::verify_mcp(self, token))
    }
}

/// Configuration de l'API, fournie par le binaire.
#[derive(Debug, Clone)]
pub struct ApiConfig {
    /// URL publique du plan agent (`wss://agents.<domaine>`), donnée à l'installation d'un agent.
    pub agent_url: Option<String>,
    /// Empreinte SHA-256 du certificat du plan agent, épinglée par l'agent (S3).
    pub server_cert_fingerprint: Option<String>,
    /// Délai de réponse d'un agent à une requête (page de journal d'événements).
    pub agent_request_timeout: Duration,
    /// Nombre maximal d'événements d'un export (lot 3 critère 4).
    pub export_max_records: u32,
    /// Volume maximal, en octets, des champs texte cumulés des événements d'un export (#114). Au-delà,
    /// l'export échoue (`422 export_too_large`) : un agent ne fait pas grossir la mémoire du serveur
    /// sans limite. Le pic réel vaut deux à trois fois ce volume (copie CSV ou JSON de la réponse).
    pub export_max_bytes: usize,
    /// Durée maximale d'un export, toutes pages comprises (#114). Au-delà, l'export échoue
    /// (`504 export_timeout`) ; la route est exclue du délai de requête commun.
    pub export_timeout: Duration,
    /// Exports de journal simultanés au plus par organisation (#303).
    pub export_max_per_org: usize,
    /// Exports de journal simultanés au plus pour l'instance (#303) : la mémoire tenue par les
    /// exports reste sous ce nombre × [`Self::export_max_bytes`] (× 2 à 3 au pic).
    pub export_max_concurrent: usize,
    /// Taille maximale d'un fichier transféré (lot 6), en octets. L'agent a son propre plafond
    /// (`rmm_protocol::files::MAX_TRANSFER_BYTES`), plus haut.
    pub max_file_transfer_bytes: u64,
    /// Démarrage du processus (écran « Serveur » : disponibilité).
    pub started_at: Option<std::time::SystemTime>,
    /// Validité du certificat du plan agent, si elle se lit.
    pub server_cert_validity: Option<CertificateValidity>,
    /// Certificat du plan agent fourni par l'exploitant (`RMM_AGENT_TLS_CERT`) plutôt que généré.
    pub server_cert_provided: bool,
    /// Écouteur des métriques Prometheus activé (`RMM_METRICS_LISTEN`).
    pub metrics_enabled: bool,
    /// Mode d'exploitation (`RMM_HOSTING_MODE`) : l'usage facturable n'est servi qu'en mode hébergé.
    pub hosting: HostingMode,
}

/// Période de validité d'un certificat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CertificateValidity {
    pub not_before: OffsetDateTime,
    pub not_after: OffsetDateTime,
}

impl Default for ApiConfig {
    fn default() -> Self {
        Self {
            agent_url: None,
            server_cert_fingerprint: None,
            agent_request_timeout: Duration::from_secs(30),
            export_max_records: 10_000,
            export_max_bytes: 64 * 1024 * 1024,
            export_timeout: Duration::from_secs(5 * 60),
            export_max_per_org: 2,
            export_max_concurrent: 4,
            max_file_transfer_bytes: 2 * 1024 * 1024 * 1024,
            started_at: None,
            server_cert_validity: None,
            server_cert_provided: false,
            metrics_enabled: false,
            hosting: HostingMode::default(),
        }
    }
}

/// Dépôt de paquets (lot 5) : où écrire les fichiers reçus, et leurs limites.
#[derive(Debug, Clone)]
pub struct PackageRepository {
    pub store: PackageStore,
    /// Taille maximale d'un fichier.
    pub max_file_bytes: u64,
    /// Quota par organisation (versions non retirées).
    pub quota_bytes: u64,
    /// Bornes des dépôts en cours (#281).
    pub uploads: UploadLimits,
}

/// Bornes des dépôts de fichiers de paquets en cours (#281) : leur nombre, et le temps qu'un envoi
/// peut tenir un fichier temporaire. Les octets réservés par un dépôt en cours comptent au quota de
/// l'organisation jusqu'à sa fin.
#[derive(Debug, Clone, Copy)]
pub struct UploadLimits {
    /// Dépôts simultanés au plus par organisation.
    pub per_org: usize,
    /// Dépôts simultanés au plus pour l'instance.
    pub total: usize,
    /// Délai au plus entre deux morceaux du corps : au-delà, le dépôt est abandonné.
    pub idle_timeout: Duration,
    /// Durée au plus d'un dépôt.
    pub max_duration: Duration,
}

impl Default for UploadLimits {
    fn default() -> Self {
        Self {
            per_org: 2,
            total: 8,
            idle_timeout: Duration::from_secs(60),
            max_duration: Duration::from_secs(2 * 60 * 60),
        }
    }
}

/// État de l'API. Clonable à faible coût.
#[derive(Clone)]
pub struct ApiState {
    inner: Arc<Inner>,
}

#[derive(Clone)]
struct Inner {
    db: Database,
    verifier: Arc<dyn TokenVerifier>,
    hub: Arc<dyn AgentHub>,
    trusted_proxies: TrustedProxies,
    config: ApiConfig,
    relay: Relay,
    packages: Option<PackageRepository>,
    /// Sessions de dépannage visuel des agents IA ouvertes (ADR 0022).
    ai_desktop: Arc<crate::ai_desktop::AiDesktopSessions>,
    /// Compteurs des refus audités, pour en borner l'écriture (#31).
    denials: Arc<crate::denials::DenialThrottle>,
    /// Exports de journal en cours : un seul à la fois par machine (#114), plafonnés par
    /// organisation et pour l'instance (#303).
    exports: Arc<crate::routes::eventlogs::ExportSlots>,
    /// Dépôts de fichiers de paquets en cours : octets réservés et nombre (#281).
    uploads: Arc<crate::routes::packages::UploadSlots>,
}

impl ApiState {
    pub fn new(
        db: Database,
        verifier: Arc<dyn TokenVerifier>,
        hub: Arc<dyn AgentHub>,
        trusted_proxies: TrustedProxies,
        config: ApiConfig,
    ) -> Self {
        // Relais par défaut (jambe agent servie par l'écouteur agents) ; le binaire donne le sien
        // par `with_relay`, partagé avec l'écouteur de la jambe agent.
        let exports = Arc::new(crate::routes::eventlogs::ExportSlots::new(
            config.export_max_per_org,
            config.export_max_concurrent,
        ));
        let relay = Relay::with_default_config(
            Arc::new(db.clone()),
            Arc::new(db.clone()),
            Arc::clone(&hub),
        );
        Self {
            inner: Arc::new(Inner {
                db,
                verifier,
                hub,
                trusted_proxies,
                config,
                relay,
                packages: None,
                ai_desktop: Arc::default(),
                denials: Arc::default(),
                exports,
                uploads: Arc::new(crate::routes::packages::UploadSlots::new(
                    UploadLimits::default(),
                )),
            }),
        }
    }

    /// Remplace le relais des sessions interactives (terminal).
    pub fn with_relay(self, relay: Relay) -> Self {
        let mut inner = (*self.inner).clone();
        inner.relay = relay;
        Self {
            inner: Arc::new(inner),
        }
    }

    /// Branche le dépôt de paquets (lot 5). Sans lui, le dépôt de fichiers répond `503`.
    pub fn with_packages(self, packages: PackageRepository) -> Self {
        let mut inner = (*self.inner).clone();
        inner.uploads = Arc::new(crate::routes::packages::UploadSlots::new(packages.uploads));
        inner.packages = Some(packages);
        Self {
            inner: Arc::new(inner),
        }
    }

    /// Dépôts de fichiers de paquets en cours (#281).
    pub(crate) fn uploads(&self) -> &crate::routes::packages::UploadSlots {
        &self.inner.uploads
    }

    /// Exports de journaux en cours (#114, #303).
    pub(crate) fn exports(&self) -> &crate::routes::eventlogs::ExportSlots {
        &self.inner.exports
    }

    /// Compteurs des refus audités (#31).
    pub(crate) fn denials(&self) -> &crate::denials::DenialThrottle {
        &self.inner.denials
    }

    /// Dépôt de paquets, s'il est branché.
    pub fn packages(&self) -> Option<&PackageRepository> {
        self.inner.packages.as_ref()
    }

    /// Relais des sessions interactives.
    pub fn relay(&self) -> &Relay {
        &self.inner.relay
    }

    /// Sessions de dépannage visuel des agents IA ouvertes.
    pub(crate) fn ai_desktop(&self) -> &crate::ai_desktop::AiDesktopSessions {
        &self.inner.ai_desktop
    }

    pub fn db(&self) -> &Database {
        &self.inner.db
    }

    pub(crate) fn verifier(&self) -> &dyn TokenVerifier {
        self.inner.verifier.as_ref()
    }

    pub fn hub(&self) -> &Arc<dyn AgentHub> {
        &self.inner.hub
    }

    pub(crate) fn trusted_proxies(&self) -> &TrustedProxies {
        &self.inner.trusted_proxies
    }

    pub fn config(&self) -> &ApiConfig {
        &self.inner.config
    }
}
