//! Identifiants échangés entre l'agent et le serveur.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Identité d'un agent : empreinte SHA-256 de sa clé publique Ed25519 (CDC §4.3, mécanisme 1 ; S4).
///
/// Elle dérive de la clé générée sur le poste : aucun secret partagé n'est distribué, et rien côté
/// serveur ne permet d'usurper un agent. Représentation textuelle : 64 caractères hexadécimaux
/// minuscules.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AgentId([u8; 32]);

impl AgentId {
    /// Calcule l'identité d'un agent à partir de sa clé publique.
    pub fn from_public_key(public_key: &[u8; 32]) -> Self {
        Self(Sha256::digest(public_key).into())
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for AgentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&hex::encode(self.0))
    }
}

impl fmt::Debug for AgentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AgentId({self})")
    }
}

/// Erreur de lecture d'un identifiant d'agent.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("identifiant d'agent invalide : 64 caractères hexadécimaux minuscules attendus")]
pub struct InvalidAgentId;

impl FromStr for AgentId {
    type Err = InvalidAgentId;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.len() != 64 || text.bytes().any(|b| b.is_ascii_uppercase()) {
            return Err(InvalidAgentId);
        }
        let mut bytes = [0u8; 32];
        hex::decode_to_slice(text, &mut bytes).map_err(|_| InvalidAgentId)?;
        Ok(Self(bytes))
    }
}

impl Serialize for AgentId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for AgentId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

macro_rules! uuid_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub Uuid);

        impl $name {
            /// Nouvel identifiant aléatoire (UUID v4).
            pub fn new_random() -> Self {
                Self(Uuid::new_v4())
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0, f)
            }
        }

        impl FromStr for $name {
            type Err = uuid::Error;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                Uuid::parse_str(text).map(Self)
            }
        }
    };
}

uuid_id!(
    /// Exécution d'une commande ou d'un script sur un agent.
    JobId
);
uuid_id!(
    /// Requête ponctuelle avec réponse (inventaire, page de journal, liste de correctifs…).
    RequestId
);
uuid_id!(
    /// Session ouverte sur le relais (terminal, bureau, transfert).
    SessionId
);
uuid_id!(
    /// Déploiement d'un paquet sur une machine.
    DeploymentId
);
uuid_id!(
    /// Transfert de fichier.
    TransferId
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_identite_est_l_empreinte_sha256_de_la_cle_publique() {
        let key = [7u8; 32];
        let id = AgentId::from_public_key(&key);
        let expected: [u8; 32] = Sha256::digest(key).into();
        assert_eq!(id.as_bytes(), &expected);
        assert_eq!(id.to_string(), hex::encode(expected));
    }

    #[test]
    fn l_identite_fait_l_aller_retour_en_texte_et_en_json() {
        let id = AgentId::from_public_key(&[1u8; 32]);
        assert_eq!(id.to_string().parse::<AgentId>(), Ok(id));
        let json = serde_json::to_string(&id).expect("sérialisation");
        assert_eq!(json, format!("\"{id}\""));
        assert_eq!(
            serde_json::from_str::<AgentId>(&json).expect("désérialisation"),
            id
        );
    }

    #[test]
    fn une_identite_mal_formee_est_refusee() {
        assert_eq!("abc".parse::<AgentId>(), Err(InvalidAgentId));
        let upper = AgentId::from_public_key(&[2u8; 32])
            .to_string()
            .to_uppercase();
        assert_eq!(upper.parse::<AgentId>(), Err(InvalidAgentId));
        let not_hex = "z".repeat(64);
        assert_eq!(not_hex.parse::<AgentId>(), Err(InvalidAgentId));
        assert!(serde_json::from_str::<AgentId>("\"00\"").is_err());
    }

    #[test]
    fn les_identifiants_uuid_sont_des_chaines_json() {
        let job = JobId::new_random();
        let json = serde_json::to_string(&job).expect("sérialisation");
        assert_eq!(json, format!("\"{job}\""));
        assert_eq!(job.to_string().parse::<JobId>().expect("lecture"), job);
    }
}
