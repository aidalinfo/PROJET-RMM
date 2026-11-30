//! Vérificateur de jetons : JWS compact signé EdDSA, clé choisie par `kid` dans un JWKS en cache.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use tokio::sync::Mutex;

use crate::claims::{Claims, RawClaims};
use crate::error::AuthError;
use crate::jwks::{JwksFetcher, parse_jwks};
use crate::mcp::{McpClaims, RawMcpClaims};

/// Seul algorithme accepté : celui qu'émet le plugin `jwt` de Better Auth par défaut (Ed25519).
const ALLOWED_ALG: &str = "EdDSA";

/// Paramètres de vérification.
#[derive(Debug, Clone)]
pub struct VerifierConfig {
    /// Émetteur attendu (`iss`), égal au `jwt.issuer` de la console.
    pub issuer: String,
    /// Audience attendue (`aud`), égale au `jwt.audience` de la console.
    pub audience: String,
    /// Tolérance d'horloge appliquée à `exp` et `nbf`.
    pub leeway: Duration,
    /// Durée de vie du JWKS en cache avant rafraîchissement.
    pub cache_ttl: Duration,
    /// Délai minimal entre deux rafraîchissements forcés par un `kid` inconnu : sans cette borne,
    /// n'importe qui ferait interroger la console à chaque requête avec des `kid` au hasard.
    pub min_refresh_interval: Duration,
}

impl VerifierConfig {
    /// Configuration par défaut : tolérance 10 s (les jetons de la console vivent 5 min), cache
    /// 5 min, rafraîchissement forcé au plus toutes les 30 s.
    pub fn new(issuer: impl Into<String>, audience: impl Into<String>) -> Self {
        Self {
            issuer: issuer.into(),
            audience: audience.into(),
            leeway: Duration::from_secs(10),
            cache_ttl: Duration::from_secs(300),
            min_refresh_interval: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, Default)]
struct KeyCache {
    keys: HashMap<String, VerifyingKey>,
    fetched_at: Option<Instant>,
    last_forced_refresh: Option<Instant>,
}

/// Vérifie localement les jetons Better Auth contre un JWKS mis en cache.
#[derive(Debug)]
pub struct JwksVerifier<F> {
    fetcher: F,
    config: VerifierConfig,
    cache: Mutex<KeyCache>,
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
            cache: Mutex::new(KeyCache::default()),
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
            unix_now(),
            self.leeway_secs(),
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
            unix_now(),
            self.leeway_secs(),
        )
    }

    fn leeway_secs(&self) -> i64 {
        i64::try_from(self.config.leeway.as_secs()).unwrap_or(i64::MAX)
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

    /// Clé désignée par `kid` : cache, rafraîchissement à expiration, puis un rafraîchissement forcé
    /// (borné dans le temps) si le `kid` est inconnu — cas d'une rotation de clé côté console.
    async fn key(&self, kid: &str) -> Result<VerifyingKey, AuthError> {
        let mut cache = self.cache.lock().await;
        let now = Instant::now();
        let mut refreshed = false;
        let stale = cache
            .fetched_at
            .is_none_or(|at| now.duration_since(at) >= self.config.cache_ttl);
        if stale {
            match self.refresh(&mut cache, now).await {
                Ok(()) => refreshed = true,
                Err(error) if cache.keys.is_empty() => return Err(error),
                Err(error) => {
                    // Console injoignable : on garde les clés connues pour un nouveau cycle plutôt
                    // que de refuser toutes les requêtes.
                    tracing::warn!(%error, "JWKS non rafraîchi, clés en cache conservées");
                    cache.fetched_at = Some(now);
                }
            }
        }
        if let Some(key) = cache.keys.get(kid) {
            return Ok(*key);
        }
        let interval = self.config.min_refresh_interval;
        let since_forced = cache.last_forced_refresh.map(|at| now.duration_since(at));
        let may_force = !refreshed && since_forced.is_none_or(|elapsed| elapsed >= interval);
        if may_force {
            cache.last_forced_refresh = Some(now);
            self.refresh(&mut cache, now).await?;
            if let Some(key) = cache.keys.get(kid) {
                return Ok(*key);
            }
        }
        Err(AuthError::UnknownKid(kid.to_owned()))
    }

    async fn refresh(&self, cache: &mut KeyCache, now: Instant) -> Result<(), AuthError> {
        let json = self.fetcher.fetch().await?;
        cache.keys = parse_jwks(&json)?;
        cache.fetched_at = Some(now);
        Ok(())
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
            "exp": now + 900,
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
        assert_eq!(claims.client_id.as_deref(), Some("client-claude"));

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
}
