//! Pool PostgreSQL et migrations (E2).
//!
//! Les tables du parc vivent dans le schéma `rmm`, à côté du schéma `public` où Better Auth migre les
//! siennes. Le schéma est créé par le service, puis les migrations embarquées dans le binaire
//! (`migrations/`, paires `up`/`down`) sont appliquées au démarrage sous verrou consultatif et
//! journalisées. La table de suivi des migrations est `rmm._sqlx_migrations`.
//!
//! Le pool n'est pas exposé hors du crate : toute lecture ou écriture d'une ressource passe par une
//! fonction qui exige une [`OrgScope`].

use std::collections::HashSet;
use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use sqlx::migrate::Migrator;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{Executor, PgConnection, PgPool, Postgres, Row, Transaction};

use crate::audit::{self, AuditEvent};
use crate::config::DatabaseConfig;
use crate::error::{Error, Result};
use crate::scope::OrgScope;

/// Schéma PostgreSQL des tables du parc.
pub const SCHEMA: &str = "rmm";

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

/// Clé du verrou consultatif qui sérialise création du schéma et migrations entre instances.
const MIGRATION_LOCK_KEY: i64 = 0x726d_6d5f_6d69_6772;

/// Accès à la base. Clonable (le pool est partagé).
#[derive(Clone)]
pub struct Database {
    pool: PgPool,
}

impl fmt::Debug for Database {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Database").finish_non_exhaustive()
    }
}

impl Database {
    /// Ouvre le pool, crée le schéma `rmm` s'il manque et applique les migrations en attente.
    pub async fn connect(config: &DatabaseConfig) -> Result<Self> {
        let options = connect_options(config)?;
        Self::connect_with(config.max_connections(), options).await
    }

    /// [`Database::connect`] avec des options de connexion données (un test y fait passer le pool,
    /// garde compris, par un relais TCP).
    pub(crate) async fn connect_with(
        max_connections: u32,
        options: PgConnectOptions,
    ) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            .acquire_timeout(Duration::from_secs(10))
            .after_release(|conn, _meta| Box::pin(rollback_leaked_transaction(conn)))
            .connect_with(options)
            .await?;
        let db = Self { pool };
        db.migrate().await?;
        Ok(db)
    }

    /// Enveloppe un pool construit par un test (sans le garde de [`Database::connect`]).
    #[cfg(test)]
    pub(crate) fn from_pool(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Applique les migrations en attente (idempotent, sûr entre instances concurrentes).
    pub async fn migrate(&self) -> Result<()> {
        let mut conn = self.pool.acquire().await?;
        lock(&mut conn).await?;
        let result = migrate_locked(&mut conn).await;
        let unlocked = unlock(&mut conn).await;
        result?;
        unlocked
    }

    /// Annule les migrations jusqu'à la version `target` exclue (`0` : toutes). Opération
    /// d'exploitation (retour arrière d'une montée de version), jamais appelée au démarrage.
    pub async fn revert_migrations_to(&self, target: i64) -> Result<()> {
        let mut conn = self.pool.acquire().await?;
        lock(&mut conn).await?;
        tracing::warn!(target, "annulation des migrations");
        let result = MIGRATOR.undo(&mut *conn, target).await.map_err(Error::from);
        let unlocked = unlock(&mut conn).await;
        result?;
        tracing::warn!(target, "migrations annulées");
        unlocked
    }

    /// Versions des migrations embarquées dans le binaire.
    pub fn embedded_migration_versions() -> Vec<i64> {
        let mut versions: Vec<i64> = MIGRATOR
            .iter()
            .filter(|m| !m.migration_type.is_down_migration())
            .map(|m| m.version)
            .collect();
        versions.sort_unstable();
        versions.dedup();
        versions
    }

    /// Tables du schéma `rmm` qui portent une colonne d'organisation (méta-test C3) :
    /// `organization_id`, ou `org_id` pour `org_ai_access`, dont le nom de colonne est fixé par le
    /// contrat avec la console (migration 0015).
    pub async fn organization_scoped_tables(&self) -> Result<Vec<String>> {
        let tables = sqlx::query_scalar(
            "SELECT DISTINCT table_name::text FROM information_schema.columns \
             WHERE table_schema = $1 AND column_name IN ('organization_id', 'org_id') ORDER BY 1",
        )
        .bind(SCHEMA)
        .fetch_all(&self.pool)
        .await?;
        Ok(tables)
    }

    /// Tables du schéma `rmm`, hors suivi des migrations.
    pub async fn schema_tables(&self) -> Result<Vec<String>> {
        let tables = sqlx::query_scalar(
            "SELECT tablename::text FROM pg_catalog.pg_tables \
             WHERE schemaname = $1 AND tablename <> '_sqlx_migrations' ORDER BY 1",
        )
        .bind(SCHEMA)
        .fetch_all(&self.pool)
        .await?;
        Ok(tables)
    }

    /// État du pool pour les métriques : `(ouvertes, inactives, maximum)`.
    pub fn pool_stats(&self) -> (u32, usize, u32) {
        (
            self.pool.size(),
            self.pool.num_idle(),
            self.pool.options().get_max_connections(),
        )
    }

    /// Vérifie que la base répond (sonde de disponibilité, E5).
    pub async fn ping(&self) -> Result<()> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    pub(crate) fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Ouvre une transaction d'écriture : elle ne se valide qu'avec son entrée d'audit.
    pub(crate) async fn begin_write<'s>(&self, scope: &'s OrgScope) -> Result<WriteTx<'s>> {
        Ok(WriteTx {
            tx: self.pool.begin().await?,
            scope,
        })
    }
}

/// Options de connexion : URL de `DATABASE_URL`, `search_path` sur le schéma du parc.
pub(crate) fn connect_options(config: &DatabaseConfig) -> Result<PgConnectOptions> {
    Ok(PgConnectOptions::from_str(config.url().expose())
        .map_err(|_| Error::Invalid("DATABASE_URL illisible".into()))?
        .options([("search_path", SCHEMA)]))
}

/// Garde du pool, appelé à chaque connexion rendue : annule une transaction restée ouverte.
///
/// Avec sqlx 0.8, un `begin()` abandonné (future annulée, par exemple un gestionnaire HTTP dont le
/// client s'est déconnecté) après l'envoi de `BEGIN` mais avant sa réponse ne met aucun `ROLLBACK`
/// en file : sqlx ne compte la transaction qu'à la réception de la réponse. La connexion revenait au
/// pool « idle in transaction », gardait ses verrous, et l'écriture suivante qui la reprenait
/// n'était jamais validée. sqlx ne publie pas l'état de transaction du protocole
/// (`ReadyForQuery`) et son `is_in_transaction()` lit ce compteur : on interroge donc le serveur.
/// `now()` (début de la transaction) et `statement_timestamp()` (début de la commande) sont égaux
/// pour la première commande d'une transaction, donc toujours hors d'un bloc `BEGIN` ; ils
/// diffèrent dans un bloc ouvert par une commande antérieure. Un `ROLLBACK` systématique serait
/// sans effet hors transaction, mais le serveur répondrait par un avertissement à chaque retour.
///
/// Coût : un aller-retour par connexion rendue. En cas d'erreur (transaction en échec, connexion
/// rompue), sqlx ferme la connexion au lieu de la rendre, ce qui termine la transaction.
async fn rollback_leaked_transaction(conn: &mut PgConnection) -> sqlx::Result<bool> {
    // Protocole simple (un seul message, pas de requête préparée) : un aller-retour.
    let row = conn
        .fetch_one("SELECT now() <> statement_timestamp()")
        .await?;
    if row.try_get::<bool, _>(0)? {
        tracing::warn!("connexion rendue au pool en pleine transaction : transaction annulée");
        conn.execute("ROLLBACK").await?;
    }
    Ok(true)
}

async fn lock(conn: &mut PgConnection) -> Result<()> {
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(MIGRATION_LOCK_KEY)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

async fn unlock(conn: &mut PgConnection) -> Result<()> {
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(MIGRATION_LOCK_KEY)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

async fn migrate_locked(conn: &mut PgConnection) -> Result<()> {
    // Sur une installation compose, le schéma est créé par roles.sql et rmm-server n'a pas le droit
    // CREATE sur la base (issue #149) : PostgreSQL vérifie ce droit AVANT `IF NOT EXISTS`, un
    // `CREATE SCHEMA IF NOT EXISTS` serait refusé même schéma présent. Ne le créer que s'il manque
    // (base de développement, tests). Séquence rejouée par deploy/compose/postgres/test-roles.sh.
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_catalog.pg_namespace WHERE nspname = $1)",
    )
    .bind(SCHEMA)
    .fetch_one(&mut *conn)
    .await?;
    if !exists {
        sqlx::query("CREATE SCHEMA IF NOT EXISTS rmm")
            .execute(&mut *conn)
            .await?;
    }
    let applied = applied_versions(conn).await?;
    let pending: Vec<_> = MIGRATOR
        .iter()
        .filter(|m| !m.migration_type.is_down_migration() && !applied.contains(&m.version))
        .collect();
    if pending.is_empty() {
        tracing::info!(
            schema = SCHEMA,
            "schéma à jour, aucune migration à appliquer"
        );
        return Ok(());
    }
    for migration in &pending {
        tracing::info!(
            version = migration.version,
            description = %migration.description,
            "migration à appliquer"
        );
    }
    MIGRATOR.run(&mut *conn).await?;
    for migration in &pending {
        tracing::info!(
            version = migration.version,
            description = %migration.description,
            "migration appliquée"
        );
    }
    Ok(())
}

async fn applied_versions(conn: &mut PgConnection) -> Result<HashSet<i64>> {
    let exists: bool = sqlx::query_scalar("SELECT to_regclass('rmm._sqlx_migrations') IS NOT NULL")
        .fetch_one(&mut *conn)
        .await?;
    if !exists {
        return Ok(HashSet::new());
    }
    let versions: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM rmm._sqlx_migrations WHERE success")
            .fetch_all(&mut *conn)
            .await?;
    Ok(versions.into_iter().collect())
}

/// Transaction d'écriture. Le seul moyen de la valider est [`WriteTx::commit`], qui écrit l'entrée
/// d'audit dans la même transaction (S8) ; abandonnée, elle est annulée.
pub(crate) struct WriteTx<'s> {
    tx: Transaction<'static, Postgres>,
    scope: &'s OrgScope,
}

impl WriteTx<'_> {
    pub(crate) fn conn(&mut self) -> &mut PgConnection {
        &mut self.tx
    }

    /// Entrée d'audit supplémentaire, dans une autre organisation (changement d'organisation).
    pub(crate) async fn audit_also(&mut self, scope: &OrgScope, event: &AuditEvent) -> Result<()> {
        audit::insert(&mut self.tx, scope, event).await
    }

    pub(crate) async fn commit(mut self, event: AuditEvent) -> Result<()> {
        audit::insert(&mut self.tx, self.scope, &event).await?;
        self.tx.commit().await?;
        Ok(())
    }
}
