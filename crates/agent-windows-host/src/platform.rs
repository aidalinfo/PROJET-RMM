//! `rmm_agent::Platform` pour Windows : inventaire, exécution, journaux d'événements, terminal
//! interactif (pseudo-console ConPTY sur la jambe agent du relais). Le reste (correctifs, paquets,
//! transferts, bureau, mise à jour) répond « non pris en charge » pour l'instant.

use std::io::{Read, Write};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use rmm_agent::exec::OutputSink;
use rmm_agent::relay::{TerminalInput, TerminalProcess};
use rmm_agent::{ChannelContext, CommandContext, Platform, PlatformError, SystemDescription};
use rmm_agent_windows::conpty::{self, PseudoTerminal};
use rmm_agent_windows::eventlog::{self, PageLimits};
use rmm_agent_windows::exec::{self, CancelFlag, ExecRequest, Interpreter};
use rmm_agent_windows::{inventory, protocol};
use rmm_protocol::command::{CommandFinished, RunCommand};
use rmm_protocol::eventlog::{EventLogPage, EventLogQuery};
use rmm_protocol::handshake::{AgentCapability, Arch, OsFamily};
use rmm_protocol::inventory::Inventory;
use rmm_protocol::messages::{AgentErrorCode, ChannelRefusal};
use rmm_protocol::relay::{ChannelParams, RelayOpen};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

/// Pas de l'attente de la fin du shell (l'arrêt demandé est vu au plus tard après ce pas).
const TERMINAL_POLL: Duration = Duration::from_millis(100);
/// Taille des lectures de la pseudo-console.
const TERMINAL_CHUNK: usize = 8 * 1024;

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
            AgentCapability::Terminal,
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

    async fn open_channel(
        &self,
        relay: RelayOpen,
        params: ChannelParams,
        context: ChannelContext,
    ) -> Result<(), ChannelRefusal> {
        let ChannelParams::Terminal(terminal) = params else {
            return Err(ChannelRefusal::Unsupported);
        };
        if conpty::command(terminal.shell, r"C:\Windows\System32").is_err() {
            return Err(ChannelRefusal::Unsupported);
        }
        let (shell, exec_context) = (terminal.shell, terminal.context);
        let (cols, rows) = (terminal.cols, terminal.rows);
        let spawned = blocking(move || PseudoTerminal::spawn(shell, exec_context, cols, rows))
            .await
            .map_err(|error| ChannelRefusal::Failed {
                detail: error.to_string(),
            })?;
        let pty = spawned.map_err(|error| {
            if error.call == "WTSQueryUserToken" {
                ChannelRefusal::NoInteractiveSession
            } else {
                ChannelRefusal::Failed {
                    detail: error.to_string(),
                }
            }
        })?;
        tracing::info!(
            session_id = %relay.session_id,
            ?shell,
            context = ?exec_context,
            "terminal interactif lancé (ConPTY)"
        );
        let process = terminal_process(pty).map_err(|detail| ChannelRefusal::Failed { detail })?;
        rmm_agent::relay::run_terminal(relay, context, process, None).await
    }
}

/// Branche la pseudo-console sur les canaux attendus par la jambe du relais : un fil lit la sortie,
/// un fil écrit l'entrée et redimensionne, un fil attend la fin du shell (ou l'ordre d'arrêt).
fn terminal_process(mut pty: PseudoTerminal) -> Result<TerminalProcess, String> {
    let mut reader = pty
        .take_output()
        .ok_or("sortie de la pseudo-console absente")?;
    let mut writer = pty
        .take_input()
        .ok_or("entrée de la pseudo-console absente")?;
    let pty = Arc::new(pty);
    let (output_tx, output) = mpsc::channel::<Vec<u8>>(64);
    let (input, mut input_rx) = mpsc::channel::<TerminalInput>(64);
    let (exit_tx, exit) = oneshot::channel();
    let kill = CancellationToken::new();

    std::thread::Builder::new()
        .name("conpty-lecture".into())
        .spawn(move || {
            let mut buffer = vec![0u8; TERMINAL_CHUNK];
            loop {
                match reader.read(&mut buffer) {
                    // Tube cassé : pseudo-console fermée.
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if output_tx.blocking_send(buffer[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                }
            }
        })
        .map_err(|error| format!("fil de lecture : {error}"))?;

    let resizer = Arc::clone(&pty);
    std::thread::Builder::new()
        .name("conpty-ecriture".into())
        .spawn(move || {
            while let Some(message) = input_rx.blocking_recv() {
                match message {
                    TerminalInput::Data(bytes) => {
                        if let Err(error) = writer.write_all(&bytes) {
                            tracing::debug!(%error, "écriture dans la pseudo-console impossible");
                            break;
                        }
                    }
                    TerminalInput::Resize { cols, rows } => {
                        if let Err(error) = resizer.resize(cols, rows) {
                            tracing::debug!(%error, "redimensionnement impossible");
                        }
                    }
                }
            }
        })
        .map_err(|error| format!("fil d'écriture : {error}"))?;

    let token = kill.clone();
    std::thread::Builder::new()
        .name("conpty-fin".into())
        .spawn(move || {
            let code = loop {
                if token.is_cancelled() {
                    pty.kill();
                }
                match pty.wait(TERMINAL_POLL) {
                    Ok(Some(code)) => break Some(code),
                    Ok(None) => continue,
                    Err(error) => {
                        tracing::warn!(%error, "fin du shell illisible");
                        pty.kill();
                        break None;
                    }
                }
            };
            // Descendants restants (objet de travail), puis la pseudo-console : la lecture voit la
            // fin de la sortie.
            pty.kill();
            pty.close();
            // Code Windows sur 32 bits (ex. 0xC000013A) : même motif binaire en `i32`.
            let code = code.map(|code| i32::from_ne_bytes(code.to_ne_bytes()));
            if exit_tx.send(code).is_err() {
                tracing::debug!("fin du shell sans destinataire");
            }
        })
        .map_err(|error| format!("fil d'attente : {error}"))?;

    Ok(TerminalProcess {
        output,
        input,
        exit,
        kill,
    })
}
