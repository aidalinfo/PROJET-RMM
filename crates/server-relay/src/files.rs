//! Sessions de transfert de fichiers (lot 6 ; `docs/adr/0008-transfert-de-fichiers.md`).
//!
//! Un transfert = une session de nature `Files`, ouverte par `StartFileTransfer` (et non
//! `OpenChannel`) : l'agent ouvre sa jambe, annonce `Ready`, les octets passent en trames `Data`,
//! l'agent conclut par `Done` ou `Failed` sur le relais et par `FileTransferResult` sur son canal de
//! contrôle. Ce qui change par rapport à un terminal ou un bureau :
//!
//! - **un seul spectateur**, et **aucune trame perdue** : le flux de l'agent passe par une file
//!   bornée vers ce spectateur (contre-pression jusqu'à l'agent), jamais par la diffusion qui saute
//!   les trames d'un spectateur lent ; ce qui part avant l'arrivée du spectateur l'attend ;
//! - le **sens** des données est imposé : du spectateur seulement vers le poste, de l'agent
//!   seulement depuis le poste ; les contrôles sont vérifiés par rôle ([`FilesControl::parse_from`]) ;
//! - le départ du spectateur termine la session (l'agent garde son fichier temporaire pour une
//!   reprise, sous le même `transfer_id`, dans une nouvelle session) ;
//! - l'audit de fin est **un transfert** : `file.upload` ou `file.download`, avec chemin, taille,
//!   empreinte, statut et durée, d'après le résultat rendu par l'agent.

use std::sync::Mutex;
use std::time::Duration;

use rmm_protocol::files::{
    FileDigest, FileTransfer, FileTransferResult, TransferDirection, TransferStatus,
};
use rmm_protocol::ids::{SessionId, TransferId};
use rmm_protocol::messages::{AgentMessage, Correlation};
use rmm_protocol::relay::RelayOpen;
use serde_json::{Value, json};

/// Trames de l'agent en attente vers le spectateur d'un transfert (contre-pression au-delà).
pub(crate) const FILES_BACKLOG: usize = 64;
/// Trames du spectateur en attente vers l'agent d'un transfert (contre-pression au-delà).
pub(crate) const FILES_AGENT_INBOX: usize = 16;
/// Délai laissé à l'agent pour rendre `FileTransferResult` une fois la session finie.
pub(crate) const RESULT_GRACE: Duration = Duration::from_secs(10);

/// Ce que l'API demande de transférer (le relais y ajoute sa jambe).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferSpec {
    pub transfer_id: TransferId,
    pub direction: TransferDirection,
    /// Chemin absolu sur le poste, déjà vérifié par l'API (règles lexicales du protocole).
    pub remote_path: String,
    /// Vers le poste : taille et empreinte attendues.
    pub expected: Option<FileDigest>,
    pub resume_from: u64,
    pub overwrite: bool,
    /// Technicien qui demande le transfert, transmis à l'agent (affiché à l'utilisateur du poste).
    pub operator_name: String,
}

impl TransferSpec {
    pub(crate) fn order(&self, relay: RelayOpen) -> FileTransfer {
        FileTransfer {
            transfer_id: self.transfer_id,
            direction: self.direction,
            remote_path: self.remote_path.clone(),
            expected: self.expected,
            resume_from: self.resume_from,
            overwrite: self.overwrite,
            context: rmm_protocol::command::ExecContext::System,
            relay,
            operator_name: self.operator_name.clone(),
        }
    }

    pub(crate) fn details(&self) -> Value {
        json!({
            "transfer_id": self.transfer_id,
            "direction": direction_name(self.direction),
            "path": self.remote_path,
            "size": self.expected.map(|digest| digest.size),
            "sha256": self.expected.map(|digest| hex(&digest.sha256)),
            "resume_from": self.resume_from,
            "overwrite": self.overwrite,
            "context": "system",
        })
    }
}

fn direction_name(direction: TransferDirection) -> &'static str {
    match direction {
        TransferDirection::ToAgent => "to_agent",
        TransferDirection::FromAgent => "from_agent",
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Issue d'un transfert, telle que l'agent l'a rendue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TransferOutcome {
    Status(TransferStatus),
    /// Ordre refusé par l'agent (`AgentMessage::Error`, agent sans transfert de fichiers…).
    AgentError(String),
}

/// État d'un transfert dans sa session.
#[derive(Debug)]
pub(crate) struct TransferState {
    pub spec: TransferSpec,
    pub outcome: Mutex<Option<TransferOutcome>>,
}

impl TransferState {
    pub(crate) fn new(spec: TransferSpec) -> Self {
        Self {
            spec,
            outcome: Mutex::new(None),
        }
    }

    fn outcome(&self) -> Option<TransferOutcome> {
        self.outcome
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn has_outcome(&self) -> bool {
        self.outcome().is_some()
    }

    /// Retient l'issue rendue par l'agent ; rend le motif de fin de session.
    pub(crate) fn record(&self, outcome: TransferOutcome) -> String {
        let reason = match &outcome {
            TransferOutcome::Status(TransferStatus::Completed { .. }) => "transfert terminé",
            TransferOutcome::Status(TransferStatus::Interrupted { .. }) => "transfert interrompu",
            TransferOutcome::Status(_) | TransferOutcome::AgentError(_) => "transfert en échec",
        };
        *self
            .outcome
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(outcome);
        reason.to_owned()
    }

    /// Action d'audit du transfert.
    pub(crate) fn audit_action(&self) -> &'static str {
        match self.spec.direction {
            TransferDirection::ToAgent => "file.upload",
            TransferDirection::FromAgent => "file.download",
        }
    }

    /// Le transfert a-t-il abouti ? Envoi : l'agent a vérifié l'empreinte du fichier reçu.
    /// Récupération : l'agent a tout envoyé **et** un navigateur était là pour que le serveur le lui
    /// transmette (`viewer_joined`) ; sans lui, rien n'est parti du serveur.
    pub(crate) fn succeeded(&self, viewer_joined: bool) -> bool {
        let completed = matches!(
            self.outcome(),
            Some(TransferOutcome::Status(TransferStatus::Completed { .. }))
        );
        completed && (self.spec.direction == TransferDirection::ToAgent || viewer_joined)
    }

    /// Détails d'audit de la fin : ce qui était demandé, et ce que l'agent a rendu.
    ///
    /// Récupération (`from_agent`) achevée par l'agent : `status` reste `completed` (ce que l'agent
    /// rapporte), et `delivery` dit ce que le serveur sait de plus, sans le dépasser (ADR 0008) :
    /// `sent_by_server_unconfirmed` (le serveur a transmis le fichier au navigateur, qui n'en
    /// accuse pas réception : la réception complète côté navigateur n'est pas prouvée) ou
    /// `not_sent` (aucun navigateur n'est venu le chercher).
    pub(crate) fn audit_details(&self, viewer_joined: bool) -> Value {
        let mut details = self.spec.details();
        let (status, extra) = match self.outcome() {
            Some(TransferOutcome::Status(TransferStatus::Completed { digest })) => (
                "completed",
                json!({ "size": digest.size, "sha256": hex(&digest.sha256) }),
            ),
            Some(TransferOutcome::Status(TransferStatus::IntegrityError)) => {
                ("integrity_error", json!({}))
            }
            Some(TransferOutcome::Status(TransferStatus::Interrupted { received })) => {
                ("interrupted", json!({ "received": received }))
            }
            Some(TransferOutcome::Status(TransferStatus::Failed { reason, code })) => {
                ("failed", json!({ "error": reason, "error_code": code }))
            }
            Some(TransferOutcome::AgentError(message)) => ("refused", json!({ "error": message })),
            None => ("unknown", json!({})),
        };
        details["status"] = json!(status);
        if self.spec.direction == TransferDirection::FromAgent && status == "completed" {
            details["delivery"] = json!(if viewer_joined {
                "sent_by_server_unconfirmed"
            } else {
                "not_sent"
            });
        }
        if let (Some(target), Some(extra)) = (details.as_object_mut(), extra.as_object()) {
            for (key, value) in extra {
                target.insert(key.clone(), value.clone());
            }
        }
        details
    }
}

/// Issue du transfert `transfer_id` porté par la session `session_id`, si `message` la porte.
///
/// Une reprise ouvre une nouvelle session sous le même `transfer_id` pendant que l'exécution
/// supplantée rend encore son résultat (`interrupted`) : ce résultat-là, qui nomme son ancienne
/// session, n'est pas celui de la reprise (il fermerait la nouvelle session avant l'arrivée de son
/// agent et de son spectateur). Un résultat sans session (agent antérieur) est attribué au seul
/// `transfer_id`.
pub(crate) fn outcome_of(
    message: &AgentMessage,
    transfer_id: TransferId,
    session_id: SessionId,
) -> Option<TransferOutcome> {
    match message {
        AgentMessage::FileTransferResult(FileTransferResult {
            transfer_id: id,
            session_id: from,
            status,
        }) if *id == transfer_id && from.is_none_or(|from| from == session_id) => {
            Some(TransferOutcome::Status(status.clone()))
        }
        AgentMessage::Error {
            correlation: Correlation::Transfer(id),
            error,
        } if *id == transfer_id => Some(TransferOutcome::AgentError(error.message.clone())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rmm_protocol::messages::{AgentError, AgentErrorCode};

    fn spec(direction: TransferDirection) -> TransferSpec {
        TransferSpec {
            transfer_id: TransferId::new_random(),
            direction,
            remote_path: "/tmp/a.bin".into(),
            expected: Some(FileDigest {
                size: 3,
                sha256: [0xab; 32],
            }),
            resume_from: 0,
            overwrite: false,
            operator_name: "tech@exemple.fr".into(),
        }
    }

    #[test]
    fn l_issue_d_un_transfert_est_reconnue_et_auditee() {
        let state = TransferState::new(spec(TransferDirection::ToAgent));
        let id = state.spec.transfer_id;
        assert_eq!(state.audit_action(), "file.upload");
        let session = SessionId::new_random();
        let other = AgentMessage::FileTransferResult(FileTransferResult {
            transfer_id: TransferId::new_random(),
            session_id: Some(session),
            status: TransferStatus::IntegrityError,
        });
        assert_eq!(outcome_of(&other, id, session), None);
        // Résultat de l'exécution supplantée par une reprise : il nomme son ancienne session.
        let superseded = AgentMessage::FileTransferResult(FileTransferResult {
            transfer_id: id,
            session_id: Some(SessionId::new_random()),
            status: TransferStatus::Interrupted { received: 1 },
        });
        assert_eq!(outcome_of(&superseded, id, session), None);
        // Agent antérieur au champ : attribution au transfert.
        let legacy = AgentMessage::FileTransferResult(FileTransferResult {
            transfer_id: id,
            session_id: None,
            status: TransferStatus::IntegrityError,
        });
        assert!(outcome_of(&legacy, id, session).is_some());
        let done = AgentMessage::FileTransferResult(FileTransferResult {
            transfer_id: id,
            session_id: Some(session),
            status: TransferStatus::Completed {
                digest: FileDigest {
                    size: 3,
                    sha256: [0xcd; 32],
                },
            },
        });
        let outcome = outcome_of(&done, id, session).expect("issue");
        assert_eq!(state.record(outcome), "transfert terminé");
        assert!(state.succeeded(true));
        assert!(
            state.succeeded(false),
            "envoi : l'agent a vérifié l'empreinte"
        );
        let details = state.audit_details(true);
        assert_eq!(details["status"], "completed");
        assert!(
            details.get("delivery").is_none(),
            "envoi : rien à qualifier"
        );
        assert_eq!(details["path"], "/tmp/a.bin");
        assert_eq!(details["direction"], "to_agent");
        assert_eq!(details["sha256"], "cd".repeat(32));
        assert_eq!(details["size"], 3);
    }

    #[test]
    fn un_refus_de_l_agent_est_une_issue() {
        let state = TransferState::new(spec(TransferDirection::FromAgent));
        let id = state.spec.transfer_id;
        assert_eq!(state.audit_action(), "file.download");
        let refused = AgentMessage::Error {
            correlation: Correlation::Transfer(id),
            error: AgentError {
                code: AgentErrorCode::Unsupported,
                message: "transfert de fichiers : non pris en charge".into(),
            },
        };
        let outcome = outcome_of(&refused, id, SessionId::new_random()).expect("issue");
        assert_eq!(state.record(outcome), "transfert en échec");
        assert!(!state.succeeded(true));
        let details = state.audit_details(true);
        assert_eq!(details["status"], "refused");
        assert!(details.get("delivery").is_none());
    }

    /// ADR 0008 : une récupération achevée par l'agent garde `status: completed` (rétrocompatible)
    /// et dit ce que le serveur sait de la livraison au navigateur, sans le dépasser.
    #[test]
    fn une_recuperation_achevee_dit_ce_que_le_serveur_sait_de_la_livraison() {
        let state = TransferState::new(spec(TransferDirection::FromAgent));
        let id = state.spec.transfer_id;
        let session = SessionId::new_random();
        let done = AgentMessage::FileTransferResult(FileTransferResult {
            transfer_id: id,
            session_id: Some(session),
            status: TransferStatus::Completed {
                digest: FileDigest {
                    size: 3,
                    sha256: [0xcd; 32],
                },
            },
        });
        state.record(outcome_of(&done, id, session).expect("issue"));

        let sent = state.audit_details(true);
        assert_eq!(sent["status"], "completed");
        assert_eq!(sent["delivery"], "sent_by_server_unconfirmed");
        assert!(state.succeeded(true));

        let lost = state.audit_details(false);
        assert_eq!(lost["status"], "completed");
        assert_eq!(lost["delivery"], "not_sent");
        assert!(!state.succeeded(false), "rien n'est parti du serveur");
    }
}
