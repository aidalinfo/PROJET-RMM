//! Messages du canal de contrôle, une fois la poignée de main faite.
//!
//! Compatibilité : un type de message inconnu est décodé en `Unknown` au lieu d'échouer, pour qu'un
//! agent plus ancien ignore un ordre qu'il ne connaît pas (et le dise par [`AgentMessage::Error`])
//! au lieu de couper la connexion. Un champ inconnu est ignoré.

use serde::{Deserialize, Serialize};

use crate::command::{CommandFinished, CommandOutput, ExecContext, RunCommand};
use crate::eventlog::{EventLogPage, EventLogQuery};
use crate::files::{FileTransfer, FileTransferResult, FilesRequest, FilesResponse};
use crate::help::HelpRequest;
use crate::ids::{DeploymentId, JobId, RequestId, SessionId, TransferId};
use crate::inventory::Inventory;
use crate::package::{
    InstallUpdates, InstallUpdatesResult, PackageInstall, PackageResult, WindowsUpdate,
};
use crate::relay::{ChannelParams, RelayOpen};
use crate::update::{AgentUpdate, UpdateStatus};

/// Du serveur vers l'agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Ping {
        seq: u64,
    },
    InventoryRequest {
        request_id: RequestId,
    },
    RunCommand(RunCommand),
    /// Interrompt une exécution : le processus **et ses enfants** sont terminés (lot 2, critère 3).
    CancelCommand {
        job_id: JobId,
    },
    /// Arrête l'installation de **paquet** de ce déploiement sur ce poste, et elle seule. Windows :
    /// l'installeur et ce qu'il a lancé sont terminés. Linux et macOS : seulement tant que le
    /// gestionnaire de paquets n'est pas lancé ; ensuite l'agent répond
    /// [`PackageStage::StopTooLate`] et laisse finir. Dans tous les cas il rend un
    /// [`crate::package::PackageResult`] (`Cancelled` si l'arrêt a eu lieu). Rejouable sans effet.
    /// Le serveur ne l'envoie qu'à un agent qui annonce
    /// [`crate::handshake::AgentCapability::DeploymentCancel`], et jamais pour des correctifs
    /// Windows, dont l'installation ne s'interrompt pas.
    CancelDeployment {
        deployment_id: DeploymentId,
    },
    /// Le résultat d'une installation de paquet est enregistré (ou sans objet) : l'agent cesse de le
    /// renvoyer à chaque connexion. Même condition d'envoi que [`ServerMessage::CancelDeployment`].
    PackageResultRecorded {
        deployment_id: DeploymentId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attempt: Option<u32>,
    },
    EventLogQuery {
        request_id: RequestId,
        query: EventLogQuery,
    },
    ListWindowsUpdates {
        request_id: RequestId,
    },
    InstallWindowsUpdates(InstallUpdates),
    InstallPackage(PackageInstall),
    /// Transfert d'un fichier par le relais (lot 6).
    StartFileTransfer(FileTransfer),
    /// Opération courte sur les fichiers du poste : liste, création de répertoire, suppression.
    FilesRequest {
        request_id: RequestId,
        /// Toujours explicite (CDC annexe C.6) ; seul `System` est pris en charge (ADR 0008).
        context: ExecContext,
        request: FilesRequest,
    },
    /// Ouvre la jambe agent d'une session du relais (terminal, bureau).
    OpenChannel {
        relay: RelayOpen,
        params: ChannelParams,
    },
    /// Ferme une session du relais côté agent.
    CloseChannel {
        session_id: SessionId,
    },
    UpdateAgent(AgentUpdate),
    #[serde(other)]
    Unknown,
}

/// De l'agent vers le serveur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentMessage {
    Pong {
        seq: u64,
    },
    /// Réponse à une demande, ou envoi spontané (au démarrage, après un changement notable).
    Inventory {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        request_id: Option<RequestId>,
        inventory: Box<Inventory>,
    },
    CommandOutput(CommandOutput),
    CommandFinished(CommandFinished),
    EventLogPage {
        request_id: RequestId,
        page: EventLogPage,
    },
    WindowsUpdates {
        request_id: RequestId,
        updates: Vec<WindowsUpdate>,
    },
    WindowsUpdatesInstalled(InstallUpdatesResult),
    /// Avancement d'un déploiement de paquet (téléchargement, vérification, installation).
    PackageProgress {
        deployment_id: DeploymentId,
        stage: PackageStage,
    },
    PackageResult(PackageResult),
    FileTransferResult(FileTransferResult),
    FilesResponse {
        request_id: RequestId,
        response: FilesResponse,
    },
    /// La jambe agent n'a pas pu s'ouvrir (consentement refusé, capture indisponible…).
    ChannelRefused {
        session_id: SessionId,
        reason: ChannelRefusal,
    },
    UpdateStatus(UpdateStatus),
    /// L'utilisateur du poste demande de l'aide (lot 13, envoi spontané ; [`crate::help`]). Un
    /// serveur antérieur le lit comme [`AgentMessage::Unknown`] et l'ignore.
    HelpRequest(HelpRequest),
    /// Erreur sur une demande identifiée, ou ordre inconnu de cet agent.
    Error {
        correlation: Correlation,
        error: AgentError,
    },
    #[serde(other)]
    Unknown,
}

impl AgentMessage {
    /// Demande dont ce message est la réponse finale ; `None` pour un envoi spontané ou un simple
    /// avancement (la vraie réponse suit). Le `match` est exhaustif : une variante ajoutée au
    /// protocole doit dire ici à quoi elle répond.
    pub fn answers(&self) -> Option<Correlation> {
        match self {
            Self::Inventory { request_id, .. } => request_id.map(Correlation::Request),
            Self::EventLogPage { request_id, .. }
            | Self::WindowsUpdates { request_id, .. }
            | Self::FilesResponse { request_id, .. } => Some(Correlation::Request(*request_id)),
            Self::CommandFinished(finished) => Some(Correlation::Job(finished.job_id)),
            Self::WindowsUpdatesInstalled(result) => {
                Some(Correlation::Deployment(result.deployment_id))
            }
            Self::PackageResult(result) => Some(Correlation::Deployment(result.deployment_id)),
            Self::FileTransferResult(result) => Some(Correlation::Transfer(result.transfer_id)),
            Self::ChannelRefused { session_id, .. } => Some(Correlation::Session(*session_id)),
            Self::Error { correlation, .. } => Some(correlation.clone()),
            Self::Pong { .. }
            | Self::CommandOutput(_)
            | Self::PackageProgress { .. }
            | Self::UpdateStatus(_)
            | Self::HelpRequest(_)
            | Self::Unknown => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageStage {
    Downloading,
    Verifying,
    Installing,
    /// Annulation reçue une fois le gestionnaire de paquets lancé (Linux, macOS) : l'interrompre en
    /// pleine écriture abîmerait le système, l'installation se termine et rend sa vraie issue.
    /// Envoyé seulement en réponse à [`ServerMessage::CancelDeployment`].
    StopTooLate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum ChannelRefusal {
    ConsentDenied,
    ConsentTimeout,
    NoInteractiveSession,
    /// Bureau distant demandé sur une session Wayland d'un compositeur non pris en charge (agent
    /// Linux) : seuls GNOME (Mutter) et KDE Plasma (KWin) le sont
    /// (`docs/adr/0025-bureau-distant-wayland.md`) ; ailleurs, une session X11 est requise.
    /// Un agent 0.3 refuse ainsi toute session Wayland (ADR 0009, remplacé).
    WaylandSession,
    Unsupported,
    /// L'assistant de bureau n'a pas pu ouvrir l'affichage de la session (agent Linux, X11 ou
    /// Wayland ; agent macOS) : `DISPLAY` absent ou injoignable, autorisation X refusée, format
    /// d'image non pris en charge, compositeur Wayland qui refuse, PipeWire absent, session verrouillée, assistant sorti
    /// sans compte rendu. `detail` : explication lisible, sans secret (jamais le cookie X).
    DisplayUnavailable {
        cause: DisplayFailure,
        detail: String,
    },
    Failed {
        detail: String,
    },
}

/// Cause d'un [`ChannelRefusal::DisplayUnavailable`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayFailure {
    /// `DISPLAY` absent ou illisible dans l'environnement de la session.
    DisplayInvalid,
    /// Serveur X injoignable (socket absente, connexion refusée).
    DisplayUnreachable,
    /// Le serveur X a refusé la connexion (cookie `XAUTHORITY` absent, périmé ou refusé).
    AuthorizationRefused,
    /// Format d'image du serveur X non pris en charge (profondeur, ordre des octets).
    UnsupportedFormat,
    /// L'assistant s'est arrêté (ou n'a pas répondu) sans rendre compte de son démarrage.
    HelperExited,
    /// L'assistant ne peut pas être lancé sous le compte de l'utilisateur de la session : son
    /// binaire, ou un répertoire au-dessus, ne lui est pas accessible (macOS : répertoire de
    /// l'agent en 0700, recette M2). Vérifié par le service avant le lancement.
    HelperLaunchFailed,
    /// macOS : l'autorisation TCC « Enregistrement de l'écran » n'est pas accordée au binaire de
    /// l'agent (`docs/adr/0019-bureau-distant-macos.md`).
    ScreenRecordingDenied,
    /// macOS : l'autorisation TCC « Accessibilité » (clavier et souris) n'est pas accordée au
    /// binaire de l'agent.
    AccessibilityDenied,
    /// Linux, Wayland : le compositeur (Mutter, KWin) a refusé d'ouvrir la capture ou l'injection,
    /// ou ne répond pas sur le bus de session (KDE : autorisation de l'agent absente, paquet
    /// incomplet ; `docs/adr/0025-bureau-distant-wayland.md`).
    CompositorRefused,
    /// Linux, Wayland : l'image de l'écran arrive par PipeWire, absent du poste (bibliothèque
    /// `libpipewire-0.3`) ou injoignable dans la session.
    PipewireUnavailable,
    /// Linux, Wayland (GNOME) : la session est verrouillée ; GNOME interdit tout partage d'écran
    /// tant qu'elle l'est. L'agent ne la déverrouille pas.
    SessionLocked,
    /// Autre cause ; aussi toute cause inconnue de cette version.
    #[serde(other)]
    Other,
}

/// Ce à quoi se rapporte une erreur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum Correlation {
    Request(RequestId),
    Job(JobId),
    Deployment(DeploymentId),
    Session(SessionId),
    Transfer(TransferId),
    /// Mise à jour de l'agent, désignée par la version proposée.
    Update(String),
    /// Ordre que l'agent ne connaît pas ou ne sait pas traiter.
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentError {
    pub code: AgentErrorCode,
    /// Explication lisible, sans donnée sensible.
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentErrorCode {
    /// Fonction absente sur ce système ou dans cette version de l'agent.
    Unsupported,
    InvalidRequest,
    NotFound,
    AccessDenied,
    Busy,
    Internal,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{ExecContext, Shell};
    use crate::eventlog::{EventLogFilter, EventLogName};

    #[test]
    fn un_ordre_inconnu_est_lu_sans_couper_la_connexion() {
        let json = serde_json::json!({"type": "ordre_de_demain", "x": 1});
        assert_eq!(
            serde_json::from_value::<ServerMessage>(json).expect("lecture"),
            ServerMessage::Unknown
        );
        let json = serde_json::json!({"type": "rapport_de_demain"});
        assert_eq!(
            serde_json::from_value::<AgentMessage>(json).expect("lecture"),
            AgentMessage::Unknown
        );
    }

    #[test]
    fn les_ordres_portent_leur_type() {
        let order = ServerMessage::RunCommand(RunCommand {
            job_id: JobId::new_random(),
            shell: Shell::PowerShell,
            context: ExecContext::System,
            script: "Get-Date".into(),
            timeout_secs: 30,
            max_output_bytes: 65_536,
            parameters: Vec::new(),
        });
        let json = serde_json::to_value(&order).expect("json");
        assert_eq!(json["type"], "run_command");
        assert_eq!(json["context"], "system");
        assert_eq!(
            serde_json::from_value::<ServerMessage>(json).expect("lecture"),
            order
        );

        let query = ServerMessage::EventLogQuery {
            request_id: RequestId::new_random(),
            query: EventLogQuery {
                log: EventLogName::System,
                filter: EventLogFilter::default(),
                page_size: 50,
                cursor: None,
            },
        };
        let json = serde_json::to_value(&query).expect("json");
        assert_eq!(json["type"], "event_log_query");
        assert_eq!(
            serde_json::from_value::<ServerMessage>(json).expect("lecture"),
            query
        );
    }

    #[test]
    fn une_erreur_dit_a_quoi_elle_se_rapporte() {
        let request = RequestId::new_random();
        let message = AgentMessage::Error {
            correlation: Correlation::Request(request),
            error: AgentError {
                code: AgentErrorCode::Unsupported,
                message: "pas de journaux".into(),
            },
        };
        let json = serde_json::to_value(&message).expect("json");
        assert_eq!(
            json["correlation"],
            serde_json::json!({"kind": "request", "id": request})
        );
        assert_eq!(json["error"]["code"], "unsupported");
        assert_eq!(
            serde_json::from_value::<AgentMessage>(json).expect("lecture"),
            message
        );

        let json = serde_json::to_value(Correlation::None).expect("json");
        assert_eq!(json, serde_json::json!({"kind": "none"}));

        let json = serde_json::to_value(Correlation::Update("0.2.0".into())).expect("json");
        assert_eq!(json, serde_json::json!({"kind": "update", "id": "0.2.0"}));
        let transfer = TransferId::new_random();
        let json = serde_json::to_value(Correlation::Transfer(transfer)).expect("json");
        assert_eq!(
            json,
            serde_json::json!({"kind": "transfer", "id": transfer})
        );
    }

    #[test]
    fn un_refus_de_canal_s_encode() {
        let message = AgentMessage::ChannelRefused {
            session_id: SessionId::new_random(),
            reason: ChannelRefusal::ConsentDenied,
        };
        let json = serde_json::to_value(&message).expect("json");
        assert_eq!(
            json["reason"],
            serde_json::json!({"reason": "consent_denied"})
        );
        assert_eq!(
            serde_json::from_value::<AgentMessage>(json).expect("lecture"),
            message
        );
    }

    #[test]
    fn l_affichage_indisponible_a_son_motif_et_sa_cause() {
        // La console reconnaît le motif dans la trame de fin du relais (`display_unavailable`) ;
        // la cause et le détail vont au journal d'audit (`channel.refused`).
        let refusal = ChannelRefusal::DisplayUnavailable {
            cause: DisplayFailure::AuthorizationRefused,
            detail: "DISPLAY=:0 : No protocol specified".into(),
        };
        let json = serde_json::to_value(&refusal).expect("json");
        assert_eq!(
            json,
            serde_json::json!({
                "reason": "display_unavailable",
                "cause": "authorization_refused",
                "detail": "DISPLAY=:0 : No protocol specified",
            })
        );
        assert_eq!(
            serde_json::from_value::<ChannelRefusal>(json).expect("lecture"),
            refusal
        );
        // Une cause d'une version future reste lisible.
        let future = serde_json::json!({
            "reason": "display_unavailable",
            "cause": "cause_de_demain",
            "detail": "x",
        });
        assert_eq!(
            serde_json::from_value::<ChannelRefusal>(future).expect("lecture"),
            ChannelRefusal::DisplayUnavailable {
                cause: DisplayFailure::Other,
                detail: "x".into(),
            }
        );
    }

    #[test]
    fn les_causes_propres_a_macos_et_a_wayland_ont_leur_libelle() {
        for (cause, label) in [
            (
                DisplayFailure::ScreenRecordingDenied,
                "screen_recording_denied",
            ),
            (DisplayFailure::AccessibilityDenied, "accessibility_denied"),
            (DisplayFailure::HelperLaunchFailed, "helper_launch_failed"),
            (DisplayFailure::CompositorRefused, "compositor_refused"),
            (DisplayFailure::PipewireUnavailable, "pipewire_unavailable"),
            (DisplayFailure::SessionLocked, "session_locked"),
        ] {
            let refusal = ChannelRefusal::DisplayUnavailable {
                cause,
                detail: "x".into(),
            };
            let json = serde_json::to_value(&refusal).expect("json");
            assert_eq!(json["cause"], label);
            assert_eq!(
                serde_json::from_value::<ChannelRefusal>(json).expect("lecture"),
                refusal
            );
        }
    }

    #[test]
    fn le_refus_wayland_a_son_motif_stable() {
        // La console reconnaît ce motif dans la trame de fin du relais (`wayland_session`).
        let json = serde_json::to_value(ChannelRefusal::WaylandSession).expect("json");
        assert_eq!(json, serde_json::json!({"reason": "wayland_session"}));
    }

    #[test]
    fn les_operations_sur_les_fichiers_font_l_aller_retour() {
        use crate::files::{FilesError, FilesErrorCode};

        let request_id = RequestId::new_random();
        let order = ServerMessage::FilesRequest {
            request_id,
            context: ExecContext::System,
            request: FilesRequest::List {
                path: Some(r"C:\Users".into()),
            },
        };
        let json = serde_json::to_value(&order).expect("json");
        assert_eq!(json["type"], "files_request");
        assert_eq!(json["request"]["op"], "list");
        assert_eq!(
            serde_json::from_value::<ServerMessage>(json).expect("lecture"),
            order
        );

        let reply = AgentMessage::FilesResponse {
            request_id,
            response: FilesResponse::Failed(FilesError::new(
                FilesErrorCode::NotFound,
                "introuvable",
            )),
        };
        let json = serde_json::to_value(&reply).expect("json");
        assert_eq!(json["type"], "files_response");
        assert_eq!(json["response"]["result"], "failed");
        assert_eq!(json["response"]["code"], "not_found");
        assert_eq!(
            serde_json::from_value::<AgentMessage>(json).expect("lecture"),
            reply
        );
    }
}
