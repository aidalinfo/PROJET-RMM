//! Revérification du technicien pendant une jambe spectateur (#99).
//!
//! La chaîne de l'API (jeton, organisation, liste d'IP, capacité) n'est passée qu'à l'ouverture du
//! WebSocket. Pour qu'une session ne vive pas plus longtemps que le droit de celui qui la tient, la
//! jambe d'un navigateur porte une **autorisation à échéance** ([`ViewerLease`]) : celle du jeton
//! présenté à l'ouverture. Avant l'échéance, le navigateur envoie sur la jambe, en **texte**, un
//! jeton neuf (`{"type":"renew","token":"<jwt>"}`) ; le relais le fait revérifier par l'API
//! ([`ViewerAuthority`]), qui relit tout ce que relit une requête (rôle dans `member` porté par le
//! jeton neuf, organisation, liste d'IP, interrupteurs, capacité). Sans jeton neuf valable à
//! l'échéance, ou sur un refus, la jambe est fermée.
//!
//! Les trames texte ne vont jamais à l'agent : le renouvellement reste entre le navigateur et le
//! relais, et le protocole de l'agent n'en sait rien.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use tokio::time::Instant;
/// Coupure d'une jambe décidée par le serveur ([`ViewerLease::revoked`]).
pub use tokio_util::sync::CancellationToken;

/// Taille maximale d'une trame de renouvellement (un JWT de la console fait moins de 2 Kio).
pub(crate) const MAX_RENEWAL_BYTES: usize = 8 * 1024;

/// Motif de fermeture d'une jambe dont l'autorisation a expiré sans jeton neuf.
pub const AUTHORIZATION_EXPIRED_REASON: &str = "autorisation du technicien expirée";
/// Motif de fermeture d'une jambe dont le jeton neuf a été refusé (membre retiré, rétrogradé,
/// banni, session révoquée, adresse IP sortie de la liste, fonctionnalité coupée).
pub const AUTHORIZATION_REVOKED_REASON: &str = "autorisation du technicien retirée";
/// Motif de fermeture d'une jambe coupée par le serveur ([`ViewerLease::revoked`]) : une session de
/// dépannage visuel d'un agent IA s'est ouverte pour le technicien (issue #49).
pub const AUTHORIZATION_SUSPENDED_REASON: &str =
    "jambe coupée : une session de dépannage visuel d'un agent IA est ouverte pour vous";

/// Refus d'un renouvellement ; le motif reste dans le journal du serveur et l'audit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenewalDenied(pub &'static str);

/// Revérifie le technicien d'une jambe spectateur avec un jeton neuf.
pub trait ViewerAuthority: Send + Sync {
    /// Revérifie `token` pour le technicien et l'organisation de la jambe. Rend l'échéance de la
    /// nouvelle autorisation, ou un refus.
    fn renew<'a>(
        &'a self,
        token: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Instant, RenewalDenied>> + Send + 'a>>;
}

/// Autorisation d'une jambe spectateur : valable jusqu'à `valid_until`, renouvelable par
/// `authority`, coupée sans attendre l'échéance quand le serveur annule `revoked` (issue #49 : une
/// session de dépannage visuel d'un agent IA s'ouvre pour le technicien).
#[derive(Clone)]
pub struct ViewerLease {
    pub valid_until: Instant,
    pub authority: Arc<dyn ViewerAuthority>,
    pub revoked: CancellationToken,
}

impl std::fmt::Debug for ViewerLease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewerLease")
            .field("valid_until", &self.valid_until)
            .finish_non_exhaustive()
    }
}

/// Jeton d'une trame texte de renouvellement, `None` si elle n'en est pas une : un objet
/// `{"type":"renew","token":"…"}`, sans autre champ.
pub(crate) fn renewal_token(text: &str) -> Option<String> {
    if text.len() > MAX_RENEWAL_BYTES {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let object = value.as_object()?;
    if object.len() != 2 || object.get("type")?.as_str()? != "renew" {
        return None;
    }
    let token = object.get("token")?.as_str()?;
    (!token.is_empty()).then(|| token.to_owned())
}

/// Attend la coupure décidée par le serveur, ou jamais sans autorisation (spectateur interne).
pub(crate) async fn revocation(lease: Option<&ViewerLease>) {
    match lease {
        Some(lease) => lease.revoked.cancelled().await,
        None => std::future::pending().await,
    }
}

/// Attend l'échéance, ou jamais sans autorisation à échéance (spectateur interne).
pub(crate) async fn expiry(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seule_une_trame_renew_porte_un_jeton() {
        assert_eq!(
            renewal_token(r#"{"type":"renew","token":"a.b.c"}"#).as_deref(),
            Some("a.b.c")
        );
        assert_eq!(renewal_token(r#"{"type":"renew","token":""}"#), None);
        assert_eq!(renewal_token(r#"{"type":"other","token":"a.b.c"}"#), None);
        assert_eq!(
            renewal_token(r#"{"type":"renew","token":"a","extra":1}"#),
            None
        );
        assert_eq!(renewal_token("pas du json"), None);
        let huge = format!(
            r#"{{"type":"renew","token":"{}"}}"#,
            "a".repeat(MAX_RENEWAL_BYTES)
        );
        assert_eq!(renewal_token(&huge), None);
    }
}
