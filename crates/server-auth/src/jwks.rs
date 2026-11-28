//! Lecture du JWKS publié par Better Auth (`/api/auth/jwks`) et sources de JWKS.

use std::collections::HashMap;
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr};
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

/// Variable d'environnement (lue par le binaire serveur) qui autorise un JWKS en `http://` vers
/// une adresse publique. À éviter : le JWKS désigne les clés qui signent les jetons, un JWKS
/// falsifié en chemin ouvre la console à qui le falsifie.
pub const JWKS_ALLOW_PUBLIC_HTTP_ENV: &str = "RMM_CONSOLE_JWKS_ALLOW_HTTP";

/// Nombre maximal de redirections suivies pour lire le JWKS.
const MAX_REDIRECTS: usize = 5;

/// Vérifie l'URL du JWKS et la rend analysée.
///
/// - `https://` : toujours admis.
/// - `http://` : admis seulement vers une adresse de bouclage ou privée (RFC 1918, IPv6 locale
///   unique `fc00::/7`), ou vers un nom **sans point** (service du réseau interne de compose, ex.
///   `http://console:3000/api/auth/jwks`, ou `localhost`) ; ailleurs seulement si
///   `allow_public_http` (variable [`JWKS_ALLOW_PUBLIC_HTTP_ENV`]).
/// - Tout autre schéma est refusé.
pub fn check_jwks_url(url: &str, allow_public_http: bool) -> Result<reqwest::Url, AuthError> {
    let url = reqwest::Url::parse(url).map_err(|e| AuthError::JwksUrl(e.to_string()))?;
    transport_allowed(&url, allow_public_http)?;
    Ok(url)
}

fn transport_allowed(url: &reqwest::Url, allow_public_http: bool) -> Result<(), AuthError> {
    match url.scheme() {
        "https" => Ok(()),
        "http" if allow_public_http || internal_host(url) => Ok(()),
        "http" => Err(AuthError::JwksUrl(format!(
            "http:// refusé vers une adresse publique (https:// attendu, ou \
             {JWKS_ALLOW_PUBLIC_HTTP_ENV}=true)"
        ))),
        other => Err(AuthError::JwksUrl(format!("schéma {other} refusé"))),
    }
}

/// Hôte du réseau interne : bouclage, adresse privée, ou nom sans point.
fn internal_host(url: &reqwest::Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    match bare.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => internal_v4(ip),
        Ok(IpAddr::V6(ip)) => {
            ip.is_loopback() || ip.is_unique_local() || ip.to_ipv4_mapped().is_some_and(internal_v4)
        }
        Err(_) => !host.contains('.'),
    }
}

fn internal_v4(ip: Ipv4Addr) -> bool {
    ip.is_loopback() || ip.is_private()
}

/// JWKS récupéré sur la console (`https://…/api/auth/jwks`, ou `http://` sur le réseau interne,
/// voir [`check_jwks_url`]).
#[derive(Debug, Clone)]
pub struct HttpJwksFetcher {
    client: reqwest::Client,
    url: reqwest::Url,
}

impl HttpJwksFetcher {
    /// Construit une source HTTP, avec un délai d'attente global par requête. L'URL est vérifiée
    /// par [`check_jwks_url`] ; chaque redirection l'est aussi (pas de repli en clair).
    pub fn new(url: &str, timeout: Duration, allow_public_http: bool) -> Result<Self, AuthError> {
        let url = check_jwks_url(url, allow_public_http)?;
        let redirects = reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                attempt.error("trop de redirections")
            } else if let Err(refused) = transport_allowed(attempt.url(), allow_public_http) {
                attempt.error(refused)
            } else {
                attempt.follow()
            }
        });
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .redirect(redirects)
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

    fn allowed(url: &str) -> bool {
        check_jwks_url(url, false).is_ok()
    }

    #[test]
    fn https_toujours_admis() {
        assert!(allowed("https://console.example.fr/api/auth/jwks"));
        assert!(allowed("https://203.0.113.7/api/auth/jwks"));
    }

    #[test]
    fn http_admis_sur_le_reseau_interne() {
        // Configuration de deploy/compose : service `console` du réseau compose.
        assert!(allowed("http://console:3000/api/auth/jwks"));
        assert!(allowed("http://localhost:3000/api/auth/jwks"));
        assert!(allowed("http://127.0.0.1:3000/api/auth/jwks"));
        assert!(allowed("http://10.0.0.5/api/auth/jwks"));
        assert!(allowed("http://172.30.0.20:3000/api/auth/jwks"));
        assert!(allowed("http://192.168.1.10/api/auth/jwks"));
        assert!(allowed("http://[::1]:3000/api/auth/jwks"));
        assert!(allowed("http://[fd12:3456::1]/api/auth/jwks"));
        assert!(allowed("http://[::ffff:10.1.2.3]/api/auth/jwks"));
    }

    #[test]
    fn http_refuse_vers_une_adresse_publique_sauf_acceptation_explicite() {
        for url in [
            "http://console.example.fr/api/auth/jwks",
            "http://203.0.113.7/api/auth/jwks",
            "http://172.32.0.1/api/auth/jwks",
            "http://[2001:db8::1]/api/auth/jwks",
            "http://[::ffff:203.0.113.7]/api/auth/jwks",
            // Un point final fait un nom pleinement qualifié : plus un nom du réseau compose.
            "http://console./api/auth/jwks",
        ] {
            let refused = check_jwks_url(url, false).expect_err(url);
            assert!(
                refused.to_string().contains(JWKS_ALLOW_PUBLIC_HTTP_ENV),
                "{url} : {refused}"
            );
            assert!(
                check_jwks_url(url, true).is_ok(),
                "{url} admis explicitement"
            );
        }
    }

    #[test]
    fn autres_schemas_et_url_illisible_refuses() {
        for url in [
            "ftp://console/jwks",
            "file:///etc/jwks.json",
            "console:3000/jwks",
            "pas une url",
        ] {
            assert!(
                matches!(check_jwks_url(url, true), Err(AuthError::JwksUrl(_))),
                "{url}"
            );
        }
    }

    #[test]
    fn la_source_http_applique_la_meme_regle() {
        let timeout = Duration::from_secs(1);
        assert!(HttpJwksFetcher::new("http://console:3000/api/auth/jwks", timeout, false).is_ok());
        assert!(matches!(
            HttpJwksFetcher::new("http://console.example.fr/jwks", timeout, false),
            Err(AuthError::JwksUrl(_))
        ));
    }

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
