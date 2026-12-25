//! Transition authentifiée des identités du serveur (ADR 0041) : contenus signés et vérifications.
//!
//! Le certificat TLS et la clé d'identité du serveur changent par une **annonce** que l'agent
//! n'accepte que si elle porte **à la fois** la signature de la clé actuelle du serveur et celle de la
//! clé de secours, gardée hors ligne. Ce module ne fait que construire, signer et vérifier ; il ne lit
//! ni n'écrit rien, et aucun message du canal de contrôle ne le transporte encore.
//!
//! - Chaque signature porte sur `rôle ‖ 0x00 ‖ SHA-256(contenu)`. Les rôles diffèrent entre eux et de
//!   ceux de la poignée de main : une signature ne sert jamais ailleurs.
//! - Le contenu signé est de taille fixe, champ par champ. Le JSON ne fait que le transporter.

use std::fmt;

use ed25519_dalek::{Signer, SigningKey};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::encoding::{base64_array, hex_sha256};
use crate::handshake::{role_message, verify};

/// Taille maximale d'un document de transition (demande, annonce, inscription), refusée avant toute
/// analyse.
pub const MAX_DOCUMENT_BYTES: usize = 4096;

const TRANSITION_LABEL: &[u8] = b"rmm-server-transition-v1";
const TRANSITION_ACK_LABEL: &[u8] = b"rmm-transition-ack-v1";
const ENROLLMENT_LABEL: &[u8] = b"rmm-recovery-enroll-v1";
const ENROLLMENT_ACK_LABEL: &[u8] = b"rmm-recovery-ack-v1";

const SERVER_CURRENT_ROLE: &[u8] = b"server-transition-current";
const RECOVERY_CURRENT_ROLE: &[u8] = b"recovery-transition-current";
const SERVER_NEXT_ROLE: &[u8] = b"server-transition-next";
const RECOVERY_NEXT_ROLE: &[u8] = b"recovery-transition-next";
const SERVER_ENROLL_ROLE: &[u8] = b"server-recovery-enroll";
const RECOVERY_ENROLL_ROLE: &[u8] = b"recovery-enroll";
const AGENT_TRANSITION_ACK_ROLE: &[u8] = b"agent-transition-ack";
const AGENT_RECOVERY_ACK_ROLE: &[u8] = b"agent-recovery-ack";

/// Signature Ed25519, en base64 dans le JSON.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SignatureBytes(#[serde(with = "base64_array")] pub [u8; 64]);

impl fmt::Debug for SignatureBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SignatureBytes({})", hex::encode(self.0))
    }
}

/// Ce qu'un poste sait du serveur : certificat épinglé, clé d'identité, clé de secours. Les trois
/// valeurs sont publiques, en hexadécimal, telles qu'un humain les compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdentityState {
    #[serde(with = "hex_sha256")]
    pub certificate_sha256: [u8; 32],
    #[serde(with = "hex_sha256")]
    pub server_public_key: [u8; 32],
    #[serde(with = "hex_sha256")]
    pub recovery_public_key: [u8; 32],
}

/// Nature d'une annonce. La valeur numérique entre dans le contenu signé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionKind {
    /// Nouveau certificat **et** nouvelle clé d'identité ; la clé de secours peut changer aussi.
    Switch = 1,
    /// Retire l'annonce en attente.
    Cancel = 2,
    /// Change la seule clé de secours.
    RecoveryChange = 3,
}

/// Contenu d'une annonce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransitionContent {
    /// Instant de préparation en secondes Unix, strictement croissant d'une annonce à l'autre.
    pub generation: u64,
    pub kind: TransitionKind,
    /// État auquel l'annonce s'applique.
    pub current: IdentityState,
    /// État suivant ; absent d'une annulation, et d'elle seule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<IdentityState>,
}

impl TransitionContent {
    /// Contrôle la forme, indépendamment de toute signature.
    pub fn check(&self) -> Result<(), TransitionError> {
        check_roles_distinct(&self.current, &self.current)?;
        let next = match (self.kind, &self.next) {
            (TransitionKind::Cancel, None) => return Ok(()),
            (TransitionKind::Cancel, Some(_)) => {
                return Err(TransitionError::Malformed(
                    "une annulation n'a pas d'état suivant",
                ));
            }
            (_, None) => return Err(TransitionError::Malformed("état suivant absent")),
            (_, Some(next)) => next,
        };
        check_roles_distinct(next, next)?;
        // Ni la clé qui signe pour le serveur ni celle qui signe en secours ne passe d'un rôle à
        // l'autre au cours de la transition.
        check_roles_distinct(&self.current, next)?;
        check_roles_distinct(next, &self.current)?;
        let same_certificate = next.certificate_sha256 == self.current.certificate_sha256;
        let same_server_key = next.server_public_key == self.current.server_public_key;
        let same_recovery_key = next.recovery_public_key == self.current.recovery_public_key;
        match self.kind {
            TransitionKind::Switch if same_certificate || same_server_key => {
                Err(TransitionError::Malformed(
                    "une transition change le certificat et la clé d'identité du serveur",
                ))
            }
            TransitionKind::RecoveryChange
                if !same_certificate || !same_server_key || same_recovery_key =>
            {
                Err(TransitionError::Malformed(
                    "un changement de clé de secours ne change qu'elle",
                ))
            }
            _ => Ok(()),
        }
    }

    /// Empreinte signée.
    pub fn digest(&self) -> [u8; 32] {
        let mut hasher = Sha256::new();
        hasher.update(TRANSITION_LABEL);
        hasher.update(self.generation.to_be_bytes());
        hasher.update([self.kind as u8]);
        update_state(&mut hasher, &self.current);
        match &self.next {
            Some(next) => update_state(&mut hasher, next),
            None => hasher.update([0u8; 96]),
        }
        hasher.finalize().into()
    }

    fn changes_recovery_key(&self) -> bool {
        self.next
            .is_some_and(|next| next.recovery_public_key != self.current.recovery_public_key)
    }

    /// Clé qui doit prouver que le prochain serveur la détient.
    fn next_server_key(&self) -> Option<[u8; 32]> {
        match (self.kind, &self.next) {
            (TransitionKind::Switch, Some(next)) => Some(next.server_public_key),
            _ => None,
        }
    }

    fn next_recovery_key(&self) -> Option<[u8; 32]> {
        self.next
            .filter(|_| self.changes_recovery_key())
            .map(|next| next.recovery_public_key)
    }
}

fn update_state(hasher: &mut Sha256, state: &IdentityState) {
    hasher.update(state.certificate_sha256);
    hasher.update(state.server_public_key);
    hasher.update(state.recovery_public_key);
}

fn check_roles_distinct(
    server: &IdentityState,
    recovery: &IdentityState,
) -> Result<(), TransitionError> {
    if server.server_public_key == recovery.recovery_public_key {
        return Err(TransitionError::SharedKey);
    }
    Ok(())
}

/// Motif déclaré par l'exploitant. **Non signé** : il sert à l'outil hors ligne et au journal, jamais
/// à l'agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionReason {
    Incident,
    Suspicion,
    OperatorChange,
}

/// Demande préparée par le serveur, à faire signer hors ligne. Ne contient aucun secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransitionRequest {
    pub reason: TransitionReason,
    pub content: TransitionContent,
    /// Clé d'identité actuelle du serveur.
    pub server_current: SignatureBytes,
    /// Prochaine clé d'identité du serveur, pour une transition seulement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_next: Option<SignatureBytes>,
}

impl TransitionRequest {
    /// Signe le contenu avec la clé actuelle du serveur et, pour une transition, la prochaine.
    pub fn prepare(
        reason: TransitionReason,
        content: TransitionContent,
        current: &SigningKey,
        next: Option<&SigningKey>,
    ) -> Result<Self, TransitionError> {
        content.check()?;
        expect_key(current, &content.current.server_public_key)?;
        let digest = content.digest();
        let server_next =
            sign_expected(content.next_server_key(), next, SERVER_NEXT_ROLE, &digest)?;
        Ok(Self {
            reason,
            content,
            server_current: sign(current, SERVER_CURRENT_ROLE, &digest),
            server_next,
        })
    }

    /// Vérifie la forme et les signatures du serveur.
    pub fn verify_server(&self) -> Result<(), TransitionError> {
        self.content.check()?;
        let digest = self.content.digest();
        check(
            &self.content.current.server_public_key,
            SERVER_CURRENT_ROLE,
            &digest,
            &self.server_current,
            "clé actuelle du serveur",
        )?;
        check_optional(
            self.content.next_server_key(),
            SERVER_NEXT_ROLE,
            &digest,
            self.server_next.as_ref(),
            "prochaine clé du serveur",
        )
    }

    /// Ajoute la signature de la clé de secours actuelle et, si elle change, celle de la suivante.
    /// Recalcule l'empreinte à partir du contenu : aucune empreinte fournie n'est signée.
    pub fn approve(
        &self,
        recovery: &SigningKey,
        next_recovery: Option<&SigningKey>,
    ) -> Result<SignedTransition, TransitionError> {
        self.verify_server()?;
        expect_key(recovery, &self.content.current.recovery_public_key)?;
        let digest = self.content.digest();
        let recovery_next = sign_expected(
            self.content.next_recovery_key(),
            next_recovery,
            RECOVERY_NEXT_ROLE,
            &digest,
        )?;
        Ok(SignedTransition {
            content: self.content,
            server_current: self.server_current,
            server_next: self.server_next,
            recovery_current: sign(recovery, RECOVERY_CURRENT_ROLE, &digest),
            recovery_next,
        })
    }
}

/// Annonce complète, telle que l'agent la vérifie.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedTransition {
    pub content: TransitionContent,
    pub server_current: SignatureBytes,
    pub recovery_current: SignatureBytes,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_next: Option<SignatureBytes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_next: Option<SignatureBytes>,
}

impl SignedTransition {
    /// Vérifie l'annonce pour un poste : forme, état actuel, génération, puis **toutes** les
    /// signatures exigées, sans signature en trop. `last_generation` est la dernière génération
    /// acceptée par ce poste.
    pub fn verify(
        &self,
        known: &IdentityState,
        last_generation: Option<u64>,
    ) -> Result<(), TransitionError> {
        self.content.check()?;
        if &self.content.current != known {
            return Err(TransitionError::OtherState);
        }
        if last_generation.is_some_and(|last| self.content.generation <= last) {
            return Err(TransitionError::StaleGeneration);
        }
        let digest = self.content.digest();
        check(
            &known.server_public_key,
            SERVER_CURRENT_ROLE,
            &digest,
            &self.server_current,
            "clé actuelle du serveur",
        )?;
        check(
            &known.recovery_public_key,
            RECOVERY_CURRENT_ROLE,
            &digest,
            &self.recovery_current,
            "clé de secours actuelle",
        )?;
        check_optional(
            self.content.next_server_key(),
            SERVER_NEXT_ROLE,
            &digest,
            self.server_next.as_ref(),
            "prochaine clé du serveur",
        )?;
        check_optional(
            self.content.next_recovery_key(),
            RECOVERY_NEXT_ROLE,
            &digest,
            self.recovery_next.as_ref(),
            "prochaine clé de secours",
        )
    }

    /// Accusé de l'agent, à produire **après** l'écriture de l'annonce sur le disque.
    pub fn acknowledge(&self, agent: &SigningKey) -> SignatureBytes {
        let digest = ack_digest(
            TRANSITION_ACK_LABEL,
            &self.content.digest(),
            &agent.verifying_key().to_bytes(),
        );
        sign(agent, AGENT_TRANSITION_ACK_ROLE, &digest)
    }

    pub fn verify_acknowledgement(
        &self,
        agent_public_key: &[u8; 32],
        acknowledgement: &SignatureBytes,
    ) -> Result<(), TransitionError> {
        let digest = ack_digest(
            TRANSITION_ACK_LABEL,
            &self.content.digest(),
            agent_public_key,
        );
        check(
            agent_public_key,
            AGENT_TRANSITION_ACK_ROLE,
            &digest,
            acknowledgement,
            "accusé de l'agent",
        )
    }
}

/// Demande d'inscription de la clé de secours, signée par le serveur, à faire signer hors ligne.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnrollmentRequest {
    pub state: IdentityState,
    pub server: SignatureBytes,
}

impl EnrollmentRequest {
    pub fn prepare(state: IdentityState, server: &SigningKey) -> Result<Self, TransitionError> {
        check_roles_distinct(&state, &state)?;
        expect_key(server, &state.server_public_key)?;
        Ok(Self {
            state,
            server: sign(server, SERVER_ENROLL_ROLE, &enrollment_digest(&state)),
        })
    }

    pub fn verify_server(&self) -> Result<(), TransitionError> {
        check_roles_distinct(&self.state, &self.state)?;
        check(
            &self.state.server_public_key,
            SERVER_ENROLL_ROLE,
            &enrollment_digest(&self.state),
            &self.server,
            "clé actuelle du serveur",
        )
    }

    /// Prouve que la clé de secours existe et accepte ce rôle.
    pub fn approve(&self, recovery: &SigningKey) -> Result<RecoveryEnrollment, TransitionError> {
        self.verify_server()?;
        expect_key(recovery, &self.state.recovery_public_key)?;
        Ok(RecoveryEnrollment {
            state: self.state,
            server: self.server,
            recovery: sign(
                recovery,
                RECOVERY_ENROLL_ROLE,
                &enrollment_digest(&self.state),
            ),
        })
    }
}

/// Inscription de la clé de secours sur un poste qui n'en a **encore aucune** : l'agent doit refuser
/// d'en remplacer une par ce moyen. Sa valeur repose sur le seul serveur actuel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveryEnrollment {
    pub state: IdentityState,
    pub server: SignatureBytes,
    pub recovery: SignatureBytes,
}

impl RecoveryEnrollment {
    /// Vérifie l'inscription contre le certificat et la clé du serveur de la session en cours.
    pub fn verify(
        &self,
        certificate_sha256: &[u8; 32],
        server_public_key: &[u8; 32],
    ) -> Result<(), TransitionError> {
        check_roles_distinct(&self.state, &self.state)?;
        if &self.state.certificate_sha256 != certificate_sha256
            || &self.state.server_public_key != server_public_key
        {
            return Err(TransitionError::OtherState);
        }
        let digest = enrollment_digest(&self.state);
        check(
            server_public_key,
            SERVER_ENROLL_ROLE,
            &digest,
            &self.server,
            "clé actuelle du serveur",
        )?;
        check(
            &self.state.recovery_public_key,
            RECOVERY_ENROLL_ROLE,
            &digest,
            &self.recovery,
            "clé de secours",
        )
    }

    /// Accusé de l'agent, à produire **après** l'écriture de la clé sur le disque.
    pub fn acknowledge(&self, agent: &SigningKey) -> SignatureBytes {
        let digest = ack_digest(
            ENROLLMENT_ACK_LABEL,
            &enrollment_digest(&self.state),
            &agent.verifying_key().to_bytes(),
        );
        sign(agent, AGENT_RECOVERY_ACK_ROLE, &digest)
    }

    pub fn verify_acknowledgement(
        &self,
        agent_public_key: &[u8; 32],
        acknowledgement: &SignatureBytes,
    ) -> Result<(), TransitionError> {
        let digest = ack_digest(
            ENROLLMENT_ACK_LABEL,
            &enrollment_digest(&self.state),
            agent_public_key,
        );
        check(
            agent_public_key,
            AGENT_RECOVERY_ACK_ROLE,
            &digest,
            acknowledgement,
            "accusé de l'agent",
        )
    }
}

/// Lit un document borné. Un champ inconnu est refusé : un document signé n'a pas de partie ignorée.
pub fn decode_document<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, TransitionError> {
    if bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(TransitionError::TooLarge);
    }
    serde_json::from_slice(bytes).map_err(|error| TransitionError::Unreadable(error.to_string()))
}

fn enrollment_digest(state: &IdentityState) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(ENROLLMENT_LABEL);
    update_state(&mut hasher, state);
    hasher.finalize().into()
}

fn ack_digest(label: &[u8], subject: &[u8; 32], agent_public_key: &[u8; 32]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(label);
    hasher.update(subject);
    hasher.update(agent_public_key);
    hasher.finalize().into()
}

fn sign(key: &SigningKey, role: &[u8], digest: &[u8; 32]) -> SignatureBytes {
    SignatureBytes(key.sign(&role_message(role, digest)).to_bytes())
}

/// Signe avec `key` si le contenu attend cette signature ; refuse une clé absente ou en trop.
fn sign_expected(
    expected: Option<[u8; 32]>,
    key: Option<&SigningKey>,
    role: &[u8],
    digest: &[u8; 32],
) -> Result<Option<SignatureBytes>, TransitionError> {
    match (expected, key) {
        (None, None) => Ok(None),
        (Some(expected), Some(key)) => {
            expect_key(key, &expected)?;
            Ok(Some(sign(key, role, digest)))
        }
        _ => Err(TransitionError::WrongKey),
    }
}

fn expect_key(key: &SigningKey, public_key: &[u8; 32]) -> Result<(), TransitionError> {
    if &key.verifying_key().to_bytes() != public_key {
        return Err(TransitionError::WrongKey);
    }
    Ok(())
}

fn check(
    public_key: &[u8; 32],
    role: &[u8],
    digest: &[u8; 32],
    signature: &SignatureBytes,
    signer: &'static str,
) -> Result<(), TransitionError> {
    verify(public_key, &role_message(role, digest), &signature.0)
        .map_err(|_| TransitionError::InvalidSignature(signer))
}

fn check_optional(
    public_key: Option<[u8; 32]>,
    role: &[u8],
    digest: &[u8; 32],
    signature: Option<&SignatureBytes>,
    signer: &'static str,
) -> Result<(), TransitionError> {
    match (public_key, signature) {
        (None, None) => Ok(()),
        (Some(public_key), Some(signature)) => check(&public_key, role, digest, signature, signer),
        (Some(_), None) => Err(TransitionError::MissingSignature(signer)),
        (None, Some(_)) => Err(TransitionError::UnexpectedSignature(signer)),
    }
}

/// Refus d'un document de transition. Aucune variante ne porte de secret.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TransitionError {
    #[error("document trop grand (plus de {max} octets)", max = MAX_DOCUMENT_BYTES)]
    TooLarge,
    #[error("document illisible : {0}")]
    Unreadable(String),
    #[error("contenu incohérent : {0}")]
    Malformed(&'static str),
    #[error("la clé de secours et la clé d'identité du serveur doivent être distinctes")]
    SharedKey,
    #[error("le document s'applique à un autre certificat ou à d'autres clés")]
    OtherState,
    #[error("génération déjà dépassée")]
    StaleGeneration,
    #[error("signature absente : {0}")]
    MissingSignature(&'static str),
    #[error("signature inattendue : {0}")]
    UnexpectedSignature(&'static str),
    #[error("signature invalide : {0}")]
    InvalidSignature(&'static str),
    #[error("clé privée absente, en trop, ou différente de celle que le document désigne")]
    WrongKey,
}

#[cfg(test)]
mod tests {
    use super::*;

    const GENERATION: u64 = 1_800_000_000;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn public(seed: u8) -> [u8; 32] {
        key(seed).verifying_key().to_bytes()
    }

    /// Serveur actuel : clé 1 ; suivant : clé 2. Secours actuel : clé 3 ; suivant : clé 4. Agent : 5.
    fn state(certificate: u8, server: u8, recovery: u8) -> IdentityState {
        IdentityState {
            certificate_sha256: [certificate; 32],
            server_public_key: public(server),
            recovery_public_key: public(recovery),
        }
    }

    fn content(kind: TransitionKind, next: Option<IdentityState>) -> TransitionContent {
        TransitionContent {
            generation: GENERATION,
            kind,
            current: state(0xa1, 1, 3),
            next,
        }
    }

    fn signed(content: TransitionContent) -> SignedTransition {
        let next_server = content.next_server_key().map(|_| key(2));
        let next_recovery = content.next_recovery_key().map(|_| key(4));
        TransitionRequest::prepare(
            TransitionReason::Incident,
            content,
            &key(1),
            next_server.as_ref(),
        )
        .expect("demande")
        .approve(&key(3), next_recovery.as_ref())
        .expect("annonce")
    }

    /// Une annonce valide de chaque type ; la transition existe avec et sans nouvelle clé de secours.
    fn all() -> Vec<SignedTransition> {
        vec![
            signed(content(TransitionKind::Switch, Some(state(0xa2, 2, 3)))),
            signed(content(TransitionKind::Switch, Some(state(0xa2, 2, 4)))),
            signed(content(TransitionKind::Cancel, None)),
            signed(content(
                TransitionKind::RecoveryChange,
                Some(state(0xa1, 1, 4)),
            )),
        ]
    }

    fn verify_here(transition: &SignedTransition) -> Result<(), TransitionError> {
        transition.verify(&state(0xa1, 1, 3), Some(GENERATION - 1))
    }

    #[test]
    fn chaque_type_d_annonce_signe_par_les_deux_cles_est_accepte() {
        for transition in all() {
            verify_here(&transition).expect("annonce valide");
            transition
                .verify(&state(0xa1, 1, 3), None)
                .expect("première annonce");
        }
    }

    /// Règle centrale : la clé du serveur seule, ou la clé de secours seule, ne suffit pour aucun type.
    #[test]
    fn une_seule_des_deux_cles_ne_suffit_jamais() {
        for transition in all() {
            let digest = transition.content.digest();

            let mut server_only = transition.clone();
            server_only.recovery_current = sign(&key(1), RECOVERY_CURRENT_ROLE, &digest);
            assert_eq!(
                verify_here(&server_only),
                Err(TransitionError::InvalidSignature("clé de secours actuelle"))
            );

            let mut recovery_only = transition.clone();
            recovery_only.server_current = sign(&key(3), SERVER_CURRENT_ROLE, &digest);
            assert_eq!(
                verify_here(&recovery_only),
                Err(TransitionError::InvalidSignature("clé actuelle du serveur"))
            );
        }
    }

    #[test]
    fn une_signature_ne_change_pas_de_role() {
        for transition in all() {
            let mut swapped = transition.clone();
            std::mem::swap(&mut swapped.server_current, &mut swapped.recovery_current);
            assert!(matches!(
                verify_here(&swapped),
                Err(TransitionError::InvalidSignature(_))
            ));
            // Bonnes clés, bon contenu, rôle voisin.
            let digest = transition.content.digest();
            let mut other_role = transition.clone();
            other_role.server_current = sign(&key(1), SERVER_NEXT_ROLE, &digest);
            assert!(verify_here(&other_role).is_err());
            let mut other_role = transition.clone();
            other_role.recovery_current = sign(&key(3), RECOVERY_NEXT_ROLE, &digest);
            assert!(verify_here(&other_role).is_err());
        }
    }

    #[test]
    fn une_signature_exigee_manquante_ou_en_trop_est_refusee() {
        for transition in all() {
            let mut without = transition.clone();
            if without.server_next.take().is_some() {
                assert_eq!(
                    verify_here(&without),
                    Err(TransitionError::MissingSignature(
                        "prochaine clé du serveur"
                    ))
                );
            } else {
                without.server_next = Some(transition.server_current);
                assert_eq!(
                    verify_here(&without),
                    Err(TransitionError::UnexpectedSignature(
                        "prochaine clé du serveur"
                    ))
                );
            }
            let mut without = transition.clone();
            if without.recovery_next.take().is_some() {
                assert_eq!(
                    verify_here(&without),
                    Err(TransitionError::MissingSignature(
                        "prochaine clé de secours"
                    ))
                );
            } else {
                without.recovery_next = Some(transition.recovery_current);
                assert_eq!(
                    verify_here(&without),
                    Err(TransitionError::UnexpectedSignature(
                        "prochaine clé de secours"
                    ))
                );
            }
        }
    }

    /// Chaque octet du contenu compte : le modifier change l'empreinte.
    #[test]
    fn chaque_champ_entre_dans_l_empreinte() {
        let reference = content(TransitionKind::Switch, Some(state(0xa2, 2, 4)));
        type Change = fn(&mut TransitionContent);
        let changes: [Change; 8] = [
            |c| c.generation += 1,
            |c| c.kind = TransitionKind::RecoveryChange,
            |c| c.current.certificate_sha256[31] ^= 1,
            |c| c.current.server_public_key[0] ^= 1,
            |c| c.current.recovery_public_key[0] ^= 1,
            |c| c.next.as_mut().expect("suivant").certificate_sha256[0] ^= 1,
            |c| c.next.as_mut().expect("suivant").server_public_key[31] ^= 1,
            |c| c.next.as_mut().expect("suivant").recovery_public_key[31] ^= 1,
        ];
        for change in changes {
            let mut changed = reference;
            change(&mut changed);
            assert_ne!(changed.digest(), reference.digest());
        }
    }

    #[test]
    fn une_annonce_ne_vaut_que_pour_son_etat_et_une_generation_nouvelle() {
        for transition in all() {
            for other in [state(0xa9, 1, 3), state(0xa1, 9, 3), state(0xa1, 1, 9)] {
                assert_eq!(
                    transition.verify(&other, None),
                    Err(TransitionError::OtherState)
                );
            }
            for last in [GENERATION, GENERATION + 1] {
                assert_eq!(
                    transition.verify(&state(0xa1, 1, 3), Some(last)),
                    Err(TransitionError::StaleGeneration)
                );
            }
        }
    }

    #[test]
    fn les_formes_incoherentes_sont_refusees() {
        let malformed = [
            content(TransitionKind::Switch, None),
            // Certificat, puis clé d'identité, inchangés.
            content(TransitionKind::Switch, Some(state(0xa1, 2, 3))),
            content(TransitionKind::Switch, Some(state(0xa2, 1, 3))),
            content(TransitionKind::Cancel, Some(state(0xa2, 2, 3))),
            content(TransitionKind::RecoveryChange, None),
            content(TransitionKind::RecoveryChange, Some(state(0xa1, 1, 3))),
            content(TransitionKind::RecoveryChange, Some(state(0xa2, 1, 4))),
            content(TransitionKind::RecoveryChange, Some(state(0xa1, 2, 4))),
        ];
        for content in malformed {
            assert!(matches!(
                content.check(),
                Err(TransitionError::Malformed(_))
            ));
        }
    }

    #[test]
    fn une_meme_cle_ne_tient_jamais_les_deux_roles() {
        // Suivant : secours = serveur suivant, secours = ancien serveur, serveur = ancien secours.
        for next in [state(0xa2, 2, 2), state(0xa2, 2, 1), state(0xa2, 3, 4)] {
            assert_eq!(
                content(TransitionKind::Switch, Some(next)).check(),
                Err(TransitionError::SharedKey)
            );
        }
        assert_eq!(
            EnrollmentRequest::prepare(state(0xa1, 1, 1), &key(1)),
            Err(TransitionError::SharedKey)
        );
    }

    #[test]
    fn signer_avec_une_autre_cle_que_celle_du_document_est_refuse() {
        let switch = content(TransitionKind::Switch, Some(state(0xa2, 2, 4)));
        let prepare = |current: u8, next: Option<u8>| {
            TransitionRequest::prepare(
                TransitionReason::Suspicion,
                switch,
                &key(current),
                next.map(key).as_ref(),
            )
        };
        for (current, next) in [(9, Some(2)), (1, Some(9)), (1, None)] {
            assert_eq!(prepare(current, next), Err(TransitionError::WrongKey));
        }
        let request = prepare(1, Some(2)).expect("demande");
        for (recovery, next) in [(9, Some(4)), (3, Some(9)), (3, None)] {
            assert_eq!(
                request.approve(&key(recovery), next.map(key).as_ref()),
                Err(TransitionError::WrongKey)
            );
        }
    }

    #[test]
    fn une_demande_modifiee_n_est_pas_approuvee() {
        let mut request = TransitionRequest::prepare(
            TransitionReason::Incident,
            content(TransitionKind::Switch, Some(state(0xa2, 2, 3))),
            &key(1),
            Some(&key(2)),
        )
        .expect("demande");
        request.content.generation += 1;
        assert_eq!(
            request.approve(&key(3), None),
            Err(TransitionError::InvalidSignature("clé actuelle du serveur"))
        );
    }

    #[test]
    fn l_inscription_exige_les_deux_signatures_et_le_serveur_de_la_session() {
        let known = state(0xa1, 1, 3);
        let enrollment = EnrollmentRequest::prepare(known, &key(1))
            .expect("demande")
            .approve(&key(3))
            .expect("inscription");
        enrollment
            .verify(&known.certificate_sha256, &known.server_public_key)
            .expect("valide");
        assert_eq!(
            enrollment.verify(&[0xa9; 32], &known.server_public_key),
            Err(TransitionError::OtherState)
        );
        assert_eq!(
            enrollment.verify(&known.certificate_sha256, &public(9)),
            Err(TransitionError::OtherState)
        );
        for alter in [
            |e: &mut RecoveryEnrollment| e.server.0[0] ^= 1,
            |e: &mut RecoveryEnrollment| e.recovery.0[0] ^= 1,
            |e: &mut RecoveryEnrollment| std::mem::swap(&mut e.server, &mut e.recovery),
            |e: &mut RecoveryEnrollment| e.state.recovery_public_key = public(4),
        ] {
            let mut altered = enrollment.clone();
            alter(&mut altered);
            assert!(matches!(
                altered.verify(&known.certificate_sha256, &known.server_public_key),
                Err(TransitionError::InvalidSignature(_))
            ));
        }
    }

    #[test]
    fn un_accuse_ne_vaut_que_pour_son_agent_et_son_document() {
        let transitions = all();
        let acknowledgement = transitions[0].acknowledge(&key(5));
        transitions[0]
            .verify_acknowledgement(&public(5), &acknowledgement)
            .expect("accusé");
        assert!(
            transitions[0]
                .verify_acknowledgement(&public(6), &acknowledgement)
                .is_err()
        );
        assert!(
            transitions[1]
                .verify_acknowledgement(&public(5), &acknowledgement)
                .is_err()
        );

        let enrollment = EnrollmentRequest::prepare(state(0xa1, 1, 3), &key(1))
            .expect("demande")
            .approve(&key(3))
            .expect("inscription");
        let enrolled = enrollment.acknowledge(&key(5));
        enrollment
            .verify_acknowledgement(&public(5), &enrolled)
            .expect("accusé");
        assert!(
            enrollment
                .verify_acknowledgement(&public(5), &acknowledgement)
                .is_err()
        );
    }

    #[test]
    fn un_document_trop_grand_ou_au_champ_inconnu_est_refuse() {
        let transition = &all()[1];
        let text = serde_json::to_vec_pretty(transition).expect("JSON");
        assert!(text.len() < MAX_DOCUMENT_BYTES);
        assert_eq!(
            decode_document::<SignedTransition>(&text).as_ref(),
            Ok(transition)
        );

        let mut padded = text.clone();
        padded.resize(MAX_DOCUMENT_BYTES + 1, b' ');
        assert_eq!(
            decode_document::<SignedTransition>(&padded),
            Err(TransitionError::TooLarge)
        );

        let mut value = serde_json::to_value(transition).expect("JSON");
        value["content"]["note"] = "ignorez-moi".into();
        assert!(matches!(
            decode_document::<SignedTransition>(value.to_string().as_bytes()),
            Err(TransitionError::Unreadable(_))
        ));
    }

    /// Vecteurs calculés hors de ce code (`hashlib` de Python et OpenSSL), à partir de la description
    /// de l'ADR 0041. Les changer revient à changer le protocole.
    #[test]
    fn les_vecteurs_fixes_ne_changent_pas() {
        let transitions = all();
        let digest = |index: usize| hex::encode(transitions[index].content.digest());
        assert_eq!(
            digest(1),
            "b7dffed069fdd4bcfefc8a0c56e7854ce9c729ba2cd99fd53c7560ab134f62f3"
        );
        assert_eq!(
            digest(2),
            "02b592583ff0afd5065b6cfab612e3d22a9e5acfa78b49f8b6f81fc15d0500b0"
        );
        assert_eq!(
            digest(3),
            "b04ab5abc7bc0beb913c53748b5794dbca19de552c0d158ba1b5f19c102d6a24"
        );

        let hex_of = |signature: &SignatureBytes| hex::encode(signature.0);
        let switch = &transitions[1];
        assert_eq!(
            hex_of(&switch.server_current),
            "1cae0e56d2172ba21aa83aaefc9fff4811de861194bb3d9fe3649ffb74fea8af\
             5d91ff0d7de34424ef78950c30f5954830459a49a2de026604beec09f26e1600"
        );
        assert_eq!(
            hex_of(&switch.recovery_current),
            "23e40961638cb0a59bf76cb6f6dc070b3e7942d0ea9ed96ac9279924ccea6fa3\
             5117cfded794fc8d0a74762d789a65f87f83d8124c44a5f583705c2c4dbdf306"
        );
        assert_eq!(
            switch.server_next.as_ref().map(hex_of).as_deref(),
            Some(
                "73a84d7bd9b83dddf16d48cb6bde39c5d0ad58bc40cba0d38ebfe3d5ef97c27f\
             2545a1190fb7c5a34e57f0e5adcdb0d43127502a3b8ae735a9e7c01b5db6650e"
            )
        );
        assert_eq!(
            switch.recovery_next.as_ref().map(hex_of).as_deref(),
            Some(
                "e60f5f98dee668533aecdb8b1f5f736b6c46dad75a082ff72367b4cb7eb8f0b5\
             0a5bbf439b3b6e62eeb801d9575be6cc10633244387484f9af1a0362f0747a00"
            )
        );
        assert_eq!(
            hex_of(&switch.acknowledge(&key(5))),
            "90b509b034b27bf1517a9307a659d32b40ba8f639b75feb056b130e8d9dfb502\
             6c60e3f12f885d989a9d29b2c11dfb0266e730800182a64af0e7c8cf64e7f004"
        );

        let enrollment = EnrollmentRequest::prepare(state(0xa1, 1, 3), &key(1))
            .expect("demande")
            .approve(&key(3))
            .expect("inscription");
        assert_eq!(
            hex_of(&enrollment.server),
            "2e9d9ef0efa3c1f899d85b8b260d6e464d6a7b8eb09f2907d4e5edc6534e6d2b\
             2000900c1ad45ec02b007a0c4235ab3f5e3b469c13775df7619f5e88264cb308"
        );
        assert_eq!(
            hex_of(&enrollment.recovery),
            "5e26bb514a4b3acc91d7cfcb270f3274c6d065c6b45695413faba77e082ff757\
             b20ba4c6882fb96f6c4cf5266e7e4a161cc27e017f0452315fcc95045f1e3805"
        );
        assert_eq!(
            hex_of(&enrollment.acknowledge(&key(5))),
            "46e2ac87f04ced14f15ba0cea866a440856be911d25cf4b3c8c85e494a230e0a\
             22ac041b0c2f8e91ad1ebe7ba32402c2c563215e544ead23a0b502bedd36800f"
        );
    }
}
