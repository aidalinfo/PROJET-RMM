//! Côté service (`SYSTEM`, session 0) : consentement, tubes, lancement du processus assistant dans
//! la session de la console, Ctrl+Alt+Suppr, observation de la console pour le consentement
//! redemandé en cours de session ([`console_now`], [`apply_consent`]).
//!
//! **Pourquoi le cloisonnement tient.** L'assistant reçoit le jeton `SYSTEM` du service lui-même,
//! dont seule la session est changée (`SetTokenInformation(TokenSessionId)`, privilège
//! `SeTcbPrivilege` que seul `SYSTEM` détient) : aucun droit n'est ajouté, aucun jeton d'utilisateur
//! n'est emprunté. C'est le binaire signé de l'agent (`current_exe`), dans un objet de travail qui
//! le tue avec la session. Il ne parle qu'au service, par deux tubes dont l'ACL ne laisse entrer
//! que `SYSTEM` (`D:P(A;;GA;;;SY)`), refusant les clients distants, créés en premier exemplaire
//! (aucun tube homonyme préexistant ne peut être détourné), au nom aléatoire, et dont le client est
//! vérifié (identifiant du processus lancé). Un utilisateur de la session ne peut ni ouvrir ces
//! tubes, ni ouvrir le processus `SYSTEM`, ni injecter dans le bureau sécurisé.

use std::fs::File;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::OnceLock;
use std::time::Duration;

use rmm_protocol::ids::SessionId;
use rmm_protocol::messages::ChannelRefusal;
use rmm_protocol::relay::DesktopParams;
use windows::Win32::Foundation::{ERROR_PIPE_CONNECTED, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Security::{
    DuplicateTokenEx, SecurityIdentification, SetTokenInformation, TOKEN_ALL_ACCESS,
    TOKEN_DUPLICATE, TokenPrimary, TokenSessionId,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAGS_AND_ATTRIBUTES, FILE_GENERIC_READ,
    FILE_GENERIC_WRITE, FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_INBOUND, PIPE_ACCESS_OUTBOUND,
};
use windows::Win32::System::JobObjects::TerminateJobObject;
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::RemoteDesktop::{
    WTS_CURRENT_SERVER_HANDLE, WTSFreeMemory, WTSGetActiveConsoleSessionId,
    WTSQuerySessionInformationW, WTSSendMessageW, WTSUserName,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CreateProcessAsUserW, GetCurrentProcess, OpenProcessToken,
    PROCESS_INFORMATION, ResumeThread, STARTUPINFOW, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO,
    MESSAGEBOX_RESULT,
};
use windows::core::{BOOL, PCWSTR, PWSTR};

use crate::SystemError;
use crate::acl::SecurityDescriptor;
use crate::desktop::HELPER_COMMAND;
use crate::desktop::consent::{self, ConsentStep, Console, Presence};
use crate::desktop::pipe::{control_pipe, image_pipe, pipe_name};
use crate::exec::{Job, USER_DESKTOP};
use crate::system_dll::{RawProc, SAS_DLL, SystemLibrary};
use crate::wide::{from_wide, to_wide};

/// Tubes réservés à `SYSTEM`.
const PIPE_SDDL: &str = "D:P(A;;GA;;;SY)";
/// Tampons des tubes (une image H.264 tient largement dans 1 Mio).
const PIPE_BUFFER: u32 = 1 << 20;
/// Délai accordé à l'assistant pour se connecter aux tubes.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

fn refused(error: &SystemError) -> ChannelRefusal {
    ChannelRefusal::Failed {
        detail: error.to_string(),
    }
}

/// Processus assistant en cours, et ses tubes.
pub struct DesktopHost {
    /// Trames de l'assistant (images, contrôles).
    pub images: File,
    /// Contrôles vers l'assistant.
    pub controls: File,
    /// Console pour laquelle le consentement a été appliqué à l'ouverture : référence de la
    /// surveillance en cours de session ([`consent::watch`]).
    pub consented: Console,
    job: Job,
    _process: OwnedHandle,
}

impl DesktopHost {
    /// Arrête l'assistant (et lui seul) ; ses tubes se ferment.
    pub fn stop(&self) {
        // SAFETY : objet de travail valide pendant la vie de `self`.
        if let Err(error) = unsafe { TerminateJobObject(self.job.raw(), 0) } {
            tracing::debug!(%error, "arrêt de l'assistant de bureau");
        }
    }

    /// Ctrl+Alt+Suppr, envoyé par le service (`SendSAS`). Exige la stratégie « Désactiver ou
    /// activer la séquence d'attention sécurisée logicielle » (`SoftwareSASGeneration`) à
    /// « Services » ou « Services et applications d'accès facile » ; sinon Windows l'ignore.
    ///
    /// Rend `false` si `sas.dll` manque (Windows Server Core) : rien n'est envoyé, le navigateur
    /// doit le dire au technicien (`secure_attention_unavailable`).
    pub fn secure_attention(&self) -> bool {
        let send = match send_sas() {
            Ok(send) => send,
            Err(error) => {
                tracing::warn!(
                    %error,
                    dll = SAS_DLL,
                    "Ctrl+Alt+Suppr indisponible sur ce poste (Server Core ?) : ignoré"
                );
                return false;
            }
        };
        // SAFETY : `SendSAS(BOOL)` sans pointeur ; `FALSE` : au nom du service.
        unsafe { send(BOOL(0)) };
        tracing::info!("séquence d'attention sécurisée envoyée");
        true
    }
}

/// Signature de `SendSAS` (`sas.dll`), identique à la déclaration du crate `windows` 0.62.
type SendSasFn = unsafe extern "system" fn(as_user: BOOL);

/// `SendSAS`, résolue une fois : `sas.dll` n'est jamais importée par le binaire (issue #44), elle
/// manque sur Windows Server Core.
fn send_sas() -> Result<SendSasFn, SystemError> {
    static SEND_SAS: OnceLock<Result<SendSasFn, SystemError>> = OnceLock::new();
    SEND_SAS
        .get_or_init(|| {
            let library = SystemLibrary::load(SAS_DLL)?;
            let raw = library.symbol(c"SendSAS")?;
            tracing::debug!(dll = library.name(), "SendSAS résolue");
            // SAFETY : adresse de la fonction exportée `SendSAS`, convertie vers sa signature.
            Ok(unsafe { std::mem::transmute::<RawProc, SendSasFn>(raw) })
        })
        .clone()
}

/// Présence d'un utilisateur sur la session `session`. Une question qui échoue (ou un tampon nul)
/// rend [`Presence::Unknown`], traité comme un utilisateur connecté : on demande, on ne passe pas
/// outre.
fn console_presence(session: u32) -> Presence {
    let mut buffer = PWSTR::null();
    let mut bytes = 0u32;
    // SAFETY : sorties locales ; le tampon rendu est libéré par `WTSFreeMemory`.
    let queried = unsafe {
        WTSQuerySessionInformationW(
            Some(WTS_CURRENT_SERVER_HANDLE),
            session,
            WTSUserName,
            &mut buffer,
            &mut bytes,
        )
    };
    if let Err(error) = queried {
        tracing::warn!(%error, session, "utilisateur de la console inconnu : consentement demandé");
        return Presence::Unknown;
    }
    if buffer.is_null() {
        return Presence::Unknown;
    }
    // SAFETY : chaîne de `bytes` octets rendue par le système.
    let name = unsafe {
        let units = std::slice::from_raw_parts(buffer.0, bytes as usize / 2);
        let name = from_wide(units);
        WTSFreeMemory(buffer.0.cast());
        name
    };
    Presence::from_user_name(Some(&name))
}

/// Session active de la console (`None` : aucune, un instant pendant une bascule de session).
fn active_console() -> Option<u32> {
    // SAFETY : fonction sans paramètre.
    let console = unsafe { WTSGetActiveConsoleSessionId() };
    (console != u32::MAX).then_some(console)
}

/// Console observée maintenant : session active et présence d'un utilisateur.
pub fn console_now() -> Console {
    match active_console() {
        Some(session) => Console {
            session: Some(session),
            presence: console_presence(session),
        },
        None => Console {
            session: None,
            presence: Presence::Unknown,
        },
    }
}

/// Message dans la session de la console ; rend la réponse (`IDYES`, `IDNO`, `IDTIMEOUT`…).
fn message_box(session: u32, text: &str, ask: bool) -> Result<i32, SystemError> {
    let title = to_wide(consent::TITLE);
    let message = to_wide(text);
    let style = if ask {
        MB_YESNO | MB_ICONQUESTION | MB_TOPMOST | MB_SETFOREGROUND
    } else {
        MB_OK | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND
    };
    let mut response = MESSAGEBOX_RESULT(0);
    // Longueurs en octets, sans le zéro final.
    let bytes = |wide: &[u16]| ((wide.len() - 1) * 2) as u32;
    // SAFETY : chaînes terminées par un zéro, vivantes pendant l'appel ; sortie locale.
    unsafe {
        WTSSendMessageW(
            Some(WTS_CURRENT_SERVER_HANDLE),
            session,
            PCWSTR::from_raw(title.as_ptr()),
            bytes(&title),
            PCWSTR::from_raw(message.as_ptr()),
            bytes(&message),
            style,
            if ask { consent::ASK_TIMEOUT_SECS } else { 0 },
            &mut response,
            ask,
        )
    }
    .map_err(|error| SystemError::from_windows("WTSSendMessageW", &error))?;
    Ok(response.0)
}

/// Applique une étape de consentement dans la session `session` de la console : `Notify` prévient
/// (un échec d'affichage n'empêche pas la session) ; `Ask` attend la réponse, et un dialogue qui ne
/// peut pas s'afficher vaut refus. Bloquant (jusqu'à [`consent::ASK_TIMEOUT_SECS`]).
pub fn apply_consent(session: u32, step: &ConsentStep) -> Result<(), ChannelRefusal> {
    match step {
        ConsentStep::Proceed => Ok(()),
        ConsentStep::Notify { message } => {
            if let Err(error) = message_box(session, message, false) {
                tracing::warn!(%error, "notification de prise en main non affichée");
            }
            Ok(())
        }
        ConsentStep::Ask { message } => {
            let response = message_box(session, message, true).map_err(|error| refused(&error))?;
            let outcome = consent::outcome(response);
            tracing::info!(
                response,
                accepted = outcome.is_ok(),
                "consentement de l'utilisateur"
            );
            outcome
        }
    }
}

/// Crée un tube à sens unique réservé à `SYSTEM`.
fn create_pipe(
    name: &str,
    inbound: bool,
    sa: &SecurityDescriptor,
) -> Result<OwnedHandle, SystemError> {
    let wide = to_wide(name);
    let direction = if inbound {
        PIPE_ACCESS_INBOUND
    } else {
        PIPE_ACCESS_OUTBOUND
    };
    let attributes = sa.attributes();
    // SAFETY : nom terminé par un zéro et attributs locaux, vivants pendant l'appel ; le handle
    // rendu est aussitôt confié à `OwnedHandle`.
    let handle = unsafe {
        CreateNamedPipeW(
            PCWSTR::from_raw(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(direction.0 | FILE_FLAG_FIRST_PIPE_INSTANCE.0),
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            PIPE_BUFFER,
            PIPE_BUFFER,
            0,
            Some(&attributes),
        )
    };
    if handle.is_invalid() {
        return Err(SystemError::last("CreateNamedPipeW"));
    }
    // SAFETY : handle valide, possédé par nous seuls.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle.0) })
}

/// Attend la connexion de l'assistant et vérifie que c'est bien lui.
fn accept(pipe: &OwnedHandle, helper_pid: u32) -> Result<(), SystemError> {
    let handle = HANDLE(pipe.as_raw_handle());
    // SAFETY : tube valide ; appel bloquant, débloqué au besoin par le chien de garde.
    if let Err(error) = unsafe { ConnectNamedPipe(handle, None) }
        && error.code() != windows::core::HRESULT::from_win32(ERROR_PIPE_CONNECTED.0)
    {
        return Err(SystemError::from_windows("ConnectNamedPipe", &error));
    }
    let mut client = 0u32;
    // SAFETY : tube connecté ; sortie locale.
    unsafe { GetNamedPipeClientProcessId(handle, &mut client) }
        .map_err(|error| SystemError::from_windows("GetNamedPipeClientProcessId", &error))?;
    if client != helper_pid {
        return Err(SystemError::other(
            "tube du bureau distant",
            "client inattendu : seul l'assistant lancé par le service est accepté",
        ));
    }
    Ok(())
}

/// Jeton `SYSTEM` du service, rattaché à la session `session`.
fn system_token_for(session: u32) -> Result<OwnedHandle, SystemError> {
    let mut own = HANDLE::default();
    // SAFETY : pseudo-handle du processus courant ; le handle rendu est confié à `OwnedHandle`.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE, &mut own) }
        .map_err(|error| SystemError::from_windows("OpenProcessToken", &error))?;
    // SAFETY : handle valide, possédé par nous seuls.
    let own = unsafe { OwnedHandle::from_raw_handle(own.0) };
    let mut primary = HANDLE::default();
    // SAFETY : jeton valide ; sortie locale confiée à `OwnedHandle`.
    unsafe {
        DuplicateTokenEx(
            HANDLE(own.as_raw_handle()),
            TOKEN_ALL_ACCESS,
            None,
            SecurityIdentification,
            TokenPrimary,
            &mut primary,
        )
    }
    .map_err(|error| SystemError::from_windows("DuplicateTokenEx", &error))?;
    // SAFETY : handle valide, possédé par nous seuls.
    let primary = unsafe { OwnedHandle::from_raw_handle(primary.0) };
    // SAFETY : jeton primaire à nous ; valeur locale de la taille annoncée.
    unsafe {
        SetTokenInformation(
            HANDLE(primary.as_raw_handle()),
            TokenSessionId,
            (&raw const session).cast(),
            size_of::<u32>() as u32,
        )
    }
    .map_err(|error| SystemError::from_windows("SetTokenInformation", &error))?;
    Ok(primary)
}

/// Lance l'assistant (suspendu, dans l'objet de travail, puis relancé).
fn spawn_helper(
    token: &OwnedHandle,
    base: &str,
    job: &Job,
) -> Result<(OwnedHandle, u32), SystemError> {
    let exe = std::env::current_exe()
        .map_err(|error| SystemError::other("current_exe", error.to_string()))?;
    let exe = exe.display().to_string();
    let application = to_wide(&exe);
    let mut command_line = to_wide(&format!("\"{exe}\" {HELPER_COMMAND} --pipe {base}"));
    let mut desktop = to_wide(USER_DESKTOP);
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: PWSTR::from_raw(desktop.as_mut_ptr()),
        ..Default::default()
    };
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY : chaînes terminées par un zéro et vivantes pendant l'appel (ligne de commande
    // modifiable, comme l'exige l'API) ; aucun handle hérité ; sorties locales.
    unsafe {
        CreateProcessAsUserW(
            Some(HANDLE(token.as_raw_handle())),
            PCWSTR::from_raw(application.as_ptr()),
            Some(PWSTR::from_raw(command_line.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_NO_WINDOW | CREATE_SUSPENDED,
            None,
            PCWSTR::null(),
            &startup,
            &mut info,
        )
    }
    .map_err(|error| SystemError::from_windows("CreateProcessAsUserW", &error))?;
    // SAFETY : handles rendus par CreateProcessAsUserW, possédés par nous seuls.
    let (process, thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(info.hProcess.0),
            OwnedHandle::from_raw_handle(info.hThread.0),
        )
    };
    job.assign(&process)?;
    // SAFETY : fil principal suspendu du processus créé ci-dessus.
    if unsafe { ResumeThread(HANDLE(thread.as_raw_handle())) } == u32::MAX {
        return Err(SystemError::last("ResumeThread"));
    }
    Ok((process, info.dwProcessId))
}

/// Ouvre (en client) un tube pour débloquer une attente de connexion.
fn poke(name: &str) {
    let wide = to_wide(name);
    // SAFETY : nom local ; le handle éventuel est aussitôt fermé.
    match unsafe {
        CreateFileW(
            PCWSTR::from_raw(wide.as_ptr()),
            (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    } {
        // SAFETY : handle valide, fermé une fois par `OwnedHandle`.
        Ok(handle) => drop(unsafe { OwnedHandle::from_raw_handle(handle.0) }),
        Err(error) => tracing::trace!(%error, "tube déjà connecté ou fermé"),
    }
}

/// Ouvre l'hôte d'une session de bureau : consentement, tubes, assistant connecté. Fonction
/// bloquante (le consentement attend l'utilisateur jusqu'à 20 s).
pub fn open_host(
    session_id: SessionId,
    params: &DesktopParams,
) -> Result<DesktopHost, ChannelRefusal> {
    let Some(console) = active_console() else {
        return Err(ChannelRefusal::NoInteractiveSession);
    };
    let presence = console_presence(console);
    apply_consent(
        console,
        &consent::plan(params.consent, &params.operator_name, presence),
    )?;
    let consented = Console {
        session: Some(console),
        presence,
    };

    let base = pipe_name(session_id);
    let (images_name, controls_name) = (image_pipe(&base), control_pipe(&base));
    let sa = SecurityDescriptor::from_sddl(PIPE_SDDL).map_err(|error| refused(&error))?;
    let images = create_pipe(&images_name, true, &sa).map_err(|error| refused(&error))?;
    let controls = create_pipe(&controls_name, false, &sa).map_err(|error| refused(&error))?;
    let job = Job::create().map_err(|error| refused(&error))?;
    let token = system_token_for(console).map_err(|error| refused(&error))?;
    let (process, pid) = spawn_helper(&token, &base, &job).map_err(|error| refused(&error))?;
    tracing::info!(%session_id, console, pid, "assistant de bureau lancé dans la session de la console");

    // Chien de garde : si l'assistant meurt ou tarde, les attentes de connexion sont débloquées
    // (la vérification du client échoue alors proprement).
    let watched = HANDLE(process.as_raw_handle()).0 as usize;
    let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
    let names = (images_name.clone(), controls_name.clone());
    let guard = std::thread::Builder::new()
        .name("bureau-garde".into())
        .spawn(move || {
            let deadline = std::time::Instant::now() + CONNECT_TIMEOUT;
            loop {
                if done_rx.recv_timeout(Duration::from_millis(100)).is_ok() {
                    return;
                }
                // SAFETY : handle du processus, gardé ouvert par l'appelant jusqu'à la fin de ce
                // fil (il attend `done_tx` ou la fin des connexions).
                let exited =
                    unsafe { WaitForSingleObject(HANDLE(watched as *mut _), 0) } == WAIT_OBJECT_0;
                if exited || std::time::Instant::now() >= deadline {
                    poke(&names.0);
                    poke(&names.1);
                    return;
                }
            }
        })
        .map_err(|error| ChannelRefusal::Failed {
            detail: format!("fil de garde : {error}"),
        })?;
    let connected = accept(&images, pid).and_then(|()| accept(&controls, pid));
    if done_tx.send(()).is_err() {
        tracing::trace!("chien de garde déjà terminé");
    }
    if guard.join().is_err() {
        tracing::debug!("chien de garde interrompu");
    }
    if let Err(error) = connected {
        tracing::warn!(%error, "l'assistant de bureau ne s'est pas connecté");
        // SAFETY : objet de travail valide.
        if let Err(stop) = unsafe { TerminateJobObject(job.raw(), 1) } {
            tracing::debug!(%stop, "arrêt de l'assistant");
        }
        return Err(refused(&error));
    }
    Ok(DesktopHost {
        images: File::from(images),
        controls: File::from(controls),
        consented,
        job,
        _process: process,
    })
}
