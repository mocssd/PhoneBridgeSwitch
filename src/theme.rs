use winapi::ctypes::c_void;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};
use winapi::shared::windef::{HBRUSH, HDC, HWND, RECT};
use winapi::um::wingdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen, CreateSolidBrush, DeleteDC, DeleteObject,
    RoundRect, SelectObject, SRCCOPY, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, DEFAULT_CHARSET, DEFAULT_PITCH,
    FF_DONTCARE, FW_BOLD, FW_NORMAL, OUT_DEFAULT_PRECIS, PS_SOLID,
};
use winapi::um::winuser::{FillRect, GetClientRect, InvalidateRect, IsWindow, PAINTSTRUCT, SetWindowTextW};
use crate::settings::{theme_mode, ThemeMode};
use crate::state::STATUS_KIND;
// Design tokens (explicit color / spacing / type tokens)
pub(crate) const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}

#[derive(Clone, Copy)]
pub(crate) struct Palette {
    pub(crate) page: u32,
    pub(crate) card: u32,
    pub(crate) input: u32,
    pub(crate) border: u32,
    pub(crate) primary: u32,
    pub(crate) primary_hover: u32,
    pub(crate) primary_down: u32,
    pub(crate) on_primary: u32,
    pub(crate) on_header: u32,
    pub(crate) header: u32,
    pub(crate) header_sub: u32,
    pub(crate) accent: u32,
    pub(crate) text: u32,
    pub(crate) text2: u32,
    pub(crate) muted: u32,
    pub(crate) success: u32,
    pub(crate) warn: u32,
    pub(crate) error: u32,
    pub(crate) soft: u32,
    pub(crate) soft_down: u32,
    pub(crate) disabled_primary: u32,
    pub(crate) disabled_fg: u32,
    pub(crate) disabled_bg: u32,
    pub(crate) disabled_border: u32,
    pub(crate) bar_track: u32,
    pub(crate) bar_track_border: u32,
}

const LIGHT_PALETTE: Palette = Palette {
    page: rgb(242, 246, 244),
    card: rgb(255, 255, 255),
    input: rgb(255, 255, 255),
    border: rgb(215, 226, 222),
    primary: rgb(15, 118, 110),
    primary_hover: rgb(17, 94, 89),
    primary_down: rgb(13, 78, 74),
    on_primary: rgb(255, 255, 255),
    on_header: rgb(255, 255, 255),
    header: rgb(12, 74, 70),
    header_sub: rgb(204, 251, 241),
    accent: rgb(15, 118, 110),
    text: rgb(15, 23, 42),
    text2: rgb(71, 85, 105),
    muted: rgb(100, 116, 139),
    success: rgb(15, 118, 110),
    warn: rgb(180, 83, 9),
    error: rgb(185, 28, 28),

    soft: rgb(232, 244, 241),
    soft_down: rgb(214, 235, 230),
    disabled_primary: rgb(159, 201, 195),
    disabled_fg: rgb(240, 249, 247),
    disabled_bg: rgb(248, 250, 252),
    disabled_border: rgb(203, 213, 225),
    bar_track: rgb(232, 244, 241),
    bar_track_border: rgb(148, 179, 172),
};

const DARK_PALETTE: Palette = Palette {
    page: rgb(11, 18, 32),
    card: rgb(22, 32, 51),
    input: rgb(15, 23, 42),
    border: rgb(43, 58, 79),
    primary: rgb(15, 118, 110),
    primary_hover: rgb(17, 94, 89),
    primary_down: rgb(13, 78, 74),
    on_primary: rgb(255, 255, 255),
    on_header: rgb(240, 253, 250),
    header: rgb(8, 47, 49),
    header_sub: rgb(153, 246, 228),
    accent: rgb(45, 212, 191),
    text: rgb(241, 245, 249),
    text2: rgb(203, 213, 225),
    muted: rgb(148, 163, 184),
    success: rgb(52, 211, 153),
    warn: rgb(251, 191, 36),
    error: rgb(248, 113, 113),
    soft: rgb(19, 59, 57),
    soft_down: rgb(22, 78, 75),
    disabled_primary: rgb(31, 77, 74),
    disabled_fg: rgb(148, 163, 184),
    disabled_bg: rgb(30, 41, 59),
    disabled_border: rgb(71, 85, 105),
    bar_track: rgb(30, 41, 59),
    bar_track_border: rgb(71, 85, 105),
};

pub(crate) fn palette() -> Palette {
    if theme_mode() == ThemeMode::Dark {
        DARK_PALETTE
    } else {
        LIGHT_PALETTE
    }
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(
        hwnd: winapi::shared::windef::HWND,
        dw_attribute: u32,
        pv_attribute: *const c_void,
        cb_attribute: u32,
    ) -> i32;
}

/// Match the system-drawn caption and outer border to the app's page background.
/// Windows 11 honors the color attributes; older builds fall back to the dark
/// immersive caption flag. Unsupported attributes simply fail and are ignored,
/// so the window still renders normally on every supported Windows version.
pub(crate) unsafe fn apply_window_frame_theme(hwnd: winapi::shared::windef::HWND) {
    if hwnd.is_null() || IsWindow(hwnd) == 0 {
        return;
    }
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_USE_IMMERSIVE_DARK_MODE_OLD: u32 = 19;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWA_CAPTION_COLOR: u32 = 35;
    const DWMWA_TEXT_COLOR: u32 = 36;
    let p = palette();
    let dark: i32 = if theme_mode() == ThemeMode::Dark { 1 } else { 0 };
    let size = std::mem::size_of::<u32>() as u32;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        &dark as *const i32 as *const c_void,
        size,
    );
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE_OLD,
        &dark as *const i32 as *const c_void,
        size,
    );
    let caption = p.page;
    let border = p.page;
    let text = p.text;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_CAPTION_COLOR,
        &caption as *const u32 as *const c_void,
        size,
    );
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_BORDER_COLOR,
        &border as *const u32 as *const c_void,
        size,
    );
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_TEXT_COLOR,
        &text as *const u32 as *const c_void,
        size,
    );
}

/// Disable DWM show/hide transitions for a top-level dialog. Without this,
/// closing a modal dialog (especially a self-drawn message box) can leave a
/// 100–150 ms translucent DWM fade-out ghost over the owner window even though
/// the dialog HWND is already destroyed. Call only for dialogs, not the main
/// window, so normal minimize/tray restore animations stay untouched.
pub(crate) unsafe fn disable_dwm_transitions(hwnd: winapi::shared::windef::HWND) {
    if hwnd.is_null() || IsWindow(hwnd) == 0 {
        return;
    }
    const DWMWA_TRANSITIONS_FORCEDISABLED: u32 = 3;
    let disabled: i32 = 1;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_TRANSITIONS_FORCEDISABLED,
        &disabled as *const i32 as *const c_void,
        std::mem::size_of::<i32>() as u32,
    );
}

pub(crate) struct Theme {
    pub(crate) light_page_brush: isize,
    pub(crate) light_card_brush: isize,
    pub(crate) light_header_brush: isize,
    pub(crate) light_input_brush: isize,
    pub(crate) dark_page_brush: isize,
    pub(crate) dark_card_brush: isize,
    pub(crate) dark_header_brush: isize,
    pub(crate) dark_input_brush: isize,
    pub(crate) font_title: isize,
    pub(crate) font_h1: isize,
    pub(crate) font_h2: isize,
    pub(crate) font_small: isize,
    pub(crate) font_tiny: isize,
    pub(crate) font_mono: isize,
    pub(crate) font_btn: isize,
    pub(crate) font_btn_small: isize,
    pub(crate) font_log: isize,
}
pub(crate) static THEME: OnceLock<Theme> = OnceLock::new();

pub(crate) fn theme() -> &'static Theme {
    THEME.get().expect("theme not initialized")
}

impl Theme {
    pub(crate) fn is_dark(&self) -> bool {
        theme_mode() == ThemeMode::Dark
    }
    pub(crate) fn page_brush(&self) -> isize {
        if self.is_dark() { self.dark_page_brush } else { self.light_page_brush }
    }
    pub(crate) fn card_brush(&self) -> isize {
        if self.is_dark() { self.dark_card_brush } else { self.light_card_brush }
    }
    pub(crate) fn header_brush(&self) -> isize {
        if self.is_dark() { self.dark_header_brush } else { self.light_header_brush }
    }
    pub(crate) fn input_brush(&self) -> isize {
        if self.is_dark() { self.dark_input_brush } else { self.light_input_brush }
    }
}

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) unsafe fn create_font_handle(size: i32, weight: i32, face: &str) -> isize {
    let face_w = wide(face);
    CreateFontW(
        -size,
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
        DEFAULT_PITCH | FF_DONTCARE,
        face_w.as_ptr(),
    ) as isize
}

pub(crate) unsafe fn init_theme() {
    let t = Theme {
        light_page_brush: CreateSolidBrush(LIGHT_PALETTE.page) as isize,
        light_card_brush: CreateSolidBrush(LIGHT_PALETTE.card) as isize,
        light_header_brush: CreateSolidBrush(LIGHT_PALETTE.header) as isize,
        light_input_brush: CreateSolidBrush(LIGHT_PALETTE.input) as isize,
        dark_page_brush: CreateSolidBrush(DARK_PALETTE.page) as isize,
        dark_card_brush: CreateSolidBrush(DARK_PALETTE.card) as isize,
        dark_header_brush: CreateSolidBrush(DARK_PALETTE.header) as isize,
        dark_input_brush: CreateSolidBrush(DARK_PALETTE.input) as isize,
        font_title: create_font_handle(28, FW_BOLD, "Microsoft YaHei UI"),
        font_h1: create_font_handle(20, FW_BOLD, "Microsoft YaHei UI"),
        font_h2: create_font_handle(16, FW_BOLD, "Microsoft YaHei UI"),
        font_small: create_font_handle(14, FW_NORMAL, "Microsoft YaHei UI"),
        font_tiny: create_font_handle(13, FW_NORMAL, "Microsoft YaHei UI"),
        font_mono: create_font_handle(26, FW_BOLD, "Consolas"),
        font_btn: create_font_handle(16, FW_BOLD, "Microsoft YaHei UI"),
        font_btn_small: create_font_handle(14, FW_BOLD, "Microsoft YaHei UI"),
        font_log: create_font_handle(13, FW_NORMAL, "Microsoft YaHei UI"),
    };
    let _ = THEME.set(t);
}

pub(crate) unsafe fn set_text(hwnd: isize, text: &str) {
    let w = wide(text);
    SetWindowTextW(hwnd as HWND, w.as_ptr());
    // Custom-drawn buttons store their new caption via DefWindowProc but do
    // not repaint on WM_SETTEXT; invalidate explicitly so live language
    // switches never leave the previous caption painted on screen.
    if hwnd != 0 {
        InvalidateRect(hwnd as HWND, std::ptr::null(), 0);
    }
}

// GDI objects are cached per colour instead of being created and destroyed on
// every paint. Custom controls repaint frequently (hover, focus, logs, timers);
// reusing brushes/pens removes both flicker and handle churn.
static BRUSH_CACHE: OnceLock<Mutex<HashMap<u32, isize>>> = OnceLock::new();
static PEN_CACHE: OnceLock<Mutex<HashMap<u32, isize>>> = OnceLock::new();

unsafe fn cached_brush(color: u32) -> isize {
    let cache = BRUSH_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut map) = cache.lock() {
        if let Some(handle) = map.get(&color) {
            return *handle;
        }
        let handle = CreateSolidBrush(color) as isize;
        map.insert(color, handle);
        return handle;
    }
    CreateSolidBrush(color) as isize
}

unsafe fn cached_pen(color: u32) -> isize {
    let cache = PEN_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut map) = cache.lock() {
        if let Some(handle) = map.get(&color) {
            return *handle;
        }
        let handle = CreatePen(PS_SOLID as i32, 1, color) as isize;
        map.insert(color, handle);
        return handle;
    }
    CreatePen(PS_SOLID as i32, 1, color) as isize
}

pub(crate) unsafe fn fill_rect_color(hdc: HDC, rc: &RECT, color: u32) {
    FillRect(hdc, rc, cached_brush(color) as HBRUSH);
}

pub(crate) unsafe fn fill_rounded(
    hdc: HDC,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    radius: i32,
    fill: u32,
    border: u32,
) {
    let brush = cached_brush(fill);
    let pen = cached_pen(border);
    let old_brush = SelectObject(hdc, brush as *mut c_void);
    let old_pen = SelectObject(hdc, pen as *mut c_void);
    RoundRect(hdc, left, top, right, bottom, radius, radius);
    SelectObject(hdc, old_brush);
    SelectObject(hdc, old_pen);
}

/// Paint a window into an off-screen bitmap and blit once, so the user never
/// sees a partially drawn frame or the default background erase colour.
pub(crate) unsafe fn draw_double_buffered<F: FnOnce(HDC, i32, i32)>(
    hwnd: HWND,
    ps: &PAINTSTRUCT,
    paint: F,
) {
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    if w <= 0 || h <= 0 {
        return;
    }
    let mem = CreateCompatibleDC(ps.hdc);
    if mem.is_null() {
        paint(ps.hdc, w, h);
        return;
    }
    let bmp = CreateCompatibleBitmap(ps.hdc, w, h);
    if bmp.is_null() {
        DeleteDC(mem);
        paint(ps.hdc, w, h);
        return;
    }
    let old = SelectObject(mem, bmp as *mut c_void);
    paint(mem, w, h);
    let _ = BitBlt(ps.hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old);
    DeleteObject(bmp as *mut c_void);
    DeleteDC(mem);
}

pub(crate) fn status_color() -> u32 {
    let p = palette();
    match STATUS_KIND.load(Ordering::Relaxed) {
        1 => p.success,
        2 => p.warn,
        3 => p.error,
        _ => p.text2,
    }
}
