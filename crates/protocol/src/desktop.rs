//! Canal de bureau distant (lot 4 ; CDC §4.3 mécanisme 5, annexe C.3).
//!
//! Le canal `Desktop` du relais transporte deux sortes de trames ([`crate::relay::RelayFrame`]) :
//!
//! - **contrôle** (`RelayFrame::Control`, JSON) : un [`DesktopControl`]. Le navigateur envoie les
//!   entrées (clavier, souris), le choix de l'écran, le presse-papiers, la qualité et les demandes
//!   d'image clé ; l'agent décrit les écrans, l'encodeur qui tourne, le presse-papiers, ses mesures
//!   et le consentement redemandé en cours de session ([`ConsentState`]).
//!   Chaque message n'est recevable que d'une jambe ([`DesktopControl::allowed_from`]) : le relais
//!   refuse un message d'agent venu d'un spectateur, et inversement ;
//! - **données** (`RelayFrame::Data`) : une image encodée, précédée d'un en-tête binaire versionné
//!   de taille fixe ([`VideoFrameHeader`], [`VIDEO_HEADER_LEN`] octets). Le drapeau « image clé » est
//!   à une position fixe : le relais le lit sans décoder l'image ([`peek_keyframe`]), pour ne servir
//!   un spectateur qui arrive qu'à partir d'une image clé.
//!
//! **Multiplexage** : l'agent n'encode qu'une fois, quel que soit le nombre de spectateurs ; le
//! relais diffuse le même flux à chacun, et demande une image clé à l'agent (`request_keyframe`)
//! quand un spectateur arrive.
//!
//! Disposition de l'en-tête vidéo (petit-boutiste) :
//!
//! | Octets | Champ | |
//! |---|---|---|
//! | 0 | version | [`VIDEO_FRAME_VERSION`] |
//! | 1 | codec | 1 = H.264 (Annex B), 2 = tuiles JPEG |
//! | 2 | drapeaux | bit 0 : image clé |
//! | 3 | écran | index de l'écran, [`ALL_SCREENS`] pour tous les écrans assemblés |
//! | 4..6 | largeur | pixels de l'image |
//! | 6..8 | hauteur | |
//! | 8..16 | horodatage | microsecondes, horloge monotone de l'agent, à la capture |
//! | 16..20 | dernière entrée | numéro de la dernière entrée appliquée avant la capture (latence) |
//! | 20..24 | réservé | zéro |
//!
//! Corps : H.264 en flux Annex B (codes de début), décodable tel quel par WebCodecs ; ou, pour le
//! repli sans encodeur vidéo, une liste de tuiles JPEG ([`JpegTile`], [`encode_tiles`]).

use serde::{Deserialize, Serialize};

use crate::messages::DisplayFailure;
use crate::relay::LegRole;

/// Version de l'en-tête des trames vidéo. Elle change à chaque modification incompatible.
pub const VIDEO_FRAME_VERSION: u8 = 1;

/// Taille de l'en-tête des trames vidéo.
pub const VIDEO_HEADER_LEN: usize = 24;

/// Valeur du champ « écran » quand tous les écrans sont assemblés dans une seule image.
pub const ALL_SCREENS: u8 = 255;

/// Bit « image clé » du champ des drapeaux.
const FLAG_KEYFRAME: u8 = 0x01;

/// Longueur maximale d'un code de touche (`KeyboardEvent.code` du navigateur).
pub const MAX_KEY_CODE_LEN: usize = 32;

/// Taille maximale du texte du presse-papiers, en octets UTF-8.
pub const MAX_CLIPBOARD_BYTES: usize = 128 * 1024;

/// Bornes du débit demandé, en kbit/s.
pub const MIN_BITRATE_KBPS: u32 = 100;
pub const MAX_BITRATE_KBPS: u32 = 50_000;

/// Bornes de la cadence demandée, en images par seconde.
pub const MIN_FPS: u8 = 1;
pub const MAX_FPS: u8 = 60;

/// Nombre maximal d'écrans décrits.
pub const MAX_SCREENS: usize = 16;

/// Taille maximale du texte saisi d'un coup dans le champ actif (`type_text`), en octets UTF-8.
pub const MAX_TYPED_TEXT_BYTES: usize = 4096;

/// Taille maximale d'un message du technicien affiché à l'utilisateur (`operator_message`), en
/// octets UTF-8.
pub const MAX_OPERATOR_MESSAGE_BYTES: usize = 500;

/// Action système d'un téléphone ou d'une tablette (Android, ADR 0020), sans équivalent clavier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MobileAction {
    /// Retour.
    Back,
    /// Écran d'accueil.
    Home,
    /// Applications récentes.
    Recents,
    /// Volet des notifications.
    Notifications,
}

/// Codec d'une trame vidéo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoCodec {
    /// H.264 en flux Annex B (Media Foundation côté agent, WebCodecs côté navigateur).
    H264,
    /// Repli sans encodeur vidéo : tuiles JPEG des zones modifiées.
    JpegTiles,
}

impl VideoCodec {
    pub fn code(self) -> u8 {
        match self {
            Self::H264 => 1,
            Self::JpegTiles => 2,
        }
    }

    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::H264),
            2 => Some(Self::JpegTiles),
            _ => None,
        }
    }
}

/// En-tête d'une trame vidéo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoFrameHeader {
    pub codec: VideoCodec,
    /// Image décodable seule (H.264 : IDR précédée de SPS et PPS ; JPEG : tout l'écran).
    pub keyframe: bool,
    /// Index de l'écran, ou [`ALL_SCREENS`].
    pub screen: u8,
    pub width: u16,
    pub height: u16,
    /// Instant de la capture, en microsecondes sur l'horloge monotone de l'agent.
    pub timestamp_us: u64,
    /// Numéro de la dernière entrée (`input_seq` des messages d'entrée) appliquée avant la capture.
    ///
    /// L'agent n'a qu'un flux par session : il y écrit le numéro que **le relais** a donné à la
    /// dernière entrée appliquée, tous spectateurs confondus. Le relais numérote lui-même les
    /// entrées de chaque jambe spectateur (numéros de session, croissants), puis réécrit ce champ
    /// pour chaque spectateur : il y met le numéro **de ce spectateur** de sa dernière entrée
    /// appliquée (voir [`peek_input_seq`], [`set_input_seq`]). Un navigateur ne voit jamais que
    /// ses propres numéros, et l'agent n'a rien à savoir des spectateurs.
    pub input_seq: u32,
}

/// Trame vidéo illisible.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VideoFrameError {
    #[error("trame vidéo tronquée")]
    Truncated,
    #[error("version de trame vidéo non prise en charge : {0}")]
    UnsupportedVersion(u8),
    #[error("codec inconnu : {0}")]
    UnknownCodec(u8),
    #[error("dimensions nulles")]
    EmptyImage,
    #[error("tuile hors de l'image")]
    TileOutOfBounds,
    #[error("trop de tuiles")]
    TooManyTiles,
}

impl VideoFrameHeader {
    /// En-tête encodé, prêt à précéder le corps de l'image.
    pub fn encode(&self) -> [u8; VIDEO_HEADER_LEN] {
        let mut out = [0u8; VIDEO_HEADER_LEN];
        out[0] = VIDEO_FRAME_VERSION;
        out[1] = self.codec.code();
        out[2] = if self.keyframe { FLAG_KEYFRAME } else { 0 };
        out[3] = self.screen;
        out[4..6].copy_from_slice(&self.width.to_le_bytes());
        out[6..8].copy_from_slice(&self.height.to_le_bytes());
        out[8..16].copy_from_slice(&self.timestamp_us.to_le_bytes());
        out[16..20].copy_from_slice(&self.input_seq.to_le_bytes());
        out
    }

    /// Lit l'en-tête au début de `bytes` (charge utile d'une trame de données).
    pub fn decode(bytes: &[u8]) -> Result<Self, VideoFrameError> {
        let header = bytes
            .get(..VIDEO_HEADER_LEN)
            .ok_or(VideoFrameError::Truncated)?;
        if header[0] != VIDEO_FRAME_VERSION {
            return Err(VideoFrameError::UnsupportedVersion(header[0]));
        }
        let codec =
            VideoCodec::from_code(header[1]).ok_or(VideoFrameError::UnknownCodec(header[1]))?;
        let width = u16::from_le_bytes([header[4], header[5]]);
        let height = u16::from_le_bytes([header[6], header[7]]);
        if width == 0 || height == 0 {
            return Err(VideoFrameError::EmptyImage);
        }
        let mut timestamp = [0u8; 8];
        timestamp.copy_from_slice(&header[8..16]);
        let mut input_seq = [0u8; 4];
        input_seq.copy_from_slice(&header[16..20]);
        Ok(Self {
            codec,
            keyframe: header[2] & FLAG_KEYFRAME != 0,
            screen: header[3],
            width,
            height,
            timestamp_us: u64::from_le_bytes(timestamp),
            input_seq: u32::from_le_bytes(input_seq),
        })
    }
}

/// Trame vidéo complète : en-tête et corps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoFrame {
    pub header: VideoFrameHeader,
    pub body: Vec<u8>,
}

impl VideoFrame {
    /// Charge utile d'une trame de données du relais (`RelayFrame::Data`).
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(VIDEO_HEADER_LEN + self.body.len());
        out.extend_from_slice(&self.header.encode());
        out.extend_from_slice(&self.body);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, VideoFrameError> {
        let header = VideoFrameHeader::decode(bytes)?;
        Ok(Self {
            header,
            body: bytes[VIDEO_HEADER_LEN..].to_vec(),
        })
    }
}

/// Position du champ « dernière entrée » dans une trame **complète** du relais (octet de type,
/// puis en-tête vidéo).
const INPUT_SEQ_AT: usize = 1 + 16;

/// Lit le numéro de la dernière entrée appliquée d'une trame vidéo **complète** du relais, sans
/// décoder l'image. `None` : ce n'est pas une trame vidéo lisible.
pub fn peek_input_seq(relay_frame: &[u8]) -> Option<u32> {
    peek_keyframe(relay_frame)?;
    let bytes = relay_frame.get(INPUT_SEQ_AT..INPUT_SEQ_AT + 4)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// Réécrit le numéro de la dernière entrée appliquée d'une trame vidéo **complète** du relais (le
/// relais y met le numéro du spectateur destinataire). Rend `false`, sans rien changer, si ce n'est
/// pas une trame vidéo lisible.
pub fn set_input_seq(relay_frame: &mut [u8], input_seq: u32) -> bool {
    if peek_keyframe(relay_frame).is_none() {
        return false;
    }
    match relay_frame.get_mut(INPUT_SEQ_AT..INPUT_SEQ_AT + 4) {
        Some(bytes) => {
            bytes.copy_from_slice(&input_seq.to_le_bytes());
            true
        }
        None => false,
    }
}

/// Lit le drapeau « image clé » d'une trame **complète** du relais (octet de type compris), sans
/// décoder l'image. `None` : ce n'est pas une trame vidéo lisible (autre type de trame, version
/// inconnue, trame tronquée).
pub fn peek_keyframe(relay_frame: &[u8]) -> Option<bool> {
    let (&tag, payload) = relay_frame.split_first()?;
    if tag != 0 || payload.len() < VIDEO_HEADER_LEN || payload[0] != VIDEO_FRAME_VERSION {
        return None;
    }
    Some(payload[2] & FLAG_KEYFRAME != 0)
}

/// Une tuile JPEG du repli : rectangle de l'image et son contenu encodé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JpegTile {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    pub jpeg: Vec<u8>,
}

/// Nombre maximal de tuiles dans une trame.
pub const MAX_TILES: usize = 4096;

/// Corps d'une trame `JpegTiles` : nombre de tuiles (u16), puis pour chacune `x`, `y`, largeur,
/// hauteur (u16) et longueur du JPEG (u32), suivis du JPEG.
pub fn encode_tiles(tiles: &[JpegTile]) -> Result<Vec<u8>, VideoFrameError> {
    if tiles.len() > MAX_TILES {
        return Err(VideoFrameError::TooManyTiles);
    }
    let size: usize = tiles.iter().map(|tile| 12 + tile.jpeg.len()).sum();
    let mut out = Vec::with_capacity(2 + size);
    let count = u16::try_from(tiles.len()).map_err(|_| VideoFrameError::TooManyTiles)?;
    out.extend_from_slice(&count.to_le_bytes());
    for tile in tiles {
        let len = u32::try_from(tile.jpeg.len()).map_err(|_| VideoFrameError::TooManyTiles)?;
        for value in [tile.x, tile.y, tile.width, tile.height] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&tile.jpeg);
    }
    Ok(out)
}

/// Lit le corps d'une trame `JpegTiles` et vérifie que chaque tuile tient dans l'image.
pub fn decode_tiles(
    body: &[u8],
    width: u16,
    height: u16,
) -> Result<Vec<JpegTile>, VideoFrameError> {
    let mut cursor = Cursor { bytes: body };
    let count = usize::from(cursor.u16()?);
    if count > MAX_TILES {
        return Err(VideoFrameError::TooManyTiles);
    }
    let mut tiles = Vec::with_capacity(count);
    for _ in 0..count {
        let (x, y, w, h) = (cursor.u16()?, cursor.u16()?, cursor.u16()?, cursor.u16()?);
        let len = usize::try_from(cursor.u32()?).map_err(|_| VideoFrameError::Truncated)?;
        let fits = w > 0
            && h > 0
            && u32::from(x) + u32::from(w) <= u32::from(width)
            && u32::from(y) + u32::from(h) <= u32::from(height);
        if !fits {
            return Err(VideoFrameError::TileOutOfBounds);
        }
        tiles.push(JpegTile {
            x,
            y,
            width: w,
            height: h,
            jpeg: cursor.take(len)?.to_vec(),
        });
    }
    if !cursor.bytes.is_empty() {
        return Err(VideoFrameError::Truncated);
    }
    Ok(tiles)
}

struct Cursor<'a> {
    bytes: &'a [u8],
}

impl<'a> Cursor<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], VideoFrameError> {
        if self.bytes.len() < len {
            return Err(VideoFrameError::Truncated);
        }
        let (head, tail) = self.bytes.split_at(len);
        self.bytes = tail;
        Ok(head)
    }

    fn u16(&mut self) -> Result<u16, VideoFrameError> {
        let bytes = self.take(2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&mut self) -> Result<u32, VideoFrameError> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }
}

/// Bouton de souris.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    Back,
    Forward,
}

/// Un écran du poste, en pixels physiques, dans le repère du bureau virtuel de Windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenInfo {
    pub index: u8,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub primary: bool,
}

/// Bureau Windows affiché sur le poste : le bureau sécurisé (`Winlogon` : invite UAC, écran de
/// verrouillage, connexion) est signalé au technicien.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopKind {
    /// Bureau de l'utilisateur (`Default`).
    Default,
    /// Bureau sécurisé (`Winlogon`).
    Secure,
    /// Économiseur d'écran ou autre bureau.
    Other,
}

/// Consentement de l'utilisateur du poste **pendant** une session (S9) : un utilisateur a ouvert sa
/// session sur la console alors que la prise en main avait commencé sans personne (écran de
/// connexion). Un refus ou un silence ferme la session (fin de canal `consent_denied` ou
/// `consent_timeout`, auditée par le serveur).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsentState {
    /// Mode `ask` : la question est posée ; images et entrées sont suspendues jusqu'à la réponse.
    Asking,
    /// L'utilisateur a accepté : images et entrées reprennent.
    Granted,
    /// Mode `notify` : l'utilisateur a été prévenu, la session continue.
    Notified,
}

/// Messages de contrôle du canal de bureau, sérialisés en JSON avec `type` en snake_case.
///
/// Coordonnées des entrées : pixels de l'image reçue (largeur et hauteur de l'en-tête vidéo) ;
/// l'agent les rapporte à l'écran affiché.
///
/// Écran tactile (Android, ADR 0020) : le toucher, l'appui long et le glisser passent par les
/// événements pointeur ordinaires (`pointer_button` bouton gauche enfoncé, `pointer_move`,
/// `pointer_button` relâché) ; l'agent en fait des gestes. Seules les actions sans équivalent
/// (retour, accueil…) et la saisie de texte ont leurs messages. Un agent antérieur à ces messages
/// les ignore.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DesktopControl {
    // ---------------------------------------------------------------- navigateur → agent
    /// Écran à afficher : un index de [`ScreenInfo`], ou `null` pour tous les écrans assemblés.
    SelectScreen {
        screen: Option<u8>,
    },
    /// Touche enfoncée ou relâchée ; `code` est le `KeyboardEvent.code` du navigateur (position
    /// physique, indépendante de la disposition du clavier).
    ///
    /// `num_lock` : état du Verr. num du technicien, joint à l'appui d'un chiffre ou du séparateur
    /// décimal du pavé numérique ; absent quand le navigateur ne le connaît pas. L'agent Windows
    /// aligne alors le poste avant la frappe. Champ facultatif : un agent antérieur l'ignore, et
    /// son absence ne change rien.
    Key {
        code: String,
        down: bool,
        input_seq: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        num_lock: Option<bool>,
    },
    PointerMove {
        x: u16,
        y: u16,
        input_seq: u32,
    },
    PointerButton {
        button: MouseButton,
        down: bool,
        x: u16,
        y: u16,
        input_seq: u32,
    },
    /// Molette, en unités Windows (120 par cran).
    Wheel {
        dx: i16,
        dy: i16,
        input_seq: u32,
    },
    /// Relâche toutes les touches et boutons enfoncés (le navigateur a perdu le focus).
    ReleaseAll,
    /// Ctrl+Alt+Suppr (séquence sécurisée, envoyée par le service).
    SecureAttention,
    /// Débit et cadence maximaux souhaités ; l'agent s'adapte en dessous selon le réseau.
    Quality {
        max_kbps: u32,
        max_fps: u8,
    },
    /// Image clé demandée (spectateur qui arrive, décodeur en erreur). Le relais l'envoie aussi de
    /// lui-même à l'arrivée d'un spectateur. L'agent renvoie alors `screens` et `encoder`.
    RequestKeyframe,
    /// Mesure du temps d'aller-retour : l'agent répond `pong` avec le même numéro, aussitôt (sans
    /// attendre d'image). Le relais renumérote chaque `ping` (comme les entrées) et ne rend le
    /// `pong` qu'au spectateur qui a envoyé le `ping`, avec le numéro de ce spectateur.
    Ping {
        seq: u32,
    },
    /// Action système d'un téléphone (retour, accueil, applications récentes, notifications).
    MobileAction {
        action: MobileAction,
        input_seq: u32,
    },
    /// Texte à insérer dans le champ actif du poste ([`MAX_TYPED_TEXT_BYTES`] au plus) : le
    /// clavier d'un téléphone n'a pas de codes de touches physiques à rejouer.
    TypeText {
        text: String,
        input_seq: u32,
    },
    /// Message du technicien affiché à l'utilisateur du poste ([`MAX_OPERATOR_MESSAGE_BYTES`] au
    /// plus), par exemple dans la bulle de l'agent Android.
    OperatorMessage {
        text: String,
    },
    /// Le technicien demande à l'utilisateur du téléphone d'activer le service d'accessibilité
    /// (contrôle indisponible, voir `control_available`) : l'agent Android affiche l'écran qui y
    /// mène. Un agent antérieur à ce message l'ignore.
    RequestAccessibility,

    // ---------------------------------------------------------------- les deux sens
    /// Texte du presse-papiers (navigateur → poste, ou copie faite sur le poste).
    Clipboard {
        text: String,
    },

    // ---------------------------------------------------------------- agent → navigateur
    /// Écrans du poste et écran affiché (`null` : tous).
    Screens {
        screens: Vec<ScreenInfo>,
        selected: Option<u8>,
    },
    /// Encodeur en service : H.264 matériel, H.264 logiciel, ou repli JPEG.
    Encoder {
        codec: VideoCodec,
        hardware: bool,
        name: String,
    },
    /// Changement de bureau Windows (bureau sécurisé…).
    DesktopChanged {
        desktop: DesktopKind,
    },
    /// Mesures de l'agent, envoyées périodiquement : cadence, débit, images encodées, charge CPU
    /// du processus de capture en pour mille (lot 4 critère 4).
    Stats {
        fps: u16,
        kbps: u32,
        frames_encoded: u64,
        cpu_permille: u32,
    },
    Pong {
        seq: u32,
    },
    /// Consentement redemandé en cours de session (un utilisateur a ouvert sa session).
    Consent {
        state: ConsentState,
    },
    /// L'utilisateur a mis le contrôle en pause (`true`) ou l'a repris (`false`) depuis la bulle
    /// de l'agent : pendant la pause, l'agent n'applique aucune entrée et le navigateur l'indique.
    ControlPaused {
        paused: bool,
    },
    /// Le poste peut-il appliquer les entrées du technicien ? `false` sur un téléphone Android dont
    /// le service d'accessibilité n'est pas activé : la vue marche, les gestes et les actions
    /// système sont sans effet, et le navigateur le dit au lieu de boutons qui ne font rien. Envoyé
    /// à l'ouverture si le contrôle manque, à chaque changement et à l'arrivée d'un spectateur
    /// (`request_keyframe`) ; sans ce message, le contrôle est réputé disponible.
    ControlAvailable {
        available: bool,
    },
    /// Ctrl+Alt+Suppr demandé (`secure_attention`) mais impossible sur ce poste : Windows sans
    /// `sas.dll` (Server Core). Réponse à la demande, rien n'a été envoyé ; le navigateur le dit au
    /// technicien. Un navigateur antérieur à ce message l'ignore.
    SecureAttentionUnavailable,
}

/// Numérotation que porte un message du navigateur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Numbered {
    /// Entrée (`input_seq`) : son numéro revient dans l'en-tête des images.
    Input,
    /// `ping` (`seq`) : son numéro revient dans le `pong`.
    Ping,
}

impl DesktopControl {
    /// Numéro porté par une entrée ou un `ping`, modifiable (le relais le remplace par un numéro de
    /// session) ; `None` pour les autres messages.
    pub fn seq_mut(&mut self) -> Option<(Numbered, &mut u32)> {
        match self {
            Self::Key { input_seq, .. }
            | Self::PointerMove { input_seq, .. }
            | Self::PointerButton { input_seq, .. }
            | Self::Wheel { input_seq, .. }
            | Self::MobileAction { input_seq, .. }
            | Self::TypeText { input_seq, .. } => Some((Numbered::Input, input_seq)),
            Self::Ping { seq } => Some((Numbered::Ping, seq)),
            _ => None,
        }
    }
}

/// Message de contrôle refusé.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DesktopControlError {
    #[error("contrôle de bureau illisible")]
    Unreadable,
    #[error("contrôle de bureau non autorisé pour cette jambe")]
    WrongLeg,
    #[error("contrôle de bureau hors bornes : {0}")]
    OutOfBounds(&'static str),
}

impl DesktopControl {
    /// La jambe qui a le droit d'émettre ce message.
    pub fn allowed_from(&self, role: LegRole) -> bool {
        match self {
            Self::SelectScreen { .. }
            | Self::Key { .. }
            | Self::PointerMove { .. }
            | Self::PointerButton { .. }
            | Self::Wheel { .. }
            | Self::ReleaseAll
            | Self::SecureAttention
            | Self::Quality { .. }
            | Self::RequestKeyframe
            | Self::Ping { .. }
            | Self::MobileAction { .. }
            | Self::TypeText { .. }
            | Self::OperatorMessage { .. }
            | Self::RequestAccessibility => role == LegRole::Viewer,
            Self::Clipboard { .. } => true,
            Self::Screens { .. }
            | Self::Encoder { .. }
            | Self::DesktopChanged { .. }
            | Self::Stats { .. }
            | Self::Pong { .. }
            | Self::Consent { .. }
            | Self::ControlPaused { .. }
            | Self::ControlAvailable { .. }
            | Self::SecureAttentionUnavailable => role == LegRole::Agent,
        }
    }

    /// Vérifie les bornes (longueurs, débits, cadences).
    pub fn validate(&self) -> Result<(), DesktopControlError> {
        match self {
            Self::Key { code, .. } => {
                let plausible = !code.is_empty()
                    && code.len() <= MAX_KEY_CODE_LEN
                    && code.bytes().all(|b| b.is_ascii_alphanumeric());
                if !plausible {
                    return Err(DesktopControlError::OutOfBounds("code de touche"));
                }
            }
            Self::Clipboard { text } if text.len() > MAX_CLIPBOARD_BYTES => {
                return Err(DesktopControlError::OutOfBounds("presse-papiers"));
            }
            Self::TypeText { text, .. } if !(1..=MAX_TYPED_TEXT_BYTES).contains(&text.len()) => {
                return Err(DesktopControlError::OutOfBounds("texte saisi"));
            }
            Self::OperatorMessage { text }
                if text.trim().is_empty() || text.len() > MAX_OPERATOR_MESSAGE_BYTES =>
            {
                return Err(DesktopControlError::OutOfBounds("message du technicien"));
            }
            Self::Quality { max_kbps, max_fps } => {
                if !(MIN_BITRATE_KBPS..=MAX_BITRATE_KBPS).contains(max_kbps) {
                    return Err(DesktopControlError::OutOfBounds("débit"));
                }
                if !(MIN_FPS..=MAX_FPS).contains(max_fps) {
                    return Err(DesktopControlError::OutOfBounds("cadence"));
                }
            }
            Self::SelectScreen { screen }
                if screen.is_some_and(|index| usize::from(index) >= MAX_SCREENS) =>
            {
                return Err(DesktopControlError::OutOfBounds("écran"));
            }
            Self::Screens { screens, selected }
                if screens.len() > MAX_SCREENS
                    || selected.is_some_and(|index| usize::from(index) >= MAX_SCREENS) =>
            {
                return Err(DesktopControlError::OutOfBounds("écrans"));
            }
            _ => {}
        }
        Ok(())
    }

    /// Lit et vérifie un message reçu de la jambe `from` : lisible, autorisé pour cette jambe, dans
    /// les bornes.
    pub fn parse_from(json: &[u8], from: LegRole) -> Result<Self, DesktopControlError> {
        let control: Self =
            serde_json::from_slice(json).map_err(|_| DesktopControlError::Unreadable)?;
        if !control.allowed_from(from) {
            return Err(DesktopControlError::WrongLeg);
        }
        control.validate()?;
        Ok(control)
    }

    /// Encode le message. Ce type ne contient que des chaînes, des nombres et des énumérations :
    /// l'encodage n'échoue pas en pratique, mais une erreur est rendue plutôt qu'une trame vide.
    pub fn to_json(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(self)
    }
}

/// Compte rendu de démarrage de l'assistant de bureau (agent Linux) : **première trame** de sa
/// sortie standard, sur le tube local entre l'assistant et le service (jamais sur le réseau). Le
/// service l'attend avant d'ouvrir la jambe du relais : un échec devient un refus typé
/// ([`crate::messages::ChannelRefusal::DisplayUnavailable`]) au lieu d'une capture qui s'arrête
/// sans motif.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum HelperStartup {
    /// Affichage ouvert : les trames suivantes sont des trames du relais.
    Ready,
    /// Affichage indisponible ; l'assistant s'arrête après cette trame.
    Failed {
        cause: DisplayFailure,
        /// Explication lisible, sans secret.
        detail: String,
    },
}

impl HelperStartup {
    /// Longueur maximale du détail transmis (le reste est coupé).
    pub const MAX_DETAIL_CHARS: usize = 300;

    /// Échec, avec un détail borné et débarrassé des caractères de contrôle.
    pub fn failed(cause: DisplayFailure, detail: &str) -> Self {
        Self::Failed {
            cause,
            detail: clean_detail(detail),
        }
    }

    /// Encode le compte rendu. Une énumération et une chaîne : l'encodage n'échoue pas en pratique,
    /// mais une erreur est rendue plutôt qu'une trame vide.
    pub fn to_json(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(self)
    }

    /// Lit un compte rendu ; `None` si la trame n'en est pas un.
    pub fn parse(json: &[u8]) -> Option<Self> {
        let startup: Self = serde_json::from_slice(json).ok()?;
        Some(match startup {
            Self::Ready => Self::Ready,
            // Revérifié côté service : l'assistant tourne sous le compte de l'utilisateur.
            Self::Failed { cause, detail } => Self::failed(cause, &detail),
        })
    }
}

/// Détail d'un échec : caractères de contrôle remplacés par des espaces, longueur bornée.
fn clean_detail(detail: &str) -> String {
    detail
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(HelperStartup::MAX_DETAIL_CHARS)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::relay::RelayFrame;

    #[test]
    fn le_compte_rendu_de_l_assistant_fait_l_aller_retour_borne() {
        assert_eq!(
            HelperStartup::Ready.to_json().expect("encodage"),
            br#"{"status":"ready"}"#.to_vec()
        );
        assert_eq!(
            HelperStartup::parse(br#"{"status":"ready"}"#),
            Some(HelperStartup::Ready)
        );
        let failed = HelperStartup::failed(
            DisplayFailure::DisplayUnreachable,
            "DISPLAY=:5 :\nconnexion refusée",
        );
        assert_eq!(
            failed,
            HelperStartup::Failed {
                cause: DisplayFailure::DisplayUnreachable,
                detail: "DISPLAY=:5 : connexion refusée".into(),
            }
        );
        assert_eq!(
            HelperStartup::parse(&failed.to_json().expect("encodage")),
            Some(failed)
        );
        // Détail démesuré ou parsemé de contrôles venu de l'assistant : nettoyé à la lecture.
        let long = format!(
            r#"{{"status":"failed","cause":"other","detail":"\u001b[31m{}"}}"#,
            "x".repeat(1000)
        );
        let Some(HelperStartup::Failed { cause, detail }) = HelperStartup::parse(long.as_bytes())
        else {
            panic!("compte rendu attendu");
        };
        assert_eq!(cause, DisplayFailure::Other);
        assert!(detail.chars().count() <= HelperStartup::MAX_DETAIL_CHARS);
        assert!(!detail.chars().any(char::is_control), "{detail:?}");
        // Une trame du relais n'est pas un compte rendu.
        assert_eq!(
            HelperStartup::parse(&RelayFrame::Close("x".into()).encode()),
            None
        );
        assert_eq!(HelperStartup::parse(b"{}"), None);
    }

    fn header(keyframe: bool) -> VideoFrameHeader {
        VideoFrameHeader {
            codec: VideoCodec::H264,
            keyframe,
            screen: 1,
            width: 1920,
            height: 1080,
            timestamp_us: 0x0102_0304_0506_0708,
            input_seq: 42,
        }
    }

    #[test]
    fn l_en_tete_video_fait_l_aller_retour_avec_sa_disposition_fixe() {
        let header = header(true);
        let bytes = header.encode();
        assert_eq!(bytes.len(), VIDEO_HEADER_LEN);
        assert_eq!(bytes[0], VIDEO_FRAME_VERSION);
        assert_eq!(bytes[1], 1);
        assert_eq!(bytes[2], 1);
        assert_eq!(bytes[3], 1);
        assert_eq!(&bytes[4..8], &[0x80, 0x07, 0x38, 0x04]);
        assert_eq!(&bytes[8..16], &[8, 7, 6, 5, 4, 3, 2, 1]);
        assert_eq!(&bytes[16..20], &[42, 0, 0, 0]);
        assert_eq!(&bytes[20..24], &[0, 0, 0, 0]);
        assert_eq!(VideoFrameHeader::decode(&bytes), Ok(header));

        let frame = VideoFrame {
            header: VideoFrameHeader {
                codec: VideoCodec::JpegTiles,
                keyframe: false,
                screen: ALL_SCREENS,
                ..header
            },
            body: vec![0, 0, 0, 1, 0x65],
        };
        assert_eq!(VideoFrame::decode(&frame.encode()), Ok(frame));
    }

    #[test]
    fn une_trame_video_invalide_est_refusee() {
        let good = header(false).encode();
        assert_eq!(
            VideoFrameHeader::decode(&good[..VIDEO_HEADER_LEN - 1]),
            Err(VideoFrameError::Truncated)
        );
        let mut version = good;
        version[0] = 9;
        assert_eq!(
            VideoFrameHeader::decode(&version),
            Err(VideoFrameError::UnsupportedVersion(9))
        );
        let mut codec = good;
        codec[1] = 7;
        assert_eq!(
            VideoFrameHeader::decode(&codec),
            Err(VideoFrameError::UnknownCodec(7))
        );
        let mut empty = good;
        empty[4] = 0;
        empty[5] = 0;
        assert_eq!(
            VideoFrameHeader::decode(&empty),
            Err(VideoFrameError::EmptyImage)
        );
    }

    #[test]
    fn le_drapeau_image_cle_se_lit_sur_la_trame_complete_du_relais() {
        let key = RelayFrame::Data(
            VideoFrame {
                header: header(true),
                body: vec![1, 2, 3],
            }
            .encode(),
        )
        .encode();
        let delta = RelayFrame::Data(
            VideoFrame {
                header: header(false),
                body: vec![],
            }
            .encode(),
        )
        .encode();
        assert_eq!(peek_keyframe(&key), Some(true));
        assert_eq!(peek_keyframe(&delta), Some(false));
        assert_eq!(
            peek_keyframe(&RelayFrame::Control(b"{}".to_vec()).encode()),
            None
        );
        assert_eq!(peek_keyframe(&RelayFrame::Data(vec![1, 2]).encode()), None);
        assert_eq!(peek_keyframe(&[]), None);
    }

    #[test]
    fn la_derniere_entree_se_lit_et_se_reecrit_sur_la_trame_complete_du_relais() {
        let mut header = header(false);
        header.input_seq = 0x0102_0304;
        let original = VideoFrame {
            header,
            body: vec![9, 8, 7],
        };
        let mut frame = RelayFrame::Data(original.encode()).encode();
        assert_eq!(peek_input_seq(&frame), Some(0x0102_0304));
        assert!(set_input_seq(&mut frame, 0xFFFF_FFFE));
        assert_eq!(peek_input_seq(&frame), Some(0xFFFF_FFFE));
        // Seul ce champ change : le reste de l'en-tête et l'image sont intacts.
        let RelayFrame::Data(payload) = RelayFrame::decode(&frame).expect("trame") else {
            panic!("trame de données attendue");
        };
        let rewritten = VideoFrame::decode(&payload).expect("image");
        assert_eq!(rewritten.body, original.body);
        assert_eq!(
            rewritten.header,
            VideoFrameHeader {
                input_seq: 0xFFFF_FFFE,
                ..original.header
            }
        );
        // Autre chose qu'une image : ni lu, ni modifié.
        let ping = br#"{"type":"ping","seq":1}"#.to_vec();
        let mut control = RelayFrame::Control(ping).encode();
        let before = control.clone();
        assert_eq!(peek_input_seq(&control), None);
        assert!(!set_input_seq(&mut control, 5));
        assert_eq!(control, before);
        assert!(!set_input_seq(&mut [], 5));
    }

    #[test]
    fn seules_les_entrees_et_le_ping_portent_un_numero() {
        let mut key = DesktopControl::Key {
            code: "KeyA".into(),
            down: true,
            input_seq: 4,
            num_lock: None,
        };
        let (kind, seq) = key.seq_mut().expect("numéro");
        assert_eq!(kind, Numbered::Input);
        *seq = 40;
        assert_eq!(
            key,
            DesktopControl::Key {
                code: "KeyA".into(),
                down: true,
                input_seq: 40,
                num_lock: None,
            }
        );
        let numbered =
            |mut control: DesktopControl| control.seq_mut().map(|(kind, seq)| (kind, *seq));
        assert_eq!(
            numbered(DesktopControl::Ping { seq: 3 }),
            Some((Numbered::Ping, 3))
        );
        for other in [
            DesktopControl::RequestKeyframe,
            DesktopControl::ReleaseAll,
            DesktopControl::Pong { seq: 3 },
            DesktopControl::Clipboard { text: "x".into() },
        ] {
            assert_eq!(numbered(other), None);
        }
        let inputs = [
            DesktopControl::PointerMove {
                x: 1,
                y: 2,
                input_seq: 7,
            },
            DesktopControl::PointerButton {
                button: MouseButton::Left,
                down: true,
                x: 1,
                y: 2,
                input_seq: 7,
            },
            DesktopControl::Wheel {
                dx: 0,
                dy: 120,
                input_seq: 7,
            },
        ];
        for input in inputs {
            assert_eq!(numbered(input), Some((Numbered::Input, 7)));
        }
    }

    #[test]
    fn les_tuiles_jpeg_font_l_aller_retour_et_restent_dans_l_image() {
        let tiles = vec![
            JpegTile {
                x: 0,
                y: 0,
                width: 64,
                height: 64,
                jpeg: vec![0xff, 0xd8, 0xff, 0xd9],
            },
            JpegTile {
                x: 1856,
                y: 1016,
                width: 64,
                height: 64,
                jpeg: vec![0xff; 10],
            },
        ];
        let body = encode_tiles(&tiles).expect("tuiles");
        assert_eq!(decode_tiles(&body, 1920, 1080), Ok(tiles.clone()));
        assert_eq!(
            decode_tiles(&body, 1900, 1080),
            Err(VideoFrameError::TileOutOfBounds)
        );
        assert_eq!(
            decode_tiles(&body[..body.len() - 1], 1920, 1080),
            Err(VideoFrameError::Truncated)
        );
        let mut trailing = body;
        trailing.push(0);
        assert_eq!(
            decode_tiles(&trailing, 1920, 1080),
            Err(VideoFrameError::Truncated)
        );
        assert_eq!(
            decode_tiles(&encode_tiles(&[]).expect("vide"), 8, 8),
            Ok(vec![])
        );
    }

    #[test]
    fn les_controles_ont_la_forme_json_attendue_par_la_console() {
        let cases = [
            (
                DesktopControl::Key {
                    code: "KeyA".into(),
                    down: true,
                    input_seq: 3,
                    num_lock: None,
                },
                serde_json::json!({"type": "key", "code": "KeyA", "down": true, "input_seq": 3}),
            ),
            (
                DesktopControl::SelectScreen { screen: None },
                serde_json::json!({"type": "select_screen", "screen": null}),
            ),
            (
                DesktopControl::PointerButton {
                    button: MouseButton::Right,
                    down: false,
                    x: 10,
                    y: 20,
                    input_seq: 4,
                },
                serde_json::json!({"type": "pointer_button", "button": "right", "down": false, "x": 10, "y": 20, "input_seq": 4}),
            ),
            (
                DesktopControl::RequestKeyframe,
                serde_json::json!({"type": "request_keyframe"}),
            ),
            (
                DesktopControl::Encoder {
                    codec: VideoCodec::H264,
                    hardware: true,
                    name: "Intel Quick Sync".into(),
                },
                serde_json::json!({"type": "encoder", "codec": "h264", "hardware": true, "name": "Intel Quick Sync"}),
            ),
            (
                DesktopControl::DesktopChanged {
                    desktop: DesktopKind::Secure,
                },
                serde_json::json!({"type": "desktop_changed", "desktop": "secure"}),
            ),
            (
                DesktopControl::Consent {
                    state: ConsentState::Asking,
                },
                serde_json::json!({"type": "consent", "state": "asking"}),
            ),
        ];
        for (control, json) in cases {
            assert_eq!(serde_json::to_value(&control).expect("json"), json);
            assert_eq!(
                serde_json::from_value::<DesktopControl>(json).expect("lecture"),
                control
            );
        }
    }

    /// Compatibilité du champ `num_lock` dans les deux sens, sans changement de version.
    #[test]
    fn l_etat_du_verr_num_est_facultatif_dans_les_deux_sens() {
        // Console antérieure, agent à jour : champ absent, et rien n'est ajouté au réencodage.
        let old = br#"{"type":"key","code":"Numpad7","down":true,"input_seq":3}"#;
        let parsed = DesktopControl::parse_from(old, LegRole::Viewer).expect("ancien message");
        assert!(matches!(parsed, DesktopControl::Key { num_lock: None, .. }));
        assert!(
            !String::from_utf8(parsed.to_json().expect("encodage"))
                .expect("utf-8")
                .contains("num_lock")
        );

        // Console à jour : le champ survit au réencodage (le relais renumérote les entrées).
        for state in [true, false] {
            let json = serde_json::json!({"type": "key", "code": "Numpad7", "down": true, "input_seq": 3, "num_lock": state});
            let control = serde_json::from_value::<DesktopControl>(json.clone()).expect("lecture");
            assert!(
                matches!(control, DesktopControl::Key { num_lock, .. } if num_lock == Some(state))
            );
            assert_eq!(serde_json::to_value(&control).expect("json"), json);
        }

        // Console à jour, agent antérieur : sa forme du message ignore le champ inconnu.
        #[derive(Deserialize)]
        #[serde(tag = "type", rename_all = "snake_case")]
        enum Former {
            Key {
                code: String,
                down: bool,
                input_seq: u32,
            },
        }
        let new = br#"{"type":"key","code":"Numpad7","down":true,"input_seq":3,"num_lock":true}"#;
        let Former::Key {
            code,
            down,
            input_seq,
        } = serde_json::from_slice(new).expect("lecture");
        assert_eq!((code.as_str(), down, input_seq), ("Numpad7", true, 3));
    }

    #[test]
    fn chaque_controle_n_est_recevable_que_de_sa_jambe() {
        let viewer_only = DesktopControl::PointerMove {
            x: 1,
            y: 1,
            input_seq: 1,
        };
        let agent_only = DesktopControl::Stats {
            fps: 30,
            kbps: 2000,
            frames_encoded: 10,
            cpu_permille: 85,
        };
        let both = DesktopControl::Clipboard { text: "é".into() };
        assert!(viewer_only.allowed_from(LegRole::Viewer));
        assert!(!viewer_only.allowed_from(LegRole::Agent));
        assert!(agent_only.allowed_from(LegRole::Agent));
        assert!(!agent_only.allowed_from(LegRole::Viewer));
        assert!(both.allowed_from(LegRole::Agent) && both.allowed_from(LegRole::Viewer));

        assert_eq!(
            DesktopControl::parse_from(&agent_only.to_json().expect("encodage"), LegRole::Viewer),
            Err(DesktopControlError::WrongLeg)
        );
        assert_eq!(
            DesktopControl::parse_from(&viewer_only.to_json().expect("encodage"), LegRole::Viewer),
            Ok(viewer_only)
        );
        // Le consentement ne vient que de l'agent : un spectateur ne peut pas le simuler.
        let consent = DesktopControl::Consent {
            state: ConsentState::Granted,
        };
        assert_eq!(
            DesktopControl::parse_from(&consent.to_json().expect("encodage"), LegRole::Viewer),
            Err(DesktopControlError::WrongLeg)
        );
        assert_eq!(
            DesktopControl::parse_from(&consent.to_json().expect("encodage"), LegRole::Agent),
            Ok(consent)
        );
        assert_eq!(
            DesktopControl::parse_from(br#"{"type":"sudo"}"#, LegRole::Viewer),
            Err(DesktopControlError::Unreadable)
        );
    }

    #[test]
    fn les_bornes_des_controles_sont_verifiees() {
        let refused = [
            DesktopControl::Key {
                code: String::new(),
                down: true,
                input_seq: 0,
                num_lock: None,
            },
            DesktopControl::Key {
                code: "K".repeat(MAX_KEY_CODE_LEN + 1),
                down: true,
                input_seq: 0,
                num_lock: None,
            },
            DesktopControl::Key {
                code: "Key A".into(),
                down: true,
                input_seq: 0,
                num_lock: None,
            },
            DesktopControl::Clipboard {
                text: "x".repeat(MAX_CLIPBOARD_BYTES + 1),
            },
            DesktopControl::Quality {
                max_kbps: MIN_BITRATE_KBPS - 1,
                max_fps: 30,
            },
            DesktopControl::Quality {
                max_kbps: 4000,
                max_fps: MAX_FPS + 1,
            },
            DesktopControl::SelectScreen {
                screen: Some(MAX_SCREENS as u8),
            },
        ];
        for control in refused {
            assert!(control.validate().is_err(), "{control:?}");
        }
        let accepted = [
            DesktopControl::Key {
                code: "ArrowLeft".into(),
                down: false,
                input_seq: 1,
                num_lock: None,
            },
            DesktopControl::Quality {
                max_kbps: 4000,
                max_fps: 30,
            },
            DesktopControl::SelectScreen { screen: Some(0) },
            DesktopControl::Clipboard {
                text: "x".repeat(MAX_CLIPBOARD_BYTES),
            },
        ];
        for control in accepted {
            assert_eq!(control.validate(), Ok(()), "{control:?}");
        }
    }

    #[test]
    fn les_controles_mobiles_font_l_aller_retour_en_json() {
        let cases = [
            (
                DesktopControl::MobileAction {
                    action: MobileAction::Back,
                    input_seq: 3,
                },
                serde_json::json!({"type": "mobile_action", "action": "back", "input_seq": 3}),
            ),
            (
                DesktopControl::MobileAction {
                    action: MobileAction::Notifications,
                    input_seq: 4,
                },
                serde_json::json!({
                    "type": "mobile_action", "action": "notifications", "input_seq": 4
                }),
            ),
            (
                DesktopControl::TypeText {
                    text: "Bonjour é".into(),
                    input_seq: 5,
                },
                serde_json::json!({"type": "type_text", "text": "Bonjour é", "input_seq": 5}),
            ),
            (
                DesktopControl::OperatorMessage {
                    text: "Je prends la main".into(),
                },
                serde_json::json!({"type": "operator_message", "text": "Je prends la main"}),
            ),
            (
                DesktopControl::ControlPaused { paused: true },
                serde_json::json!({"type": "control_paused", "paused": true}),
            ),
            (
                DesktopControl::RequestAccessibility,
                serde_json::json!({"type": "request_accessibility"}),
            ),
            (
                DesktopControl::ControlAvailable { available: false },
                serde_json::json!({"type": "control_available", "available": false}),
            ),
            (
                DesktopControl::SecureAttentionUnavailable,
                serde_json::json!({"type": "secure_attention_unavailable"}),
            ),
        ];
        for (control, json) in cases {
            assert_eq!(serde_json::to_value(&control).expect("json"), json);
            assert_eq!(
                serde_json::from_value::<DesktopControl>(json).expect("lecture"),
                control
            );
        }
        for (action, name) in [
            (MobileAction::Back, "back"),
            (MobileAction::Home, "home"),
            (MobileAction::Recents, "recents"),
            (MobileAction::Notifications, "notifications"),
        ] {
            assert_eq!(serde_json::to_value(action).expect("json"), name);
        }
        // Action inconnue (agent ou navigateur plus récent) : message illisible, refusé.
        assert_eq!(
            DesktopControl::parse_from(
                br#"{"type":"mobile_action","action":"power","input_seq":1}"#,
                LegRole::Viewer
            ),
            Err(DesktopControlError::Unreadable)
        );
    }

    #[test]
    fn les_controles_mobiles_viennent_de_la_bonne_jambe() {
        for control in [
            DesktopControl::MobileAction {
                action: MobileAction::Home,
                input_seq: 1,
            },
            DesktopControl::TypeText {
                text: "a".into(),
                input_seq: 2,
            },
            DesktopControl::OperatorMessage {
                text: "Bonjour".into(),
            },
            DesktopControl::RequestAccessibility,
        ] {
            let json = control.to_json().expect("json");
            assert_eq!(
                DesktopControl::parse_from(&json, LegRole::Viewer),
                Ok(control)
            );
            assert_eq!(
                DesktopControl::parse_from(&json, LegRole::Agent),
                Err(DesktopControlError::WrongLeg)
            );
        }
        for control in [
            DesktopControl::ControlPaused { paused: false },
            DesktopControl::ControlAvailable { available: false },
            DesktopControl::SecureAttentionUnavailable,
        ] {
            let json = control.to_json().expect("json");
            assert_eq!(
                DesktopControl::parse_from(&json, LegRole::Agent),
                Ok(control)
            );
            assert_eq!(
                DesktopControl::parse_from(&json, LegRole::Viewer),
                Err(DesktopControlError::WrongLeg)
            );
        }
    }

    #[test]
    fn les_entrees_mobiles_sont_numerotees_le_message_du_technicien_non() {
        let mut action = DesktopControl::MobileAction {
            action: MobileAction::Recents,
            input_seq: 7,
        };
        let Some((Numbered::Input, seq)) = action.seq_mut() else {
            panic!("entrée numérotée attendue");
        };
        *seq = 70;
        assert_eq!(
            action,
            DesktopControl::MobileAction {
                action: MobileAction::Recents,
                input_seq: 70,
            }
        );
        let mut text = DesktopControl::TypeText {
            text: "x".into(),
            input_seq: 8,
        };
        assert!(matches!(text.seq_mut(), Some((Numbered::Input, 8))));
        let mut message = DesktopControl::OperatorMessage { text: "x".into() };
        assert!(message.seq_mut().is_none());
        let mut paused = DesktopControl::ControlPaused { paused: true };
        assert!(paused.seq_mut().is_none());
        assert!(DesktopControl::RequestAccessibility.seq_mut().is_none());
    }

    #[test]
    fn le_texte_saisi_et_le_message_du_technicien_sont_bornes() {
        let refused = [
            DesktopControl::TypeText {
                text: String::new(),
                input_seq: 1,
            },
            DesktopControl::TypeText {
                text: "x".repeat(MAX_TYPED_TEXT_BYTES + 1),
                input_seq: 1,
            },
            DesktopControl::OperatorMessage { text: "  ".into() },
            DesktopControl::OperatorMessage {
                text: "x".repeat(MAX_OPERATOR_MESSAGE_BYTES + 1),
            },
            // La borne est en octets : 251 « é » font 502 octets.
            DesktopControl::OperatorMessage {
                text: "é".repeat(251),
            },
        ];
        for control in refused {
            assert!(control.validate().is_err(), "{control:?}");
        }
        let accepted = [
            DesktopControl::TypeText {
                text: "x".repeat(MAX_TYPED_TEXT_BYTES),
                input_seq: 1,
            },
            DesktopControl::OperatorMessage {
                text: "x".repeat(MAX_OPERATOR_MESSAGE_BYTES),
            },
        ];
        for control in accepted {
            assert_eq!(control.validate(), Ok(()), "{control:?}");
        }
    }
}
