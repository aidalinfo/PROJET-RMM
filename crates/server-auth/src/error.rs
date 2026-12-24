//! Erreurs de vérification. Aucune ne transporte le jeton ni un extrait du jeton : elles peuvent
//! finir dans un journal.

use thiserror::Error;

/// Raison d'un refus de jeton, ou d'un échec de récupération du JWKS.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum AuthError {
    /// Le jeton n'est pas un JWS compact (trois segments base64url) : c'est le cas d'un jeton de
    /// session opaque de Better Auth.
    #[error("jeton mal formé : {0}")]
    Malformed(&'static str),
    /// `typ` de l'en-tête inattendu : un jeton d'accès OAuth (`at+jwt`, RFC 9068) présenté à l'API de
    /// la console, ou un autre jeton présenté au serveur MCP.
    #[error("type de jeton inattendu")]
    InvalidType,
    /// Algorithme absent de la liste autorisée (dont `none`).
    #[error("algorithme de signature refusé : {0}")]
    UnsupportedAlgorithm(String),
    /// En-tête sans `kid` : impossible de choisir la clé.
    #[error("en-tête sans identifiant de clé (kid)")]
    MissingKid,
    /// En-tête portant un paramètre `crit` : aucune extension critique n'est prise en charge.
    #[error("en-tête avec extension critique non prise en charge")]
    UnsupportedCritical,
    /// `kid` inconnu, même après un rafraîchissement du JWKS.
    #[error("clé de signature inconnue : {0}")]
    UnknownKid(String),
    /// Signature invalide pour la clé désignée.
    #[error("signature invalide")]
    InvalidSignature,
    /// `exp` dépassé (au-delà de la tolérance).
    #[error("jeton expiré")]
    Expired,
    /// `nbf` ou `iat` dans le futur (au-delà de la tolérance).
    #[error("jeton pas encore valide")]
    NotYetValid,
    /// Durée de vie (`exp` − `iat`) au-delà du plafond : aucun émetteur légitime n'en signe (ADR 0040).
    #[error("durée de vie du jeton trop longue")]
    LifetimeTooLong,
    /// `iss` différent de l'émetteur attendu.
    #[error("émetteur inattendu")]
    InvalidIssuer,
    /// `aud` ne contient pas l'audience attendue.
    #[error("audience inattendue")]
    InvalidAudience,
    /// Revendications absentes ou mal typées.
    #[error("revendications invalides : {0}")]
    InvalidClaims(String),
    /// Le JWKS ne contient aucune clé Ed25519 utilisable.
    #[error("JWKS sans clé utilisable")]
    EmptyJwks,
    /// Échec de récupération du JWKS (réseau, statut HTTP, taille).
    #[error("récupération du JWKS impossible : {0}")]
    JwksFetch(String),
    /// URL du JWKS refusée (illisible, schéma inattendu, `http://` vers une adresse publique).
    #[error("URL du JWKS refusée : {0}")]
    JwksUrl(String),
    /// JWKS illisible.
    #[error("JWKS illisible : {0}")]
    JwksParse(String),
    /// Aucune clé assez récente : le JWKS n'a pas pu être relu depuis trop longtemps, ou depuis une
    /// invalidation (ADR 0040).
    #[error("JWKS indisponible : aucune clé assez récente")]
    JwksUnavailable,
    /// Jeton valide, mais sans organisation active (C1) : la requête doit être refusée.
    #[error("aucune organisation active dans le jeton")]
    NoActiveOrganization,
    /// Organisation active sans rôle associé : jeton incohérent, refusé.
    #[error("organisation active sans rôle")]
    MissingOrgRole,
}

impl AuthError {
    /// Nom stable de la variante, sans aucune donnée de l'appelant (`kid`, algorithme, message de
    /// lecture) : ce qui peut être journalisé d'un jeton refusé.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Malformed(_) => "malformed",
            Self::InvalidType => "invalid_type",
            Self::UnsupportedAlgorithm(_) => "unsupported_algorithm",
            Self::MissingKid => "missing_kid",
            Self::UnsupportedCritical => "unsupported_critical",
            Self::UnknownKid(_) => "unknown_kid",
            Self::InvalidSignature => "invalid_signature",
            Self::Expired => "expired",
            Self::NotYetValid => "not_yet_valid",
            Self::LifetimeTooLong => "lifetime_too_long",
            Self::InvalidIssuer => "invalid_issuer",
            Self::InvalidAudience => "invalid_audience",
            Self::InvalidClaims(_) => "invalid_claims",
            Self::EmptyJwks => "empty_jwks",
            Self::JwksFetch(_) => "jwks_fetch",
            Self::JwksUrl(_) => "jwks_url",
            Self::JwksParse(_) => "jwks_parse",
            Self::JwksUnavailable => "jwks_unavailable",
            Self::NoActiveOrganization => "no_active_organization",
            Self::MissingOrgRole => "missing_org_role",
        }
    }

    /// Vrai si le refus tient au JWKS (console injoignable, document invalide) et non au jeton :
    /// l'appelant répond « service indisponible », pas « jeton refusé ».
    pub fn is_unavailable(&self) -> bool {
        matches!(
            self,
            Self::EmptyJwks | Self::JwksFetch(_) | Self::JwksParse(_) | Self::JwksUnavailable
        )
    }
}
