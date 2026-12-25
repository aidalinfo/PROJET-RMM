//! Enregistrement du contenu des sessions terminal (ADR 0024).
//!
//! Le relais enregistre, pour chaque session `Terminal`, la sortie (ce qui s'affiche), les entrées
//! des spectateurs (ce qui est tapé, avec leur auteur) et les redimensionnements. Il écrit par lots
//! ([`Database::append_terminal_recording_chunk`]) depuis une tâche à part : la session n'attend
//! jamais la base. Le contenu d'un lot est opaque ici (lignes JSON encodées par le relais, format
//! décrit dans l'ADR 0024) ; la lecture rend les lots dans l'ordre de `seq`.
//!
//! Réglage par organisation (`rmm.org_terminal_recording`), **activé par défaut** : l'absence de
//! ligne vaut « activé ». Le changer exige la capacité `ManageTerminalRecording` (owner, admin),
//! vérifiée par la couche API ; chaque changement est audité (`terminal_recording.update`).
//!
//! Cloisonnement (C3) : chaque fonction exige une [`OrgScope`] et filtre par son organisation ; un
//! enregistrement d'une autre organisation est introuvable. Écrire un lot n'est pas une action
//! journalisée (le contenu n'est pas un événement) : l'écriture passe hors de `WriteTx`. La lecture
//! du contenu est journalisée par la couche API (`terminal.recording.read`). La purge de rétention
//! ([`Database::purge_terminal_recordings_older_than`]) suit `RMM_AUDIT_RETENTION_DAYS`.

use rmm_protocol::command::{ExecContext, Shell};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::audit::AuditEvent;
use crate::db::Database;
use crate::error::{Error, Result};
use crate::ids::MachineId;
use crate::page::{Page, PageRequest};
use crate::repo::{context_str, parse_context, parse_shell, shell_str};
use crate::scope::OrgScope;

/// Ouverture d'un enregistrement : son identifiant est celui de la session du relais ; l'auteur est
/// l'acteur de la portée (celui qui a ouvert la session).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTerminalRecording {
    pub id: Uuid,
    pub machine_id: MachineId,
    pub opened_at: OffsetDateTime,
    pub shell: Shell,
    pub context: ExecContext,
    pub cols: u16,
    pub rows: u16,
}

/// Compteurs d'un enregistrement, écrits avec chaque lot et à la fermeture.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RecordingProgress {
    /// Octets bruts de sortie enregistrés.
    pub bytes_out: u64,
    /// Octets bruts d'entrée enregistrés.
    pub bytes_in: u64,
    /// Une partie du contenu manque (plafond, file ou base saturée). Ne repasse jamais à faux.
    pub truncated: bool,
}

/// Métadonnées d'un enregistrement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalRecording {
    pub id: Uuid,
    pub machine_id: MachineId,
    /// Nom de la machine, si elle est encore connue de l'organisation.
    pub machine_name: Option<String>,
    pub opened_by: String,
    pub opened_at: OffsetDateTime,
    pub closed_at: Option<OffsetDateTime>,
    pub shell: Shell,
    pub context: ExecContext,
    pub cols: u16,
    pub rows: u16,
    pub bytes_out: u64,
    pub bytes_in: u64,
    pub truncated: bool,
}

/// Filtres de la liste. Tous facultatifs, combinés par « et ».
#[derive(Debug, Clone, Default)]
pub struct TerminalRecordingFilter {
    pub machine_id: Option<MachineId>,
    /// Utilisateur qui a ouvert la session.
    pub opened_by: Option<String>,
    pub since: Option<OffsetDateTime>,
    pub until: Option<OffsetDateTime>,
}

#[derive(sqlx::FromRow)]
struct RecordingRow {
    id: Uuid,
    machine_id: Uuid,
    machine_name: Option<String>,
    opened_by: String,
    opened_at: OffsetDateTime,
    closed_at: Option<OffsetDateTime>,
    shell: String,
    context: String,
    cols: i32,
    rows: i32,
    bytes_out: i64,
    bytes_in: i64,
    truncated: bool,
}

impl TryFrom<RecordingRow> for TerminalRecording {
    type Error = Error;

    fn try_from(row: RecordingRow) -> Result<Self> {
        Ok(Self {
            id: row.id,
            machine_id: MachineId(row.machine_id),
            machine_name: row.machine_name,
            opened_by: row.opened_by,
            opened_at: row.opened_at,
            closed_at: row.closed_at,
            shell: parse_shell(&row.shell)?,
            context: parse_context(&row.context)?,
            cols: u16::try_from(row.cols).unwrap_or(u16::MAX),
            rows: u16::try_from(row.rows).unwrap_or(u16::MAX),
            bytes_out: u64::try_from(row.bytes_out).unwrap_or(0),
            bytes_in: u64::try_from(row.bytes_in).unwrap_or(0),
            truncated: row.truncated,
        })
    }
}

const SELECT: &str = "SELECT r.id, r.machine_id, m.hostname AS machine_name, r.opened_by, \
     r.opened_at, r.closed_at, r.shell, r.context, r.cols, r.rows, r.bytes_out, r.bytes_in, \
     r.truncated FROM rmm.terminal_recordings r \
     LEFT JOIN rmm.machines m ON m.organization_id = r.organization_id AND m.id = r.machine_id";

fn to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

impl Database {
    /// L'enregistrement du contenu des sessions terminal est-il activé pour l'organisation de la
    /// portée ? Sans réglage : oui (activé par défaut).
    pub async fn terminal_recording_enabled(&self, scope: &OrgScope) -> Result<bool> {
        let enabled: Option<bool> = sqlx::query_scalar(
            "SELECT enabled FROM rmm.org_terminal_recording WHERE organization_id = $1",
        )
        .bind(scope.org_id().as_str())
        .fetch_optional(self.pool())
        .await?;
        Ok(enabled.unwrap_or(true))
    }

    /// Active ou désactive l'enregistrement des sessions terminal de l'organisation (audité, avec
    /// la valeur précédente). S'applique aux sessions ouvertes **ensuite**.
    pub async fn set_terminal_recording_enabled(
        &self,
        scope: &OrgScope,
        enabled: bool,
    ) -> Result<()> {
        let mut tx = self.begin_write(scope).await?;
        let previous: Option<bool> = sqlx::query_scalar(
            "SELECT enabled FROM rmm.org_terminal_recording WHERE organization_id = $1 FOR UPDATE",
        )
        .bind(scope.org_id().as_str())
        .fetch_optional(tx.conn())
        .await?;
        sqlx::query(
            "INSERT INTO rmm.org_terminal_recording (organization_id, enabled, updated_at, updated_by) \
             VALUES ($1, $2, now(), $3) \
             ON CONFLICT (organization_id) DO UPDATE SET enabled = EXCLUDED.enabled, \
             updated_at = EXCLUDED.updated_at, updated_by = EXCLUDED.updated_by",
        )
        .bind(scope.org_id().as_str())
        .bind(enabled)
        .bind(scope.actor().id())
        .execute(tx.conn())
        .await?;
        tx.commit(AuditEvent::new("terminal_recording.update").details(json!({
            "enabled": enabled,
            "previous": previous.unwrap_or(true),
        })))
        .await
    }

    /// Ouvre l'enregistrement d'une session terminal dans l'organisation de la portée, au nom de
    /// son acteur (celui qui a ouvert la session). Machine inconnue dans l'organisation :
    /// [`Error::NotFound`], rien n'est écrit (la table n'a pas de clé étrangère, pour que
    /// l'enregistrement survive au retrait de la machine). Une machine retirée reste admise : la
    /// session a pu s'ouvrir juste avant.
    pub async fn create_terminal_recording(
        &self,
        scope: &OrgScope,
        recording: &NewTerminalRecording,
    ) -> Result<()> {
        let inserted = sqlx::query(
            "INSERT INTO rmm.terminal_recordings \
             (id, organization_id, machine_id, opened_by, opened_at, shell, context, cols, rows) \
             SELECT $1, m.organization_id, m.id, $4, $5, $6, $7, $8, $9 \
             FROM rmm.machines m WHERE m.organization_id = $2 AND m.id = $3",
        )
        .bind(recording.id)
        .bind(scope.org_id().as_str())
        .bind(recording.machine_id.0)
        .bind(scope.actor().id())
        .bind(recording.opened_at)
        .bind(shell_str(recording.shell))
        .bind(context_str(recording.context))
        .bind(i32::from(recording.cols))
        .bind(i32::from(recording.rows))
        .execute(self.pool())
        .await?;
        if inserted.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// Ajoute le lot `seq` à l'enregistrement `id` de l'organisation de la portée et met ses
    /// compteurs à jour, dans une même transaction. Enregistrement inconnu dans l'organisation :
    /// [`Error::NotFound`].
    pub async fn append_terminal_recording_chunk(
        &self,
        scope: &OrgScope,
        id: Uuid,
        seq: u32,
        data: &[u8],
        progress: RecordingProgress,
    ) -> Result<()> {
        let mut tx = self.pool().begin().await?;
        let updated = sqlx::query(
            "UPDATE rmm.terminal_recordings SET bytes_out = $3, bytes_in = $4, \
             truncated = truncated OR $5 WHERE organization_id = $1 AND id = $2",
        )
        .bind(scope.org_id().as_str())
        .bind(id)
        .bind(to_i64(progress.bytes_out))
        .bind(to_i64(progress.bytes_in))
        .bind(progress.truncated)
        .execute(&mut *tx)
        .await?;
        if updated.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        sqlx::query(
            "INSERT INTO rmm.terminal_recording_chunks (recording_id, seq, organization_id, data) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(id)
        .bind(i32::try_from(seq).unwrap_or(i32::MAX))
        .bind(scope.org_id().as_str())
        .bind(data)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Clôt l'enregistrement `id` (heure de fin, compteurs définitifs).
    pub async fn close_terminal_recording(
        &self,
        scope: &OrgScope,
        id: Uuid,
        progress: RecordingProgress,
    ) -> Result<()> {
        let updated = sqlx::query(
            "UPDATE rmm.terminal_recordings SET closed_at = now(), bytes_out = $3, bytes_in = $4, \
             truncated = truncated OR $5 WHERE organization_id = $1 AND id = $2",
        )
        .bind(scope.org_id().as_str())
        .bind(id)
        .bind(to_i64(progress.bytes_out))
        .bind(to_i64(progress.bytes_in))
        .bind(progress.truncated)
        .execute(self.pool())
        .await?;
        if updated.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// Enregistrements de l'organisation de la portée, du plus récent au plus ancien.
    pub async fn list_terminal_recordings(
        &self,
        scope: &OrgScope,
        filter: &TerminalRecordingFilter,
        page: PageRequest,
    ) -> Result<Page<TerminalRecording>> {
        let rows: Vec<RecordingRow> = sqlx::query_as(&format!(
            "{SELECT} WHERE r.organization_id = $1 \
             AND ($2::uuid IS NULL OR r.machine_id = $2) \
             AND ($3::text IS NULL OR r.opened_by = $3) \
             AND ($4::timestamptz IS NULL OR r.opened_at >= $4) \
             AND ($5::timestamptz IS NULL OR r.opened_at < $5) \
             ORDER BY r.opened_at DESC, r.id DESC LIMIT $6 OFFSET $7"
        ))
        .bind(scope.org_id().as_str())
        .bind(filter.machine_id.map(|m| m.0))
        .bind(filter.opened_by.as_deref())
        .bind(filter.since)
        .bind(filter.until)
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .fetch_all(self.pool())
        .await?;
        let items = rows
            .into_iter()
            .map(TerminalRecording::try_from)
            .collect::<Result<Vec<_>>>()?;
        Ok(page.into_page(items))
    }

    /// Métadonnées d'un enregistrement de l'organisation de la portée.
    pub async fn get_terminal_recording(
        &self,
        scope: &OrgScope,
        id: Uuid,
    ) -> Result<TerminalRecording> {
        let row: RecordingRow = sqlx::query_as(&format!(
            "{SELECT} WHERE r.organization_id = $1 AND r.id = $2"
        ))
        .bind(scope.org_id().as_str())
        .bind(id)
        .fetch_optional(self.pool())
        .await?
        .ok_or(Error::NotFound)?;
        row.try_into()
    }

    /// Lot qui suit `after` (le premier si `None`) dans l'enregistrement `id` de l'organisation de
    /// la portée : `(seq, données)`, ou `None` après le dernier. La relecture lit ainsi un lot à la
    /// fois et ne tient jamais l'enregistrement entier en mémoire (#51). Enregistrement inconnu dans
    /// l'organisation : [`Error::NotFound`] (un enregistrement sans lot rend `None`).
    pub async fn next_terminal_recording_chunk(
        &self,
        scope: &OrgScope,
        id: Uuid,
        after: Option<u32>,
    ) -> Result<Option<(u32, Vec<u8>)>> {
        let after = after.map_or(-1, i64::from);
        let row: Option<(Option<i32>, Option<Vec<u8>>)> = sqlx::query_as(
            "SELECT c.seq, c.data FROM rmm.terminal_recordings r \
             LEFT JOIN LATERAL (SELECT seq, data FROM rmm.terminal_recording_chunks \
                 WHERE organization_id = r.organization_id AND recording_id = r.id AND seq > $3 \
                 ORDER BY seq LIMIT 1) c ON true \
             WHERE r.organization_id = $1 AND r.id = $2",
        )
        .bind(scope.org_id().as_str())
        .bind(id)
        .bind(after)
        .fetch_optional(self.pool())
        .await?;
        match row {
            None => Err(Error::NotFound),
            Some((Some(seq), Some(data))) => {
                let seq = u32::try_from(seq).map_err(|_| {
                    Error::Invalid(format!("numéro de lot négatif dans l'enregistrement {id}"))
                })?;
                Ok(Some((seq, data)))
            }
            Some(_) => Ok(None),
        }
    }

    /// Supprime, toutes organisations confondues, les enregistrements ouverts avant la rétention
    /// (`RMM_AUDIT_RETENTION_DAYS`, la même que le journal d'audit) et leurs lots. Maintenance
    /// système : elle ne rend aucune donnée. Rend le nombre d'enregistrements supprimés.
    pub async fn purge_terminal_recordings_older_than(&self, retention_days: u32) -> Result<u64> {
        use crate::repo::retention::{PurgeMode, TERMINAL_RECORDINGS};
        self.history_rule(&TERMINAL_RECORDINGS, retention_days, PurgeMode::Apply)
            .await
    }
}
