//! Revendications portées par le jeton, telles que les définit le `definePayload` du plugin `jwt` de
//! la console (contrat décrit dans l'ADR 0002).

use std::fmt;

use serde::Deserialize;

use crate::error::AuthError;

/// Identifiant d'organisation Better Auth (unité de cloisonnement, CDC §7.5).
///
/// Chaîne opaque : par défaut Better Auth génère des identifiants alphanumériques de 32 caractères,
/// pas des UUID.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize)]
#[serde(transparent)]
pub struct OrgId(String);

impl OrgId {
    /// Construit un identifiant d'organisation.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Identifiant sous forme de chaîne.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for OrgId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Revendications vérifiées d'un jeton Better Auth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claims {
    /// Identifiant de l'utilisateur (`sub`).
    pub user_id: String,
    /// Adresse électronique (`email`).
    pub email: String,
    /// Rôle global du plugin `admin` (`role`), absent si le plugin ne l'a pas renseigné. Peut être
    /// une liste séparée par des virgules (plusieurs rôles).
    pub user_role: Option<String>,
    /// Organisation active de la session (`org_id`).
    pub org_id: Option<OrgId>,
    /// Rôle de l'utilisateur dans l'organisation active (`org_role`).
    pub org_role: Option<String>,
    /// Émission, secondes Unix (`iat`).
    pub issued_at: Option<i64>,
    /// Connexion de la session de la console, secondes Unix (`auth_time`, = `session.createdAt`
    /// de Better Auth) : âge de la connexion, exigé récent pour valider une action d'agent IA
    /// (ADR 0022). Absent des jetons émis avant son ajout.
    pub auth_time: Option<i64>,
    /// Expiration, secondes Unix (`exp`).
    pub expires_at: i64,
}

/// Contexte d'organisation d'une requête de la console : présent par construction (C1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrgContext {
    /// Identifiant de l'utilisateur.
    pub user_id: String,
    /// Organisation active.
    pub org_id: OrgId,
    /// Rôle dans cette organisation.
    pub org_role: String,
}

impl Claims {
    /// Exige une organisation active et son rôle (C1) : toute requête de la console qui en est
    /// dépourvue doit être refusée par l'appelant.
    pub fn require_org(&self) -> Result<OrgContext, AuthError> {
        let Some(org_id) = &self.org_id else {
            return Err(AuthError::NoActiveOrganization);
        };
        let Some(org_role) = &self.org_role else {
            return Err(AuthError::MissingOrgRole);
        };
        Ok(OrgContext {
            user_id: self.user_id.clone(),
            org_id: org_id.clone(),
            org_role: org_role.clone(),
        })
    }
}

/// Charge utile brute, avant contrôle de `iss`, `aud` et des dates.
#[derive(Debug, Deserialize)]
pub(crate) struct RawClaims {
    pub sub: String,
    pub email: String,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub org_id: Option<OrgId>,
    #[serde(default)]
    pub org_role: Option<String>,
    pub iss: String,
    pub aud: Audience,
    pub exp: i64,
    #[serde(default)]
    pub nbf: Option<i64>,
    #[serde(default)]
    pub iat: Option<i64>,
    #[serde(default)]
    pub auth_time: Option<i64>,
}

/// `aud` : une chaîne ou une liste de chaînes (RFC 7519 §4.1.3).
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum Audience {
    One(String),
    Many(Vec<String>),
}

impl Audience {
    pub fn contains(&self, expected: &str) -> bool {
        match self {
            Self::One(aud) => aud == expected,
            Self::Many(auds) => auds.iter().any(|aud| aud == expected),
        }
    }
}

/// Revendications enregistrées (RFC 7519) contrôlées pour tout jeton.
pub(crate) struct Registered<'a> {
    pub iss: &'a str,
    pub aud: &'a Audience,
    pub exp: i64,
    pub nbf: Option<i64>,
    pub iat: Option<i64>,
}

/// Règles de dates, en secondes ; `now` en secondes Unix.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TimeRules {
    pub now: i64,
    pub leeway: i64,
    /// Durée de vie maximale, de `iat` à `exp`.
    pub max_lifetime: i64,
}

/// Contrôle émetteur, audience et dates.
///
/// `iat` est exigé, ne peut être dans le futur au-delà de la tolérance, et `exp` le suit de
/// `max_lifetime` au plus : quelle que soit la charge utile signée, un jeton ne vaut donc jamais au-delà
/// de `now + leeway + max_lifetime` (ADR 0040). La tolérance ne s'ajoute pas à la durée : `iat` et `exp`
/// viennent de la même horloge.
pub(crate) fn check_registered(
    claims: &Registered<'_>,
    issuer: &str,
    audience: &str,
    rules: TimeRules,
) -> Result<(), AuthError> {
    let TimeRules {
        now,
        leeway,
        max_lifetime,
    } = rules;
    if claims.iss != issuer {
        return Err(AuthError::InvalidIssuer);
    }
    if !claims.aud.contains(audience) {
        return Err(AuthError::InvalidAudience);
    }
    if claims.exp.saturating_add(leeway) <= now {
        return Err(AuthError::Expired);
    }
    let nbf = claims.nbf.unwrap_or(i64::MIN);
    if nbf.saturating_sub(leeway) > now {
        return Err(AuthError::NotYetValid);
    }
    let iat = claims
        .iat
        .ok_or_else(|| AuthError::InvalidClaims("iat absent".to_owned()))?;
    if iat.saturating_sub(leeway) > now {
        return Err(AuthError::NotYetValid);
    }
    if claims.exp.saturating_sub(iat) > max_lifetime {
        return Err(AuthError::LifetimeTooLong);
    }
    Ok(())
}

impl RawClaims {
    /// Contrôle émetteur, audience et dates.
    pub fn validate(
        self,
        issuer: &str,
        audience: &str,
        rules: TimeRules,
    ) -> Result<Claims, AuthError> {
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
        Ok(Claims {
            user_id: self.sub,
            email: self.email,
            user_role: self.role,
            org_id: self.org_id.filter(|id| !id.0.is_empty()),
            org_role: self.org_role,
            issued_at: self.iat,
            auth_time: self.auth_time,
            expires_at: self.exp,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claims(org_id: Option<&str>, org_role: Option<&str>) -> Claims {
        Claims {
            user_id: "u1".to_owned(),
            email: "a@b.test".to_owned(),
            user_role: Some("user".to_owned()),
            org_id: org_id.map(OrgId::new),
            org_role: org_role.map(str::to_owned),
            issued_at: None,
            auth_time: None,
            expires_at: 0,
        }
    }

    #[test]
    fn require_org_rend_le_contexte() {
        let ctx = claims(Some("o1"), Some("owner"))
            .require_org()
            .expect("contexte");
        assert_eq!(ctx.org_id, OrgId::new("o1"));
        assert_eq!(ctx.org_role, "owner");
        assert_eq!(ctx.user_id, "u1");
    }

    #[test]
    fn require_org_refuse_sans_organisation() {
        assert_eq!(
            claims(None, None).require_org(),
            Err(AuthError::NoActiveOrganization)
        );
    }

    #[test]
    fn require_org_refuse_sans_role() {
        assert_eq!(
            claims(Some("o1"), None).require_org(),
            Err(AuthError::MissingOrgRole)
        );
    }

    #[test]
    fn audience_chaine_ou_liste() {
        assert!(Audience::One("a".to_owned()).contains("a"));
        assert!(Audience::Many(vec!["x".to_owned(), "a".to_owned()]).contains("a"));
        assert!(!Audience::Many(vec![]).contains("a"));
    }
}
