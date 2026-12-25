//! Outil hors ligne de la clé de secours (ADR 0041).
//!
//! La clé de secours signe, avec la clé d'identité du serveur, tout changement des identités du
//! serveur. Elle vit **hors du serveur** : cet outil la crée, contrôle ses copies chiffrées et signe
//! les demandes préparées par le serveur. Il n'a aucune fonction réseau.
//!
//! La clé privée n'existe ici qu'en mémoire. Elle sort une fois, à la création, sur la sortie standard,
//! vers `age` ; elle revient par l'entrée standard. Elle ne passe jamais en argument.
//!
//! Le **registre** retient l'état du serveur que le gardien tient pour vrai et la dernière génération
//! signée : une demande qui ne s'y rattache pas est refusée. Il n'est pas secret, mais sa modification
//! affaiblirait ce contrôle : il se garde avec les copies de la clé.

// Les tests peuvent `expect` (lint `expect_used` du workspace). Dispense portée par chaque crate
// (et non par un `clippy.toml`, que les chaînes de construction des binaires ne copient pas).
#![cfg_attr(test, allow(clippy::expect_used))]

mod files;
mod key;

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::path::Path;

use rmm_protocol::transition::{
    EnrollmentRequest, IdentityState, TransitionError, TransitionKind, TransitionReason,
    TransitionRequest,
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Début d'empreinte que le gardien doit recopier : 16 chiffres hexadécimaux, soit 64 bits.
const CONFIRMATION_DIGITS: usize = 16;

/// Qui détient la clé de secours. Déclaratif : le produit ne peut pas le vérifier.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Custody {
    /// Un gardien distinct de l'administrateur du serveur. Mode proposé par défaut (ADR 0041).
    #[default]
    Separate,
    /// La même personne administre le serveur et détient la clé de secours.
    Single,
}

impl Custody {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "separate" => Some(Self::Separate),
            "single" => Some(Self::Single),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Separate => "gardien distinct de l'administrateur du serveur",
            Self::Single => "une seule personne",
        }
    }
}

/// Partie publique de la clé de secours, à porter au serveur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveryPublicKey {
    pub custody: Custody,
    #[serde(with = "hex_key")]
    pub recovery_public_key: [u8; 32],
}

/// Ce que le gardien tient pour vrai.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Register {
    pub state: IdentityState,
    /// État suivant déjà signé, dont l'outil ne sait pas encore s'il est en service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<IdentityState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_generation: Option<u64>,
}

/// Débuts d'empreintes recopiés par le gardien depuis la machine qui a préparé la demande.
#[derive(Debug, Clone, Default)]
pub struct Confirmation {
    pub certificate: Option<String>,
    pub server_key: Option<String>,
    pub recovery_key: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    #[error("{0} : {1}")]
    Io(String, std::io::Error),
    #[error("{0} : {1}")]
    Document(String, TransitionError),
    #[error("demande refusée : {0}")]
    Transition(#[from] TransitionError),
    #[error("aléa du système indisponible : {0}")]
    Random(String),
    #[error("aucune clé privée sur l'entrée standard")]
    NoPrivateKey,
    #[error("clé privée illisible sur l'entrée standard")]
    PrivateKeyFormat,
    #[error("la clé privée lue ne correspond pas à la clé publique attendue")]
    PrivateKeyMismatch,
    #[error(
        "la demande part d'un état que le registre ne connaît pas : ne signez pas avant d'avoir compris pourquoi"
    )]
    UnknownState,
    #[error("la génération {0} n'est pas postérieure à la dernière signée")]
    StaleGeneration(u64),
    #[error("un changement d'exploitant doit aussi changer la clé de secours")]
    OperatorChangeKeepsRecoveryKey,
    #[error("confirmation manquante : {0}")]
    MissingConfirmation(&'static str),
    #[error("confirmation sans objet pour cette demande : {0}")]
    UnexpectedConfirmation(&'static str),
    #[error(
        "{0} : la valeur recopiée ne correspond pas à la demande, ou compte moins de {digits} chiffres",
        digits = CONFIRMATION_DIGITS
    )]
    ConfirmationMismatch(&'static str),
}

/// Crée la clé : la partie publique dans `public_file`, la partie privée sur `private_out`.
pub fn init(
    custody: Custody,
    public_file: &Path,
    private_out: &mut dyn Write,
) -> Result<(), ToolError> {
    let key = key::generate()?;
    files::create(
        public_file,
        &RecoveryPublicKey {
            custody,
            recovery_public_key: key.verifying_key().to_bytes(),
        },
    )?;
    private_out
        .write_all(key::encode(&key).as_bytes())
        .and_then(|()| private_out.flush())
        .map_err(|error| ToolError::Io("sortie standard".into(), error))
}

/// Contrôle une copie déchiffrée de la clé contre sa partie publique.
pub fn check_copy(public_file: &Path, private_in: &mut dyn Read) -> Result<(), ToolError> {
    let public: RecoveryPublicKey = files::read(public_file)?;
    let keys = key::read(private_in)?;
    key::select(&keys, &public.recovery_public_key).map(|_| ())
}

/// Signe l'inscription de la clé de secours et crée le registre.
pub fn enroll(
    request_file: &Path,
    register_file: &Path,
    output_file: &Path,
    confirmation: &Confirmation,
    private_in: &mut dyn Read,
) -> Result<(), ToolError> {
    files::expect_absent(output_file)?;
    let request: EnrollmentRequest = files::read(request_file)?;
    request.verify_server()?;
    confirm_state(&request.state, false, confirmation)?;
    let keys = key::read(private_in)?;
    let enrollment = request.approve(key::select(&keys, &request.state.recovery_public_key)?)?;
    // Le registre d'abord : sans lui, la suite n'aurait aucun repère. `create` refuse d'en écraser un.
    files::create(
        register_file,
        &Register {
            state: request.state,
            pending: None,
            last_generation: None,
        },
    )?;
    files::create(output_file, &enrollment)
}

/// Signe une transition, une annulation ou un changement de clé de secours.
pub fn sign(
    request_file: &Path,
    register_file: &Path,
    output_file: &Path,
    confirmation: &Confirmation,
    private_in: &mut dyn Read,
) -> Result<(), ToolError> {
    files::expect_absent(output_file)?;
    let request: TransitionRequest = files::read(request_file)?;
    let register: Register = files::read(register_file)?;
    request.verify_server()?;
    let updated = advance(&register, &request)?;
    match &request.content.next {
        Some(next) => {
            let current = &request.content.current;
            match request.content.kind {
                TransitionKind::RecoveryChange => confirm_recovery_only(next, confirmation)?,
                _ => confirm_state(
                    next,
                    next.recovery_public_key != current.recovery_public_key,
                    confirmation,
                )?,
            }
        }
        None => {
            refuse(&confirmation.certificate, CERTIFICATE)?;
            refuse(&confirmation.server_key, SERVER_KEY)?;
            refuse(&confirmation.recovery_key, RECOVERY_KEY)?;
        }
    }

    let keys = key::read(private_in)?;
    let current = &request.content.current.recovery_public_key;
    let next_recovery = match &request.content.next {
        Some(next) if &next.recovery_public_key != current => {
            Some(key::select(&keys, &next.recovery_public_key)?)
        }
        _ => None,
    };
    let signed = request.approve(key::select(&keys, current)?, next_recovery)?;
    // Le registre avant la signature : une coupure perd au pire une génération, jamais sa trace.
    files::replace(register_file, &updated)?;
    files::create(output_file, &signed)
}

/// Rattache la demande au registre et rend le registre d'après signature.
fn advance(register: &Register, request: &TransitionRequest) -> Result<Register, ToolError> {
    let content = &request.content;
    // Partir de l'état suivant signé auparavant prouve qu'il est entré en service.
    if content.current != register.state && Some(content.current) != register.pending {
        return Err(ToolError::UnknownState);
    }
    if register
        .last_generation
        .is_some_and(|last| content.generation <= last)
    {
        return Err(ToolError::StaleGeneration(content.generation));
    }
    if content.kind == TransitionKind::Switch
        && request.reason == TransitionReason::OperatorChange
        && content
            .next
            .is_some_and(|next| next.recovery_public_key == content.current.recovery_public_key)
    {
        return Err(ToolError::OperatorChangeKeepsRecoveryKey);
    }
    Ok(Register {
        state: content.current,
        pending: content.next,
        last_generation: Some(content.generation),
    })
}

const CERTIFICATE: &str = "empreinte du certificat";
const SERVER_KEY: &str = "clé d'identité du serveur";
const RECOVERY_KEY: &str = "clé de secours";

fn confirm_state(
    state: &IdentityState,
    recovery_changes: bool,
    confirmation: &Confirmation,
) -> Result<(), ToolError> {
    confirm(
        &confirmation.certificate,
        &state.certificate_sha256,
        CERTIFICATE,
    )?;
    confirm(
        &confirmation.server_key,
        &state.server_public_key,
        SERVER_KEY,
    )?;
    if recovery_changes {
        confirm(
            &confirmation.recovery_key,
            &state.recovery_public_key,
            RECOVERY_KEY,
        )
    } else {
        refuse(&confirmation.recovery_key, RECOVERY_KEY)
    }
}

fn confirm_recovery_only(
    state: &IdentityState,
    confirmation: &Confirmation,
) -> Result<(), ToolError> {
    refuse(&confirmation.certificate, CERTIFICATE)?;
    refuse(&confirmation.server_key, SERVER_KEY)?;
    confirm(
        &confirmation.recovery_key,
        &state.recovery_public_key,
        RECOVERY_KEY,
    )
}

fn confirm(typed: &Option<String>, value: &[u8; 32], what: &'static str) -> Result<(), ToolError> {
    let typed = typed
        .as_deref()
        .ok_or(ToolError::MissingConfirmation(what))?;
    let digits: String = typed
        .chars()
        .filter(|character| !character.is_whitespace())
        .map(|character| character.to_ascii_lowercase())
        .collect();
    if digits.len() < CONFIRMATION_DIGITS || !hex::encode(value).starts_with(&digits) {
        return Err(ToolError::ConfirmationMismatch(what));
    }
    Ok(())
}

fn refuse(typed: &Option<String>, what: &'static str) -> Result<(), ToolError> {
    match typed {
        Some(_) => Err(ToolError::UnexpectedConfirmation(what)),
        None => Ok(()),
    }
}

/// Texte d'une demande de transition, à lire avant de signer. Ne vaut pas accord : `sign` refait tous
/// les contrôles.
pub fn show_request(request_file: &Path, register_file: &Path) -> Result<String, ToolError> {
    let request: TransitionRequest = files::read(request_file)?;
    let register: Register = files::read(register_file)?;
    request.verify_server()?;
    advance(&register, &request)?;
    let content = &request.content;
    let kind = match content.kind {
        TransitionKind::Switch => "TRANSITION vers un nouveau certificat et une nouvelle clé",
        TransitionKind::Cancel => "ANNULATION de l'annonce en attente",
        TransitionKind::RecoveryChange => "CHANGEMENT de la clé de secours",
    };
    let reason = match request.reason {
        TransitionReason::Incident => "incident",
        TransitionReason::Suspicion => "soupçon",
        TransitionReason::OperatorChange => "changement d'exploitant",
    };
    let mut text = String::new();
    push(&mut text, &format!("Demande : {kind}"));
    push(&mut text, &format!("Motif déclaré, non signé : {reason}"));
    push(
        &mut text,
        &format!("Préparée le : {}", date(content.generation)),
    );
    push(&mut text, "\nÉtat actuel, à comparer à votre fiche :");
    push_state(&mut text, &content.current, None);
    if let Some(next) = &content.next {
        push(
            &mut text,
            "\nÉtat suivant, à comparer à la machine qui a préparé la demande :",
        );
        push_state(&mut text, next, Some(&content.current));
    }
    if request.reason != TransitionReason::OperatorChange {
        push(
            &mut text,
            "\nAprès un incident ou un soupçon, ne signez que si cette demande vient d'un serveur\n\
             RECONSTRUIT sur un hôte sain. L'outil ne peut pas le vérifier.",
        );
    }
    Ok(text)
}

/// Texte d'une demande d'inscription.
pub fn show_enrollment(request_file: &Path) -> Result<String, ToolError> {
    let request: EnrollmentRequest = files::read(request_file)?;
    request.verify_server()?;
    let mut text = String::new();
    push(&mut text, "Demande : INSCRIPTION de la clé de secours");
    push(
        &mut text,
        "\nÀ comparer aux valeurs d'un poste déjà installé, lues sur place :",
    );
    push_state(&mut text, &request.state, None);
    Ok(text)
}

/// Fiche à imprimer et à garder avec les copies de la clé.
pub fn card(public_file: &Path, register_file: &Path) -> Result<String, ToolError> {
    let public: RecoveryPublicKey = files::read(public_file)?;
    let register: Register = files::read(register_file)?;
    let known = |state: &IdentityState| state.recovery_public_key == public.recovery_public_key;
    if !known(&register.state) && !register.pending.as_ref().is_some_and(known) {
        return Err(ToolError::PrivateKeyMismatch);
    }
    let mut text = String::new();
    push(&mut text, "FICHE DE LA CLÉ DE SECOURS (valeurs publiques)");
    push(
        &mut text,
        &format!("Garde déclarée : {}", public.custody.label()),
    );
    if public.custody == Custody::Single {
        push(
            &mut text,
            "Attention : cette personne peut changer seule l'identité du serveur.",
        );
    }
    push(&mut text, "\nDernier état connu en service :");
    push_state(&mut text, &register.state, None);
    if let Some(pending) = &register.pending {
        push(&mut text, "\nÉtat suivant signé :");
        push_state(&mut text, pending, Some(&register.state));
    }
    if let Some(generation) = register.last_generation {
        push(
            &mut text,
            &format!("\nDernière demande signée : {}", date(generation)),
        );
    }
    Ok(text)
}

fn push(text: &mut String, line: &str) {
    text.push_str(line);
    text.push('\n');
}

fn push_state(text: &mut String, state: &IdentityState, previous: Option<&IdentityState>) {
    let mut line = |label: &str, value: &[u8; 32], before: Option<&[u8; 32]>| {
        let change = match before {
            Some(before) if before == value => "  (inchangée)",
            Some(_) => "  (NOUVELLE)",
            None => "",
        };
        push(text, &format!("  {label}{change}\n    {}", grouped(value)));
    };
    line(
        "Empreinte du certificat",
        &state.certificate_sha256,
        previous.map(|state| &state.certificate_sha256),
    );
    line(
        "Clé d'identité du serveur",
        &state.server_public_key,
        previous.map(|state| &state.server_public_key),
    );
    line(
        "Clé de secours",
        &state.recovery_public_key,
        previous.map(|state| &state.recovery_public_key),
    );
}

/// Hexadécimal par groupes de quatre chiffres, pour la comparaison à l'œil.
fn grouped(value: &[u8; 32]) -> String {
    let mut text = String::with_capacity(80);
    for (index, pair) in value.chunks(2).enumerate() {
        if index > 0 {
            text.push(' ');
        }
        for byte in pair {
            // L'écriture dans une chaîne n'échoue pas.
            if write!(text, "{byte:02x}").is_err() {
                unreachable!("écriture en mémoire");
            }
        }
    }
    text
}

/// Date lisible ; la valeur brute si elle sort du calendrier.
fn date(generation: u64) -> String {
    i64::try_from(generation)
        .ok()
        .and_then(|seconds| OffsetDateTime::from_unix_timestamp(seconds).ok())
        .and_then(|date| date.format(&Rfc3339).ok())
        .map_or_else(
            || format!("date invalide ({generation})"),
            |date| format!("{date} (génération {generation})"),
        )
}

mod hex_key {
    use serde::{Deserialize, Deserializer, Serializer};

    pub(crate) fn serialize<S: Serializer>(
        key: &[u8; 32],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&hex::encode(key))
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<[u8; 32], D::Error> {
        let text = String::deserialize(deserializer)?;
        let mut key = [0u8; 32];
        hex::decode_to_slice(text.as_bytes(), &mut key).map_err(serde::de::Error::custom)?;
        Ok(key)
    }
}
