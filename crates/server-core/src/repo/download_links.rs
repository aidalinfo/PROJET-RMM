//! Liens de téléchargement de l'APK Android **sans compte** (lot 13, ADR 0020).
//!
//! Le téléphone n'a ni session de la console ni agent quand il télécharge l'application : la console
//! crée un lien à durée limitée ([`MAX_LINK_VALIDITY`]) pour une version Android publiée et active.
//! Le jeton (`rmm_apk_` + 256 bits aléatoires en base64url) n'est rendu **qu'une fois** ; la base
//! n'en garde que l'empreinte SHA-256. Le lien appartient à l'organisation qui l'a créé : sa
//! création (`agent_release.link`) et chaque téléchargement (`agent_release.download`, canal
//! « lien ») sont journalisés dans son audit. Le catalogue des versions reste celui de l'instance.
//!
//! Un lien sert au plus `max_downloads` fois ([`DEFAULT_MAX_DOWNLOADS`] par défaut,
//! [`MAX_MAX_DOWNLOADS`] au plus) : l'audit des téléchargements est donc borné par lien. Il se
//! révoque ([`Database::revoke_agent_download_link`], audité) et, expiré, il est purgé avec la
//! rétention du journal (#59).

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rmm_protocol::handshake::OsFamily;
use serde_json::json;
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::audit::AuditEvent;
use crate::db::Database;
use crate::error::{Error, Result};
use crate::ids::{AgentDownloadLinkId, AgentReleaseId};
use crate::repo::agent_updates::{AgentRelease, ReleaseKind};
use crate::scope::{OrgId, OrgScope};

const LINK_PREFIX: &str = "rmm_apk_";
/// Durée de validité maximale d'un lien.
pub const MAX_LINK_VALIDITY: Duration = Duration::days(7);
/// Téléchargements permis par un lien, par défaut.
pub const DEFAULT_MAX_DOWNLOADS: u32 = 10;
/// Téléchargements permis par un lien, au plus.
pub const MAX_MAX_DOWNLOADS: u32 = 100;

/// Lien créé (sans son secret).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentDownloadLink {
    pub id: AgentDownloadLinkId,
    pub release_id: AgentReleaseId,
    pub created_by: String,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    /// Téléchargements permis.
    pub max_downloads: u32,
    /// Révocation, si le lien a été révoqué.
    pub revoked_at: Option<OffsetDateTime>,
}

/// Secret d'un lien, rendu une fois. Pas de `Debug` : il ne doit jamais finir dans un journal.
pub struct LinkSecret(String);

impl LinkSecret {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

/// Lien présenté et valable : son organisation et la version qu'il sert.
#[derive(Debug, Clone)]
pub struct ResolvedLink {
    pub id: AgentDownloadLinkId,
    pub org: OrgId,
    pub release: AgentRelease,
}

fn link_hash(secret: &str) -> [u8; 32] {
    Sha256::digest(secret.as_bytes()).into()
}

fn generate_secret() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|_| Error::Invalid("générateur aléatoire du système indisponible".into()))?;
    Ok(format!("{LINK_PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes)))
}

/// Forme d'un secret présenté : préfixe et 43 caractères base64url. Écarte sans requête un chemin
/// manifestement faux.
fn plausible(secret: &str) -> bool {
    secret.strip_prefix(LINK_PREFIX).is_some_and(|rest| {
        rest.len() == 43
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
}

const LINK_COLUMNS: &str =
    "id, release_id, created_by, created_at, expires_at, max_downloads, revoked_at";

#[derive(sqlx::FromRow)]
struct LinkRow {
    id: Uuid,
    release_id: Uuid,
    created_by: String,
    created_at: OffsetDateTime,
    expires_at: OffsetDateTime,
    max_downloads: i32,
    revoked_at: Option<OffsetDateTime>,
}

impl From<LinkRow> for AgentDownloadLink {
    fn from(row: LinkRow) -> Self {
        Self {
            id: AgentDownloadLinkId(row.id),
            release_id: AgentReleaseId(row.release_id),
            created_by: row.created_by,
            created_at: row.created_at,
            expires_at: row.expires_at,
            max_downloads: u32::try_from(row.max_downloads).unwrap_or(0),
            revoked_at: row.revoked_at,
        }
    }
}

#[derive(sqlx::FromRow)]
struct CountedLinkRow {
    #[sqlx(flatten)]
    link: LinkRow,
    download_count: i32,
}

impl Database {
    /// Crée un lien de téléchargement sans compte pour une version **Android** publiée et active
    /// (le binaire, l'APK), valable `valid_for` (de 1 s à [`MAX_LINK_VALIDITY`]) pour au plus
    /// `max_downloads` téléchargements (de 1 à [`MAX_MAX_DOWNLOADS`]). Audité
    /// (`agent_release.link`). `NotFound` si la version n'existe pas ou est retirée ; `Invalid`
    /// si ce n'est pas un APK : les installeurs des autres systèmes restent téléchargés par la
    /// console, avec le jeton de l'utilisateur.
    pub async fn create_agent_download_link(
        &self,
        scope: &OrgScope,
        release: AgentReleaseId,
        valid_for: Duration,
        max_downloads: u32,
    ) -> Result<(AgentDownloadLink, LinkSecret)> {
        if valid_for <= Duration::ZERO || valid_for > MAX_LINK_VALIDITY {
            return Err(Error::Invalid(
                "durée de validité du lien : de 1 s à 7 jours".into(),
            ));
        }
        if !(1..=MAX_MAX_DOWNLOADS).contains(&max_downloads) {
            return Err(Error::Invalid(format!(
                "téléchargements par lien : de 1 à {MAX_MAX_DOWNLOADS}"
            )));
        }
        let target = self.get_active_agent_release(release).await?;
        if target.os_family != OsFamily::Android || target.kind != ReleaseKind::Binary {
            return Err(Error::Invalid(
                "seul l'APK Android se télécharge par un lien sans compte".into(),
            ));
        }
        let secret = generate_secret()?;
        let hash = link_hash(&secret);
        let mut tx = self.begin_write(scope).await?;
        let row: LinkRow = sqlx::query_as(&format!(
            "INSERT INTO rmm.agent_download_links \
             (id, organization_id, release_id, token_hash, created_by, expires_at, max_downloads) \
             SELECT $1, $2, r.id, $4, $5, now() + make_interval(secs => $6), $7 \
             FROM rmm.agent_releases r WHERE r.id = $3 AND r.retired_at IS NULL \
             RETURNING {LINK_COLUMNS}"
        ))
        .bind(AgentDownloadLinkId::new_random().0)
        .bind(scope.org_id().as_str())
        .bind(release.0)
        .bind(&hash[..])
        .bind(scope.actor().id())
        .bind(valid_for.as_seconds_f64())
        .bind(i32::try_from(max_downloads).unwrap_or(i32::MAX))
        .fetch_optional(tx.conn())
        .await?
        .ok_or(Error::NotFound)?;
        let link = AgentDownloadLink::from(row);
        tx.commit(
            AuditEvent::new("agent_release.link")
                .target("agent_release", release)
                .details(json!({
                    "link_id": link.id,
                    "version": target.version,
                    "file_name": target.file_name,
                    "expires_at": link.expires_at.unix_timestamp(),
                    "max_downloads": link.max_downloads,
                })),
        )
        .await?;
        Ok((link, LinkSecret(secret)))
    }

    /// Lien présenté par un téléphone : valable (non expiré, non révoqué, sous son plafond de
    /// téléchargements) et sur une version encore active. Compte le téléchargement. **Sans
    /// portée** : le secret est la seule autorisation ; un secret inconnu, expiré, révoqué, épuisé
    /// ou d'une version retirée est introuvable, sans dire pourquoi.
    pub async fn resolve_agent_download_link(&self, secret: &str) -> Result<ResolvedLink> {
        if !plausible(secret) {
            return Err(Error::NotFound);
        }
        let hash = link_hash(secret);
        let row: Option<(Uuid, String, Uuid)> = sqlx::query_as(
            "UPDATE rmm.agent_download_links l SET download_count = l.download_count + 1 \
             FROM rmm.agent_releases r \
             WHERE l.token_hash = $1 AND l.expires_at > now() \
             AND l.revoked_at IS NULL AND l.download_count < l.max_downloads \
             AND r.id = l.release_id AND r.retired_at IS NULL \
             RETURNING l.id, l.organization_id, l.release_id",
        )
        .bind(&hash[..])
        .fetch_optional(self.pool())
        .await?;
        let (id, org, release) = row.ok_or(Error::NotFound)?;
        let release = self
            .get_active_agent_release(AgentReleaseId(release))
            .await?;
        Ok(ResolvedLink {
            id: AgentDownloadLinkId(id),
            org: OrgId::new(org)?,
            release,
        })
    }

    /// Liens de l'organisation sur une version (les plus récents d'abord) : le décompte des
    /// téléchargements, pour la console et le contrôle du cloisonnement.
    pub async fn list_agent_download_links(
        &self,
        scope: &OrgScope,
        release: AgentReleaseId,
    ) -> Result<Vec<(AgentDownloadLink, u32)>> {
        let rows: Vec<CountedLinkRow> = sqlx::query_as(&format!(
            "SELECT {LINK_COLUMNS}, download_count \
             FROM rmm.agent_download_links WHERE organization_id = $1 AND release_id = $2 \
             ORDER BY created_at DESC, id LIMIT 200"
        ))
        .bind(scope.org_id().as_str())
        .bind(release.0)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| {
                (
                    AgentDownloadLink::from(row.link),
                    u32::try_from(row.download_count).unwrap_or(0),
                )
            })
            .collect())
    }

    /// Révoque un lien de l'organisation : il ne sert plus rien, aussitôt. Audité
    /// (`agent_release.link_revoke`). Révoquer un lien déjà révoqué ne change rien (la première
    /// révocation fait foi). `NotFound` pour un lien d'une autre organisation.
    pub async fn revoke_agent_download_link(
        &self,
        scope: &OrgScope,
        link: AgentDownloadLinkId,
    ) -> Result<AgentDownloadLink> {
        let mut tx = self.begin_write(scope).await?;
        let row: LinkRow = sqlx::query_as(&format!(
            "UPDATE rmm.agent_download_links \
             SET revoked_at = coalesce(revoked_at, now()), revoked_by = coalesce(revoked_by, $3) \
             WHERE organization_id = $1 AND id = $2 RETURNING {LINK_COLUMNS}"
        ))
        .bind(scope.org_id().as_str())
        .bind(link.0)
        .bind(scope.actor().id())
        .fetch_optional(tx.conn())
        .await?
        .ok_or(Error::NotFound)?;
        let link = AgentDownloadLink::from(row);
        tx.commit(
            AuditEvent::new("agent_release.link_revoke")
                .target("agent_release", link.release_id)
                .details(json!({ "link_id": link.id })),
        )
        .await?;
        Ok(link)
    }

    /// Purge des liens expirés depuis plus de `days` jours, toutes organisations (maintenance
    /// système, rétention du journal) : leur création et leurs téléchargements restent dans
    /// l'audit. Rend le nombre de liens supprimés.
    pub async fn purge_agent_download_links_expired_before(&self, days: u32) -> Result<u64> {
        let done = sqlx::query(
            "DELETE FROM rmm.agent_download_links \
             WHERE expires_at < now() - make_interval(days => $1)",
        )
        .bind(i32::try_from(days).unwrap_or(i32::MAX))
        .execute(self.pool())
        .await?;
        Ok(done.rows_affected())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_secret_genere_a_la_forme_attendue() {
        let secret = generate_secret().expect("secret");
        assert!(plausible(&secret), "{secret}");
        assert_ne!(secret, generate_secret().expect("secret"));
        assert!(!plausible("rmm_enr_abc"));
        assert!(!plausible(&format!("{LINK_PREFIX}{}", "a".repeat(42))));
        assert!(!plausible(&format!("{LINK_PREFIX}{}/", "a".repeat(42))));
    }
}
