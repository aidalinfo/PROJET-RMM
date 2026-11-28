//! Inventaire : dernier instantané complet (`jsonb`) **et** colonnes interrogeables (§4.3
//! mécanisme 12) — système sur la machine, logiciels installés dans `machine_software`.

use rmm_protocol::inventory::Inventory;
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::db::Database;
use crate::error::{Error, Result};
use crate::ids::MachineId;
use crate::page::{Page, PageRequest};
use crate::repo::machines::like_escape;
use crate::repo::{agent_key, arch_str, os_family_str};
use crate::scope::OrgScope;

/// Nombre maximal de logiciels retenus par inventaire (garde-fou contre un agent défaillant).
pub const MAX_SOFTWARE_PER_INVENTORY: usize = 5_000;
/// Utilisateurs connectés et adresses retenus sur la machine (résumé affiché par la console).
const MAX_SUMMARY_ITEMS: usize = 32;
/// Longueur maximale d'un nom d'utilisateur retenu, en caractères.
const MAX_USER_CHARS: usize = 256;

/// Utilisateurs connectés du résumé : sans doublon, bornés en nombre et en longueur.
fn logged_on_summary(inventory: &Inventory) -> Vec<String> {
    let mut users: Vec<String> = Vec::new();
    for user in &inventory.logged_on_users {
        let user: String = user.trim().chars().take(MAX_USER_CHARS).collect();
        if !user.is_empty() && !users.contains(&user) && users.len() < MAX_SUMMARY_ITEMS {
            users.push(user);
        }
    }
    users
}

/// Adresses du résumé : hors boucle locale et adresses non spécifiées, sans doublon, bornées.
fn address_summary(inventory: &Inventory) -> Vec<String> {
    let mut addresses: Vec<String> = Vec::new();
    for address in inventory.network.iter().flat_map(|nic| &nic.addresses) {
        if address.is_loopback() || address.is_unspecified() {
            continue;
        }
        let text = address.to_string();
        if !addresses.contains(&text) && addresses.len() < MAX_SUMMARY_ITEMS {
            addresses.push(text);
        }
    }
    addresses
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventorySnapshot {
    pub machine_id: MachineId,
    pub received_at: OffsetDateTime,
    pub inventory: Inventory,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoftwareEntry {
    pub machine_id: MachineId,
    pub name: String,
    pub version: Option<String>,
    pub publisher: Option<String>,
    pub install_date: Option<String>,
}

/// Comparaison du nom dans la recherche par logiciel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoftwareNameMatch {
    /// Nom égal, sans distinction de casse.
    Exact,
    /// Nom qui contient le fragment, sans distinction de casse.
    Contains,
}

/// Réponse à « quels postes ont tel logiciel (en telle version) ».
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoftwareMatch {
    pub machine_id: MachineId,
    pub hostname: String,
    pub name: String,
    pub version: Option<String>,
}

#[derive(sqlx::FromRow)]
struct SoftwareRow {
    machine_id: Uuid,
    name: String,
    version: Option<String>,
    publisher: Option<String>,
    install_date: Option<String>,
}

#[derive(sqlx::FromRow)]
struct MatchRow {
    machine_id: Uuid,
    hostname: String,
    name: String,
    version: Option<String>,
}

impl Database {
    /// Enregistre l'inventaire remonté par l'agent : remplace l'instantané, met à jour les colonnes
    /// de la machine et la liste des logiciels, dans une transaction. Non audité (donnée remontée,
    /// pas action d'un opérateur). Un agent n'écrit que l'inventaire de sa propre machine.
    pub async fn store_inventory(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        inventory: &Inventory,
    ) -> Result<()> {
        if inventory.software.len() > MAX_SOFTWARE_PER_INVENTORY {
            return Err(Error::Invalid(format!(
                "inventaire : plus de {MAX_SOFTWARE_PER_INVENTORY} logiciels"
            )));
        }
        let snapshot = serde_json::to_value(inventory)
            .map_err(|e| Error::Invalid(format!("inventaire non sérialisable : {e}")))?;
        let org = scope.org_id().as_str();
        let mut tx = self.pool().begin().await?;
        let done = sqlx::query(
            "UPDATE rmm.machines SET hostname = $3, domain = $4, os_family = $5, os_name = $6, \
             os_version = $7, os_build = $8, arch = $9, inventory_at = now(), \
             logged_on_users = $11, ip_addresses = $12 \
             WHERE organization_id = $1 AND id = $2 AND deleted_at IS NULL \
             AND ($10::bytea IS NULL OR agent_id = $10)",
        )
        .bind(org)
        .bind(machine.0)
        .bind(&inventory.hostname)
        .bind(inventory.domain.as_deref())
        .bind(os_family_str(inventory.os.family))
        .bind(&inventory.os.name)
        .bind(&inventory.os.version)
        .bind(&inventory.os.build)
        .bind(arch_str(inventory.os.arch))
        .bind(agent_key(scope))
        .bind(logged_on_summary(inventory))
        .bind(address_summary(inventory))
        .execute(&mut *tx)
        .await?;
        if done.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        sqlx::query(
            "INSERT INTO rmm.machine_inventories (machine_id, organization_id, collected_at, snapshot) \
             VALUES ($1, $2, $3, $4) ON CONFLICT (machine_id) DO UPDATE \
             SET collected_at = EXCLUDED.collected_at, snapshot = EXCLUDED.snapshot, \
                 received_at = now()",
        )
        .bind(machine.0)
        .bind(org)
        .bind(inventory.collected_at)
        .bind(&snapshot)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "DELETE FROM rmm.machine_software WHERE organization_id = $1 AND machine_id = $2",
        )
        .bind(org)
        .bind(machine.0)
        .execute(&mut *tx)
        .await?;
        if !inventory.software.is_empty() {
            let names: Vec<&str> = inventory.software.iter().map(|s| s.name.as_str()).collect();
            let versions: Vec<Option<&str>> = inventory
                .software
                .iter()
                .map(|s| s.version.as_deref())
                .collect();
            let publishers: Vec<Option<&str>> = inventory
                .software
                .iter()
                .map(|s| s.publisher.as_deref())
                .collect();
            let dates: Vec<Option<&str>> = inventory
                .software
                .iter()
                .map(|s| s.install_date.as_deref())
                .collect();
            sqlx::query(
                "INSERT INTO rmm.machine_software \
                 (organization_id, machine_id, name, version, publisher, install_date) \
                 SELECT $1, $2, * FROM unnest($3::text[], $4::text[], $5::text[], $6::text[])",
            )
            .bind(org)
            .bind(machine.0)
            .bind(&names)
            .bind(&versions)
            .bind(&publishers)
            .bind(&dates)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Dernier inventaire complet de la machine.
    pub async fn get_inventory(
        &self,
        scope: &OrgScope,
        machine: MachineId,
    ) -> Result<InventorySnapshot> {
        let (received_at, snapshot): (OffsetDateTime, Value) = sqlx::query_as(
            "SELECT received_at, snapshot FROM rmm.machine_inventories \
             WHERE organization_id = $1 AND machine_id = $2",
        )
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .fetch_optional(self.pool())
        .await?
        .ok_or(Error::NotFound)?;
        let inventory = serde_json::from_value(snapshot)
            .map_err(|e| Error::Invalid(format!("inventaire illisible en base : {e}")))?;
        Ok(InventorySnapshot {
            machine_id: machine,
            received_at,
            inventory,
        })
    }

    /// Logiciels installés sur une machine, par nom.
    pub async fn list_machine_software(
        &self,
        scope: &OrgScope,
        machine: MachineId,
        page: PageRequest,
    ) -> Result<Page<SoftwareEntry>> {
        let rows: Vec<SoftwareRow> = sqlx::query_as(
            "SELECT machine_id, name, version, publisher, install_date FROM rmm.machine_software \
             WHERE organization_id = $1 AND machine_id = $2 \
             ORDER BY lower(name), version NULLS FIRST, id LIMIT $3 OFFSET $4",
        )
        .bind(scope.org_id().as_str())
        .bind(machine.0)
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .fetch_all(self.pool())
        .await?;
        Ok(page.into_page(
            rows.into_iter()
                .map(|r| SoftwareEntry {
                    machine_id: MachineId(r.machine_id),
                    name: r.name,
                    version: r.version,
                    publisher: r.publisher,
                    install_date: r.install_date,
                })
                .collect(),
        ))
    }

    /// Postes de l'organisation qui ont le logiciel `name` (nom exact, sans distinction de casse),
    /// en version `version` si elle est donnée.
    pub async fn find_machines_with_software(
        &self,
        scope: &OrgScope,
        name: &str,
        version: Option<&str>,
        page: PageRequest,
    ) -> Result<Page<SoftwareMatch>> {
        self.search_software(scope, name, SoftwareNameMatch::Exact, version, page)
            .await
    }

    /// Machines de l'organisation qui ont un logiciel dont le nom est `name` (sans distinction de
    /// casse) ou le contient ([`SoftwareNameMatch::Contains`]), en version `version` si donnée.
    pub async fn search_software(
        &self,
        scope: &OrgScope,
        name: &str,
        name_match: SoftwareNameMatch,
        version: Option<&str>,
        page: PageRequest,
    ) -> Result<Page<SoftwareMatch>> {
        // Casse abaissée par PostgreSQL (`lower`) des deux côtés, comme avant la recherche partielle.
        let pattern = match name_match {
            SoftwareNameMatch::Exact => like_escape(name),
            SoftwareNameMatch::Contains => format!("%{}%", like_escape(name)),
        };
        let rows: Vec<MatchRow> = sqlx::query_as(
            "SELECT s.machine_id, m.hostname, s.name, s.version \
             FROM rmm.machine_software s \
             JOIN rmm.machines m ON m.organization_id = s.organization_id AND m.id = s.machine_id \
             AND m.deleted_at IS NULL \
             WHERE s.organization_id = $1 AND lower(s.name) LIKE lower($2) ESCAPE '\\' \
             AND ($3::text IS NULL OR s.version = $3) \
             ORDER BY lower(m.hostname), s.machine_id, s.id LIMIT $4 OFFSET $5",
        )
        .bind(scope.org_id().as_str())
        .bind(pattern)
        .bind(version)
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .fetch_all(self.pool())
        .await?;
        Ok(page.into_page(
            rows.into_iter()
                .map(|r| SoftwareMatch {
                    machine_id: MachineId(r.machine_id),
                    hostname: r.hostname,
                    name: r.name,
                    version: r.version,
                })
                .collect(),
        ))
    }
}
