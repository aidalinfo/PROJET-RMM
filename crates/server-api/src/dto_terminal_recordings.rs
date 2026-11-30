//! Formes échangées pour l'enregistrement du contenu des sessions terminal (ADR 0024).

use rmm_server_core::repo::terminal_recordings::TerminalRecording;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::dto::{ExecContextDto, ShellDto};

/// Réglage « Enregistrer le contenu des sessions terminal » de l'organisation, activé par défaut.
/// Réponse de `GET /terminal-recording` et de `PUT /terminal-recording`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct TerminalRecordingSettingsDto {
    pub enabled: bool,
}

/// Métadonnées d'un enregistrement de session terminal (son identifiant est celui de la session).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TerminalRecordingDto {
    pub id: Uuid,
    pub machine_id: Uuid,
    /// Nom de la machine, si elle est encore connue de l'organisation.
    pub machine_name: Option<String>,
    /// Utilisateur qui a ouvert la session.
    pub opened_by: String,
    #[serde(with = "time::serde::rfc3339")]
    pub opened_at: OffsetDateTime,
    /// Absente tant que la session est ouverte (ou si sa fin n'a pas pu être écrite).
    #[serde(with = "time::serde::rfc3339::option")]
    pub closed_at: Option<OffsetDateTime>,
    pub shell: ShellDto,
    pub context: ExecContextDto,
    /// Taille du terminal à l'ouverture.
    pub cols: u16,
    pub rows: u16,
    /// Octets de sortie enregistrés (ce qui s'est affiché).
    pub bytes_out: u64,
    /// Octets d'entrée enregistrés (ce qui a été tapé).
    pub bytes_in: u64,
    /// Une partie du contenu manque : plafond de sortie atteint, file ou base saturée.
    pub truncated: bool,
}

impl From<TerminalRecording> for TerminalRecordingDto {
    fn from(recording: TerminalRecording) -> Self {
        Self {
            id: recording.id,
            machine_id: recording.machine_id.0,
            machine_name: recording.machine_name,
            opened_by: recording.opened_by,
            opened_at: recording.opened_at,
            closed_at: recording.closed_at,
            shell: recording.shell.into(),
            context: recording.context.into(),
            cols: recording.cols,
            rows: recording.rows,
            bytes_out: recording.bytes_out,
            bytes_in: recording.bytes_in,
            truncated: recording.truncated,
        }
    }
}

/// Page d'enregistrements : `next_offset` est présent s'il reste des éléments.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TerminalRecordingPageDto {
    pub items: Vec<TerminalRecordingDto>,
    /// Décalage de la page suivante, absent sur la dernière page.
    pub next_offset: Option<u64>,
}

/// Filtres de la liste des enregistrements.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TerminalRecordingQuery {
    pub machine_id: Option<Uuid>,
    /// Utilisateur qui a ouvert la session.
    pub user_id: Option<String>,
    /// Ouverte à partir de (RFC 3339, inclus).
    pub since: Option<String>,
    /// Ouverte avant (RFC 3339, exclu).
    pub until: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u64>,
}
