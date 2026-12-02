//! Formes échangées pour la page publique de téléchargement de l'agent Android (ADR 0027) : le
//! réglage de l'organisation (console) et la page vue par un visiteur sans compte.

use rmm_server_core::repo::agent_updates::AgentRelease;
use rmm_server_core::repo::download_pages::DownloadPage;
use rmm_server_core::store::sha256_hex;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;

/// Réglage de la page de téléchargement de l'organisation. Le mot de passe n'est jamais rendu :
/// seulement s'il est défini.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DownloadPageDto {
    /// La page répond-elle aux visiteurs ?
    pub enabled: bool,
    /// Chemin de la page sur la console (`/d/<identifiant>`) ; absent tant qu'elle n'a jamais été
    /// réglée.
    pub path: Option<String>,
    /// Un mot de passe protège-t-il la page ?
    pub password_set: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    pub updated_at: Option<OffsetDateTime>,
    /// Auteur du dernier changement (identifiant d'utilisateur).
    pub updated_by: Option<String>,
}

impl From<DownloadPage> for DownloadPageDto {
    fn from(page: DownloadPage) -> Self {
        Self {
            enabled: page.enabled,
            path: page.slug.map(|slug| format!("/d/{slug}")),
            password_set: page.password_set,
            updated_at: page.updated_at,
            updated_by: page.updated_by,
        }
    }
}

/// Changement du réglage. `password` définit (ou remplace) le mot de passe, de 8 à 128 caractères ;
/// `remove_password` le retire ; les deux absents : il ne change pas. Les deux ensemble : `400`.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct DownloadPageUpdateDto {
    pub enabled: bool,
    pub password: Option<String>,
    #[serde(default)]
    pub remove_password: bool,
}

/// APK proposé par la page : la plus haute version Android publiée et active de l'instance.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PublicApkDto {
    pub version: String,
    pub file_name: String,
    pub size_bytes: u64,
    /// SHA-256 du fichier, en hexadécimal.
    pub sha256: String,
}

impl From<&AgentRelease> for PublicApkDto {
    fn from(release: &AgentRelease) -> Self {
        Self {
            version: release.version.clone(),
            file_name: release.file_name.clone(),
            size_bytes: release.size,
            sha256: sha256_hex(&release.sha256),
        }
    }
}

/// Page vue par un visiteur sans compte. Protégée par un mot de passe, elle ne dit rien de l'APK
/// avant qu'il soit donné.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PublicDownloadPageDto {
    pub password_required: bool,
    /// APK proposé ; absent si la page est protégée, ou si aucun APK n'est publié.
    pub apk: Option<PublicApkDto>,
}

/// Demande de téléchargement depuis la page : le mot de passe si elle est protégée.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct PublicDownloadRequestDto {
    pub password: Option<String>,
}

/// Téléchargement accordé : l'APK et un lien à durée limitée qui le sert sans compte.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PublicDownloadDto {
    pub apk: PublicApkDto,
    /// Chemin absolu du téléchargement (`/api/v1/agent-downloads/rmm_apk_…`).
    pub path: String,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}
