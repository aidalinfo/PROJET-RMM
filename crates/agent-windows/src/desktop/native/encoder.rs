//! H.264 par Media Foundation (`MFTEnumEx`, catégorie `MFT_CATEGORY_VIDEO_ENCODER`, NV12 → H.264),
//! en Rust pur au-dessus du crate `windows`, sans bibliothèque C :
//!
//! - l'encodeur **matériel** (Intel Quick Sync, NVIDIA NVENC, AMD VCN… : transformées asynchrones,
//!   pilotées par leurs événements `METransformNeedInput` / `METransformHaveOutput`) est essayé en
//!   premier ;
//! - puis l'encodeur **logiciel** de Microsoft (transformée synchrone) ;
//! - s'il n'y a pas de Media Foundation (Windows N sans le Media Feature Pack, Server Core), la
//!   liste est vide et la chaîne retombe sur les tuiles JPEG.
//!
//! Réglages : profil de base (aucune image B, décodable par tous les navigateurs), mode faible
//! latence, débit constant ajustable en cours de route (`CODECAPI_AVEncCommonMeanBitRate`), images
//! clés à la demande (`CODECAPI_AVEncVideoForceKeyFrame`) et très espacées sinon. Les images sont
//! fournies en mémoire système (NV12 converti par [`bgra_to_nv12`]).

use std::mem::ManuallyDrop;
use std::time::{Duration, Instant};

use rmm_protocol::desktop::VideoCodec;
use windows::Win32::Foundation::VARIANT_BOOL;
use windows::Win32::Media::MediaFoundation::{
    CODECAPI_AVEncCommonMeanBitRate, CODECAPI_AVEncCommonRateControlMode,
    CODECAPI_AVEncMPVDefaultBPictureCount, CODECAPI_AVEncMPVGOPSize,
    CODECAPI_AVEncVideoForceKeyFrame, CODECAPI_AVLowLatencyMode, ICodecAPI, IMFActivate,
    IMFMediaEventGenerator, IMFMediaType, IMFSample, IMFTransform, METransformHaveOutput,
    METransformNeedInput, MF_E_NO_EVENTS_AVAILABLE, MF_E_TRANSFORM_NEED_MORE_INPUT,
    MF_E_TRANSFORM_STREAM_CHANGE, MF_EVENT_FLAG_NO_WAIT, MF_LOW_LATENCY, MF_MT_AVG_BITRATE,
    MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE,
    MF_MT_MPEG2_PROFILE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_TRANSFORM_ASYNC,
    MF_TRANSFORM_ASYNC_UNLOCK, MF_VERSION, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
    MFMediaType_Video, MFSTARTUP_FULL, MFStartup, MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG,
    MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_SORTANDFILTER, MFT_ENUM_FLAG_SYNCMFT,
    MFT_FRIENDLY_NAME_Attribute, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_PROVIDES_SAMPLES,
    MFT_REGISTER_TYPE_INFO, MFTEnumEx, MFVideoFormat_H264, MFVideoFormat_NV12,
    MFVideoInterlace_Progressive, eAVEncCommonRateControlMode_CBR, eAVEncH264VProfile_Base,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Variant::{VARIANT, VT_BOOL, VT_UI4};
use windows::core::{GUID, Interface, PWSTR};

use crate::SystemError;
use crate::desktop::h264::contains_idr;
use crate::desktop::pipeline::{Encoded, EncoderInfo, FrameEncoder};
use crate::desktop::pixels::{Frame, bgra_to_nv12};

/// Attente maximale d'un événement d'une transformée asynchrone.
const EVENT_WAIT: Duration = Duration::from_millis(200);
/// Appels successifs sans demande d'entrée avant de déclarer l'encodeur bloqué.
const MAX_STARVED: u32 = 10;

/// Valeur `VT_UI4` pour `ICodecAPI::SetValue`.
fn variant_u32(value: u32) -> VARIANT {
    let mut variant = VARIANT::default();
    // SAFETY : écriture du type et du champ correspondant d'une valeur locale.
    unsafe {
        (*variant.Anonymous.Anonymous).vt = VT_UI4;
        (*variant.Anonymous.Anonymous).Anonymous.ulVal = value;
    }
    variant
}

/// Valeur `VT_BOOL` pour `ICodecAPI::SetValue`.
fn variant_bool(value: bool) -> VARIANT {
    let mut variant = VARIANT::default();
    // SAFETY : écriture du type et du champ correspondant d'une valeur locale.
    unsafe {
        (*variant.Anonymous.Anonymous).vt = VT_BOOL;
        (*variant.Anonymous.Anonymous).Anonymous.boolVal = VARIANT_BOOL(if value { -1 } else { 0 });
    }
    variant
}

fn mf(call: &'static str) -> impl Fn(windows::core::Error) -> SystemError {
    move |error| SystemError::from_windows(call, &error)
}

/// Encodeurs H.264 disponibles : matériel d'abord, puis logiciel. Vide sans Media Foundation.
pub(crate) fn h264_encoders() -> Vec<Box<dyn FrameEncoder<SystemError>>> {
    // SAFETY : initialisation de Media Foundation pour le processus (jamais arrêtée : l'assistant
    // vit le temps d'une session).
    if let Err(error) = unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) } {
        tracing::warn!(%error, "Media Foundation indisponible : repli JPEG");
        return Vec::new();
    }
    let mut encoders: Vec<Box<dyn FrameEncoder<SystemError>>> = Vec::new();
    for (flags, hardware) in [
        (MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER, true),
        (MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER, false),
    ] {
        match enumerate(flags) {
            Ok(found) => {
                if let Some(activate) = found.into_iter().next() {
                    let encoder = MfH264::new(activate, hardware);
                    tracing::info!(name = %encoder.name, hardware, "encodeur H.264 trouvé");
                    encoders.push(Box::new(encoder));
                }
            }
            Err(error) => tracing::info!(%error, hardware, "aucun encodeur H.264 de ce type"),
        }
    }
    encoders
}

fn enumerate(flags: MFT_ENUM_FLAG) -> Result<Vec<IMFActivate>, SystemError> {
    let input = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_NV12,
    };
    let output = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_H264,
    };
    let mut array: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count = 0u32;
    // SAFETY : types locaux ; le tableau rendu est parcouru puis libéré par `CoTaskMemFree`, chaque
    // élément étant repris (et donc libéré) une fois.
    unsafe {
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            flags,
            Some(&raw const input),
            Some(&raw const output),
            &mut array,
            &mut count,
        )
        .map_err(mf("MFTEnumEx"))?;
        let mut found = Vec::new();
        if !array.is_null() {
            for i in 0..count as usize {
                if let Some(activate) = std::ptr::read(array.add(i)) {
                    found.push(activate);
                }
            }
            CoTaskMemFree(Some(array.cast_const().cast()));
        }
        Ok(found)
    }
}

fn friendly_name(activate: &IMFActivate) -> Option<String> {
    let mut text = PWSTR::null();
    let mut len = 0u32;
    // SAFETY : sorties locales ; la chaîne allouée est libérée par `CoTaskMemFree`.
    unsafe {
        activate
            .GetAllocatedString(&MFT_FRIENDLY_NAME_Attribute, &mut text, &mut len)
            .ok()?;
        let name = String::from_utf16_lossy(std::slice::from_raw_parts(text.0, len as usize));
        CoTaskMemFree(Some(text.0.cast_const().cast()));
        Some(name)
    }
}

/// Transformée configurée pour une taille d'image.
struct Session {
    transform: IMFTransform,
    events: Option<IMFMediaEventGenerator>,
    codec: Option<ICodecAPI>,
    output_type: IMFMediaType,
    input_id: u32,
    output_id: u32,
    width: u32,
    height: u32,
    fps: u8,
    kbps: u32,
    /// Entrées demandées par une transformée asynchrone (`METransformNeedInput`) et pas encore
    /// fournies : chaque événement n'est rendu qu'une fois.
    pending_inputs: u32,
    /// Appels successifs sans entrée acceptée (transformée asynchrone muette).
    starved: u32,
}

/// Encodeur H.264 Media Foundation.
pub(crate) struct MfH264 {
    activate: IMFActivate,
    hardware: bool,
    name: String,
    session: Option<Session>,
    nv12: Vec<u8>,
    frame_index: i64,
}

// SAFETY : la transformée est créée et utilisée par le seul fil de capture (COM en multithread) ;
// `Send` n'est exigé que par le trait.
unsafe impl Send for MfH264 {}

impl MfH264 {
    fn new(activate: IMFActivate, hardware: bool) -> Self {
        let name = friendly_name(&activate).unwrap_or_else(|| {
            if hardware {
                "Media Foundation (matériel)".to_owned()
            } else {
                "Media Foundation (logiciel)".to_owned()
            }
        });
        Self {
            activate,
            hardware,
            name,
            session: None,
            nv12: Vec::new(),
            frame_index: 0,
        }
    }

    fn shutdown(&mut self) {
        if self.session.take().is_some() {
            // SAFETY : libère la transformée activée par `configure`.
            if let Err(error) = unsafe { self.activate.ShutdownObject() } {
                tracing::debug!(%error, "arrêt de la transformée");
            }
        }
    }

    fn configure(
        &mut self,
        width: u32,
        height: u32,
        fps: u8,
        kbps: u32,
    ) -> Result<(), SystemError> {
        self.shutdown();
        // SAFETY : appels COM sur des objets valides ; chaque attribut est une valeur locale.
        let session = unsafe {
            let transform: IMFTransform = self
                .activate
                .ActivateObject()
                .map_err(mf("ActivateObject"))?;
            let attributes = transform.GetAttributes().ok();
            let asynchronous = attributes
                .as_ref()
                .and_then(|a| a.GetUINT32(&MF_TRANSFORM_ASYNC).ok())
                == Some(1);
            if let Some(attributes) = &attributes {
                if asynchronous {
                    attributes
                        .SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)
                        .map_err(mf("MF_TRANSFORM_ASYNC_UNLOCK"))?;
                }
                if let Err(error) = attributes.SetUINT32(&MF_LOW_LATENCY, 1) {
                    tracing::debug!(%error, "MF_LOW_LATENCY");
                }
            }
            let (mut input_id, mut output_id) = (0u32, 0u32);
            if transform
                .GetStreamIDs(
                    std::slice::from_mut(&mut input_id),
                    std::slice::from_mut(&mut output_id),
                )
                .is_err()
            {
                // E_NOTIMPL : identifiants implicites 0.
                (input_id, output_id) = (0, 0);
            }
            let size = (u64::from(width) << 32) | u64::from(height);
            let rate = (u64::from(fps) << 32) | 1;
            let aspect = (1u64 << 32) | 1;
            let output_type = MFCreateMediaType().map_err(mf("MFCreateMediaType"))?;
            output_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(mf("MF_MT_MAJOR_TYPE"))?;
            output_type
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)
                .map_err(mf("MF_MT_SUBTYPE"))?;
            output_type
                .SetUINT32(&MF_MT_AVG_BITRATE, kbps * 1000)
                .map_err(mf("MF_MT_AVG_BITRATE"))?;
            output_type
                .SetUINT64(&MF_MT_FRAME_SIZE, size)
                .map_err(mf("MF_MT_FRAME_SIZE"))?;
            output_type
                .SetUINT64(&MF_MT_FRAME_RATE, rate)
                .map_err(mf("MF_MT_FRAME_RATE"))?;
            output_type
                .SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, aspect)
                .map_err(mf("MF_MT_PIXEL_ASPECT_RATIO"))?;
            output_type
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(mf("MF_MT_INTERLACE_MODE"))?;
            output_type
                .SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Base.0 as u32)
                .map_err(mf("MF_MT_MPEG2_PROFILE"))?;
            transform
                .SetOutputType(output_id, &output_type, 0)
                .map_err(mf("SetOutputType"))?;

            let input_type = MFCreateMediaType().map_err(mf("MFCreateMediaType"))?;
            input_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(mf("MF_MT_MAJOR_TYPE"))?;
            input_type
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)
                .map_err(mf("MF_MT_SUBTYPE"))?;
            input_type
                .SetUINT64(&MF_MT_FRAME_SIZE, size)
                .map_err(mf("MF_MT_FRAME_SIZE"))?;
            input_type
                .SetUINT64(&MF_MT_FRAME_RATE, rate)
                .map_err(mf("MF_MT_FRAME_RATE"))?;
            input_type
                .SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, aspect)
                .map_err(mf("MF_MT_PIXEL_ASPECT_RATIO"))?;
            input_type
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(mf("MF_MT_INTERLACE_MODE"))?;
            transform
                .SetInputType(input_id, &input_type, 0)
                .map_err(mf("SetInputType"))?;

            let codec = transform.cast::<ICodecAPI>().ok();
            if let Some(codec) = &codec {
                for (api, value, what) in [
                    (
                        CODECAPI_AVLowLatencyMode,
                        variant_bool(true),
                        "faible latence",
                    ),
                    (
                        CODECAPI_AVEncCommonRateControlMode,
                        variant_u32(eAVEncCommonRateControlMode_CBR.0 as u32),
                        "débit constant",
                    ),
                    (
                        CODECAPI_AVEncCommonMeanBitRate,
                        variant_u32(kbps * 1000),
                        "débit",
                    ),
                    (
                        CODECAPI_AVEncMPVDefaultBPictureCount,
                        variant_u32(0u32),
                        "sans image B",
                    ),
                    (
                        CODECAPI_AVEncMPVGOPSize,
                        variant_u32(u32::from(fps) * 600),
                        "images clés espacées",
                    ),
                ] {
                    if let Err(error) = codec.SetValue(&api, &value) {
                        tracing::debug!(%error, what, "réglage de l'encodeur refusé");
                    }
                }
            }
            transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
                .map_err(mf("MFT_MESSAGE_NOTIFY_BEGIN_STREAMING"))?;
            transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
                .map_err(mf("MFT_MESSAGE_NOTIFY_START_OF_STREAM"))?;
            let events = if asynchronous {
                Some(
                    transform
                        .cast::<IMFMediaEventGenerator>()
                        .map_err(mf("IMFMediaEventGenerator"))?,
                )
            } else {
                None
            };
            Session {
                transform,
                events,
                codec,
                output_type,
                input_id,
                output_id,
                width,
                height,
                fps,
                kbps,
                pending_inputs: 0,
                starved: 0,
            }
        };
        tracing::info!(width, height, fps, kbps, asynchronous = session.events.is_some(), name = %self.name, "encodeur H.264 configuré");
        self.session = Some(session);
        self.frame_index = 0;
        Ok(())
    }

    fn input_sample(&mut self, frame: &Frame, fps: u8) -> Result<IMFSample, SystemError> {
        bgra_to_nv12(frame, &mut self.nv12);
        let len = u32::try_from(self.nv12.len())
            .map_err(|_| SystemError::other("NV12", "image trop grande"))?;
        let duration = 10_000_000 / i64::from(fps.max(1));
        // SAFETY : tampon de `len` octets, verrouillé le temps de la copie.
        unsafe {
            let buffer = MFCreateMemoryBuffer(len).map_err(mf("MFCreateMemoryBuffer"))?;
            let mut data: *mut u8 = std::ptr::null_mut();
            buffer
                .Lock(&mut data, None, None)
                .map_err(mf("IMFMediaBuffer::Lock"))?;
            std::ptr::copy_nonoverlapping(self.nv12.as_ptr(), data, self.nv12.len());
            buffer.Unlock().map_err(mf("IMFMediaBuffer::Unlock"))?;
            buffer
                .SetCurrentLength(len)
                .map_err(mf("SetCurrentLength"))?;
            let sample = MFCreateSample().map_err(mf("MFCreateSample"))?;
            sample.AddBuffer(&buffer).map_err(mf("AddBuffer"))?;
            sample
                .SetSampleTime(self.frame_index * duration)
                .map_err(mf("SetSampleTime"))?;
            sample
                .SetSampleDuration(duration)
                .map_err(mf("SetSampleDuration"))?;
            self.frame_index += 1;
            Ok(sample)
        }
    }

    /// Une sortie de la transformée, s'il y en a une prête.
    fn take_output(&mut self) -> Result<Option<Vec<u8>>, SystemError> {
        let Some(session) = &self.session else {
            return Ok(None);
        };
        // SAFETY : appels COM ; l'échantillon et la collection rendus dans le tampon de sortie
        // sont repris une fois (`ManuallyDrop::take`) puis libérés.
        unsafe {
            let info = session
                .transform
                .GetOutputStreamInfo(session.output_id)
                .map_err(mf("GetOutputStreamInfo"))?;
            let provides = info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32) != 0;
            let sample = if provides {
                None
            } else {
                let size = info.cbSize.max(session.width * session.height * 3 / 2);
                let buffer = MFCreateMemoryBuffer(size).map_err(mf("MFCreateMemoryBuffer"))?;
                let sample = MFCreateSample().map_err(mf("MFCreateSample"))?;
                sample.AddBuffer(&buffer).map_err(mf("AddBuffer"))?;
                Some(sample)
            };
            let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: session.output_id,
                pSample: ManuallyDrop::new(sample),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            }];
            let mut status = 0u32;
            let result = session
                .transform
                .ProcessOutput(0, &mut buffers, &mut status);
            let [buffer] = &mut buffers;
            let sample = ManuallyDrop::take(&mut buffer.pSample);
            drop(ManuallyDrop::take(&mut buffer.pEvents));
            match result {
                Ok(()) => {}
                Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
                Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    session
                        .transform
                        .SetOutputType(session.output_id, &session.output_type, 0)
                        .map_err(mf("SetOutputType"))?;
                    return Ok(None);
                }
                Err(error) => return Err(SystemError::from_windows("ProcessOutput", &error)),
            }
            let Some(sample) = sample else {
                return Ok(None);
            };
            let buffer = sample
                .ConvertToContiguousBuffer()
                .map_err(mf("ConvertToContiguousBuffer"))?;
            let mut data: *mut u8 = std::ptr::null_mut();
            let mut length = 0u32;
            buffer
                .Lock(&mut data, None, Some(&mut length))
                .map_err(mf("IMFMediaBuffer::Lock"))?;
            let bytes = std::slice::from_raw_parts(data, length as usize).to_vec();
            buffer.Unlock().map_err(mf("IMFMediaBuffer::Unlock"))?;
            Ok(Some(bytes))
        }
    }

    fn encode_sync(&mut self, sample: &IMFSample) -> Result<Vec<u8>, SystemError> {
        let Some(session) = &self.session else {
            return Ok(Vec::new());
        };
        // SAFETY : transformée configurée, échantillon valide.
        unsafe { session.transform.ProcessInput(session.input_id, sample, 0) }
            .map_err(mf("ProcessInput"))?;
        let mut out = Vec::new();
        while let Some(bytes) = self.take_output()? {
            out.extend_from_slice(&bytes);
        }
        Ok(out)
    }

    /// Fournit l'image si la transformée a une demande d'entrée en attente ; rend `true` si c'est
    /// fait.
    fn feed_pending(&mut self, sample: &IMFSample) -> Result<bool, SystemError> {
        let Some(session) = &mut self.session else {
            return Ok(false);
        };
        if session.pending_inputs == 0 {
            return Ok(false);
        }
        // SAFETY : la transformée a demandé une entrée (événement déjà reçu).
        unsafe { session.transform.ProcessInput(session.input_id, sample, 0) }
            .map_err(mf("ProcessInput"))?;
        session.pending_inputs -= 1;
        session.starved = 0;
        Ok(true)
    }

    /// Transformée asynchrone (encodeur matériel) : chaque `METransformNeedInput` ouvre droit à une
    /// entrée, chaque `METransformHaveOutput` rend une image. Les demandes reçues avant l'image sont
    /// comptées ; l'image part dès qu'une demande est en attente.
    fn encode_async(&mut self, sample: &IMFSample) -> Result<Vec<u8>, SystemError> {
        let mut out = Vec::new();
        let mut fed = self.feed_pending(sample)?;
        let deadline = Instant::now() + EVENT_WAIT;
        loop {
            let Some(events) = self.session.as_ref().and_then(|s| s.events.clone()) else {
                return Ok(out);
            };
            // SAFETY : générateur d'événements de la transformée configurée.
            let event = match unsafe { events.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
                Ok(event) => event,
                Err(error) if error.code() == MF_E_NO_EVENTS_AVAILABLE => {
                    if Instant::now() >= deadline || (fed && !out.is_empty()) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                }
                Err(error) => return Err(SystemError::from_windows("GetEvent", &error)),
            };
            // SAFETY : événement valide.
            let kind = unsafe { event.GetType() }.map_err(mf("IMFMediaEvent::GetType"))?;
            if kind == METransformNeedInput.0 as u32 {
                if let Some(session) = &mut self.session {
                    session.pending_inputs += 1;
                }
                if !fed {
                    fed = self.feed_pending(sample)?;
                }
            } else if kind == METransformHaveOutput.0 as u32
                && let Some(bytes) = self.take_output()?
            {
                out.extend_from_slice(&bytes);
            }
        }
        if !fed && let Some(session) = &mut self.session {
            session.starved += 1;
            if session.starved >= MAX_STARVED {
                // L'encodeur ne demande plus rien : la chaîne passe à l'encodeur suivant.
                return Err(SystemError::other(
                    "encodeur matériel",
                    "aucune demande d'entrée : encodeur bloqué",
                ));
            }
        }
        Ok(out)
    }

    fn set_codec_value(&self, api: GUID, value: VARIANT, what: &str) {
        if let Some(codec) = self.session.as_ref().and_then(|s| s.codec.as_ref()) {
            // SAFETY : interface valide ; valeurs locales.
            if let Err(error) = unsafe { codec.SetValue(&api, &value) } {
                tracing::debug!(%error, what, "réglage de l'encodeur refusé");
            }
        }
    }
}

impl Drop for MfH264 {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl FrameEncoder<SystemError> for MfH264 {
    fn info(&self) -> EncoderInfo {
        EncoderInfo {
            codec: VideoCodec::H264,
            hardware: self.hardware,
            name: self.name.clone(),
        }
    }

    fn encode(
        &mut self,
        frame: &Frame,
        keyframe: bool,
        kbps: u32,
        fps: u8,
    ) -> Result<Option<Encoded>, SystemError> {
        let reconfigure = self
            .session
            .as_ref()
            .is_none_or(|s| s.width != frame.width || s.height != frame.height || s.fps != fps);
        if reconfigure {
            self.configure(frame.width, frame.height, fps, kbps)?;
        }
        let current = self.session.as_ref().map_or(kbps, |s| s.kbps);
        if current != kbps {
            self.set_codec_value(
                CODECAPI_AVEncCommonMeanBitRate,
                variant_u32(kbps * 1000),
                "débit",
            );
            if let Some(session) = &mut self.session {
                session.kbps = kbps;
            }
        }
        if keyframe && !reconfigure {
            self.set_codec_value(
                CODECAPI_AVEncVideoForceKeyFrame,
                variant_u32(1u32),
                "image clé",
            );
        }
        let sample = self.input_sample(frame, fps)?;
        let asynchronous = self.session.as_ref().is_some_and(|s| s.events.is_some());
        let data = if asynchronous {
            self.encode_async(&sample)?
        } else {
            self.encode_sync(&sample)?
        };
        if data.is_empty() {
            return Ok(None);
        }
        Ok(Some(Encoded {
            keyframe: contains_idr(&data),
            data,
        }))
    }
}
