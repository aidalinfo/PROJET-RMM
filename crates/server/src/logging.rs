//! Journaux structurés (E4) : une ligne JSON par événement, niveau selon `RMM_LOG` (syntaxe
//! `EnvFilter`).
//!
//! Champs stables de chaque ligne, exploitables par Loki (étage `json`) :
//! - `timestamp` (RFC 3339), `level` (`ERROR` … `TRACE`) ;
//! - `target` : le **composant** (module Rust : `rmm_server_gateway::session`,
//!   `rmm_server_relay`, `rmm_server_tasks::scheduler`, `rmm_server::telemetry`…) ;
//! - `fields.message` : l'**événement**, phrase stable ; les valeurs sont dans des champs à part ;
//! - `fields.*` : le contexte (`peer`, `duration_ms`, `status`, `reason`, `error`…).
//!
//! Aucun secret n'y entre : ni jeton (enrôlement, Better Auth, jambe du relais, téléchargement), ni
//! mot de passe, ni URL qui en porte. Le test `crates/server/tests/observabilite.rs` le vérifie en
//! faisant passer des jetons connus par ces chemins.

use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::ParseError;
use tracing_subscriber::fmt::MakeWriter;

/// Abonné des journaux du serveur : JSON, filtre `filter`, écrit par `writer` (la sortie standard
/// en production). Les tests capturent la sortie par le même abonné.
pub fn json_subscriber<W>(
    filter: &str,
    writer: W,
) -> Result<impl tracing::Subscriber + Send + Sync + 'static, ParseError>
where
    W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
{
    let filter = EnvFilter::try_new(filter)?;
    Ok(tracing_subscriber::fmt()
        .json()
        .with_current_span(false)
        .with_span_list(false)
        .with_env_filter(filter)
        .with_writer(writer)
        .finish())
}
