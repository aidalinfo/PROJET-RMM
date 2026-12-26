//! Ce qui est commun aux deux jambes : messages WebSocket abstraits (chaque jambe arrive par une
//! pile différente : tungstenite sur l'écouteur agents, axum sur l'écouteur opérateur), lecture du
//! `RelayHello`, contrôle des trames.

use std::fmt::Display;
use std::time::Duration;

use bytes::Bytes;
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use rmm_protocol::desktop::{DesktopControl, DesktopControlError, VideoFrameHeader};
use rmm_protocol::files::{FilesControl, FilesControlError, TransferDirection};
use rmm_protocol::relay::{
    ChannelKind, LegRole, RELAY_PROTOCOL_VERSION, RelayFrame, RelayHello, TerminalControl,
};

/// Message WebSocket reçu d'une jambe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    Text(String),
    Binary(Bytes),
    Close,
    /// Ping, pong : traités par la pile WebSocket.
    Other,
}

/// Message WebSocket envoyé à une jambe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outgoing {
    Binary(Bytes),
    Close { code: u16, reason: String },
}

/// Codes de fermeture WebSocket (RFC 6455 §7.4.1).
pub mod close_code {
    pub const NORMAL: u16 = 1000;
    pub const PROTOCOL: u16 = 1002;
    pub const POLICY: u16 = 1008;
    pub const TOO_BIG: u16 = 1009;
    /// Erreur du serveur (journal d'audit indisponible…).
    pub const INTERNAL: u16 = 1011;
}

/// Taille maximale d'un `RelayHello`.
const MAX_HELLO_BYTES: usize = 4096;
/// Longueur maximale d'un motif de fermeture relayé.
const MAX_REASON_CHARS: usize = 120;

/// Pourquoi une jambe est refusée ou coupée. Le texte part dans la trame de fermeture : il ne dit
/// rien de l'état interne du relais.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Refusal {
    pub code: u16,
    pub reason: &'static str,
}

impl Refusal {
    pub(crate) const fn policy(reason: &'static str) -> Self {
        Self {
            code: close_code::POLICY,
            reason,
        }
    }

    pub(crate) const fn protocol(reason: &'static str) -> Self {
        Self {
            code: close_code::PROTOCOL,
            reason,
        }
    }
}

/// Lit la première trame d'une jambe : un `RelayHello` en JSON, dans le délai.
pub(crate) async fn read_hello<S, E>(
    socket: &mut S,
    timeout: Duration,
    role: LegRole,
) -> Result<RelayHello, Refusal>
where
    S: Stream<Item = Result<Incoming, E>> + Unpin,
    E: Display,
{
    let first = tokio::time::timeout(timeout, async {
        loop {
            match socket.next().await {
                Some(Ok(Incoming::Text(text))) => return Ok(text),
                Some(Ok(Incoming::Other)) => continue,
                Some(Ok(Incoming::Binary(_))) => {
                    return Err(Refusal::protocol("RelayHello attendu en premier"));
                }
                Some(Ok(Incoming::Close)) | None => {
                    return Err(Refusal::protocol("jambe fermée avant RelayHello"));
                }
                Some(Err(error)) => {
                    tracing::debug!(%error, "jambe du relais en erreur avant RelayHello");
                    return Err(Refusal::protocol("jambe fermée avant RelayHello"));
                }
            }
        }
    })
    .await
    .map_err(|_| Refusal::policy("RelayHello non reçu dans le délai"))??;
    if first.len() > MAX_HELLO_BYTES {
        return Err(Refusal::protocol("RelayHello trop grand"));
    }
    let hello: RelayHello =
        serde_json::from_str(&first).map_err(|_| Refusal::protocol("RelayHello illisible"))?;
    if hello.relay_protocol_version != RELAY_PROTOCOL_VERSION {
        return Err(Refusal::protocol("version du relais non prise en charge"));
    }
    if hello.role != role {
        return Err(Refusal::policy(
            "rôle de jambe inattendu sur ce point d'entrée",
        ));
    }
    Ok(hello)
}

/// Envoie la fermeture et l'ignore si la jambe est déjà partie.
pub(crate) async fn close<S>(socket: &mut S, code: u16, reason: &str)
where
    S: Sink<Outgoing> + Unpin,
    S::Error: Display,
{
    let frame = Outgoing::Close {
        code,
        reason: truncate(reason),
    };
    if let Err(error) = socket.send(frame).await {
        tracing::debug!(%error, "fermeture d'une jambe déjà partie");
    }
}

/// Envoie au navigateur la trame `Close` du relais (motif lisible), puis ferme le WebSocket.
pub(crate) async fn end<S>(socket: &mut S, code: u16, reason: &str)
where
    S: Sink<Outgoing> + Unpin,
    S::Error: Display,
{
    let frame = Bytes::from(RelayFrame::Close(truncate(reason)).encode());
    if let Err(error) = socket.send(Outgoing::Binary(frame)).await {
        tracing::debug!(%error, "trame de fin non remise");
    }
    close(socket, code, reason).await;
}

pub(crate) fn truncate(reason: &str) -> String {
    reason.chars().take(MAX_REASON_CHARS).collect()
}

/// Ce qu'il faut faire d'une trame reçue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// À relayer telle quelle vers l'autre côté.
    Forward,
    /// Fin de session demandée, avec son motif.
    Close(String),
}

const TAG_DATA: u8 = 0;

/// Contrôle une trame venue de la jambe `from` d'une session de nature `kind`.
///
/// Terminal : les données passent sans copie ni analyse ; un spectateur ne peut envoyer qu'un
/// redimensionnement de taille plausible, l'agent que la fin du processus.
///
/// Bureau : les données ne viennent que de l'agent et commencent par un en-tête vidéo lisible ;
/// chaque message de contrôle doit être lisible, dans ses bornes et émis par la bonne jambe
/// ([`DesktopControl::parse_from`]) : un spectateur ne peut pas se faire passer pour l'agent.
///
/// Fichiers (`direction`, sens du transfert) : les données ne vont que dans le sens du transfert
/// (du spectateur vers le poste, ou de l'agent depuis le poste) ; chaque contrôle doit être lisible
/// et émis par la bonne jambe ([`FilesControl::parse_from`]).
pub(crate) fn check_frame(
    kind: ChannelKind,
    direction: Option<TransferDirection>,
    from: LegRole,
    bytes: &[u8],
) -> Result<Verdict, Refusal> {
    if bytes.len() > rmm_protocol::MAX_RELAY_FRAME_BYTES {
        return Err(Refusal {
            code: close_code::TOO_BIG,
            reason: "trame du relais trop grande",
        });
    }
    if bytes.first() == Some(&TAG_DATA) {
        return match kind {
            ChannelKind::Desktop => check_desktop_data(from, &bytes[1..]),
            ChannelKind::Files => check_files_data(direction, from),
            ChannelKind::Terminal => Ok(Verdict::Forward),
        };
    }
    match RelayFrame::decode(bytes) {
        Err(_) => Err(Refusal::protocol("trame du relais illisible")),
        Ok(RelayFrame::Data(_)) => Ok(Verdict::Forward),
        Ok(RelayFrame::Close(reason)) => Ok(Verdict::Close(truncate(&reason))),
        Ok(RelayFrame::Control(json)) => match kind {
            ChannelKind::Terminal => check_terminal_control(from, &json),
            ChannelKind::Desktop => check_desktop_control(from, &json),
            ChannelKind::Files => match FilesControl::parse_from(&json, from) {
                Ok(_) => Ok(Verdict::Forward),
                Err(FilesControlError::WrongLeg) => {
                    Err(Refusal::policy("contrôle non autorisé pour cette jambe"))
                }
                Err(FilesControlError::Unreadable) => {
                    Err(Refusal::protocol("contrôle de fichiers illisible"))
                }
            },
        },
    }
}

fn check_files_data(
    direction: Option<TransferDirection>,
    from: LegRole,
) -> Result<Verdict, Refusal> {
    match (direction, from) {
        (Some(TransferDirection::ToAgent), LegRole::Viewer)
        | (Some(TransferDirection::FromAgent), LegRole::Agent) => Ok(Verdict::Forward),
        _ => Err(Refusal::policy("données à contresens du transfert")),
    }
}

fn check_desktop_data(from: LegRole, payload: &[u8]) -> Result<Verdict, Refusal> {
    match from {
        LegRole::Viewer => Err(Refusal::policy("image refusée d'un spectateur")),
        LegRole::Agent => VideoFrameHeader::decode(payload)
            .map(|_| Verdict::Forward)
            .map_err(|_| Refusal::protocol("trame vidéo illisible")),
    }
}

fn check_desktop_control(from: LegRole, json: &[u8]) -> Result<Verdict, Refusal> {
    match DesktopControl::parse_from(json, from) {
        Ok(_) => Ok(Verdict::Forward),
        Err(DesktopControlError::WrongLeg) => {
            Err(Refusal::policy("contrôle non autorisé pour cette jambe"))
        }
        Err(DesktopControlError::OutOfBounds(_)) => {
            Err(Refusal::protocol("contrôle de bureau hors bornes"))
        }
        Err(DesktopControlError::Unreadable) => {
            Err(Refusal::protocol("contrôle de bureau illisible"))
        }
    }
}

/// Bornes d'un terminal.
const MAX_TERMINAL_DIMENSION: u16 = 1000;

fn check_terminal_control(from: LegRole, json: &[u8]) -> Result<Verdict, Refusal> {
    let control: TerminalControl = serde_json::from_slice(json)
        .map_err(|_| Refusal::protocol("contrôle de terminal illisible"))?;
    match (from, control) {
        (LegRole::Viewer, TerminalControl::Resize { cols, rows })
            if valid_dimension(cols) && valid_dimension(rows) =>
        {
            Ok(Verdict::Forward)
        }
        (LegRole::Viewer, TerminalControl::Resize { .. }) => {
            Err(Refusal::protocol("taille de terminal invalide"))
        }
        (LegRole::Agent, TerminalControl::Exited { .. }) => Ok(Verdict::Forward),
        (LegRole::Viewer, TerminalControl::Exited { .. })
        | (LegRole::Agent, TerminalControl::Resize { .. }) => {
            Err(Refusal::policy("contrôle non autorisé pour cette jambe"))
        }
    }
}

pub(crate) fn valid_dimension(value: u16) -> bool {
    (1..=MAX_TERMINAL_DIMENSION).contains(&value)
}

#[cfg(test)]
#[path = "../../protocol/tests/fuzz/mod.rs"]
mod fuzz;

#[cfg(test)]
mod tests {
    use rmm_protocol::ids::SessionId;

    use super::*;

    fn control(value: serde_json::Value) -> Vec<u8> {
        RelayFrame::Control(serde_json::to_vec(&value).expect("json")).encode()
    }

    #[test]
    fn un_spectateur_ne_peut_que_redimensionner() {
        let resize = control(serde_json::json!({"type": "resize", "cols": 120, "rows": 40}));
        assert_eq!(
            check_frame(ChannelKind::Terminal, None, LegRole::Viewer, &resize),
            Ok(Verdict::Forward)
        );
        assert!(check_frame(ChannelKind::Terminal, None, LegRole::Agent, &resize).is_err());

        let exited = control(serde_json::json!({"type": "exited", "exit_code": 0}));
        assert!(check_frame(ChannelKind::Terminal, None, LegRole::Viewer, &exited).is_err());
        assert_eq!(
            check_frame(ChannelKind::Terminal, None, LegRole::Agent, &exited),
            Ok(Verdict::Forward)
        );

        let huge = control(serde_json::json!({"type": "resize", "cols": 0, "rows": 40}));
        assert!(check_frame(ChannelKind::Terminal, None, LegRole::Viewer, &huge).is_err());
        let bogus = control(serde_json::json!({"type": "sudo"}));
        assert!(check_frame(ChannelKind::Terminal, None, LegRole::Viewer, &bogus).is_err());
    }

    #[test]
    fn les_donnees_passent_et_la_fin_porte_son_motif() {
        let data = RelayFrame::Data(b"ls\r".to_vec()).encode();
        assert_eq!(
            check_frame(ChannelKind::Terminal, None, LegRole::Viewer, &data),
            Ok(Verdict::Forward)
        );
        let close = RelayFrame::Close("x".repeat(500)).encode();
        assert_eq!(
            check_frame(ChannelKind::Terminal, None, LegRole::Agent, &close),
            Ok(Verdict::Close("x".repeat(MAX_REASON_CHARS)))
        );
        assert!(check_frame(ChannelKind::Terminal, None, LegRole::Agent, &[]).is_err());
        assert!(check_frame(ChannelKind::Terminal, None, LegRole::Agent, &[7, 1]).is_err());
    }

    #[test]
    fn sur_un_bureau_chaque_jambe_n_envoie_que_ce_qui_lui_revient() {
        use rmm_protocol::desktop::{DesktopControl, VideoCodec, VideoFrame};

        let video = RelayFrame::Data(
            VideoFrame {
                header: VideoFrameHeader {
                    codec: VideoCodec::H264,
                    keyframe: true,
                    screen: 0,
                    width: 1920,
                    height: 1080,
                    timestamp_us: 1,
                    input_seq: 0,
                },
                body: vec![0, 0, 0, 1, 0x67],
            }
            .encode(),
        )
        .encode();
        assert_eq!(
            check_frame(ChannelKind::Desktop, None, LegRole::Agent, &video),
            Ok(Verdict::Forward)
        );
        let refusal = check_frame(ChannelKind::Desktop, None, LegRole::Viewer, &video);
        assert_eq!(refusal.map_err(|r| r.code), Err(close_code::POLICY));
        let garbage = RelayFrame::Data(vec![1, 2, 3]).encode();
        assert!(check_frame(ChannelKind::Desktop, None, LegRole::Agent, &garbage).is_err());

        let desktop = |control: DesktopControl| {
            RelayFrame::Control(control.to_json().expect("encodage")).encode()
        };
        let click = desktop(DesktopControl::PointerButton {
            button: rmm_protocol::desktop::MouseButton::Left,
            down: true,
            x: 10,
            y: 10,
            input_seq: 1,
        });
        assert_eq!(
            check_frame(ChannelKind::Desktop, None, LegRole::Viewer, &click),
            Ok(Verdict::Forward)
        );
        assert!(check_frame(ChannelKind::Desktop, None, LegRole::Agent, &click).is_err());
        let stats = desktop(DesktopControl::Stats {
            fps: 30,
            kbps: 1000,
            frames_encoded: 1,
            cpu_permille: 10,
        });
        let forged = check_frame(ChannelKind::Desktop, None, LegRole::Viewer, &stats);
        assert_eq!(forged.map_err(|r| r.code), Err(close_code::POLICY));
        assert_eq!(
            check_frame(ChannelKind::Desktop, None, LegRole::Agent, &stats),
            Ok(Verdict::Forward)
        );
        let bad_key = desktop(DesktopControl::Key {
            code: "Key A; rm".into(),
            down: true,
            input_seq: 2,
            num_lock: None,
        });
        assert!(check_frame(ChannelKind::Desktop, None, LegRole::Viewer, &bad_key).is_err());
        let bogus = control(serde_json::json!({"type": "resize", "cols": 80, "rows": 24}));
        assert!(check_frame(ChannelKind::Desktop, None, LegRole::Viewer, &bogus).is_err());
        // Le terminal garde ses règles : ses données passent sans analyse.
        assert_eq!(
            check_frame(ChannelKind::Terminal, None, LegRole::Viewer, &garbage),
            Ok(Verdict::Forward)
        );
    }

    #[test]
    fn une_trame_plus_grande_que_la_limite_est_refusee() {
        let mut frame = vec![0u8; rmm_protocol::MAX_RELAY_FRAME_BYTES + 1];
        frame[0] = TAG_DATA;
        let refusal = check_frame(ChannelKind::Terminal, None, LegRole::Agent, &frame);
        assert_eq!(refusal.map_err(|r| r.code), Err(close_code::TOO_BIG));
    }

    #[tokio::test]
    async fn le_hello_doit_venir_en_premier_avec_le_bon_role() {
        let hello = RelayHello {
            relay_protocol_version: RELAY_PROTOCOL_VERSION,
            session_id: SessionId::new_random(),
            role: LegRole::Viewer,
            token: "t".into(),
        };
        let text = serde_json::to_string(&hello).expect("json");

        let mut ok = futures_util::stream::iter([Ok::<_, String>(Incoming::Text(text.clone()))]);
        assert_eq!(
            read_hello(&mut ok, Duration::from_secs(1), LegRole::Viewer).await,
            Ok(hello)
        );

        let mut wrong_role = futures_util::stream::iter([Ok::<_, String>(Incoming::Text(text))]);
        assert!(
            read_hello(&mut wrong_role, Duration::from_secs(1), LegRole::Agent)
                .await
                .is_err()
        );

        let mut binary = futures_util::stream::iter([Ok::<_, String>(Incoming::Binary(
            Bytes::from_static(b"\0"),
        ))]);
        assert!(
            read_hello(&mut binary, Duration::from_secs(1), LegRole::Viewer)
                .await
                .is_err()
        );

        let mut silent = futures_util::stream::pending::<Result<Incoming, String>>();
        assert_eq!(
            read_hello(&mut silent, Duration::from_millis(20), LegRole::Viewer)
                .await
                .map_err(|r| r.code),
            Err(close_code::POLICY)
        );
    }

    #[test]
    fn un_transfert_ne_laisse_passer_que_son_sens_et_ses_controles() {
        let data = RelayFrame::Data(vec![1, 2, 3]).encode();
        let to_agent = Some(TransferDirection::ToAgent);
        let from_agent = Some(TransferDirection::FromAgent);
        assert_eq!(
            check_frame(ChannelKind::Files, to_agent, LegRole::Viewer, &data),
            Ok(Verdict::Forward)
        );
        assert!(check_frame(ChannelKind::Files, to_agent, LegRole::Agent, &data).is_err());
        assert_eq!(
            check_frame(ChannelKind::Files, from_agent, LegRole::Agent, &data),
            Ok(Verdict::Forward)
        );
        assert!(check_frame(ChannelKind::Files, from_agent, LegRole::Viewer, &data).is_err());
        assert!(check_frame(ChannelKind::Files, None, LegRole::Viewer, &data).is_err());

        let ready = control(serde_json::json!({"type": "ready", "offset": 0, "size": 3}));
        assert_eq!(
            check_frame(ChannelKind::Files, to_agent, LegRole::Agent, &ready),
            Ok(Verdict::Forward)
        );
        assert!(check_frame(ChannelKind::Files, to_agent, LegRole::Viewer, &ready).is_err());
        let abort = control(serde_json::json!({"type": "abort"}));
        assert_eq!(
            check_frame(ChannelKind::Files, to_agent, LegRole::Viewer, &abort),
            Ok(Verdict::Forward)
        );
        assert!(check_frame(ChannelKind::Files, to_agent, LegRole::Agent, &abort).is_err());
        let bogus = control(serde_json::json!({"type": "inconnu"}));
        assert!(check_frame(ChannelKind::Files, to_agent, LegRole::Viewer, &bogus).is_err());
    }

    /// #73 : le contrôle d'une trame ne panique sur aucune entrée altérée, et ce qu'il laisse passer
    /// respecte le sens et la jambe.
    #[test]
    fn le_controle_des_trames_supporte_les_mutations() {
        let corpus = vec![
            Vec::new(),
            vec![0],
            vec![3, 1],
            vec![2, 0xff],
            RelayFrame::Close("é".repeat(200)).encode(),
            control(serde_json::json!({"type": "resize", "cols": 120, "rows": 40})),
            control(serde_json::json!({"type": "resize", "cols": 0, "rows": 65535})),
            control(serde_json::json!({"type": "exited", "exit_code": 0})),
            control(serde_json::json!({"type": "abort"})),
            control(serde_json::json!({"type": "ready", "offset": 0, "size": 1})),
            control(serde_json::json!({"type": "clipboard", "text": "essai"})),
            control(serde_json::json!({"type": "pointer_move", "x": 1, "y": 2, "input_seq": 3})),
            RelayFrame::Data([[1u8; 24], [0; 24]].concat()).encode(),
        ];
        let directions = [
            None,
            Some(TransferDirection::ToAgent),
            Some(TransferDirection::FromAgent),
        ];
        let summary = fuzz::run("contrôle des jambes", 10_000, &corpus, |input| {
            let mut accepted = false;
            for kind in [
                ChannelKind::Terminal,
                ChannelKind::Desktop,
                ChannelKind::Files,
            ] {
                for direction in directions {
                    for from in [LegRole::Agent, LegRole::Viewer] {
                        let Ok(verdict) = check_frame(kind, direction, from, input) else {
                            continue;
                        };
                        accepted = true;
                        match verdict {
                            Verdict::Close(reason) => {
                                assert!(reason.chars().count() <= MAX_REASON_CHARS);
                            }
                            Verdict::Forward if input.first() == Some(&TAG_DATA) => match kind {
                                ChannelKind::Terminal => {}
                                ChannelKind::Desktop => assert_eq!(from, LegRole::Agent),
                                ChannelKind::Files => assert_eq!(
                                    direction,
                                    Some(match from {
                                        LegRole::Agent => TransferDirection::FromAgent,
                                        LegRole::Viewer => TransferDirection::ToAgent,
                                    })
                                ),
                            },
                            Verdict::Forward => {}
                        }
                    }
                }
            }
            accepted
        });
        assert!(summary.accepted > 0 && summary.accepted < summary.executions);
    }
}
