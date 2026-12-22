//! Jetons d'enrôlement de groupe (S5, S11, annexe C.2) et enrôlement d'un agent.
//!
//! Le jeton en clair (`rmm_enr_` + 256 bits aléatoires en base64url) n'est rendu **qu'une fois**, à la
//! création ; la base n'en garde que l'empreinte SHA-256. Un secret de 256 bits n'a pas besoin de sel
//! ni de dérivation lente : on ne peut pas l'énumérer.

use std::net::IpAddr;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rmm_protocol::handshake::AgentInfo;
use rmm_protocol::ids::AgentId;
use serde_json::json;
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::audit::{AuditEvent, Outcome};
use crate::db::Database;
use crate::error::{Error, Result};
use crate::ids::{EnrollmentTokenId, GroupId, MachineId};
use crate::page::{Page, PageRequest};
use crate::repo::machines::{MACHINE_COLUMNS, Machine, MachineRow};
use crate::repo::{arch_str, clean_name, os_family_str};
use crate::scope::{OrgId, OrgScope};

const TOKEN_PREFIX: &str = "rmm_enr_";
/// Durée de validité maximale d'un jeton.
pub const MAX_TOKEN_VALIDITY: Duration = Duration::days(30);
/// Nombre d'usages maximal d'un jeton.
pub const MAX_TOKEN_USES: u32 = 10_000;

/// Jeton d'enrôlement, sans son secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrollmentToken {
    pub id: EnrollmentTokenId,
    pub group_id: GroupId,
    pub label: String,
    pub created_by: String,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    pub max_uses: u32,
    pub use_count: u32,
    pub revoked_at: Option<OffsetDateTime>,
}

/// Secret d'un jeton, rendu une seule fois. `Debug` ne l'affiche pas.
#[derive(Clone, PartialEq, Eq)]
pub struct TokenSecret(String);

impl TokenSecret {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for TokenSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TokenSecret([secret masqué])")
    }
}

/// Demande de création d'un jeton.
#[derive(Debug, Clone)]
pub struct NewEnrollmentToken {
    pub group_id: GroupId,
    pub label: String,
    pub valid_for: Duration,
    pub max_uses: u32,
}

#[derive(sqlx::FromRow)]
struct TokenRow {
    id: Uuid,
    group_id: Uuid,
    label: String,
    created_by: String,
    created_at: OffsetDateTime,
    expires_at: OffsetDateTime,
    max_uses: i32,
    use_count: i32,
    revoked_at: Option<OffsetDateTime>,
}

impl From<TokenRow> for EnrollmentToken {
    fn from(row: TokenRow) -> Self {
        Self {
            id: EnrollmentTokenId(row.id),
            group_id: GroupId(row.group_id),
            label: row.label,
            created_by: row.created_by,
            created_at: row.created_at,
            expires_at: row.expires_at,
            max_uses: u32::try_from(row.max_uses).unwrap_or(0),
            use_count: u32::try_from(row.use_count).unwrap_or(u32::MAX),
            revoked_at: row.revoked_at,
        }
    }
}

const TOKEN_COLUMNS: &str =
    "id, group_id, label, created_by, created_at, expires_at, max_uses, use_count, revoked_at";

fn token_hash(secret: &str) -> Vec<u8> {
    Sha256::digest(secret.as_bytes()).to_vec()
}

fn generate_secret() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|_| Error::Invalid("générateur aléatoire du système indisponible".into()))?;
    Ok(format!("{TOKEN_PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes)))
}

/// Agent enrôlé : sa portée (acteur = l'agent) et sa machine.
#[derive(Debug, Clone)]
pub struct AgentSession {
    pub scope: OrgScope,
    pub machine: Machine,
}

/// Ce que la base sait d'une identité d'agent, pour la passerelle : elle doit distinguer un agent
/// inconnu (refus d'enrôlement) d'une machine désactivée (refus d'agent désactivé, audité dans son
/// organisation).
#[derive(Debug, Clone)]
pub enum AgentLookup {
    /// Machine enrôlée et active.
    Active(AgentSession),
    /// Machine enrôlée mais désactivée : la portée sert à auditer le refus, jamais à servir l'agent.
    Disabled(AgentSession),
    /// Aucune machine n'a cette identité.
    Unknown,
}

impl Database {
    /// Crée un jeton et rend son secret, une seule fois.
    pub async fn create_enrollment_token(
        &self,
        scope: &OrgScope,
        request: NewEnrollmentToken,
    ) -> Result<(EnrollmentToken, TokenSecret)> {
        let label = clean_name("libellé du jeton", &request.label)?;
        if request.valid_for <= Duration::ZERO || request.valid_for > MAX_TOKEN_VALIDITY {
            return Err(Error::Invalid(
                "durée de validité : de 1 s à 30 jours".into(),
            ));
        }
        if request.max_uses == 0 || request.max_uses > MAX_TOKEN_USES {
            return Err(Error::Invalid(format!(
                "nombre d'usages : de 1 à {MAX_TOKEN_USES}"
            )));
        }
        let secret = generate_secret()?;
        let mut tx = self.begin_write(scope).await?;
        let row: TokenRow = sqlx::query_as(&format!(
            "INSERT INTO rmm.enrollment_tokens \
             (id, organization_id, group_id, token_hash, label, created_by, expires_at, max_uses) \
             SELECT $1, $2, $3, $4, $5, $6, now() + make_interval(secs => $7), $8 \
             WHERE EXISTS (SELECT 1 FROM rmm.machine_groups g \
                           WHERE g.organization_id = $2 AND g.id = $3) \
             RETURNING {TOKEN_COLUMNS}"
        ))
        .bind(EnrollmentTokenId::new_random().0)
        .bind(scope.org_id().as_str())
        .bind(request.group_id.0)
        .bind(token_hash(&secret))
        .bind(&label)
        .bind(scope.actor().id())
        .bind(request.valid_for.as_seconds_f64())
        .bind(i32::try_from(request.max_uses).unwrap_or(i32::MAX))
        .fetch_optional(tx.conn())
        .await?
        .ok_or(Error::NotFound)?;
        let token = EnrollmentToken::from(row);
        tx.commit(
            AuditEvent::new("enrollment_token.create")
                .target("enrollment_token", token.id)
                .details(json!({
                    "group_id": token.group_id,
                    "label": token.label,
                    "max_uses": token.max_uses,
                    "expires_at": token.expires_at.unix_timestamp(),
                })),
        )
        .await?;
        Ok((token, TokenSecret(secret)))
    }

    pub async fn get_enrollment_token(
        &self,
        scope: &OrgScope,
        id: EnrollmentTokenId,
    ) -> Result<EnrollmentToken> {
        let row: TokenRow = sqlx::query_as(&format!(
            "SELECT {TOKEN_COLUMNS} FROM rmm.enrollment_tokens WHERE organization_id = $1 AND id = $2"
        ))
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .fetch_optional(self.pool())
        .await?
        .ok_or(Error::NotFound)?;
        Ok(row.into())
    }

    pub async fn list_enrollment_tokens(
        &self,
        scope: &OrgScope,
        page: PageRequest,
    ) -> Result<Page<EnrollmentToken>> {
        let rows: Vec<TokenRow> = sqlx::query_as(&format!(
            "SELECT {TOKEN_COLUMNS} FROM rmm.enrollment_tokens WHERE organization_id = $1 \
             ORDER BY created_at DESC, id LIMIT $2 OFFSET $3"
        ))
        .bind(scope.org_id().as_str())
        .bind(page.sql_limit())
        .bind(page.sql_offset())
        .fetch_all(self.pool())
        .await?;
        Ok(page.into_page(rows.into_iter().map(EnrollmentToken::from).collect()))
    }

    /// Révoque un jeton : il est refusé dès maintenant (S5).
    pub async fn revoke_enrollment_token(
        &self,
        scope: &OrgScope,
        id: EnrollmentTokenId,
    ) -> Result<()> {
        let mut tx = self.begin_write(scope).await?;
        let done = sqlx::query(
            "UPDATE rmm.enrollment_tokens SET revoked_at = coalesce(revoked_at, now()) \
             WHERE organization_id = $1 AND id = $2",
        )
        .bind(scope.org_id().as_str())
        .bind(id.0)
        .execute(tx.conn())
        .await?;
        if done.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        tx.commit(AuditEvent::new("enrollment_token.revoke").target("enrollment_token", id))
            .await
    }

    pub async fn delete_enrollment_token(
        &self,
        scope: &OrgScope,
        id: EnrollmentTokenId,
    ) -> Result<()> {
        let mut tx = self.begin_write(scope).await?;
        let done =
            sqlx::query("DELETE FROM rmm.enrollment_tokens WHERE organization_id = $1 AND id = $2")
                .bind(scope.org_id().as_str())
                .bind(id.0)
                .execute(tx.conn())
                .await?;
        if done.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        tx.commit(AuditEvent::new("enrollment_token.delete").target("enrollment_token", id))
            .await
    }

    /// Enrôle un agent au premier démarrage (annexe C.2, étape 6) : consomme un usage du jeton et
    /// crée la machine dans le groupe du jeton, **atomiquement**. Point d'entrée sans portée : le
    /// secret du jeton désigne l'organisation.
    ///
    /// La consommation est une seule instruction conditionnelle (`use_count < max_uses`, non expiré,
    /// non révoqué) : deux agents concurrents ne peuvent pas dépasser le nombre d'usages. Si la
    /// création de la machine échoue (agent déjà enrôlé), l'usage n'est pas consommé.
    pub async fn enroll_agent(
        &self,
        token: &str,
        public_key: &[u8; 32],
        info: &AgentInfo,
    ) -> Result<AgentSession> {
        self.enroll_agent_from(token, public_key, info, None).await
    }

    /// Comme [`Database::enroll_agent`], avec l'IP source de l'agent : elle est écrite dans l'entrée
    /// d'audit de l'enrôlement et portée par la portée rendue. Un refus pour un jeton **connu**
    /// (expiré, révoqué, épuisé) est audité, refusé, dans l'organisation du jeton ; un jeton inconnu
    /// ne désigne aucune organisation : la passerelle le journalise seulement.
    pub async fn enroll_agent_from(
        &self,
        token: &str,
        public_key: &[u8; 32],
        info: &AgentInfo,
        source_ip: Option<IpAddr>,
    ) -> Result<AgentSession> {
        let agent_id = AgentId::from_public_key(public_key);
        let mut tx = self.pool().begin().await?;
        let consumed: Option<(Uuid, String, Uuid)> = sqlx::query_as(
            "UPDATE rmm.enrollment_tokens SET use_count = use_count + 1 \
             WHERE token_hash = $1 AND revoked_at IS NULL AND expires_at > now() \
             AND use_count < max_uses \
             RETURNING id, organization_id, group_id",
        )
        .bind(token_hash(token))
        .fetch_optional(&mut *tx)
        .await?;
        let Some((token_id, org, group)) = consumed else {
            tx.rollback().await?;
            self.audit_refused_enrollment(token, agent_id, info, source_ip)
                .await;
            return Err(Error::EnrollmentRefused);
        };
        let mut scope = OrgScope::for_agent(OrgId::new(org)?, agent_id);
        if let Some(ip) = source_ip {
            scope = scope.with_source_ip(ip);
        }
        let row: MachineRow = sqlx::query_as(&format!(
            "INSERT INTO rmm.machines \
             (id, organization_id, group_id, agent_id, public_key, hostname, os_family, os_version, \
              arch, agent_version) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING {MACHINE_COLUMNS}"
        ))
        .bind(MachineId::new_random().0)
        .bind(scope.org_id().as_str())
        .bind(group)
        .bind(agent_id.as_bytes().as_slice())
        .bind(public_key.as_slice())
        .bind(&info.hostname)
        .bind(os_family_str(info.os))
        .bind(&info.os_version)
        .bind(arch_str(info.arch))
        .bind(&info.agent_version)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| match Error::from(e) {
            Error::Conflict(_) => Error::Conflict("agent déjà enrôlé"),
            other => other,
        })?;
        let machine = Machine::try_from(row)?;
        crate::audit::insert(
            &mut tx,
            &scope,
            &AuditEvent::new("machine.enroll")
                .target("machine", machine.id)
                .details(json!({
                    "enrollment_token": EnrollmentTokenId(token_id),
                    "group_id": machine.group_id,
                    "hostname": machine.hostname,
                })),
        )
        .await?;
        tx.commit().await?;
        Ok(AgentSession { scope, machine })
    }

    /// Audite un enrôlement refusé quand le jeton existe (expiré, révoqué ou épuisé), dans
    /// l'organisation du jeton. Best effort : un échec d'audit est journalisé, le refus reste.
    async fn audit_refused_enrollment(
        &self,
        token: &str,
        agent_id: AgentId,
        info: &AgentInfo,
        source_ip: Option<IpAddr>,
    ) {
        let found: Result<Option<(Uuid, String, String)>> = sqlx::query_as(
            "SELECT id, organization_id, CASE \
               WHEN revoked_at IS NOT NULL THEN 'revoked' \
               WHEN expires_at <= now() THEN 'expired' \
               WHEN use_count >= max_uses THEN 'exhausted' \
               ELSE 'refused' END \
             FROM rmm.enrollment_tokens WHERE token_hash = $1",
        )
        .bind(token_hash(token))
        .fetch_optional(self.pool())
        .await
        .map_err(Error::from);
        let (token_id, org, reason) = match found {
            Ok(Some(found)) => found,
            Ok(None) => return,
            Err(error) => {
                tracing::warn!(%error, "audit d'un enrôlement refusé impossible");
                return;
            }
        };
        let scope = match OrgId::new(org) {
            Ok(org) => OrgScope::for_agent(org, agent_id),
            Err(error) => {
                tracing::warn!(%error, "audit d'un enrôlement refusé impossible");
                return;
            }
        };
        let scope = match source_ip {
            Some(ip) => scope.with_source_ip(ip),
            None => scope,
        };
        let event = AuditEvent::new("machine.enroll")
            .target("enrollment_token", EnrollmentTokenId(token_id))
            .outcome(Outcome::Denied)
            .details(json!({ "reason": reason, "hostname": info.hostname }));
        if let Err(error) = self.record_audit(&scope, event).await {
            tracing::warn!(%error, "audit d'un enrôlement refusé impossible");
        }
    }

    /// Identifie un agent déjà enrôlé par l'empreinte de sa clé (vérifiée par la poignée de main).
    /// Point d'entrée sans portée : l'identité cryptographique désigne l'organisation. Une machine
    /// désactivée est refusée.
    pub async fn authenticate_agent(&self, agent_id: AgentId) -> Result<AgentSession> {
        match self.lookup_agent(agent_id).await? {
            AgentLookup::Active(session) => Ok(session),
            AgentLookup::Disabled(_) | AgentLookup::Unknown => Err(Error::AgentRefused),
        }
    }

    /// Cherche la machine d'une identité d'agent (vérifiée par la poignée de main), en distinguant
    /// machine active, machine désactivée et agent inconnu. Une machine retirée du parc (ADR 0012)
    /// est ignorée : son agent est inconnu, et ne revient qu'en se réenrôlant par un jeton. Point
    /// d'entrée sans portée, comme [`Database::authenticate_agent`].
    pub async fn lookup_agent(&self, agent_id: AgentId) -> Result<AgentLookup> {
        let found: Option<(String, MachineRow)> = sqlx::query_as::<_, MachineRowWithOrg>(&format!(
            "SELECT organization_id, {MACHINE_COLUMNS} FROM rmm.machines \
             WHERE agent_id = $1 AND deleted_at IS NULL"
        ))
        .bind(agent_id.as_bytes().as_slice())
        .fetch_optional(self.pool())
        .await?
        .map(|r| (r.organization_id, r.machine));
        let Some((org, row)) = found else {
            return Ok(AgentLookup::Unknown);
        };
        let machine = Machine::try_from(row)?;
        let session = AgentSession {
            scope: OrgScope::for_agent(OrgId::new(org)?, agent_id),
            machine,
        };
        if session.machine.disabled_at.is_some() {
            Ok(AgentLookup::Disabled(session))
        } else {
            Ok(AgentLookup::Active(session))
        }
    }
}

#[derive(sqlx::FromRow)]
struct MachineRowWithOrg {
    organization_id: String,
    #[sqlx(flatten)]
    machine: MachineRow,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_secret_de_jeton_est_long_aleatoire_et_prefixe() {
        let a = generate_secret().expect("secret");
        let b = generate_secret().expect("secret");
        assert_ne!(a, b);
        assert!(a.starts_with(TOKEN_PREFIX));
        assert_eq!(a.len(), TOKEN_PREFIX.len() + 43);
        // Les installeurs des agents refusent tout jeton d'une autre forme (issue #336).
        assert!(rmm_protocol::enrollment::is_enrollment_token(&a));
        assert_eq!(token_hash(&a).len(), 32);
    }

    #[test]
    fn le_secret_ne_s_affiche_pas() {
        let secret = TokenSecret("rmm_enr_abc".into());
        assert!(!format!("{secret:?}").contains("abc"));
    }
}
