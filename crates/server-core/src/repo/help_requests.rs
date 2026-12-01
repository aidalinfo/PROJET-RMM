//! Demandes d'aide de l'utilisateur d'un poste (lot 13, ADR 0020).
//!
//! L'utilisateur d'un téléphone touche « Demander de l'aide » (accueil) ou « Pas encore » (fin de
//! session) : l'agent envoie [`rmm_protocol::messages::AgentMessage::HelpRequest`], la passerelle
//! l'enregistre ici ([`Database::record_help_request`]). C'est un **signal**, pas un ticket : une
//! demande est ouverte, puis close par un technicien depuis la console
//! ([`Database::close_help_request`], motif `operator`), par l'ouverture d'une prise en main sur la
//! machine (motif `session`), ou par le retrait ou le transfert de la machine (`machine_removed`).
//!
//! Anti-rafale : une seule demande ouverte par machine (index unique partiel) ; une répétition
//! pendant qu'elle l'est ne crée rien et n'est pas auditée. Chaque ouverture et chaque clôture est
//! auditée (`machine.help_request`, `machine.help_request_close`).

use std::collections::HashMap;

use rmm_protocol::help::{HelpOrigin, clean_help_message};
use serde_json::json;
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::audit::{AuditEvent, Outcome};
use crate::db::Database;
use crate::error::{Error, Result, unexpected};
use crate::ids::MachineId;
use crate::repo::agent_key;
use crate::scope::OrgScope;

/// Pourquoi une demande a été close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpCloseReason {
    /// Close par un technicien depuis la console.
    Operator,
    /// Close par l'ouverture d'une prise en main sur la machine.
    Session,
    /// La machine a été retirée du parc ou transférée à une autre organisation.
    MachineRemoved,
}

impl HelpCloseReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Operator => "operator",
            Self::Session => "session",
            Self::MachineRemoved => "machine_removed",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        match value {
            "operator" => Ok(Self::Operator),
            "session" => Ok(Self::Session),
            "machine_removed" => Ok(Self::MachineRemoved),
            other => Err(unexpected("machine_help_requests.close_reason", other)),
        }
    }
}

fn origin_str(origin: HelpOrigin) -> &'static str {
    match origin {
        HelpOrigin::Home => "home",
        HelpOrigin::SessionEnd => "session_end",
        HelpOrigin::Other => "other",
    }
}

fn parse_origin(value: &str) -> Result<HelpOrigin> {
    match value {
        "home" => Ok(HelpOrigin::Home),
        "session_end" => Ok(HelpOrigin::SessionEnd),
        "other" => Ok(HelpOrigin::Other),
        other => Err(unexpected("machine_help_requests.origin", other)),
    }
}

/// Demande d'aide enregistrée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelpRequestRecord {
    pub id: Uuid,
    pub machine_id: MachineId,
    /// Date de réception par le serveur.
    pub requested_at: OffsetDateTime,
    pub origin: HelpOrigin,
    pub message: Option<String>,
    pub closed_at: Option<OffsetDateTime>,
    pub closed_by: Option<String>,
    pub close_reason: Option<HelpCloseReason>,
}

type HelpRow = (
    Uuid,
    Uuid,
    OffsetDateTime,
    String,
    Option<String>,
    Option<OffsetDateTime>,
    Option<String>,
    Option<String>,
);

const HELP_COLUMNS: &str =
    "id, machine_id, requested_at, origin, message, closed_at, closed_by, close_reason";

fn from_row(row: HelpRow) -> Result<HelpRequestRecord> {
    let (id, machine_id, requested_at, origin, message, closed_at, closed_by, close_reason) = row;
    Ok(HelpRequestRecord {
        id,
        machine_id: MachineId(machine_id),
        requested_at,
        origin: parse_origin(&origin)?,
        message,
        closed_at,
        closed_by,
        close_reason: close_reason
            .as_deref()
            .map(HelpCloseReason::parse)
            .transpose()?,
    })
}

/// Clôt, dans une transaction en cours, la demande ouverte d'une machine retirée du parc ou
/// transférée (motif `machine_removed`). L'audit de l'opération appelante en tient lieu.
pub(crate) async fn close_open_for_removed_machine(
    conn: &mut PgConnection,
    org: &str,
    machine: MachineId,
) -> Result<()> {
    sqlx::query(
        "UPDATE rmm.machine_help_requests SET closed_at = now(), close_reason = 'machine_removed' \
         WHERE organization_id = $1 AND machine_id = $2 AND closed_at IS NULL",
    )
    .bind(org)
    .bind(machine.0)
    .execute(conn)
    .await?;
    Ok(())
}

impl Database {
    /// Enregistre une demande d'aide pour la machine (portée de son agent : il n'écrit que pour sa
    /// propre machine). Rend `None` si une demande est déjà ouverte (anti-rafale : rien n'est créé
    /// ni audité). `NotFound` si la machine n'existe pas dans l'organisation (ou n'est pas celle de
    /// l'agent) ; `Invalid` si le texte dépasse la borne du protocole.
    pub async fn record_help_request(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        origin: HelpOrigin,
        message: Option<&str>,
    ) -> Result<Option<HelpRequestRecord>> {
        let message = clean_help_message(message)
            .map_err(|error| Error::Invalid(format!("demande d'aide : {error}")))?;
        let org = scope.org_id().as_str();
        let key = agent_key(scope);
        let mut tx = self.begin_write(scope).await?;
        let row: Option<HelpRow> = sqlx::query_as(&format!(
            "INSERT INTO rmm.machine_help_requests (id, organization_id, machine_id, origin, message) \
             SELECT $3, m.organization_id, m.id, $4, $5 FROM rmm.machines m \
             WHERE m.organization_id = $1 AND m.id = $2 AND m.deleted_at IS NULL \
             AND ($6::bytea IS NULL OR m.agent_id = $6) \
             ON CONFLICT (organization_id, machine_id) WHERE closed_at IS NULL DO NOTHING \
             RETURNING {HELP_COLUMNS}"
        ))
        .bind(org)
        .bind(machine.0)
        .bind(Uuid::new_v4())
        .bind(origin_str(origin))
        .bind(message.as_deref())
        .bind(key.as_deref())
        .fetch_optional(tx.conn())
        .await?;
        let Some(row) = row else {
            // Rien d'inséré : demande déjà ouverte, ou machine introuvable pour cette portée.
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM rmm.machines WHERE organization_id = $1 AND id = $2 \
                 AND deleted_at IS NULL AND ($3::bytea IS NULL OR agent_id = $3))",
            )
            .bind(org)
            .bind(machine.0)
            .bind(key.as_deref())
            .fetch_one(tx.conn())
            .await?;
            return if exists {
                Ok(None)
            } else {
                Err(Error::NotFound)
            };
        };
        let record = from_row(row)?;
        tx.commit(
            AuditEvent::new("machine.help_request")
                .target("machine", machine)
                .details(json!({
                    "help_request_id": record.id,
                    "origin": origin_str(record.origin),
                    "with_message": record.message.is_some(),
                })),
        )
        .await?;
        Ok(Some(record))
    }

    /// Demandes ouvertes des machines données (celles de l'organisation de la portée seulement),
    /// par machine : la liste et la fiche des appareils de la console.
    pub async fn open_help_requests(
        &self,
        scope: &OrgScope,
        machines: &[MachineId],
    ) -> Result<HashMap<MachineId, HelpRequestRecord>> {
        if machines.is_empty() {
            return Ok(HashMap::new());
        }
        let ids: Vec<Uuid> = machines.iter().map(|m| m.0).collect();
        let rows: Vec<HelpRow> = sqlx::query_as(&format!(
            "SELECT {HELP_COLUMNS} FROM rmm.machine_help_requests \
             WHERE organization_id = $1 AND machine_id = ANY($2) AND closed_at IS NULL"
        ))
        .bind(scope.org_id().as_str())
        .bind(&ids)
        .fetch_all(self.pool())
        .await?;
        rows.into_iter()
            .map(|row| from_row(row).map(|record| (record.machine_id, record)))
            .collect()
    }

    /// Demandes d'aide d'une machine (les plus récentes d'abord, 50 au plus) : historique pour les
    /// tests et le contrôle du cloisonnement.
    pub async fn list_help_requests(
        &self,
        scope: &OrgScope,
        machine: MachineId,
    ) -> Result<Vec<HelpRequestRecord>> {
        let rows: Vec<HelpRow> = sqlx::query_as(&format!(
            "SELECT {HELP_COLUMNS} FROM rmm.machine_help_requests \
             WHERE organization_id = $1 AND machine_id = $2 \
             ORDER BY requested_at DESC, id LIMIT 50"
        ))
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .fetch_all(self.pool())
        .await?;
        rows.into_iter().map(from_row).collect()
    }

    /// Clôt la demande ouverte de la machine (audité, `machine.help_request_close`), par un
    /// technicien (`Operator`) ou par l'ouverture d'une prise en main (`Session`). `NotFound` si
    /// aucune demande n'est ouverte pour cette machine dans l'organisation de la portée.
    pub async fn close_help_request(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        reason: HelpCloseReason,
    ) -> Result<HelpRequestRecord> {
        let mut tx = self.begin_write(scope).await?;
        let row: HelpRow = sqlx::query_as(&format!(
            "UPDATE rmm.machine_help_requests SET closed_at = now(), closed_by = $3, \
             close_reason = $4 \
             WHERE organization_id = $1 AND machine_id = $2 AND closed_at IS NULL \
             RETURNING {HELP_COLUMNS}"
        ))
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .bind(scope.actor().id())
        .bind(reason.as_str())
        .fetch_optional(tx.conn())
        .await?
        .ok_or(Error::NotFound)?;
        let record = from_row(row)?;
        let waited = record
            .closed_at
            .map(|closed| (closed - record.requested_at).whole_seconds());
        tx.commit(
            AuditEvent::new("machine.help_request_close")
                .target("machine", machine)
                .outcome(Outcome::Success)
                .details(json!({
                    "help_request_id": record.id,
                    "reason": reason.as_str(),
                    "waited_secs": waited,
                })),
        )
        .await?;
        Ok(record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_libelles_font_l_aller_retour() {
        for origin in [HelpOrigin::Home, HelpOrigin::SessionEnd, HelpOrigin::Other] {
            assert_eq!(parse_origin(origin_str(origin)).expect("origine"), origin);
        }
        for reason in [
            HelpCloseReason::Operator,
            HelpCloseReason::Session,
            HelpCloseReason::MachineRemoved,
        ] {
            assert_eq!(
                HelpCloseReason::parse(reason.as_str()).expect("motif"),
                reason
            );
        }
        assert!(parse_origin("inconnue").is_err());
    }
}
