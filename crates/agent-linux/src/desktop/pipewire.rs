//! Lecture d'un flux vidéo PipeWire : l'écran que Mutter (GNOME) ou KWin (KDE Plasma) partage sous
//! Wayland (`docs/adr/0025-bureau-distant-wayland.md`, note `docs/reference/wayland-gnome-kde.md`).
//!
//! `libpipewire-0.3.so.0` est **chargée à l'exécution** (`dlopen`), jamais liée : le binaire de
//! l'agent démarre sur un serveur sans PipeWire, et la chaîne de construction croisée (zig, glibc
//! 2.34) n'a ni en-têtes ni bibliothèque du système. Les déclarations ci-dessous reprennent l'ABI
//! stable de PipeWire 0.3/1.x (`pipewire/stream.h`, `spa/buffer/buffer.h`, `spa/utils/hook.h`) ; les
//! paramètres (`EnumFormat`, `Buffers`) sont écrits au format SPA POD par [`pod`], sans les fonctions
//! « inline » des en-têtes.
//!
//! Un [`Stream`] se connecte au nœud annoncé par le compositeur, demande une image brute BGRx (ou
//! BGRA, RGBx, RGBA) en mémoire partagée (MemFd, MemPtr : pas de DMA-BUF, faute de modificateur
//! annoncé), et garde la **dernière image** reçue ; la capture la copie quand elle a changé. Le
//! compositeur n'envoie une image que si l'écran a changé.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Once};
use std::time::{Duration, Instant};

use rmm_desktop::DesktopError;
use rmm_desktop::pixels::Frame;

/// Bibliothèque chargée à l'exécution (paquets `libpipewire-0.3-0` / `pipewire-libs`).
pub const LIBRARY: &str = "libpipewire-0.3.so.0";

/// `SPA_DIRECTION_INPUT` : le flux reçoit des images.
const DIRECTION_INPUT: u32 = 0;
/// `PW_STREAM_FLAG_AUTOCONNECT | PW_STREAM_FLAG_MAP_BUFFERS | PW_STREAM_FLAG_DONT_RECONNECT` : le
/// nœud retiré par le compositeur arrête le flux au lieu de le laisser en attente d'un autre.
const STREAM_FLAGS: u32 = (1 << 0) | (1 << 2) | (1 << 7);
/// `PW_VERSION_STREAM_EVENTS`.
const STREAM_EVENTS_VERSION: u32 = 2;
/// `SPA_DATA_MemPtr`, `SPA_DATA_MemFd`, `SPA_DATA_DmaBuf`.
const DATA_MEM_PTR: u32 = 1;
const DATA_MEM_FD: u32 = 2;
const DATA_DMA_BUF: u32 = 3;
/// `SPA_CHUNK_FLAG_CORRUPTED`.
const CHUNK_CORRUPTED: i32 = 1;
/// `PW_STREAM_STATE_ERROR`, `…_UNCONNECTED`.
const STATE_ERROR: c_int = -1;
const STATE_UNCONNECTED: c_int = 0;

/// Format de pixels négocié (`enum spa_video_format`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    Bgrx,
    Bgra,
    Rgbx,
    Rgba,
}

impl PixelFormat {
    /// Formats proposés au compositeur, par ordre de préférence (BGR : copie sans conversion).
    pub const OFFERED: [Self; 4] = [Self::Bgrx, Self::Bgra, Self::Rgbx, Self::Rgba];

    pub fn spa_id(self) -> u32 {
        match self {
            Self::Rgbx => 7,
            Self::Bgrx => 8,
            Self::Rgba => 11,
            Self::Bgra => 12,
        }
    }

    pub fn from_spa_id(id: u32) -> Option<Self> {
        Self::OFFERED.into_iter().find(|f| f.spa_id() == id)
    }

    /// Rouge et bleu à échanger pour obtenir du BGRA.
    fn swapped(self) -> bool {
        matches!(self, Self::Rgbx | Self::Rgba)
    }
}

/// Écriture et lecture des paramètres au format SPA POD (`spa/pod/pod.h`) : en-tête de 8 octets
/// (taille du corps, type), corps aligné sur 8 octets, entiers dans l'ordre de la machine.
pub mod pod {
    use super::PixelFormat;

    const TYPE_ID: u32 = 3;
    const TYPE_INT: u32 = 4;
    const TYPE_RECTANGLE: u32 = 10;
    const TYPE_FRACTION: u32 = 11;
    const TYPE_OBJECT: u32 = 15;
    const TYPE_CHOICE: u32 = 19;
    const CHOICE_RANGE: u32 = 1;
    const CHOICE_ENUM: u32 = 3;
    /// `SPA_TYPE_OBJECT_Format`, `SPA_TYPE_OBJECT_ParamBuffers`.
    const OBJECT_FORMAT: u32 = 0x4_0003;
    const OBJECT_BUFFERS: u32 = 0x4_0004;
    /// `SPA_PARAM_EnumFormat`, `SPA_PARAM_Format`, `SPA_PARAM_Buffers`.
    pub const PARAM_ENUM_FORMAT: u32 = 3;
    pub const PARAM_FORMAT: u32 = 4;
    const PARAM_BUFFERS: u32 = 5;
    /// Clés de `SPA_TYPE_OBJECT_Format` (`spa/param/format.h`).
    const FORMAT_MEDIA_TYPE: u32 = 1;
    const FORMAT_MEDIA_SUBTYPE: u32 = 2;
    const FORMAT_VIDEO_FORMAT: u32 = 0x2_0001;
    const FORMAT_VIDEO_SIZE: u32 = 0x2_0003;
    const FORMAT_VIDEO_FRAMERATE: u32 = 0x2_0004;
    /// `SPA_MEDIA_TYPE_video`, `SPA_MEDIA_SUBTYPE_raw`.
    const MEDIA_VIDEO: u32 = 2;
    const SUBTYPE_RAW: u32 = 1;
    /// `SPA_PARAM_BUFFERS_dataType`.
    const BUFFERS_DATA_TYPE: u32 = 6;

    /// Cadence la plus haute demandée au compositeur (celle de la chaîne de capture, au plus).
    pub const MAX_FPS: u32 = 30;
    /// Plus grande image acceptée (côté de 16 384 pixels, comme les compositeurs).
    const MAX_SIDE: u32 = 16_384;

    /// Un POD, aligné sur 8 octets (les pointeurs remis à PipeWire en dépendent).
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Pod(Vec<u64>);

    impl Pod {
        fn from_bytes(bytes: &[u8]) -> Self {
            let words = bytes
                .chunks(8)
                .map(|chunk| {
                    let mut word = [0u8; 8];
                    word[..chunk.len()].copy_from_slice(chunk);
                    u64::from_ne_bytes(word)
                })
                .collect();
            Self(words)
        }

        pub fn as_ptr(&self) -> *const u8 {
            self.0.as_ptr().cast()
        }

        pub fn bytes(&self) -> Vec<u8> {
            self.0.iter().flat_map(|w| w.to_ne_bytes()).collect()
        }
    }

    fn pad8(out: &mut Vec<u8>) {
        while !out.len().is_multiple_of(8) {
            out.push(0);
        }
    }

    fn header(out: &mut Vec<u8>, size: u32, kind: u32) {
        out.extend_from_slice(&size.to_ne_bytes());
        out.extend_from_slice(&kind.to_ne_bytes());
    }

    fn id(out: &mut Vec<u8>, value: u32) {
        header(out, 4, TYPE_ID);
        out.extend_from_slice(&value.to_ne_bytes());
        pad8(out);
    }

    fn int(out: &mut Vec<u8>, value: i32) {
        header(out, 4, TYPE_INT);
        out.extend_from_slice(&value.to_ne_bytes());
        pad8(out);
    }

    /// Choix (`SPA_TYPE_Choice`) de valeurs de 4 ou 8 octets, de type `child`.
    fn choice(out: &mut Vec<u8>, kind: u32, child: u32, values: &[&[u8]]) {
        let child_size = values.first().map_or(0, |v| v.len());
        let body = 16 + child_size * values.len();
        header(out, body as u32, TYPE_CHOICE);
        out.extend_from_slice(&kind.to_ne_bytes());
        out.extend_from_slice(&0u32.to_ne_bytes());
        header(out, child_size as u32, child);
        for value in values {
            out.extend_from_slice(value);
        }
        pad8(out);
    }

    fn pair(a: u32, b: u32) -> [u8; 8] {
        let mut bytes = [0u8; 8];
        bytes[..4].copy_from_slice(&a.to_ne_bytes());
        bytes[4..].copy_from_slice(&b.to_ne_bytes());
        bytes
    }

    /// Objet `(kind, param)` dont `props` écrit les propriétés.
    fn object(kind: u32, param: u32, props: impl FnOnce(&mut Vec<u8>)) -> Pod {
        let mut body = Vec::new();
        body.extend_from_slice(&kind.to_ne_bytes());
        body.extend_from_slice(&param.to_ne_bytes());
        props(&mut body);
        let mut out = Vec::with_capacity(body.len() + 8);
        header(&mut out, body.len() as u32, TYPE_OBJECT);
        out.extend_from_slice(&body);
        Pod::from_bytes(&out)
    }

    fn prop(out: &mut Vec<u8>, key: u32) {
        out.extend_from_slice(&key.to_ne_bytes());
        out.extend_from_slice(&0u32.to_ne_bytes());
    }

    /// `EnumFormat` : vidéo brute, formats [`PixelFormat::OFFERED`], toute taille, cadence de
    /// [`MAX_FPS`] images par seconde au plus (au-delà, des copies que la capture ne lirait pas).
    pub fn enum_format() -> Pod {
        object(OBJECT_FORMAT, PARAM_ENUM_FORMAT, |out| {
            prop(out, FORMAT_MEDIA_TYPE);
            id(out, MEDIA_VIDEO);
            prop(out, FORMAT_MEDIA_SUBTYPE);
            id(out, SUBTYPE_RAW);
            prop(out, FORMAT_VIDEO_FORMAT);
            // Énumération : la première valeur est la valeur par défaut.
            let formats: Vec<[u8; 4]> = std::iter::once(PixelFormat::OFFERED[0])
                .chain(PixelFormat::OFFERED)
                .map(|f| f.spa_id().to_ne_bytes())
                .collect();
            let values: Vec<&[u8]> = formats.iter().map(|f| f.as_slice()).collect();
            choice(out, CHOICE_ENUM, TYPE_ID, &values);
            prop(out, FORMAT_VIDEO_SIZE);
            choice(
                out,
                CHOICE_RANGE,
                TYPE_RECTANGLE,
                &[&pair(1920, 1080), &pair(1, 1), &pair(MAX_SIDE, MAX_SIDE)],
            );
            prop(out, FORMAT_VIDEO_FRAMERATE);
            choice(
                out,
                CHOICE_RANGE,
                TYPE_FRACTION,
                &[&pair(MAX_FPS, 1), &pair(0, 1), &pair(MAX_FPS, 1)],
            );
        })
    }

    /// `Buffers` : mémoire partagée lisible directement (MemFd ou MemPtr), jamais DMA-BUF.
    pub fn buffers() -> Pod {
        object(OBJECT_BUFFERS, PARAM_BUFFERS, |out| {
            prop(out, BUFFERS_DATA_TYPE);
            int(out, (1 << super::DATA_MEM_FD) | (1 << super::DATA_MEM_PTR));
        })
    }

    /// Format vidéo négocié, lu dans un paramètre `Format`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct VideoFormat {
        pub format: Option<PixelFormat>,
        /// Identifiant SPA reçu (pour le journal quand il n'est pas pris en charge).
        pub spa_format: u32,
        pub width: u32,
        pub height: u32,
    }

    fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
        let slice = bytes.get(at..at + 4)?;
        Some(u32::from_ne_bytes(slice.try_into().ok()?))
    }

    /// Valeur d'une propriété : `(type, corps)` ; un choix rend sa première valeur.
    fn value(kind: u32, body: &[u8]) -> Option<(u32, &[u8])> {
        if kind != TYPE_CHOICE {
            return Some((kind, body));
        }
        let size = u32_at(body, 8)? as usize;
        let child = u32_at(body, 12)?;
        Some((child, body.get(16..16 + size)?))
    }

    /// Lit un objet `Format` (vidéo brute) ; `None` s'il est illisible ou d'un autre type.
    pub fn parse_video_format(pod: &[u8]) -> Option<VideoFormat> {
        let size = u32_at(pod, 0)? as usize;
        if u32_at(pod, 4)? != TYPE_OBJECT || u32_at(pod, 8)? != OBJECT_FORMAT {
            return None;
        }
        let body = pod.get(8..8 + size)?;
        let mut at = 8;
        let mut found = (None, None);
        while at + 16 <= body.len() {
            let key = u32_at(body, at)?;
            let value_size = u32_at(body, at + 8)? as usize;
            let kind = u32_at(body, at + 12)?;
            let raw = body.get(at + 16..at + 16 + value_size)?;
            let (kind, raw) = value(kind, raw)?;
            match (key, kind) {
                (FORMAT_VIDEO_FORMAT, TYPE_ID) => found.0 = u32_at(raw, 0),
                (FORMAT_VIDEO_SIZE, TYPE_RECTANGLE) => {
                    found.1 = Some((u32_at(raw, 0)?, u32_at(raw, 4)?));
                }
                _ => {}
            }
            at += 16 + value_size.div_ceil(8) * 8;
        }
        let (spa_format, (width, height)) = (found.0?, found.1?);
        Some(VideoFormat {
            format: PixelFormat::from_spa_id(spa_format),
            spa_format,
            width,
            height,
        })
    }
}

// --- ABI de libpipewire (structures lues ou fournies) ---

#[repr(C)]
struct SpaList {
    next: *mut SpaList,
    prev: *mut SpaList,
}

/// `struct spa_hook` : tenu par l'appelant, rempli par PipeWire.
#[repr(C)]
struct SpaHook {
    link: SpaList,
    funcs: *const c_void,
    data: *mut c_void,
    removed: *const c_void,
    private: *mut c_void,
}

#[repr(C)]
struct SpaChunk {
    offset: u32,
    size: u32,
    stride: i32,
    flags: i32,
}

#[repr(C)]
struct SpaData {
    kind: u32,
    flags: u32,
    fd: i64,
    mapoffset: u32,
    maxsize: u32,
    data: *mut c_void,
    chunk: *mut SpaChunk,
}

#[repr(C)]
struct SpaBuffer {
    n_metas: u32,
    n_datas: u32,
    metas: *mut c_void,
    datas: *mut SpaData,
}

/// Début de `struct pw_buffer` (seul le premier champ est lu).
#[repr(C)]
struct PwBuffer {
    buffer: *mut SpaBuffer,
}

type Callback = Option<unsafe extern "C" fn()>;

/// `struct pw_stream_events`, version 2.
#[repr(C)]
struct StreamEvents {
    version: u32,
    destroy: Callback,
    state_changed: Option<unsafe extern "C" fn(*mut c_void, c_int, c_int, *const c_char)>,
    control_info: Callback,
    io_changed: Callback,
    param_changed: Option<unsafe extern "C" fn(*mut c_void, u32, *const u8)>,
    add_buffer: Callback,
    remove_buffer: Callback,
    process: Option<unsafe extern "C" fn(*mut c_void)>,
    drained: Callback,
    command: Callback,
    trigger_done: Callback,
}

static EVENTS: StreamEvents = StreamEvents {
    version: STREAM_EVENTS_VERSION,
    destroy: None,
    state_changed: Some(on_state_changed),
    control_info: None,
    io_changed: None,
    param_changed: Some(on_param_changed),
    add_buffer: None,
    remove_buffer: None,
    process: Some(on_process),
    drained: None,
    command: None,
    trigger_done: None,
};

/// Fonctions de libpipewire utilisées, résolues au chargement.
struct Api {
    init: unsafe extern "C" fn(*mut c_int, *mut *mut *mut c_char),
    thread_loop_new: unsafe extern "C" fn(*const c_char, *const c_void) -> *mut c_void,
    thread_loop_get_loop: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    thread_loop_start: unsafe extern "C" fn(*mut c_void) -> c_int,
    thread_loop_stop: unsafe extern "C" fn(*mut c_void),
    thread_loop_destroy: unsafe extern "C" fn(*mut c_void),
    thread_loop_lock: unsafe extern "C" fn(*mut c_void),
    thread_loop_unlock: unsafe extern "C" fn(*mut c_void),
    context_new: unsafe extern "C" fn(*mut c_void, *mut c_void, usize) -> *mut c_void,
    context_connect: unsafe extern "C" fn(*mut c_void, *mut c_void, usize) -> *mut c_void,
    context_destroy: unsafe extern "C" fn(*mut c_void),
    core_disconnect: unsafe extern "C" fn(*mut c_void) -> c_int,
    properties_new_string: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    stream_new: unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_void) -> *mut c_void,
    stream_add_listener:
        unsafe extern "C" fn(*mut c_void, *mut SpaHook, *const StreamEvents, *mut c_void),
    stream_connect: unsafe extern "C" fn(*mut c_void, u32, u32, u32, *mut *const u8, u32) -> c_int,
    stream_destroy: unsafe extern "C" fn(*mut c_void),
    stream_dequeue_buffer: unsafe extern "C" fn(*mut c_void) -> *mut PwBuffer,
    stream_queue_buffer: unsafe extern "C" fn(*mut c_void, *mut PwBuffer) -> c_int,
    stream_update_params: unsafe extern "C" fn(*mut c_void, *mut *const u8, u32) -> c_int,
    /// Tient la bibliothèque chargée tant qu'une fonction peut être appelée.
    _library: libloading::Library,
}

impl Api {
    fn load() -> Result<Self, String> {
        // SAFETY : charger libpipewire exécute ses constructeurs, sans précondition de notre part ;
        // chaque symbole est ensuite lu avec la signature de `pipewire/*.h` (ABI stable 0.3/1.x).
        unsafe {
            let library = libloading::Library::new(LIBRARY).map_err(|e| e.to_string())?;
            macro_rules! symbol {
                ($name:literal) => {
                    *library
                        .get(concat!($name, "\0").as_bytes())
                        .map_err(|e| format!("{} : {e}", $name))?
                };
            }
            Ok(Self {
                init: symbol!("pw_init"),
                thread_loop_new: symbol!("pw_thread_loop_new"),
                thread_loop_get_loop: symbol!("pw_thread_loop_get_loop"),
                thread_loop_start: symbol!("pw_thread_loop_start"),
                thread_loop_stop: symbol!("pw_thread_loop_stop"),
                thread_loop_destroy: symbol!("pw_thread_loop_destroy"),
                thread_loop_lock: symbol!("pw_thread_loop_lock"),
                thread_loop_unlock: symbol!("pw_thread_loop_unlock"),
                context_new: symbol!("pw_context_new"),
                context_connect: symbol!("pw_context_connect"),
                context_destroy: symbol!("pw_context_destroy"),
                core_disconnect: symbol!("pw_core_disconnect"),
                properties_new_string: symbol!("pw_properties_new_string"),
                stream_new: symbol!("pw_stream_new"),
                stream_add_listener: symbol!("pw_stream_add_listener"),
                stream_connect: symbol!("pw_stream_connect"),
                stream_destroy: symbol!("pw_stream_destroy"),
                stream_dequeue_buffer: symbol!("pw_stream_dequeue_buffer"),
                stream_queue_buffer: symbol!("pw_stream_queue_buffer"),
                stream_update_params: symbol!("pw_stream_update_params"),
                _library: library,
            })
        }
    }
}

/// Échec de l'ouverture d'un flux.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StreamError {
    /// libpipewire absente ou incomplète.
    #[error("{LIBRARY} indisponible : {0}")]
    Library(String),
    /// Démon PipeWire de la session injoignable, ou flux refusé.
    #[error("PipeWire : {0}")]
    Connect(String),
    /// Aucune image dans le délai (format refusé, nœud disparu…).
    #[error("PipeWire : {0}")]
    NoImage(String),
}

/// Dernière image reçue d'un flux.
#[derive(Debug, Default)]
struct Latest {
    format: Option<pod::VideoFormat>,
    width: u32,
    height: u32,
    /// Image en BGRA, `width * 4` octets par ligne.
    data: Vec<u8>,
    /// Numéro de l'image (0 : aucune).
    serial: u64,
    /// Flux arrêté (fin du partage côté compositeur, erreur).
    ended: Option<String>,
}

/// État partagé entre le fil de PipeWire et la capture.
struct Shared {
    latest: Mutex<Latest>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Latest> {
        self.latest
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Données des fonctions de rappel (adresse stable : en boîte, détruites après le flux).
struct CallbackData {
    api: Arc<Api>,
    shared: Arc<Shared>,
    stream: *mut c_void,
}

/// Copie une image `src` (format `format`, pas `stride`) en BGRA dans `latest`.
fn store(
    latest: &mut Latest,
    format: PixelFormat,
    src: &[u8],
    stride: usize,
    width: u32,
    height: u32,
) {
    let line = width as usize * 4;
    latest.data.resize(line * height as usize, 0);
    for row in 0..height as usize {
        let Some(from) = src.get(row * stride..row * stride + line) else {
            break;
        };
        let to = &mut latest.data[row * line..(row + 1) * line];
        to.copy_from_slice(from);
        if format.swapped() {
            for pixel in to.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
        }
    }
    latest.width = width;
    latest.height = height;
    latest.serial += 1;
}

unsafe extern "C" fn on_state_changed(
    data: *mut c_void,
    _old: c_int,
    state: c_int,
    error: *const c_char,
) {
    // SAFETY : `data` est le `CallbackData` donné à `pw_stream_add_listener`, vivant tant que le
    // flux existe ; `error` est une chaîne C ou nul.
    let data = unsafe { &*(data.cast::<CallbackData>()) };
    if state == STATE_ERROR || state == STATE_UNCONNECTED {
        let reason = if error.is_null() {
            "flux arrêté".to_owned()
        } else {
            // SAFETY : chaîne terminée par un zéro, fournie par PipeWire.
            unsafe { CStr::from_ptr(error) }
                .to_string_lossy()
                .into_owned()
        };
        tracing::info!(state, %reason, "flux PipeWire arrêté");
        data.shared.lock().ended = Some(reason);
        data.shared.changed.notify_all();
    }
}

unsafe extern "C" fn on_param_changed(data: *mut c_void, id: u32, param: *const u8) {
    if id != pod::PARAM_FORMAT || param.is_null() {
        return;
    }
    // SAFETY : voir `on_state_changed` ; `param` est un POD complet (en-tête puis corps).
    let data = unsafe { &*(data.cast::<CallbackData>()) };
    // SAFETY : l'en-tête d'un POD fait 8 octets ; le corps suit, de la taille annoncée.
    let bytes = unsafe {
        let size = std::ptr::read_unaligned(param.cast::<u32>()) as usize;
        std::slice::from_raw_parts(param, 8 + size)
    };
    let format = pod::parse_video_format(bytes);
    tracing::info!(?format, "format du flux PipeWire");
    data.shared.lock().format = format;
    if format.is_some_and(|f| f.format.is_some()) {
        let buffers = pod::buffers();
        let mut params = [buffers.as_ptr()];
        // SAFETY : appelé depuis le fil de PipeWire (verrou tenu), POD valide pendant l'appel.
        let result =
            unsafe { (data.api.stream_update_params)(data.stream, params.as_mut_ptr(), 1) };
        if result < 0 {
            tracing::warn!(result, "paramètres des tampons refusés");
        }
    } else {
        data.shared.lock().ended = Some(format!("format d'image non pris en charge ({format:?})"));
        data.shared.changed.notify_all();
    }
}

unsafe extern "C" fn on_process(data: *mut c_void) {
    // SAFETY : voir `on_state_changed`.
    let data = unsafe { &*(data.cast::<CallbackData>()) };
    // Seule la dernière image compte : les précédentes sont rendues sans être lues.
    let mut newest: *mut PwBuffer = std::ptr::null_mut();
    loop {
        // SAFETY : fil de PipeWire, flux vivant.
        let buffer = unsafe { (data.api.stream_dequeue_buffer)(data.stream) };
        if buffer.is_null() {
            break;
        }
        if !newest.is_null() {
            // SAFETY : tampon obtenu de ce flux, rendu une seule fois.
            unsafe { (data.api.stream_queue_buffer)(data.stream, newest) };
        }
        newest = buffer;
    }
    if newest.is_null() {
        return;
    }
    // SAFETY : tampon rempli par PipeWire (MAP_BUFFERS : mémoire projetée), lu avant d'être rendu.
    unsafe { read_buffer(data, newest) };
    // SAFETY : rendu au flux après lecture.
    unsafe { (data.api.stream_queue_buffer)(data.stream, newest) };
}

/// Copie le tampon `buffer` dans l'état partagé.
///
/// # Safety
///
/// `buffer` vient de `pw_stream_dequeue_buffer` sur ce flux et n'a pas encore été rendu.
unsafe fn read_buffer(data: &CallbackData, buffer: *mut PwBuffer) {
    // SAFETY : précondition de la fonction.
    let spa = unsafe { (*buffer).buffer };
    // SAFETY : `spa_buffer` de PipeWire, au moins `n_datas` éléments dans `datas`.
    let Some(first) = (unsafe { spa.as_ref() })
        .filter(|spa| spa.n_datas > 0 && !spa.datas.is_null())
        .and_then(|spa| unsafe { spa.datas.as_ref() })
    else {
        return;
    };
    let mut latest = data.shared.lock();
    let Some(format) = latest.format else {
        return;
    };
    let Some(pixels) = format.format else {
        return;
    };
    if first.kind == DATA_DMA_BUF || first.data.is_null() || first.chunk.is_null() {
        if latest.ended.is_none() {
            latest.ended = Some(format!("tampon illisible (type {})", first.kind));
            data.shared.changed.notify_all();
        }
        return;
    }
    // SAFETY : `chunk` non nul, rempli par le producteur.
    let chunk = unsafe { &*first.chunk };
    if chunk.size == 0 || chunk.flags & CHUNK_CORRUPTED != 0 {
        return;
    }
    let width = format.width;
    let stride = usize::try_from(chunk.stride)
        .ok()
        .filter(|s| *s >= width as usize * 4)
        .unwrap_or(width as usize * 4);
    let maxsize = first.maxsize as usize;
    let offset = (chunk.offset as usize).min(maxsize);
    let size = (chunk.size as usize).min(maxsize - offset);
    let height = (size / stride).min(format.height as usize) as u32;
    // SAFETY : la zone `[offset, offset + size)` est dans les `maxsize` octets projetés.
    let src = unsafe { std::slice::from_raw_parts(first.data.cast::<u8>().add(offset), size) };
    store(&mut latest, pixels, src, stride, width, height);
    drop(latest);
    data.shared.changed.notify_all();
}

/// Un flux vidéo PipeWire ouvert sur un nœud.
pub struct Stream {
    api: Arc<Api>,
    shared: Arc<Shared>,
    thread_loop: *mut c_void,
    context: *mut c_void,
    core: *mut c_void,
    stream: *mut c_void,
    _hook: Box<SpaHook>,
    _callback: Box<CallbackData>,
    /// Dernière image remise à la capture.
    seen: u64,
}

// SAFETY : les pointeurs PipeWire ne sont touchés que sous le verrou de la boucle (création,
// destruction) ou par le fil de la boucle ; l'état partagé est protégé par un `Mutex`.
unsafe impl Send for Stream {}

static INIT: Once = Once::new();

impl Stream {
    /// Se connecte au nœud `node` du démon PipeWire de la session (`XDG_RUNTIME_DIR`) et attend la
    /// première image (au plus `patience`).
    pub fn open(node: u32, patience: Duration) -> Result<Self, StreamError> {
        let mut stream = Self::connect(node)?;
        stream.wait_first(Instant::now() + patience)?;
        Ok(stream)
    }

    /// Se connecte au nœud `node`, sans attendre d'image ([`Stream::wait_first`]).
    pub fn connect(node: u32) -> Result<Self, StreamError> {
        let api = Arc::new(Api::load().map_err(StreamError::Library)?);
        INIT.call_once(|| {
            // SAFETY : initialisation de libpipewire sans arguments, une fois par processus.
            unsafe { (api.init)(std::ptr::null_mut(), std::ptr::null_mut()) }
        });
        let shared = Arc::new(Shared {
            latest: Mutex::new(Latest::default()),
            changed: Condvar::new(),
        });
        let name = c"rmm-agent";
        // SAFETY : appels de l'API publique dans l'ordre documenté ; chaque pointeur rendu est
        // vérifié avant usage et libéré par `Drop` (ou ici en cas d'échec).
        unsafe {
            let thread_loop = (api.thread_loop_new)(name.as_ptr(), std::ptr::null());
            if thread_loop.is_null() {
                return Err(StreamError::Connect("boucle PipeWire non créée".into()));
            }
            let mut stream = Self {
                api: Arc::clone(&api),
                shared: Arc::clone(&shared),
                thread_loop,
                context: std::ptr::null_mut(),
                core: std::ptr::null_mut(),
                stream: std::ptr::null_mut(),
                _hook: Box::new(std::mem::zeroed()),
                _callback: Box::new(CallbackData {
                    api: Arc::clone(&api),
                    shared: Arc::clone(&shared),
                    stream: std::ptr::null_mut(),
                }),
                seen: 0,
            };
            stream.start(node)?;
            Ok(stream)
        }
    }

    /// Crée contexte, connexion et flux, puis démarre la boucle.
    ///
    /// # Safety
    ///
    /// Appelé une fois, juste après la création de la boucle.
    unsafe fn start(&mut self, node: u32) -> Result<(), StreamError> {
        let api = Arc::clone(&self.api);
        // SAFETY : voir `open` ; la boucle n'est pas encore démarrée, rien ne court en parallèle.
        unsafe {
            let event_loop = (api.thread_loop_get_loop)(self.thread_loop);
            self.context = (api.context_new)(event_loop, std::ptr::null_mut(), 0);
            if self.context.is_null() {
                return Err(StreamError::Connect("contexte PipeWire non créé".into()));
            }
            if (api.thread_loop_start)(self.thread_loop) < 0 {
                return Err(StreamError::Connect("boucle PipeWire non démarrée".into()));
            }
            (api.thread_loop_lock)(self.thread_loop);
            let result = self.connect_locked(node);
            (api.thread_loop_unlock)(self.thread_loop);
            result
        }
    }

    /// # Safety
    ///
    /// Verrou de la boucle tenu.
    unsafe fn connect_locked(&mut self, node: u32) -> Result<(), StreamError> {
        let api = Arc::clone(&self.api);
        // SAFETY : verrou tenu (précondition) ; pointeurs vérifiés.
        unsafe {
            self.core = (api.context_connect)(self.context, std::ptr::null_mut(), 0);
            if self.core.is_null() {
                return Err(StreamError::Connect(format!(
                    "démon de la session injoignable ({})",
                    std::io::Error::last_os_error()
                )));
            }
            let properties =
                CString::new("media.type=Video media.category=Capture media.role=Screen")
                    .map_err(|e| StreamError::Connect(e.to_string()))?;
            let props = (api.properties_new_string)(properties.as_ptr());
            self.stream = (api.stream_new)(self.core, c"rmm-agent".as_ptr(), props);
            if self.stream.is_null() {
                return Err(StreamError::Connect("flux non créé".into()));
            }
            self._callback.stream = self.stream;
            let data: *mut CallbackData = &mut *self._callback;
            (api.stream_add_listener)(self.stream, &mut *self._hook, &EVENTS, data.cast());
            let format = pod::enum_format();
            let mut params = [format.as_ptr()];
            let result = (api.stream_connect)(
                self.stream,
                DIRECTION_INPUT,
                node,
                STREAM_FLAGS,
                params.as_mut_ptr(),
                1,
            );
            if result < 0 {
                return Err(StreamError::Connect(format!(
                    "connexion au nœud {node} refusée ({})",
                    std::io::Error::from_raw_os_error(-result)
                )));
            }
        }
        Ok(())
    }

    /// Attend la première image jusqu'à `deadline`.
    pub fn wait_first(&mut self, deadline: Instant) -> Result<(), StreamError> {
        let mut latest = self.shared.lock();
        loop {
            if let Some(reason) = &latest.ended {
                return Err(StreamError::NoImage(reason.clone()));
            }
            if latest.serial > 0 {
                return Ok(());
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(StreamError::NoImage(
                    "aucune image dans le délai de démarrage".into(),
                ));
            }
            latest = self
                .shared
                .changed
                .wait_timeout(latest, deadline - now)
                .map(|(guard, _)| guard)
                .unwrap_or_else(|e| e.into_inner().0);
        }
    }

    /// Taille de la dernière image.
    pub fn size(&self) -> (u32, u32) {
        let latest = self.shared.lock();
        (latest.width, latest.height)
    }

    /// Copie la dernière image dans `frame` à la position `(x, y)` si elle a changé depuis la
    /// dernière copie (`force` : copie dans tous les cas). Rend `true` si une image a été copiée ;
    /// `Err` si le flux s'est arrêté.
    pub fn copy_into(
        &mut self,
        frame: &mut Frame,
        x: u32,
        y: u32,
        force: bool,
    ) -> Result<bool, DesktopError> {
        let latest = self.shared.lock();
        if let Some(reason) = &latest.ended {
            return Err(DesktopError::other("PipeWire", reason.clone()));
        }
        if latest.serial == 0 || (!force && latest.serial == self.seen) {
            return Ok(false);
        }
        frame.blit(
            x,
            y,
            &latest.data,
            latest.width as usize * 4,
            latest.width,
            latest.height,
        );
        self.seen = latest.serial;
        Ok(true)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let api = &self.api;
        // SAFETY : la boucle est arrêtée avant toute destruction : plus aucun rappel ne court ;
        // chaque objet est détruit une fois, dans l'ordre inverse de sa création.
        unsafe {
            (api.thread_loop_stop)(self.thread_loop);
            if !self.stream.is_null() {
                (api.stream_destroy)(self.stream);
            }
            if !self.core.is_null() && (api.core_disconnect)(self.core) < 0 {
                tracing::debug!("déconnexion de PipeWire en erreur");
            }
            if !self.context.is_null() {
                (api.context_destroy)(self.context);
            }
            (api.thread_loop_destroy)(self.thread_loop);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::pod::{self, VideoFormat};
    use super::*;

    fn words(pod: &pod::Pod) -> Vec<u32> {
        pod.bytes()
            .chunks(4)
            .map(|c| u32::from_ne_bytes(c.try_into().expect("mot")))
            .collect()
    }

    #[test]
    fn le_parametre_enum_format_suit_le_format_spa_pod() {
        let format = pod::enum_format();
        let w = words(&format);
        // En-tête : taille du corps, objet ; corps : Format, EnumFormat.
        assert_eq!(w[1], 15);
        assert_eq!(w[0] as usize + 8, format.bytes().len());
        assert_eq!(&w[2..4], &[0x4_0003, 3]);
        // mediaType = video (Id 2), mediaSubtype = raw (Id 1).
        assert_eq!(&w[4..10], &[1, 0, 4, 3, 2, 0]);
        assert_eq!(&w[10..16], &[2, 0, 4, 3, 1, 0]);
        // Format : choix énuméré d'Id, BGRx par défaut puis BGRx, BGRA, RGBx, RGBA.
        assert_eq!(&w[16..18], &[0x2_0001, 0]);
        assert_eq!(&w[18..24], &[16 + 5 * 4, 19, 3, 0, 4, 3]);
        assert_eq!(&w[24..29], &[8, 8, 12, 7, 11]);
        // Aligné sur 8 octets.
        assert_eq!(format.bytes().len() % 8, 0);
    }

    #[test]
    fn le_parametre_buffers_demande_de_la_memoire_partagee() {
        let w = words(&pod::buffers());
        assert_eq!(&w[..4], &[8 + 8 + 16, 15, 0x4_0004, 5]);
        // dataType = Int (1 << MemFd) | (1 << MemPtr).
        assert_eq!(&w[4..10], &[6, 0, 4, 4, 0b110, 0]);
    }

    /// Paramètre `Format` tel qu'un compositeur le fixe (valeurs simples, ou choix « aucun »).
    fn negotiated(format: u32, width: u32, height: u32, as_choice: bool) -> Vec<u8> {
        let mut body: Vec<u32> = vec![0x4_0003, 4, 1, 0, 4, 3, 2, 0, 2, 0, 4, 3, 1, 0];
        if as_choice {
            body.extend([0x2_0001, 0, 16 + 4, 19, 0, 0, 4, 3, format, 0]);
        } else {
            body.extend([0x2_0001, 0, 4, 3, format, 0]);
        }
        body.extend([0x2_0003, 0, 8, 10, width, height]);
        body.extend([0x2_0004, 0, 8, 11, 0, 1]);
        let mut pod = vec![(body.len() * 4) as u32, 15];
        pod.extend(body);
        pod.iter().flat_map(|w| w.to_ne_bytes()).collect()
    }

    #[test]
    fn le_format_negocie_donne_les_pixels_et_la_taille() {
        assert_eq!(
            pod::parse_video_format(&negotiated(8, 1280, 800, false)),
            Some(VideoFormat {
                format: Some(PixelFormat::Bgrx),
                spa_format: 8,
                width: 1280,
                height: 800
            })
        );
        let rgba = pod::parse_video_format(&negotiated(11, 3840, 2160, true)).expect("format");
        assert_eq!(rgba.format, Some(PixelFormat::Rgba));
        assert_eq!((rgba.width, rgba.height), (3840, 2160));
        // NV12 (23) : lu, mais non pris en charge.
        let nv12 = pod::parse_video_format(&negotiated(23, 64, 64, false)).expect("format");
        assert_eq!(nv12.format, None);
        // Tronqué ou d'un autre type : illisible.
        assert_eq!(
            pod::parse_video_format(&negotiated(8, 1, 1, false)[..20]),
            None
        );
        assert_eq!(pod::parse_video_format(&[0; 16]), None);
    }

    #[test]
    fn une_image_rgb_est_convertie_en_bgra_ligne_par_ligne() {
        let mut latest = Latest::default();
        // 2×2 pixels, pas de 12 octets (4 octets de remplissage par ligne).
        let src = [
            1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0, 0, //
            9, 10, 11, 12, 13, 14, 15, 16, 0, 0, 0, 0,
        ];
        store(&mut latest, PixelFormat::Rgbx, &src, 12, 2, 2);
        assert_eq!(
            latest.data,
            vec![3, 2, 1, 4, 7, 6, 5, 8, 11, 10, 9, 12, 15, 14, 13, 16]
        );
        assert_eq!(latest.serial, 1);
        store(&mut latest, PixelFormat::Bgrx, &src, 12, 2, 2);
        assert_eq!(&latest.data[..8], &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(latest.serial, 2);
    }

    #[test]
    fn sans_libpipewire_ou_sans_demon_l_ouverture_echoue_proprement() {
        // Sur les runners : ni libpipewire, ni démon. Sur un poste qui les a : le nœud 0x7fff_fff0
        // n'existe pas. Dans tous les cas, une erreur typée, jamais une panique ni une attente
        // sans fin.
        let result = Stream::open(0x7fff_fff0, Duration::from_secs(2));
        assert!(result.is_err());
    }
}
