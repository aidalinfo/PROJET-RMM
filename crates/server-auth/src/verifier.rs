//! Vérificateur de jetons : JWS compact signé EdDSA, clé choisie par `kid` dans un JWKS en cache.
//!
//! Cache du JWKS (ADR 0040) : rafraîchi toutes les [`VerifierConfig::cache_ttl`] ; si la console ne
//! répond plus, les clés connues servent encore, **au plus** jusqu'à
//! [`VerifierConfig::max_stale_age`] après le dernier rafraîchissement **réussi**. Au-delà, tout jeton
//! est refusé ([`AuthError::JwksUnavailable`]) jusqu'au retour du JWKS.
//! [`JwksVerifier::invalidate`] oublie les clés sans attendre (révocation d'urgence).

use std::collections::HashMap;
use std::sync::{MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use tokio::sync::Mutex;
// Horloge de tokio : celle du système en production, contrôlée dans les tests.
use tokio::time::Instant;

use crate::claims::{Claims, RawClaims, TimeRules};
use crate::error::AuthError;
use crate::jwks::{JwksFetcher, parse_jwks};
use crate::mcp::{McpClaims, RawMcpClaims};

/// Seul algorithme accepté : celui qu'émet le plugin `jwt` de Better Auth par défaut (Ed25519).
const ALLOWED_ALG: &str = "EdDSA";

/// Âge maximal par défaut des clés en fonctionnement dégradé (ADR 0040).
pub const DEFAULT_JWKS_MAX_STALE_AGE: Duration = Duration::from_secs(15 * 60);
/// Durée de vie du JWKS en cache avant rafraîchissement ; `max_stale_age` ne descend pas dessous.
pub const JWKS_CACHE_TTL: Duration = Duration::from_secs(300);

/// Durée de vie maximale d'un jeton, de `iat` à `exp` : exactement celle que signe la console pour l'API
/// (`API_TOKEN_TTL_SECONDS`) et pour le serveur MCP (`MCP_ACCESS_TOKEN_TTL_SECONDS`). Allonger l'une
/// demande de relever ce plafond d'abord (ADR 0040).
pub const MAX_TOKEN_LIFETIME: Duration = Duration::from_secs(300);

/// Paramètres de vérification.
#[derive(Debug, Clone)]
pub struct VerifierConfig {
    /// Émetteur attendu (`iss`), égal au `jwt.issuer` de la console.
    pub issuer: String,
    /// Audience attendue (`aud`), égale au `jwt.audience` de la console.
    pub audience: String,
    /// Tolérance d'horloge appliquée à `exp`, `nbf` et `iat`.
    pub leeway: Duration,
    /// Durée de vie maximale d'un jeton (`exp` − `iat`), `iat` étant exigé : borne ce qu'une clé volée
    /// peut signer, donc ce qui survit à sa révocation (une session du relais tient jusqu'à `exp`).
    pub max_token_lifetime: Duration,
    /// Durée de vie du JWKS en cache avant rafraîchissement.
    pub cache_ttl: Duration,
    /// Délai minimal entre deux rafraîchissements forcés par un `kid` inconnu : sans cette borne,
    /// n'importe qui ferait interroger la console à chaque requête avec des `kid` au hasard.
    pub min_refresh_interval: Duration,
    /// Âge maximal des clés, compté depuis le dernier rafraîchissement **réussi**. Atteint, elles ne
    /// servent plus : borne le temps pendant lequel une clé retirée reste acceptée quand le JWKS est
    /// injoignable.
    pub max_stale_age: Duration,
    /// Délai minimal entre une tentative échouée (ou abandonnée) et la suivante, quelle qu'en soit la
    /// cause : une console en panne n'est pas interrogée à chaque requête.
    pub retry_interval: Duration,
}

impl VerifierConfig {
    /// Configuration par défaut : tolérance 10 s, jetons de 5 min au plus (ceux de la console), cache
    /// 5 min, rafraîchissement forcé au plus toutes les 30 s, clés de 15 min au plus en fonctionnement
    /// dégradé, nouvelle tentative 10 s après un échec.
    pub fn new(issuer: impl Into<String>, audience: impl Into<String>) -> Self {
        Self {
            issuer: issuer.into(),
            audience: audience.into(),
            leeway: Duration::from_secs(10),
            max_token_lifetime: MAX_TOKEN_LIFETIME,
            cache_ttl: JWKS_CACHE_TTL,
            min_refresh_interval: Duration::from_secs(30),
            max_stale_age: DEFAULT_JWKS_MAX_STALE_AGE,
            retry_interval: Duration::from_secs(10),
        }
    }
}

/// Clés connues et dates de leur obtention. `last_success` et `last_attempt` sont distincts : un échec
/// ne rajeunit jamais les clés.
#[derive(Debug, Default)]
struct KeyCache {
    keys: HashMap<String, VerifyingKey>,
    /// Début du dernier rafraîchissement réussi : l'âge des clés se compte d'ici.
    last_success: Option<Instant>,
    /// Même instant à l'horloge murale, pour les métriques.
    last_success_at: Option<SystemTime>,
    /// Dernière tentative (son début, puis sa fin si elle échoue).
    last_attempt: Option<Instant>,
    /// La dernière tentative n'a pas abouti (échec, ou requête abandonnée en cours de route).
    last_attempt_failed: bool,
    last_forced_refresh: Option<Instant>,
    /// Incrémentée par [`JwksVerifier::invalidate`] : un téléchargement commencé avant est jeté.
    generation: u64,
    refreshes_ok: u64,
    refreshes_failed: u64,
}

impl KeyCache {
    fn age(&self, now: Instant) -> Option<Duration> {
        self.last_success.map(|at| now.duration_since(at))
    }

    fn younger_than(&self, limit: Duration, now: Instant) -> bool {
        self.age(now).is_some_and(|age| age < limit)
    }
}

/// État du cache JWKS d'un vérificateur, pour les métriques : ni clé, ni `kid`, ni jeton.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JwksStatus {
    /// Dernier rafraîchissement réussi ; `None` avant le premier et après une invalidation.
    pub last_success_at: Option<SystemTime>,
    /// La dernière tentative a échoué : les clés vieillissent, ou il n'y en a pas.
    pub degraded: bool,
    /// Des clés assez récentes sont en cache.
    pub usable: bool,
    /// Rafraîchissements réussis depuis le démarrage.
    pub refreshes_ok: u64,
    /// Rafraîchissements échoués depuis le démarrage.
    pub refreshes_failed: u64,
}

/// Vérifie localement les jetons Better Auth contre un JWKS mis en cache.
#[derive(Debug)]
pub struct JwksVerifier<F> {
    fetcher: F,
    config: VerifierConfig,
    /// Jamais tenu pendant un téléchargement.
    cache: std::sync::Mutex<KeyCache>,
    /// Un seul téléchargement à la fois.
    refresh_gate: Mutex<()>,
}

#[derive(Debug, Deserialize)]
struct Header {
    alg: String,
    #[serde(default)]
    typ: Option<String>,
    #[serde(default)]
    kid: Option<String>,
    #[serde(default)]
    crit: Option<serde_json::Value>,
}

/// Type de jeton attendu par la vérification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokenType {
    /// Jeton de l'API de la console (plugin `jwt`) : tout `typ` sauf `at+jwt`.
    Api,
    /// Jeton d'accès OAuth (RFC 9068) : `typ` = `at+jwt` exigé.
    OAuthAccess,
}

/// `typ` d'un jeton d'accès OAuth (RFC 9068 §2.1) : `at+jwt`, ou `application/at+jwt`, sans casse.
fn is_access_token_type(typ: &str) -> bool {
    let typ = typ.to_ascii_lowercase();
    typ == "at+jwt" || typ == "application/at+jwt"
}

/// Segments d'un JWS compact.
struct Jws<'a> {
    header: &'a str,
    payload: &'a str,
    signature: &'a str,
    signing_input: &'a str,
}

fn split_jws(token: &str) -> Result<Jws<'_>, AuthError> {
    let parts: Vec<&str> = token.split('.').collect();
    let &[header, payload, signature] = parts.as_slice() else {
        return Err(AuthError::Malformed("pas un JWS compact en trois segments"));
    };
    if header.is_empty() || payload.is_empty() {
        return Err(AuthError::Malformed("segment vide"));
    }
    let signing_input = &token[..header.len() + 1 + payload.len()];
    Ok(Jws {
        header,
        payload,
        signature,
        signing_input,
    })
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

impl<F: JwksFetcher> JwksVerifier<F> {
    /// Construit un vérificateur ; le JWKS est récupéré à la première vérification.
    pub fn new(fetcher: F, config: VerifierConfig) -> Self {
        Self {
            fetcher,
            config,
            cache: std::sync::Mutex::new(KeyCache::default()),
            refresh_gate: Mutex::new(()),
        }
    }

    /// Vérifie signature, émetteur, audience et dates, puis rend les revendications typées.
    ///
    /// Le refus d'une requête sans organisation active (C1) reste à l'appelant, via
    /// [`Claims::require_org`].
    pub async fn verify(&self, token: &str) -> Result<Claims, AuthError> {
        let payload = self.verified_payload(token, TokenType::Api).await?;
        let raw: RawClaims = serde_json::from_slice(&payload)
            .map_err(|e| AuthError::InvalidClaims(e.to_string()))?;
        raw.validate(
            &self.config.issuer,
            &self.config.audience,
            self.time_rules(),
        )
    }

    /// Vérifie un jeton d'accès du serveur MCP (ADR 0018) : même contrôle de signature, d'émetteur,
    /// d'audience et de dates que [`JwksVerifier::verify`] — l'audience attendue est celle de la
    /// configuration, c'est-à-dire la ressource MCP —, puis rend les revendications propres au MCP.
    pub async fn verify_mcp(&self, token: &str) -> Result<McpClaims, AuthError> {
        let payload = self.verified_payload(token, TokenType::OAuthAccess).await?;
        let raw: RawMcpClaims = serde_json::from_slice(&payload)
            .map_err(|e| AuthError::InvalidClaims(e.to_string()))?;
        raw.validate(
            &self.config.issuer,
            &self.config.audience,
            self.time_rules(),
        )
    }

    fn time_rules(&self) -> TimeRules {
        let secs = |duration: Duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX);
        TimeRules {
            now: unix_now(),
            leeway: secs(self.config.leeway),
            max_lifetime: secs(self.config.max_token_lifetime),
        }
    }

    /// Charge utile d'un JWS compact dont l'en-tête et la signature ont été vérifiés (algorithme,
    /// `kid`, clé du JWKS). Les revendications restent à contrôler par l'appelant.
    async fn verified_payload(&self, token: &str, kind: TokenType) -> Result<Vec<u8>, AuthError> {
        let jws = split_jws(token)?;
        let header = URL_SAFE_NO_PAD
            .decode(jws.header)
            .map_err(|_| AuthError::Malformed("en-tête non base64url"))?;
        let header: Header = serde_json::from_slice(&header)
            .map_err(|_| AuthError::Malformed("en-tête illisible"))?;
        if header.alg != ALLOWED_ALG {
            return Err(AuthError::UnsupportedAlgorithm(header.alg));
        }
        if header.crit.is_some() {
            return Err(AuthError::UnsupportedCritical);
        }
        // RFC 9068 : un jeton d'accès OAuth porte `typ: at+jwt`, et seul lui est accepté par le
        // serveur MCP ; l'API de la console refuse ce type (pas de confusion entre les deux jetons,
        // en plus de l'audience).
        let access_token = header.typ.as_deref().is_some_and(is_access_token_type);
        if access_token != (kind == TokenType::OAuthAccess) {
            return Err(AuthError::InvalidType);
        }
        let kid = header.kid.ok_or(AuthError::MissingKid)?;
        let signature = URL_SAFE_NO_PAD
            .decode(jws.signature)
            .map_err(|_| AuthError::Malformed("signature non base64url"))?;
        let signature = Signature::from_slice(&signature)
            .map_err(|_| AuthError::Malformed("signature de longueur invalide"))?;

        let key = self.key(&kid).await?;
        key.verify_strict(jws.signing_input.as_bytes(), &signature)
            .map_err(|_| AuthError::InvalidSignature)?;

        URL_SAFE_NO_PAD
            .decode(jws.payload)
            .map_err(|_| AuthError::Malformed("charge utile non base64url"))
    }

    /// Oublie immédiatement toutes les clés, puis relit le JWKS (révocation d'urgence, ADR 0040).
    ///
    /// Dès l'appel, plus aucune clé connue n'est acceptée, y compris celles d'un téléchargement déjà en
    /// cours. Si la relecture échoue, les jetons sont refusés jusqu'à ce qu'elle aboutisse : aucun repli
    /// sur les anciennes clés.
    pub async fn invalidate(&self) -> Result<(), AuthError> {
        {
            let mut cache = self.cache();
            *cache = KeyCache {
                generation: cache.generation.wrapping_add(1),
                refreshes_ok: cache.refreshes_ok,
                refreshes_failed: cache.refreshes_failed,
                ..KeyCache::default()
            };
        }
        let _gate = self.refresh_gate.lock().await;
        self.refresh().await
    }

    /// État du cache, pour les métriques.
    pub fn status(&self) -> JwksStatus {
        let cache = self.cache();
        JwksStatus {
            last_success_at: cache.last_success_at,
            degraded: cache.last_attempt_failed,
            usable: cache.younger_than(self.config.max_stale_age, Instant::now()),
            refreshes_ok: cache.refreshes_ok,
            refreshes_failed: cache.refreshes_failed,
        }
    }

    fn cache(&self) -> MutexGuard<'_, KeyCache> {
        // Chaque section critique laisse le cache cohérent : un verrou empoisonné se reprend.
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Clé désignée par `kid` : cache, rafraîchissement à expiration, puis un rafraîchissement forcé
    /// (borné dans le temps) si le `kid` est inconnu — cas d'une rotation de clé côté console.
    async fn key(&self, kid: &str) -> Result<VerifyingKey, AuthError> {
        // Clé connue mais à rafraîchir : utilisable si une autre requête s'en charge déjà.
        let aging = {
            let cache = self.cache();
            let now = Instant::now();
            let known = cache
                .keys
                .get(kid)
                .copied()
                .filter(|_| cache.younger_than(self.config.max_stale_age, now));
            match known {
                Some(key) if cache.younger_than(self.config.cache_ttl, now) => return Ok(key),
                known => known,
            }
        };
        let _gate = match aging {
            Some(key) => match self.refresh_gate.try_lock() {
                Ok(gate) => gate,
                Err(_) => return Ok(key),
            },
            None => self.refresh_gate.lock().await,
        };

        let refreshed = if self.claim_attempt(kid) {
            self.refresh().await
        } else {
            Ok(())
        };

        let mut cache = self.cache();
        if !cache.younger_than(self.config.max_stale_age, Instant::now()) {
            cache.keys.clear();
            return Err(refreshed.err().unwrap_or(AuthError::JwksUnavailable));
        }
        match (cache.keys.get(kid), refreshed) {
            (Some(key), _) => Ok(*key),
            (None, Err(error)) => Err(error),
            (None, Ok(())) => Err(AuthError::UnknownKid(kid.to_owned())),
        }
    }

    /// Faut-il télécharger le JWKS pour `kid` ? À appeler sous `refresh_gate` : l'état a pu changer
    /// pendant l'attente. Retient l'heure d'un rafraîchissement forcé.
    fn claim_attempt(&self, kid: &str) -> bool {
        let mut cache = self.cache();
        let now = Instant::now();
        let elapsed =
            |at: Option<Instant>, limit| at.is_none_or(|at| now.duration_since(at) >= limit);
        if cache.last_attempt_failed && !elapsed(cache.last_attempt, self.config.retry_interval) {
            return false;
        }
        if !cache.younger_than(self.config.cache_ttl, now) {
            return true;
        }
        if cache.keys.contains_key(kid)
            || !elapsed(cache.last_forced_refresh, self.config.min_refresh_interval)
        {
            return false;
        }
        cache.last_forced_refresh = Some(now);
        true
    }

    /// Télécharge et analyse le JWKS ; ne remplace les clés qu'en cas de succès. À appeler sous
    /// `refresh_gate`.
    async fn refresh(&self) -> Result<(), AuthError> {
        let started = Instant::now();
        let started_at = SystemTime::now();
        let generation = {
            let mut cache = self.cache();
            // Tenue pour échouée jusqu'à preuve du contraire : une requête abandonnée pendant le
            // téléchargement compte aussi dans `retry_interval`.
            cache.last_attempt = Some(started);
            cache.last_attempt_failed = true;
            cache.generation
        };
        let result = match self.fetcher.fetch().await {
            Ok(json) => parse_jwks(&json),
            Err(error) => Err(error),
        };

        let mut cache = self.cache();
        if cache.generation != generation {
            // Invalidé entre-temps : ce document peut encore porter la clé révoquée.
            return Err(AuthError::JwksUnavailable);
        }
        match result {
            Ok(keys) => {
                cache.keys = keys;
                cache.last_success = Some(started);
                cache.last_success_at = Some(started_at);
                cache.last_attempt_failed = false;
                cache.refreshes_ok = cache.refreshes_ok.saturating_add(1);
                Ok(())
            }
            Err(error) => {
                let now = Instant::now();
                cache.last_attempt = Some(now);
                cache.refreshes_failed = cache.refreshes_failed.saturating_add(1);
                // Nature de l'erreur seulement : un corps JWKS invalide n'est pas recopié au journal.
                tracing::warn!(
                    reason = error.kind(),
                    keys_age_secs = cache.age(now).map(|age| age.as_secs()),
                    max_stale_secs = self.config.max_stale_age.as_secs(),
                    "JWKS non rafraîchi"
                );
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::{Value, json};

    use super::*;
    use crate::claims::OrgId;
    use crate::jwks::StaticJwks;

    const ISS: &str = "https://console.rmm.test";
    const AUD: &str = "rmm-server";

    fn b64(bytes: &[u8]) -> String {
        URL_SAFE_NO_PAD.encode(bytes)
    }

    fn new_key() -> SigningKey {
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).expect("aléa");
        SigningKey::from_bytes(&seed)
    }

    fn sign(key: &SigningKey, header: &Value, payload: &Value) -> String {
        let input = format!(
            "{}.{}",
            b64(header.to_string().as_bytes()),
            b64(payload.to_string().as_bytes())
        );
        let signature = key.sign(input.as_bytes());
        format!("{input}.{}", b64(&signature.to_bytes()))
    }

    fn payload() -> Value {
        let now = unix_now();
        json!({
            "sub": "u1",
            "email": "operateur@rmm.test",
            "role": "user",
            "org_id": "o1",
            "org_role": "owner",
            "iss": ISS,
            "aud": AUD,
            "iat": now,
            "exp": now + 300,
        })
    }

    fn with(mut payload: Value, field: &str, value: Value) -> Value {
        payload[field] = value;
        payload
    }

    fn token(key: &SigningKey, kid: &str, payload: &Value) -> String {
        sign(key, &json!({ "alg": "EdDSA", "kid": kid }), payload)
    }

    fn jwks(keys: &[(&str, &SigningKey)]) -> String {
        let keys: Vec<Value> = keys
            .iter()
            .map(|(kid, key)| {
                json!({
                    "kty": "OKP",
                    "crv": "Ed25519",
                    "alg": "EdDSA",
                    "x": b64(key.verifying_key().as_bytes()),
                    "kid": kid,
                })
            })
            .collect();
        json!({ "keys": keys }).to_string()
    }

    fn verifier(jwks: String) -> JwksVerifier<StaticJwks> {
        JwksVerifier::new(StaticJwks::new(jwks), VerifierConfig::new(ISS, AUD))
    }

    /// Rend successivement chaque document, puis le dernier, et compte les appels.
    struct SequenceFetcher {
        responses: Vec<String>,
        calls: Arc<AtomicUsize>,
    }

    impl JwksFetcher for SequenceFetcher {
        async fn fetch(&self) -> Result<Vec<u8>, AuthError> {
            let call = self.calls.fetch_add(1, Ordering::SeqCst);
            let index = call.min(self.responses.len() - 1);
            Ok(self.responses[index].clone().into_bytes())
        }
    }

    #[tokio::test]
    async fn jeton_valide() {
        let key = new_key();
        let claims = verifier(jwks(&[("k1", &key)]))
            .verify(&token(&key, "k1", &payload()))
            .await
            .expect("jeton valide");
        assert_eq!(claims.user_id, "u1");
        assert_eq!(claims.email, "operateur@rmm.test");
        assert_eq!(claims.user_role.as_deref(), Some("user"));
        assert_eq!(claims.org_id, Some(OrgId::new("o1")));
        assert_eq!(claims.org_role.as_deref(), Some("owner"));
        let org = claims.require_org().expect("organisation active");
        assert_eq!(org.org_id.as_str(), "o1");
    }

    #[tokio::test]
    async fn jeton_mcp_verifie_contre_la_ressource_mcp() {
        const RESOURCE: &str = "https://console.rmm.test/mcp";
        let key = new_key();
        let mcp = JwksVerifier::new(
            StaticJwks::new(jwks(&[("k1", &key)])),
            VerifierConfig::new(ISS, RESOURCE),
        );
        // Forme émise par `@better-auth/oauth-provider` 1.7.28 : `typ: at+jwt`, `aud` en tableau.
        let mcp_payload = with(
            payload(),
            "aud",
            json!([
                RESOURCE,
                "https://console.rmm.test/api/auth/oauth2/userinfo"
            ]),
        );
        let mcp_payload = with(
            mcp_payload,
            "orgs",
            json!([{ "id": "o1", "role": "owner" }]),
        );
        let mcp_payload = with(mcp_payload, "azp", json!("client-claude"));
        let mcp_payload = with(mcp_payload, "client_id", json!("client-claude"));
        let mcp_payload = with(mcp_payload, "sid", json!("s1"));
        let mcp_payload = with(mcp_payload, "jti", json!("j1"));
        let at_jwt = |payload: &Value| {
            sign(
                &key,
                &json!({ "typ": "at+jwt", "alg": "EdDSA", "kid": "k1" }),
                payload,
            )
        };
        let claims = mcp
            .verify_mcp(&at_jwt(&mcp_payload))
            .await
            .expect("jeton MCP valide");
        assert_eq!(claims.orgs.len(), 1);
        assert_eq!(claims.orgs[0].id, OrgId::new("o1"));
        assert_eq!(claims.client_id, "client-claude");

        // Jeton de l'API de la console (aud = rmm-server) présenté au serveur MCP : refusé (type,
        // puis audience).
        let console = mcp.verify_mcp(&token(&key, "k1", &payload())).await;
        assert_eq!(console, Err(AuthError::InvalidType));
        let console_typed = mcp.verify_mcp(&at_jwt(&payload())).await;
        assert_eq!(console_typed, Err(AuthError::InvalidAudience));
        // Jeton MCP présenté à l'API de la console : refusé (type, puis audience).
        let api = verifier(jwks(&[("k1", &key)]))
            .verify(&at_jwt(&mcp_payload))
            .await;
        assert_eq!(api, Err(AuthError::InvalidType));
        let untyped = verifier(jwks(&[("k1", &key)]))
            .verify(&token(&key, "k1", &mcp_payload))
            .await;
        assert_eq!(untyped, Err(AuthError::InvalidAudience));
        // Jeton MCP sans `typ: at+jwt` : refusé, même bien signé et d'audience correcte.
        let without_type = mcp.verify_mcp(&token(&key, "k1", &mcp_payload)).await;
        assert_eq!(without_type, Err(AuthError::InvalidType));
        let jwt_type = sign(
            &key,
            &json!({ "typ": "JWT", "alg": "EdDSA", "kid": "k1" }),
            &mcp_payload,
        );
        assert_eq!(mcp.verify_mcp(&jwt_type).await, Err(AuthError::InvalidType));
        // Forme longue du type (RFC 9068) acceptée, et `typ: JWT` accepté par l'API.
        let long = sign(
            &key,
            &json!({ "typ": "application/at+jwt", "alg": "EdDSA", "kid": "k1" }),
            &mcp_payload,
        );
        assert!(mcp.verify_mcp(&long).await.is_ok());
        let api_jwt = sign(
            &key,
            &json!({ "typ": "JWT", "alg": "EdDSA", "kid": "k1" }),
            &payload(),
        );
        assert!(
            verifier(jwks(&[("k1", &key)]))
                .verify(&api_jwt)
                .await
                .is_ok()
        );
        // Signature d'une autre clé : refusée comme pour l'API.
        let forged = sign(
            &new_key(),
            &json!({ "typ": "at+jwt", "alg": "EdDSA", "kid": "k1" }),
            &mcp_payload,
        );
        let forged = mcp.verify_mcp(&forged).await;
        assert_eq!(forged, Err(AuthError::InvalidSignature));
    }

    #[tokio::test]
    async fn audience_en_liste_acceptee() {
        let key = new_key();
        let payload = with(payload(), "aud", json!(["autre", AUD]));
        let result = verifier(jwks(&[("k1", &key)]))
            .verify(&token(&key, "k1", &payload))
            .await;
        assert!(result.is_ok(), "{result:?}");
    }

    #[tokio::test]
    async fn sans_organisation_active_refuse_par_require_org() {
        let key = new_key();
        let payload = with(payload(), "org_id", Value::Null);
        let payload = with(payload, "org_role", Value::Null);
        let claims = verifier(jwks(&[("k1", &key)]))
            .verify(&token(&key, "k1", &payload))
            .await
            .expect("jeton valide");
        assert_eq!(claims.org_id, None);
        assert_eq!(claims.require_org(), Err(AuthError::NoActiveOrganization));
    }

    #[tokio::test]
    async fn signature_d_une_autre_cle_refusee() {
        let key = new_key();
        let forged = token(&new_key(), "k1", &payload());
        let result = verifier(jwks(&[("k1", &key)])).verify(&forged).await;
        assert_eq!(result, Err(AuthError::InvalidSignature));
    }

    #[tokio::test]
    async fn charge_utile_alteree_refusee() {
        let key = new_key();
        let genuine = token(&key, "k1", &payload());
        let altered = with(payload(), "org_id", json!("o2"));
        let mut parts: Vec<&str> = genuine.split('.').collect();
        let altered_segment = b64(altered.to_string().as_bytes());
        parts[1] = &altered_segment;
        let result = verifier(jwks(&[("k1", &key)]))
            .verify(&parts.join("."))
            .await;
        assert_eq!(result, Err(AuthError::InvalidSignature));
    }

    #[tokio::test]
    async fn mauvais_emetteur_refuse() {
        let key = new_key();
        let payload = with(payload(), "iss", json!("https://ailleurs.test"));
        let result = verifier(jwks(&[("k1", &key)]))
            .verify(&token(&key, "k1", &payload))
            .await;
        assert_eq!(result, Err(AuthError::InvalidIssuer));
    }

    #[tokio::test]
    async fn mauvaise_audience_refusee() {
        let key = new_key();
        let payload = with(payload(), "aud", json!("autre-service"));
        let result = verifier(jwks(&[("k1", &key)]))
            .verify(&token(&key, "k1", &payload))
            .await;
        assert_eq!(result, Err(AuthError::InvalidAudience));
    }

    #[tokio::test]
    async fn jeton_expire_refuse() {
        let key = new_key();
        let payload = with(payload(), "exp", json!(unix_now() - 120));
        let result = verifier(jwks(&[("k1", &key)]))
            .verify(&token(&key, "k1", &payload))
            .await;
        assert_eq!(result, Err(AuthError::Expired));
    }

    #[tokio::test]
    async fn expiration_dans_la_tolerance_acceptee() {
        let key = new_key();
        let payload = with(payload(), "exp", json!(unix_now() - 5));
        let result = verifier(jwks(&[("k1", &key)]))
            .verify(&token(&key, "k1", &payload))
            .await;
        assert!(result.is_ok(), "{result:?}");
    }

    #[tokio::test]
    async fn tolerance_de_dix_secondes_au_plus() {
        assert_eq!(
            VerifierConfig::new("i", "a").leeway,
            Duration::from_secs(10)
        );
        let key = new_key();
        // Expiré depuis 20 s : dans l'ancienne tolérance de 30 s, plus dans celle de 10 s.
        let expired = with(payload(), "exp", json!(unix_now() - 20));
        let result = verifier(jwks(&[("k1", &key)]))
            .verify(&token(&key, "k1", &expired))
            .await;
        assert_eq!(result, Err(AuthError::Expired));
        let early = with(payload(), "nbf", json!(unix_now() + 20));
        let result = verifier(jwks(&[("k1", &key)]))
            .verify(&token(&key, "k1", &early))
            .await;
        assert_eq!(result, Err(AuthError::NotYetValid));
    }

    #[tokio::test]
    async fn jeton_pas_encore_valide_refuse() {
        let key = new_key();
        let payload = with(payload(), "nbf", json!(unix_now() + 600));
        let result = verifier(jwks(&[("k1", &key)]))
            .verify(&token(&key, "k1", &payload))
            .await;
        assert_eq!(result, Err(AuthError::NotYetValid));
    }

    #[tokio::test]
    async fn duree_de_vie_plafonnee_pour_l_api_et_le_mcp() {
        assert_eq!(MAX_TOKEN_LIFETIME, Duration::from_secs(300));
        let key = new_key();
        let api = verifier(jwks(&[("k1", &key)]));
        let mcp = verifier(jwks(&[("k1", &key)]));
        let mcp_header = json!({ "typ": "at+jwt", "alg": "EdDSA", "kid": "k1" });
        // (iat, exp) relatifs à maintenant, refus attendu. Marges de quelques secondes : ce test lit
        // l'horloge du système ; les bornes exactes sont dans `mcp::tests`, à date fixe.
        let cases = [
            (Some(0), 300, None),
            (Some(-200), 100, None),
            (Some(5), 305, None),
            (Some(0), 301, Some("lifetime_too_long")),
            (Some(0), 8 * 3600, Some("lifetime_too_long")),
            (Some(-3600), 60, Some("lifetime_too_long")),
            (Some(60), 360, Some("not_yet_valid")),
            (Some(8 * 3600), 8 * 3600 + 300, Some("not_yet_valid")),
            (None, 300, Some("invalid_claims")),
        ];
        for (iat, exp, expected) in cases {
            let now = unix_now();
            let iat = iat.map_or(Value::Null, |iat: i64| json!(now + iat));
            let claims = with(with(payload(), "iat", iat.clone()), "exp", json!(now + exp));
            let refused = api.verify(&token(&key, "k1", &claims)).await.err();
            assert_eq!(refused.map(|e| e.kind()), expected, "API {iat} {exp}");
            let claims = with(claims, "client_id", json!("client-claude"));
            let refused = mcp.verify_mcp(&sign(&key, &mcp_header, &claims)).await;
            assert_eq!(refused.err().map(|e| e.kind()), expected, "MCP {iat} {exp}");
        }
    }

    #[tokio::test]
    async fn alg_none_refuse() {
        let key = new_key();
        let header = json!({ "alg": "none", "kid": "k1" }).to_string();
        let header = b64(header.as_bytes());
        let body = b64(payload().to_string().as_bytes());
        let result = verifier(jwks(&[("k1", &key)]))
            .verify(&format!("{header}.{body}."))
            .await;
        assert_eq!(
            result,
            Err(AuthError::UnsupportedAlgorithm("none".to_owned()))
        );
    }

    #[tokio::test]
    async fn alg_symetrique_refuse() {
        let key = new_key();
        let forged = sign(&key, &json!({ "alg": "HS256", "kid": "k1" }), &payload());
        let result = verifier(jwks(&[("k1", &key)])).verify(&forged).await;
        assert_eq!(
            result,
            Err(AuthError::UnsupportedAlgorithm("HS256".to_owned()))
        );
    }

    #[tokio::test]
    async fn en_tete_sans_kid_refuse() {
        let key = new_key();
        let forged = sign(&key, &json!({ "alg": "EdDSA" }), &payload());
        let result = verifier(jwks(&[("k1", &key)])).verify(&forged).await;
        assert_eq!(result, Err(AuthError::MissingKid));
    }

    #[tokio::test]
    async fn extension_critique_refusee() {
        let key = new_key();
        let header = json!({ "alg": "EdDSA", "kid": "k1", "crit": ["exp"] });
        let forged = sign(&key, &header, &payload());
        let result = verifier(jwks(&[("k1", &key)])).verify(&forged).await;
        assert_eq!(result, Err(AuthError::UnsupportedCritical));
    }

    #[tokio::test]
    async fn jeton_opaque_refuse_comme_mal_forme() {
        let key = new_key();
        let verifier = verifier(jwks(&[("k1", &key)]));
        for opaque in ["abcdef", "abc.def", "a.b.c.d", ""] {
            let result = verifier.verify(opaque).await;
            assert!(
                matches!(result, Err(AuthError::Malformed(_))),
                "{opaque} : {result:?}"
            );
        }
    }

    #[tokio::test]
    async fn jwks_vide_refuse() {
        let key = new_key();
        let result = verifier(r#"{"keys":[]}"#.to_owned())
            .verify(&token(&key, "k1", &payload()))
            .await;
        assert_eq!(result, Err(AuthError::EmptyJwks));
    }

    #[tokio::test]
    async fn kid_inconnu_puis_rafraichi_apres_rotation() {
        let old = new_key();
        let new = new_key();
        let calls = Arc::new(AtomicUsize::new(0));
        let fetcher = SequenceFetcher {
            responses: vec![
                jwks(&[("ancien", &old)]),
                jwks(&[("ancien", &old), ("neuf", &new)]),
            ],
            calls: Arc::clone(&calls),
        };
        let verifier = JwksVerifier::new(fetcher, VerifierConfig::new(ISS, AUD));

        let first = verifier.verify(&token(&old, "ancien", &payload())).await;
        assert!(first.is_ok(), "{first:?}");
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let rotated = verifier.verify(&token(&new, "neuf", &payload())).await;
        assert!(rotated.is_ok(), "{rotated:?}");
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        // Un second kid inconnu dans l'intervalle minimal ne déclenche pas de nouvel appel.
        let unknown = verifier.verify(&token(&new, "inconnu", &payload())).await;
        assert_eq!(unknown, Err(AuthError::UnknownKid("inconnu".to_owned())));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn kid_toujours_inconnu_apres_rafraichissement() {
        let key = new_key();
        let calls = Arc::new(AtomicUsize::new(0));
        let fetcher = SequenceFetcher {
            responses: vec![jwks(&[("k1", &key)])],
            calls: Arc::clone(&calls),
        };
        let verifier = JwksVerifier::new(fetcher, VerifierConfig::new(ISS, AUD));
        let first = verifier.verify(&token(&key, "k1", &payload())).await;
        assert!(first.is_ok(), "{first:?}");
        let result = verifier.verify(&token(&key, "k2", &payload())).await;
        assert_eq!(result, Err(AuthError::UnknownKid("k2".to_owned())));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    // ------------------------------------------------ rotation, panne, révocation (ADR 0040)
    //
    // Horloge contrôlée (`start_paused`, `tokio::time::advance`) : l'âge des clés suit l'horloge de
    // tokio, les dates des jetons l'horloge du système.

    /// Console simulée : réponse modifiable, appels comptés, réponse retenue à la demande.
    #[derive(Clone)]
    struct Console(Arc<ConsoleState>);

    struct ConsoleState {
        response: std::sync::Mutex<Result<String, AuthError>>,
        calls: AtomicUsize,
        /// Un permis par réponse à rendre ; fermé : réponses immédiates.
        hold: tokio::sync::Semaphore,
        holding: std::sync::atomic::AtomicBool,
    }

    impl Console {
        fn new(response: String) -> Self {
            Self(Arc::new(ConsoleState {
                response: std::sync::Mutex::new(Ok(response)),
                calls: AtomicUsize::new(0),
                hold: tokio::sync::Semaphore::new(0),
                holding: std::sync::atomic::AtomicBool::new(false),
            }))
        }

        fn publish(&self, jwks: String) {
            *self.0.response.lock().expect("réponse") = Ok(jwks);
        }

        fn fail(&self) {
            *self.0.response.lock().expect("réponse") =
                Err(AuthError::JwksFetch("console injoignable".to_owned()));
        }

        fn hold(&self) {
            self.0.holding.store(true, Ordering::SeqCst);
        }

        fn release(&self) {
            self.0.holding.store(false, Ordering::SeqCst);
            self.0.hold.add_permits(1);
        }

        fn calls(&self) -> usize {
            self.0.calls.load(Ordering::SeqCst)
        }

        fn verifier(&self) -> Arc<JwksVerifier<Self>> {
            Arc::new(JwksVerifier::new(
                self.clone(),
                VerifierConfig::new(ISS, AUD),
            ))
        }
    }

    impl JwksFetcher for Console {
        async fn fetch(&self) -> Result<Vec<u8>, AuthError> {
            self.0.calls.fetch_add(1, Ordering::SeqCst);
            // Réponse figée au début de la requête, comme un document déjà en route.
            let response = self.0.response.lock().expect("réponse").clone();
            if self.0.holding.load(Ordering::SeqCst) {
                self.0.hold.acquire().await.expect("sémaphore").forget();
            }
            response.map(String::into_bytes)
        }
    }

    async fn advance(secs: u64) {
        tokio::time::advance(Duration::from_secs(secs)).await;
    }

    fn unknown(kid: &str) -> Result<Claims, AuthError> {
        Err(AuthError::UnknownKid(kid.to_owned()))
    }

    #[tokio::test(start_paused = true)]
    async fn rotation_recouvrement_retrait_puis_redemarrage() {
        let (old, new) = (new_key(), new_key());
        let old_token = token(&old, "ancien", &payload());
        let new_token = token(&new, "neuf", &payload());
        let console = Console::new(jwks(&[("ancien", &old)]));
        let verifier = console.verifier();
        assert!(verifier.verify(&old_token).await.is_ok());

        // Recouvrement : la nouvelle clé est prise dès son premier jeton, l'ancienne reste acceptée.
        console.publish(jwks(&[("ancien", &old), ("neuf", &new)]));
        assert!(verifier.verify(&new_token).await.is_ok());
        assert!(verifier.verify(&old_token).await.is_ok());

        // Retrait : effectif au rafraîchissement suivant, au plus tard à la fin du cycle.
        console.publish(jwks(&[("neuf", &new)]));
        advance(299).await;
        assert!(verifier.verify(&old_token).await.is_ok());
        advance(1).await;
        assert!(verifier.verify(&new_token).await.is_ok());
        assert_eq!(verifier.verify(&old_token).await, unknown("ancien"));

        // Redémarrage : cache vide, la clé retirée n'est pas réapprise.
        let restarted = console.verifier();
        assert_eq!(restarted.verify(&old_token).await, unknown("ancien"));
        assert!(restarted.verify(&new_token).await.is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn cle_retiree_puis_panne_repetee_refusee_a_la_borne() {
        let (old, new) = (new_key(), new_key());
        let old_token = token(&old, "ancien", &payload());
        let console = Console::new(jwks(&[("ancien", &old)]));
        let verifier = console.verifier();
        assert!(verifier.verify(&old_token).await.is_ok());

        // Clé retirée, mais JWKS injoignable : chaque échec laisse l'âge des clés courir.
        console.fail();
        for _ in 0..29 {
            advance(30).await;
            assert!(verifier.verify(&old_token).await.is_ok());
        }
        assert!(verifier.status().degraded && verifier.status().usable);
        advance(29).await; // 899 s après la dernière lecture réussie
        assert!(verifier.verify(&old_token).await.is_ok());
        advance(1).await; // 900 s : borne atteinte
        let refused = verifier.verify(&old_token).await.expect_err("borne");
        assert!(refused.is_unavailable(), "{refused:?}");
        assert!(!verifier.status().usable);
        advance(3600).await;
        let refused = verifier
            .verify(&old_token)
            .await
            .expect_err("toujours en panne");
        assert!(refused.is_unavailable(), "{refused:?}");

        // Rétablissement : la nouvelle clé sert, l'ancienne reste refusée.
        console.publish(jwks(&[("neuf", &new)]));
        advance(10).await;
        let recovered = verifier.verify(&token(&new, "neuf", &payload())).await;
        assert!(recovered.is_ok(), "{recovered:?}");
        assert_eq!(verifier.verify(&old_token).await, unknown("ancien"));
        assert!(!verifier.status().degraded && verifier.status().usable);
    }

    #[tokio::test(start_paused = true)]
    async fn kid_inconnus_en_rafale_sans_tempete_de_requetes() {
        let key = new_key();
        let console = Console::new(jwks(&[("k1", &key)]));
        let verifier = console.verifier();
        let genuine = token(&key, "k1", &payload());
        assert!(verifier.verify(&genuine).await.is_ok());
        assert_eq!(console.calls(), 1);

        let burst = async |label: &str| {
            let mut tasks = tokio::task::JoinSet::new();
            for i in 0..200 {
                let forged = token(&key, &format!("{label}{i}"), &payload());
                let verifier = Arc::clone(&verifier);
                tasks.spawn(async move { verifier.verify(&forged).await });
            }
            while let Some(result) = tasks.join_next().await {
                assert!(result.expect("tâche").is_err());
            }
        };
        burst("a").await;
        assert_eq!(
            console.calls(),
            2,
            "un seul rafraîchissement forcé par rafale"
        );
        burst("b").await;
        assert_eq!(console.calls(), 2, "aucun autre dans les 30 s");
        advance(30).await;
        burst("c").await;
        assert_eq!(console.calls(), 3);
        // Console en panne : pas davantage, et la clé connue sert toujours.
        console.fail();
        advance(30).await;
        burst("d").await;
        assert_eq!(console.calls(), 4);
        assert!(verifier.verify(&genuine).await.is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn console_absente_au_demarrage_sans_tempete_de_requetes() {
        let key = new_key();
        let genuine = token(&key, "k1", &payload());
        let console = Console::new(jwks(&[("k1", &key)]));
        console.fail();
        let verifier = console.verifier();
        for _ in 0..50 {
            let refused = verifier.verify(&genuine).await.expect_err("sans clé");
            assert!(refused.is_unavailable(), "{refused:?}");
        }
        assert_eq!(console.calls(), 1);
        console.publish(jwks(&[("k1", &key)]));
        advance(10).await;
        assert!(verifier.verify(&genuine).await.is_ok());
        assert_eq!(console.calls(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn corps_jwks_invalide_ne_remplace_aucune_cle() {
        let (key, attacker) = (new_key(), new_key());
        let genuine = token(&key, "k1", &payload());
        // Clé de substitution valide pour `k1`, accompagnée d'une clé illisible : tout est rejeté.
        let x = b64(attacker.verifying_key().as_bytes());
        let mixed = json!({ "keys": [
            { "kty": "OKP", "crv": "Ed25519", "kid": "k1", "x": x },
            { "kty": "OKP", "crv": "Ed25519", "kid": "k2", "x": "AAAA" },
        ]});
        let bodies = [
            String::new(),
            "<html>502</html>".to_owned(),
            r#"{"keys":[]}"#.to_owned(),
            r#"{"keys":"k1"}"#.to_owned(),
            mixed.to_string(),
        ];
        for body in bodies {
            let console = Console::new(jwks(&[("k1", &key)]));
            let verifier = console.verifier();
            assert!(verifier.verify(&genuine).await.is_ok());
            console.publish(body.clone());
            advance(300).await;
            assert!(verifier.verify(&genuine).await.is_ok(), "{body}");
            assert_eq!(console.calls(), 2, "{body}");
            assert!(verifier.status().degraded, "{body}");
            let forged = verifier.verify(&token(&attacker, "k1", &payload())).await;
            assert_eq!(forged, Err(AuthError::InvalidSignature), "{body}");
            // Un corps invalide ne rajeunit pas les clés.
            advance(600).await;
            let refused = verifier.verify(&genuine).await.expect_err("borne");
            assert!(refused.is_unavailable(), "{body} : {refused:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn invalidation_refuse_aussitot_la_cle_revoquee() {
        let (leaked, new) = (new_key(), new_key());
        let leaked_token = token(&leaked, "volee", &payload());
        let console = Console::new(jwks(&[("volee", &leaked)]));
        let verifier = console.verifier();
        assert!(verifier.verify(&leaked_token).await.is_ok());

        console.publish(jwks(&[("neuve", &new)]));
        assert!(
            verifier.verify(&leaked_token).await.is_ok(),
            "encore en cache"
        );
        verifier.invalidate().await.expect("relecture");
        assert_eq!(verifier.verify(&leaked_token).await, unknown("volee"));
        assert!(
            verifier
                .verify(&token(&new, "neuve", &payload()))
                .await
                .is_ok()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn invalidation_pendant_une_panne_ferme_l_acces() {
        let key = new_key();
        let genuine = token(&key, "k1", &payload());
        let console = Console::new(jwks(&[("k1", &key)]));
        let verifier = console.verifier();
        assert!(verifier.verify(&genuine).await.is_ok());
        console.fail();
        assert!(verifier.invalidate().await.is_err());
        // Aucun repli sur les clés d'avant, même récentes.
        let refused = verifier.verify(&genuine).await.expect_err("fermé");
        assert_eq!(refused, AuthError::JwksUnavailable);
        assert_eq!(verifier.status().last_success_at, None);
        console.publish(jwks(&[("k1", &key)]));
        advance(10).await;
        assert!(verifier.verify(&genuine).await.is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn invalidation_jette_un_telechargement_commence_avant_elle() {
        let (leaked, new) = (new_key(), new_key());
        let leaked_token = token(&leaked, "volee", &payload());
        let console = Console::new(jwks(&[("volee", &leaked)]));
        let verifier = console.verifier();
        // Un rafraîchissement est en route avec l'ancien document.
        console.hold();
        let pending = {
            let (verifier, leaked_token) = (Arc::clone(&verifier), leaked_token.clone());
            tokio::spawn(async move { verifier.verify(&leaked_token).await })
        };
        while console.calls() == 0 {
            tokio::task::yield_now().await;
        }
        console.publish(jwks(&[("neuve", &new)]));
        let invalidation = {
            let verifier = Arc::clone(&verifier);
            tokio::spawn(async move { verifier.invalidate().await })
        };
        while verifier.cache().generation == 0 {
            tokio::task::yield_now().await;
        }
        console.release();
        let pending = pending.await.expect("tâche");
        assert_eq!(pending, Err(AuthError::JwksUnavailable));
        invalidation.await.expect("tâche").expect("relecture");
        assert_eq!(verifier.verify(&leaked_token).await, unknown("volee"));
        assert!(
            verifier
                .verify(&token(&new, "neuve", &payload()))
                .await
                .is_ok()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn console_lente_une_requete_abandonnee_compte_et_les_autres_n_attendent_pas() {
        let key = new_key();
        let genuine = token(&key, "k1", &payload());
        let console = Console::new(jwks(&[("k1", &key)]));
        let verifier = console.verifier();
        assert!(verifier.verify(&genuine).await.is_ok());
        advance(300).await;
        console.hold();
        let slow = {
            let (verifier, genuine) = (Arc::clone(&verifier), genuine.clone());
            tokio::spawn(async move { verifier.verify(&genuine).await })
        };
        while console.calls() < 2 {
            tokio::task::yield_now().await;
        }
        // Une requête attend la console ; les autres se servent de la clé encore valable.
        assert!(verifier.verify(&genuine).await.is_ok());
        // Client parti pendant le téléchargement : pas de nouvelle tentative avant 10 s.
        slow.abort();
        assert!(slow.await.expect_err("abandon").is_cancelled());
        assert!(verifier.verify(&genuine).await.is_ok());
        assert_eq!(console.calls(), 2);
        console.release();
        advance(10).await;
        assert!(verifier.verify(&genuine).await.is_ok());
        assert_eq!(console.calls(), 3);
        assert!(!verifier.status().degraded);
    }
}
