//! `rmm_agent::Platform` pour Windows : inventaire, exécution, journaux d'événements. Le reste
//! (correctifs, paquets, transferts, relais, mise à jour) répond « non pris en charge » pour
//! l'instant.

use async_trait::async_trait;
use rmm_agent::exec::OutputSink;
use rmm_agent::{CommandContext, Platform, PlatformError, SystemDescription};
use rmm_agent_windows::eventlog::{self, PageLimits};
use rmm_agent_windows::exec::{self, CancelFlag, ExecRequest, Interpreter};
use rmm_agent_windows::{inventory, protocol};
use rmm_protocol::command::{CommandFinished, RunCommand};
use rmm_protocol::eventlog::{EventLogPage, EventLogQuery};
use rmm_protocol::handshake::{AgentCapability, Arch, OsFamily};
use rmm_protocol::inventory::Inventory;
use rmm_protocol::messages::AgentErrorCode;

pub struct WindowsPlatform {
    arch: Arch,
}

impl WindowsPlatform {
    pub fn new() -> Result<Self, PlatformError> {
        let arch = inventory::current_arch().ok_or_else(|| {
            PlatformError::unsupported(&format!("architecture {}", std::env::consts::ARCH))
        })?;
        Ok(Self { arch })
    }
}

fn internal(error: impl std::fmt::Display) -> PlatformError {
    PlatformError::internal(error.to_string())
}

/// Exécute une fonction bloquante sur le réservoir de fils de tokio.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, PlatformError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| PlatformError::internal(format!("tâche interrompue : {error}")))
}

#[async_trait]
impl Platform for WindowsPlatform {
    fn describe(&self) -> SystemDescription {
        let (hostname, os_version) = match inventory::describe() {
            Ok((hostname, os)) => (
                hostname,
                format!("{} {} ({})", os.name, os.version, os.build),
            ),
            Err(error) => {
                tracing::warn!(%error, "description du poste incomplète");
                (
                    inventory::hostname().unwrap_or_else(|_| "inconnu".to_owned()),
                    "Windows".to_owned(),
                )
            }
        };
        SystemDescription {
            os: OsFamily::Windows,
            arch: self.arch,
            hostname,
            os_version,
        }
    }

    fn capabilities(&self) -> Vec<AgentCapability> {
        vec![
            AgentCapability::Inventory,
            AgentCapability::Command,
            AgentCapability::EventLog,
        ]
    }

    async fn inventory(&self) -> Result<Inventory, PlatformError> {
        blocking(inventory::collect).await?.map_err(internal)
    }

    async fn run_command(
        &self,
        order: RunCommand,
        context: CommandContext,
    ) -> Result<CommandFinished, PlatformError> {
        Interpreter::for_shell(order.shell)
            .map_err(|error| PlatformError::new(AgentErrorCode::Unsupported, error.to_string()))?;
        let CommandContext { output, cancel } = context;

        // Pont entre le jeton d'annulation (asynchrone) et le drapeau lu par le moteur bloquant.
        let flag = CancelFlag::new();
        let bridge = {
            let flag = flag.clone();
            tokio::spawn(async move {
                cancel.cancelled().await;
                flag.cancel();
            })
        };
        let exec_context = order.context;
        let (output, outcome) = blocking(move || {
            let mut output: OutputSink = output;
            let label = order.job_id.to_string();
            let request = ExecRequest {
                shell: order.shell,
                context: order.context,
                script: &order.script,
                timeout: std::time::Duration::from_secs(u64::from(order.timeout_secs)),
                label: &label,
            };
            let outcome = exec::run(&request, &flag, &mut |stream, bytes| {
                output.push(stream, bytes)
            });
            (output, outcome)
        })
        .await?;
        bridge.abort();
        Ok(output.finish(
            outcome.status,
            exec_context,
            outcome.started_at,
            outcome.duration,
        ))
    }

    async fn event_log_page(
        &self,
        query: EventLogQuery,
        max_page_size: u32,
    ) -> Result<EventLogPage, PlatformError> {
        let request = protocol::page_request(&query)
            .map_err(|error| PlatformError::new(error.code(), error.to_string()))?;
        let page_size = query.effective_page_size(max_page_size);
        let limits = PageLimits {
            max_page_size: page_size,
        };
        let page = blocking(move || eventlog::read_page(&request, &limits))
            .await?
            .map_err(|error| {
                PlatformError::new(protocol::eventlog_error_code(&error), error.to_string())
            })?;
        protocol::event_page(page, page_size)
            .map_err(|error| PlatformError::new(error.code(), error.to_string()))
    }
}
