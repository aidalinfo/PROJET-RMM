//! Assistant de l'icône sous Windows (`rmm-agent.exe tray-helper`), lancé par le service dans la
//! session de l'utilisateur et sous son compte, relié par ses tubes standard.
//!
//! - fenêtre cachée propriétaire de l'icône (`Shell_NotifyIconW`, version 4) : clic gauche → flyout,
//!   clic droit → menu court (« Ouvrir », « Tout arrêter ») ; message `TaskbarCreated` (l'explorateur
//!   a redémarré) → icône reposée ;
//! - flyout : fenêtre surgissante sans barre de titre, au premier plan, dessinée en GDI d'après la
//!   liste de [`super::layout`], au-dessus de la barre des tâches près de l'icône ; il se cache
//!   quand il perd le focus ; minuterie de 10 s pour les durées ;
//! - notifications (bulles de la zone de notification, affichées comme des notifications Windows) :
//!   début d'une prise en main ou d'un terminal, fin d'une session ;
//! - fil de lecture : états du service sur l'entrée standard, transmis à la fenêtre par
//!   `PostMessageW` (les fenêtres ne se touchent que depuis leur fil) ; fin de l'entrée → arrêt.

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rmm_desktop::tray::view::{IconState, icon};
use rmm_desktop::tray::{HelperRequest, Lang, MAX_LINE, MenuState, decode_line, encode_line};
use rmm_protocol::ids::SessionId;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, CreateBitmap, CreateCompatibleBitmap, CreateCompatibleDC,
    CreateDIBSection, CreateFontW, CreatePen, CreateSolidBrush, DEFAULT_CHARSET, DIB_RGB_COLORS,
    DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER,
    DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GetMonitorInfoW, GetStockObject,
    GetTextFaceW, HDC, HFONT, HGDIOBJ, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint, NULL_BRUSH, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, RoundRect, SRCCOPY,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, GetSystemMetricsForDpi,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NIM_SETVERSION, NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
    NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CS_DROPSHADOW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyIcon, DestroyMenu, DispatchMessageW, GetMessageW, HICON, HWND_TOPMOST,
    ICONINFO, IDC_ARROW, KillTimer, LoadCursorW, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG,
    PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SM_CXSMICON, SW_HIDE,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow,
    TPM_BOTTOMALIGN, TPM_RIGHTALIGN, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage,
    WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_COMMAND, WM_CONTEXTMENU, WM_DPICHANGED, WM_LBUTTONUP,
    WM_NULL, WM_PAINT, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};
use windows::core::{BOOL, PCWSTR};

use super::flyout::{Notice, context_menu, ended, flyout, started};
use super::icon::pixels;
use super::lang_from_langid;
use super::layout::{Align, Color, Font, Hit, Layout, Paint, Rect, Weight, rgb, sessions};
use crate::wide::to_wide;

/// Nouvel état reçu du service.
const WM_APP_STATE: u32 = WM_APP + 1;
/// Événement de l'icône (`uCallbackMessage`).
const WM_APP_TRAY: u32 = WM_APP + 2;
/// Entrée fermée par le service : arrêt.
const WM_APP_QUIT: u32 = WM_APP + 3;
/// Validation de l'icône au clavier (`NIN_SELECT | NINF_KEY`).
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
/// Identifiant de l'icône.
const ICON_ID: u32 = 1;
/// Minuterie du flyout (durées).
const TIMER_ID: usize = 1;
const TIMER_MS: u32 = 10_000;
/// Commandes du menu du clic droit.
const MENU_OPEN: usize = 1;
const MENU_STOP_ALL: usize = 2;
/// Marge entre le flyout et le bord de la zone de travail.
const MARGIN: i32 = 12;
/// Un clic sur l'icône juste après que le flyout s'est caché (il a perdu le focus à cause de ce
/// même clic) ne le rouvre pas.
const REOPEN_GUARD: Duration = Duration::from_millis(400);
/// Délai laissé à la boucle de messages pour s'arrêter après la fin de l'entrée.
const QUIT_GRACE: Duration = Duration::from_secs(3);

const TRAY_CLASS: &str = "RmmTrayOwner";
const FLYOUT_CLASS: &str = "RmmTrayFlyout";

/// État partagé entre le fil des fenêtres et le fil de lecture.
struct App {
    lang: Lang,
    state: Mutex<MenuState>,
    requests: Mutex<Box<dyn Write + Send>>,
    /// Flyout affiché : sa mise en page (pixels logiques) et son échelle.
    shown: Mutex<Option<(Layout, f64)>>,
    tray: AtomicIsize,
    flyout: AtomicIsize,
    /// Icône en cours (`HICON`), détruite au remplacement.
    icon: AtomicIsize,
    /// Fin du dernier affichage du flyout (millisecondes depuis `epoch`), contre la réouverture.
    hidden_at: AtomicU64,
    epoch: Instant,
    taskbar_created: u32,
    icon_font: Mutex<Option<&'static str>>,
}

static APP: OnceLock<App> = OnceLock::new();

fn app() -> Option<&'static App> {
    APP.get()
}

fn hwnd(value: &AtomicIsize) -> HWND {
    HWND(value.load(Ordering::SeqCst) as *mut core::ffi::c_void)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Copie `text` dans un tableau UTF-16 de taille fixe, tronqué, terminé par un zéro.
fn fill(target: &mut [u16], text: &str) {
    let mut units: Vec<u16> = text.encode_utf16().collect();
    units.truncate(target.len().saturating_sub(1));
    target[..units.len()].copy_from_slice(&units);
    target[units.len()] = 0;
}

/// Valeur `DWORD` sous `HKCU\…\Themes\Personalize` (`AppsUseLightTheme`, `SystemUsesLightTheme`) ;
/// absente : thème clair.
fn light_theme(value: &str) -> bool {
    let key = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = to_wide(value);
    let mut data = 1u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY : chaînes terminées par un zéro ; tampon d'un DWORD et sa taille.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(key.as_ptr()),
            PCWSTR::from_raw(name.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut data).cast()),
            Some(&mut size),
        )
    };
    status.is_err() || data != 0
}

fn colorref(color: Color, dark: bool) -> COLORREF {
    let (r, g, b) = rgb(color, dark);
    COLORREF(u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16))
}

/// Point d'entrée de l'assistant. Rend la main à l'arrêt (entrée fermée par le service).
pub fn run_helper() -> Result<(), String> {
    // SAFETY : appel sans pointeur ; un échec (déjà réglé) est sans conséquence.
    if let Err(error) =
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
    {
        tracing::debug!(%error, "sensibilité au DPI déjà réglée");
    }
    // SAFETY : fonction sans paramètre.
    let lang = lang_from_langid(unsafe { GetUserDefaultUILanguage() });
    let message = to_wide("TaskbarCreated");
    // SAFETY : chaîne terminée par un zéro.
    let taskbar_created = unsafe { RegisterWindowMessageW(PCWSTR::from_raw(message.as_ptr())) };
    let shared = App {
        lang,
        state: Mutex::default(),
        requests: Mutex::new(Box::new(std::io::stdout())),
        shown: Mutex::default(),
        tray: AtomicIsize::new(0),
        flyout: AtomicIsize::new(0),
        icon: AtomicIsize::new(0),
        hidden_at: AtomicU64::new(0),
        epoch: Instant::now(),
        taskbar_created,
        icon_font: Mutex::default(),
    };
    if APP.set(shared).is_err() {
        return Err("assistant déjà démarré".into());
    }
    let app = app().ok_or("assistant non initialisé")?;

    // SAFETY : module du processus en cours.
    let module = unsafe { GetModuleHandleW(PCWSTR::null()) }
        .map_err(|error| format!("GetModuleHandleW : {error}"))?;
    let instance = HINSTANCE(module.0);
    let tray = create_window(instance, TRAY_CLASS, false)?;
    let flyout = create_window(instance, FLYOUT_CLASS, true)?;
    app.tray.store(tray.0 as isize, Ordering::SeqCst);
    app.flyout.store(flyout.0 as isize, Ordering::SeqCst);
    // SAFETY : fenêtre du flyout valide ; préférence de coins (Windows 11 : ignorée ailleurs).
    let corner: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND;
    if let Err(error) = unsafe {
        DwmSetWindowAttribute(
            flyout,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner).cast(),
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        )
    } {
        tracing::debug!(%error, "coins arrondis indisponibles");
    }
    add_icon(app);
    tracing::info!(?lang, "icône des sessions installée");

    std::thread::Builder::new()
        .name("icone-etat".into())
        .spawn(|| read_states(std::io::stdin().lock()))
        .map_err(|error| format!("fil de lecture : {error}"))?;

    let mut message = MSG::default();
    // SAFETY : boucle de messages du fil qui a créé les fenêtres.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        // SAFETY : message rendu par GetMessageW.
        unsafe {
            let _translated: BOOL = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    remove_icon(app);
    Ok(())
}

/// Enregistre la classe `class` et crée sa fenêtre (cachée).
fn create_window(instance: HINSTANCE, class: &str, flyout: bool) -> Result<HWND, String> {
    let name = to_wide(class);
    // SAFETY : curseur prédéfini du système.
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: if flyout {
            CS_DROPSHADOW
        } else {
            Default::default()
        },
        lpfnWndProc: Some(if flyout { flyout_proc } else { tray_proc }),
        hInstance: instance,
        hCursor: cursor,
        lpszClassName: PCWSTR::from_raw(name.as_ptr()),
        ..Default::default()
    };
    // SAFETY : structure complète ; le nom de classe vit pendant l'appel (copié par Windows).
    if unsafe { RegisterClassExW(&wc) } == 0 {
        return Err(format!(
            "RegisterClassExW({class}) : {}",
            std::io::Error::last_os_error()
        ));
    }
    let (ex_style, style) = if flyout {
        (WS_EX_TOOLWINDOW | WS_EX_TOPMOST, WS_POPUP)
    } else {
        (WS_EX_TOOLWINDOW, WS_POPUP)
    };
    // SAFETY : classe enregistrée ci-dessus ; aucune donnée de création.
    unsafe {
        CreateWindowExW(
            ex_style,
            PCWSTR::from_raw(name.as_ptr()),
            PCWSTR::from_raw(name.as_ptr()),
            style,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
    }
    .map_err(|error| format!("CreateWindowExW({class}) : {error}"))
}

/// Données de l'icône (identité seule ; l'appelant ajoute ses champs).
fn icon_data(app: &App) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd(&app.tray),
        uID: ICON_ID,
        ..Default::default()
    }
}

/// Pose l'icône (au démarrage, et après un redémarrage de l'explorateur).
fn add_icon(app: &App) {
    let mut data = icon_data(app);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    data.uCallbackMessage = WM_APP_TRAY;
    let state = app
        .state
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let status = icon(&state, app.lang);
    data.hIcon = make_icon(app, status.state);
    fill(&mut data.szTip, &status.tooltip);
    // SAFETY : structure complète, fenêtre propriétaire valide.
    if !unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool() {
        tracing::warn!("Shell_NotifyIconW(NIM_ADD) a échoué : zone de notification absente ?");
        return;
    }
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    // SAFETY : idem ; version 4 des notifications de l'icône.
    if !unsafe { Shell_NotifyIconW(NIM_SETVERSION, &data) }.as_bool() {
        tracing::warn!("Shell_NotifyIconW(NIM_SETVERSION) a échoué");
    }
}

fn remove_icon(app: &App) {
    let data = icon_data(app);
    // SAFETY : identité de l'icône posée par `add_icon`.
    if !unsafe { Shell_NotifyIconW(NIM_DELETE, &data) }.as_bool() {
        tracing::debug!("icône déjà retirée");
    }
}

/// Icône de l'état `state` à la taille de la zone de notification ; remplace la précédente.
fn make_icon(app: &App, state: IconState) -> HICON {
    let owner = hwnd(&app.tray);
    // SAFETY : fenêtre valide ; métrique système à son DPI.
    let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForWindow(owner).max(96)) }
        .clamp(16, 64) as u32;
    let light = light_theme("SystemUsesLightTheme");
    let data = pixels(size, state, light);
    let side = size as i32;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            biHeight: -side,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY : description d'une image 32 bits de haut en bas ; `bits` reçoit le tampon de
    // `size × size × 4` octets, rempli aussitôt ; masque monochrome vide (l'alpha décide).
    let created = unsafe {
        let color = match CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(color) if !bits.is_null() => color,
            _ => return HICON::default(),
        };
        std::ptr::copy_nonoverlapping(data.as_ptr(), bits.cast::<u8>(), data.len());
        let mask = CreateBitmap(side, side, 1, 1, None);
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: true.into(),
            hbmMask: mask,
            hbmColor: color,
            ..Default::default()
        });
        let _color: BOOL = DeleteObject(color.into());
        let _mask: BOOL = DeleteObject(mask.into());
        icon
    };
    let icon = created.unwrap_or_default();
    let previous = app.icon.swap(icon.0 as isize, Ordering::SeqCst);
    if previous != 0 {
        // SAFETY : icône créée par cette fonction, plus utilisée par la zone de notification
        // (remplacée par la nouvelle au même appel de `Shell_NotifyIconW`… après ce retour) :
        // détruite après la mise à jour, voir `update_icon`.
        let old = HICON(previous as *mut core::ffi::c_void);
        DESTROY_LATER.with(|cell| cell.set(Some(old.0 as isize)));
    }
    icon
}

thread_local! {
    /// Icône remplacée, détruite une fois la nouvelle posée.
    static DESTROY_LATER: std::cell::Cell<Option<isize>> = const { std::cell::Cell::new(None) };
}

fn destroy_replaced_icon() {
    if let Some(old) = DESTROY_LATER.with(std::cell::Cell::take) {
        // SAFETY : icône créée par `make_icon`, que la zone de notification a remplacée.
        if let Err(error) = unsafe { DestroyIcon(HICON(old as *mut core::ffi::c_void)) } {
            tracing::debug!(%error, "icône déjà détruite");
        }
    }
}

/// Met à jour l'icône et son infobulle ; montre une notification s'il y en a une.
fn update_icon(app: &App, notice: Option<&Notice>) {
    let state = app
        .state
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let status = icon(&state, app.lang);
    let mut data = icon_data(app);
    data.uFlags = NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    data.hIcon = make_icon(app, status.state);
    fill(&mut data.szTip, &status.tooltip);
    if let Some(notice) = notice {
        data.uFlags |= NIF_INFO;
        data.dwInfoFlags = NIIF_INFO;
        fill(&mut data.szInfoTitle, &notice.title);
        fill(&mut data.szInfo, &notice.text);
    }
    // SAFETY : identité de l'icône posée ; structure complète.
    if !unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool() {
        tracing::debug!("icône non mise à jour (zone de notification redémarrée ?)");
    }
    destroy_replaced_icon();
}

/// Applique un nouvel état : notifications de début et de fin, icône, flyout ouvert.
fn apply_state(app: &App, next: MenuState) {
    let previous = {
        let mut state = app.state.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::replace(&mut *state, next.clone())
    };
    let mut notices = ended(&previous, &next, now(), app.lang);
    notices.extend(started(&previous, &next, app.lang));
    // Une seule bulle à la fois : la plus récente.
    update_icon(app, notices.last());
    if is_visible(app) {
        show_flyout(app, false);
    }
}

fn is_visible(app: &App) -> bool {
    app.shown
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some()
}

/// Calcule, place et affiche le flyout (`activate` : prend le focus).
fn show_flyout(app: &App, activate: bool) {
    let window = hwnd(&app.flyout);
    let state = app
        .state
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let layout = sessions(&flyout(&state, app.lang), now(), app.lang);
    // SAFETY : fenêtre valide.
    let scale = f64::from(unsafe { GetDpiForWindow(window) }.max(96)) / 96.0;
    let size = Rect::new(0, 0, layout.width, layout.height).scaled(scale);
    let (x, y) = position(app, size.w, size.h);
    *app.shown.lock().unwrap_or_else(PoisonError::into_inner) = Some((layout, scale));
    let flags = if activate {
        SWP_SHOWWINDOW
    } else {
        SWP_SHOWWINDOW | SWP_NOACTIVATE
    };
    // SAFETY : fenêtre valide ; au premier plan, à sa taille et sa place.
    if let Err(error) =
        unsafe { SetWindowPos(window, Some(HWND_TOPMOST), x, y, size.w, size.h, flags) }
    {
        tracing::warn!(%error, "flyout non placé");
        return;
    }
    // SAFETY : fenêtre valide ; redessin complet ; mise au premier plan (autorisée juste après un
    // clic sur l'icône).
    unsafe {
        let _invalid: BOOL = InvalidateRect(Some(window), None, false);
        if activate {
            let _foreground: BOOL = SetForegroundWindow(window);
        }
        SetTimer(Some(window), TIMER_ID, TIMER_MS, None);
    }
}

fn hide_flyout(app: &App) {
    let window = hwnd(&app.flyout);
    *app.shown.lock().unwrap_or_else(PoisonError::into_inner) = None;
    let elapsed = u64::try_from(app.epoch.elapsed().as_millis()).unwrap_or(u64::MAX);
    app.hidden_at.store(elapsed, Ordering::SeqCst);
    // SAFETY : fenêtre valide.
    unsafe {
        let _hidden: BOOL = ShowWindow(window, SW_HIDE);
        if let Err(error) = KillTimer(Some(window), TIMER_ID) {
            tracing::debug!(%error, "minuterie déjà arrêtée");
        }
    }
}

fn toggle_flyout(app: &App) {
    if is_visible(app) {
        hide_flyout(app);
        return;
    }
    let now = u64::try_from(app.epoch.elapsed().as_millis()).unwrap_or(u64::MAX);
    let hidden_at = app.hidden_at.load(Ordering::SeqCst);
    if hidden_at != 0 && now.saturating_sub(hidden_at) < REOPEN_GUARD.as_millis() as u64 {
        return;
    }
    show_flyout(app, true);
}

/// Position du flyout (`width` × `height`, pixels physiques) : près de l'icône, dans la zone de
/// travail de son moniteur, du côté de la barre des tâches.
fn position(app: &App, width: i32, height: i32) -> (i32, i32) {
    let identifier = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: hwnd(&app.tray),
        uID: ICON_ID,
        ..Default::default()
    };
    // SAFETY : identité de l'icône posée.
    let anchor = unsafe { Shell_NotifyIconGetRect(&identifier) }.unwrap_or_default();
    let center = POINT {
        x: (anchor.left + anchor.right) / 2,
        y: (anchor.top + anchor.bottom) / 2,
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY : moniteur rendu par MonitorFromPoint ; structure de sortie avec sa taille.
    let work = unsafe {
        let monitor = MonitorFromPoint(center, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            info.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1280,
                bottom: 800,
            }
        }
    };
    let clamp_x = |x: i32| {
        x.clamp(
            work.left + MARGIN,
            (work.right - width - MARGIN).max(work.left),
        )
    };
    let clamp_y = |y: i32| {
        y.clamp(
            work.top + MARGIN,
            (work.bottom - height - MARGIN).max(work.top),
        )
    };
    if anchor.top >= work.bottom {
        // Barre des tâches en bas (cas habituel) : au-dessus, aligné à droite de l'icône.
        (
            clamp_x(work.right - width - MARGIN),
            work.bottom - height - MARGIN,
        )
    } else if anchor.bottom <= work.top {
        (clamp_x(center.x - width / 2), work.top + MARGIN)
    } else if anchor.left >= work.right {
        (work.right - width - MARGIN, clamp_y(center.y - height / 2))
    } else if anchor.right <= work.left {
        (work.left + MARGIN, clamp_y(center.y - height / 2))
    } else {
        // Icône dans le dépassement de la zone de notification : sous la souris.
        (
            clamp_x(center.x - width / 2),
            clamp_y(center.y - height - MARGIN),
        )
    }
}

/// Envoie une demande au service.
fn request(app: &App, request: &HelperRequest) {
    let line = match encode_line(request) {
        Ok(line) => line,
        Err(error) => {
            tracing::warn!(%error, "demande non encodée");
            return;
        }
    };
    let mut out = app.requests.lock().unwrap_or_else(PoisonError::into_inner);
    match out.write_all(&line).and_then(|()| out.flush()) {
        Ok(()) => tracing::info!(?request, "fin de session demandée par l'utilisateur"),
        Err(error) => tracing::warn!(%error, "demande non remise au service"),
    }
}

fn stop(app: &App, session_id: SessionId) {
    request(app, &HelperRequest::EndSession { session_id });
}

fn stop_all(app: &App) {
    let ids: Vec<SessionId> = app
        .state
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .sessions
        .iter()
        .map(|session| session.session_id)
        .collect();
    for id in ids {
        stop(app, id);
    }
}

/// Menu du clic droit, à `(x, y)`.
fn context(app: &App, x: i32, y: i32) {
    let (open, all) = context_menu(app.lang);
    let any = !app
        .state
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .sessions
        .is_empty();
    let owner = hwnd(&app.tray);
    let open = to_wide(open);
    let all = to_wide(all);
    // SAFETY : menu créé, rempli, affiché puis détruit ici ; chaînes vivantes pendant les appels ;
    // la fenêtre propriétaire passe au premier plan avant (sinon le menu ne se ferme pas) et reçoit
    // WM_NULL après (même raison).
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let appended = AppendMenuW(menu, MF_STRING, MENU_OPEN, PCWSTR::from_raw(open.as_ptr()))
            .and_then(|()| AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()))
            .and_then(|()| {
                AppendMenuW(
                    menu,
                    if any {
                        MF_STRING
                    } else {
                        MF_STRING | MF_GRAYED
                    },
                    MENU_STOP_ALL,
                    PCWSTR::from_raw(all.as_ptr()),
                )
            });
        if let Err(error) = appended {
            tracing::warn!(%error, "menu de l'icône incomplet");
        }
        let _foreground: BOOL = SetForegroundWindow(owner);
        let _tracked: BOOL = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RIGHTALIGN | TPM_BOTTOMALIGN,
            x,
            y,
            None,
            owner,
            None,
        );
        if let Err(error) = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0)) {
            tracing::debug!(%error, "WM_NULL non posté");
        }
        if let Err(error) = DestroyMenu(menu) {
            tracing::debug!(%error, "menu déjà détruit");
        }
    }
}

fn loword(value: usize) -> u32 {
    (value & 0xffff) as u32
}

fn signed_word(value: usize) -> i32 {
    i32::from((value & 0xffff) as u16 as i16)
}

/// Fenêtre propriétaire de l'icône.
unsafe extern "system" fn tray_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let Some(app) = app() else {
        // SAFETY : traitement par défaut.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    };
    match message {
        WM_APP_STATE => {
            let pending = PENDING
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if let Some(state) = pending {
                apply_state(app, state);
            }
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let event = loword(lparam.0 as usize);
            match event {
                // Version 4 : un clic gauche envoie WM_LBUTTONUP puis NIN_SELECT ; seul le second
                // compte (sinon le flyout s'ouvrirait et se refermerait aussitôt).
                NIN_SELECT | NIN_KEYSELECT => toggle_flyout(app),
                WM_CONTEXTMENU => {
                    context(app, signed_word(wparam.0), signed_word(wparam.0 >> 16));
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            match loword(wparam.0) as usize {
                MENU_OPEN => show_flyout(app, true),
                MENU_STOP_ALL => stop_all(app),
                _ => {}
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            // Thème clair ou sombre changé : nouvelle icône.
            update_icon(app, None);
            LRESULT(0)
        }
        WM_APP_QUIT => {
            hide_flyout(app);
            remove_icon(app);
            // SAFETY : arrêt de la boucle de messages de ce fil.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        other if other == app.taskbar_created && other != 0 => {
            add_icon(app);
            LRESULT(0)
        }
        // SAFETY : traitement par défaut.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

/// Fenêtre du flyout.
unsafe extern "system" fn flyout_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let Some(app) = app() else {
        // SAFETY : traitement par défaut.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    };
    match message {
        WM_PAINT => {
            paint(app, window);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let hit = {
                let shown = app.shown.lock().unwrap_or_else(PoisonError::into_inner);
                shown.as_ref().and_then(|(layout, scale)| {
                    let x = (f64::from(signed_word(lparam.0 as usize)) / scale) as i32;
                    let y = (f64::from(signed_word((lparam.0 as usize) >> 16)) / scale) as i32;
                    layout.hit(x, y)
                })
            };
            match hit {
                Some(Hit::Stop(id)) => stop(app, id),
                Some(Hit::StopAll) => stop_all(app),
                None => {}
            }
            LRESULT(0)
        }
        WM_ACTIVATE if loword(wparam.0) == WA_INACTIVE => {
            hide_flyout(app);
            LRESULT(0)
        }
        WM_TIMER => {
            if is_visible(app) {
                show_flyout(app, false);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if is_visible(app) {
                show_flyout(app, false);
            }
            LRESULT(0)
        }
        // SAFETY : traitement par défaut.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

/// Police d'icônes disponible : Segoe Fluent Icons (Windows 11), sinon Segoe MDL2 Assets.
fn icon_face(app: &App, dc: HDC) -> &'static str {
    let mut cached = app.icon_font.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(face) = *cached {
        return face;
    }
    let wanted = "Segoe Fluent Icons";
    let font = create_font(wanted, 16, Weight::Regular);
    let mut name = [0u16; 64];
    // SAFETY : police créée ici, sélectionnée le temps de lire son nom puis détruite.
    let found = unsafe {
        let previous = SelectObject(dc, font.into());
        let length = GetTextFaceW(dc, Some(&mut name));
        let _restored = SelectObject(dc, previous);
        let _deleted: BOOL = DeleteObject(font.into());
        String::from_utf16_lossy(&name[..usize::try_from(length.max(1) - 1).unwrap_or(0)])
    };
    let face = if found.eq_ignore_ascii_case(wanted) {
        wanted
    } else {
        "Segoe MDL2 Assets"
    };
    *cached = Some(face);
    face
}

fn create_font(face: &str, height: i32, weight: Weight) -> HFONT {
    let face = to_wide(face);
    let weight = match weight {
        Weight::Regular => 400,
        Weight::Semibold => 600,
    };
    // SAFETY : nom de police terminé par un zéro ; hauteur négative = hauteur des caractères.
    unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            PCWSTR::from_raw(face.as_ptr()),
        )
    }
}

/// Dessine le flyout (double tampon) d'après la mise en page affichée.
fn paint(app: &App, window: HWND) {
    let mut ps = PAINTSTRUCT::default();
    // SAFETY : fenêtre valide, appelé sur WM_PAINT.
    let dc = unsafe { BeginPaint(window, &mut ps) };
    let shown = app
        .shown
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    if let Some((layout, scale)) = shown {
        let dark = !light_theme("AppsUseLightTheme");
        let size = Rect::new(0, 0, layout.width, layout.height).scaled(scale);
        let icons = icon_face(app, dc);
        // SAFETY : contexte mémoire compatible et bitmap à la taille du flyout, sélectionnés le
        // temps du dessin puis libérés ; copie finale vers la fenêtre.
        unsafe {
            let memory = CreateCompatibleDC(Some(dc));
            let bitmap = CreateCompatibleBitmap(dc, size.w, size.h);
            let previous = SelectObject(memory, bitmap.into());
            let _mode = SetBkMode(memory, TRANSPARENT);
            for item in &layout.paints {
                draw(memory, item, scale, dark, icons);
            }
            if let Err(error) = BitBlt(dc, 0, 0, size.w, size.h, Some(memory), 0, 0, SRCCOPY) {
                tracing::debug!(%error, "copie du flyout incomplète");
            }
            let _restored = SelectObject(memory, previous);
            let _bitmap: BOOL = DeleteObject(bitmap.into());
            let _memory: BOOL = DeleteDC(memory);
        }
    }
    // SAFETY : fin du WM_PAINT commencé ci-dessus.
    unsafe {
        let _ended: BOOL = EndPaint(window, &ps);
    }
}

/// Dessine un élément dans `dc` (contexte mémoire du flyout).
fn draw(dc: HDC, item: &Paint, scale: f64, dark: bool, icons: &'static str) {
    let px = |value: i32| (f64::from(value) * scale).round() as i32;
    match item {
        Paint::Fill {
            rect,
            radius,
            color,
        } => {
            let r = rect.scaled(scale);
            let colour = colorref(*color, dark);
            // SAFETY : pinceau et crayon créés, sélectionnés le temps du tracé puis détruits.
            unsafe {
                let brush = CreateSolidBrush(colour);
                if *radius == 0 {
                    let area = RECT {
                        left: r.x,
                        top: r.y,
                        right: r.x + r.w,
                        bottom: r.y + r.h,
                    };
                    let _filled = FillRect(dc, &area, brush);
                } else {
                    let pen = CreatePen(PS_SOLID, 1, colour);
                    let old_pen = SelectObject(dc, pen.into());
                    let old_brush = SelectObject(dc, brush.into());
                    let d = px(radius * 2);
                    let _round: BOOL = RoundRect(dc, r.x, r.y, r.x + r.w, r.y + r.h, d, d);
                    let _pen = SelectObject(dc, old_pen);
                    let _brush = SelectObject(dc, old_brush);
                    let _deleted: BOOL = DeleteObject(pen.into());
                }
                let _deleted: BOOL = DeleteObject(brush.into());
            }
        }
        Paint::Border {
            rect,
            radius,
            color,
        } => {
            let r = rect.scaled(scale);
            // SAFETY : crayon créé, sélectionné avec le pinceau nul le temps du tracé, détruit.
            unsafe {
                let pen = CreatePen(PS_SOLID, 1, colorref(*color, dark));
                let old_pen = SelectObject(dc, pen.into());
                let old_brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
                let d = px(radius * 2);
                let _round: BOOL = RoundRect(dc, r.x, r.y, r.x + r.w, r.y + r.h, d, d);
                let _pen = SelectObject(dc, old_pen);
                let _brush: HGDIOBJ = SelectObject(dc, old_brush);
                let _deleted: BOOL = DeleteObject(pen.into());
            }
        }
        Paint::Text {
            rect,
            text,
            size,
            weight,
            font,
            color,
            align,
        } => {
            let r = rect.scaled(scale);
            let face = match font {
                Font::Ui => "Segoe UI",
                Font::Icons => icons,
            };
            let handle = create_font(face, px(*size), *weight);
            let mut wide: Vec<u16> = text.encode_utf16().collect();
            let mut area = RECT {
                left: r.x,
                top: r.y,
                right: r.x + r.w,
                bottom: r.y + r.h,
            };
            let horizontal = match align {
                Align::Left => DT_LEFT,
                Align::Center => DT_CENTER,
                Align::Right => DT_RIGHT,
            };
            // SAFETY : police créée, sélectionnée le temps du tracé, détruite ; texte et
            // rectangle locaux.
            unsafe {
                let previous = SelectObject(dc, handle.into());
                let _color = SetTextColor(dc, colorref(*color, dark));
                let _drawn = DrawTextW(
                    dc,
                    &mut wide,
                    &mut area,
                    horizontal | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
                let _restored = SelectObject(dc, previous);
                let _deleted: BOOL = DeleteObject(handle.into());
            }
        }
    }
}

/// État reçu, en attente d'être appliqué par le fil des fenêtres.
static PENDING: Mutex<Option<MenuState>> = Mutex::new(None);

/// Lit les états sur `input` jusqu'à sa fin, puis demande l'arrêt.
fn read_states(input: impl std::io::Read) {
    let mut reader = BufReader::new(input);
    let mut line = Vec::new();
    loop {
        line.clear();
        let limit = u64::try_from(MAX_LINE + 1).unwrap_or(u64::MAX);
        match reader.by_ref().take(limit).read_until(b'\n', &mut line) {
            Ok(0) => break,
            Ok(_) if line.len() > MAX_LINE => {
                tracing::warn!("ligne d'état trop longue : arrêt");
                break;
            }
            Ok(_) => match decode_line::<MenuState>(&line) {
                Some(state) => {
                    *PENDING.lock().unwrap_or_else(PoisonError::into_inner) = Some(state);
                    post(WM_APP_STATE);
                }
                None => tracing::warn!(bytes = line.len(), "ligne d'état illisible : ignorée"),
            },
            Err(error) => {
                tracing::warn!(%error, "lecture de l'état interrompue");
                break;
            }
        }
    }
    tracing::info!("entrée fermée par le service : arrêt de l'icône");
    post(WM_APP_QUIT);
    std::thread::sleep(QUIT_GRACE);
    std::process::exit(0);
}

fn post(message: u32) {
    let Some(app) = app() else {
        return;
    };
    // SAFETY : fenêtre propriétaire valide pour la vie du processus ; PostMessageW se demande
    // depuis n'importe quel fil.
    if let Err(error) =
        unsafe { PostMessageW(Some(hwnd(&app.tray)), message, WPARAM(0), LPARAM(0)) }
    {
        tracing::warn!(%error, "message non posté à l'icône");
    }
}
