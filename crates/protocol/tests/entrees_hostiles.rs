//! Entrées hostiles du protocole (#73) : fuzzing déterministe des analyseurs, corpus malformé et
//! mémoire allouée. Harnais et réglages : `fuzz/mod.rs`.
//!
//! Propriétés vérifiées à chaque exécution : pas de panique ; ce qui est accepté respecte les bornes
//! écrites et se réencode à l'identique ; la mémoire demandée reste sous un plafond fixe.

#![allow(clippy::expect_used)]

mod fuzz;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::fmt::Debug;

use rmm_protocol::codec::{CodecError, decode, encode};
use rmm_protocol::command::{ParameterValue, ScriptParameter, check_parameters};
use rmm_protocol::desktop::{
    DesktopControl, HelperStartup, JpegTile, MAX_TILES, VideoCodec, VideoFrame, VideoFrameError,
    VideoFrameHeader, decode_tiles, encode_tiles, peek_input_seq, peek_keyframe, set_input_seq,
};
use rmm_protocol::enrollment::is_enrollment_token;
use rmm_protocol::files::FilesControl;
use rmm_protocol::files::path::PathFlavor;
use rmm_protocol::handshake::{
    AgentAuth, AgentHello, Arch, NONCE_LEN, OsFamily, ServerAuth, ServerChallenge,
};
use rmm_protocol::handshake::{AgentCapability, AgentInfo, RejectReason};
use rmm_protocol::help::clean_help_message;
use rmm_protocol::ids::AgentId;
use rmm_protocol::messages::{AgentMessage, ServerMessage};
use rmm_protocol::relay::{LegRole, RelayFrame, RelayHello};
use rmm_protocol::{MAX_CONTROL_FRAME_BYTES, MAX_RELAY_FRAME_BYTES};
use serde::Serialize;
use serde::de::DeserializeOwned;

// ------------------------------------------------------------------ mémoire allouée par le fil

/// Allocateur du système, qui compte ce que **ce fil** demande : les essais tournent en parallèle.
struct Counting;

thread_local! {
    static CURRENT: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: chaque appel est transmis tel quel à `System` ; seuls des compteurs du fil sont ajoutés, et
// ils n'allouent pas (`const`, sans destructeur).
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let current = CURRENT.get().saturating_add(layout.size());
        CURRENT.set(current);
        PEAK.set(PEAK.get().max(current));
        // SAFETY: mêmes obligations que l'appelant.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        CURRENT.set(CURRENT.get().saturating_sub(layout.size()));
        // SAFETY: mêmes obligations que l'appelant.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Pic de mémoire demandé pendant `work`, en octets.
fn peak<T>(work: impl FnOnce() -> T) -> (T, usize) {
    CURRENT.set(0);
    PEAK.set(0);
    let result = work();
    (result, PEAK.get())
}

/// Plafond de mémoire d'une analyse, large et commun à toutes les cibles.
const MEMORY_LIMIT: usize = 3 * 1024 * 1024;

/// Analyse l'entrée sous le plafond de mémoire.
fn bounded<T>(input: &[u8], work: impl FnOnce() -> T) -> T {
    let (result, used) = peak(work);
    assert!(
        used <= MEMORY_LIMIT,
        "{used} octets demandés pour {} reçus",
        input.len()
    );
    result
}

// ------------------------------------------------------------------ corpus

const ID: &str = "00000000-0000-4000-8000-000000000073";

/// Ordres du serveur : au moins un par famille de champs (listes, chemins, dates, étiquettes).
const SERVER_MESSAGES: &[&str] = &[
    r#"{"type":"ping","seq":18446744073709551615}"#,
    r#"{"type":"inventory_request","request_id":"ID"}"#,
    r#"{"type":"run_command","job_id":"ID","shell":"powershell","context":"system","script":"Get-Date","timeout_secs":30,"max_output_bytes":1024,"parameters":[{"name":"Nom","value":"é"}]}"#,
    r#"{"type":"cancel_command","job_id":"ID"}"#,
    r#"{"type":"package_result_recorded","deployment_id":"ID","attempt":2}"#,
    r#"{"type":"event_log_query","request_id":"ID","query":{"log":{"kind":"channel","name":"Essai/Operationnel"},"filter":{"levels":["error"],"providers":["essai"],"event_ids":[1,2],"since":"2026-01-01T00:00:00Z"},"page_size":100,"cursor":{"before_record_id":9}}}"#,
    r#"{"type":"install_windows_updates","deployment_id":"ID","update_ids":["a","b"],"timeout_secs":60}"#,
    r#"{"type":"files_request","request_id":"ID","context":"logged_on_user","request":{"op":"list","path":"C:\\Temp"}}"#,
    r#"{"type":"open_channel","relay":{"session_id":"ID","kind":"terminal","url":"wss://agents.example/relay","token":"essai"},"params":{"kind":"terminal","shell":"cmd","context":"system","cols":80,"rows":24}}"#,
    r#"{"type":"open_channel","relay":{"session_id":"ID","kind":"desktop","url":"wss://agents.example/relay","token":"essai"},"params":{"kind":"desktop","consent":"ask","operator_name":"essai","view_only":true}}"#,
    r#"{"type":"close_channel","session_id":"ID"}"#,
    r#"{"type":"ordre_de_demain","x":[1,{"y":null}]}"#,
];

/// Messages de l'agent.
const AGENT_MESSAGES: &[&str] = &[
    r#"{"type":"pong","seq":1}"#,
    r#"{"type":"inventory","request_id":"ID","inventory":{"collected_at":"2026-01-01T00:00:00Z","hostname":"poste-essai","os":{"family":"windows","name":"Windows 11","version":"24H2","build":"26100","arch":"x86_64"},"hardware":{"cpu_model":"essai","cpu_cores":4,"cpu_threads":8,"memory_bytes":1},"disks":[{"mount_point":"C:","total_bytes":2,"free_bytes":1}],"network":[{"name":"eth0","addresses":["192.0.2.1","2001:db8::1"]}],"logged_on_users":["essai"],"boot_time":"2026-01-01T00:00:00+02:00","software":[{"name":"essai","version":"1.0"}]}}"#,
    r#"{"type":"command_output","job_id":"ID","seq":0,"stream":"stdout","data":"bonjour"}"#,
    r#"{"type":"command_finished","job_id":"ID","status":{"status":"completed","exit_code":-1},"context":"system","started_at":"2026-01-01T00:00:00Z","duration_ms":5,"output_truncated":false}"#,
    r#"{"type":"event_log_page","request_id":"ID","page":{"records":[{"record_id":1,"log":"System","provider":"essai","event_id":7,"level":"warning","time_created":"2026-01-01T00:00:00.123Z","computer":"poste-essai","message":"m","raw_xml":"<Event/>"}],"next_cursor":{"before_record_id":1},"page_size":100}}"#,
    r#"{"type":"windows_updates","request_id":"ID","updates":[{"update_id":"u","revision":1,"title":"t","kb_article_ids":["1"],"is_downloaded":false,"reboot_required":true}]}"#,
    r#"{"type":"package_progress","deployment_id":"ID","stage":"installing"}"#,
    r#"{"type":"files_response","request_id":"ID","response":{"result":"listing","path":"C:\\Temp","entries":[{"name":"a","path":"C:\\Temp\\a","kind":"file","size":1}],"truncated":false}}"#,
    r#"{"type":"channel_refused","session_id":"ID","reason":{"reason":"display_unavailable","cause":"session_locked","detail":"essai"}}"#,
    r#"{"type":"error","correlation":{"kind":"request","id":"ID"},"error":{"code":"busy","message":"essai"}}"#,
    r#"{"type":"rapport_de_demain"}"#,
];

/// Textes malformés : syntaxe coupée, types et étiquettes faux, doublons, nombres hors type,
/// échappements invalides, imbrication.
const MALFORMED_JSON: &[&str] = &[
    "",
    " ",
    "null",
    "[]",
    "{}",
    "{",
    "\"",
    r#"{"v":1}"#,
    r#"{"v":1,"msg":null}"#,
    r#"{"v":1,"msg":{}}"#,
    r#"{"v":0,"msg":{"type":"ping","seq":1}}"#,
    r#"{"v":65536,"msg":{"type":"ping","seq":1}}"#,
    r#"{"v":-1,"msg":{"type":"ping","seq":1}}"#,
    r#"{"v":1,"v":1,"msg":{"type":"ping","seq":1}}"#,
    r#"{"v":1,"msg":{"type":"ping","type":"pong","seq":1}}"#,
    r#"{"v":1,"msg":{"type":"ping","seq":-1}}"#,
    r#"{"v":1,"msg":{"type":"ping","seq":1e999}}"#,
    r#"{"v":1,"msg":{"type":"ping","seq":18446744073709551616}}"#,
    r#"{"v":1,"msg":{"type":"cancel_command","job_id":"pas-un-uuid"}}"#,
    r#"{"v":1,"msg":{"type":"\ud800"}}"#,
    r#"{"v":1,"msg":{"type":"ping","seq":1}} suite"#,
];

const DESKTOP_CONTROLS: &[&str] = &[
    r#"{"type":"select_screen","screen":1}"#,
    r#"{"type":"key","code":"KeyA","down":true,"input_seq":1}"#,
    r#"{"type":"pointer_move","x":65535,"y":0,"input_seq":2}"#,
    r#"{"type":"pointer_button","button":"left","down":true,"x":1,"y":1,"input_seq":3}"#,
    r#"{"type":"wheel","dx":-32768,"dy":32767,"input_seq":4}"#,
    r#"{"type":"release_all"}"#,
    r#"{"type":"quality","max_kbps":2000,"max_fps":30}"#,
    r#"{"type":"mobile_action","action":"back","input_seq":5}"#,
    r#"{"type":"type_text","text":"é","input_seq":6}"#,
    r#"{"type":"operator_message","text":"essai"}"#,
    r#"{"type":"clipboard","text":"essai"}"#,
    r#"{"type":"screens","screens":[{"index":0,"name":"essai","x":0,"y":0,"width":800,"height":600,"primary":true}],"selected":0}"#,
    r#"{"type":"stats","fps":30,"kbps":1000,"frames_encoded":9,"cpu_permille":10}"#,
    r#"{"type":"consent","state":"granted"}"#,
    r#"{"status":"ready"}"#,
    r#"{"status":"failed","cause":"session_locked","detail":"essai\u0007"}"#,
    // Hors bornes, à l'unité près.
    r#"{"type":"quality","max_kbps":99,"max_fps":30}"#,
    r#"{"type":"quality","max_kbps":50001,"max_fps":61}"#,
    r#"{"type":"select_screen","screen":16}"#,
    r#"{"type":"key","code":"","down":true,"input_seq":1}"#,
    r#"{"type":"operator_message","text":"  "}"#,
];

const FILES_CONTROLS: &[&str] = &[
    r#"{"type":"ready","offset":0,"size":18446744073709551615}"#,
    r#"{"type":"done","path":"C:\\Temp\\a","digest":{"size":1,"sha256":"0000000000000000000000000000000000000000000000000000000000000000"}}"#,
    r#"{"type":"done","path":"x","digest":{"size":1,"sha256":"00"}}"#,
    r#"{"type":"failed","error":{"code":"not_found","message":"essai"}}"#,
    r#"{"type":"abort"}"#,
];

/// Chemins et textes : lecteur, réseau, périphérique, noms réservés, remontée, caractères de
/// plusieurs octets à cheval sur les préfixes.
const TEXTS: &[&str] = &[
    "/",
    "/home/essai/a.txt",
    "/a//b",
    "/a/../b",
    r"C:\",
    r"C:\Users\essai\a.txt",
    r"C:\École\été",
    r"\\?\C:\École",
    r"\\?\UNC\serveur\partage",
    r"\\?\UNé",
    r"\\.\PhysicalDrive0",
    r"\??\C:\x",
    r"C:\nul.txt",
    r"C:\a:b",
    r"C:\fin.",
    "C:",
    "é:\\",
    "rmm_enr_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    "0000000000000000000000000000000000000000000000000000000000000000",
    "message\u{0}\u{202e}de demande",
];

fn texts(entries: &[&str]) -> Vec<Vec<u8>> {
    entries
        .iter()
        .map(|entry| entry.replace("ID", ID).into_bytes())
        .collect()
}

/// Messages valides, mis dans leur enveloppe.
fn enveloped(messages: &[&str]) -> Vec<Vec<u8>> {
    messages
        .iter()
        .map(|message| format!(r#"{{"v":1,"msg":{}}}"#, message.replace("ID", ID)).into_bytes())
        .collect()
}

fn encoded<T: Serialize>(message: &T) -> Vec<u8> {
    encode(message).expect("encodage").into_bytes()
}

fn hello() -> AgentHello {
    AgentHello {
        protocol_version: 1,
        server_certificate_sha256: [7; 32],
        agent_nonce: [8; NONCE_LEN],
    }
}

fn challenge() -> ServerChallenge {
    ServerChallenge {
        protocol_version: 1,
        server_certificate_sha256: [7; 32],
        server_nonce: [9; NONCE_LEN],
    }
}

fn auth() -> AgentAuth {
    AgentAuth {
        agent_public_key: [1; 32],
        signature: [2; 64],
        info: AgentInfo {
            agent_version: "0.0.0".into(),
            os: OsFamily::Windows,
            arch: Arch::X86_64,
            hostname: "poste-essai".into(),
            os_version: "essai".into(),
            capabilities: vec![AgentCapability::Inventory, AgentCapability::Desktop],
            on_probation: false,
        },
        enrollment_token: Some("essai".into()),
    }
}

fn accepted() -> ServerAuth {
    ServerAuth::Accepted {
        agent_id: AgentId::from_public_key(&[1; 32]),
        server_public_key: [3; 32],
        signature: [4; 64],
        heartbeat_secs: 30,
    }
}

fn video(codec: VideoCodec, width: u16, height: u16, body: Vec<u8>) -> Vec<u8> {
    let header = VideoFrameHeader {
        codec,
        keyframe: true,
        screen: 0,
        width,
        height,
        timestamp_us: 1,
        input_seq: 2,
    };
    RelayFrame::Data(VideoFrame { header, body }.encode()).encode()
}

fn tile(x: u16, y: u16, jpeg: &[u8]) -> JpegTile {
    JpegTile {
        x,
        y,
        width: 16,
        height: 16,
        jpeg: jpeg.to_vec(),
    }
}

// ------------------------------------------------------------------ cibles

/// Décode une trame de contrôle ; acceptée, elle doit se réencoder et se relire à l'identique.
fn control_frame<T: DeserializeOwned + Serialize + PartialEq + Debug>(input: &[u8]) -> bool {
    // Une trame WebSocket texte est de l'UTF-8 valide : le transport refuse le reste.
    let Ok(text) = std::str::from_utf8(input) else {
        return false;
    };
    let Ok(message) = bounded(input, || decode::<T>(text)) else {
        return false;
    };
    let again = encode(&message).expect("réencodage");
    assert_eq!(decode::<T>(&again).expect("relecture"), message);
    true
}

#[test]
fn les_messages_de_controle_supportent_les_mutations() {
    // Le corpus dit valide l'est : sinon les mutations ne quitteraient pas l'entrée des analyseurs.
    for seed in enveloped(SERVER_MESSAGES) {
        assert!(
            control_frame::<ServerMessage>(&seed),
            "{}",
            String::from_utf8_lossy(&seed)
        );
    }
    for seed in enveloped(AGENT_MESSAGES) {
        assert!(
            control_frame::<AgentMessage>(&seed),
            "{}",
            String::from_utf8_lossy(&seed)
        );
    }
    for seed in texts(MALFORMED_JSON) {
        assert!(
            !control_frame::<ServerMessage>(&seed),
            "{}",
            String::from_utf8_lossy(&seed)
        );
    }

    let mut corpus = enveloped(SERVER_MESSAGES);
    corpus.extend(texts(MALFORMED_JSON));
    let server = fuzz::run(
        "ordres du serveur",
        10_000,
        &corpus,
        control_frame::<ServerMessage>,
    );
    let mut corpus = enveloped(AGENT_MESSAGES);
    corpus.extend(texts(MALFORMED_JSON));
    let agent = fuzz::run(
        "messages de l'agent",
        10_000,
        &corpus,
        control_frame::<AgentMessage>,
    );
    for summary in [server, agent] {
        assert!(summary.accepted > 0 && summary.accepted < summary.executions);
    }
}

#[test]
fn la_poignee_de_main_supporte_les_mutations() {
    let mut corpus = vec![
        encoded(&hello()),
        encoded(&challenge()),
        encoded(&auth()),
        encoded(&accepted()),
        encoded(&ServerAuth::Rejected {
            reason: RejectReason::EnrollmentRefused,
        }),
        format!(
            r#"{{"relay_protocol_version":1,"session_id":"{ID}","role":"viewer","token":"essai"}}"#
        )
        .into_bytes(),
    ];
    corpus.extend(texts(MALFORMED_JSON));
    let summary = fuzz::run("poignée de main", 10_000, &corpus, |input| {
        // Chaque étape reçoit aussi les messages des autres.
        let steps = [
            control_frame::<AgentHello>(input),
            control_frame::<ServerChallenge>(input),
            control_frame::<AgentAuth>(input),
            control_frame::<ServerAuth>(input),
            bounded(input, || {
                serde_json::from_slice::<RelayHello>(input).is_ok()
            }),
        ];
        steps.contains(&true)
    });
    assert!(summary.accepted > 0 && summary.accepted < summary.executions);
}

#[test]
fn les_trames_du_relais_et_les_images_supportent_les_mutations() {
    let tiles = encode_tiles(&[tile(0, 0, b"essai"), tile(16, 16, b"")]).expect("tuiles");
    let mut too_many = u16::MAX.to_le_bytes().to_vec();
    too_many.extend_from_slice(&[0; 64]);
    let corpus = vec![
        Vec::new(),
        vec![0],
        vec![1],
        vec![2],
        vec![3],
        vec![2, 0xff, 0xfe],
        RelayFrame::Control(br#"{"type":"abort"}"#.to_vec()).encode(),
        RelayFrame::Close("fin é".into()).encode(),
        video(VideoCodec::H264, 1920, 1080, vec![0, 0, 0, 1, 0x67]),
        video(VideoCodec::JpegTiles, 32, 32, tiles.clone()),
        video(VideoCodec::JpegTiles, 31, 32, tiles),
        video(VideoCodec::JpegTiles, u16::MAX, u16::MAX, too_many),
        video(VideoCodec::JpegTiles, 0, 1, vec![0, 0]),
        video(VideoCodec::JpegTiles, 1, 1, vec![0]),
    ];
    let summary = fuzz::run("trames du relais", 30_000, &corpus, |input| {
        bounded(input, || peek_keyframe(input));
        let Ok(frame) = bounded(input, || RelayFrame::decode(input)) else {
            return false;
        };
        assert_eq!(frame.encode(), input);
        let RelayFrame::Data(payload) = frame else {
            assert_eq!(peek_keyframe(input), None);
            return false;
        };
        let Ok(image) = VideoFrame::decode(&payload) else {
            return false;
        };
        // Lecture rapide du relais et décodage complet disent la même chose.
        assert_eq!(peek_keyframe(input), Some(image.header.keyframe));
        assert_eq!(peek_input_seq(input), Some(image.header.input_seq));
        let mut rewritten = input.to_vec();
        assert!(set_input_seq(&mut rewritten, 0xa5a5_a5a5));
        assert_eq!(peek_input_seq(&rewritten), Some(0xa5a5_a5a5));
        assert!(set_input_seq(&mut rewritten, image.header.input_seq));
        assert_eq!(rewritten, input);

        let (width, height) = (image.header.width, image.header.height);
        assert!(width > 0 && height > 0);
        let Ok(tiles) = bounded(input, || decode_tiles(&image.body, width, height)) else {
            return false;
        };
        assert!(tiles.len() <= MAX_TILES);
        for tile in &tiles {
            assert!(u32::from(tile.x) + u32::from(tile.width) <= u32::from(width));
            assert!(u32::from(tile.y) + u32::from(tile.height) <= u32::from(height));
        }
        assert_eq!(encode_tiles(&tiles).expect("réencodage"), image.body);
        true
    });
    assert!(summary.accepted > 0 && summary.accepted < summary.executions);
}

#[test]
fn les_controles_du_bureau_et_des_fichiers_supportent_les_mutations() {
    let mut corpus = texts(DESKTOP_CONTROLS);
    corpus.extend(texts(FILES_CONTROLS));
    corpus.extend(texts(MALFORMED_JSON));
    let summary = fuzz::run("contrôles des canaux", 20_000, &corpus, |input| {
        let mut accepted = false;
        for leg in [LegRole::Agent, LegRole::Viewer] {
            if let Ok(control) = bounded(input, || DesktopControl::parse_from(input, leg)) {
                accepted = true;
                assert!(control.allowed_from(leg));
                assert_eq!(control.validate(), Ok(()));
                let json = control.to_json().expect("json");
                assert_eq!(DesktopControl::parse_from(&json, leg), Ok(control));
            }
            if let Ok(control) = bounded(input, || FilesControl::parse_from(input, leg)) {
                accepted = true;
                assert!(control.allowed_from(leg));
            }
        }
        if let Some(HelperStartup::Failed { detail, .. }) =
            bounded(input, || HelperStartup::parse(input))
        {
            accepted = true;
            assert!(detail.chars().count() <= HelperStartup::MAX_DETAIL_CHARS);
            assert!(!detail.chars().any(char::is_control));
        }
        accepted
    });
    assert!(summary.accepted > 0 && summary.accepted < summary.executions);
}

#[test]
fn les_chemins_jetons_et_textes_supportent_les_mutations() {
    let summary = fuzz::run("chemins et textes", 30_000, &texts(TEXTS), |input| {
        let text = String::from_utf8_lossy(input);
        let text = text.as_ref();
        let mut accepted = false;
        for flavor in [PathFlavor::Unix, PathFlavor::Windows] {
            // Appelés aussi sur un chemin non vérifié : ils ne doivent paniquer sur rien.
            let canonical = bounded(input, || flavor.from_canonical(text));
            let split = flavor.split(text);
            if flavor.check_absolute(text).is_err() {
                continue;
            }
            accepted = true;
            assert_eq!(canonical.as_deref(), Ok(text));
            assert!(text.len() <= 4096);
            match split {
                Some((parent, name)) => {
                    assert_eq!(flavor.check_name(name), Ok(()));
                    assert_eq!(flavor.check_absolute(parent), Ok(()));
                    assert_eq!(flavor.join(parent, name), text);
                }
                None => assert!(flavor.is_root(text)),
            }
            if flavor == PathFlavor::Windows {
                let verbatim = format!(r"\\?\{text}");
                assert_eq!(flavor.from_canonical(&verbatim).as_deref(), Ok(text));
            }
        }
        if is_enrollment_token(text) {
            accepted = true;
            assert!(text.is_ascii());
        }
        if let Ok(id) = text.parse::<AgentId>() {
            accepted = true;
            assert_eq!(id.to_string().parse(), Ok(id));
        }
        if let Ok(Some(message)) = clean_help_message(Some(text)) {
            assert!(!message.is_empty() && message.len() <= 500);
        }
        let parameter = ScriptParameter {
            name: text.to_owned(),
            value: ParameterValue::new(text),
        };
        if check_parameters(std::slice::from_ref(&parameter)).is_ok() {
            assert!(text.len() <= 64);
            assert!(check_parameters(&[parameter.clone(), parameter]).is_err());
        }
        accepted
    });
    assert!(summary.accepted > 0 && summary.accepted < summary.executions);
}

// ------------------------------------------------------------------ bornes de grande taille

#[test]
fn une_trame_de_controle_trop_grande_est_refusee_sans_allocation() {
    let text = "[".repeat(MAX_CONTROL_FRAME_BYTES + 1);
    let (result, used) = peak(|| decode::<AgentMessage>(&text));
    assert!(matches!(result, Err(CodecError::TooLarge(_))));
    assert_eq!(used, 0, "refus sur la seule longueur");
    // À la borne exacte, l'imbrication est arrêtée par l'analyseur, pas par la pile.
    let (result, used) = peak(|| decode::<AgentMessage>(&text[1..]).is_err());
    assert!(result);
    assert!(used < 64 * 1024, "{used} octets");
}

#[test]
fn une_tuile_ou_un_nombre_annonce_ne_fait_pas_allouer_sa_valeur() {
    // 4 096 tuiles annoncées, aucune fournie : la table seule est réservée.
    let count = u16::try_from(MAX_TILES).expect("u16").to_le_bytes();
    let (result, used) = peak(|| decode_tiles(&count, 16, 16));
    assert_eq!(result, Err(VideoFrameError::Truncated));
    assert!(used <= 256 * 1024, "{used} octets");
    // Une de plus : refusée avant toute réservation.
    let count = u16::try_from(MAX_TILES + 1).expect("u16").to_le_bytes();
    let (result, used) = peak(|| decode_tiles(&count, 16, 16));
    assert_eq!(result, Err(VideoFrameError::TooManyTiles));
    assert_eq!(used, 0);
    // Une tuile qui annonce 4 Gio de JPEG.
    let mut body = encode_tiles(&[tile(0, 0, b"")]).expect("tuile");
    body[10..14].copy_from_slice(&u32::MAX.to_le_bytes());
    let (result, used) = peak(|| decode_tiles(&body, 16, 16));
    assert_eq!(result, Err(VideoFrameError::Truncated));
    assert!(used < 1024, "{used} octets");
}

#[test]
fn une_trame_du_relais_pleine_n_est_copiee_qu_une_fois() {
    let bytes = vec![0u8; MAX_RELAY_FRAME_BYTES];
    let (frame, used) = peak(|| RelayFrame::decode(&bytes));
    assert!(matches!(frame, Ok(RelayFrame::Data(_))));
    assert!(used <= MAX_RELAY_FRAME_BYTES, "{used} octets");
}
