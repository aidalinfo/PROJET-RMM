//! Capture d'écran de l'assistant, sur le bureau d'entrée du fil de capture :
//!
//! - **DXGI Desktop Duplication** pour un écran choisi : la carte graphique fournit l'image, et dit
//!   si rien n'a changé (`DXGI_ERROR_WAIT_TIMEOUT`) ; une bascule de bureau (UAC, verrouillage) rend
//!   la duplication caduque (`DXGI_ERROR_ACCESS_LOST`) : elle est recréée sur le nouveau bureau,
//!   ce que `SYSTEM` peut faire, y compris sur `Winlogon` ;
//! - **GDI** (`BitBlt` de l'écran, `CAPTUREBLT`) pour « tous les écrans » et en repli de DXGI
//!   (pilote d'affichage de base, machine virtuelle sans accélération, bureau en cours de bascule).
//!
//! Le curseur n'est pas incrusté : la console affiche celui du technicien au-dessus de l'image.

use std::time::{Duration, Instant};

use rmm_protocol::desktop::DesktopKind;
use windows::Win32::Foundation::{HMODULE, LPARAM, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
    IDXGIAdapter1, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors, GdiFlush, GetDC, GetMonitorInfoW,
    HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITORINFO, MONITORINFOEXW, ROP_CODE, ReleaseDC, SRCCOPY,
    SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, MONITORINFOF_PRIMARY, SM_CMONITORS, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};
use windows::core::{BOOL, Interface};

use super::input_desktop::InputDesktop;
use super::probe;
use crate::SystemError;
use crate::desktop::dxgi_retry::DxgiRetry;
use crate::desktop::geometry::{CaptureArea, Rect, Screen, number_screens};
use crate::desktop::pipeline::{Captured, ScreenSource};
use crate::desktop::pixels::Frame;
use crate::wide::from_wide;

/// Délai du relevé de contrôle d'une session en GDI : le bureau est alors affiché.
const GDI_REPORT_AFTER: Duration = Duration::from_secs(2);

/// Affichage sur lequel DXGI a échoué : zone capturée, nombre d'écrans et bureau virtuel.
type Display = (Rect, [i32; 5]);

fn display_of(area: &CaptureArea) -> Display {
    let metrics = [
        SM_CMONITORS,
        SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
        SM_CXVIRTUALSCREEN,
        SM_CYVIRTUALSCREEN,
    ]
    // SAFETY : aucun pointeur.
    .map(|index| unsafe { GetSystemMetrics(index) });
    (area.rect, metrics)
}

fn rect_of(r: &RECT) -> Rect {
    Rect::new(
        r.left,
        r.top,
        u32::try_from(r.right - r.left).unwrap_or(0),
        u32::try_from(r.bottom - r.top).unwrap_or(0),
    )
}

// ---------------------------------------------------------------- écrans

unsafe extern "system" fn collect_monitor(
    monitor: HMONITOR,
    _dc: HDC,
    _clip: *mut RECT,
    data: LPARAM,
) -> BOOL {
    // SAFETY : `data` est le `Vec<Screen>` passé par `screens()`, vivant pendant l'énumération.
    let screens = unsafe { &mut *(data.0 as *mut Vec<Screen>) };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY : structure locale dont la taille est annoncée dans `cbSize`.
    if unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()) }.as_bool() {
        screens.push(Screen {
            index: 0,
            name: from_wide(&info.szDevice),
            rect: rect_of(&info.monitorInfo.rcMonitor),
            primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        });
    }
    BOOL(1)
}

/// Écrans du poste, en pixels physiques (le processus est sensible au DPI de chaque écran).
fn screens() -> Result<Vec<Screen>, SystemError> {
    let mut screens: Vec<Screen> = Vec::new();
    // SAFETY : le rappel ne garde pas le pointeur au-delà de l'appel.
    let ok = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(collect_monitor),
            LPARAM((&raw mut screens) as isize),
        )
    };
    if !ok.as_bool() || screens.is_empty() {
        return Err(SystemError::other("EnumDisplayMonitors", "aucun écran"));
    }
    Ok(number_screens(screens))
}

// ---------------------------------------------------------------- GDI

/// Section DIB 32 bits de haut en bas, sélectionnée dans un contexte mémoire.
pub(super) struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
    width: u32,
    height: u32,
}

impl Dib {
    pub(super) fn new(width: u32, height: u32) -> Result<Self, SystemError> {
        // SAFETY : contexte compatible avec l'écran, détruit par `Drop`.
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.is_invalid() {
            return Err(SystemError::last("CreateCompatibleDC"));
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // Hauteur négative : lignes de haut en bas, comme l'image attendue.
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY : structure locale ; la mémoire des pixels appartient à la section, libérée avec
        // elle par `Drop`.
        let bitmap = match unsafe {
            CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
        } {
            Ok(bitmap) => bitmap,
            Err(error) => {
                // SAFETY : contexte créé ci-dessus, détruit une fois.
                if !unsafe { DeleteDC(dc) }.as_bool() {
                    tracing::debug!("contexte mémoire non libéré");
                }
                return Err(SystemError::from_windows("CreateDIBSection", &error));
            }
        };
        // SAFETY : contexte et section valides ; l'objet précédent est remis par `Drop`.
        let previous = unsafe { SelectObject(dc, HGDIOBJ(bitmap.0)) };
        Ok(Self {
            dc,
            bitmap,
            previous,
            bits: bits.cast(),
            width,
            height,
        })
    }

    /// Copie dans la section la zone de `source` qui commence en `(x, y)`.
    pub(super) fn copy_from(
        &self,
        source: HDC,
        x: i32,
        y: i32,
        rop: ROP_CODE,
    ) -> Result<(), SystemError> {
        // SAFETY : deux contextes valides ; la section a la taille annoncée.
        let copied = unsafe {
            BitBlt(
                self.dc,
                0,
                0,
                self.width as i32,
                self.height as i32,
                Some(source),
                x,
                y,
                rop,
            )
        }
        // L'erreur du fil est relevée ici, avant tout autre appel.
        .map_err(|error| SystemError::from_windows("BitBlt", &error));
        // SAFETY : aucun pointeur ; les dessins en attente finissent avant la lecture des pixels.
        if !unsafe { GdiFlush() }.as_bool() {
            tracing::trace!("GdiFlush");
        }
        copied
    }

    pub(super) fn pixels(&self) -> &[u8] {
        // SAFETY : section de `width * height` pixels de 4 octets, vivante tant que `self`.
        unsafe {
            std::slice::from_raw_parts(self.bits, self.width as usize * self.height as usize * 4)
        }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        // SAFETY : objets créés par `new`, rendus et détruits une fois.
        unsafe {
            SelectObject(self.dc, self.previous);
            if !DeleteObject(HGDIOBJ(self.bitmap.0)).as_bool() {
                tracing::debug!("section DIB non libérée");
            }
            if !DeleteDC(self.dc).as_bool() {
                tracing::debug!("contexte mémoire non libéré");
            }
        }
    }
}

/// Capture par GDI.
#[derive(Default)]
struct Gdi {
    dib: Option<Dib>,
}

impl Gdi {
    fn capture(&mut self, area: &CaptureArea, frame: &mut Frame) -> Result<Captured, SystemError> {
        let (width, height) = (frame.width, frame.height);
        if self
            .dib
            .as_ref()
            .is_none_or(|dib| dib.width != width || dib.height != height)
        {
            self.dib = None;
            self.dib = Some(Dib::new(width, height)?);
        }
        let Some(dib) = &self.dib else {
            return Err(SystemError::other("capture", "section DIB absente"));
        };
        // SAFETY : contexte de l'écran du bureau du fil, rendu ci-dessous.
        let screen = unsafe { GetDC(None) };
        if screen.is_invalid() {
            return Err(SystemError::last("GetDC"));
        }
        let copied = dib.copy_from(screen, area.rect.x, area.rect.y, SRCCOPY | CAPTUREBLT);
        // SAFETY : contexte obtenu ci-dessus, rendu une fois.
        unsafe { ReleaseDC(None, screen) };
        copied?;
        let pixels = dib.pixels();
        if frame.data.as_slice() == pixels {
            return Ok(Captured::Unchanged);
        }
        frame.data.copy_from_slice(pixels);
        Ok(Captured::New)
    }
}

// ---------------------------------------------------------------- DXGI

/// Duplication d'un écran.
struct Duplication {
    rect: Rect,
    context: ID3D11DeviceContext,
    device: ID3D11Device,
    duplication: IDXGIOutputDuplication,
    staging: Option<(ID3D11Texture2D, u32, u32)>,
}

impl Duplication {
    /// Duplique l'écran qui occupe `rect` dans le bureau virtuel.
    fn open(rect: Rect) -> Result<Self, SystemError> {
        let dxgi = |call: &'static str| {
            move |error: windows::core::Error| SystemError::from_windows(call, &error)
        };
        // SAFETY : appels COM sans pointeur brut ; les interfaces rendues sont comptées.
        unsafe {
            let factory: IDXGIFactory1 =
                CreateDXGIFactory1().map_err(dxgi("CreateDXGIFactory1"))?;
            let mut adapter_index = 0;
            while let Ok(adapter) = factory.EnumAdapters1(adapter_index) {
                adapter_index += 1;
                let mut output_index = 0;
                while let Ok(output) = adapter.EnumOutputs(output_index) {
                    output_index += 1;
                    let desc = output.GetDesc().map_err(dxgi("IDXGIOutput::GetDesc"))?;
                    if !desc.AttachedToDesktop.as_bool()
                        || rect_of(&desc.DesktopCoordinates) != rect
                    {
                        continue;
                    }
                    let output: IDXGIOutput1 = output.cast().map_err(dxgi("IDXGIOutput1"))?;
                    let (device, context) = device_for(&adapter)?;
                    let duplication = output
                        .DuplicateOutput(&device)
                        .map_err(dxgi("DuplicateOutput"))?;
                    return Ok(Self {
                        rect,
                        context,
                        device,
                        duplication,
                        staging: None,
                    });
                }
            }
        }
        Err(SystemError::other(
            "DXGI",
            "écran introuvable parmi les sorties",
        ))
    }

    fn capture(&mut self, frame: &mut Frame) -> Result<Captured, SystemError> {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        // SAFETY : sorties locales ; la trame acquise est rendue par `ReleaseFrame` ci-dessous.
        match unsafe {
            self.duplication
                .AcquireNextFrame(0, &mut info, &mut resource)
        } {
            Ok(()) => {}
            Err(error) if error.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                return Ok(Captured::Unchanged);
            }
            Err(error) => return Err(SystemError::from_windows("AcquireNextFrame", &error)),
        }
        let result = self.copy_frame(&info, resource, frame);
        // SAFETY : trame acquise ci-dessus, rendue une fois.
        if let Err(error) = unsafe { self.duplication.ReleaseFrame() } {
            tracing::debug!(%error, "ReleaseFrame");
        }
        result
    }

    fn copy_frame(
        &mut self,
        info: &DXGI_OUTDUPL_FRAME_INFO,
        resource: Option<IDXGIResource>,
        frame: &mut Frame,
    ) -> Result<Captured, SystemError> {
        // Seul le pointeur a bougé : l'image n'a pas changé.
        if info.LastPresentTime == 0 && info.AccumulatedFrames == 0 {
            return Ok(Captured::Unchanged);
        }
        let Some(resource) = resource else {
            return Ok(Captured::Unchanged);
        };
        let texture: ID3D11Texture2D = resource
            .cast()
            .map_err(|error| SystemError::from_windows("ID3D11Texture2D", &error))?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY : sortie locale.
        unsafe { texture.GetDesc(&mut desc) };
        let staging = self.staging(desc.Width, desc.Height)?;
        // SAFETY : deux textures du même périphérique, de même taille et même format.
        unsafe { self.context.CopyResource(&staging, &texture) };
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY : texture de transfert lisible par le processeur ; démappée ci-dessous.
        unsafe {
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
        }
        .map_err(|error| SystemError::from_windows("ID3D11DeviceContext::Map", &error))?;
        let rows = frame.height.min(desc.Height);
        let width = frame.width.min(desc.Width);
        let pitch = mapped.RowPitch as usize;
        // SAFETY : zone mappée de `RowPitch * Height` octets, valide jusqu'à `Unmap`.
        let source = unsafe {
            std::slice::from_raw_parts(mapped.pData.cast::<u8>(), pitch * desc.Height as usize)
        };
        frame.blit(0, 0, source, pitch, width, rows);
        // SAFETY : mappée ci-dessus, démappée une fois.
        unsafe { self.context.Unmap(&staging, 0) };
        Ok(Captured::New)
    }

    fn staging(&mut self, width: u32, height: u32) -> Result<ID3D11Texture2D, SystemError> {
        if let Some((texture, w, h)) = &self.staging
            && *w == width
            && *h == height
        {
            return Ok(texture.clone());
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut texture = None;
        // SAFETY : description locale ; sortie locale.
        unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut texture)) }
            .map_err(|error| SystemError::from_windows("CreateTexture2D", &error))?;
        let texture =
            texture.ok_or_else(|| SystemError::other("CreateTexture2D", "texture absente"))?;
        self.staging = Some((texture.clone(), width, height));
        Ok(texture)
    }
}

/// Périphérique Direct3D 11 sur la carte qui porte l'écran.
fn device_for(adapter: &IDXGIAdapter1) -> Result<(ID3D11Device, ID3D11DeviceContext), SystemError> {
    let mut device = None;
    let mut context = None;
    // SAFETY : sorties locales ; type de pilote « inconnu » obligatoire avec une carte désignée.
    unsafe {
        D3D11CreateDevice(
            adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
    }
    .map_err(|error| SystemError::from_windows("D3D11CreateDevice", &error))?;
    match (device, context) {
        (Some(device), Some(context)) => Ok((device, context)),
        _ => Err(SystemError::other(
            "D3D11CreateDevice",
            "périphérique absent",
        )),
    }
}

// ---------------------------------------------------------------- source de l'assistant

/// Source des images de l'assistant : DXGI pour un écran, GDI sinon ou en repli ; suit le bureau
/// d'entrée.
pub(crate) struct DesktopSource {
    desktop: InputDesktop,
    kind: DesktopKind,
    gdi: Gdi,
    dxgi: Option<Duplication>,
    dxgi_retry: DxgiRetry<Display>,
    started: Instant,
    gdi_reported: bool,
}

// SAFETY : la source est créée et utilisée par le seul fil de capture (les objets GDI et la
// duplication DXGI ne quittent jamais ce fil) ; `Send` n'est exigé que par le trait.
unsafe impl Send for DesktopSource {}

impl DesktopSource {
    pub(crate) fn new() -> Self {
        let mut desktop = InputDesktop::default();
        if let Err(error) = desktop.follow() {
            tracing::warn!(%error, "bureau d'entrée inaccessible au démarrage");
        }
        Self {
            desktop,
            kind: DesktopKind::Default,
            gdi: Gdi::default(),
            dxgi: None,
            dxgi_retry: DxgiRetry::default(),
            started: Instant::now(),
            gdi_reported: false,
        }
    }

    fn try_dxgi(&mut self, area: &CaptureArea, frame: &mut Frame) -> Option<Captured> {
        if area.screen.is_none() || area.scale != 1 {
            return None;
        }
        let display = display_of(area);
        if !self.dxgi_retry.ready(Instant::now(), &display) {
            return None;
        }
        if self.dxgi.as_ref().is_none_or(|d| d.rect != area.rect) {
            self.dxgi = None;
            match Duplication::open(area.rect) {
                Ok(duplication) => self.dxgi = Some(duplication),
                Err(error) => {
                    self.dxgi_failed(display, &error);
                    return None;
                }
            }
        }
        let duplication = self.dxgi.as_mut()?;
        match duplication.capture(frame) {
            Ok(captured) => {
                self.dxgi_retry.reset();
                Some(captured)
            }
            Err(error) => {
                if error.code != DXGI_ERROR_ACCESS_LOST.0 as u32 {
                    self.dxgi_failed(display, &error);
                }
                tracing::debug!(%error, "duplication DXGI perdue : recréée à la prochaine image");
                self.dxgi = None;
                None
            }
        }
    }

    /// Retient l'échec ; une même erreur n'est journalisée en INFO qu'à sa première apparition.
    fn dxgi_failed(&mut self, display: Display, error: &SystemError) {
        let next = self.dxgi_retry.failed(Instant::now(), display, error.code);
        let retry_in_secs = next.delay.as_secs();
        if next.first {
            tracing::info!(%error, retry_in_secs, "duplication DXGI indisponible : capture GDI");
        } else {
            tracing::debug!(%error, retry_in_secs, "duplication DXGI toujours indisponible");
        }
    }
}

impl ScreenSource<SystemError> for DesktopSource {
    fn screens(&mut self) -> Result<Vec<Screen>, SystemError> {
        screens()
    }

    fn capture(&mut self, area: &CaptureArea, frame: &mut Frame) -> Result<Captured, SystemError> {
        if let Some(captured) = self.try_dxgi(area, frame) {
            return Ok(captured);
        }
        let captured = self.gdi.capture(area, frame)?;
        if !self.gdi_reported && self.started.elapsed() >= GDI_REPORT_AFTER {
            self.gdi_reported = true;
            // Même si l'écran n'est pas noir : une capture figée ou partielle se voit ici.
            tracing::info!(details = %probe::report(area), "relevé de la capture GDI");
        }
        Ok(captured)
    }

    fn desktop(&mut self) -> DesktopKind {
        match self.desktop.follow() {
            Ok((kind, changed)) => {
                if changed {
                    // La duplication appartenait à l'ancien bureau.
                    self.dxgi = None;
                    self.dxgi_retry.reset();
                }
                self.kind = kind;
                kind
            }
            Err(error) => {
                // Bascule en cours : on garde le dernier bureau connu.
                tracing::debug!(%error, "bureau d'entrée illisible");
                self.kind
            }
        }
    }

    fn diagnose(&mut self, area: &CaptureArea) -> Option<String> {
        let source = if self.dxgi.is_some() { "DXGI" } else { "GDI" };
        Some(format!("source={source} {}", probe::report(area)))
    }
}
