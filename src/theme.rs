use winapi::ctypes::c_void;
use std::sync::atomic::Ordering;
use std::sync::OnceLock;
use winapi::shared::windef::{HDC, HWND};
use winapi::um::wingdi::{
    CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, RoundRect, SelectObject, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, DEFAULT_CHARSET, DEFAULT_PITCH,
    FF_DONTCARE, FW_BOLD, FW_NORMAL, OUT_DEFAULT_PRECIS, PS_SOLID,
};
use winapi::um::winuser::SetWindowTextW;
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
    let brush = CreateSolidBrush(fill);
    let pen = CreatePen(PS_SOLID as i32, 1, border);
    let old_brush = SelectObject(hdc, brush as *mut c_void);
    let old_pen = SelectObject(hdc, pen as *mut c_void);
    RoundRect(hdc, left, top, right, bottom, radius, radius);
    SelectObject(hdc, old_brush);
    SelectObject(hdc, old_pen);
    let _ = DeleteObject(brush as *mut c_void);
    let _ = DeleteObject(pen as *mut c_void);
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
