//! Jetons de jambe : secrets à usage unique, liés à une session et au rôle d'une jambe.
//!
//! Le secret (32 octets aléatoires, encodés en base64url sans remplissage) n'est jamais conservé :
//! le relais garde son empreinte SHA-256 et compare en temps constant. Un jeton est consommé à sa
//! première présentation réussie ; il expire après une durée courte.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::time::Instant;

/// Longueur du secret, en octets.
const SECRET_BYTES: usize = 32;

/// Secret d'une jambe, à transmettre une seule fois à son destinataire.
pub struct LegSecret(String);

impl LegSecret {
    /// Valeur à transmettre (agent : dans `RelayOpen` ; spectateur : dans la réponse de l'API).
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub(crate) fn into_string(self) -> String {
        self.0
    }
}

impl std::fmt::Debug for LegSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LegSecret(…)")
    }
}

/// Empreinte d'un jeton en attente de présentation.
#[derive(Clone)]
pub(crate) struct Grant {
    hash: [u8; 32],
    expires_at: Instant,
}

/// Aléa du système indisponible : aucun jeton ne peut être émis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("aléa du système indisponible")]
pub struct RandomUnavailable;

impl Grant {
    /// Émet un nouveau jeton valable jusqu'à `expires_at`.
    pub(crate) fn issue(expires_at: Instant) -> Result<(Self, LegSecret), RandomUnavailable> {
        let mut secret = [0u8; SECRET_BYTES];
        getrandom::fill(&mut secret).map_err(|_| RandomUnavailable)?;
        let text = URL_SAFE_NO_PAD.encode(secret);
        let grant = Self {
            hash: digest(&text),
            expires_at,
        };
        Ok((grant, LegSecret(text)))
    }

    /// Le jeton présenté est-il celui-ci, et encore valable à `now` ? Comparaison en temps
    /// constant sur les empreintes.
    pub(crate) fn matches(&self, presented: &str, now: Instant) -> bool {
        let equal: bool = digest(presented).ct_eq(&self.hash).into();
        equal && now < self.expires_at
    }

    pub(crate) fn expired(&self, now: Instant) -> bool {
        now >= self.expires_at
    }
}

fn digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn un_jeton_n_est_reconnu_que_tel_quel_et_avant_son_expiration() {
        let now = Instant::now();
        let (grant, secret) = Grant::issue(now + Duration::from_secs(30)).expect("jeton");
        assert_eq!(
            secret.expose().len(),
            43,
            "32 octets en base64url sans remplissage"
        );
        assert!(grant.matches(secret.expose(), now));
        assert!(!grant.matches("", now));
        assert!(!grant.matches(&format!("{}x", secret.expose()), now));
        assert!(!grant.matches(secret.expose(), now + Duration::from_secs(30)));
        assert!(grant.expired(now + Duration::from_secs(31)));

        let (_, other) = Grant::issue(now + Duration::from_secs(30)).expect("jeton");
        assert_ne!(other.expose(), secret.expose());
        assert!(!grant.matches(other.expose(), now));
        assert_eq!(
            format!("{secret:?}"),
            "LegSecret(…)",
            "jamais de secret en journal"
        );
    }
}
