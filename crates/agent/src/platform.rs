//! Ce que l'agent sait faire sur un système donné.
//!
//! Chaque méthode a une implémentation par défaut qui rend « non pris en charge » : une plateforme
//! n'écrit que ce qu'elle sait faire, et annonce ces fonctions dans [`Platform::capabilities`]
//! (reprises dans `AgentInfo.capabilities`). Un ordre non pris en charge donne
//! `AgentMessage::Error` (ou `ChannelRefused` pour le relais), jamais une coupure.
//!
//! **Point d'extension de l'exécution** : [`Platform::run_command`] reçoit l'ordre et un
//! [`CommandContext`] (sortie, annulation). Le moteur portable Unix est [`crate::exec::unix`] ;
//! `agent-windows` le remplace par un moteur à objets de travail en réutilisant
//! [`crate::exec::OutputSink`] pour la numérotation et le plafond de sortie.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use rmm_protocol::command::{CommandFinished, ExecContext, RunCommand};
use rmm_protocol::eventlog::{EventLogPage, EventLogQuery};
use rmm_protocol::files::{FileTransfer, FileTransferResult, FilesRequest, FilesResponse};
use rmm_protocol::handshake::{AgentCapability, Arch, OsFamily};
use rmm_protocol::ids::DeploymentId;
use rmm_protocol::inventory::Inventory;
use rmm_protocol::messages::{AgentError, AgentErrorCode, ChannelRefusal};
use rmm_protocol::package::{
    InstallUpdates, InstallUpdatesResult, PackageInstall, PackageResult, WindowsUpdate,
};
use rmm_protocol::relay::{ChannelParams, RelayOpen};
use rmm_protocol::update::AgentUpdate;
use tokio_util::sync::CancellationToken;

use crate::dispatch::Outbox;
use crate::exec::OutputSink;
use crate::tls::PinnedConnector;

/// Description du poste annoncée à chaque connexion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemDescription {
    pub os: OsFamily,
    pub arch: Arch,
    pub hostname: String,
    pub os_version: String,
}

/// Erreur d'une plateforme, transmise au serveur dans `AgentMessage::Error`. Le message est lisible
/// et ne doit contenir aucune donnée sensible.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct PlatformError {
    pub code: AgentErrorCode,
    pub message: String,
}

impl PlatformError {
    pub fn new(code: AgentErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// Fonction absente sur ce système ou dans cette version de l'agent.
    pub fn unsupported(what: &str) -> Self {
        Self::new(
            AgentErrorCode::Unsupported,
            format!("{what} : non pris en charge par cet agent"),
        )
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(AgentErrorCode::Internal, message)
    }

    pub fn to_agent_error(&self) -> AgentError {
        AgentError {
            code: self.code,
            message: self.message.clone(),
        }
    }
}

/// Ce que reçoit une exécution de commande.
pub struct CommandContext {
    /// Sortie numérotée et plafonnée, déjà réglée sur l'ordre (après application des plafonds de
    /// l'agent).
    pub output: OutputSink,
    /// Annulé par `CancelCommand` ou à l'arrêt de l'agent : le processus **et ses enfants** doivent
    /// alors être terminés, et l'exécution finir en `Cancelled`.
    pub cancel: CancellationToken,
}

/// Ce que reçoit l'ouverture d'un canal du relais.
pub struct ChannelContext {
    /// Connecteur WebSocket sortant avec le même certificat épinglé que le canal de contrôle.
    pub connector: PinnedConnector,
    /// Annulé par `CloseChannel`, à l'arrêt de l'agent, ou par l'utilisateur du poste.
    pub cancel: CancellationToken,
    /// Pour signaler un événement de session au serveur.
    pub outbox: Outbox,
    /// Qui a annulé `cancel` : le motif de fin remis au relais (et audité) le dit.
    pub origin: CloseOrigin,
}

/// Origine de l'annulation d'un canal : le serveur (par défaut), ou l'utilisateur du poste depuis
/// l'icône de la barre des menus (ADR 0021).
#[derive(Debug, Clone, Default)]
pub struct CloseOrigin(Arc<AtomicBool>);

impl CloseOrigin {
    /// L'utilisateur du poste a mis fin à la session (à poser **avant** d'annuler le jeton).
    pub fn set_by_user(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn by_user(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    /// Motif de fin d'un canal annulé, remis au relais (`fin côté agent : …` dans l'audit).
    pub fn reason(&self) -> &'static str {
        if self.by_user() {
            "fermée par l'utilisateur du poste"
        } else {
            "fermée par le serveur"
        }
    }
}

/// Fonctions de l'agent propres à un système.
#[async_trait]
pub trait Platform: Send + Sync + 'static {
    /// Nom, système et architecture du poste, relus à chaque connexion.
    fn describe(&self) -> SystemDescription;

    /// Fonctions réellement disponibles, annoncées au serveur.
    fn capabilities(&self) -> Vec<AgentCapability> {
        Vec::new()
    }

    async fn inventory(&self) -> Result<Inventory, PlatformError> {
        Err(PlatformError::unsupported("inventaire"))
    }

    /// Exécute un script (mode A, tâche ponctuelle). Rend la fin de l'exécution, y compris quand le
    /// processus n'a pas pu démarrer (`Failed`) ; une erreur signifie que l'ordre lui-même n'est pas
    /// recevable ici (interpréteur inconnu de ce système…).
    async fn run_command(
        &self,
        _order: RunCommand,
        _context: CommandContext,
    ) -> Result<CommandFinished, PlatformError> {
        Err(PlatformError::unsupported("exécution de commande"))
    }

    /// Lit une page de journal ; `query.page_size` est déjà borné par `max_page_size`.
    async fn event_log_page(
        &self,
        _query: EventLogQuery,
        _max_page_size: u32,
    ) -> Result<EventLogPage, PlatformError> {
        Err(PlatformError::unsupported("journaux d'événements"))
    }

    async fn list_windows_updates(&self) -> Result<Vec<WindowsUpdate>, PlatformError> {
        Err(PlatformError::unsupported("correctifs Windows"))
    }

    async fn install_windows_updates(
        &self,
        _order: InstallUpdates,
        _outbox: Outbox,
    ) -> Result<InstallUpdatesResult, PlatformError> {
        Err(PlatformError::unsupported(
            "installation de correctifs Windows",
        ))
    }

    /// Installe un paquet. `cancel` est annulé par `CancelDeployment` ou à l'arrêt de l'agent :
    /// l'installation finit alors en `Cancelled` avec un détail qui dit ce qui n'a pas pu être arrêté
    /// ou, si l'interrompre abîmerait le système (gestionnaire de paquets Linux ou macOS lancé),
    /// envoie `StopTooLate` dans `outbox`, se termine et rend sa vraie issue (ADR 0039).
    async fn install_package(
        &self,
        _order: PackageInstall,
        _outbox: Outbox,
        _cancel: CancellationToken,
    ) -> Result<PackageResult, PlatformError> {
        Err(PlatformError::unsupported("installation de paquets"))
    }

    /// Supprime ce qu'une installation interrompue par l'arrêt de l'agent a laissé sur le disque.
    /// Appelé au démarrage, avant tout ordre ; un échec est journalisé, jamais rendu.
    fn discard_interrupted_installs(&self, _deployments: &[DeploymentId]) {}

    /// Fait un transfert de fichier par sa jambe du relais (lot 6) ; le moteur portable est
    /// [`crate::files::run_transfer`]. `context.cancel` interrompt le transfert (`CloseChannel`,
    /// arrêt de l'agent).
    async fn file_transfer(
        &self,
        _order: FileTransfer,
        _context: ChannelContext,
    ) -> Result<FileTransferResult, PlatformError> {
        Err(PlatformError::unsupported("transfert de fichiers"))
    }

    /// Opération courte sur les fichiers du poste (liste, création de répertoire, suppression) ;
    /// le moteur portable est [`crate::files::handle_request`].
    async fn files_request(
        &self,
        _context: ExecContext,
        _request: FilesRequest,
    ) -> Result<FilesResponse, PlatformError> {
        Err(PlatformError::unsupported("accès aux fichiers"))
    }

    /// Ouvre la jambe agent d'une session du relais et la fait vivre jusqu'à sa fin ou à
    /// l'annulation de `context.cancel`.
    async fn open_channel(
        &self,
        _relay: RelayOpen,
        _params: ChannelParams,
        _context: ChannelContext,
    ) -> Result<(), ChannelRefusal> {
        Err(ChannelRefusal::Unsupported)
    }

    /// Applique une mise à jour de l'agent ; l'avancement passe par `UpdateStatus` dans `outbox`.
    async fn update_agent(
        &self,
        _order: AgentUpdate,
        _outbox: Outbox,
    ) -> Result<(), PlatformError> {
        Err(PlatformError::unsupported("mise à jour de l'agent"))
    }
}

/// Architecture du binaire en cours, si le protocole la connaît.
pub fn current_arch() -> Option<Arch> {
    match std::env::consts::ARCH {
        "x86_64" => Some(Arch::X86_64),
        "aarch64" => Some(Arch::Aarch64),
        _ => None,
    }
}
