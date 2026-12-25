//! Poignée de main de l'agent (CDC §4.3, mécanisme 1 ; annexe C.2).
//!
//! Propriétés visées, reprises de l'implémentation de référence sans en copier le protocole :
//! - **épinglage** : l'agent compare l'empreinte du certificat TLS qu'il voit à celle qu'il a
//!   enregistrée à l'enrôlement, et coupe si elles diffèrent (un proxy TLS fait échouer, S3) ;
//! - **identité dérivée de la clé** : l'agent prouve qu'il détient la clé privée dont l'empreinte
//!   publique est son identité ([`AgentId`]) ; la clé ne quitte jamais le poste (S4) ;
//! - **anti-rejeu** : chaque signature porte sur une transcription qui contient un nonce frais de
//!   chaque côté ; une signature capturée ne vaut pour aucune autre connexion ;
//! - **séparation des rôles** : l'agent et le serveur signent la même transcription précédée d'un
//!   préfixe différent, si bien qu'une signature de l'un ne peut pas servir pour l'autre.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::encoding::{base64_array, hex_sha256};
use crate::ids::AgentId;

/// Longueur des nonces, en octets.
pub const NONCE_LEN: usize = 32;

/// Préfixe de la transcription, versionné avec la poignée de main.
const TRANSCRIPT_LABEL: &[u8] = b"rmm-handshake-v1";
const AGENT_ROLE: &[u8] = b"agent";
const SERVER_ROLE: &[u8] = b"server";

/// Empreinte SHA-256 d'un certificat X.509 encodé en DER.
pub fn certificate_fingerprint(certificate_der: &[u8]) -> [u8; 32] {
    Sha256::digest(certificate_der).into()
}

/// Étape 1 — l'agent ouvre la session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentHello {
    /// Version du protocole parlée par l'agent.
    pub protocol_version: u16,
    /// Empreinte du certificat TLS du serveur **tel que l'agent l'a vu**.
    #[serde(with = "hex_sha256")]
    pub server_certificate_sha256: [u8; 32],
    #[serde(with = "base64_array")]
    pub agent_nonce: [u8; NONCE_LEN],
}

/// Étape 2 — le serveur répond avec l'empreinte de son propre certificat et son nonce.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerChallenge {
    pub protocol_version: u16,
    #[serde(with = "hex_sha256")]
    pub server_certificate_sha256: [u8; 32],
    #[serde(with = "base64_array")]
    pub server_nonce: [u8; NONCE_LEN],
}

/// Étape 3 — l'agent prouve son identité.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentAuth {
    /// Clé publique Ed25519 de l'agent ; son empreinte est l'[`AgentId`].
    #[serde(with = "base64_array")]
    pub agent_public_key: [u8; 32],
    /// Signature Ed25519 de la transcription, rôle « agent ».
    #[serde(with = "base64_array")]
    pub signature: [u8; 64],
    pub info: AgentInfo,
    /// Présent au premier démarrage seulement : jeton de groupe à durée et usages limités (S5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enrollment_token: Option<String>,
}

/// Étape 4 — réponse du serveur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum ServerAuth {
    Accepted {
        agent_id: AgentId,
        /// Clé publique d'identité du serveur. L'agent l'enregistre à l'enrôlement et refuse
        /// ensuite toute autre clé.
        #[serde(with = "base64_array")]
        server_public_key: [u8; 32],
        /// Signature Ed25519 de la transcription, rôle « serveur ».
        #[serde(with = "base64_array")]
        signature: [u8; 64],
        /// Intervalle de battement de cœur, en secondes. **Le serveur envoie un
        /// [`crate::messages::ServerMessage::Ping`] à cet intervalle** ; l'agent tient la connexion
        /// pour morte après plusieurs intervalles sans aucune trame, et se reconnecte.
        heartbeat_secs: u32,
    },
    Rejected {
        reason: RejectReason,
    },
}

/// Motif de refus d'une poignée de main. Volontairement grossier : le détail reste au journal du
/// serveur, il n'aide pas un attaquant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RejectReason {
    /// Version de protocole non prise en charge par le serveur.
    UnsupportedVersion,
    /// Empreinte de certificat incohérente : interception TLS probable.
    CertificateMismatch,
    /// Signature invalide.
    InvalidSignature,
    /// Agent inconnu et pas de jeton d'enrôlement valable (absent, expiré, épuisé ou révoqué).
    EnrollmentRefused,
    /// Agent connu mais désactivé ou retiré du parc.
    AgentDisabled,
}

/// Ce que l'agent annonce de lui-même à chaque connexion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentInfo {
    pub agent_version: String,
    pub os: OsFamily,
    pub arch: Arch,
    pub hostname: String,
    pub os_version: String,
    /// Les capacités inconnues de cette version (agent plus récent) sont ignorées : le serveur
    /// n'envoie pas d'ordre pour une fonction qu'il ne connaît pas.
    #[serde(deserialize_with = "known_capabilities")]
    pub capabilities: Vec<AgentCapability>,
    /// Candidat d'une auto-mise à jour **en période d'essai** (ADR 0007, étape 4) : lancé par
    /// l'ancien agent, pas par le gestionnaire de services. Sa version n'est pas la version
    /// installée : le serveur ne l'enregistre pas et n'en tire pas le succès de la mise à jour,
    /// acquis seulement à la connexion de l'agent relancé après la bascule. Absent des agents
    /// antérieurs : lu comme faux. Non écrit quand il est faux : l'annonce d'un agent hors essai
    /// ne change pas.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_probation: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OsFamily {
    Windows,
    Linux,
    Macos,
    /// Téléphone ou tablette Android (lot 13, ADR 0020) : agent en application, sans service
    /// système ; ses capacités annoncées disent ce qu'il sait faire (pas de terminal ni de fichiers).
    Android,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arch {
    X86_64,
    Aarch64,
}

/// Fonctions que l'agent sait rendre sur ce poste. Le serveur n'envoie pas d'ordre pour une fonction
/// absente (ex. pas de journaux d'événements hors Windows).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentCapability {
    Inventory,
    Command,
    Terminal,
    EventLog,
    Packages,
    WindowsUpdate,
    Files,
    Desktop,
    SelfUpdate,
    /// L'utilisateur du poste peut demander de l'aide depuis l'agent
    /// ([`crate::messages::AgentMessage::HelpRequest`] ; agent Android, lot 13).
    HelpRequest,
    /// L'agent passe les paramètres d'un [`crate::command::RunCommand`] à l'interpréteur, en
    /// variables d'environnement. Un agent qui ne l'annonce pas ignorerait le champ : le serveur
    /// ne lui envoie pas d'ordre paramétré.
    CommandParameters,
    /// L'agent sait arrêter une installation de paquet en cours
    /// ([`crate::messages::ServerMessage::CancelDeployment`]). Un agent qui ne l'annonce pas va au
    /// bout de l'installation, et le serveur le dit. L'agent garde aussi le résultat d'un paquet jusqu'à
    /// [`crate::messages::ServerMessage::PackageResultRecorded`], que le serveur ne lui envoie qu'à
    /// cette condition.
    DeploymentCancel,
}

/// Lit la liste des capacités en écartant celles que cette version ne connaît pas.
fn known_capabilities<'de, D>(deserializer: D) -> Result<Vec<AgentCapability>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Entry {
        Known(AgentCapability),
        Unknown(serde::de::IgnoredAny),
    }
    let entries = Vec::<Entry>::deserialize(deserializer)?;
    Ok(entries
        .into_iter()
        .filter_map(|entry| match entry {
            Entry::Known(capability) => Some(capability),
            Entry::Unknown(_) => None,
        })
        .collect())
}

/// Transcription signée par les deux parties : empreinte SHA-256 de tout ce qui a été échangé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transcript([u8; 32]);

impl Transcript {
    /// Construit la transcription. Le serveur utilise l'empreinte de **son** certificat ; l'agent
    /// celle du certificat qu'il a vu. Si un intermédiaire s'est interposé, elles diffèrent et les
    /// signatures ne se vérifient pas.
    pub fn new(
        protocol_version: u16,
        server_certificate_sha256: &[u8; 32],
        agent_nonce: &[u8; NONCE_LEN],
        server_nonce: &[u8; NONCE_LEN],
        agent_public_key: &[u8; 32],
    ) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(TRANSCRIPT_LABEL);
        hasher.update(protocol_version.to_be_bytes());
        hasher.update(server_certificate_sha256);
        hasher.update(agent_nonce);
        hasher.update(server_nonce);
        hasher.update(agent_public_key);
        Self(hasher.finalize().into())
    }

    fn message(&self, role: &[u8]) -> Vec<u8> {
        role_message(role, &self.0)
    }

    /// Signature de l'agent.
    pub fn sign_as_agent(&self, key: &SigningKey) -> [u8; 64] {
        key.sign(&self.message(AGENT_ROLE)).to_bytes()
    }

    /// Signature du serveur.
    pub fn sign_as_server(&self, key: &SigningKey) -> [u8; 64] {
        key.sign(&self.message(SERVER_ROLE)).to_bytes()
    }

    /// Vérifie une signature d'agent ; rend l'identité de l'agent si elle est valide.
    pub fn verify_agent(
        &self,
        agent_public_key: &[u8; 32],
        signature: &[u8; 64],
    ) -> Result<AgentId, HandshakeError> {
        verify(agent_public_key, &self.message(AGENT_ROLE), signature)?;
        Ok(AgentId::from_public_key(agent_public_key))
    }

    /// Vérifie une signature du serveur.
    pub fn verify_server(
        &self,
        server_public_key: &[u8; 32],
        signature: &[u8; 64],
    ) -> Result<(), HandshakeError> {
        verify(server_public_key, &self.message(SERVER_ROLE), signature)
    }
}

pub(crate) fn verify(
    public_key: &[u8; 32],
    message: &[u8],
    signature: &[u8; 64],
) -> Result<(), HandshakeError> {
    let key = VerifyingKey::from_bytes(public_key).map_err(|_| HandshakeError::InvalidPublicKey)?;
    key.verify_strict(message, &Signature::from_bytes(signature))
        .map_err(|_| HandshakeError::InvalidSignature)
}

/// Message signé par une clé d'identité : rôle, octet nul, empreinte. Un rôle ne contient jamais
/// d'octet nul : une signature faite pour un rôle ne vaut donc pour aucun autre.
pub(crate) fn role_message(role: &[u8], digest: &[u8; 32]) -> Vec<u8> {
    let mut message = Vec::with_capacity(role.len() + 1 + digest.len());
    message.extend_from_slice(role);
    message.push(0);
    message.extend_from_slice(digest);
    message
}

/// Contrôles de l'agent sur la réponse du serveur à l'étape 2.
///
/// `seen` est l'empreinte du certificat présenté pendant la poignée de main TLS ; `pinned` celle
/// enregistrée à l'enrôlement (absente au tout premier contact, où l'agent fait confiance au
/// certificat fourni avec son installeur).
pub fn check_server_challenge(
    challenge: &ServerChallenge,
    seen: &[u8; 32],
    pinned: Option<&[u8; 32]>,
) -> Result<(), HandshakeError> {
    if challenge.protocol_version != crate::PROTOCOL_VERSION {
        return Err(HandshakeError::UnsupportedVersion(
            challenge.protocol_version,
        ));
    }
    if let Some(pinned) = pinned
        && pinned != seen
    {
        return Err(HandshakeError::PinMismatch);
    }
    if &challenge.server_certificate_sha256 != seen {
        return Err(HandshakeError::CertificateMismatch);
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HandshakeError {
    #[error("version de protocole non prise en charge : {0}")]
    UnsupportedVersion(u16),
    #[error("le certificat du serveur ne correspond pas au certificat épinglé")]
    PinMismatch,
    #[error("le serveur et l'agent ne voient pas le même certificat : interception TLS probable")]
    CertificateMismatch,
    #[error("clé publique Ed25519 invalide")]
    InvalidPublicKey,
    #[error("signature invalide")]
    InvalidSignature,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent_key() -> SigningKey {
        SigningKey::from_bytes(&[11u8; 32])
    }

    fn server_key() -> SigningKey {
        SigningKey::from_bytes(&[22u8; 32])
    }

    fn transcript(cert: [u8; 32], agent_nonce: [u8; 32], server_nonce: [u8; 32]) -> Transcript {
        let public = agent_key().verifying_key().to_bytes();
        Transcript::new(
            crate::PROTOCOL_VERSION,
            &cert,
            &agent_nonce,
            &server_nonce,
            &public,
        )
    }

    #[test]
    fn une_poignee_de_main_complete_se_verifie_des_deux_cotes() {
        let cert = certificate_fingerprint(b"certificat DER");
        let seen_by_agent = transcript(cert, [1; 32], [2; 32]);
        let signature = seen_by_agent.sign_as_agent(&agent_key());

        let seen_by_server = transcript(cert, [1; 32], [2; 32]);
        let public = agent_key().verifying_key().to_bytes();
        let id = seen_by_server
            .verify_agent(&public, &signature)
            .expect("signature agent");
        assert_eq!(id, AgentId::from_public_key(&public));

        let server_signature = seen_by_server.sign_as_server(&server_key());
        let server_public = server_key().verifying_key().to_bytes();
        seen_by_agent
            .verify_server(&server_public, &server_signature)
            .expect("signature serveur");
    }

    #[test]
    fn une_signature_rejouee_sur_une_autre_connexion_est_refusee() {
        let cert = certificate_fingerprint(b"certificat DER");
        let first = transcript(cert, [1; 32], [2; 32]);
        let signature = first.sign_as_agent(&agent_key());
        let replay = transcript(cert, [1; 32], [3; 32]);
        let public = agent_key().verifying_key().to_bytes();
        assert_eq!(
            replay.verify_agent(&public, &signature),
            Err(HandshakeError::InvalidSignature)
        );
    }

    #[test]
    fn une_interception_tls_fait_echouer_la_signature() {
        let real = certificate_fingerprint(b"certificat du serveur");
        let proxy = certificate_fingerprint(b"certificat du proxy");
        let signature = transcript(proxy, [1; 32], [2; 32]).sign_as_agent(&agent_key());
        let public = agent_key().verifying_key().to_bytes();
        let server_side = transcript(real, [1; 32], [2; 32]);
        assert_eq!(
            server_side.verify_agent(&public, &signature),
            Err(HandshakeError::InvalidSignature)
        );
    }

    #[test]
    fn une_signature_d_agent_ne_vaut_pas_signature_de_serveur() {
        let t = transcript([9; 32], [1; 32], [2; 32]);
        let signature = t.sign_as_agent(&agent_key());
        let public = agent_key().verifying_key().to_bytes();
        assert_eq!(
            t.verify_server(&public, &signature),
            Err(HandshakeError::InvalidSignature)
        );
    }

    #[test]
    fn l_agent_coupe_si_le_certificat_ne_correspond_pas_a_l_epingle() {
        let pinned = [1u8; 32];
        let seen = [2u8; 32];
        let challenge = ServerChallenge {
            protocol_version: crate::PROTOCOL_VERSION,
            server_certificate_sha256: seen,
            server_nonce: [0; 32],
        };
        assert_eq!(
            check_server_challenge(&challenge, &seen, Some(&pinned)),
            Err(HandshakeError::PinMismatch)
        );
        assert_eq!(
            check_server_challenge(&challenge, &seen, Some(&seen)),
            Ok(())
        );
        assert_eq!(check_server_challenge(&challenge, &seen, None), Ok(()));
    }

    #[test]
    fn l_agent_coupe_si_le_serveur_voit_un_autre_certificat() {
        let challenge = ServerChallenge {
            protocol_version: crate::PROTOCOL_VERSION,
            server_certificate_sha256: [3; 32],
            server_nonce: [0; 32],
        };
        assert_eq!(
            check_server_challenge(&challenge, &[4; 32], None),
            Err(HandshakeError::CertificateMismatch)
        );
    }

    #[test]
    fn une_version_inconnue_est_refusee() {
        let challenge = ServerChallenge {
            protocol_version: crate::PROTOCOL_VERSION + 1,
            server_certificate_sha256: [3; 32],
            server_nonce: [0; 32],
        };
        assert_eq!(
            check_server_challenge(&challenge, &[3; 32], None),
            Err(HandshakeError::UnsupportedVersion(
                crate::PROTOCOL_VERSION + 1
            ))
        );
    }

    #[test]
    fn une_capacite_inconnue_est_ignoree() {
        let info = serde_json::json!({
            "agent_version": "9.0.0",
            "os": "linux",
            "arch": "x86_64",
            "hostname": "pc",
            "os_version": "12",
            "capabilities": ["inventory", "touch_input", "desktop"],
        });
        let info: AgentInfo = serde_json::from_value(info).expect("lecture");
        assert_eq!(
            info.capabilities,
            vec![AgentCapability::Inventory, AgentCapability::Desktop]
        );
    }

    #[test]
    fn une_famille_de_systeme_inconnue_reste_illisible() {
        // Le serveur refuse alors l'agent explicitement (passerelle) au lieu de l'enregistrer.
        let mut info = serde_json::json!({
            "agent_version": "9.0.0",
            "os": "fuchsia",
            "arch": "aarch64",
            "hostname": "tel",
            "os_version": "15",
            "capabilities": [],
        });
        assert!(serde_json::from_value::<AgentInfo>(info.clone()).is_err());
        // Android est connu depuis le lot 13 (ADR 0020).
        info["os"] = "android".into();
        let android: AgentInfo = serde_json::from_value(info).expect("lecture");
        assert_eq!(android.os, OsFamily::Android);
    }

    #[test]
    fn les_messages_de_poignee_de_main_font_l_aller_retour_json() {
        let hello = AgentHello {
            protocol_version: 1,
            server_certificate_sha256: [0xab; 32],
            agent_nonce: [5; 32],
        };
        let json = serde_json::to_value(&hello).expect("sérialisation");
        assert_eq!(json["server_certificate_sha256"], "ab".repeat(32));
        assert_eq!(
            serde_json::from_value::<AgentHello>(json).expect("lecture"),
            hello
        );

        let auth = ServerAuth::Rejected {
            reason: RejectReason::EnrollmentRefused,
        };
        let json = serde_json::to_value(&auth).expect("sérialisation");
        assert_eq!(
            json,
            serde_json::json!({"result": "rejected", "reason": "enrollment_refused"})
        );
    }

    #[test]
    fn la_periode_d_essai_est_annoncee_et_absente_vaut_faux() {
        // Annonce d'un agent antérieur au champ : lue comme hors essai.
        let json = serde_json::json!({
            "agent_version": "0.1.0",
            "os": "windows",
            "arch": "x86_64",
            "hostname": "PC-1",
            "os_version": "11",
            "capabilities": ["self_update"],
        });
        let info: AgentInfo = serde_json::from_value(json.clone()).expect("lecture");
        assert!(!info.on_probation);
        // Hors essai, le champ n'est pas écrit : l'annonce reste celle d'avant.
        assert_eq!(serde_json::to_value(&info).expect("json"), json);

        let probation = AgentInfo {
            on_probation: true,
            ..info
        };
        let json = serde_json::to_value(&probation).expect("json");
        assert_eq!(json["on_probation"], true);
        assert_eq!(
            serde_json::from_value::<AgentInfo>(json).expect("lecture"),
            probation
        );
    }

    #[test]
    fn un_nonce_de_mauvaise_taille_est_refuse() {
        let json = serde_json::json!({
            "protocol_version": 1,
            "server_certificate_sha256": "ab".repeat(32),
            "agent_nonce": "AAAA",
        });
        assert!(serde_json::from_value::<AgentHello>(json).is_err());
    }
}
