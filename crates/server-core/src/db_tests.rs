//! Tests base de données qui ont besoin du pool (interne au crate). Exécutés dans le job `rust-db`
//! (`cargo test -p rmm-server-core -- --ignored`) ; voir `tests/common/mod.rs`.

use std::future::Future;
use std::net::SocketAddr;
use std::pin::pin;
use std::task::{Context, Poll, Waker};
use std::time::Instant;

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{Connection, PgConnection, PgPool};
use time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use uuid::Uuid;

use crate::repo::enrollment::NewEnrollmentToken;
use crate::repo::groups::ConsentMode;
use crate::{AuditEvent, Database, DatabaseConfig, OrgId, OrgRole, OrgScope, PageRequest, UserId};

fn database_url() -> String {
    std::env::var("DATABASE_URL").expect(
        "DATABASE_URL absent : ces tests tournent dans le job rust-db (services: [postgres])",
    )
}

async fn database() -> Database {
    database_with(3).await
}

async fn database_with(max_connections: u32) -> Database {
    let config = DatabaseConfig::new(database_url(), max_connections).expect("DATABASE_URL valide");
    Database::connect(&config)
        .await
        .expect("connexion et migrations")
}

/// Pool d'une seule connexion, sans le garde de [`Database::connect`] : le pool par défaut de sqlx.
async fn unguarded_database() -> Database {
    // Schéma et migrations, par le chemin normal.
    database_with(1).await;
    let config = DatabaseConfig::new(database_url(), 1).expect("DATABASE_URL valide");
    let options = crate::db::connect_options(&config).expect("options");
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .expect("pool sans garde");
    Database::from_pool(pool)
}

/// La purge de rétention est globale (toutes organisations et journal de l'instance) : les tests qui
/// insèrent une entrée ancienne puis purgent la prennent, sinon la purge d'un test voisin, lancé en
/// parallèle, supprime l'entrée de l'autre avant sa propre purge (qui n'a alors plus rien à compter).
static PURGE: std::sync::LazyLock<tokio::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| tokio::sync::Mutex::new(()));

fn owner() -> OrgScope {
    OrgScope::from_verified_claims(
        OrgId::new(format!("org_{}", Uuid::new_v4().simple())).expect("org"),
        UserId::new("user_test").expect("user"),
        OrgRole::Owner,
    )
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_journal_d_audit_ne_se_modifie_pas() {
    let db = database().await;
    let scope = owner();
    db.record_audit(&scope, AuditEvent::new("test.append_only"))
        .await
        .expect("audit");
    let refused =
        sqlx::query("UPDATE rmm.audit_log SET action = 'falsifié' WHERE organization_id = $1")
            .bind(scope.org_id().as_str())
            .execute(db.pool())
            .await;
    assert!(
        refused.is_err(),
        "la modification d'une entrée doit échouer"
    );
    let entries = db
        .list_audit(&scope, PageRequest::default())
        .await
        .expect("audit");
    assert_eq!(entries.items[0].action, "test.append_only");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_purge_respecte_la_retention() {
    let db = database().await;
    let scope = owner();
    db.record_audit(&scope, AuditEvent::new("test.recent"))
        .await
        .expect("audit");
    let _purge = PURGE.lock().await;
    sqlx::query(
        "INSERT INTO rmm.audit_log (organization_id, occurred_at, actor_kind, actor_id, action, outcome) \
         VALUES ($1, now() - interval '400 days', 'system', 'system:test', 'test.ancien', 'success')",
    )
    .bind(scope.org_id().as_str())
    .execute(db.pool())
    .await
    .expect("entrée ancienne");
    let deleted = db.purge_audit_older_than(365).await.expect("purge");
    assert!(deleted >= 1);
    let entries = db
        .list_audit(&scope, PageRequest::default())
        .await
        .expect("audit");
    let actions: Vec<&str> = entries.items.iter().map(|e| e.action.as_str()).collect();
    assert_eq!(actions, vec!["test.recent"]);
}

/// ADR 0011 : une action de compte (sans organisation) est journalisée dans le journal de
/// l'instance, lu seulement par l'administrateur de l'instance ; aucune organisation ne la voit,
/// le journal est en ajout seul et la purge de rétention le couvre.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_action_de_compte_va_au_journal_de_l_instance_et_dans_aucune_organisation() {
    use crate::{Actor, AuditFilter, GlobalRole, InstanceAuditor, Outcome};

    let db = database().await;
    let user = format!("user_{}", Uuid::new_v4().simple());
    let actor = Actor::User(UserId::new(user.clone()).expect("user"));
    db.record_instance_audit(
        &actor,
        Some("198.51.100.4".parse().expect("ip")),
        AuditEvent::new("auth.sign-in")
            .target("user", &user)
            .outcome(Outcome::Failure)
            .details(serde_json::json!({ "error": "INVALID_EMAIL_OR_PASSWORD" })),
    )
    .await
    .expect("audit de l'instance");

    assert!(
        InstanceAuditor::from_verified_global_role(GlobalRole::User).is_none(),
        "un utilisateur sans rôle global n'y a pas accès"
    );
    let auditor =
        InstanceAuditor::from_verified_global_role(GlobalRole::Admin).expect("administrateur");
    let filter = AuditFilter {
        actor_id: Some(user.clone()),
        ..AuditFilter::default()
    };
    let entries = db
        .list_instance_audit(&auditor, &filter, PageRequest::default())
        .await
        .expect("lecture");
    assert_eq!(entries.items.len(), 1);
    let entry = &entries.items[0];
    assert_eq!(entry.action, "auth.sign-in");
    assert_eq!(entry.actor_kind, "user");
    assert_eq!(entry.outcome, Outcome::Failure);
    assert_eq!(entry.target_id.as_deref(), Some(user.as_str()));
    assert_eq!(
        entry.source_ip.map(|ip| ip.to_string()).as_deref(),
        Some("198.51.100.4")
    );
    let family = AuditFilter {
        action: Some("auth.".into()),
        actor_id: Some(user.clone()),
        ..AuditFilter::default()
    };
    assert_eq!(
        db.list_instance_audit(&auditor, &family, PageRequest::default())
            .await
            .expect("famille")
            .items
            .len(),
        1
    );

    // Aucune organisation ne la voit, pas même par l'acteur.
    let scope = owner();
    let in_org = db
        .list_audit_filtered(&scope, &filter, PageRequest::default())
        .await
        .expect("journal d'organisation");
    assert!(in_org.items.is_empty());

    // Ajout seul.
    let refused =
        sqlx::query("UPDATE rmm.instance_audit_log SET action = 'falsifié' WHERE actor_id = $1")
            .bind(&user)
            .execute(db.pool())
            .await;
    assert!(
        refused.is_err(),
        "la modification d'une entrée doit échouer"
    );

    // Rétention.
    let _purge = PURGE.lock().await;
    sqlx::query(
        "INSERT INTO rmm.instance_audit_log (occurred_at, actor_kind, actor_id, action, outcome) \
         VALUES (now() - interval '400 days', 'user', $1, 'test.ancien', 'success')",
    )
    .bind(&user)
    .execute(db.pool())
    .await
    .expect("entrée ancienne");
    db.purge_audit_older_than(365).await.expect("purge");
    let kept = db
        .list_instance_audit(&auditor, &filter, PageRequest::default())
        .await
        .expect("lecture");
    let actions: Vec<&str> = kept.items.iter().map(|e| e.action.as_str()).collect();
    assert_eq!(actions, vec!["auth.sign-in"]);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn s11_le_jeton_est_stocke_hache() {
    let db = database().await;
    let scope = owner();
    let group = db
        .create_group(&scope, "Postes", ConsentMode::Notify)
        .await
        .expect("groupe");
    let (token, secret) = db
        .create_enrollment_token(
            &scope,
            NewEnrollmentToken {
                group_id: group.id,
                label: "test".into(),
                valid_for: Duration::hours(1),
                max_uses: 1,
            },
        )
        .await
        .expect("jeton");
    let stored: Vec<u8> =
        sqlx::query_scalar("SELECT token_hash FROM rmm.enrollment_tokens WHERE id = $1")
            .bind(token.id.0)
            .fetch_one(db.pool())
            .await
            .expect("ligne");
    assert_eq!(stored.len(), 32);
    assert_ne!(stored.as_slice(), secret.expose().as_bytes());
    // Le secret n'apparaît nulle part dans la ligne ni dans l'audit.
    let row_text: String =
        sqlx::query_scalar("SELECT t::text FROM rmm.enrollment_tokens t WHERE id = $1")
            .bind(token.id.0)
            .fetch_one(db.pool())
            .await
            .expect("ligne");
    assert!(!row_text.contains(secret.expose()));
    let audit_text: Vec<String> =
        sqlx::query_scalar("SELECT details::text FROM rmm.audit_log WHERE organization_id = $1")
            .bind(scope.org_id().as_str())
            .fetch_all(db.pool())
            .await
            .expect("audit");
    assert!(audit_text.iter().all(|d| !d.contains(secret.expose())));
}

/// Relais TCP entre un pool et PostgreSQL, capable de retenir les réponses du serveur. Il rend
/// déterministe la fenêtre « `BEGIN` parti vers le serveur, réponse pas encore lue » : sans lui, la
/// réponse pouvait arriver avant la fin de l'unique scrutation (runner chargé : le processus
/// serveur réveillé par l'envoi passe devant le fil du test), et le scénario n'était pas reproduit.
struct HoldingProxy {
    addr: SocketAddr,
    hold: watch::Sender<bool>,
}

impl HoldingProxy {
    async fn start(upstream: &PgConnectOptions) -> Self {
        let upstream = (upstream.get_host().to_owned(), upstream.get_port());
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("écoute du relais");
        let addr = listener.local_addr().expect("adresse du relais");
        let (hold, held) = watch::channel(false);
        tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                let server = TcpStream::connect((upstream.0.as_str(), upstream.1))
                    .await
                    .expect("connexion du relais à PostgreSQL");
                let (mut client_read, mut client_write) = client.into_split();
                let (mut server_read, mut server_write) = server.into_split();
                // Client vers serveur : sans retenue.
                tokio::spawn(async move {
                    if let Err(error) = tokio::io::copy(&mut client_read, &mut server_write).await {
                        eprintln!("relais client → serveur interrompu : {error}");
                    }
                });
                // Serveur vers client : chaque lecture attend que les réponses ne soient plus
                // retenues.
                let mut held = held.clone();
                tokio::spawn(async move {
                    let mut buffer = vec![0u8; 16 * 1024];
                    loop {
                        let read = match server_read.read(&mut buffer).await {
                            Ok(0) | Err(_) => return,
                            Ok(read) => read,
                        };
                        if held.wait_for(|held| !*held).await.is_err() {
                            return;
                        }
                        if client_write.write_all(&buffer[..read]).await.is_err() {
                            return;
                        }
                    }
                });
            }
        });
        Self { addr, hold }
    }

    /// Options de connexion qui passent par le relais.
    fn options(&self, upstream: PgConnectOptions) -> PgConnectOptions {
        upstream
            .host(&self.addr.ip().to_string())
            .port(self.addr.port())
    }
}

/// Pool d'une seule connexion passant par un relais : avec le garde de [`Database::connect`]
/// (`guarded`), ou le pool par défaut de sqlx.
async fn proxied_database(guarded: bool) -> (Database, HoldingProxy) {
    // Schéma et migrations, par le chemin normal.
    database_with(1).await;
    let config = DatabaseConfig::new(database_url(), 1).expect("DATABASE_URL valide");
    let upstream = crate::db::connect_options(&config).expect("options");
    let proxy = HoldingProxy::start(&upstream).await;
    let options = proxy.options(upstream);
    let db = if guarded {
        Database::connect_with(1, options)
            .await
            .expect("pool avec garde")
    } else {
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .expect("pool sans garde");
        Database::from_pool(pool)
    };
    (db, proxy)
}

/// Abandonne un `begin()` à point nommé : `BEGIN` est parti vers le serveur, sa réponse est retenue
/// par le relais (une seule scrutation, puis la future est lâchée, comme un gestionnaire HTTP
/// annulé). La connexion est ensuite rendue au pool. Rend l'identifiant du processus serveur de la
/// connexion.
async fn abandon_begin_after_send(pool: &PgPool, proxy: &HoldingProxy) -> i32 {
    let mut conn = pool.acquire().await.expect("connexion");
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *conn)
        .await
        .expect("pid");
    proxy.hold.send_replace(true);
    let pending = {
        let mut begin = pin!(conn.begin());
        let mut cx = Context::from_waker(Waker::noop());
        matches!(begin.as_mut().poll(&mut cx), Poll::Pending)
    };
    // Réponses relâchées avant le retour au pool : le garde, puis l'acquisition suivante, les
    // lisent.
    proxy.hold.send_replace(false);
    assert!(
        pending,
        "réponse à BEGIN retenue : la scrutation reste en attente"
    );
    drop(conn);
    pid
}

/// Après un `begin()` abandonné : état de la connexion vu par le serveur (`pg_stat_activity`), et
/// visibilité, depuis une autre connexion, d'une écriture faite ensuite par le pool.
async fn after_abandoned_begin(db: &Database, proxy: &HoldingProxy) -> (String, bool) {
    let pid = abandon_begin_after_send(db.pool(), proxy).await;
    // Pool d'une connexion : l'acquisition attend que la connexion soit rendue (garde compris).
    let held = db.pool().acquire().await.expect("connexion reprise");
    let mut observer = PgConnection::connect(&database_url())
        .await
        .expect("connexion d'observation");
    let state: String = sqlx::query_scalar("SELECT state FROM pg_stat_activity WHERE pid = $1")
        .bind(pid)
        .fetch_one(&mut observer)
        .await
        .expect("état");
    drop(held);
    let scope = owner();
    db.record_audit(&scope, AuditEvent::new("test.apres_begin_abandonne"))
        .await
        .expect("audit");
    let visible: i64 =
        sqlx::query_scalar("SELECT count(*) FROM rmm.audit_log WHERE organization_id = $1")
            .bind(scope.org_id().as_str())
            .fetch_one(&mut observer)
            .await
            .expect("lecture");
    (state, visible == 1)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn sans_garde_un_begin_abandonne_laisse_la_connexion_en_transaction() {
    // Reproduit le défaut de sqlx 0.8 que corrige le garde du pool : ce test échoue le jour où
    // sqlx annule lui-même un `begin()` abandonné (le garde devient alors superflu).
    let (db, proxy) = proxied_database(false).await;
    let (state, visible) = after_abandoned_begin(&db, &proxy).await;
    assert_eq!(state, "idle in transaction");
    assert!(
        !visible,
        "l'écriture faite sur la connexion restée en transaction n'est pas validée"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_pool_annule_la_transaction_d_un_begin_abandonne() {
    let (db, proxy) = proxied_database(true).await;
    let (state, visible) = after_abandoned_begin(&db, &proxy).await;
    assert_eq!(state, "idle");
    assert!(visible, "l'écriture suivante doit être validée");
}

/// Durée moyenne d'un cycle acquisition, requête, retour au pool (une seule connexion).
async fn mean_cycle(pool: &PgPool, cycles: u32) -> std::time::Duration {
    let started = Instant::now();
    for _ in 0..cycles {
        sqlx::query("SELECT 1")
            .execute(pool)
            .await
            .expect("requête");
    }
    // Attend le retour au pool du dernier cycle.
    drop(pool.acquire().await.expect("connexion"));
    started.elapsed() / cycles
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_garde_du_pool_coute_un_aller_retour() {
    // Mesuré en CI (build de test, PostgreSQL local au job) : +150 à +270 µs par cycle, soit un
    // aller-retour (cycle de 210 à 620 µs sans garde selon la charge du runner).
    const CYCLES: u32 = 500;
    let guarded = database_with(1).await;
    let unguarded = unguarded_database().await;
    // Chauffe : connexions ouvertes, requêtes préparées en cache.
    mean_cycle(guarded.pool(), 20).await;
    mean_cycle(unguarded.pool(), 20).await;
    let with_guard = mean_cycle(guarded.pool(), CYCLES).await;
    let without_guard = mean_cycle(unguarded.pool(), CYCLES).await;
    println!("cycle moyen : {with_guard:?} avec garde, {without_guard:?} sans garde");
    // Borne large : le garde ajoute une requête par retour, pas un multiple du cycle.
    assert!(
        with_guard < without_guard * 3 + std::time::Duration::from_millis(1),
        "garde trop coûteux : {with_guard:?} avec, {without_guard:?} sans"
    );
}
