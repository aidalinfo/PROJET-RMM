//! Métriques d'exploitation (CDC §7.3 E3) : registre du processus et rendu au format texte de
//! Prometheus (version 0.0.4).
//!
//! Le registre est **global au processus** : chaque service (passerelle, relais, planificateur,
//! API) incrémente ses séries sans qu'un registre traverse les constructeurs. Il est servi par
//! l'écouteur des métriques de `rmm-server` (`RMM_METRICS_LISTEN`), jamais par l'écouteur agents ni
//! par l'écouteur opérateur (CDC §7.6).
//!
//! **Cardinalité bornée par construction.** Les étiquettes ne portent jamais d'identifiant
//! (organisation, machine, agent, utilisateur, session, déploiement) : seulement des motifs, des
//! familles de système, des versions, des routes regroupées et des codes. En plus de cette règle,
//! le registre lui-même borne chaque famille à [`MAX_SERIES`] jeux d'étiquettes : au-delà, les
//! valeurs sont regroupées sous [`OVERFLOW`]. Une valeur d'étiquette est réduite à des caractères
//! sûrs et à [`MAX_LABEL_LEN`] caractères (la version d'agent vient de l'agent : donnée non sûre).
//!
//! Pas de crate de métriques en dépendance : le format texte est simple, et le registre tient en
//! un fichier, sans état caché ni enregistreur global à installer.

use std::sync::{Mutex, MutexGuard, PoisonError};

/// Jeux d'étiquettes distincts au plus par famille, hors série de débordement.
pub const MAX_SERIES: usize = 64;
/// Longueur maximale d'une valeur d'étiquette.
pub const MAX_LABEL_LEN: usize = 128;
/// Valeur d'étiquette des séries au-delà de [`MAX_SERIES`].
pub const OVERFLOW: &str = "other";

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Un verrou empoisonné ne protège que des compteurs : on continue avec leur contenu.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Valeur d'étiquette sûre : caractères `[A-Za-z0-9_.:/{}+-]`, les autres remplacés par `_`,
/// tronquée à [`MAX_LABEL_LEN`] caractères ; vide : `unknown`.
pub fn sanitize_label(value: &str) -> String {
    if value.is_empty() {
        return "unknown".to_owned();
    }
    value
        .chars()
        .take(MAX_LABEL_LEN)
        .map(|c| {
            if c.is_ascii_alphanumeric() || "_.:/{}+-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect()
}

struct Series<V> {
    labels: Vec<String>,
    value: V,
}

struct Family<V> {
    name: &'static str,
    help: &'static str,
    label_names: &'static [&'static str],
    series: Mutex<Vec<Series<V>>>,
}

fn same(stored: &[String], wanted: &[&str]) -> bool {
    stored.len() == wanted.len() && stored.iter().zip(wanted).all(|(a, b)| a == b)
}

impl<V> Family<V> {
    const fn new(
        name: &'static str,
        help: &'static str,
        label_names: &'static [&'static str],
    ) -> Self {
        Self {
            name,
            help,
            label_names,
            series: Mutex::new(Vec::new()),
        }
    }

    /// Applique `update` à la série de `labels`, créée par `init` si elle manque.
    fn with<R>(
        &self,
        labels: &[&str],
        init: impl FnOnce() -> V,
        update: impl FnOnce(&mut V) -> R,
    ) -> R {
        debug_assert_eq!(
            labels.len(),
            self.label_names.len(),
            "étiquettes de {}",
            self.name
        );
        let mut series = lock(&self.series);
        // Chemin courant sans allocation : la série existe déjà avec ces valeurs exactes.
        if let Some(found) = series.iter_mut().find(|s| same(&s.labels, labels)) {
            return update(&mut found.value);
        }
        let mut wanted: Vec<String> = (0..self.label_names.len())
            .map(|i| sanitize_label(labels.get(i).copied().unwrap_or_default()))
            .collect();
        let known = |wanted: &[String]| series.iter().position(|s| s.labels == wanted);
        let mut index = known(&wanted);
        if index.is_none() && series.len() >= MAX_SERIES {
            wanted = vec![OVERFLOW.to_owned(); self.label_names.len()];
            index = known(&wanted);
        }
        match index.and_then(|i| series.get_mut(i)) {
            Some(found) => update(&mut found.value),
            None => {
                let mut value = init();
                let result = update(&mut value);
                series.push(Series {
                    labels: wanted,
                    value,
                });
                result
            }
        }
    }

    fn read<R>(&self, labels: &[&str], read: impl FnOnce(&V) -> R) -> Option<R> {
        let series = lock(&self.series);
        series
            .iter()
            .find(|s| same(&s.labels, labels))
            .map(|s| read(&s.value))
    }

    fn series_count(&self) -> usize {
        lock(&self.series).len()
    }

    fn header(&self, kind: &str, out: &mut String) {
        out.push_str(&format!(
            "# HELP {} {}\n# TYPE {} {kind}\n",
            self.name, self.help, self.name
        ));
    }

    /// `{a="x",b="y"}` (vide sans étiquette), avec une étiquette de plus si `extra` est donné.
    fn label_set(&self, values: &[String], extra: Option<(&str, &str)>) -> String {
        let mut pairs: Vec<String> = self
            .label_names
            .iter()
            .zip(values)
            .map(|(name, value)| format!("{name}=\"{}\"", escape(value)))
            .collect();
        if let Some((name, value)) = extra {
            pairs.push(format!("{name}=\"{}\"", escape(value)));
        }
        if pairs.is_empty() {
            String::new()
        } else {
            format!("{{{}}}", pairs.join(","))
        }
    }
}

/// Échappement du format texte (déjà sans effet après [`sanitize_label`], gardé par sûreté).
fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

/// Compteur : ne fait que croître (remis à zéro au redémarrage du processus).
pub struct Counter(Family<u64>);

impl Counter {
    pub const fn new(
        name: &'static str,
        help: &'static str,
        label_names: &'static [&'static str],
    ) -> Self {
        Self(Family::new(name, help, label_names))
    }

    pub fn inc(&self, labels: &[&str]) {
        self.add(labels, 1);
    }

    pub fn add(&self, labels: &[&str], n: u64) {
        self.0.with(labels, || 0, |v| *v = v.saturating_add(n));
    }

    /// Valeur actuelle (0 si la série n'existe pas).
    pub fn get(&self, labels: &[&str]) -> u64 {
        self.0.read(labels, |v| *v).unwrap_or(0)
    }

    pub fn name(&self) -> &'static str {
        self.0.name
    }

    pub fn series_count(&self) -> usize {
        self.0.series_count()
    }

    fn render(&self, out: &mut String) {
        self.0.header("counter", out);
        let series = lock(&self.0.series);
        if series.is_empty() && self.0.label_names.is_empty() {
            out.push_str(&format!("{} 0\n", self.0.name));
        }
        for s in series.iter() {
            out.push_str(&format!(
                "{}{} {}\n",
                self.0.name,
                self.0.label_set(&s.labels, None),
                s.value
            ));
        }
    }
}

/// Jauge : valeur instantanée.
pub struct Gauge(Family<i64>);

impl Gauge {
    pub const fn new(
        name: &'static str,
        help: &'static str,
        label_names: &'static [&'static str],
    ) -> Self {
        Self(Family::new(name, help, label_names))
    }

    pub fn inc(&self, labels: &[&str]) {
        self.add(labels, 1);
    }

    pub fn dec(&self, labels: &[&str]) {
        self.add(labels, -1);
    }

    pub fn add(&self, labels: &[&str], delta: i64) {
        self.0.with(labels, || 0, |v| *v = v.saturating_add(delta));
    }

    pub fn set(&self, labels: &[&str], value: i64) {
        self.0.with(labels, || 0, |v| *v = value);
    }

    /// Valeur actuelle (0 si la série n'existe pas).
    pub fn get(&self, labels: &[&str]) -> i64 {
        self.0.read(labels, |v| *v).unwrap_or(0)
    }

    /// Somme de toutes les séries (écran « Serveur » de la console).
    pub fn total(&self) -> i64 {
        lock(&self.0.series)
            .iter()
            .fold(0i64, |sum, s| sum.saturating_add(s.value))
    }

    pub fn name(&self) -> &'static str {
        self.0.name
    }

    fn render(&self, out: &mut String) {
        self.0.header("gauge", out);
        let series = lock(&self.0.series);
        if series.is_empty() && self.0.label_names.is_empty() {
            out.push_str(&format!("{} 0\n", self.0.name));
        }
        for s in series.iter() {
            out.push_str(&format!(
                "{}{} {}\n",
                self.0.name,
                self.0.label_set(&s.labels, None),
                s.value
            ));
        }
    }
}

struct Buckets {
    /// Observations inférieures ou égales à chaque borne (cumulées).
    cumulative: Vec<u64>,
    sum: f64,
    count: u64,
}

/// Histogramme de durées, en secondes.
pub struct Histogram {
    family: Family<Buckets>,
    bounds: &'static [f64],
}

/// Bornes des latences de l'API (secondes).
pub const API_LATENCY_BUCKETS: &[f64] = &[
    0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0,
];
/// Bornes des allers-retours vers l'agent (secondes) : inventaire, journaux, fichiers…
pub const AGENT_LATENCY_BUCKETS: &[f64] = &[
    0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0, 120.0,
];

impl Histogram {
    pub const fn new(
        name: &'static str,
        help: &'static str,
        label_names: &'static [&'static str],
        bounds: &'static [f64],
    ) -> Self {
        Self {
            family: Family::new(name, help, label_names),
            bounds,
        }
    }

    pub fn observe(&self, labels: &[&str], seconds: f64) {
        let seconds = if seconds.is_finite() && seconds > 0.0 {
            seconds
        } else {
            0.0
        };
        let bounds = self.bounds;
        self.family.with(
            labels,
            || Buckets {
                cumulative: vec![0; bounds.len()],
                sum: 0.0,
                count: 0,
            },
            |b| {
                for (bound, n) in bounds.iter().zip(b.cumulative.iter_mut()) {
                    if seconds <= *bound {
                        *n = n.saturating_add(1);
                    }
                }
                b.sum += seconds;
                b.count = b.count.saturating_add(1);
            },
        );
    }

    /// Nombre d'observations (0 si la série n'existe pas).
    pub fn count(&self, labels: &[&str]) -> u64 {
        self.family.read(labels, |b| b.count).unwrap_or(0)
    }

    pub fn name(&self) -> &'static str {
        self.family.name
    }

    fn render(&self, out: &mut String) {
        self.family.header("histogram", out);
        let name = self.family.name;
        let series = lock(&self.family.series);
        for s in series.iter() {
            for (bound, n) in self.bounds.iter().zip(&s.value.cumulative) {
                let le = bound.to_string();
                out.push_str(&format!(
                    "{name}_bucket{} {n}\n",
                    self.family.label_set(&s.labels, Some(("le", &le)))
                ));
            }
            let labels = self.family.label_set(&s.labels, None);
            out.push_str(&format!(
                "{name}_bucket{} {}\n{name}_sum{labels} {}\n{name}_count{labels} {}\n",
                self.family.label_set(&s.labels, Some(("le", "+Inf"))),
                s.value.count,
                s.value.sum,
                s.value.count
            ));
        }
    }
}

// ---------------------------------------------------------------- les métriques
//
// Liste complète et sens : docs/exploitation/observabilite.md. Toute métrique ajoutée ici doit
// l'être aussi dans `render` et dans cette documentation.

/// Version du serveur (toujours 1).
pub static BUILD_INFO: Gauge = Gauge::new(
    "rmm_build_info",
    "Version du serveur (valeur toujours 1).",
    &["version"],
);

// Passerelle des agents.

pub static AGENTS_CONNECTED: Gauge = Gauge::new(
    "rmm_agents_connected",
    "Agents dont la session de controle est etablie, par famille de systeme et version d'agent.",
    &["os", "version"],
);
pub static AGENT_HANDSHAKES: Counter = Counter::new(
    "rmm_agent_handshakes_total",
    "Poignees de main du canal de controle, par resultat (accepted, rejected, failed) et motif.",
    &["result", "reason"],
);
pub static AGENT_SESSIONS_CLOSED: Counter = Counter::new(
    "rmm_agent_sessions_closed_total",
    "Sessions d'agent terminees, par motif.",
    &["reason"],
);
pub static AGENT_ORDERS: Counter = Counter::new(
    "rmm_agent_orders_total",
    "Ordres adresses a un agent (mode send ou request), par resultat de la remise en file.",
    &["mode", "result"],
);
pub static AGENT_REQUEST_DURATION: Histogram = Histogram::new(
    "rmm_agent_request_duration_seconds",
    "Aller-retour des requetes a l'agent remises en file, par resultat (reply, agent_error, timeout, disconnected).",
    &["result"],
    AGENT_LATENCY_BUCKETS,
);

// Relais des sessions interactives.

pub static RELAY_SESSIONS_ACTIVE: Gauge = Gauge::new(
    "rmm_relay_sessions_active",
    "Sessions du relais ouvertes, par type (terminal, desktop, files).",
    &["kind"],
);
pub static RELAY_SESSIONS_OPENED: Counter = Counter::new(
    "rmm_relay_sessions_opened_total",
    "Sessions du relais ouvertes depuis le demarrage, par type.",
    &["kind"],
);
pub static RELAY_VIEWERS_ACTIVE: Gauge = Gauge::new(
    "rmm_relay_viewers_active",
    "Jambes spectateur jointes, par type de session.",
    &["kind"],
);
pub static RELAY_BYTES: Counter = Counter::new(
    "rmm_relay_bytes_total",
    "Octets relayes, par type de session et sens (agent_to_viewers compte une fois le flux de l'agent, quel que soit le nombre de spectateurs).",
    &["kind", "direction"],
);
pub static RELAY_LEGS_REFUSED: Counter = Counter::new(
    "rmm_relay_legs_refused_total",
    "Jambes du relais refusees (jeton, session, plafond), par role.",
    &["role"],
);

// Déploiements et dépôt des binaires.

pub static DEPLOY_DEPLOYMENTS_ACTIVE: Gauge = Gauge::new(
    "rmm_deploy_deployments_active",
    "Deploiements actifs vus au dernier passage du planificateur.",
    &[],
);
pub static DEPLOY_INSTALLS_RUNNING: Gauge = Gauge::new(
    "rmm_deploy_installs_running",
    "Installations en cours (ordre envoye, resultat attendu), tous deploiements confondus.",
    &[],
);
pub static DEPLOY_INSTALLS_DISPATCHED: Counter = Counter::new(
    "rmm_deploy_installs_dispatched_total",
    "Ordres d'installation, par resultat de l'envoi (sent, send_failed).",
    &["result"],
);
pub static DEPLOY_INSTALLS_FINISHED: Counter = Counter::new(
    "rmm_deploy_installs_finished_total",
    "Installations closes, par resultat (success, failure, timeout, expired).",
    &["result"],
);
pub static SCHEDULER_TICKS: Counter = Counter::new(
    "rmm_scheduler_ticks_total",
    "Passages du planificateur, par resultat (ok, error).",
    &["result"],
);
pub static PACKAGE_DOWNLOADS: Counter = Counter::new(
    "rmm_package_downloads_total",
    "Telechargements de paquets par les agents, par resultat (served, refused, busy, error).",
    &["result"],
);
pub static PACKAGE_DOWNLOAD_BYTES: Counter = Counter::new(
    "rmm_package_download_bytes_total",
    "Octets de paquets servis aux agents (debit : rate()).",
    &[],
);

// API de la console.

pub static API_REQUEST_DURATION: Histogram = Histogram::new(
    "rmm_api_request_duration_seconds",
    "Requetes de l'ecouteur operateur, par methode, route regroupee (gabarit, sans identifiant) et code.",
    &["method", "route", "status"],
    API_LATENCY_BUCKETS,
);

// Base de données.

pub static DB_ERRORS: Counter = Counter::new(
    "rmm_db_errors_total",
    "Erreurs de base de donnees (hors absence de ligne et violations de contrainte), par nature.",
    &["kind"],
);
pub static DB_POOL_CONNECTIONS: Gauge = Gauge::new(
    "rmm_db_pool_connections",
    "Connexions du pool PostgreSQL, par etat (idle, in_use).",
    &["state"],
);
pub static DB_POOL_MAX_CONNECTIONS: Gauge = Gauge::new(
    "rmm_db_pool_max_connections",
    "Taille maximale du pool PostgreSQL (RMM_DB_MAX_CONNECTIONS).",
    &[],
);

/// Une famille rendue par [`render`].
enum Metric {
    Counter(&'static Counter),
    Gauge(&'static Gauge),
    Histogram(&'static Histogram),
}

/// Toutes les familles, dans l'ordre du rendu.
static ALL: [Metric; 22] = [
    Metric::Gauge(&BUILD_INFO),
    Metric::Gauge(&AGENTS_CONNECTED),
    Metric::Counter(&AGENT_HANDSHAKES),
    Metric::Counter(&AGENT_SESSIONS_CLOSED),
    Metric::Counter(&AGENT_ORDERS),
    Metric::Histogram(&AGENT_REQUEST_DURATION),
    Metric::Gauge(&RELAY_SESSIONS_ACTIVE),
    Metric::Counter(&RELAY_SESSIONS_OPENED),
    Metric::Gauge(&RELAY_VIEWERS_ACTIVE),
    Metric::Counter(&RELAY_BYTES),
    Metric::Counter(&RELAY_LEGS_REFUSED),
    Metric::Gauge(&DEPLOY_DEPLOYMENTS_ACTIVE),
    Metric::Gauge(&DEPLOY_INSTALLS_RUNNING),
    Metric::Counter(&DEPLOY_INSTALLS_DISPATCHED),
    Metric::Counter(&DEPLOY_INSTALLS_FINISHED),
    Metric::Counter(&SCHEDULER_TICKS),
    Metric::Counter(&PACKAGE_DOWNLOADS),
    Metric::Counter(&PACKAGE_DOWNLOAD_BYTES),
    Metric::Histogram(&API_REQUEST_DURATION),
    Metric::Counter(&DB_ERRORS),
    Metric::Gauge(&DB_POOL_CONNECTIONS),
    Metric::Gauge(&DB_POOL_MAX_CONNECTIONS),
];

/// Rend toutes les métriques du registre au format texte de Prometheus 0.0.4.
pub fn render() -> String {
    let mut out = String::with_capacity(16 * 1024);
    for metric in &ALL {
        match metric {
            Metric::Counter(counter) => counter.render(&mut out),
            Metric::Gauge(gauge) => gauge.render(&mut out),
            Metric::Histogram(histogram) => histogram.render(&mut out),
        }
    }
    out
}

/// Nature d'une erreur de base, pour [`DB_ERRORS`] (jamais le texte de l'erreur).
pub fn db_error_kind(error: &sqlx::Error) -> &'static str {
    match error {
        sqlx::Error::PoolTimedOut => "pool_timeout",
        sqlx::Error::PoolClosed => "pool_closed",
        sqlx::Error::Io(_) | sqlx::Error::Tls(_) => "connection",
        sqlx::Error::Database(_) => "query",
        sqlx::Error::Protocol(_) => "protocol",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_COUNTER: Counter = Counter::new("test_total", "Compteur de test.", &["version"]);
    static TEST_PLAIN: Counter = Counter::new("test_plain_total", "Sans etiquette.", &[]);
    static TEST_HISTOGRAM: Histogram = Histogram::new(
        "test_duration_seconds",
        "Histogramme de test.",
        &["result"],
        &[0.1, 1.0],
    );

    #[test]
    fn la_somme_d_une_jauge_couvre_toutes_ses_series() {
        static TEST_GAUGE: Gauge = Gauge::new("test_gauge", "Jauge de test.", &["os", "version"]);
        assert_eq!(TEST_GAUGE.total(), 0);
        TEST_GAUGE.inc(&["windows", "0.2.0"]);
        TEST_GAUGE.inc(&["windows", "0.2.0"]);
        TEST_GAUGE.inc(&["linux", "0.1.0"]);
        TEST_GAUGE.dec(&["windows", "0.2.0"]);
        assert_eq!(TEST_GAUGE.total(), 2);
    }

    #[test]
    fn la_cardinalite_est_bornee_meme_avec_des_valeurs_hostiles() {
        for i in 0..1000 {
            TEST_COUNTER.inc(&[&format!("1.0.{i}")]);
        }
        assert_eq!(TEST_COUNTER.series_count(), MAX_SERIES + 1);
        assert_eq!(TEST_COUNTER.get(&["1.0.0"]), 1);
        assert_eq!(TEST_COUNTER.get(&[OVERFLOW]), 1000 - MAX_SERIES as u64);
        // Une valeur hostile est réduite à des caractères sûrs et tronquée.
        assert_eq!(sanitize_label("1.0\"\n} evil{x=\"y\""), "1.0__}_evil{x__y_");
        assert_eq!(sanitize_label(&"9".repeat(500)).len(), MAX_LABEL_LEN);
        assert_eq!(sanitize_label(""), "unknown");
    }

    #[test]
    fn le_rendu_suit_le_format_texte_de_prometheus() {
        let mut out = String::new();
        TEST_PLAIN.render(&mut out);
        assert_eq!(
            out,
            "# HELP test_plain_total Sans etiquette.\n# TYPE test_plain_total counter\ntest_plain_total 0\n"
        );
        TEST_HISTOGRAM.observe(&["reply"], 0.0625);
        TEST_HISTOGRAM.observe(&["reply"], 0.5);
        TEST_HISTOGRAM.observe(&["reply"], 4.0);
        let mut out = String::new();
        TEST_HISTOGRAM.render(&mut out);
        for line in [
            "# TYPE test_duration_seconds histogram",
            "test_duration_seconds_bucket{result=\"reply\",le=\"0.1\"} 1",
            "test_duration_seconds_bucket{result=\"reply\",le=\"1\"} 2",
            "test_duration_seconds_bucket{result=\"reply\",le=\"+Inf\"} 3",
            "test_duration_seconds_sum{result=\"reply\"} 4.5625",
            "test_duration_seconds_count{result=\"reply\"} 3",
        ] {
            assert!(out.lines().any(|l| l == line), "{line} absent de :\n{out}");
        }
        assert_eq!(TEST_HISTOGRAM.count(&["reply"]), 3);
    }

    #[test]
    fn le_registre_rend_chaque_famille_une_fois() {
        let out = render();
        for metric in &ALL {
            let name = match metric {
                Metric::Counter(c) => c.name(),
                Metric::Gauge(g) => g.name(),
                Metric::Histogram(h) => h.name(),
            };
            let header = format!("# TYPE {name} ");
            assert_eq!(out.matches(&header).count(), 1, "{name}");
            assert!(name.starts_with("rmm_"), "{name}");
        }
    }
}
