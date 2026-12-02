//! Page publique de téléchargement de l'agent Android, **une par organisation** (ADR 0027).
//!
//! Un lien permanent `/d/<identifiant>` que l'organisation donne aux utilisateurs de ses
//! téléphones : il propose l'APK courant de l'instance, protégé ou non par un mot de passe. La page
//! ne sert **que** le fichier APK, par un lien à durée limitée de [`super::download_links`] créé à
//! chaque téléchargement ; jamais un jeton d'enrôlement.
//!
//! - Réglage (activer, régénérer l'identifiant, mot de passe) : portée de l'organisation, capacité
//!   `ManageDownloadPage` vérifiée par la couche API ; chaque changement est audité
//!   (`download_page.update`, `download_page.regenerate`), sans jamais le mot de passe ni son haché.
//! - Identifiant : 192 bits aléatoires en base64url (32 caractères), gardé **en clair** pour être
//!   réaffiché dans la console. Le régénérer tue l'ancien lien aussitôt.
//! - Mot de passe : haché au schéma de Better Auth ([`crate::password`]).
//! - Essais : au plus [`MAX_ATTEMPTS`] par fenêtre de [`ATTEMPT_WINDOW`], **réservés avant** le
//!   calcul scrypt (des requêtes simultanées ne dépassent pas la borne) ; un essai réussi remet le
//!   compte à zéro.
//! - Côté public, une page inconnue, désactivée, ou d'une forme impossible est introuvable, sans dire
//!   pourquoi : aucune énumération des organisations.

use std::cmp::Ordering;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rmm_protocol::handshake::OsFamily;
use serde_json::json;
use time::{Duration, OffsetDateTime};

use crate::audit::AuditEvent;
use crate::db::Database;
use crate::error::{Error, Result};
use crate::password::{Password, hash_password};
use crate::repo::agent_updates::{AgentRelease, ReleaseKind};
use crate::scope::{OrgId, OrgScope};

/// Essais de mot de passe permis par fenêtre.
pub const MAX_ATTEMPTS: i32 = 10;
/// Durée de la fenêtre des essais.
pub const ATTEMPT_WINDOW: Duration = Duration::minutes(15);
/// Longueur d'un identifiant de page (24 octets en base64url sans remplissage).
const SLUG_LEN: usize = 32;

/// Réglage de la page de l'organisation, tel que la console l'affiche.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadPage {
    pub enabled: bool,
    /// Identifiant du lien ; `None` tant que la page n'a jamais été réglée.
    pub slug: Option<String>,
    pub password_set: bool,
    pub updated_at: Option<OffsetDateTime>,
    pub updated_by: Option<String>,
}

/// Haché d'un mot de passe, au schéma de Better Auth. Ne se construit que par [`PasswordHash::of`] :
/// la base ne reçoit jamais un mot de passe en clair.
pub struct PasswordHash(String);

impl PasswordHash {
    /// Hache le mot de passe (calcul coûteux : hors du fil asynchrone).
    pub fn of(password: &Password) -> Result<Self> {
        hash_password(password).map(Self)
    }
}

/// Changement du mot de passe demandé avec un réglage.
pub enum PasswordChange {
    Keep,
    Set(PasswordHash),
    Remove,
}

/// Page présentée par un visiteur : son organisation, et si un mot de passe la protège.
#[derive(Debug, Clone)]
pub struct PublicPage {
    pub org: OrgId,
    pub protected: bool,
}

/// Essai de mot de passe réservé, ou refusé par la limitation.
#[derive(Debug)]
pub enum Attempt {
    /// Essai compté : le haché à vérifier, et le nombre d'essais de la fenêtre (celui-ci compris).
    Reserved {
        org: OrgId,
        hash: String,
        attempts: i32,
    },
    /// Essais épuisés : réessayer dans tant de secondes.
    Locked { retry_after_secs: u64 },
}

fn generate_slug() -> Result<String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes)
        .map_err(|_| Error::Invalid("générateur aléatoire du système indisponible".into()))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// Forme d'un identifiant présenté : écarte sans requête un chemin manifestement faux.
pub fn plausible_slug(slug: &str) -> bool {
    slug.len() == SLUG_LEN
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

type PageRow = (bool, String, bool, OffsetDateTime, String);

fn from_row(row: Option<PageRow>) -> DownloadPage {
    match row {
        Some((enabled, slug, password_set, updated_at, updated_by)) => DownloadPage {
            enabled,
            slug: Some(slug),
            password_set,
            updated_at: Some(updated_at),
            updated_by: Some(updated_by),
        },
        None => DownloadPage {
            enabled: false,
            slug: None,
            password_set: false,
            updated_at: None,
            updated_by: None,
        },
    }
}

const PAGE_COLUMNS: &str = "enabled, slug, password_hash IS NOT NULL, updated_at, updated_by";

/// Ordre des versions de l'agent : `X.Y.Z` numérique, une préversion (`-…`) avant la version
/// finale, les métadonnées (`+…`) ignorées. Même règle que la console (`compareVersions`) ; une
/// version d'une autre forme passe après les versions lisibles.
fn compare_versions(a: &str, b: &str) -> Ordering {
    fn parse(value: &str) -> Option<([u64; 3], Option<&str>)> {
        let value = value.split('+').next().unwrap_or(value);
        let (core, pre) = match value.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (value, None),
        };
        let mut parts = core.split('.');
        let mut numbers = [0u64; 3];
        for slot in &mut numbers {
            *slot = parts.next()?.parse().ok()?;
        }
        parts.next().is_none().then_some((numbers, pre))
    }
    match (parse(a), parse(b)) {
        (Some((ca, pa)), Some((cb, pb))) => ca.cmp(&cb).then_with(|| match (pa, pb) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(pa), Some(pb)) => {
                let mut xa = pa.split('.');
                let mut xb = pb.split('.');
                loop {
                    match (xa.next(), xb.next()) {
                        (None, None) => return Ordering::Equal,
                        (None, Some(_)) => return Ordering::Less,
                        (Some(_), None) => return Ordering::Greater,
                        (Some(u), Some(v)) => {
                            let order = match (u.parse::<u64>(), v.parse::<u64>()) {
                                (Ok(nu), Ok(nv)) => nu.cmp(&nv),
                                (Ok(_), Err(_)) => Ordering::Less,
                                (Err(_), Ok(_)) => Ordering::Greater,
                                (Err(_), Err(_)) => u.cmp(v),
                            };
                            if order != Ordering::Equal {
                                return order;
                            }
                        }
                    }
                }
            }
        }),
        (Some(_), None) => Ordering::Greater,
        (None, Some(_)) => Ordering::Less,
        (None, None) => a.cmp(b),
    }
}

/// APK courant parmi les versions publiées : la plus haute version Android active (binaire).
pub fn latest_android_apk(releases: Vec<AgentRelease>) -> Option<AgentRelease> {
    releases
        .into_iter()
        .filter(|r| {
            r.retired_at.is_none()
                && r.os_family == OsFamily::Android
                && r.kind == ReleaseKind::Binary
        })
        .max_by(|a, b| compare_versions(&a.version, &b.version))
}

impl Database {
    /// Réglage de la page de l'organisation (désactivée, sans identifiant, s'il n'y en a pas).
    pub async fn download_page(&self, scope: &OrgScope) -> Result<DownloadPage> {
        let row: Option<PageRow> = sqlx::query_as(&format!(
            "SELECT {PAGE_COLUMNS} FROM rmm.agent_download_pages WHERE organization_id = $1"
        ))
        .bind(scope.org_id().as_str())
        .fetch_optional(self.pool())
        .await?;
        Ok(from_row(row))
    }

    /// Active ou désactive la page, et change ou non son mot de passe (audité
    /// `download_page.update`, valeurs précédentes comprises, jamais le mot de passe). La première
    /// fois, l'identifiant du lien est tiré au sort. Changer le mot de passe remet les essais à zéro.
    pub async fn update_download_page(
        &self,
        scope: &OrgScope,
        enabled: bool,
        password: PasswordChange,
    ) -> Result<DownloadPage> {
        let mut tx = self.begin_write(scope).await?;
        let previous: Option<(bool, bool)> = sqlx::query_as(
            "SELECT enabled, password_hash IS NOT NULL FROM rmm.agent_download_pages \
             WHERE organization_id = $1 FOR UPDATE",
        )
        .bind(scope.org_id().as_str())
        .fetch_optional(tx.conn())
        .await?;
        let (change, hash): (&str, Option<String>) = match password {
            PasswordChange::Keep => ("unchanged", None),
            PasswordChange::Set(PasswordHash(hash)) => ("set", Some(hash)),
            PasswordChange::Remove => ("removed", None),
        };
        let row: PageRow = sqlx::query_as(&format!(
            "INSERT INTO rmm.agent_download_pages \
             (organization_id, slug, enabled, password_hash, updated_by) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (organization_id) DO UPDATE SET \
               enabled = EXCLUDED.enabled, \
               password_hash = CASE $6::text WHEN 'unchanged' THEN agent_download_pages.password_hash \
                                       ELSE EXCLUDED.password_hash END, \
               attempts = CASE $6::text WHEN 'unchanged' THEN agent_download_pages.attempts ELSE 0 END, \
               updated_at = now(), updated_by = EXCLUDED.updated_by \
             RETURNING {PAGE_COLUMNS}"
        ))
        .bind(scope.org_id().as_str())
        .bind(generate_slug()?)
        .bind(enabled)
        .bind(hash)
        .bind(scope.actor().id())
        .bind(change)
        .fetch_one(tx.conn())
        .await?;
        let page = from_row(Some(row));
        let (was_enabled, had_password) = previous.unwrap_or((false, false));
        tx.commit(AuditEvent::new("download_page.update").details(json!({
            "enabled": { "from": was_enabled, "to": page.enabled },
            "password": change,
            "password_set": { "from": had_password, "to": page.password_set },
        })))
        .await?;
        Ok(page)
    }

    /// Tire au sort un nouvel identifiant : l'ancien lien ne mène plus nulle part, aussitôt (audité
    /// `download_page.regenerate`). La page garde son état et son mot de passe ; les essais
    /// repartent de zéro. Sans réglage préalable, crée la page désactivée.
    pub async fn regenerate_download_page(&self, scope: &OrgScope) -> Result<DownloadPage> {
        let mut tx = self.begin_write(scope).await?;
        let row: PageRow = sqlx::query_as(&format!(
            "INSERT INTO rmm.agent_download_pages (organization_id, slug, updated_by) \
             VALUES ($1, $2, $3) \
             ON CONFLICT (organization_id) DO UPDATE SET \
               slug = EXCLUDED.slug, attempts = 0, updated_at = now(), \
               updated_by = EXCLUDED.updated_by \
             RETURNING {PAGE_COLUMNS}"
        ))
        .bind(scope.org_id().as_str())
        .bind(generate_slug()?)
        .bind(scope.actor().id())
        .fetch_one(tx.conn())
        .await?;
        let page = from_row(Some(row));
        tx.commit(
            AuditEvent::new("download_page.regenerate").details(json!({ "enabled": page.enabled })),
        )
        .await?;
        Ok(page)
    }

    /// Page **active** présentée par un visiteur. **Sans portée** : l'identifiant est la seule clé ;
    /// inconnue, désactivée ou de forme impossible, elle est introuvable sans dire pourquoi.
    pub async fn find_public_download_page(&self, slug: &str) -> Result<PublicPage> {
        if !plausible_slug(slug) {
            return Err(Error::NotFound);
        }
        let row: Option<(String, bool)> = sqlx::query_as(
            "SELECT organization_id, password_hash IS NOT NULL FROM rmm.agent_download_pages \
             WHERE slug = $1 AND enabled",
        )
        .bind(slug)
        .fetch_optional(self.pool())
        .await?;
        let (org, protected) = row.ok_or(Error::NotFound)?;
        Ok(PublicPage {
            org: OrgId::new(org)?,
            protected,
        })
    }

    /// Réserve un essai de mot de passe sur une page active protégée, **avant** de le vérifier :
    /// au-delà de [`MAX_ATTEMPTS`] dans la fenêtre, [`Attempt::Locked`]. `NotFound` si la page n'est
    /// pas (ou plus) active et protégée.
    pub async fn reserve_download_page_attempt(&self, slug: &str) -> Result<Attempt> {
        if !plausible_slug(slug) {
            return Err(Error::NotFound);
        }
        let window = ATTEMPT_WINDOW.as_seconds_f64();
        let reserved: Option<(String, String, i32)> = sqlx::query_as(
            "UPDATE rmm.agent_download_pages SET \
               attempts = CASE WHEN attempts_window_start <= now() - make_interval(secs => $2) \
                               THEN 1 ELSE attempts + 1 END, \
               attempts_window_start = CASE \
                 WHEN attempts_window_start <= now() - make_interval(secs => $2) THEN now() \
                 ELSE attempts_window_start END \
             WHERE slug = $1 AND enabled AND password_hash IS NOT NULL \
               AND (attempts_window_start <= now() - make_interval(secs => $2) OR attempts < $3) \
             RETURNING organization_id, password_hash, attempts",
        )
        .bind(slug)
        .bind(window)
        .bind(MAX_ATTEMPTS)
        .fetch_optional(self.pool())
        .await?;
        if let Some((org, hash, attempts)) = reserved {
            return Ok(Attempt::Reserved {
                org: OrgId::new(org)?,
                hash,
                attempts,
            });
        }
        let locked: Option<(i64,)> = sqlx::query_as(
            "SELECT GREATEST(1, ceil(extract(epoch FROM \
               attempts_window_start + make_interval(secs => $2) - now())))::int8 \
             FROM rmm.agent_download_pages \
             WHERE slug = $1 AND enabled AND password_hash IS NOT NULL",
        )
        .bind(slug)
        .bind(window)
        .fetch_optional(self.pool())
        .await?;
        let (secs,) = locked.ok_or(Error::NotFound)?;
        Ok(Attempt::Locked {
            retry_after_secs: u64::try_from(secs).unwrap_or(1),
        })
    }

    /// Essai réussi : les essais de la page repartent de zéro.
    pub async fn reset_download_page_attempts(&self, slug: &str) -> Result<()> {
        sqlx::query("UPDATE rmm.agent_download_pages SET attempts = 0 WHERE slug = $1")
            .bind(slug)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// APK courant de l'instance (catalogue commun : pas de filtre d'organisation), ou `None`.
    pub async fn latest_android_release(&self) -> Result<Option<AgentRelease>> {
        Ok(latest_android_apk(self.list_agent_releases(false).await?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_identifiant_genere_a_la_forme_attendue() {
        let slug = generate_slug().expect("identifiant");
        assert!(plausible_slug(&slug), "{slug}");
        assert_ne!(slug, generate_slug().expect("identifiant"));
        assert!(!plausible_slug(&"a".repeat(31)));
        assert!(!plausible_slug(&format!("{}/", "a".repeat(31))));
        assert!(!plausible_slug(&format!("{}.", "a".repeat(31))));
    }

    #[test]
    fn les_versions_se_comparent_comme_dans_la_console() {
        use Ordering::*;
        assert_eq!(compare_versions("0.10.0", "0.9.9"), Greater);
        assert_eq!(compare_versions("1.0.0", "1.0.0-rc.1"), Greater);
        assert_eq!(compare_versions("1.0.0-rc.2", "1.0.0-rc.10"), Less);
        assert_eq!(compare_versions("1.0.0-alpha", "1.0.0-1"), Greater);
        assert_eq!(compare_versions("1.0.0+abc", "1.0.0"), Equal);
        assert_eq!(compare_versions("1.0.0", "n'importe"), Greater);
        assert_eq!(compare_versions("1.0", "0.0.1"), Less);
    }
}
