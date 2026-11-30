//! Écrans (CoreGraphics) et captures (ScreenCaptureKit, `SCScreenshotManager`, macOS 14+).
//!
//! Chaque capture demande une image de l'écran entier à la taille voulue (en points,
//! [`super::super::geometry`]), au format BGRA, curseur compris
//! (`captureSampleBufferWithFilter:configuration:completionHandler:`). La réponse arrive sur une
//! file de ScreenCaptureKit : le bloc copie les pixels et les remet par un canal, attendu avec un
//! délai. Les filtres (`SCContentFilter`, un par écran) sont gardés d'une capture à l'autre et
//! refaits quand la liste des écrans est relue.

use std::sync::mpsc::{self, TrySendError};
use std::time::Duration;

use super::api::{CFRef, CoreGraphics, CoreMedia, CoreVideo, stack_block_isa};
use super::block::StackBlock;
use super::objc::{Id, Objc, YES};
use super::{LoadError, Loader, api};
use crate::desktop::geometry::Display;

/// `kCVPixelFormatType_32BGRA` (`'BGRA'`).
pub const PIXEL_FORMAT_BGRA: u32 = 0x4247_5241;
/// `SCStreamErrorUserDeclined` : autorisation « Enregistrement de l'écran » refusée.
pub const ERROR_USER_DECLINED: i64 = -3801;
/// Attente de la liste des écrans partageables.
const CONTENT_TIMEOUT: Duration = Duration::from_secs(5);
/// Attente d'une capture.
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(3);
/// Écrans relevés au plus.
const MAX_DISPLAYS: usize = 16;
/// `kCVPixelBufferLock_ReadOnly`.
const LOCK_READ_ONLY: u64 = 1;

/// Image capturée, BGRA, `width * 4` octets par ligne.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// Échec d'une capture.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CaptureFailure {
    /// Autorisation « Enregistrement de l'écran » refusée ou retirée.
    #[error("autorisation « Enregistrement de l'écran » refusée par macOS")]
    Denied,
    #[error("{0}")]
    Other(String),
}

impl CaptureFailure {
    /// D'après une `NSError` de ScreenCaptureKit (code, message).
    pub fn from_error(code: i64, message: &str) -> Self {
        if code == ERROR_USER_DECLINED {
            Self::Denied
        } else {
            Self::Other(format!("ScreenCaptureKit, erreur {code} : {message}"))
        }
    }
}

/// Accès aux écrans et à leur capture.
pub struct ScreenKit {
    objc: Objc,
    cg: CoreGraphics,
    cm: CoreMedia,
    cv: CoreVideo,
    block_isa: usize,
    shareable_content: Id,
    content_filter: Id,
    configuration: Id,
    screenshot_manager: Id,
    empty_array: Id,
    /// Filtre de capture (possédé) de chaque écran, par `CGDirectDisplayID`.
    filters: Vec<(u32, Id)>,
}

// SAFETY: les classes sont des objets immortels ; les filtres sont des objets possédés (retenus)
// dont `retain`/`release` sont sûrs depuis n'importe quel fil ; `ScreenKit` n'est utilisé que par
// un fil à la fois (`&mut self`).
unsafe impl Send for ScreenKit {}

impl std::fmt::Debug for ScreenKit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScreenKit")
            .field("filters", &self.filters.len())
            .finish_non_exhaustive()
    }
}

impl ScreenKit {
    /// Charge CoreGraphics, CoreMedia, CoreVideo, ScreenCaptureKit et vérifie ses classes et
    /// méthodes (macOS 14 au moins pour `SCScreenshotManager`).
    pub fn load(loader: &mut dyn Loader) -> Result<Self, LoadError> {
        let objc = Objc::load(loader)?;
        let cg = CoreGraphics::load(loader)?;
        let cm = CoreMedia::load(loader)?;
        let cv = CoreVideo::load(loader)?;
        let block_isa = stack_block_isa(loader)? as usize;
        api::load_screen_capture_kit(loader)?;
        let shareable_content = objc.class(c"SCShareableContent")?;
        let screenshot_manager = objc.class(c"SCScreenshotManager")?;
        objc.require_class_method(
            shareable_content,
            c"SCShareableContent",
            c"getShareableContentWithCompletionHandler:",
        )?;
        objc.require_class_method(
            screenshot_manager,
            c"SCScreenshotManager",
            c"captureSampleBufferWithFilter:configuration:completionHandler:",
        )?;
        let content_filter = objc.class(c"SCContentFilter")?;
        let configuration = objc.class(c"SCStreamConfiguration")?;
        let array = objc.class(c"NSArray")?;
        let empty = objc.new_object(array)?;
        Ok(Self {
            objc,
            cg,
            cm,
            cv,
            block_isa,
            shareable_content,
            content_filter,
            configuration,
            screenshot_manager,
            empty_array: empty,
            filters: Vec::new(),
        })
    }

    /// Écrans actifs, en points (CoreGraphics).
    pub fn displays(&self) -> Result<Vec<Display>, String> {
        let mut ids = [0u32; MAX_DISPLAYS];
        let mut count = 0u32;
        // SAFETY: tampon de `MAX_DISPLAYS` identifiants et compteur valides pendant l'appel.
        let error = unsafe {
            (self.cg.get_active_display_list)(MAX_DISPLAYS as u32, ids.as_mut_ptr(), &mut count)
        };
        if error != 0 {
            return Err(format!("CGGetActiveDisplayList : erreur {error}"));
        }
        // SAFETY: sans précondition.
        let main = unsafe { (self.cg.main_display_id)() };
        let count = (count as usize).min(MAX_DISPLAYS);
        Ok(ids[..count]
            .iter()
            .map(|&id| {
                // SAFETY: `id` est un écran actif ; `CGDisplayBounds` rend un `CGRect` par valeur.
                let bounds = unsafe { (self.cg.display_bounds)(id) };
                Display {
                    id,
                    x: bounds.origin.x,
                    y: bounds.origin.y,
                    width: bounds.size.width,
                    height: bounds.size.height,
                    scale: self.backing_scale(id),
                    main: id == main,
                }
            })
            .collect())
    }

    /// Pixels par point de l'écran `id` (1 si le mode est illisible).
    fn backing_scale(&self, id: u32) -> f64 {
        // SAFETY: `id` est un écran actif ; le mode rendu est possédé et libéré ci-dessous.
        let mode = unsafe { (self.cg.display_copy_display_mode)(id) };
        if mode.is_null() {
            return 1.0;
        }
        // SAFETY: `mode` est un `CGDisplayModeRef` vivant.
        let (points, pixels) = unsafe {
            (
                (self.cg.display_mode_get_width)(mode),
                (self.cg.display_mode_get_pixel_width)(mode),
            )
        };
        // SAFETY: libération unique du mode copié.
        unsafe { (self.cg.display_mode_release)(mode) };
        if points == 0 {
            1.0
        } else {
            pixels as f64 / points as f64
        }
    }

    /// Relit les écrans partageables (ScreenCaptureKit) et refait un filtre par écran.
    pub fn refresh(&mut self) -> Result<(), CaptureFailure> {
        let content = self.shareable_content()?;
        let objc = self.objc;
        let result = objc.pool(|| {
            let mut filters = Vec::new();
            // SAFETY: `content` est un `SCShareableContent` retenu ; `displays` rend un `NSArray`
            // de `SCDisplay`, `count` un `NSUInteger`, `objectAtIndex:` un élément, `displayID` un
            // `CGDirectDisplayID` ; `initWithDisplay:excludingWindows:` rend un filtre possédé.
            unsafe {
                let displays = objc.send_id(content, objc.sel(c"displays"));
                if displays.is_null() {
                    return Err(CaptureFailure::Other("aucun écran partageable".into()));
                }
                let count = objc.send_isize(displays, objc.sel(c"count")).max(0) as usize;
                for index in 0..count.min(MAX_DISPLAYS) {
                    let display = objc.send_id_usize(displays, objc.sel(c"objectAtIndex:"), index);
                    if display.is_null() {
                        continue;
                    }
                    let id = objc.send_u32(display, objc.sel(c"displayID"));
                    let allocated = objc.send_id(self.content_filter, objc.sel(c"alloc"));
                    let filter = objc.send_id_id_id(
                        allocated,
                        objc.sel(c"initWithDisplay:excludingWindows:"),
                        display,
                        self.empty_array,
                    );
                    if !filter.is_null() {
                        filters.push((id, filter));
                    }
                }
            }
            Ok(filters)
        });
        objc.release(content);
        let filters = result?;
        self.release_filters();
        self.filters = filters;
        Ok(())
    }

    /// `SCShareableContent` (retenu, à libérer), attendu au plus [`CONTENT_TIMEOUT`].
    fn shareable_content(&self) -> Result<Id, CaptureFailure> {
        let objc = self.objc;
        let (sender, receiver) = mpsc::sync_channel::<Result<usize, CaptureFailure>>(1);
        let block = StackBlock::new(self.block_isa as *const _, move |content, error| {
            let result = if content.is_null() {
                let (code, message) = objc.describe_error(error);
                Err(CaptureFailure::from_error(code, &message))
            } else {
                Ok(objc.retain(content) as usize)
            };
            if let Err(TrySendError::Full(Ok(content)) | TrySendError::Disconnected(Ok(content))) =
                sender.try_send(result)
            {
                objc.release(content as Id);
            }
        });
        objc.pool(|| {
            // SAFETY: `+[SCShareableContent getShareableContentWithCompletionHandler:]` (vérifiée
            // au chargement) ; le bloc vit pendant l'appel, qui le copie pour plus tard.
            unsafe {
                objc.send_void_id(
                    self.shareable_content,
                    objc.sel(c"getShareableContentWithCompletionHandler:"),
                    block.as_id(),
                );
            }
        });
        drop(block);
        match receiver.recv_timeout(CONTENT_TIMEOUT) {
            Ok(Ok(content)) => Ok(content as Id),
            Ok(Err(failure)) => Err(failure),
            Err(_) => Err(CaptureFailure::Other(format!(
                "pas de réponse de ScreenCaptureKit en {} s",
                CONTENT_TIMEOUT.as_secs()
            ))),
        }
    }

    /// Capture l'écran `display` entier à `width × height` (en points), curseur compris.
    pub fn capture(
        &mut self,
        display: u32,
        width: u32,
        height: u32,
    ) -> Result<Pixels, CaptureFailure> {
        let filter = self
            .filters
            .iter()
            .find(|(id, _)| *id == display)
            .map(|(_, filter)| *filter)
            .ok_or_else(|| CaptureFailure::Other(format!("écran {display} non partageable")))?;
        let objc = self.objc;
        let (cm, cv) = (self.cm, self.cv);
        let configuration = objc
            .new_object(self.configuration)
            .map_err(|error| CaptureFailure::Other(error.to_string()))?;
        // SAFETY: `configuration` est un `SCStreamConfiguration` possédé : `setWidth:(size_t)`,
        // `setHeight:(size_t)`, `setPixelFormat:(OSType)`, `setShowsCursor:(BOOL)`.
        unsafe {
            objc.send_void_usize(configuration, objc.sel(c"setWidth:"), width as usize);
            objc.send_void_usize(configuration, objc.sel(c"setHeight:"), height as usize);
            objc.send_void_u32(
                configuration,
                objc.sel(c"setPixelFormat:"),
                PIXEL_FORMAT_BGRA,
            );
            objc.send_void_bool(configuration, objc.sel(c"setShowsCursor:"), YES);
        }
        let (sender, receiver) = mpsc::sync_channel::<Result<Pixels, CaptureFailure>>(1);
        let block = StackBlock::new(self.block_isa as *const _, move |sample, error| {
            let result = if sample.is_null() {
                let (code, message) = objc.describe_error(error);
                Err(CaptureFailure::from_error(code, &message))
            } else {
                copy_sample(&cm, &cv, sample)
            };
            if sender.try_send(result).is_err() {
                tracing::debug!("capture arrivée après le délai : ignorée");
            }
        });
        objc.pool(|| {
            // SAFETY: `+[SCScreenshotManager captureSampleBufferWithFilter:configuration:
            // completionHandler:]` (vérifiée au chargement) avec un filtre et une configuration
            // vivants ; le bloc vit pendant l'appel, qui le copie pour plus tard.
            unsafe {
                objc.send_void_id_id_id(
                    self.screenshot_manager,
                    objc.sel(c"captureSampleBufferWithFilter:configuration:completionHandler:"),
                    filter,
                    configuration,
                    block.as_id(),
                );
            }
        });
        drop(block);
        objc.release(configuration);
        match receiver.recv_timeout(CAPTURE_TIMEOUT) {
            Ok(result) => result,
            Err(_) => Err(CaptureFailure::Other(format!(
                "pas d'image de ScreenCaptureKit en {} s",
                CAPTURE_TIMEOUT.as_secs()
            ))),
        }
    }

    fn release_filters(&mut self) {
        for (_, filter) in self.filters.drain(..) {
            self.objc.release(filter);
        }
    }
}

impl Drop for ScreenKit {
    fn drop(&mut self) {
        self.release_filters();
        self.objc.release(self.empty_array);
    }
}

/// Copie les pixels BGRA d'un `CMSampleBufferRef` (valide pendant l'appel du bloc).
fn copy_sample(cm: &CoreMedia, cv: &CoreVideo, sample: CFRef) -> Result<Pixels, CaptureFailure> {
    // SAFETY: `sample` est le `CMSampleBufferRef` remis au bloc, vivant pendant son appel.
    let image = unsafe { (cm.sample_buffer_get_image_buffer)(sample) };
    if image.is_null() {
        return Err(CaptureFailure::Other("échantillon sans image".into()));
    }
    // SAFETY: `image` est le `CVPixelBufferRef` de l'échantillon ; verrouillé en lecture, puis
    // déverrouillé avec les mêmes options.
    unsafe {
        if (cv.lock_base_address)(image, LOCK_READ_ONLY) != 0 {
            return Err(CaptureFailure::Other("image verrouillée".into()));
        }
        let format = (cv.get_pixel_format_type)(image);
        let base = (cv.get_base_address)(image);
        let stride = (cv.get_bytes_per_row)(image);
        let width = (cv.get_width)(image);
        let height = (cv.get_height)(image);
        let copied = if format != PIXEL_FORMAT_BGRA {
            Err(CaptureFailure::Other(format!(
                "format de pixels inattendu {format:#010x} (BGRA demandé)"
            )))
        } else if base.is_null() || stride < width * 4 {
            Err(CaptureFailure::Other("image illisible".into()))
        } else {
            let source = std::slice::from_raw_parts(base.cast_const(), stride * height);
            Ok(pack_rows(source, stride, width, height))
        };
        if (cv.unlock_base_address)(image, LOCK_READ_ONLY) != 0 {
            tracing::debug!("déverrouillage de l'image en échec");
        }
        copied
    }
}

/// Lignes de `width` pixels prises tous les `stride` octets, rangées sans marge.
pub fn pack_rows(source: &[u8], stride: usize, width: usize, height: usize) -> Pixels {
    let row = width * 4;
    let mut data = Vec::with_capacity(row * height);
    for line in 0..height {
        let start = line * stride;
        match source.get(start..start + row) {
            Some(pixels) => data.extend_from_slice(pixels),
            None => break,
        }
    }
    let rows = data.len().checked_div(row).unwrap_or(0);
    Pixels {
        width: u32::try_from(width).unwrap_or(0),
        height: u32::try_from(rows).unwrap_or(0),
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_lignes_sont_rangees_sans_marge() {
        // 2 × 2 pixels, 12 octets par ligne (4 de marge).
        let mut source = Vec::new();
        source.extend_from_slice(&[1, 1, 1, 1, 2, 2, 2, 2, 9, 9, 9, 9]);
        source.extend_from_slice(&[3, 3, 3, 3, 4, 4, 4, 4, 9, 9, 9, 9]);
        let pixels = pack_rows(&source, 12, 2, 2);
        assert_eq!((pixels.width, pixels.height), (2, 2));
        assert_eq!(
            pixels.data,
            vec![1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4]
        );
        // Tampon tronqué : seules les lignes complètes sont gardées.
        let short = pack_rows(&source[..18], 12, 2, 2);
        assert_eq!(short.height, 1);
    }

    #[test]
    fn le_refus_de_l_utilisateur_est_reconnu() {
        assert_eq!(
            CaptureFailure::from_error(-3801, "The user declined TCCs"),
            CaptureFailure::Denied
        );
        assert!(matches!(
            CaptureFailure::from_error(-3802, "x"),
            CaptureFailure::Other(message) if message.contains("-3802")
        ));
        assert_eq!(PIXEL_FORMAT_BGRA.to_be_bytes(), *b"BGRA");
    }
}
