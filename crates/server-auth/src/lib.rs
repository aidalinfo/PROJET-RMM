//! Vérification locale des jetons émis par Better Auth (console Nuxt / Nitro) — CDC §4.6.2, annexe C.4.
//!
//! La console obtient un JWT signé par le plugin `jwt` de Better Auth (`GET /api/auth/token`, ou
//! l'en-tête `set-auth-jwt` de `/api/auth/get-session`) et le présente aux services Rust. Ceux-ci le
//! vérifient **localement** contre le JWKS publié sur `/api/auth/jwks`, mis en cache : ni base de
//! données ni rappel de Nitro par requête. Le test réel qui fonde ce choix est consigné dans
//! `docs/adr/0002-jeton-better-auth.md`.
//!
//! Seul l'algorithme réellement émis par Better Auth est accepté : `EdDSA` sur Ed25519. `none` et tout
//! autre algorithme sont refusés avant même de chercher la clé.
//!
//! Une requête de la console doit porter une organisation (C1, §7.5) : [`Claims::require_org`] rend
//! le contexte d'organisation ou une erreur, que l'appelant transforme en refus.

// Les tests peuvent `expect` (lint `expect_used` du workspace). Dispense portée par chaque crate
// (et non par un `clippy.toml`, que les chaînes de construction des binaires ne copient pas).
#![cfg_attr(test, allow(clippy::expect_used))]

mod claims;
mod error;
mod jwks;
mod mcp;
mod verifier;

pub use claims::{Claims, OrgContext, OrgId};
pub use error::AuthError;
pub use jwks::{
    HttpJwksFetcher, JWKS_ALLOW_PUBLIC_HTTP_ENV, JwksFetcher, StaticJwks, check_jwks_url,
};
pub use mcp::{McpClaims, McpOrg, SCOPE_ACTIONS};
pub use verifier::{
    DEFAULT_JWKS_MAX_STALE_AGE, JWKS_CACHE_TTL, JwksStatus, JwksVerifier, MAX_TOKEN_LIFETIME,
    VerifierConfig,
};
