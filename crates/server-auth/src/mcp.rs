//! Jeton d'accès du serveur MCP (ADR 0018).
//!
//! Émis par le fournisseur OAuth de la console (`@better-auth/oauth-provider`), signé par le même
//! plugin `jwt` que les jetons de l'API (mêmes clés, même JWKS : ADR 0002). Il s'en distingue par
//! son audience — la ressource MCP (`<console>/mcp`), jamais `rmm-server` — et par sa charge utile :
//! pas d'organisation active, mais la liste `orgs` des organisations de la personne **où l'accès des
//! agents IA est activé**, chacune avec son rôle. Le serveur choisit l'organisation de chaque appel
//! dans cette liste et revérifie le réglage en base.
//!
//! Charge utile attendue : `sub`, `email`, `role` (rôle global, facultatif), `orgs`
//! (`[{ "id", "role" }]`, absente = vide), `azp` et/ou `client_id` (client OAuth, **obligatoire** :
//! identiques s'ils figurent tous les deux), `scope` (chaîne séparée par des espaces), `iss`, `aud`,
//! `exp`, `iat`, `nbf` facultatif.
//!
//! Le client OAuth est une partie de l'identité de l'appelant : une demande d'action IA lui est
//! rattachée et aucun autre client ne peut la lire, la lister ni l'annuler (issue #66, ADR 0022).
//! Un jeton sans client, ou dont `azp` et `client_id` divergent, est refusé : aucune valeur de
//! secours.

use serde::Deserialize;

use crate::claims::{Audience, OrgId, Registered, TimeRules, check_registered};
use crate::error::AuthError;

/// Portée OAuth qui permet à un client de **proposer** des actions (ADR 0022) : chaque action reste
/// validée par la personne dans la console. Sans elle, les outils d'action sont refusés
/// (`insufficient_scope`) ; la lecture ne l'exige pas.
pub const SCOPE_ACTIONS: &str = "rmm:actions";

/// Une organisation lisible par le jeton, avec le rôle de la personne (valeur `member.role`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpOrg {
    pub id: OrgId,
    pub role: String,
}

/// Revendications vérifiées d'un jeton d'accès MCP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpClaims {
    /// Identifiant de l'utilisateur (`sub`).
    pub user_id: String,
    /// Adresse électronique (`email`).
    pub email: String,
    /// Rôle global du plugin `admin` (`role`), absent si le plugin ne l'a pas renseigné.
    pub user_role: Option<String>,
    /// Organisations lisibles (`orgs`), dans l'ordre du jeton.
    pub orgs: Vec<McpOrg>,
    /// Client OAuth (`azp`, sinon `client_id`) : toujours présent et non vide.
    pub client_id: String,
    /// Portées accordées (`scope`).
    pub scopes: Vec<String>,
    /// Émission, secondes Unix (`iat`).
    pub issued_at: Option<i64>,
    /// Expiration, secondes Unix (`exp`).
    pub expires_at: i64,
}

impl McpClaims {
    /// L'organisation `id` figure-t-elle dans le jeton ? Rend son rôle.
    pub fn org(&self, id: &str) -> Option<&McpOrg> {
        self.orgs.iter().find(|org| org.id.as_str() == id)
    }

    /// La portée `scope` a-t-elle été accordée au client ?
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scopes.iter().any(|granted| granted == scope)
    }
}

#[derive(Debug, Deserialize)]
struct RawOrg {
    id: String,
    role: String,
}

/// Charge utile brute, avant contrôle de `iss`, `aud` et des dates.
#[derive(Debug, Deserialize)]
pub(crate) struct RawMcpClaims {
    sub: String,
    email: String,
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    orgs: Option<Vec<RawOrg>>,
    #[serde(default)]
    azp: Option<String>,
    #[serde(default)]
    client_id: Option<String>,
    #[serde(default)]
    scope: Option<String>,
    iss: String,
    aud: Audience,
    exp: i64,
    #[serde(default)]
    nbf: Option<i64>,
    #[serde(default)]
    iat: Option<i64>,
}

impl RawMcpClaims {
    /// Contrôle émetteur, audience et dates, puis la forme de `orgs`.
    pub(crate) fn validate(
        self,
        issuer: &str,
        audience: &str,
        rules: TimeRules,
    ) -> Result<McpClaims, AuthError> {
        check_registered(
            &Registered {
                iss: &self.iss,
                aud: &self.aud,
                exp: self.exp,
                nbf: self.nbf,
                iat: self.iat,
            },
            issuer,
            audience,
            rules,
        )?;
        if self.sub.is_empty() {
            return Err(AuthError::InvalidClaims("sub vide".to_owned()));
        }
        let mut orgs = Vec::new();
        for org in self.orgs.unwrap_or_default() {
            if org.id.is_empty() || org.role.is_empty() {
                return Err(AuthError::InvalidClaims(
                    "orgs : identifiant et rôle attendus".to_owned(),
                ));
            }
            if orgs
                .iter()
                .any(|known: &McpOrg| known.id.as_str() == org.id)
            {
                return Err(AuthError::InvalidClaims(
                    "orgs : organisation en double".to_owned(),
                ));
            }
            orgs.push(McpOrg {
                id: OrgId::new(org.id),
                role: org.role,
            });
        }
        let client_id = match (
            self.azp.filter(|id| !id.is_empty()),
            self.client_id.filter(|id| !id.is_empty()),
        ) {
            (Some(azp), Some(client_id)) if azp != client_id => {
                return Err(AuthError::InvalidClaims(
                    "azp et client_id désignent deux clients différents".to_owned(),
                ));
            }
            (Some(id), _) | (None, Some(id)) => id,
            (None, None) => {
                return Err(AuthError::InvalidClaims(
                    "client OAuth absent (azp ou client_id)".to_owned(),
                ));
            }
        };
        let scopes = self
            .scope
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        Ok(McpClaims {
            user_id: self.sub,
            email: self.email,
            user_role: self.role,
            orgs,
            client_id,
            scopes,
            issued_at: self.iat,
            expires_at: self.exp,
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const ISS: &str = "https://console.rmm.test";
    const RESOURCE: &str = "https://console.rmm.test/mcp";
    const NOW: i64 = 1_800_000_000;

    fn payload() -> Value {
        json!({
            "sub": "u1",
            "email": "tech@rmm.test",
            "role": "user",
            "orgs": [{ "id": "o1", "role": "admin" }, { "id": "o2", "role": "viewer" }],
            "azp": "client-claude",
            "scope": "openid profile rmm:read",
            "iss": ISS,
            "aud": RESOURCE,
            "iat": NOW,
            "exp": NOW + 300,
        })
    }

    fn validate(payload: Value) -> Result<McpClaims, AuthError> {
        let raw: RawMcpClaims =
            serde_json::from_value(payload).map_err(|e| AuthError::InvalidClaims(e.to_string()))?;
        let rules = TimeRules {
            now: NOW,
            leeway: 10,
            max_lifetime: 300,
        };
        raw.validate(ISS, RESOURCE, rules)
    }

    #[test]
    fn charge_utile_complete() {
        let claims = validate(payload()).expect("jeton valide");
        assert_eq!(claims.user_id, "u1");
        assert_eq!(claims.email, "tech@rmm.test");
        assert_eq!(claims.user_role.as_deref(), Some("user"));
        assert_eq!(claims.orgs.len(), 2);
        assert_eq!(claims.org("o1").map(|o| o.role.as_str()), Some("admin"));
        assert!(claims.org("o3").is_none());
        assert_eq!(claims.client_id, "client-claude");
        assert_eq!(claims.scopes, ["openid", "profile", "rmm:read"]);
        assert!(claims.has_scope("rmm:read"));
        assert!(!claims.has_scope(SCOPE_ACTIONS));
        assert_eq!(claims.expires_at, NOW + 300);
    }

    #[test]
    fn orgs_absente_vaut_liste_vide_et_client_id_en_repli() {
        let mut payload = payload();
        let object = payload.as_object_mut().expect("objet");
        object.remove("orgs");
        object.remove("azp");
        object.remove("role");
        object.remove("scope");
        object.insert("client_id".into(), json!("client-2"));
        let claims = validate(payload).expect("jeton valide");
        assert!(claims.orgs.is_empty());
        assert_eq!(claims.client_id, "client-2");
        assert_eq!(claims.user_role, None);
        assert!(claims.scopes.is_empty());
    }

    #[test]
    fn client_oauth_absent_vide_ou_incoherent_refuse() {
        // Ni `azp` ni `client_id`.
        let mut absent = payload();
        absent.as_object_mut().expect("objet").remove("azp");
        assert!(matches!(validate(absent), Err(AuthError::InvalidClaims(_))));
        // Valeurs vides : comme absentes.
        let mut empty = payload();
        empty["azp"] = json!("");
        empty["client_id"] = json!("");
        assert!(matches!(validate(empty), Err(AuthError::InvalidClaims(_))));
        // Deux clients différents : l'identité n'est pas cohérente.
        let mut divergent = payload();
        divergent["client_id"] = json!("client-autre");
        assert!(matches!(
            validate(divergent),
            Err(AuthError::InvalidClaims(_))
        ));
        // Identiques : admis (forme du fournisseur OAuth de la console).
        let mut both = payload();
        both["client_id"] = json!("client-claude");
        assert_eq!(
            validate(both).expect("jeton valide").client_id,
            "client-claude"
        );
    }

    #[test]
    fn orgs_mal_formee_refusee() {
        for orgs in [
            json!("o1"),
            json!([{ "id": "o1" }]),
            json!([{ "id": "", "role": "owner" }]),
            json!([{ "id": "o1", "role": "owner" }, { "id": "o1", "role": "viewer" }]),
            json!([{ "id": 3, "role": "owner" }]),
        ] {
            let mut payload = payload();
            payload["orgs"] = orgs.clone();
            assert!(
                matches!(validate(payload), Err(AuthError::InvalidClaims(_))),
                "{orgs}"
            );
        }
    }

    #[test]
    fn audience_et_emetteur_controles() {
        let mut other_audience = payload();
        other_audience["aud"] = json!("rmm-server");
        assert_eq!(validate(other_audience), Err(AuthError::InvalidAudience));
        let mut other_issuer = payload();
        other_issuer["iss"] = json!("https://ailleurs.test");
        assert_eq!(validate(other_issuer), Err(AuthError::InvalidIssuer));
        let mut expired = payload();
        expired["exp"] = json!(NOW - 60);
        assert_eq!(validate(expired), Err(AuthError::Expired));
    }

    #[test]
    fn duree_de_vie_et_date_d_emission_bornees() {
        let dated = |iat: Value, exp: i64| {
            let mut payload = payload();
            payload["iat"] = iat;
            payload["exp"] = json!(exp);
            validate(payload)
        };
        // Durée des jetons légitimes : acceptée ; une seconde de plus : refusée.
        assert!(dated(json!(NOW), NOW + 300).is_ok());
        let long = dated(json!(NOW), NOW + 301);
        assert_eq!(long, Err(AuthError::LifetimeTooLong));
        // Émis il y a longtemps, encore valable : la durée totale compte, pas le reste à vivre.
        let old = dated(json!(NOW - 3600), NOW + 60);
        assert_eq!(old, Err(AuthError::LifetimeTooLong));
        let ancient = dated(json!(i64::MIN), NOW + 60);
        assert_eq!(ancient, Err(AuthError::LifetimeTooLong));
        // Date d'émission future : 10 s d'écart d'horloge au plus.
        assert!(dated(json!(NOW + 10), NOW + 310).is_ok());
        let future = dated(json!(NOW + 11), NOW + 311);
        assert_eq!(future, Err(AuthError::NotYetValid));
        // Date d'émission absente ou nulle.
        assert!(matches!(
            dated(Value::Null, NOW + 300),
            Err(AuthError::InvalidClaims(_))
        ));
        let mut absent = payload();
        absent.as_object_mut().expect("objet").remove("iat");
        assert!(matches!(validate(absent), Err(AuthError::InvalidClaims(_))));
    }
}
