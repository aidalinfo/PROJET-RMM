//! Transfert de fichiers (lot 6, CDC §6.2 ; décision : `docs/adr/0008-transfert-de-fichiers.md`).
//!
//! Deux voies :
//! - **le canal de contrôle** porte les opérations courtes, en requête et réponse
//!   ([`FilesRequest`] → [`FilesResponse`]) : liste d'un répertoire, création d'un répertoire,
//!   suppression ; et l'ordre de transfert ([`FileTransfer`]) avec son résultat
//!   ([`FileTransferResult`]) ;
//! - **le relais** porte le contenu : un transfert = une session du canal
//!   [`crate::relay::ChannelKind::Files`]. L'agent ouvre sa jambe, annonce `Ready` (décalage de
//!   reprise et taille), puis les octets passent en trames `Data` ([`FILE_CHUNK_BYTES`] au plus par
//!   trame côté agent), et l'agent conclut par `Done` (empreinte du fichier entier) ou `Failed`
//!   ([`FilesControl`]).
//!
//! Garanties exigées : empreinte SHA-256 vérifiée de bout en bout, reprise ou échec propre, **jamais
//! de fichier partiel à l'emplacement cible** (l'agent écrit dans un fichier temporaire voisin, créé
//! en exclusivité, et ne le renomme qu'après vérification). Les chemins suivent les règles lexicales
//! de [`path`], vérifiées par l'agent et vérifiables par le serveur avant tout envoi.

pub mod path;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::command::ExecContext;
use crate::encoding::hex_sha256;
use crate::ids::{SessionId, TransferId};
use crate::relay::{LegRole, RelayOpen};

/// Taille des morceaux envoyés par l'agent sur le relais (trames `Data`). Le serveur et la console
/// peuvent envoyer des morceaux plus grands, jusqu'à [`crate::MAX_RELAY_FRAME_BYTES`].
pub const FILE_CHUNK_BYTES: usize = 256 * 1024;
const _: () = assert!(FILE_CHUNK_BYTES < crate::MAX_RELAY_FRAME_BYTES);

/// Taille maximale d'un fichier transféré, appliquée par l'agent. Le serveur applique son propre
/// plafond, configurable et plus bas s'il le veut (CDC lot 6 : 500 Mo au moins).
pub const MAX_TRANSFER_BYTES: u64 = 8 * 1024 * 1024 * 1024;

/// Entrées au plus dans une liste de répertoire ; au-delà, la liste est tronquée et le dit.
pub const MAX_LISTING_ENTRIES: usize = 5_000;

/// Budget en octets des noms et chemins d'une liste, **comptés sous leur forme JSON échappée**, pour
/// qu'une réponse tienne toujours dans une trame de contrôle ([`crate::MAX_CONTROL_FRAME_BYTES`])
/// quelle que soit la longueur des noms.
pub const MAX_LISTING_TEXT_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferDirection {
    /// Du serveur vers le poste.
    ToAgent,
    /// Du poste vers le serveur.
    FromAgent,
}

fn system_context() -> ExecContext {
    ExecContext::System
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileTransfer {
    pub transfer_id: TransferId,
    pub direction: TransferDirection,
    /// Chemin absolu sur le poste (règles de [`path`]). Vers le poste : le fichier à créer ou à
    /// remplacer ; depuis le poste : le fichier à lire.
    pub remote_path: String,
    /// Vers le poste : taille et empreinte attendues. Depuis le poste : absentes (l'agent les donne).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<FileDigest>,
    /// Reprise : octets déjà reçus par la destination. Vers le poste, l'agent reprend au plus à ce
    /// décalage, et au plus à ce qu'il a réellement gardé : il annonce le décalage retenu dans
    /// [`FilesControl::Ready`].
    #[serde(default)]
    pub resume_from: u64,
    /// Écraser un fichier existant à l'emplacement cible.
    #[serde(default)]
    pub overwrite: bool,
    /// Compte sous lequel l'agent accède aux fichiers, **toujours explicite** (CDC annexe C.6).
    /// Seul `System` est pris en charge ; `LoggedOnUser` est refusé (ADR 0008). Absent : `System`
    /// (ordres antérieurs à ce champ).
    #[serde(default = "system_context")]
    pub context: ExecContext,
    pub relay: RelayOpen,
    /// Technicien qui demande le transfert, affiché à l'utilisateur du poste (icône de la barre
    /// des menus macOS, ADR 0021). Ajout compatible : absent des ordres d'un serveur plus ancien.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub operator_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDigest {
    pub size: u64,
    #[serde(with = "hex_sha256")]
    pub sha256: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum TransferStatus {
    Completed {
        digest: FileDigest,
    },
    /// Empreinte différente de celle attendue : le fichier temporaire est supprimé.
    IntegrityError,
    /// Interrompu : `received` octets sont gardés dans le fichier temporaire pour une reprise (vers
    /// le poste), ou ont été envoyés au relais (depuis le poste).
    Interrupted {
        received: u64,
    },
    Failed {
        reason: String,
        /// Cause, pour une traduction côté console (absente des agents antérieurs).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<FilesErrorCode>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileTransferResult {
    pub transfer_id: TransferId,
    /// Session du relais de l'exécution qui rend ce résultat. Une reprise ouvre une nouvelle session
    /// sous le même `transfer_id` alors que l'exécution supplantée rend encore le sien : le serveur
    /// attribue chaque résultat à sa session. Absente des agents antérieurs : attribution au seul
    /// `transfer_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<SessionId>,
    pub status: TransferStatus,
}

/// Opération courte sur le système de fichiers du poste, par le canal de contrôle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum FilesRequest {
    /// Liste un répertoire. Sans chemin : les racines (lecteurs sous Windows, `/` ailleurs).
    List {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
    },
    /// Crée un répertoire (son parent doit exister ; pas de création en cascade).
    CreateDirectory { path: String },
    /// Supprime un fichier ou un répertoire **vide**. Jamais de suppression récursive, jamais de
    /// lien suivi (ADR 0008).
    Delete { path: String },
}

/// Réponse à une [`FilesRequest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum FilesResponse {
    Listing(DirectoryListing),
    Created { path: String },
    Deleted { path: String },
    Failed(FilesError),
}

/// Contenu d'un répertoire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectoryListing {
    /// Chemin canonique du répertoire listé ; absent pour la liste des racines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Répertoire parent ; absent à une racine (on remonte alors à la liste des racines) et pour la
    /// liste des racines elle-même.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Répertoires d'abord, puis par nom sans tenir compte de la casse.
    pub entries: Vec<FileEntry>,
    /// Liste coupée à [`MAX_LISTING_ENTRIES`] ou à [`MAX_LISTING_TEXT_BYTES`].
    #[serde(default)]
    pub truncated: bool,
    /// Entrées ignorées parce que leur nom n'est pas représentable (nom non UTF-8 sous Unix).
    #[serde(default)]
    pub skipped: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    File,
    Directory,
    /// Lien symbolique, jonction ou point de montage : ni suivi, ni écrit à travers (ADR 0008).
    Link,
    /// Périphérique, tube, socket…
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    /// Chemin complet de l'entrée, à renvoyer tel quel dans les demandes suivantes.
    pub path: String,
    pub kind: EntryKind,
    /// Taille des fichiers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub modified: Option<OffsetDateTime>,
}

/// Cause d'un échec, stable : la console la traduit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilesErrorCode {
    /// Chemin refusé par les règles de [`path`].
    InvalidPath,
    NotFound,
    AccessDenied,
    /// Le chemin passe par un lien, une jonction, un nom court ou une autre casse : le chemin
    /// canonique est donné dans [`FilesError::canonical`] et peut être redemandé tel quel.
    Redirected,
    /// La cible est un lien : ni lu, ni écrit, ni supprimé à travers.
    IsLink,
    AlreadyExists,
    NotAFile,
    NotADirectory,
    NotEmpty,
    TooLarge,
    /// Le même transfert est déjà en cours.
    Busy,
    /// Empreinte reçue différente de l'empreinte attendue.
    Integrity,
    /// Le fichier a changé pendant le transfert (fichier lu, ou cible à remplacer).
    Changed,
    /// Abandon demandé par le technicien.
    Cancelled,
    /// Fin demandée par l'utilisateur du poste (icône des sessions, ADR 0021) : définitive, à ne pas
    /// reprendre. Un pair antérieur la lit [`FilesErrorCode::Other`], un échec sans reprise aussi.
    CancelledByUser,
    /// Contexte non pris en charge (`LoggedOnUser`) ou fonction absente de ce système.
    Unsupported,
    /// Trame inattendue ou hors bornes sur le relais.
    Protocol,
    /// Autre erreur d'entrée-sortie (disque plein…).
    Io,
    /// Cause inconnue de cette version (agent plus récent).
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{message}")]
pub struct FilesError {
    pub code: FilesErrorCode,
    /// Explication lisible, sans contenu de fichier.
    pub message: String,
    /// Chemin canonique, pour [`FilesErrorCode::Redirected`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canonical: Option<String>,
}

impl FilesError {
    pub fn new(code: FilesErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            canonical: None,
        }
    }

    pub fn redirected(canonical: String) -> Self {
        Self {
            code: FilesErrorCode::Redirected,
            message: "le chemin passe par un lien ou n'est pas sous sa forme canonique".into(),
            canonical: Some(canonical),
        }
    }
}

/// Messages de contrôle d'une session du canal `Files` sur le relais.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FilesControl {
    /// Agent → spectateur : le transfert commence. Vers le poste, le spectateur envoie les octets
    /// à partir de `offset` ; depuis le poste, l'agent les envoie à partir de `offset`. `size` est
    /// la taille totale du fichier.
    Ready { offset: u64, size: u64 },
    /// Agent → spectateur : transfert terminé et vérifié ; empreinte du fichier entier. Vers le
    /// poste, le fichier est à sa place quand ce message part.
    Done { path: String, digest: FileDigest },
    /// Agent → spectateur : échec ; rien n'est visible à l'emplacement cible.
    Failed { error: FilesError },
    /// Spectateur → agent : abandon. Vers le poste, le fichier temporaire est supprimé (pas de
    /// reprise possible) ; une simple coupure, elle, le garde.
    Abort,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FilesControlError {
    #[error("contrôle de fichiers illisible")]
    Unreadable,
    #[error("contrôle de fichiers non autorisé pour cette jambe")]
    WrongLeg,
}

impl FilesControl {
    /// La jambe qui a le droit d'émettre ce message.
    pub fn allowed_from(&self, role: LegRole) -> bool {
        match self {
            Self::Ready { .. } | Self::Done { .. } | Self::Failed { .. } => role == LegRole::Agent,
            Self::Abort => role == LegRole::Viewer,
        }
    }

    /// Lit un message de contrôle venu de la jambe `from` et vérifie qu'elle a le droit de
    /// l'émettre.
    pub fn parse_from(json: &[u8], from: LegRole) -> Result<Self, FilesControlError> {
        let control: Self =
            serde_json::from_slice(json).map_err(|_| FilesControlError::Unreadable)?;
        if control.allowed_from(from) {
            Ok(control)
        } else {
            Err(FilesControlError::WrongLeg)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::relay::ChannelKind;

    fn relay() -> RelayOpen {
        RelayOpen {
            session_id: SessionId::new_random(),
            kind: ChannelKind::Files,
            url: "wss://agents.example/relay".into(),
            token: "jeton-a-usage-unique".into(),
        }
    }

    #[test]
    fn un_ordre_de_transfert_fait_l_aller_retour() {
        let order = FileTransfer {
            transfer_id: TransferId::new_random(),
            direction: TransferDirection::ToAgent,
            remote_path: r"C:\Temp\setup.msi".into(),
            expected: Some(FileDigest {
                size: 500 * 1024 * 1024,
                sha256: [1; 32],
            }),
            resume_from: 0,
            overwrite: false,
            context: ExecContext::System,
            relay: relay(),
            operator_name: "tech@exemple.fr".into(),
        };
        let json = serde_json::to_value(&order).expect("json");
        assert_eq!(json["relay"]["kind"], "files");
        assert_eq!(json["context"], "system");
        assert_eq!(json["operator_name"], "tech@exemple.fr");
        assert_eq!(
            serde_json::from_value::<FileTransfer>(json).expect("lecture"),
            order
        );
    }

    #[test]
    fn un_ordre_sans_contexte_vaut_system() {
        let mut json = serde_json::to_value(FileTransfer {
            transfer_id: TransferId::new_random(),
            direction: TransferDirection::FromAgent,
            remote_path: "/var/log/syslog".into(),
            expected: None,
            resume_from: 0,
            overwrite: false,
            context: ExecContext::LoggedOnUser,
            relay: relay(),
            operator_name: String::new(),
        })
        .expect("json");
        assert!(json.get("operator_name").is_none(), "{json}");
        json.as_object_mut().expect("objet").remove("context");
        let order: FileTransfer = serde_json::from_value(json).expect("lecture");
        assert_eq!(order.context, ExecContext::System);
        assert_eq!(order.operator_name, "");
    }

    #[test]
    fn un_echec_sans_code_reste_lisible() {
        let json = serde_json::json!({"status": "failed", "reason": "disque plein"});
        assert_eq!(
            serde_json::from_value::<TransferStatus>(json).expect("lecture"),
            TransferStatus::Failed {
                reason: "disque plein".into(),
                code: None
            }
        );
        let json = serde_json::json!({"status": "failed", "reason": "x", "code": "code_de_demain"});
        assert_eq!(
            serde_json::from_value::<TransferStatus>(json).expect("lecture"),
            TransferStatus::Failed {
                reason: "x".into(),
                code: Some(FilesErrorCode::Other)
            }
        );
    }

    #[test]
    fn la_fin_par_l_utilisateur_du_poste_a_son_propre_code() {
        let json = serde_json::to_value(FilesErrorCode::CancelledByUser).expect("json");
        assert_eq!(json, "cancelled_by_user");
        assert_eq!(
            serde_json::from_value::<FilesErrorCode>(json).expect("lecture"),
            FilesErrorCode::CancelledByUser
        );
    }

    #[test]
    fn les_requetes_et_reponses_portent_leur_type() {
        let json = serde_json::to_value(FilesRequest::List { path: None }).expect("json");
        assert_eq!(json, serde_json::json!({"op": "list"}));
        let json = serde_json::to_value(FilesRequest::Delete {
            path: "/tmp/a".into(),
        })
        .expect("json");
        assert_eq!(json, serde_json::json!({"op": "delete", "path": "/tmp/a"}));

        let listing = FilesResponse::Listing(DirectoryListing {
            path: Some("/tmp".into()),
            parent: Some("/".into()),
            entries: vec![FileEntry {
                name: "a.txt".into(),
                path: "/tmp/a.txt".into(),
                kind: EntryKind::File,
                size: Some(3),
                modified: Some(OffsetDateTime::UNIX_EPOCH),
            }],
            truncated: false,
            skipped: 0,
        });
        let json = serde_json::to_value(&listing).expect("json");
        assert_eq!(json["result"], "listing");
        assert_eq!(json["entries"][0]["kind"], "file");
        assert_eq!(json["entries"][0]["modified"], "1970-01-01T00:00:00Z");
        assert_eq!(
            serde_json::from_value::<FilesResponse>(json).expect("lecture"),
            listing
        );

        let failed = FilesResponse::Failed(FilesError::redirected("/private/tmp".into()));
        let json = serde_json::to_value(&failed).expect("json");
        assert_eq!(json["result"], "failed");
        assert_eq!(json["code"], "redirected");
        assert_eq!(json["canonical"], "/private/tmp");
    }

    #[test]
    fn chaque_controle_ne_vient_que_de_sa_jambe() {
        let ready = br#"{"type":"ready","offset":10,"size":20}"#;
        assert_eq!(
            FilesControl::parse_from(ready, LegRole::Agent),
            Ok(FilesControl::Ready {
                offset: 10,
                size: 20
            })
        );
        assert_eq!(
            FilesControl::parse_from(ready, LegRole::Viewer),
            Err(FilesControlError::WrongLeg)
        );
        let abort = br#"{"type":"abort"}"#;
        assert_eq!(
            FilesControl::parse_from(abort, LegRole::Viewer),
            Ok(FilesControl::Abort)
        );
        assert_eq!(
            FilesControl::parse_from(abort, LegRole::Agent),
            Err(FilesControlError::WrongLeg)
        );
        assert_eq!(
            FilesControl::parse_from(b"{", LegRole::Viewer),
            Err(FilesControlError::Unreadable)
        );
        let done = FilesControl::Done {
            path: "/tmp/a".into(),
            digest: FileDigest {
                size: 1,
                sha256: [0xab; 32],
            },
        };
        let json = serde_json::to_vec(&done).expect("json");
        assert_eq!(FilesControl::parse_from(&json, LegRole::Agent), Ok(done));
    }

    #[test]
    fn une_liste_au_plafond_tient_dans_une_trame_de_controle() {
        // Pire cas : toutes les entrées, budget de texte entièrement consommé, champs facultatifs
        // tous présents.
        let text_per_entry = MAX_LISTING_TEXT_BYTES / MAX_LISTING_ENTRIES;
        let entry = FileEntry {
            name: "n".repeat(text_per_entry / 2),
            path: "p".repeat(text_per_entry / 2),
            kind: EntryKind::File,
            size: Some(u64::MAX),
            modified: Some(OffsetDateTime::UNIX_EPOCH),
        };
        let listing = FilesResponse::Listing(DirectoryListing {
            path: Some("p".repeat(path::MAX_PATH_BYTES)),
            parent: Some("p".repeat(path::MAX_PATH_BYTES)),
            entries: vec![entry; MAX_LISTING_ENTRIES],
            truncated: true,
            skipped: u32::MAX,
        });
        let len = serde_json::to_vec(&listing).expect("json").len();
        assert!(len < crate::MAX_CONTROL_FRAME_BYTES, "{len}");
    }
}
