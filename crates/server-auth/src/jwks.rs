//! Lecture du JWKS publié par Better Auth (`/api/auth/jwks`) et sources de JWKS.

use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::VerifyingKey;
use serde::Deserialize;

use crate::error::AuthError;

/// Taille maximale acceptée pour un JWKS : quelques clés tiennent en quelques kilo-octets.
const MAX_JWKS_BYTES: usize = 64 * 1024;

/// Source d'un JWKS (document JSON brut). Derrière ce trait : HTTP en production, valeur en mémoire
/// dans les tests.
pub trait JwksFetcher: Send + Sync {
    /// Récupère le document JWKS courant.
    fn fetch(&self) -> impl Future<Output = Result<Vec<u8>, AuthError>> + Send;
}

/// JWKS fixé en mémoire.
#[derive(Debug, Clone)]
pub struct StaticJwks(Vec<u8>);

impl StaticJwks {
    /// Construit une source à partir du document JSON.
    pub fn new(json: impl Into<Vec<u8>>) -> Self {
        Self(json.into())
    }
}

impl JwksFetcher for StaticJwks {
    async fn fetch(&self) -> Result<Vec<u8>, AuthError> {
        Ok(self.0.clone())
    }
}

/// JWKS récupéré par HTTPS sur la console (`https://…/api/auth/jwks`).
#[derive(Debug, Clone)]
pub struct HttpJwksFetcher {
    client: reqwest::Client,
    url: reqwest::Url,
}

impl HttpJwksFetcher {
    /// Construit une source HTTP, avec un délai d'attente global par requête.
    pub fn new(url: &str, timeout: Duration) -> Result<Self, AuthError> {
        let url = reqwest::Url::parse(url).map_err(|e| AuthError::JwksFetch(e.to_string()))?;
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .map_err(|e| AuthError::JwksFetch(e.to_string()))?;
        Ok(Self { client, url })
    }
}

impl JwksFetcher for HttpJwksFetcher {
    async fn fetch(&self) -> Result<Vec<u8>, AuthError> {
        let response = self
            .client
            .get(self.url.clone())
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| AuthError::JwksFetch(e.to_string()))?;
        if response
            .content_length()
            .is_some_and(|len| len > MAX_JWKS_BYTES as u64)
        {
            return Err(AuthError::JwksFetch("document trop volumineux".to_owned()));
        }
        let body = response
            .bytes()
            .await
            .map_err(|e| AuthError::JwksFetch(e.to_string()))?;
        if body.len() > MAX_JWKS_BYTES {
            return Err(AuthError::JwksFetch("document trop volumineux".to_owned()));
        }
        Ok(body.to_vec())
    }
}

#[derive(Debug, Deserialize)]
struct JwkSet {
    keys: Vec<Jwk>,
}

#[derive(Debug, Deserialize)]
struct Jwk {
    kty: String,
    #[serde(default)]
    kid: Option<String>,
    #[serde(default)]
    alg: Option<String>,
    #[serde(default)]
    crv: Option<String>,
    #[serde(default)]
    x: Option<String>,
    #[serde(default, rename = "use")]
    use_: Option<String>,
}

/// Extrait les clés Ed25519 utilisables, indexées par `kid`. Les clés d'un autre type, sans `kid`, ou
/// destinées au chiffrement sont ignorées ; un JWKS sans aucune clé utilisable est une erreur.
pub(crate) fn parse_jwks(json: &[u8]) -> Result<HashMap<String, VerifyingKey>, AuthError> {
    let set: JwkSet =
        serde_json::from_slice(json).map_err(|e| AuthError::JwksParse(e.to_string()))?;
    let mut keys = HashMap::new();
    for jwk in set.keys {
        let usable = jwk.kty == "OKP"
            && jwk.crv.as_deref() == Some("Ed25519")
            && jwk.alg.as_deref().is_none_or(|alg| alg == "EdDSA")
            && jwk.use_.as_deref().is_none_or(|use_| use_ == "sig");
        let (Some(kid), Some(x), true) = (jwk.kid, jwk.x, usable) else {
            continue;
        };
        let bytes = URL_SAFE_NO_PAD
            .decode(x)
            .map_err(|e| AuthError::JwksParse(format!("clé {kid} : {e}")))?;
        let bytes: [u8; 32] = bytes
            .try_into()
            .map_err(|_| AuthError::JwksParse(format!("clé {kid} : longueur invalide")))?;
        let key = VerifyingKey::from_bytes(&bytes)
            .map_err(|e| AuthError::JwksParse(format!("clé {kid} : {e}")))?;
        keys.insert(kid, key);
    }
    if keys.is_empty() {
        return Err(AuthError::EmptyJwks);
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jwks_vide_refuse() {
        assert_eq!(parse_jwks(br#"{"keys":[]}"#), Err(AuthError::EmptyJwks));
    }

    #[test]
    fn jwks_sans_cle_ed25519_refuse() {
        let json = br#"{"keys":[{"kty":"RSA","kid":"r","alg":"RS256","n":"AQAB","e":"AQAB"}]}"#;
        assert_eq!(parse_jwks(json), Err(AuthError::EmptyJwks));
    }

    #[test]
    fn jwks_illisible_refuse() {
        let result = parse_jwks(b"pas du json");
        assert!(matches!(result, Err(AuthError::JwksParse(_))));
    }

    #[test]
    fn cle_de_mauvaise_longueur_refusee() {
        let json = br#"{"keys":[{"kty":"OKP","crv":"Ed25519","kid":"k","x":"AAAA"}]}"#;
        assert!(matches!(parse_jwks(json), Err(AuthError::JwksParse(_))));
    }
}
