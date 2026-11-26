//! Transfert de fichiers (lot 6, CDC §6.2).
//!
//! Le contenu passe par un canal [`crate::relay::ChannelKind::Files`] ; le canal de contrôle ne porte
//! que l'ordre et le résultat. Garanties exigées : empreinte vérifiée de bout en bout, reprise ou échec
//! propre, **jamais de fichier partiel à l'emplacement cible** (l'agent écrit dans un fichier
//! temporaire voisin et ne le renomme qu'après vérification).

use serde::{Deserialize, Serialize};

use crate::encoding::hex_sha256;
use crate::ids::TransferId;
use crate::relay::RelayOpen;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferDirection {
    /// Du serveur vers le poste.
    ToAgent,
    /// Du poste vers le serveur.
    FromAgent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileTransfer {
    pub transfer_id: TransferId,
    pub direction: TransferDirection,
    /// Chemin absolu sur le poste.
    pub remote_path: String,
    /// Vers le poste : taille et empreinte attendues. Depuis le poste : absentes (l'agent les donne).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<FileDigest>,
    /// Reprise : octets déjà reçus par la destination.
    #[serde(default)]
    pub resume_from: u64,
    /// Écraser un fichier existant à l'emplacement cible.
    #[serde(default)]
    pub overwrite: bool,
    pub relay: RelayOpen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDigest {
    pub size: u64,
    #[serde(with = "hex_sha256")]
    pub sha256: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum TransferStatus {
    Completed {
        digest: FileDigest,
    },
    /// Empreinte différente de celle attendue : le fichier temporaire est supprimé.
    IntegrityError,
    /// Interrompu : `received` octets sont gardés dans le fichier temporaire pour une reprise.
    Interrupted {
        received: u64,
    },
    Failed {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileTransferResult {
    pub transfer_id: TransferId,
    pub status: TransferStatus,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::SessionId;
    use crate::relay::ChannelKind;

    #[test]
    fn un_ordre_de_transfert_fait_l_aller_retour() {
        let order = FileTransfer {
            transfer_id: TransferId::new_random(),
            direction: TransferDirection::ToAgent,
            remote_path: r"C:\Temp\setup.msi".into(),
            expected: Some(FileDigest {
                size: 500 * 1024 * 1024,
                sha256: [1; 32],
            }),
            resume_from: 0,
            overwrite: false,
            relay: RelayOpen {
                session_id: SessionId::new_random(),
                kind: ChannelKind::Files,
                url: "wss://agents.example/relay".into(),
                token: "jeton-a-usage-unique".into(),
            },
        };
        let json = serde_json::to_value(&order).expect("json");
        assert_eq!(json["relay"]["kind"], "files");
        assert_eq!(
            serde_json::from_value::<FileTransfer>(json).expect("lecture"),
            order
        );
    }
}
