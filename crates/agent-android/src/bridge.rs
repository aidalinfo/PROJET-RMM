//! Pont JNI avec la classe Java `fr.pulsemyit.rmm.Native` (`android/`).
//!
//! - **Java → Rust** : les méthodes `static native` de `Native`, exportées ici sous leur nom JNI
//!   (`Java_fr_pulsemyit_rmm_Native_<méthode>`). Elles ne paniquent pas (profil de livraison en
//!   `panic = "abort"` : une panique tuerait l'application) ; une erreur est journalisée ou rendue en
//!   texte.
//! - **Rust → Java** : [`JniHost`] appelle `Native.onEvent(String)` avec le JSON d'un
//!   [`HostEvent`], depuis n'importe quel fil (attaché à la JVM comme démon).
//!
//! Ce module compile et passe clippy sous Linux (`jni` ne lie aucune JVM) ; il ne s'exécute que dans
//! l'application.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use jni::JNIEnv;
use jni::JavaVM;
use jni::objects::{GlobalRef, JByteBuffer, JClass, JString, JValue};
use jni::sys::{JNI_FALSE, JNI_TRUE, jboolean, jint, jlong, jstring};

use crate::device::DeviceInfo;
use crate::enroll::{Enrollment, Paths};
use crate::help::{HelpError, origin_from_code};
use crate::host::{Host, HostEvent};
use crate::logcat;
use crate::platform::Shared;
use crate::runtime::Running;
use crate::session::Answer;
use crate::update::InstallOutcome;

/// Agent en cours (un seul par processus).
static RUNNING: Mutex<Option<Running>> = Mutex::new(None);
/// Dernière description du téléphone, envoyée par Java (avant ou pendant l'exécution).
static DEVICE: OnceLock<Arc<Mutex<DeviceInfo>>> = OnceLock::new();
/// Lien vers Java, créé au premier démarrage.
static HOST: OnceLock<Arc<JniHost>> = OnceLock::new();
/// Dernier état du service d'accessibilité signalé par Java (avant ou pendant l'exécution) ; réputé
/// actif tant que Java n'a rien dit.
static CONTROL_AVAILABLE: AtomicBool = AtomicBool::new(true);

fn running() -> MutexGuard<'static, Option<Running>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

fn device() -> Arc<Mutex<DeviceInfo>> {
    Arc::clone(DEVICE.get_or_init(|| Arc::new(Mutex::new(DeviceInfo::default()))))
}

/// État partagé de l'agent en cours, s'il tourne.
fn shared() -> Option<Arc<Shared>> {
    running()
        .as_ref()
        .map(|running| Arc::clone(running.shared()))
}

/// L'application Java, appelée par `Native.onEvent(String)`.
pub struct JniHost {
    vm: JavaVM,
    class: GlobalRef,
}

impl JniHost {
    fn call(&self, json: &str) -> jni::errors::Result<()> {
        let mut env = self.vm.attach_current_thread_as_daemon()?;
        // Cadre local : un fil démon ne se détache jamais, ses références locales doivent être
        // libérées à chaque appel.
        env.with_local_frame(4, |env| -> jni::errors::Result<()> {
            let text = env.new_string(json)?;
            let class = <&JClass>::from(self.class.as_obj());
            let result = env.call_static_method(
                class,
                "onEvent",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&text)],
            );
            if env.exception_check()? {
                env.exception_describe()?;
                env.exception_clear()?;
            }
            result.map(|_| ())
        })
    }
}

impl Host for JniHost {
    fn send(&self, event: HostEvent) {
        let json = match event.to_json() {
            Ok(json) => json,
            Err(error) => {
                tracing::warn!(%error, "événement non encodé");
                return;
            }
        };
        if let Err(error) = self.call(&json) {
            tracing::warn!(%error, "événement non remis à l'application");
        }
    }
}

fn string(env: &mut JNIEnv, value: &JString) -> String {
    if value.is_null() {
        return String::new();
    }
    match env.get_string(value) {
        Ok(text) => text.into(),
        Err(error) => {
            tracing::warn!(%error, "chaîne Java illisible");
            String::new()
        }
    }
}

fn to_java(env: &mut JNIEnv, text: &str) -> jstring {
    match env.new_string(text) {
        Ok(value) => value.into_raw(),
        Err(error) => {
            tracing::warn!(%error, "chaîne Java non créée");
            std::ptr::null_mut()
        }
    }
}

fn host(env: &mut JNIEnv, class: &JClass) -> Result<Arc<JniHost>, String> {
    if let Some(host) = HOST.get() {
        return Ok(Arc::clone(host));
    }
    let vm = env.get_java_vm().map_err(|error| error.to_string())?;
    let class = env
        .new_global_ref(class)
        .map_err(|error| error.to_string())?;
    Ok(Arc::clone(
        HOST.get_or_init(|| Arc::new(JniHost { vm, class })),
    ))
}

/// `static native String start(String filesDir, String cacheDir, boolean selfUpdate)` : démarre
/// l'agent ; rend `""`, ou le motif de l'échec. `selfUpdate` faux : version Google Play.
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_start<'local>(
    mut env: JNIEnv<'local>,
    class: JClass<'local>,
    files_dir: JString<'local>,
    cache_dir: JString<'local>,
    self_update: jboolean,
) -> jstring {
    logcat::init();
    let files_dir = PathBuf::from(string(&mut env, &files_dir));
    let cache_dir = PathBuf::from(string(&mut env, &cache_dir));
    let outcome = (|| -> Result<(), String> {
        let host = host(&mut env, &class)?;
        let mut running = running();
        if running.is_some() {
            return Ok(());
        }
        let started = Running::start(
            &files_dir,
            &cache_dir,
            host as Arc<dyn Host>,
            device(),
            self_update != JNI_FALSE,
        )
        .map_err(|error| error.to_string())?;
        started
            .shared()
            .set_control_available(CONTROL_AVAILABLE.load(Ordering::SeqCst));
        tracing::info!(version = rmm_agent::AGENT_VERSION, "agent Android démarré");
        *running = Some(started);
        Ok(())
    })();
    let message = outcome.err().unwrap_or_default();
    to_java(&mut env, &message)
}

/// `static native void stop()` : arrête l'agent (sans effet s'il ne tourne pas).
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_stop<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) {
    let taken = running().take();
    if let Some(running) = taken {
        running.stop();
        tracing::info!("agent Android arrêté");
    }
}

/// `static native String enroll(String filesDir, String url, String fingerprint, String token)` :
/// écrit la configuration d'enrôlement (le champ `url` peut contenir le lien complet du QR) ; rend
/// `""`, ou le motif du refus (sans le jeton).
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_enroll<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    files_dir: JString<'local>,
    url: JString<'local>,
    fingerprint: JString<'local>,
    token: JString<'local>,
) -> jstring {
    logcat::init();
    let paths = Paths::new(&PathBuf::from(string(&mut env, &files_dir)));
    let url = string(&mut env, &url);
    let fingerprint = string(&mut env, &fingerprint);
    let token = zeroize::Zeroizing::new(string(&mut env, &token));
    let outcome = Enrollment::from_fields(&url, &fingerprint, &token)
        .and_then(|enrollment| paths.write(&enrollment));
    let message = match outcome {
        Ok(()) => {
            tracing::info!("configuration d'enrôlement écrite");
            String::new()
        }
        Err(error) => error.to_string(),
    };
    to_java(&mut env, &message)
}

/// `static native boolean isConfigured(String filesDir)` : une configuration est en place.
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_isConfigured<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    files_dir: JString<'local>,
) -> jboolean {
    let paths = Paths::new(&PathBuf::from(string(&mut env, &files_dir)));
    if paths.is_configured() {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

/// `static native boolean isEnrolled(String filesDir)` : l'enrôlement a réussi.
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_isEnrolled<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    files_dir: JString<'local>,
) -> jboolean {
    let paths = Paths::new(&PathBuf::from(string(&mut env, &files_dir)));
    if paths.is_enrolled() {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

/// `static native String forget(String filesDir)` : oublie l'enrôlement (agent arrêté d'abord).
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_forget<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    files_dir: JString<'local>,
) -> jstring {
    let taken = running().take();
    if let Some(running) = taken {
        running.stop();
    }
    let paths = Paths::new(&PathBuf::from(string(&mut env, &files_dir)));
    let message = match paths.forget() {
        Ok(()) => String::new(),
        Err(error) => error.to_string(),
    };
    to_java(&mut env, &message)
}

/// `static native String version()` : version de l'agent (celle annoncée au serveur).
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_version<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jstring {
    to_java(&mut env, rmm_agent::AGENT_VERSION)
}

/// `static native void setDeviceInfo(String json)` : description du téléphone.
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_setDeviceInfo<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    json: JString<'local>,
) {
    let json = string(&mut env, &json);
    match DeviceInfo::from_json(&json) {
        Ok(info) => {
            *device().lock().unwrap_or_else(PoisonError::into_inner) = info;
        }
        Err(error) => tracing::warn!(%error, "description du téléphone illisible"),
    }
}

/// `static native void answer(long request, int answer)` : réponse à l'écran de demande (0 refus,
/// 1 autoriser, 2 vue seule).
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_answer<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    request: jlong,
    answer: jint,
) {
    let (Ok(request), Some(answer)) = (u64::try_from(request), Answer::from_code(answer)) else {
        tracing::warn!(request, answer, "réponse invalide ignorée");
        return;
    };
    if let Some(shared) = shared() {
        shared.answer(request, answer);
    }
}

/// `static native void captureStarted(int width, int height)` : capture démarrée (ou tournée).
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_captureStarted<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    width: jint,
    height: jint,
) {
    let (Ok(width), Ok(height)) = (u32::try_from(width), u32::try_from(height)) else {
        return;
    };
    if let Some(shared) = shared() {
        shared.capture_started(width, height);
    }
}

/// `static native void captureRefused()` : dialogue système de capture refusé.
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_captureRefused<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) {
    if let Some(shared) = shared() {
        shared.capture_refused();
    }
}

/// `static native void captureStopped()` : Android a arrêté la capture.
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_captureStopped<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) {
    if let Some(shared) = shared() {
        shared.capture_stopped();
    }
}

/// `static native void screenLocked()` : téléphone verrouillé ou écran éteint pendant la capture.
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_screenLocked<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) {
    if let Some(shared) = shared() {
        shared.screen_locked();
    }
}

/// `static native void pushFrame(ByteBuffer rgba, int width, int height, int rowStride)` : image
/// de l'`ImageReader`, dans un tampon **direct**.
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_pushFrame<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    buffer: JByteBuffer<'local>,
    width: jint,
    height: jint,
    row_stride: jint,
) {
    let Some(shared) = shared() else {
        return;
    };
    let (Ok(width), Ok(height), Ok(row_stride)) = (
        u32::try_from(width),
        u32::try_from(height),
        usize::try_from(row_stride),
    ) else {
        return;
    };
    let (address, capacity) = match (
        env.get_direct_buffer_address(&buffer),
        env.get_direct_buffer_capacity(&buffer),
    ) {
        (Ok(address), Ok(capacity)) if !address.is_null() => (address, capacity),
        _ => {
            tracing::debug!("image ignorée : tampon non direct");
            return;
        }
    };
    // SAFETY : tampon direct de `capacity` octets, vivant pendant cet appel (le plan de l'`Image`
    // n'est fermé par Java qu'au retour) ; lu seulement.
    let bytes = unsafe { std::slice::from_raw_parts(address.cast_const(), capacity) };
    if let Err(error) = shared.frames.push_rgba(bytes, width, height, row_stride) {
        tracing::debug!(%error, "image ignorée");
    }
}

/// `static native String scanQr(ByteBuffer luma, int width, int height, int rowStride)` : cherche le
/// lien d'enrôlement dans le plan Y d'une image de la caméra (tampon **direct**). Rend `""` (aucun
/// QR code), `link:<lien>` ou `error:<motif>` ([`crate::qr::answer`]). Indépendant de l'agent :
/// l'image n'est ni gardée ni envoyée.
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_scanQr<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    buffer: JByteBuffer<'local>,
    width: jint,
    height: jint,
    row_stride: jint,
) -> jstring {
    let (Ok(width), Ok(height), Ok(row_stride)) = (
        usize::try_from(width),
        usize::try_from(height),
        usize::try_from(row_stride),
    ) else {
        return to_java(&mut env, "");
    };
    let (address, capacity) = match (
        env.get_direct_buffer_address(&buffer),
        env.get_direct_buffer_capacity(&buffer),
    ) {
        (Ok(address), Ok(capacity)) if !address.is_null() => (address, capacity),
        _ => {
            tracing::debug!("image de la caméra ignorée : tampon non direct");
            return to_java(&mut env, "");
        }
    };
    // SAFETY : tampon direct de `capacity` octets, vivant pendant cet appel (le plan de l'`Image`
    // n'est fermé par Java qu'au retour) ; lu seulement.
    let luma = unsafe { std::slice::from_raw_parts(address.cast_const(), capacity) };
    let answer = crate::qr::answer(crate::qr::scan_luma(luma, width, height, row_stride));
    to_java(&mut env, &answer)
}

/// `static native void setPaused(boolean paused)` : pause ou reprise du contrôle (bulle).
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_setPaused<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    paused: jboolean,
) {
    if let Some(shared) = shared() {
        shared.set_paused(paused != JNI_FALSE);
    }
}

/// `static native void setControlAvailable(boolean available)` : le service d'accessibilité est
/// actif (gestes, actions système et saisie possibles) ou ne l'est pas.
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_setControlAvailable<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    available: jboolean,
) {
    let available = available != JNI_FALSE;
    CONTROL_AVAILABLE.store(available, Ordering::SeqCst);
    if let Some(shared) = shared() {
        shared.set_control_available(available);
    }
}

/// `static native void endSession()` : l'utilisateur arrête la session.
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_endSession<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) {
    if let Some(shared) = shared() {
        shared.end_by_user();
    }
}

/// `static native void installResult(String version, int status, String message)` : issue de
/// l'installation d'une mise à jour (1 refus de l'utilisateur, 2 échec).
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_installResult<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    version: JString<'local>,
    status: jint,
    message: JString<'local>,
) {
    let version = string(&mut env, &version);
    let message = string(&mut env, &message);
    let Some(outcome) = InstallOutcome::from_code(status, &message) else {
        return;
    };
    if let Some(shared) = shared() {
        shared.install_result(&version, outcome);
    }
}

/// `static native String requestHelp(int origin, String text)` : demande d'aide de l'utilisateur
/// (0 accueil, 1 fin de session ; `text` facultatif, 500 octets au plus). Rend `""` si elle est
/// partie, sinon le motif : `not_running`, `offline` ou `invalid` ([`HelpError::code`]).
#[unsafe(no_mangle)]
pub extern "system" fn Java_fr_pulsemyit_rmm_Native_requestHelp<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    origin: jint,
    text: JString<'local>,
) -> jstring {
    let text = string(&mut env, &text);
    let outcome = match (origin_from_code(origin), shared()) {
        (None, _) => Err(HelpError::Invalid),
        (Some(_), None) => Err(HelpError::NotRunning),
        (Some(origin), Some(shared)) => shared.help.request(origin, Some(&text)),
    };
    let code = match outcome {
        Ok(()) => "",
        Err(error) => {
            tracing::info!(%error, "demande d'aide non envoyée");
            error.code()
        }
    };
    to_java(&mut env, code)
}
