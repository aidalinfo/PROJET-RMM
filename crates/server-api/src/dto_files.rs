//! Formes échangées avec la console pour le transfert de fichiers (lot 6 ;
//! `docs/adr/0008-transfert-de-fichiers.md`).

use rmm_protocol::files::{
    DirectoryListing, EntryKind, FileEntry, FilesError, FilesErrorCode, FilesResponse,
    TransferDirection,
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::dto::ViewerAccessDto;

/// Paramètres de la liste d'un répertoire.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListFilesQuery {
    /// Chemin absolu du répertoire ; absent : les racines (lecteurs sous Windows, `/` ailleurs).
    pub path: Option<String>,
}

/// Chemin visé par une création de répertoire ou une suppression.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct FilePathDto {
    /// Chemin absolu sur le poste, tel que rendu par la liste.
    pub path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FileEntryKindDto {
    File,
    Directory,
    /// Lien, jonction, point de montage : ni suivi ni écrit à travers.
    Link,
    Other,
}

impl From<EntryKind> for FileEntryKindDto {
    fn from(kind: EntryKind) -> Self {
        match kind {
            EntryKind::File => Self::File,
            EntryKind::Directory => Self::Directory,
            EntryKind::Link => Self::Link,
            EntryKind::Other => Self::Other,
        }
    }
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct FileEntryDto {
    pub name: String,
    /// Chemin complet, à renvoyer tel quel.
    pub path: String,
    pub kind: FileEntryKindDto,
    pub size: Option<u64>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub modified: Option<OffsetDateTime>,
}

impl From<FileEntry> for FileEntryDto {
    fn from(entry: FileEntry) -> Self {
        Self {
            name: entry.name,
            path: entry.path,
            kind: entry.kind.into(),
            size: entry.size,
            modified: entry.modified,
        }
    }
}

/// Contenu d'un répertoire du poste.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DirectoryListingDto {
    /// Chemin canonique ; absent pour la liste des racines.
    pub path: Option<String>,
    /// Parent ; absent à une racine (remonter mène alors à la liste des racines).
    pub parent: Option<String>,
    pub entries: Vec<FileEntryDto>,
    /// Liste coupée (trop d'entrées).
    pub truncated: bool,
    /// Entrées ignorées (nom non représentable).
    pub skipped: u32,
}

impl From<DirectoryListing> for DirectoryListingDto {
    fn from(listing: DirectoryListing) -> Self {
        Self {
            path: listing.path,
            parent: listing.parent,
            entries: listing.entries.into_iter().map(Into::into).collect(),
            truncated: listing.truncated,
            skipped: listing.skipped,
        }
    }
}

/// Cause d'un refus de l'agent, stable : la console la traduit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FilesErrorCodeDto {
    InvalidPath,
    NotFound,
    AccessDenied,
    /// Le chemin passe par un lien ou n'est pas canonique : `canonical` peut être redemandé.
    Redirected,
    IsLink,
    AlreadyExists,
    NotAFile,
    NotADirectory,
    NotEmpty,
    TooLarge,
    Busy,
    Integrity,
    Changed,
    Cancelled,
    CancelledByUser,
    Unsupported,
    Protocol,
    Io,
    Other,
}

impl From<FilesErrorCode> for FilesErrorCodeDto {
    fn from(code: FilesErrorCode) -> Self {
        match code {
            FilesErrorCode::InvalidPath => Self::InvalidPath,
            FilesErrorCode::NotFound => Self::NotFound,
            FilesErrorCode::AccessDenied => Self::AccessDenied,
            FilesErrorCode::Redirected => Self::Redirected,
            FilesErrorCode::IsLink => Self::IsLink,
            FilesErrorCode::AlreadyExists => Self::AlreadyExists,
            FilesErrorCode::NotAFile => Self::NotAFile,
            FilesErrorCode::NotADirectory => Self::NotADirectory,
            FilesErrorCode::NotEmpty => Self::NotEmpty,
            FilesErrorCode::TooLarge => Self::TooLarge,
            FilesErrorCode::Busy => Self::Busy,
            FilesErrorCode::Integrity => Self::Integrity,
            FilesErrorCode::Changed => Self::Changed,
            FilesErrorCode::Cancelled => Self::Cancelled,
            FilesErrorCode::CancelledByUser => Self::CancelledByUser,
            FilesErrorCode::Unsupported => Self::Unsupported,
            FilesErrorCode::Protocol => Self::Protocol,
            FilesErrorCode::Io => Self::Io,
            FilesErrorCode::Other => Self::Other,
        }
    }
}

/// Refus de l'agent sur une opération de fichiers.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct FilesErrorDto {
    pub code: FilesErrorCodeDto,
    /// Explication lisible (français), pour le journal ; la console traduit `code`.
    pub message: String,
    /// Chemin canonique, pour `redirected`.
    pub canonical: Option<String>,
}

impl From<FilesError> for FilesErrorDto {
    fn from(error: FilesError) -> Self {
        Self {
            code: error.code.into(),
            message: error.message,
            canonical: error.canonical,
        }
    }
}

/// Issue d'une opération de fichiers : le contenu demandé, ou le refus de l'agent.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum FilesResultDto {
    Listing(DirectoryListingDto),
    Created { path: String },
    Deleted { path: String },
    Failed(FilesErrorDto),
}

impl From<FilesResponse> for FilesResultDto {
    fn from(response: FilesResponse) -> Self {
        match response {
            FilesResponse::Listing(listing) => Self::Listing(listing.into()),
            FilesResponse::Created { path } => Self::Created { path },
            FilesResponse::Deleted { path } => Self::Deleted { path },
            FilesResponse::Failed(error) => Self::Failed(error.into()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransferDirectionDto {
    /// Envoi de la console vers le poste.
    ToAgent,
    /// Récupération depuis le poste.
    FromAgent,
}

impl From<TransferDirectionDto> for TransferDirection {
    fn from(direction: TransferDirectionDto) -> Self {
        match direction {
            TransferDirectionDto::ToAgent => Self::ToAgent,
            TransferDirectionDto::FromAgent => Self::FromAgent,
        }
    }
}

/// Demande de transfert. Pour **reprendre** un transfert interrompu, renvoyer le même
/// `transfer_id` avec `resume_from` (octets déjà reçus par la destination ; vers le poste, l'agent
/// reprend au plus à ce qu'il a gardé et l'annonce dans `ready`).
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewFileTransferDto {
    pub direction: TransferDirectionDto,
    /// Chemin absolu sur le poste : fichier à créer ou remplacer (envoi), fichier à lire
    /// (récupération).
    pub path: String,
    /// Envoi : taille du fichier, en octets.
    pub size: Option<u64>,
    /// Envoi : SHA-256 du fichier, en hexadécimal (64 caractères).
    pub sha256: Option<String>,
    /// Envoi : remplacer un fichier existant.
    #[serde(default)]
    pub overwrite: bool,
    /// Reprise : identifiant du transfert interrompu.
    pub transfer_id: Option<Uuid>,
    #[serde(default)]
    pub resume_from: u64,
}

/// Transfert ouvert : l'ordre est parti vers l'agent ; le navigateur ouvre la jambe spectateur et
/// attend `ready`.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct FileTransferSessionDto {
    pub transfer_id: Uuid,
    pub session_id: Uuid,
    pub machine_id: Uuid,
    pub direction: TransferDirectionDto,
    pub path: String,
    /// Taille maximale d'un fichier transféré sur ce serveur, en octets.
    pub max_bytes: u64,
    pub viewer: ViewerAccessDto,
}
