#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod backend;
mod legal;
mod settings;
mod update;

use backend::*;
use legal::{legal_text, legal_title};
use settings::{
    apply_settings, clear_password, current_settings, has_password,
    init_settings, is_en, set_password, theme_mode, tr, trs, verify_login, AppSettings, Lang, ThemeMode,
    BACKUP_KEEP_MAX, BACKUP_KEEP_MIN, LOG_KEEP_MAX, LOG_KEEP_MIN,
};

use winapi::ctypes::c_void;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command as ProcessCommand;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use winapi::shared::minwindef::{DWORD, HINSTANCE, LPARAM, LRESULT, UINT, WPARAM};
use winapi::shared::windef::{HBRUSH, HCURSOR, HDC, HFONT, HICON, HMENU, HWND, POINT, RECT};
use winapi::um::libloaderapi::GetModuleHandleW;
use winapi::um::shellapi::{
    Shell_NotifyIconW, ShellExecuteW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use winapi::um::winbase::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use winapi::um::wingdi::{
    CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, RoundRect, SelectObject, SetBkColor,
    SetBkMode, SetTextColor, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, DEFAULT_CHARSET,
    DEFAULT_PITCH, FF_DONTCARE, FW_BOLD, FW_NORMAL, OPAQUE, OUT_DEFAULT_PRECIS, PS_SOLID,
    TRANSPARENT,
};
use winapi::um::winuser::{
    AdjustWindowRectEx, AppendMenuW, BeginPaint, CloseClipboard, CreatePopupMenu,
    CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, DrawIconEx,
    DrawTextW, EmptyClipboard, EnableWindow, EndPaint, EnumChildWindows, FillRect, FindWindowW,
    GetCapture, GetClientRect, GetClassNameW, GetCursorPos, GetDlgCtrlID, GetDlgItem, GetMessageW, GetParent,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    InvalidateRect, IsWindow, IsWindowEnabled, LoadCursorW, LoadIconW, MessageBoxW, MSG,
    OpenClipboard, PAINTSTRUCT, PostMessageW, PostQuitMessage, PtInRect, RedrawWindow,
    RegisterClassExW, ReleaseCapture, SendMessageW, SetCapture, SetClipboardData, SetCursor,
    SetFocus, SetForegroundWindow, SetProcessDPIAware, SetTimer, SetWindowLongPtrW, SetWindowPos,
    SetWindowTextW, ShowWindow, TrackMouseEvent, TrackPopupMenu, TranslateMessage, UpdateWindow,
    WindowFromDC, WNDCLASSEXW, CF_UNICODETEXT, CS_HREDRAW, CS_VREDRAW, DT_CENTER, DT_NOPREFIX,
    DT_SINGLELINE, DT_VCENTER, EM_SCROLLCARET, EM_SETSEL, ES_AUTOHSCROLL, ES_AUTOVSCROLL,
    ES_MULTILINE, ES_PASSWORD, ES_READONLY, HTCLIENT, IDC_ARROW, IDC_HAND, IDI_APPLICATION,
    MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING, MB_DEFBUTTON2, MB_OK, MB_YESNO, IDYES, MF_STRING,
    RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE, RDW_UPDATENOW,
    SM_CXSCREEN, SM_CYSCREEN, SS_LEFT, SS_NOPREFIX, SS_RIGHT, SWP_NOZORDER, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SW_HIDE, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL, TME_LEAVE, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RIGHTBUTTON, TRACKMOUSEEVENT, VK_SPACE, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CLOSE,
    WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_ENABLE, WM_ERASEBKGND, WM_GETMINMAXINFO,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSELEAVE, WM_MOUSEMOVE, WM_NULL, WM_PAINT,
    WM_SETCURSOR, WM_SHOWWINDOW, WM_SIZE, WM_TIMER, WS_BORDER, WS_CAPTION, WS_CHILD,
    WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_POPUP,
    WS_SYSMENU, WS_TABSTOP, WS_THICKFRAME, WS_VISIBLE, WS_VSCROLL, SWP_NOACTIVATE, SIZE_MINIMIZED,
    MINMAXINFO,
};

const CLASS_NAME: &str = "PhoneBridgeSwitchWnd";
const PANEL_CLASS: &str = "PhoneBridgeSwitchPanel";
const BUTTON_CLASS: &str = "PhoneBridgeSwitchButton";
const PROGRESS_CLASS: &str = "PhoneBridgeSwitchProgressWnd";
const BAR_CLASS: &str = "PhoneBridgeSwitchBar";
const SETTINGS_CLASS: &str = "PhoneBridgeSwitchSettingsWnd";
const LEGAL_CLASS: &str = "PhoneBridgeSwitchLegalWnd";
const LOGIN_CLASS: &str = "PhoneBridgeSwitchLoginWnd";
const CONSENT_CLASS: &str = "PhoneBridgeSwitchConsentWnd";
const UPDATE_CLASS: &str = "PhoneBridgeSwitchUpdateWnd";
const APP_ICON_ID: usize = 1;
const TIMER_ID: usize = 1;
const WM_TRAY: UINT = WM_APP + 1;
const WM_UPDATE_RESULT: UINT = WM_APP + 2;
const EM_SETCUEBANNER: UINT = 0x1501;

// Button / action IDs
const ID_ENABLE: usize = 101;
const ID_DISABLE: usize = 102;
const ID_REFRESH: usize = 103;
const ID_OPEN_LOGS: usize = 104;
const ID_OPEN_BACKUP: usize = 105;
const ID_COPY_ADDR: usize = 106;
const ID_SETTINGS: usize = 107;
const ID_CHECK_UPDATE: usize = 108;
const ID_TRAY_SHOW: usize = 201;
const ID_TRAY_EXIT: usize = 202;
const ID_PROG_CLOSE: usize = 203;

// Settings dialog control IDs
const ID_SET_USER: usize = 400;
const ID_SET_PW: usize = 401;
const ID_SET_PW2: usize = 402;
const ID_SET_LANG_ZH: usize = 403;
const ID_SET_LANG_EN: usize = 404;
const ID_SET_THEME_LIGHT: usize = 405;
const ID_SET_THEME_DARK: usize = 406;
const ID_SET_DOC_EULA: usize = 407;
const ID_SET_DOC_PRIVACY: usize = 408;
const ID_SET_DOC_DISCLAIMER: usize = 409;
const ID_SET_DOC_THIRDPARTY: usize = 410;
const ID_SET_CLEAR_PW: usize = 411;
const ID_SET_SAVE: usize = 412;
const ID_SET_CLOSE: usize = 413;
const ID_SET_LOG_KEEP: usize = 414;
const ID_SET_BACKUP_KEEP: usize = 415;
const ID_SET_CHECK_UPDATE: usize = 417;
const ID_LEGAL_CLOSE: usize = 420;
const ID_LOGIN_USER: usize = 430;
const ID_LOGIN_PW: usize = 431;
const ID_LOGIN_UNLOCK: usize = 432;
const ID_LOGIN_EXIT: usize = 433;
const ID_CONSENT_DOC_EULA: usize = 440;
const ID_CONSENT_DOC_PRIVACY: usize = 441;
const ID_CONSENT_DOC_DISCLAIMER: usize = 442;
const ID_CONSENT_DOC_THIRDPARTY: usize = 443;
const ID_CONSENT_READ: usize = 444;
const ID_CONSENT_AGREE: usize = 445;
const ID_CONSENT_EXIT: usize = 446;
const ID_UPDATE_LATER: usize = 450;
const ID_UPDATE_GO: usize = 451;
const ID_UPDATE_REPO_LINK: usize = 452;
const ID_UPDATE_DOWNLOAD_LINK: usize = 453;

// Label IDs (used by WM_CTLCOLORSTATIC for typography/color tokens)
const ID_HDR_TITLE: usize = 300;
const ID_HDR_SUB: usize = 301;
const ID_HDR_BADGE: usize = 302;
const ID_ADDR_LABEL: usize = 310;
const ID_ADDR_VALUE: usize = 311;
const ID_ADDR_INFO: usize = 312;
const ID_ACTION_HINT: usize = 320;
const ID_CARD_TITLE: usize = 321;
const ID_STATUS_MAIN: usize = 322;
const ID_DETAIL: usize = 323;
const ID_BACKUP_LINE: usize = 324;
const ID_LOG_HINT: usize = 325;
const ID_FOOTER: usize = 326;
const ID_PROG_TITLE: usize = 340;
const ID_PROG_STEP: usize = 341;
const ID_PROG_DETAIL: usize = 342;

// Settings dialog label IDs (510..=539 are rendered on card background)
const ID_SET_TITLE: usize = 500;
const ID_SET_SUBTITLE: usize = 501;
const ID_SET_ERROR: usize = 502;
const ID_SET_ACC_TITLE: usize = 510;
const ID_SET_ACC_DESC: usize = 511;
const ID_SET_USER_LABEL: usize = 512;
const ID_SET_USER_NOTE: usize = 513;
const ID_SET_PW_LABEL: usize = 514;
const ID_SET_PW2_LABEL: usize = 515;
const ID_SET_STORE_TITLE: usize = 516;
const ID_SET_STORE_DESC: usize = 517;
const ID_SET_LOG_LABEL: usize = 518;
const ID_SET_BACKUP_LABEL: usize = 519;
const ID_SET_APP_TITLE: usize = 520;
const ID_SET_APP_LANG_LABEL: usize = 521;
const ID_SET_APP_THEME_LABEL: usize = 522;
const ID_SET_APP_NOTE: usize = 523;
const ID_SET_UPDATE_SOURCE: usize = 524;
const ID_SET_UPDATE_STATUS: usize = 525;
const ID_SET_LOG_HINT: usize = 526;
const ID_SET_BACKUP_HINT: usize = 527;
const ID_SET_LEGAL_TITLE: usize = 530;
const ID_SET_LEGAL_DESC: usize = 531;
const ID_LEGAL_TITLE: usize = 540;
const ID_LEGAL_TEXT: usize = 541;
const ID_LOGIN_TITLE: usize = 550;
const ID_LOGIN_SUB: usize = 551;
const ID_LOGIN_ERROR: usize = 552;
const ID_LOGIN_USER_LABEL: usize = 553;
const ID_LOGIN_PW_LABEL: usize = 554;
const ID_CONSENT_TITLE: usize = 560;
const ID_CONSENT_SUB: usize = 561;
const ID_CONSENT_TEXT: usize = 562;
const ID_CONSENT_HINT: usize = 563;

const ID_UPDATE_TITLE: usize = 570;
const ID_UPDATE_VERSION: usize = 571;
const ID_UPDATE_SUBTITLE: usize = 572;
const ID_UPDATE_NOTES_LABEL: usize = 573;
const ID_UPDATE_NOTES: usize = 574;
const ID_UPDATE_RISK_TITLE: usize = 575;
const ID_UPDATE_RISK_TEXT: usize = 576;
const ID_UPDATE_AUDIT_TEXT: usize = 577;
const ID_UPDATE_REPO_LABEL: usize = 578;
const ID_UPDATE_DOWNLOAD_LABEL: usize = 579;
const ID_UPDATE_SHA_LABEL: usize = 580;
const ID_UPDATE_HINT: usize = 581;

// Button visual styles
const BTN_PRIMARY: usize = 0;
const BTN_SECONDARY: usize = 1;
const BTN_GHOST: usize = 2;
const BTN_TONAL: usize = 3;
const BTN_LINK: usize = 4;

// Design tokens (explicit color / spacing / type tokens)
const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}

#[derive(Clone, Copy)]
struct Palette {
    page: u32,
    card: u32,
    input: u32,
    border: u32,
    primary: u32,
    primary_hover: u32,
    primary_down: u32,
    on_primary: u32,
    on_header: u32,
    header: u32,
    header_sub: u32,
    accent: u32,
    text: u32,
    text2: u32,
    muted: u32,
    success: u32,
    warn: u32,
    error: u32,
    soft: u32,
    soft_down: u32,
    disabled_primary: u32,
    disabled_fg: u32,
    disabled_bg: u32,
    disabled_border: u32,
    bar_track: u32,
    bar_track_border: u32,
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

fn palette() -> Palette {
    if theme_mode() == ThemeMode::Dark {
        DARK_PALETTE
    } else {
        LIGHT_PALETTE
    }
}

struct Theme {
    light_page_brush: isize,
    light_card_brush: isize,
    light_header_brush: isize,
    light_input_brush: isize,
    dark_page_brush: isize,
    dark_card_brush: isize,
    dark_header_brush: isize,
    dark_input_brush: isize,
    font_title: isize,
    font_h1: isize,
    font_h2: isize,
    font_small: isize,
    font_tiny: isize,
    font_mono: isize,
    font_btn: isize,
    font_btn_small: isize,
    font_log: isize,
}
static THEME: OnceLock<Theme> = OnceLock::new();
static RUNTIME: OnceLock<Runtime> = OnceLock::new();
static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);
static STATUS_KIND: AtomicU32 = AtomicU32::new(0);
static APP_ICON: AtomicIsize = AtomicIsize::new(0);
static SETTINGS_HWND: AtomicIsize = AtomicIsize::new(0);
static LEGAL_HWND: AtomicIsize = AtomicIsize::new(0);
static LEGAL_KIND: AtomicU32 = AtomicU32::new(1);
static LOGIN_HWND: AtomicIsize = AtomicIsize::new(0);
static CONSENT_HWND: AtomicIsize = AtomicIsize::new(0);
static CONSENT_CHECKED: AtomicBool = AtomicBool::new(false);
static DRAFT_LANG: AtomicU8 = AtomicU8::new(0);
static DRAFT_THEME: AtomicU8 = AtomicU8::new(0);
static DRAFT_CLEAR_PW: AtomicBool = AtomicBool::new(false);
static UPDATE_CHECKING: AtomicBool = AtomicBool::new(false);
static UPDATE_HWND: AtomicIsize = AtomicIsize::new(0);

fn theme() -> &'static Theme {
    THEME.get().expect("theme not initialized")
}

impl Theme {
    fn is_dark(&self) -> bool {
        theme_mode() == ThemeMode::Dark
    }
    fn page_brush(&self) -> isize {
        if self.is_dark() { self.dark_page_brush } else { self.light_page_brush }
    }
    fn card_brush(&self) -> isize {
        if self.is_dark() { self.dark_card_brush } else { self.light_card_brush }
    }
    fn header_brush(&self) -> isize {
        if self.is_dark() { self.dark_header_brush } else { self.light_header_brush }
    }
    fn input_brush(&self) -> isize {
        if self.is_dark() { self.dark_input_brush } else { self.light_input_brush }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn create_font_handle(size: i32, weight: i32, face: &str) -> isize {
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

unsafe fn init_theme() {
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

unsafe fn set_text(hwnd: isize, text: &str) {
    let w = wide(text);
    SetWindowTextW(hwnd as HWND, w.as_ptr());
}

unsafe fn fill_rounded(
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

fn status_color() -> u32 {
    let p = palette();
    match STATUS_KIND.load(Ordering::Relaxed) {
        1 => p.success,
        2 => p.warn,
        3 => p.error,
        _ => p.text2,
    }
}

// ---------------------------------------------------------------------------
// Child control helpers
// ---------------------------------------------------------------------------

unsafe fn create_label(
    parent: HWND,
    hinstance: HINSTANCE,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: usize,
    font: isize,
    extra_style: DWORD,
) -> HWND {
    let class_w = wide("STATIC");
    let text_w = wide(text);
    let hwnd = CreateWindowExW(
        0,
        class_w.as_ptr(),
        text_w.as_ptr(),
        WS_CHILD | WS_VISIBLE | SS_LEFT | SS_NOPREFIX | extra_style,
        x,
        y,
        w,
        h,
        parent,
        id as usize as HMENU,
        hinstance,
        std::ptr::null_mut(),
    );
    if !hwnd.is_null() {
        SendMessageW(hwnd, 0x0030, font as WPARAM, 1); // WM_SETFONT
    }
    hwnd
}

unsafe fn create_panel(
    parent: HWND,
    hinstance: HINSTANCE,
    style: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> HWND {
    let class_w = wide(PANEL_CLASS);
    let empty = wide("");
    // Background cards must NEVER sit above interactive controls in the child
    // Z-order, otherwise they silently swallow every mouse click (and the hit
    // test returns the panel instead of the button). WS_EX_TRANSPARENT makes
    // the card click-through; HWND_BOTTOM keeps it underneath all content.
    let hwnd = CreateWindowExW(
        0x00000020, // WS_EX_TRANSPARENT
        class_w.as_ptr(),
        empty.as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
        x,
        y,
        w,
        h,
        parent,
        std::ptr::null_mut(),
        hinstance,
        std::ptr::null_mut(),
    );
    if !hwnd.is_null() {
        SetWindowLongPtrW(hwnd, 0, style as isize);
        SetWindowPos(
            hwnd,
            1 as HWND, // HWND_BOTTOM
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
    hwnd
}

unsafe fn create_button(
    parent: HWND,
    hinstance: HINSTANCE,
    text: &str,
    style: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: usize,
) -> HWND {
    let class_w = wide(BUTTON_CLASS);
    let text_w = wide(text);
    let hwnd = CreateWindowExW(
        0,
        class_w.as_ptr(),
        text_w.as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP,
        x,
        y,
        w,
        h,
        parent,
        id as usize as HMENU,
        hinstance,
        std::ptr::null_mut(),
    );
    if !hwnd.is_null() {
        SetWindowLongPtrW(hwnd, 0, style as isize);
    }
    hwnd
}

unsafe fn create_edit(
    parent: HWND,
    hinstance: HINSTANCE,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: usize,
    font: isize,
    extra_style: DWORD,
) -> HWND {
    let class_w = wide("EDIT");
    let text_w = wide(text);
    let hwnd = CreateWindowExW(
        0,
        class_w.as_ptr(),
        text_w.as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | extra_style,
        x,
        y,
        w,
        h,
        parent,
        id as usize as HMENU,
        hinstance,
        std::ptr::null_mut(),
    );
    if !hwnd.is_null() {
        SendMessageW(hwnd, 0x0030, font as WPARAM, 1);
    }
    hwnd
}

unsafe fn set_cue_banner(edit: HWND, text: &str) {
    if edit.is_null() {
        return;
    }
    let w = wide(text);
    SendMessageW(edit, EM_SETCUEBANNER, 1, w.as_ptr() as LPARAM);
}

unsafe fn get_control_text(hwnd: isize) -> String {
    if hwnd == 0 {
        return String::new();
    }
    let len = GetWindowTextLengthW(hwnd as HWND);
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len as usize + 1];
    let n = GetWindowTextW(hwnd as HWND, buf.as_mut_ptr(), buf.len() as i32);
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

unsafe fn redraw_all(hwnd: HWND) {
    RedrawWindow(
        hwnd,
        std::ptr::null(),
        std::ptr::null_mut(),
        RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
    );
}

// ---------------------------------------------------------------------------
// Custom painted panel / button / progress window
// ---------------------------------------------------------------------------

unsafe extern "system" fn panel_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let style = GetWindowLongPtrW(hwnd, 0);
            let p = palette();
            let page_brush = theme().page_brush() as HBRUSH;
            FillRect(hdc, &rc, page_brush);
            if style == 1 {
                fill_rounded(hdc, 0, 0, rc.right, rc.bottom, 28, p.header, p.header);
                let icon = APP_ICON.load(Ordering::Relaxed) as HICON;
                if !icon.is_null() {
                    DrawIconEx(hdc, 26, 38, icon, 56, 56, 0, std::ptr::null_mut(), 3);
                }
            } else {
                fill_rounded(
                    hdc,
                    0,
                    0,
                    rc.right,
                    rc.bottom,
                    28,
                    p.card,
                    p.border,
                );
            }
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn button_text(hwnd: HWND) -> Vec<u16> {
    let len = GetWindowTextLengthW(hwnd);
    let mut buf = vec![0u16; len.max(1) as usize + 1];
    if len > 0 {
        GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    }
    buf
}

unsafe extern "system" fn button_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let style = GetWindowLongPtrW(hwnd, 0);
            let hover = GetWindowLongPtrW(hwnd, 8) != 0;
            let pressed = GetWindowLongPtrW(hwnd, 16) != 0;
            let enabled = IsWindowEnabled(hwnd) != 0;
            let p = palette();
            let (bg, fg, border) = match style {
                s if s == BTN_PRIMARY as isize => {
                    if !enabled {
                        (p.disabled_primary, p.disabled_fg, p.disabled_primary)
                    } else if pressed {
                        (p.primary_down, p.on_primary, p.primary_down)
                    } else if hover {
                        (p.primary_hover, p.on_primary, p.primary_hover)
                    } else {
                        (p.primary, p.on_primary, p.primary)
                    }
                }
                s if s == BTN_SECONDARY as isize => {
                    if !enabled {
                        (p.disabled_bg, p.muted, p.disabled_border)
                    } else if pressed {
                        (p.soft_down, p.accent, p.accent)
                    } else if hover {
                        (p.soft, p.accent, p.accent)
                    } else {
                        (p.card, p.accent, p.accent)
                    }
                }
                s if s == BTN_TONAL as isize => {
                    if !enabled {
                        (p.disabled_bg, p.muted, p.disabled_border)
                    } else if pressed {
                        (p.soft_down, p.accent, p.soft_down)
                    } else if hover {
                        (p.soft_down, p.accent, p.soft_down)
                    } else {
                        (p.soft, p.accent, p.soft)
                    }
                }
                s if s == BTN_LINK as isize => {
                    if !enabled {
                        (p.card, p.muted, p.card)
                    } else if pressed {
                        (p.soft_down, p.primary_down, p.soft_down)
                    } else if hover {
                        (p.soft, p.primary_hover, p.soft)
                    } else {
                        (p.card, p.accent, p.card)
                    }
                }
                _ => {
                    if !enabled {
                        (p.page, p.muted, p.page)
                    } else if pressed {
                        (p.soft_down, p.accent, p.soft_down)
                    } else if hover {
                        (p.soft, p.accent, p.soft)
                    } else {
                        (p.page, p.text2, p.page)
                    }
                }
            };

            let id = GetDlgCtrlID(hwnd) as usize;
            let on_page = matches!(
                id,
                ID_ENABLE
                    | ID_DISABLE
                    | ID_REFRESH
                    | ID_SETTINGS
                    | ID_SET_SAVE
                    | ID_SET_CLOSE
                    | ID_LEGAL_CLOSE
                    | ID_LOGIN_UNLOCK
                    | ID_LOGIN_EXIT
                    | ID_CONSENT_DOC_EULA
                    | ID_CONSENT_DOC_PRIVACY
                    | ID_CONSENT_DOC_DISCLAIMER
                    | ID_CONSENT_DOC_THIRDPARTY
                    | ID_CONSENT_READ
                    | ID_CONSENT_AGREE
                    | ID_CONSENT_EXIT
                    | ID_UPDATE_LATER
                    | ID_UPDATE_GO
            );
            // Erase the square window behind the rounded button with its parent
            // surface colour so the corners never leak a bright default-white
            // patch (visible in dark mode / on coloured cards).
            let surface = if on_page {
                theme().page_brush()
            } else {
                theme().card_brush()
            };
            FillRect(hdc, &rc, surface as HBRUSH);

            fill_rounded(hdc, 0, 0, rc.right, rc.bottom, 20, bg, border);
            let text = button_text(hwnd);
            let font = if style == BTN_LINK as isize {
                theme().font_log as HFONT
            } else if rc.bottom <= 36 {
                theme().font_btn_small as HFONT
            } else {
                theme().font_btn as HFONT
            };
            let old_font = SelectObject(hdc, font as *mut c_void);
            SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(hdc, fg);
            DrawTextW(
                hdc,
                text.as_ptr(),
                -1,
                &mut rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(hdc, old_font);
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_MOUSEMOVE => {
            if GetWindowLongPtrW(hwnd, 8) == 0 {
                SetWindowLongPtrW(hwnd, 8, 1);
                InvalidateRect(hwnd, std::ptr::null(), 0);
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as DWORD,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tme);
            }
            0
        }
        WM_MOUSELEAVE => {
            SetWindowLongPtrW(hwnd, 8, 0);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_LBUTTONDOWN => {
            if IsWindowEnabled(hwnd) != 0 {
                SetFocus(hwnd);
                SetWindowLongPtrW(hwnd, 16, 1);
                SetCapture(hwnd);
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_LBUTTONUP => {
            if GetWindowLongPtrW(hwnd, 16) != 0 {
                SetWindowLongPtrW(hwnd, 16, 0);
                let was_captured = GetCapture() == hwnd;
                if was_captured {
                    ReleaseCapture();
                }
                let x = (lparam & 0xffff) as i16 as i32;
                let y = ((lparam >> 16) & 0xffff) as i16 as i32;
                let mut client_rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut client_rc);
                let pt = POINT { x, y };
                if was_captured && PtInRect(&client_rc, pt) != 0 && IsWindowEnabled(hwnd) != 0 {
                    let id = GetDlgCtrlID(hwnd) as WPARAM;
                    SendMessageW(GetParent(hwnd), WM_COMMAND, id, hwnd as LPARAM);
                }
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_CAPTURECHANGED => {
            SetWindowLongPtrW(hwnd, 16, 0);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_ENABLE => {
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_KEYDOWN => {
            if wparam == VK_SPACE as WPARAM && IsWindowEnabled(hwnd) != 0 {
                let id = GetDlgCtrlID(hwnd) as WPARAM;
                SendMessageW(GetParent(hwnd), WM_COMMAND, id, hwnd as LPARAM);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_SETCURSOR => {
            if (lparam as UINT & 0xffff) == HTCLIENT as UINT {
                let hand = LoadCursorW(std::ptr::null_mut(), IDC_HAND);
                if !hand.is_null() {
                    SetCursor(hand);
                    return 1;
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

struct ProgressHandles {
    hwnd: isize,
    title: isize,
    step: isize,
    detail: isize,
    bar: isize,
    close: isize,
}

fn progress_allowed_close() -> bool {
    RUNTIME
        .get()
        .and_then(|rt| {
            rt.shared
                .lock()
                .ok()
                .map(|s| s.progress.as_ref().map(|p| p.done).unwrap_or(true))
        })
        .unwrap_or(true)
}

fn progress_is_error() -> bool {
    RUNTIME
        .get()
        .and_then(|rt| {
            rt.shared
                .lock()
                .ok()
                .and_then(|s| s.progress.as_ref().map(|p| p.error))
        })
        .unwrap_or(false)
}

unsafe fn set_progress_bar(hwnd: HWND, percent: u8) {
    let p = percent.min(100);
    SetWindowLongPtrW(hwnd, 0, p as isize);
    InvalidateRect(hwnd, std::ptr::null(), 0);
}

unsafe extern "system" fn progress_bar_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let p = palette();
            fill_rounded(
                hdc,
                0,
                0,
                rc.right,
                rc.bottom,
                rc.bottom,
                p.bar_track,
                p.bar_track_border,
            );
            let percent = GetWindowLongPtrW(hwnd, 0).clamp(0, 100) as i32;
            if percent > 0 && rc.right > 8 && rc.bottom > 4 {
                let inner_w = ((rc.right - 4) * percent / 100).max(3);
                fill_rounded(
                    hdc,
                    2,
                    2,
                    2 + inner_w,
                    rc.bottom - 2,
                    (rc.bottom - 4).max(1),
                    p.accent,
                    p.accent,
                );
            }
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn progress_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let p = palette();
            FillRect(hdc, &rc, theme().card_brush() as HBRUSH);
            // Thin brand accent strip at the top of the dialog.
            fill_rounded(hdc, 0, 0, rc.right, 7, 0, p.accent, p.accent);
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let ctl = WindowFromDC(hdc);
            let id = if ctl.is_null() { 0 } else { GetDlgCtrlID(ctl) as usize };
            let p = palette();
            SetBkMode(hdc, OPAQUE as i32);
            SetBkColor(hdc, p.card);
            let color = match id {
                ID_PROG_TITLE => p.text,
                ID_PROG_STEP => {
                    if progress_is_error() {
                        p.error
                    } else {
                        p.accent
                    }
                }
                ID_PROG_DETAIL => p.text2,
                _ => p.text,
            };
            SetTextColor(hdc, color);
            theme().card_brush() as LRESULT
        }
        WM_COMMAND => {
            let id = (wparam & 0xffff) as usize;
            if id == ID_PROG_CLOSE && progress_allowed_close() {
                if let Some(rt) = RUNTIME.get() {
                    dismiss_progress(rt);
                }
            }
            0
        }
        WM_CLOSE => {
            if progress_allowed_close() {
                if let Some(rt) = RUNTIME.get() {
                    dismiss_progress(rt);
                }
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ---------------------------------------------------------------------------
// Runtime + UI synchronisation
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Default)]
struct Controls {
    panel_header: isize,
    panel_addr: isize,
    panel_status: isize,
    panel_log: isize,
    hdr_title: isize,
    hdr_sub: isize,
    header_badge: isize,
    addr_label: isize,
    addr_value: isize,
    addr_info: isize,
    btn_copy: isize,
    btn_enable: isize,
    btn_disable: isize,
    btn_refresh: isize,
    btn_settings: isize,
    action_hint: isize,
    status_title: isize,
    btn_logs: isize,
    btn_backup: isize,
    btn_update: isize,
    status_main: isize,
    detail: isize,
    backup_line: isize,
    log_title: isize,
    log_hint: isize,
    edit_log: isize,
    footer: isize,
}

unsafe fn move_child(h: isize, x: i32, y: i32, w: i32, hgt: i32) {
    if h != 0 {
        SetWindowPos(
            h as HWND,
            std::ptr::null_mut(),
            x,
            y,
            w.max(1),
            hgt.max(1),
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

// Responsive layout for the main window: cards stretch with the window width,
// the log box takes the remaining vertical space. Base design canvas is
// 900 x 744 client pixels; the window can be freely resized/maximized above
// the minimum track size enforced in WM_GETMINMAXINFO.
unsafe fn layout_main_controls(hwnd: HWND, c: &Controls) {
    if c.panel_header == 0 {
        return;
    }
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let w = rc.right.max(600);
    let h = rc.bottom.max(480);
    let card_x = 24;
    let card_w = (w - 48).max(400);
    let right_edge = card_x + card_w; // W - 24

    // Cards
    move_child(c.panel_header, card_x, 20, card_w, 132);
    move_child(c.panel_addr, card_x, 164, card_w, 104);
    move_child(c.panel_status, card_x, 346, card_w, 162);
    let log_top = 522;
    let log_bottom = h - 32;
    let log_h = (log_bottom - log_top).max(96);
    move_child(c.panel_log, card_x, log_top, card_w, log_h);

    // Header
    move_child(c.hdr_title, 112, 30, (card_w - 112 - 240).max(240), 40);
    move_child(c.hdr_sub, 114, 74, (card_w - 114 - 240).max(240), 24);
    move_child(c.header_badge, right_edge - 236, 48, 212, 30);

    // Address card
    move_child(c.addr_label, 44, 176, 340, 20);
    move_child(c.addr_value, 44, 198, 340, 42);
    let copy_x = right_edge - 20 - 96;
    move_child(c.btn_copy, copy_x, 206, 96, 34);
    move_child(c.addr_info, 402, 190, (copy_x - 402 - 12).max(180), 52);

    // Action row (fixed-width buttons on the left, hint stretches right)
    move_child(c.btn_enable, 24, 282, 196, 48);
    move_child(c.btn_disable, 232, 282, 186, 48);
    move_child(c.btn_refresh, 430, 282, 104, 48);
    move_child(c.btn_settings, 546, 282, 96, 48);
    move_child(c.action_hint, 654, 296, (right_edge - 654).max(80), 20);

    // Status card
    move_child(c.status_title, 44, 358, 200, 22);
    let backup_btn_x = right_edge - 20 - 92;
    let logs_btn_x = backup_btn_x - 8 - 92;
    let update_btn_x = logs_btn_x - 8 - 106;
    move_child(c.btn_logs, logs_btn_x, 352, 92, 30);
    move_child(c.btn_backup, backup_btn_x, 352, 92, 30);
    move_child(c.btn_update, update_btn_x, 352, 106, 30);
    move_child(c.status_main, 44, 382, (card_w - 40).max(200), 32);
    move_child(c.detail, 44, 416, (card_w - 40).max(200), 50);
    move_child(c.backup_line, 44, 470, (card_w - 40).max(200), 22);

    // Log card
    move_child(c.log_title, 44, 534, 200, 22);
    move_child(c.log_hint, right_edge - 20 - 396, 536, 396, 20);
    let edit_h = (log_top + log_h - 14 - 562).max(40);
    move_child(c.edit_log, 44, 562, (card_w - 40).max(200), edit_h);

    // Footer
    move_child(c.footer, 24, (h - 28).max(log_bottom + 4), w - 48, 20);
}

struct Runtime {
    tx: Mutex<Sender<WorkerCommand>>,
    shared: Arc<Mutex<UiSnapshot>>,
    main_hwnd: isize,
    controls: Mutex<Controls>,
    worker: Mutex<Option<JoinHandle<()>>>,
    last_log_version: AtomicU64,
    progress_hwnd: AtomicIsize,
    progress: Mutex<Option<ProgressHandles>>,
    progress_done_at: Mutex<Option<Instant>>,
    close_balloon_shown: AtomicBool,
}

fn badge_text(snap: &UiSnapshot) -> &'static str {
    if snap.busy {
        trs("● 处理中…", "● Working…")
    } else if snap.enabled {
        trs("● 运行中", "● Running")
    } else {
        trs("● 待命", "● Standby")
    }
}

unsafe fn dismiss_progress(rt: &Runtime) {
    if let Ok(mut s) = rt.shared.lock() {
        s.progress = None;
    }
    let ph = rt.progress_hwnd.swap(0, Ordering::SeqCst);
    if let Ok(mut p) = rt.progress.lock() {
        *p = None;
    }
    if let Ok(mut d) = rt.progress_done_at.lock() {
        *d = None;
    }
    if ph != 0 {
        DestroyWindow(ph as HWND);
    }
    let main = rt.main_hwnd as HWND;
    EnableWindow(main, 1);
    SetForegroundWindow(main);
}

unsafe fn create_progress_window(owner: HWND, hinstance: HINSTANCE, p: &ProgressUi) -> Option<ProgressHandles> {
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 640,
        bottom: 312,
    };
    AdjustWindowRectEx(&mut rc, style, 0, 0);
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    let mut wr: RECT = std::mem::zeroed();
    GetWindowRect(owner, &mut wr);
    let x = wr.left + ((wr.right - wr.left) - w) / 2;
    let y = wr.top + ((wr.bottom - wr.top) - h) / 2;

    let default_title = tr("正在开启代理", "Starting proxy");
    let class_w = wide(PROGRESS_CLASS);
    let title_w = wide(if p.title.is_empty() { default_title.as_str() } else { &p.title });
    let hwnd = CreateWindowExW(
        0,
        class_w.as_ptr(),
        title_w.as_ptr(),
        style | WS_VISIBLE,
        x,
        y,
        w,
        h,
        owner,
        std::ptr::null_mut(),
        hinstance,
        std::ptr::null_mut(),
    );
    if hwnd.is_null() {
        return None;
    }

    let title = create_label(hwnd, hinstance, &p.title, 32, 24, 576, 34, ID_PROG_TITLE, theme().font_h1, 0);
    let step = create_label(hwnd, hinstance, &p.step, 32, 62, 576, 30, ID_PROG_STEP, theme().font_h2, 0);
    let detail = create_label(hwnd, hinstance, &p.detail, 32, 100, 576, 90, ID_PROG_DETAIL, theme().font_small, 0);

    let bar_class = wide(BAR_CLASS);
    let empty = wide("");
    let bar = CreateWindowExW(
        0,
        bar_class.as_ptr(),
        empty.as_ptr(),
        WS_CHILD | WS_VISIBLE,
        32,
        204,
        576,
        18,
        hwnd,
        std::ptr::null_mut(),
        hinstance,
        std::ptr::null_mut(),
    );
    if !bar.is_null() {
        set_progress_bar(bar, p.percent);
    }

    let close = create_button(hwnd, hinstance, trs("关闭", "Close"), BTN_PRIMARY, 512, 244, 96, 36, ID_PROG_CLOSE);
    if !close.is_null() {
        ShowWindow(close, if p.done { SW_SHOW } else { SW_HIDE });
    }

    SetForegroundWindow(hwnd);
    SetWindowPos(
        hwnd,
        std::ptr::null_mut(),
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
    );

    Some(ProgressHandles {
        hwnd: hwnd as isize,
        title: title as isize,
        step: step as isize,
        detail: detail as isize,
        bar: bar as isize,
        close: close as isize,
    })
}

unsafe fn sync_progress_ui(rt: &Runtime, progress: Option<&ProgressUi>, hinstance: HINSTANCE) {
    match progress {
        Some(p) => {
            if rt.progress_hwnd.load(Ordering::SeqCst) == 0 {
                if let Some(handles) = create_progress_window(rt.main_hwnd as HWND, hinstance, p) {
                    rt.progress_hwnd.store(handles.hwnd, Ordering::SeqCst);
                    if let Ok(mut slot) = rt.progress.lock() {
                        *slot = Some(handles);
                    }
                    if let Ok(mut done) = rt.progress_done_at.lock() {
                        *done = None;
                    }
                    EnableWindow(rt.main_hwnd as HWND, 0);
                } else {
                    return;
                }
            }
            let handles = match rt.progress.lock() {
                Ok(guard) => guard
                    .as_ref()
                    .map(|h| (h.hwnd as HWND, h.title, h.step, h.detail, h.bar, h.close)),
                Err(_) => None,
            };
            if let Some((phwnd, htitle, hstep, hdetail, hbar, hclose)) = handles {
                set_text(htitle, &p.title);
                let default_title = tr("正在开启代理", "Starting proxy");
                let cap = wide(if p.title.is_empty() { default_title.as_str() } else { &p.title });
                SetWindowTextW(phwnd, cap.as_ptr());
                set_text(hstep, &p.step);
                set_text(hdetail, &p.detail);
                if hbar != 0 {
                    set_progress_bar(hbar as HWND, p.percent);
                }
                if hclose != 0 {
                    ShowWindow(hclose as HWND, if p.done { SW_SHOW } else { SW_HIDE });
                }
                InvalidateRect(hstep as HWND, std::ptr::null(), 1);
                if p.done && !p.error {
                    let mut done_at = match rt.progress_done_at.lock() {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                    let started = *done_at.get_or_insert_with(Instant::now);
                    if started.elapsed() >= Duration::from_millis(1300) {
                        drop(done_at);
                        dismiss_progress(rt);
                    }
                }
            }
        }
        None => {
            if rt.progress_hwnd.load(Ordering::SeqCst) != 0 {
                dismiss_progress(rt);
            }
        }
    }
}

unsafe fn update_ui(rt: &Runtime, hinstance: HINSTANCE) {
    let controls = match rt.controls.lock() {
        Ok(c) => *c,
        Err(_) => return,
    };
    let snap = match rt.shared.lock() {
        Ok(s) => s.clone(),
        Err(_) => return,
    };
    set_text(controls.header_badge, badge_text(&snap));
    STATUS_KIND.store(snap.status_kind as u32, Ordering::Relaxed);
    set_text(controls.status_main, &snap.status_main);
    set_text(controls.detail, &snap.detail);
    let backup_text = if snap.backup_path.is_empty() {
        tr(
            "最近备份：尚未创建（开启代理时会自动备份系统代理、hosts 与网络配置）",
            "Latest backup: none yet (enabling the proxy backs up system proxy, hosts and network config)",
        )
    } else if is_en() {
        format!("Latest backup: {}", snap.backup_path)
    } else {
        format!("最近备份：{}", snap.backup_path)
    };
    set_text(controls.backup_line, &backup_text);
    InvalidateRect(controls.status_main as HWND, std::ptr::null(), 1);
    InvalidateRect(controls.header_badge as HWND, std::ptr::null(), 1);

    let can_enable = !snap.enabled && !snap.busy && !snap.adb_unavailable;
    EnableWindow(controls.btn_enable as HWND, if can_enable { 1 } else { 0 });
    EnableWindow(controls.btn_disable as HWND, if !snap.busy { 1 } else { 0 });
    EnableWindow(controls.btn_refresh as HWND, if !snap.busy { 1 } else { 0 });
    EnableWindow(
        controls.btn_update as HWND,
        if UPDATE_CHECKING.load(Ordering::SeqCst) { 0 } else { 1 },
    );

    let last = rt.last_log_version.load(Ordering::Relaxed);
    if last != snap.log_version {
        rt.last_log_version.store(snap.log_version, Ordering::Relaxed);
        // Win32 multiline EDIT controls need CRLF to render line breaks.
        let log_text = snap.log.replace("\r\n", "\n").replace('\n', "\r\n");
        set_text(controls.edit_log, &log_text);
        let len = GetWindowTextLengthW(controls.edit_log as HWND);
        SendMessageW(
            controls.edit_log as HWND,
            EM_SETSEL as UINT,
            len as WPARAM,
            len as LPARAM,
        );
        SendMessageW(
            controls.edit_log as HWND,
            EM_SCROLLCARET as UINT,
            0,
            0,
        );
    }

    sync_progress_ui(rt, snap.progress.as_ref(), hinstance);
}

// ---------------------------------------------------------------------------
// Tray icon + folders + clipboard
// ---------------------------------------------------------------------------

fn copy_to_buf<const N: usize>(text: &str, buf: &mut [u16; N]) {
    for x in buf.iter_mut() {
        *x = 0;
    }
    for (dst, ch) in buf.iter_mut().take(N.saturating_sub(1)).zip(text.encode_utf16()) {
        *dst = ch;
    }
}

unsafe fn base_nid(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as DWORD;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid
}

unsafe fn tray_tip_text() -> &'static str {
    trs(
        "PhoneBridgeSwitch · 手机桥接转发开关",
        "PhoneBridgeSwitch · Phone bridge switch",
    )
}

unsafe fn add_tray_icon(hwnd: HWND) -> bool {
    let icon = APP_ICON.load(Ordering::SeqCst) as HICON;
    let mut nid = base_nid(hwnd);
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = if icon.is_null() {
        LoadIconW(std::ptr::null_mut(), IDI_APPLICATION)
    } else {
        icon
    };
    let mut tip_buf = [0u16; 128];
    copy_to_buf(tray_tip_text(), &mut tip_buf);
    nid.szTip = tip_buf;
    Shell_NotifyIconW(NIM_ADD, &mut nid) != 0
}

unsafe fn update_tray_tip(hwnd: HWND) {
    let mut nid = base_nid(hwnd);
    nid.uFlags = NIF_TIP;
    copy_to_buf(tray_tip_text(), &mut nid.szTip);
    Shell_NotifyIconW(NIM_MODIFY, &mut nid);
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let mut nid = base_nid(hwnd);
    Shell_NotifyIconW(NIM_DELETE, &mut nid);
}

unsafe fn show_tray_balloon(hwnd: HWND, title: &str, text: &str) {
    let mut nid = base_nid(hwnd);
    nid.uFlags = NIF_INFO;
    nid.dwInfoFlags = NIIF_INFO;
    copy_to_buf(title, &mut nid.szInfoTitle);
    copy_to_buf(text, &mut nid.szInfo);
    Shell_NotifyIconW(NIM_MODIFY, &mut nid);
}

unsafe fn show_main_window(hwnd: HWND) {
    ShowWindow(hwnd, SW_SHOW);
    ShowWindow(hwnd, SW_RESTORE);
    SetWindowPos(
        hwnd,
        std::ptr::null_mut(),
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_SHOWWINDOW,
    );
    SetForegroundWindow(hwnd);
    redraw_all(hwnd);
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let show = wide(trs("显示主窗口", "Show window"));
    let exit = wide(trs("退出并恢复代理", "Exit and restore proxy"));
    AppendMenuW(menu, MF_STRING, ID_TRAY_SHOW as usize, show.as_ptr());
    AppendMenuW(menu, MF_STRING, ID_TRAY_EXIT as usize, exit.as_ptr());
    SetForegroundWindow(hwnd);
    TrackPopupMenu(
        menu,
        TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_LEFTALIGN,
        pt.x,
        pt.y,
        0,
        hwnd,
        std::ptr::null_mut(),
    );
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(menu);
}

unsafe fn hide_to_tray(hwnd: HWND) {
    if SHUTTING_DOWN.load(Ordering::SeqCst) {
        DestroyWindow(hwnd);
        return;
    }
    ShowWindow(hwnd, SW_HIDE);
    if let Some(rt) = RUNTIME.get() {
        push_log_level(
            &rt.shared,
            "INFO",
            &tr(
                "窗口已隐藏到系统托盘，代理保持后台运行；退出请右键托盘图标选择“退出并恢复代理”。",
                "Window hidden to the system tray; the proxy keeps running. To exit, right-click the tray icon and choose “Exit and restore proxy”.",
            ),
        );
        if !rt.close_balloon_shown.swap(true, Ordering::SeqCst) {
            let title = tr("PhoneBridgeSwitch 仍在后台运行", "PhoneBridgeSwitch is still running");
            let body = tr(
                "代理保持开启。右键托盘图标选择“退出并恢复代理”可完全退出。",
                "The proxy stays on. Right-click the tray icon and choose “Exit and restore proxy” to quit completely.",
            );
            show_tray_balloon(hwnd, &title, &body);
        }
    }
}

unsafe fn request_exit(hwnd: HWND) {
    if SHUTTING_DOWN.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(rt) = RUNTIME.get() {
        let ph = rt.progress_hwnd.swap(0, Ordering::SeqCst);
        if ph != 0 {
            DestroyWindow(ph as HWND);
        }
        if let Ok(mut p) = rt.progress.lock() {
            *p = None;
        }
        if let Ok(mut s) = rt.shared.lock() {
            s.progress = None;
        }
        if let Ok(tx) = rt.tx.lock() {
            let _ = tx.send(WorkerCommand::Shutdown);
        }
        if let Ok(mut guard) = rt.worker.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
        remove_tray_icon(hwnd);
    }
    DestroyWindow(hwnd);
}

unsafe fn open_in_explorer(hwnd: HWND, target: &Path, select_file: bool) {
    let arg = if select_file {
        format!("/select,\"{}\"", target.display())
    } else {
        format!("/n,\"{}\"", target.display())
    };
    match ProcessCommand::new("explorer.exe").raw_arg(arg.as_str()).spawn() {
        Ok(_) => {
            file_log("INFO", &format!("已请求资源管理器打开: {} ({})", target.display(), arg));
        }
        Err(e) => {
            file_log("ERROR", &format!("打开资源管理器失败: {} ({})", target.display(), e));
            let title = tr("无法打开位置", "Unable to open location");
            let msg = format!(
                "{}：{}\n{}",
                tr("无法调用 Windows 资源管理器打开", "Failed to open with Windows Explorer"),
                target.display(),
                e
            );
            let title_w = wide(&title);
            let msg_w = wide(&msg);
            MessageBoxW(hwnd, msg_w.as_ptr(), title_w.as_ptr(), MB_OK | MB_ICONERROR);
        }
    }
}

unsafe fn open_logs_location(hwnd: HWND) {
    let dir = logs_dir();
    let _ = std::fs::create_dir_all(&dir);
    // Opening the logs folder via `explorer.exe /n,"<dir>"` is reliable on
    // systems where ShellExecute/`/select` silently reuses a hidden Explorer
    // window and shows nothing to the user.
    open_in_explorer(hwnd, &dir, false);
}

struct UpdateThreadResult {
    result: Result<update::UpdateCheck, String>,
}

unsafe fn open_external_url(url: &str) -> Result<(), String> {
    let lower = url.trim().to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(tr(
            "链接不是有效的 http/https 地址",
            "Link is not a valid http/https address",
        ));
    }
    let op = wide("open");
    let target = wide(url.trim());
    let r = ShellExecuteW(
        std::ptr::null_mut(),
        op.as_ptr(),
        target.as_ptr(),
        std::ptr::null(),
        std::ptr::null(),
        SW_SHOWNORMAL,
    );
    if r as isize > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecuteW = {}", r as isize))
    }
}

struct UpdateNoticeText {
    window_title: String,
    heading: String,
    version_line: String,
    subtitle: String,
    notes_label: String,
    notes_body: String,
    risk_title: String,
    risk_body: String,
    audit_body: String,
    repo_label: String,
    repo_url: String,
    download_label: String,
    download_url: String,
    sha_line: String,
    hint: String,
    later_button: String,
    confirm_button: String,
}

fn build_update_notice(info: &update::UpdateCheck) -> UpdateNoticeText {
    let notes = info.notes.trim();
    let notes_body = if notes.is_empty() {
        tr(
            "维护者未填写更新说明，请前往 GitHub 仓库查看发布说明。",
            "The maintainer did not provide release notes; check the GitHub repository for details.",
        )
    } else {
        notes.to_string()
    };
    let download_url = if info.url.trim().is_empty() {
        update::RELEASES_URL.to_string()
    } else {
        info.url.trim().to_string()
    };
    let sha = info.sha256.trim();
    let sha_line = if sha.is_empty() {
        tr(
            "SHA-256：更新清单未提供",
            "SHA-256: not provided in the update manifest",
        )
    } else {
        format!("SHA-256：{}", sha)
    };
    UpdateNoticeText {
        window_title: tr(
            "发现新版本 · PhoneBridgeSwitch",
            "Update available · PhoneBridgeSwitch",
        ),
        heading: tr("发现新版本", "Update available"),
        version_line: tr(
            &format!("最新版本：{}　·　当前版本：{}", info.latest, info.current),
            &format!("Latest version: {}　·　Current version: {}", info.latest, info.current),
        ),
        subtitle: tr(
            "仅作提醒，不会自动下载、替换或安装；是否前往 GitHub 由您确认。",
            "Notification only: nothing is downloaded or installed automatically. Opening GitHub is your choice.",
        ),
        notes_label: tr("更新内容", "Release notes"),
        notes_body,
        risk_title: tr("更新前请自行判断", "Assess the risks before updating"),
        risk_body: tr(
            "该工具涉及网络配置、系统代理、ADB 转发等敏感操作，不同版本的行为和兼容性可能发生变化。请在更新前自行判断并评估风险。\n因使用新版本、更新过程或相关操作产生的直接、间接、附带、特殊或后果性损失，作者不承担相应责任；适用法律强制规定不得排除或限制的责任除外。",
            "This tool performs sensitive operations such as network configuration, system proxy and ADB forwarding, and behavior or compatibility may change between versions. Please assess the risks before updating.\nTo the maximum extent permitted by applicable law, the author is not liable for direct, indirect, incidental, special or consequential losses arising from using a new version or the update process; liability that cannot be excluded or limited under mandatory law remains unaffected.",
        ),
        audit_body: tr(
            "更新前请自行从 GitHub 拉取源码并审计，或让 AI 助手代为审计；审计完成后可自行构建。\n如想节省时间，也可以直接下载作者已构建并签名的版本。",
            "Before updating, pull and audit the source from GitHub yourself, or ask an AI assistant to audit it for you; you can build it after auditing.\nIf you want to save time, you can also download the version prebuilt and signed by the author.",
        ),
        repo_label: tr("GitHub 仓库链接：", "GitHub repository:"),
        repo_url: update::REPO_URL.to_string(),
        download_label: tr("新版本链接：", "New version link:"),
        download_url,
        sha_line,
        hint: tr(
            "点击链接只会用默认浏览器打开 GitHub，不会在本软件内下载或运行任何文件。",
            "Links open GitHub in your default browser only; this app never downloads or runs any file.",
        ),
        later_button: tr("暂不更新", "Not now"),
        confirm_button: tr("确认并前往 GitHub", "Confirm and open GitHub"),
    }
}

fn to_crlf(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}

unsafe fn open_update_url(url: &str) -> Result<(), String> {
    let url = url.trim();
    if !update::is_allowed_update_link(url) {
        return Err(tr(
            "该链接不在项目 GitHub 仓库允许范围内，已阻止打开。",
            "This link is outside the project's GitHub repository and was blocked.",
        ));
    }
    open_external_url(url)?;
    if let Some(rt) = RUNTIME.get() {
        let msg = tr(
            &format!("已在默认浏览器打开更新链接：{}", url),
            &format!("Opened update link in the default browser: {}", url),
        );
        push_log_level(&rt.shared, "INFO", &msg);
    }
    Ok(())
}

unsafe fn show_update_open_error(owner: HWND, err: &str) {
    let summary = tr(
        &format!("无法打开更新链接: {}", err),
        &format!("Failed to open the update link: {}", err),
    );
    if let Some(rt) = RUNTIME.get() {
        push_log_level(&rt.shared, "ERROR", &summary);
    }
    let title = wide(trs("无法打开链接", "Unable to open link"));
    let msg = wide(&summary);
    MessageBoxW(owner, msg.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR);
}

/// Show the built-in update notice. It never downloads or installs anything:
/// links only open GitHub in the default browser after an explicit click or
/// after the user confirms with the primary action.
unsafe fn show_update_notice(owner: HWND, info: &update::UpdateCheck) {
    let existing = UPDATE_HWND.load(Ordering::SeqCst);
    if existing != 0 && IsWindow(existing as HWND) != 0 {
        DestroyWindow(existing as HWND);
    }
    let hinstance = GetModuleHandleW(std::ptr::null()) as HINSTANCE;
    let notice = build_update_notice(info);
    let hwnd = create_dialog_window(
        UPDATE_CLASS,
        &notice.window_title,
        760,
        722,
        owner,
        hinstance,
        true,
    );
    if hwnd.is_null() {
        let summary = tr(
            "创建更新提醒窗口失败，未执行任何更新操作。",
            "Failed to create the update notice window; no update action was taken.",
        );
        if let Some(rt) = RUNTIME.get() {
            push_log_level(&rt.shared, "ERROR", &summary);
        }
        let title = wide(trs("发现新版本", "Update available"));
        let msg = wide(&format!(
            "{}\n\n{} {}",
            summary,
            tr("GitHub 仓库：", "GitHub repository:"),
            update::REPO_URL
        ));
        MessageBoxW(owner, msg.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING);
        return;
    }
    UPDATE_HWND.store(hwnd as isize, Ordering::SeqCst);

    // Header (page background)
    create_label(
        hwnd,
        hinstance,
        &notice.heading,
        32,
        20,
        696,
        38,
        ID_UPDATE_TITLE,
        theme().font_title,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        &notice.version_line,
        32,
        60,
        696,
        24,
        ID_UPDATE_VERSION,
        theme().font_h2,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        &notice.subtitle,
        32,
        88,
        696,
        20,
        ID_UPDATE_SUBTITLE,
        theme().font_tiny,
        0,
    );

    // Content card
    create_panel(hwnd, hinstance, 0, 24, 114, 712, 518);
    create_label(
        hwnd,
        hinstance,
        &notice.notes_label,
        48,
        128,
        664,
        18,
        ID_UPDATE_NOTES_LABEL,
        theme().font_small,
        0,
    );
    let notes_needs_scroll =
        notice.notes_body.lines().count() > 4 || notice.notes_body.chars().count() > 180;
    let mut notes_style = WS_BORDER | ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL;
    if notes_needs_scroll {
        notes_style |= WS_VSCROLL;
    }
    let notes_edit = create_edit(
        hwnd,
        hinstance,
        "",
        48,
        146,
        664,
        80,
        ID_UPDATE_NOTES,
        theme().font_small,
        notes_style,
    );
    set_text(notes_edit as isize, &to_crlf(&notice.notes_body));
    create_label(
        hwnd,
        hinstance,
        &notice.risk_title,
        48,
        236,
        664,
        22,
        ID_UPDATE_RISK_TITLE,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        &to_crlf(&notice.risk_body),
        48,
        260,
        664,
        120,
        ID_UPDATE_RISK_TEXT,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        &to_crlf(&notice.audit_body),
        48,
        392,
        664,
        68,
        ID_UPDATE_AUDIT_TEXT,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        &notice.repo_label,
        48,
        466,
        664,
        18,
        ID_UPDATE_REPO_LABEL,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        &notice.repo_url,
        BTN_LINK,
        48,
        484,
        664,
        34,
        ID_UPDATE_REPO_LINK,
    );
    create_label(
        hwnd,
        hinstance,
        &notice.download_label,
        48,
        520,
        664,
        18,
        ID_UPDATE_DOWNLOAD_LABEL,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        &notice.download_url,
        BTN_LINK,
        48,
        538,
        664,
        34,
        ID_UPDATE_DOWNLOAD_LINK,
    );
    create_label(
        hwnd,
        hinstance,
        &notice.sha_line,
        48,
        576,
        664,
        18,
        ID_UPDATE_SHA_LABEL,
        theme().font_tiny,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        &notice.hint,
        48,
        596,
        664,
        18,
        ID_UPDATE_HINT,
        theme().font_tiny,
        0,
    );

    // Footer actions (page background)
    create_button(
        hwnd,
        hinstance,
        &notice.later_button,
        BTN_SECONDARY,
        32,
        650,
        180,
        40,
        ID_UPDATE_LATER,
    );
    create_button(
        hwnd,
        hinstance,
        &notice.confirm_button,
        BTN_PRIMARY,
        448,
        650,
        280,
        40,
        ID_UPDATE_GO,
    );

    push_panels_to_bottom(hwnd);
    redraw_all(hwnd);
    SetForegroundWindow(hwnd);
    // Focus the safe default so an accidental Space/Enter does not open a browser.
    let later = GetDlgItem(hwnd, ID_UPDATE_LATER as i32);
    if !later.is_null() {
        SetFocus(later);
    }
}

unsafe extern "system" fn update_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint_page_with_strip(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let ctl = WindowFromDC(hdc);
            let id = if ctl.is_null() { 0 } else { GetDlgCtrlID(ctl) as usize };
            let p = palette();
            if id == ID_UPDATE_NOTES {
                SetBkMode(hdc, OPAQUE as i32);
                SetBkColor(hdc, p.input);
                SetTextColor(hdc, p.text);
                theme().input_brush() as LRESULT
            } else {
                let on_page = matches!(
                    id,
                    ID_UPDATE_TITLE | ID_UPDATE_VERSION | ID_UPDATE_SUBTITLE
                );
                let bg = if on_page { p.page } else { p.card };
                let color = match id {
                    ID_UPDATE_TITLE => p.text,
                    ID_UPDATE_VERSION => p.accent,
                    ID_UPDATE_SUBTITLE | ID_UPDATE_HINT => p.muted,
                    ID_UPDATE_RISK_TITLE => p.warn,
                    ID_UPDATE_RISK_TEXT | ID_UPDATE_AUDIT_TEXT | ID_UPDATE_SHA_LABEL => p.text2,
                    _ => p.text,
                };
                SetBkMode(hdc, OPAQUE as i32);
                SetBkColor(hdc, bg);
                SetTextColor(hdc, color);
                if on_page {
                    theme().page_brush() as LRESULT
                } else {
                    theme().card_brush() as LRESULT
                }
            }
        }
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            let p = palette();
            SetBkMode(hdc, OPAQUE as i32);
            SetBkColor(hdc, p.input);
            SetTextColor(hdc, p.text);
            theme().input_brush() as LRESULT
        }
        WM_COMMAND => {
            let id = (wparam & 0xffff) as usize;
            match id {
                ID_UPDATE_LATER => {
                    DestroyWindow(hwnd);
                }
                ID_UPDATE_GO => {
                    let url = get_control_text(
                        GetDlgItem(hwnd, ID_UPDATE_DOWNLOAD_LINK as i32) as isize,
                    );
                    match open_update_url(&url) {
                        Ok(()) => {
                            DestroyWindow(hwnd);
                        }
                        Err(err) => show_update_open_error(hwnd, &err),
                    }
                }
                ID_UPDATE_REPO_LINK => {
                    let url = get_control_text(
                        GetDlgItem(hwnd, ID_UPDATE_REPO_LINK as i32) as isize,
                    );
                    if let Err(err) = open_update_url(&url) {
                        show_update_open_error(hwnd, &err);
                    }
                }
                ID_UPDATE_DOWNLOAD_LINK => {
                    let url = get_control_text(
                        GetDlgItem(hwnd, ID_UPDATE_DOWNLOAD_LINK as i32) as isize,
                    );
                    if let Err(err) = open_update_url(&url) {
                        show_update_open_error(hwnd, &err);
                    }
                }
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            if UPDATE_HWND.load(Ordering::SeqCst) == hwnd as isize {
                UPDATE_HWND.store(0, Ordering::SeqCst);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Run the update check on a background thread so the UI stays responsive.
/// The source is fixed to the project-owned repository manifest.
unsafe fn start_update_check(owner: HWND) {
    if UPDATE_CHECKING.swap(true, Ordering::SeqCst) {
        let title = wide(trs("检查更新", "Check update"));
        let msg = wide(&tr(
            "正在检查更新，请稍候…",
            "An update check is already running, please wait…",
        ));
        MessageBoxW(owner, msg.as_ptr(), title.as_ptr(), MB_OK | MB_ICONINFORMATION);
        return;
    }
    let source = update::DEFAULT_UPDATE_URL;
    let settings_raw = SETTINGS_HWND.load(Ordering::SeqCst);
    let settings = if settings_raw != 0 && IsWindow(settings_raw as HWND) != 0 {
        Some(settings_raw as HWND)
    } else {
        None
    };
    if let Some(sh) = settings {
        set_text(
            GetDlgItem(sh, ID_SET_UPDATE_STATUS as i32) as isize,
            trs("正在检查更新…", "Checking for updates…"),
        );
        EnableWindow(GetDlgItem(sh, ID_SET_CHECK_UPDATE as i32), 0);
    }
    if let Some(rt) = RUNTIME.get() {
        let msg = tr(
            &format!("正在检查更新：{}", source),
            &format!("Checking for updates: {}", source),
        );
        push_log_level(&rt.shared, "INFO", &msg);
    }
    let main_raw = RUNTIME
        .get()
        .map(|rt| rt.main_hwnd)
        .unwrap_or(owner as isize);
    thread::spawn(move || {
        let result = update::check_for_update(env!("CARGO_PKG_VERSION"));
        let payload = Box::new(UpdateThreadResult { result });
        let raw = Box::into_raw(payload);
        let main = main_raw as HWND;
        if main.is_null() || IsWindow(main) == 0 {
            let _ = Box::from_raw(raw);
            UPDATE_CHECKING.store(false, Ordering::SeqCst);
            return;
        }
        if PostMessageW(main, WM_UPDATE_RESULT, 0, raw as LPARAM) == 0 {
            let _ = Box::from_raw(raw);
            UPDATE_CHECKING.store(false, Ordering::SeqCst);
        }
    });
}

unsafe fn finish_update_check(main: HWND, lparam: LPARAM) {
    let payload = Box::from_raw(lparam as *mut UpdateThreadResult);
    UPDATE_CHECKING.store(false, Ordering::SeqCst);
    let settings_raw = SETTINGS_HWND.load(Ordering::SeqCst);
    let settings = if settings_raw != 0 && IsWindow(settings_raw as HWND) != 0 {
        Some(settings_raw as HWND)
    } else {
        None
    };
    if let Some(sh) = settings {
        EnableWindow(GetDlgItem(sh, ID_SET_CHECK_UPDATE as i32), 1);
    }
    let owner = settings.unwrap_or(main);
    match payload.result {
        Ok(info) => {
            let summary = if info.newer {
                tr(
                    &format!("发现新版本 {}（当前 {}）", info.latest, info.current),
                    &format!("Update available: {} (current {})", info.latest, info.current),
                )
            } else {
                tr(
                    &format!("已是最新版本（当前 {}，清单版本 {}）", info.current, info.latest),
                    &format!("Up to date (current {}, manifest {})", info.current, info.latest),
                )
            };
            if let Some(rt) = RUNTIME.get() {
                push_log_level(&rt.shared, "INFO", &summary);
            }
            if let Some(sh) = settings {
                set_text(
                    GetDlgItem(sh, ID_SET_UPDATE_STATUS as i32) as isize,
                    &summary,
                );
            }
            if info.newer {
                // Built-in notice only: no download, replacement or install.
                // Opening GitHub requires an explicit click or confirmation.
                show_update_notice(owner, &info);
            } else {
                let title = wide(trs("已是最新版本", "You're up to date"));
                let msg = wide(&summary);
                MessageBoxW(owner, msg.as_ptr(), title.as_ptr(), MB_OK | MB_ICONINFORMATION);
            }
        }
        Err(err) => {
            let summary = format!("{}: {}", trs("检查更新失败", "Update check failed"), err);
            if let Some(rt) = RUNTIME.get() {
                push_log_level(&rt.shared, "ERROR", &summary);
            }
            if let Some(sh) = settings {
                set_text(
                    GetDlgItem(sh, ID_SET_UPDATE_STATUS as i32) as isize,
                    &summary,
                );
            }
            let title = wide(trs("检查更新失败", "Update check failed"));
            let msg = wide(&format!(
                "{}\n\n{}",
                summary,
                tr(
                    "请检查网络连接后重试（更新源固定为项目 GitHub 仓库）。",
                    "Check your network connection and try again (the update source is fixed to the project's GitHub repository)."
                )
            ));
            MessageBoxW(owner, msg.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING);
        }
    }
}

unsafe fn copy_to_clipboard(hwnd: HWND, text: &str) {
    if OpenClipboard(hwnd) == 0 {
        return;
    }
    EmptyClipboard();
    let w = wide(text);
    let bytes = w.len() * 2;
    let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
    if !hmem.is_null() {
        let ptr = GlobalLock(hmem);
        if !ptr.is_null() {
            std::ptr::copy_nonoverlapping(w.as_ptr() as *const u8, ptr as *mut u8, bytes);
            GlobalUnlock(hmem);
        }
        SetClipboardData(CF_UNICODETEXT as UINT, hmem);
    }
    CloseClipboard();
}

// ---------------------------------------------------------------------------
// Main window procedure
// ---------------------------------------------------------------------------

unsafe fn handle_main_command(hwnd: HWND, id: usize) {
    let Some(rt) = RUNTIME.get() else {
        return;
    };
    match id {
        ID_ENABLE => {
            {
                let mut s = match rt.shared.lock() {
                    Ok(g) => g,
                    Err(_) => return,
                };
                if s.busy || s.enabled {
                    return;
                }
                s.busy = true;
                s.status_main = tr("● 正在开启代理…", "● Starting proxy…");
                s.status_kind = 0;
                s.detail = tr(
                    "正在备份当前网络设置并验证上游代理链路…",
                    "Backing up network settings and verifying the upstream proxy link…",
                );
                s.progress = Some(ProgressUi {
                    percent: 2,
                    title: tr("正在开启代理", "Starting proxy"),
                    step: tr("正在备份当前网络设置…", "Backing up current network settings…"),
                    detail: tr(
                        "正在准备备份 Windows 系统代理、hosts 与其他网络配置…",
                        "Preparing backup of Windows proxy, hosts and other network configuration…",
                    ),
                    backup_path: String::new(),
                    done: false,
                    error: false,
                });
            }
            if let Ok(tx) = rt.tx.lock() {
                let _ = tx.send(WorkerCommand::Enable);
            }
        }
        ID_DISABLE => {
            if let Ok(tx) = rt.tx.lock() {
                let _ = tx.send(WorkerCommand::Disable);
            }
        }
        ID_REFRESH => {
            if let Ok(tx) = rt.tx.lock() {
                let _ = tx.send(WorkerCommand::Refresh);
            }
        }
        ID_COPY_ADDR => {
            copy_to_clipboard(hwnd, "http://127.0.0.1:8080");
            let msg = tr(
                "已复制本地代理地址: http://127.0.0.1:8080",
                "Copied local proxy address: http://127.0.0.1:8080",
            );
            push_log_level(&rt.shared, "INFO", &msg);
        }
        ID_OPEN_LOGS => {
            open_logs_location(hwnd);
        }
        ID_OPEN_BACKUP => {
            let path = rt
                .shared
                .lock()
                .ok()
                .map(|s| s.backup_path.clone())
                .unwrap_or_default();
            let target = if !path.is_empty() && Path::new(&path).is_dir() {
                Some(std::path::PathBuf::from(path))
            } else if let Some(latest) = latest_backup_dir() {
                Some(latest)
            } else {
                let root = backups_root();
                let _ = std::fs::create_dir_all(&root);
                Some(root)
            };
            if let Some(dir) = target {
                open_in_explorer(hwnd, &dir, false);
            }
        }
        ID_SETTINGS => {
            open_settings_window(hwnd);
        }
        ID_CHECK_UPDATE => {
            start_update_check(hwnd);
        }
        ID_TRAY_SHOW => {
            show_main_window(hwnd);
        }
        ID_TRAY_EXIT => {
            request_exit(hwnd);
        }
        _ => {}
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_GETMINMAXINFO => {
            let mmi = lparam as *mut MINMAXINFO;
            if !mmi.is_null() {
                let style = WS_OVERLAPPED
                    | WS_CAPTION
                    | WS_SYSMENU
                    | WS_MINIMIZEBOX
                    | WS_MAXIMIZEBOX
                    | WS_THICKFRAME;
                let mut rc = RECT {
                    left: 0,
                    top: 0,
                    right: 900,
                    bottom: 700,
                };
                AdjustWindowRectEx(&mut rc, style, 0, 0);
                (*mmi).ptMinTrackSize.x = rc.right - rc.left;
                (*mmi).ptMinTrackSize.y = rc.bottom - rc.top;
            }
            0
        }
        WM_SIZE => {
            if wparam != SIZE_MINIMIZED as WPARAM {
                if let Some(rt) = RUNTIME.get() {
                    if let Ok(c) = rt.controls.lock() {
                        layout_main_controls(hwnd, &c);
                    }
                }
                redraw_all(hwnd);
            }
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xffff) as usize;
            handle_main_command(hwnd, id);
            0
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let ctl = WindowFromDC(hdc);
            let id = if ctl.is_null() { 0 } else { GetDlgCtrlID(ctl) as usize };
            let p = palette();
            let header = matches!(id, ID_HDR_TITLE | ID_HDR_SUB | ID_HDR_BADGE);
            let on_page = matches!(id, ID_ACTION_HINT | ID_FOOTER);
            let bg = if header {
                p.header
            } else if on_page {
                p.page
            } else {
                p.card
            };
            let color = match id {
                ID_HDR_TITLE | ID_HDR_BADGE => p.on_header,
                ID_HDR_SUB => p.header_sub,
                ID_ADDR_LABEL | ID_CARD_TITLE | ID_BACKUP_LINE | ID_LOG_HINT | ID_FOOTER => p.muted,
                ID_ADDR_VALUE => p.text,
                ID_ADDR_INFO | ID_DETAIL | ID_ACTION_HINT => p.text2,
                ID_STATUS_MAIN => status_color(),
                _ => p.text,
            };
            SetBkMode(hdc, OPAQUE as i32);
            SetBkColor(hdc, bg);
            SetTextColor(hdc, color);
            let brush = if header {
                theme().header_brush()
            } else if on_page {
                theme().page_brush()
            } else {
                theme().card_brush()
            };
            brush as LRESULT
        }
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            let p = palette();
            SetBkMode(hdc, OPAQUE as i32);
            SetBkColor(hdc, p.card);
            SetTextColor(hdc, p.text2);
            theme().card_brush() as LRESULT
        }
        WM_ERASEBKGND => {
            let hdc = wparam as HDC;
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            FillRect(hdc, &rc, theme().page_brush() as HBRUSH);
            1
        }
        WM_ACTIVATE => {
            let state = (wparam as u32) & 0xffff;
            if state != 0 {
                redraw_all(hwnd);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_SHOWWINDOW => {
            if wparam != 0 {
                redraw_all(hwnd);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_TIMER => {
            if let Some(rt) = RUNTIME.get() {
                let hinstance = GetModuleHandleW(std::ptr::null()) as HINSTANCE;
                update_ui(rt, hinstance);
            }
            0
        }
        WM_UPDATE_RESULT => {
            finish_update_check(hwnd, lparam);
            0
        }
        WM_CLOSE => {
            hide_to_tray(hwnd);
            0
        }
        WM_TRAY => {
            let event = (lparam as u32) & 0xffff;
            if event == 0x0203 {
                // WM_LBUTTONDBLCLK
                show_main_window(hwnd);
            } else if event == 0x0205 || event == 0x007b {
                // WM_RBUTTONUP / WM_CONTEXTMENU
                show_tray_menu(hwnd);
            }
            0
        }
        WM_DESTROY => {
            remove_tray_icon(hwnd);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ---------------------------------------------------------------------------
// Main UI construction / rebuild
// ---------------------------------------------------------------------------

unsafe fn build_main_controls(hwnd: HWND, hinstance: HINSTANCE) -> Controls {
    // Background cards (pushed to the bottom of the Z-order by create_panel).
    let panel_header = create_panel(hwnd, hinstance, 1, 24, 20, 852, 132);
    let panel_addr = create_panel(hwnd, hinstance, 0, 24, 164, 852, 104);
    let panel_status = create_panel(hwnd, hinstance, 0, 24, 346, 852, 162);
    let panel_log = create_panel(hwnd, hinstance, 0, 24, 522, 852, 190);

    // Hero header text
    let hdr_title = create_label(
        hwnd,
        hinstance,
        trs("手机桥接转发开关", "Phone Bridge Switch"),
        112,
        30,
        520,
        40,
        ID_HDR_TITLE,
        theme().font_title,
        0,
    );
    let hdr_sub = create_label(
        hwnd,
        hinstance,
        trs(
            "PhoneBridgeSwitch · USB / ADB 一键代理 · 自动检测 · 自动恢复 · 后台托盘运行",
            "USB / ADB proxy · auto-detect · auto-recover · tray background",
        ),
        114,
        74,
        520,
        24,
        ID_HDR_SUB,
        theme().font_small,
        0,
    );
    let header_badge = create_label(
        hwnd,
        hinstance,
        trs("● 待命", "● Standby"),
        640,
        48,
        212,
        30,
        ID_HDR_BADGE,
        theme().font_h2,
        SS_RIGHT,
    );

    // Address card
    let addr_label = create_label(
        hwnd,
        hinstance,
        trs("本地 HTTP 代理地址", "Local HTTP proxy address"),
        44,
        176,
        340,
        20,
        ID_ADDR_LABEL,
        theme().font_small,
        0,
    );
    let addr_value = create_label(
        hwnd,
        hinstance,
        "http://127.0.0.1:8080",
        44,
        198,
        340,
        42,
        ID_ADDR_VALUE,
        theme().font_mono,
        0,
    );
    let addr_info = create_label(
        hwnd,
        hinstance,
        trs(
            "IP 127.0.0.1  ·  端口 8080  ·  认证：无\n路径：本机 → ADB / USB → 手机 Every Proxy 8080",
            "IP 127.0.0.1  ·  Port 8080  ·  Auth: none\nPath: PC → ADB / USB → phone Every Proxy 8080",
        ),
        402,
        190,
        348,
        52,
        ID_ADDR_INFO,
        theme().font_small,
        0,
    );
    let btn_copy = create_button(
        hwnd,
        hinstance,
        trs("复制地址", "Copy address"),
        BTN_SECONDARY,
        760,
        206,
        96,
        34,
        ID_COPY_ADDR,
    );

    // Actions
    let btn_enable = create_button(
        hwnd,
        hinstance,
        trs("开启代理", "Enable proxy"),
        BTN_PRIMARY,
        24,
        282,
        196,
        48,
        ID_ENABLE,
    );
    let btn_disable = create_button(
        hwnd,
        hinstance,
        trs("关闭代理并恢复", "Disable & restore"),
        BTN_SECONDARY,
        232,
        282,
        186,
        48,
        ID_DISABLE,
    );
    let btn_refresh = create_button(
        hwnd,
        hinstance,
        trs("重新检测", "Refresh"),
        BTN_GHOST,
        430,
        282,
        104,
        48,
        ID_REFRESH,
    );
    let btn_settings = create_button(
        hwnd,
        hinstance,
        trs("设置", "Settings"),
        BTN_GHOST,
        546,
        282,
        96,
        48,
        ID_SETTINGS,
    );
    let action_hint = create_label(
        hwnd,
        hinstance,
        trs("关闭窗口后在托盘后台运行", "Close window → runs in tray"),
        654,
        296,
        222,
        20,
        ID_ACTION_HINT,
        theme().font_small,
        SS_RIGHT,
    );

    // Status card
    let status_title = create_label(
        hwnd,
        hinstance,
        trs("运行状态", "Status"),
        44,
        358,
        200,
        22,
        ID_CARD_TITLE,
        theme().font_h2,
        0,
    );
    let btn_logs = create_button(
        hwnd,
        hinstance,
        trs("打开日志", "Open logs"),
        BTN_SECONDARY,
        660,
        352,
        92,
        30,
        ID_OPEN_LOGS,
    );
    let btn_backup = create_button(
        hwnd,
        hinstance,
        trs("打开备份", "Open backup"),
        BTN_SECONDARY,
        760,
        352,
        92,
        30,
        ID_OPEN_BACKUP,
    );
    let btn_update = create_button(
        hwnd,
        hinstance,
        trs("检查更新", "Check update"),
        BTN_SECONDARY,
        550,
        352,
        106,
        30,
        ID_CHECK_UPDATE,
    );
    let status_main = create_label(
        hwnd,
        hinstance,
        trs("正在检测…", "Checking…"),
        44,
        382,
        808,
        32,
        ID_STATUS_MAIN,
        theme().font_h1,
        0,
    );
    let detail = create_label(
        hwnd,
        hinstance,
        trs(
            "正在检测 ADB 设备、端口 8080 与 Windows 系统代理…",
            "Checking ADB device, port 8080 and Windows system proxy…",
        ),
        44,
        416,
        812,
        50,
        ID_DETAIL,
        theme().font_small,
        0,
    );
    let backup_line = create_label(
        hwnd,
        hinstance,
        trs(
            "最近备份：尚未创建（开启代理时会自动备份系统代理、hosts 与网络配置）",
            "Latest backup: none yet",
        ),
        44,
        470,
        812,
        22,
        ID_BACKUP_LINE,
        theme().font_small,
        0,
    );

    // Log card
    let log_title = create_label(
        hwnd,
        hinstance,
        trs("运行日志", "Log"),
        44,
        534,
        200,
        22,
        ID_CARD_TITLE,
        theme().font_h2,
        0,
    );
    let log_hint = create_label(
        hwnd,
        hinstance,
        trs(
            "自动写入 logs\\phone-bridge-switch.log",
            "Auto-written to logs\\phone-bridge-switch.log",
        ),
        460,
        536,
        396,
        20,
        ID_LOG_HINT,
        theme().font_small,
        SS_RIGHT,
    );
    let edit_log = create_edit(
        hwnd,
        hinstance,
        "",
        44,
        562,
        812,
        136,
        330,
        theme().font_log,
        WS_VSCROLL | ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL,
    );

    // Footer hint
    let footer = create_label(
        hwnd,
        hinstance,
        trs(
            "提示：关闭窗口将隐藏到托盘并保持代理；退出请右键托盘图标 → “退出并恢复代理”。",
            "Tip: closing the window hides it to tray and keeps the proxy on. To exit: right-click the tray icon → “Exit and restore proxy”.",
        ),
        24,
        716,
        852,
        20,
        ID_FOOTER,
        theme().font_tiny,
        0,
    );

    push_panels_to_bottom(hwnd);

    Controls {
        panel_header: panel_header as isize,
        panel_addr: panel_addr as isize,
        panel_status: panel_status as isize,
        panel_log: panel_log as isize,
        hdr_title: hdr_title as isize,
        hdr_sub: hdr_sub as isize,
        header_badge: header_badge as isize,
        addr_label: addr_label as isize,
        addr_value: addr_value as isize,
        addr_info: addr_info as isize,
        btn_copy: btn_copy as isize,
        btn_enable: btn_enable as isize,
        btn_disable: btn_disable as isize,
        btn_refresh: btn_refresh as isize,
        btn_settings: btn_settings as isize,
        action_hint: action_hint as isize,
        status_title: status_title as isize,
        btn_logs: btn_logs as isize,
        btn_backup: btn_backup as isize,
        btn_update: btn_update as isize,
        status_main: status_main as isize,
        detail: detail as isize,
        backup_line: backup_line as isize,
        log_title: log_title as isize,
        log_hint: log_hint as isize,
        edit_log: edit_log as isize,
        footer: footer as isize,
    }
}

unsafe extern "system" fn enum_collect_child(hwnd: HWND, lparam: LPARAM) -> i32 {
    let vec = &mut *(lparam as *mut Vec<HWND>);
    vec.push(hwnd);
    1
}

// Child windows created later are inserted BELOW existing siblings on Windows,
// so background cards end up on top unless we explicitly push them back to the
// bottom of the sibling Z-order after all content controls exist.
unsafe fn push_panels_to_bottom(parent: HWND) {
    let mut kids: Vec<HWND> = Vec::new();
    EnumChildWindows(
        parent,
        Some(enum_collect_child),
        &mut kids as *mut Vec<HWND> as LPARAM,
    );
    for k in kids {
        let mut buf = [0u16; 64];
        let n = GetClassNameW(k, buf.as_mut_ptr(), 64);
        if n > 0 && String::from_utf16_lossy(&buf[..n as usize]) == PANEL_CLASS {
            SetWindowPos(
                k,
                1 as HWND, // HWND_BOTTOM
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

unsafe fn rebuild_main_ui(rt: &Runtime, hinstance: HINSTANCE) {
    let main = rt.main_hwnd as HWND;
    if main.is_null() || IsWindow(main) == 0 {
        return;
    }
    let mut kids: Vec<HWND> = Vec::new();
    EnumChildWindows(
        main,
        Some(enum_collect_child),
        &mut kids as *mut Vec<HWND> as LPARAM,
    );
    for k in kids {
        DestroyWindow(k);
    }
    let controls = build_main_controls(main, hinstance);
    layout_main_controls(main, &controls);
    if let Ok(mut guard) = rt.controls.lock() {
        *guard = controls;
    }
    rt.last_log_version.store(u64::MAX, Ordering::Relaxed);
    let title = tr(
        "手机桥接转发开关 · PhoneBridgeSwitch",
        "Phone Bridge Switch · PhoneBridgeSwitch",
    );
    let title_w = wide(&title);
    SetWindowTextW(main, title_w.as_ptr());
    update_tray_tip(main);
    redraw_all(main);
    update_ui(rt, hinstance);
}

// ---------------------------------------------------------------------------
// Generic dialog helpers + settings / legal / login windows
// ---------------------------------------------------------------------------

fn draft_is_en() -> bool {
    DRAFT_LANG.load(Ordering::Relaxed) == 1
}

fn draft_is_dark() -> bool {
    DRAFT_THEME.load(Ordering::Relaxed) == 1
}

unsafe fn set_button_style(btn: HWND, style: usize) {
    if btn.is_null() {
        return;
    }
    SetWindowLongPtrW(btn, 0, style as isize);
    InvalidateRect(btn, std::ptr::null(), 0);
}

unsafe fn create_dialog_window(
    class_name: &str,
    title: &str,
    client_w: i32,
    client_h: i32,
    owner: HWND,
    hinstance: HINSTANCE,
    visible: bool,
) -> HWND {
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: client_w,
        bottom: client_h,
    };
    AdjustWindowRectEx(&mut rc, style, 0, 0);
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    let (x, y) = if !owner.is_null() && IsWindow(owner) != 0 {
        let mut wr: RECT = std::mem::zeroed();
        GetWindowRect(owner, &mut wr);
        (
            wr.left + ((wr.right - wr.left) - w) / 2,
            wr.top + ((wr.bottom - wr.top) - h) / 2,
        )
    } else {
        (
            (GetSystemMetrics(SM_CXSCREEN) - w) / 2,
            (GetSystemMetrics(SM_CYSCREEN) - h) / 2,
        )
    };
    let class_w = wide(class_name);
    let title_w = wide(title);
    let style_use = if visible { style | WS_VISIBLE } else { style };
    CreateWindowExW(
        0,
        class_w.as_ptr(),
        title_w.as_ptr(),
        style_use,
        x.max(0),
        y.max(0),
        w,
        h,
        owner,
        std::ptr::null_mut(),
        hinstance,
        std::ptr::null_mut(),
    )
}

unsafe fn paint_page_with_strip(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let p = palette();
    FillRect(hdc, &rc, theme().page_brush() as HBRUSH);
    fill_rounded(hdc, 0, 0, rc.right, 8, 0, p.accent, p.accent);
    EndPaint(hwnd, &mut ps);
}

unsafe fn refresh_settings_toggles(hwnd: HWND) {
    let en = draft_is_en();
    let dark = draft_is_dark();
    set_button_style(
        GetDlgItem(hwnd, ID_SET_LANG_ZH as i32),
        if en { BTN_SECONDARY } else { BTN_PRIMARY },
    );
    set_button_style(
        GetDlgItem(hwnd, ID_SET_LANG_EN as i32),
        if en { BTN_PRIMARY } else { BTN_SECONDARY },
    );
    set_button_style(
        GetDlgItem(hwnd, ID_SET_THEME_LIGHT as i32),
        if dark { BTN_SECONDARY } else { BTN_PRIMARY },
    );
    set_button_style(
        GetDlgItem(hwnd, ID_SET_THEME_DARK as i32),
        if dark { BTN_PRIMARY } else { BTN_SECONDARY },
    );
    let clear_btn = GetDlgItem(hwnd, ID_SET_CLEAR_PW as i32);
    if !clear_btn.is_null() {
        if DRAFT_CLEAR_PW.load(Ordering::Relaxed) {
            set_text(
                clear_btn as isize,
                trs("将清除密码（保存后生效）", "Will clear on save"),
            );
            set_button_style(clear_btn, BTN_PRIMARY);
            EnableWindow(clear_btn, 1);
        } else {
            set_text(
                clear_btn as isize,
                trs("清除已设密码", "Clear saved password"),
            );
            set_button_style(clear_btn, BTN_TONAL);
            EnableWindow(
                clear_btn,
                if has_password(&current_settings()) { 1 } else { 0 },
            );
        }
    }
}

unsafe fn build_settings_controls(hwnd: HWND, hinstance: HINSTANCE, cur: &AppSettings) {
    // Painted background cards first.
    create_panel(hwnd, hinstance, 0, 24, 94, 712, 202);
    create_panel(hwnd, hinstance, 0, 24, 306, 712, 154);
    create_panel(hwnd, hinstance, 0, 24, 470, 712, 208);
    create_panel(hwnd, hinstance, 0, 24, 690, 712, 112);

    // Header
    create_label(
        hwnd,
        hinstance,
        trs("设置", "Settings"),
        32,
        24,
        696,
        38,
        ID_SET_TITLE,
        theme().font_title,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "本地账户、界面语言、存储限额与更新源。所有设置仅保存在本机。",
            "Local account, language, retention limits and update source. All settings stay on this device.",
        ),
        32,
        62,
        696,
        20,
        ID_SET_SUBTITLE,
        theme().font_small,
        0,
    );

    // Account card
    create_label(
        hwnd,
        hinstance,
        trs("本地账户", "Local account"),
        48,
        108,
        300,
        24,
        ID_SET_ACC_TITLE,
        theme().font_h2,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "用于本机启动解锁；密码仅保存加盐哈希，不保存明文。",
            "Used to unlock the app at startup; only a salted hash is stored, never plaintext.",
        ),
        48,
        132,
        660,
        18,
        ID_SET_ACC_DESC,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs("用户名", "Username"),
        48,
        166,
        124,
        24,
        ID_SET_USER_LABEL,
        theme().font_small,
        0,
    );
    let _ = create_edit(
        hwnd,
        hinstance,
        &cur.username,
        180,
        162,
        182,
        28,
        ID_SET_USER,
        theme().font_small,
        ES_AUTOHSCROLL | WS_BORDER,
    );
    create_label(
        hwnd,
        hinstance,
        trs("新密码", "New password"),
        48,
        202,
        124,
        24,
        ID_SET_PW_LABEL,
        theme().font_small,
        0,
    );
    let edit_pw = create_edit(
        hwnd,
        hinstance,
        "",
        180,
        198,
        182,
        28,
        ID_SET_PW,
        theme().font_small,
        ES_PASSWORD | ES_AUTOHSCROLL | WS_BORDER,
    );
    create_label(
        hwnd,
        hinstance,
        trs("确认新密码", "Confirm password"),
        48,
        238,
        124,
        24,
        ID_SET_PW2_LABEL,
        theme().font_small,
        0,
    );
    let edit_pw2 = create_edit(
        hwnd,
        hinstance,
        "",
        180,
        234,
        182,
        28,
        ID_SET_PW2,
        theme().font_small,
        ES_PASSWORD | ES_AUTOHSCROLL | WS_BORDER,
    );
    set_cue_banner(edit_pw, trs("留空保持不变", "Leave blank to keep"));
    set_cue_banner(edit_pw2, trs("再次输入新密码", "Repeat new password"));
    create_label(
        hwnd,
        hinstance,
        trs(
            "设置密码后，下次启动需输入用户名和密码。\n留空并保存表示保持原密码不变；\n忘记密码可删除本机 settings.ini 重置。",
            "Set a password to require sign-in next launch.\nLeave blank to keep the current one.\nForgot it? Delete settings.ini to reset.",
        ),
        408,
        160,
        304,
        86,
        ID_SET_USER_NOTE,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("清除已设密码", "Clear saved password"),
        BTN_TONAL,
        408,
        250,
        180,
        28,
        ID_SET_CLEAR_PW,
    );

    // Appearance card
    create_label(
        hwnd,
        hinstance,
        trs("语言与外观", "Language & appearance"),
        48,
        318,
        300,
        24,
        ID_SET_APP_TITLE,
        theme().font_h2,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs("界面语言", "Language"),
        48,
        356,
        120,
        24,
        ID_SET_APP_LANG_LABEL,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        "中文",
        BTN_SECONDARY,
        180,
        350,
        108,
        36,
        ID_SET_LANG_ZH,
    );
    create_button(
        hwnd,
        hinstance,
        "English",
        BTN_SECONDARY,
        296,
        350,
        108,
        36,
        ID_SET_LANG_EN,
    );
    create_label(
        hwnd,
        hinstance,
        trs("主题模式", "Theme"),
        48,
        404,
        120,
        24,
        ID_SET_APP_THEME_LABEL,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("浅色", "Light"),
        BTN_SECONDARY,
        180,
        398,
        108,
        36,
        ID_SET_THEME_LIGHT,
    );
    create_button(
        hwnd,
        hinstance,
        trs("深色", "Dark"),
        BTN_SECONDARY,
        296,
        398,
        108,
        36,
        ID_SET_THEME_DARK,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "语言与主题在点击“保存并应用”后立即生效。",
            "Language and theme apply immediately after “Save & apply”.",
        ),
        430,
        356,
        286,
        60,
        ID_SET_APP_NOTE,
        theme().font_small,
        0,
    );

    // Storage, logs & update card
    create_label(
        hwnd,
        hinstance,
        trs("存储、日志与更新", "Storage, logs & updates"),
        48,
        482,
        360,
        24,
        ID_SET_STORE_TITLE,
        theme().font_h2,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "日志和备份只保留最新指定数量；超过上限时自动删除最旧的一份。",
            "Only the newest logs and backups are kept; when the limit is exceeded the oldest one is deleted.",
        ),
        48,
        507,
        660,
        18,
        ID_SET_STORE_DESC,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "日志文件上限（含当前）",
            "Log files to keep",
        ),
        48,
        538,
        192,
        20,
        ID_SET_LOG_LABEL,
        theme().font_small,
        0,
    );
    let _ = create_edit(
        hwnd,
        hinstance,
        &cur.log_keep.to_string(),
        252,
        534,
        76,
        26,
        ID_SET_LOG_KEEP,
        theme().font_small,
        ES_AUTOHSCROLL | WS_BORDER,
    );
    create_label(
        hwnd,
        hinstance,
        &tr(
            &format!("个文件（含当前，1–{}）", LOG_KEEP_MAX),
            &format!("files (incl. active, 1–{})", LOG_KEEP_MAX),
        ),
        340,
        538,
        200,
        20,
        ID_SET_LOG_HINT,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs("备份保留上限", "Backups to keep"),
        48,
        578,
        192,
        20,
        ID_SET_BACKUP_LABEL,
        theme().font_small,
        0,
    );
    let _ = create_edit(
        hwnd,
        hinstance,
        &cur.backup_keep.to_string(),
        252,
        574,
        76,
        26,
        ID_SET_BACKUP_KEEP,
        theme().font_small,
        ES_AUTOHSCROLL | WS_BORDER,
    );
    create_label(
        hwnd,
        hinstance,
        &tr(
            &format!("份（1–{}，超出删最旧）", BACKUP_KEEP_MAX),
            &format!("backups (1–{}, oldest removed)", BACKUP_KEEP_MAX),
        ),
        340,
        578,
        330,
        20,
        ID_SET_BACKUP_HINT,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "更新源：GitHub 仓库 mocssd/PhoneBridgeSwitch（固定）",
            "Update source: GitHub repo mocssd/PhoneBridgeSwitch (fixed)",
        ),
        48,
        618,
        500,
        20,
        ID_SET_UPDATE_SOURCE,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("检查更新", "Check update"),
        BTN_TONAL,
        580,
        610,
        110,
        34,
        ID_SET_CHECK_UPDATE,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "仅在点击“检查更新”时访问项目 GitHub 仓库的固定清单；不后台自动联网。",
            "Contacted only when you click Check update; the manifest is fixed to the project's GitHub repository. No automatic background requests.",
        ),
        48,
        650,
        660,
        18,
        ID_SET_UPDATE_STATUS,
        theme().font_tiny,
        0,
    );

    // Legal card
    create_label(
        hwnd,
        hinstance,
        trs("协议与法律声明", "Agreements & legal"),
        48,
        702,
        300,
        24,
        ID_SET_LEGAL_TITLE,
        theme().font_h2,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "点击查看完整文本；首次使用必须阅读并二次确认同意后才能进入主界面。",
            "Open the full texts below. First-time use requires reading and confirming agreement twice before entering the app.",
        ),
        48,
        724,
        660,
        20,
        ID_SET_LEGAL_DESC,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("用户许可协议", "EULA"),
        BTN_TONAL,
        48,
        754,
        132,
        32,
        ID_SET_DOC_EULA,
    );
    create_button(
        hwnd,
        hinstance,
        trs("隐私协议", "Privacy Policy"),
        BTN_TONAL,
        188,
        754,
        128,
        32,
        ID_SET_DOC_PRIVACY,
    );
    create_button(
        hwnd,
        hinstance,
        trs("免责声明", "Disclaimer"),
        BTN_TONAL,
        324,
        754,
        118,
        32,
        ID_SET_DOC_DISCLAIMER,
    );
    create_button(
        hwnd,
        hinstance,
        trs("第三方开源许可", "Third-party notices"),
        BTN_TONAL,
        450,
        754,
        168,
        32,
        ID_SET_DOC_THIRDPARTY,
    );

    // Footer
    create_label(
        hwnd,
        hinstance,
        "",
        32,
        816,
        470,
        22,
        ID_SET_ERROR,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("保存并应用", "Save & apply"),
        BTN_PRIMARY,
        526,
        806,
        122,
        40,
        ID_SET_SAVE,
    );
    create_button(
        hwnd,
        hinstance,
        trs("关闭", "Close"),
        BTN_SECONDARY,
        656,
        806,
        80,
        40,
        ID_SET_CLOSE,
    );
    push_panels_to_bottom(hwnd);
}

unsafe fn open_settings_window(main_hwnd: HWND) {
    let existing = SETTINGS_HWND.load(Ordering::SeqCst);
    if existing != 0 && IsWindow(existing as HWND) != 0 {
        SetForegroundWindow(existing as HWND);
        return;
    }
    let cur = current_settings();
    DRAFT_LANG.store(
        if cur.language == Lang::En { 1 } else { 0 },
        Ordering::SeqCst,
    );
    DRAFT_THEME.store(
        if cur.theme == ThemeMode::Dark { 1 } else { 0 },
        Ordering::SeqCst,
    );
    DRAFT_CLEAR_PW.store(false, Ordering::SeqCst);

    let hinstance = GetModuleHandleW(std::ptr::null()) as HINSTANCE;
    let title = tr("设置 · PhoneBridgeSwitch", "Settings · PhoneBridgeSwitch");
    let hwnd = create_dialog_window(
        SETTINGS_CLASS,
        &title,
        760,
        870,
        main_hwnd,
        hinstance,
        true,
    );
    if hwnd.is_null() {
        file_log("ERROR", "创建设置窗口失败");
        return;
    }
    SETTINGS_HWND.store(hwnd as isize, Ordering::SeqCst);
    EnableWindow(main_hwnd, 0);
    build_settings_controls(hwnd, hinstance, &cur);
    refresh_settings_toggles(hwnd);
    redraw_all(hwnd);
    SetForegroundWindow(hwnd);
}

unsafe fn save_settings_from_dialog(hwnd: HWND) {
    let err_ctl = GetDlgItem(hwnd, ID_SET_ERROR as i32);
    let user_ctl = GetDlgItem(hwnd, ID_SET_USER as i32);
    let pw_ctl = GetDlgItem(hwnd, ID_SET_PW as i32);
    let pw2_ctl = GetDlgItem(hwnd, ID_SET_PW2 as i32);
    let log_ctl = GetDlgItem(hwnd, ID_SET_LOG_KEEP as i32);
    let backup_ctl = GetDlgItem(hwnd, ID_SET_BACKUP_KEEP as i32);
    let username = get_control_text(user_ctl as isize).trim().to_string();
    let pw = get_control_text(pw_ctl as isize);
    let pw2 = get_control_text(pw2_ctl as isize);
    let log_keep_text = get_control_text(log_ctl as isize).trim().to_string();
    let backup_keep_text = get_control_text(backup_ctl as isize).trim().to_string();

    if username.is_empty() {
        set_text(err_ctl as isize, trs("用户名不能为空", "Username cannot be empty"));
        SetFocus(user_ctl);
        return;
    }
    if username.chars().count() > 32 {
        set_text(
            err_ctl as isize,
            trs("用户名不能超过 32 个字符", "Username must be at most 32 characters"),
        );
        SetFocus(user_ctl);
        return;
    }
    if !pw.is_empty() || !pw2.is_empty() {
        if pw != pw2 {
            set_text(
                err_ctl as isize,
                trs("两次输入的密码不一致", "Passwords do not match"),
            );
            SetFocus(pw2_ctl);
            return;
        }
        let n = pw.chars().count();
        if n < 4 {
            set_text(
                err_ctl as isize,
                trs("密码至少需要 4 个字符", "Password must be at least 4 characters"),
            );
            SetFocus(pw_ctl);
            return;
        }
        if n > 64 {
            set_text(
                err_ctl as isize,
                trs("密码不能超过 64 个字符", "Password must be at most 64 characters"),
            );
            SetFocus(pw_ctl);
            return;
        }
    }
    let log_keep = match log_keep_text.parse::<u32>() {
        Ok(n) if (LOG_KEEP_MIN..=LOG_KEEP_MAX).contains(&n) => n,
        _ => {
            set_text(
                err_ctl as isize,
                &tr(
                    &format!("日志文件上限需为 {}–{} 的整数", LOG_KEEP_MIN, LOG_KEEP_MAX),
                    &format!("Log files to keep must be an integer from {} to {}", LOG_KEEP_MIN, LOG_KEEP_MAX),
                ),
            );
            SetFocus(log_ctl);
            return;
        }
    };
    let backup_keep = match backup_keep_text.parse::<u32>() {
        Ok(n) if (BACKUP_KEEP_MIN..=BACKUP_KEEP_MAX).contains(&n) => n,
        _ => {
            set_text(
                err_ctl as isize,
                &tr(
                    &format!("备份保留上限需为 {}–{} 的整数", BACKUP_KEEP_MIN, BACKUP_KEEP_MAX),
                    &format!("Backups to keep must be an integer from {} to {}", BACKUP_KEEP_MIN, BACKUP_KEEP_MAX),
                ),
            );
            SetFocus(backup_ctl);
            return;
        }
    };
    let mut s = current_settings();
    s.language = if draft_is_en() { Lang::En } else { Lang::Zh };
    s.theme = if draft_is_dark() { ThemeMode::Dark } else { ThemeMode::Light };
    s.username = username;
    s.log_keep = log_keep;
    s.backup_keep = backup_keep;
    if !pw.is_empty() {
        set_password(&mut s, &pw);
    } else if DRAFT_CLEAR_PW.load(Ordering::Relaxed) {
        clear_password(&mut s);
    }

    if let Err(e) = apply_settings(&s) {
        let msg = format!("{}: {}", trs("保存设置失败", "Failed to save settings"), e);
        set_text(err_ctl as isize, &msg);
        file_log("ERROR", &format!("设置保存失败: {}", e));
        return;
    }
    file_log(
        "INFO",
        &format!(
            "设置已保存: language={:?}, theme={:?}, username={}, password_set={}, log_keep={}, backup_keep={}",
            s.language,
            s.theme,
            s.username,
            has_password(&s),
            s.log_keep,
            s.backup_keep
        ),
    );

    // Apply the new retention limits immediately so the user sees the effect
    // without having to trigger another rotation/backup.
    let removed_logs = prune_logs_to_limit(s.log_keep);
    let backup_report = prune_backups(s.backup_keep);

    DestroyWindow(hwnd);
    if let Some(rt) = RUNTIME.get() {
        let hinstance = GetModuleHandleW(std::ptr::null()) as HINSTANCE;
        rebuild_main_ui(rt, hinstance);
        let msg = tr(
            "设置已保存并应用。",
            "Settings saved and applied.",
        );
        push_log_level(&rt.shared, "INFO", &msg);
        let limit_msg = tr(
            &format!(
                "存储限额已应用：日志最多 {} 个文件，备份最多 {} 份。",
                s.log_keep, s.backup_keep
            ),
            &format!(
                "Retention limits applied: up to {} log files and {} backups.",
                s.log_keep, s.backup_keep
            ),
        );
        push_log_level(&rt.shared, "INFO", &limit_msg);
        if !removed_logs.is_empty() {
            let m = tr(
                &format!(
                    "日志数量超过上限，已删除最旧的 {} 个归档日志文件。",
                    removed_logs.len()
                ),
                &format!(
                    "Log limit exceeded; removed {} oldest archive log file(s).",
                    removed_logs.len()
                ),
            );
            push_log_level(&rt.shared, "INFO", &m);
        }
        for name in &backup_report.removed {
            let m = tr(
                &format!("备份数量超过上限，已删除最旧备份: {}", name),
                &format!("Backup limit exceeded; removed oldest backup: {}", name),
            );
            push_log_level(&rt.shared, "INFO", &m);
        }
        for e in &backup_report.errors {
            let m = tr(
                &format!("清理旧备份失败: {}", e),
                &format!("Failed to prune old backups: {}", e),
            );
            push_log_level(&rt.shared, "ERROR", &m);
        }
        if let Ok(tx) = rt.tx.lock() {
            let _ = tx.send(WorkerCommand::Refresh);
        }
        update_ui(rt, hinstance);
    }
}

unsafe extern "system" fn settings_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint_page_with_strip(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let ctl = WindowFromDC(hdc);
            let id = if ctl.is_null() { 0 } else { GetDlgCtrlID(ctl) as usize };
            let p = palette();
            let on_card = (510..=539).contains(&id);
            let bg = if on_card { p.card } else { p.page };
            let color = match id {
                ID_SET_TITLE | ID_SET_ACC_TITLE | ID_SET_APP_TITLE | ID_SET_STORE_TITLE
                | ID_SET_LEGAL_TITLE => p.text,
                ID_SET_ERROR => p.error,
                ID_SET_SUBTITLE | ID_SET_ACC_DESC | ID_SET_USER_NOTE | ID_SET_APP_NOTE
                | ID_SET_LEGAL_DESC | ID_SET_STORE_DESC | ID_SET_UPDATE_STATUS => p.muted,
                ID_SET_USER_LABEL | ID_SET_PW_LABEL | ID_SET_PW2_LABEL | ID_SET_APP_LANG_LABEL
                | ID_SET_APP_THEME_LABEL | ID_SET_LOG_LABEL | ID_SET_BACKUP_LABEL
                | ID_SET_UPDATE_SOURCE | ID_SET_LOG_HINT | ID_SET_BACKUP_HINT => p.text2,
                _ => p.text,
            };
            SetBkMode(hdc, OPAQUE as i32);
            SetBkColor(hdc, bg);
            SetTextColor(hdc, color);
            let brush = if on_card {
                theme().card_brush()
            } else {
                theme().page_brush()
            };
            brush as LRESULT
        }
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            let p = palette();
            SetBkMode(hdc, OPAQUE as i32);
            SetBkColor(hdc, p.input);
            SetTextColor(hdc, p.text);
            theme().input_brush() as LRESULT
        }
        WM_COMMAND => {
            let id = (wparam & 0xffff) as usize;
            match id {
                ID_SET_LANG_ZH => {
                    DRAFT_LANG.store(0, Ordering::SeqCst);
                    refresh_settings_toggles(hwnd);
                }
                ID_SET_LANG_EN => {
                    DRAFT_LANG.store(1, Ordering::SeqCst);
                    refresh_settings_toggles(hwnd);
                }
                ID_SET_THEME_LIGHT => {
                    DRAFT_THEME.store(0, Ordering::SeqCst);
                    refresh_settings_toggles(hwnd);
                }
                ID_SET_THEME_DARK => {
                    DRAFT_THEME.store(1, Ordering::SeqCst);
                    refresh_settings_toggles(hwnd);
                }
                ID_SET_CLEAR_PW => {
                    let now = !DRAFT_CLEAR_PW.load(Ordering::SeqCst);
                    DRAFT_CLEAR_PW.store(now, Ordering::SeqCst);
                    if now {
                        set_text(GetDlgItem(hwnd, ID_SET_PW as i32) as isize, "");
                        set_text(GetDlgItem(hwnd, ID_SET_PW2 as i32) as isize, "");
                    }
                    refresh_settings_toggles(hwnd);
                }
                ID_SET_DOC_EULA => {
                    let hinstance = GetModuleHandleW(std::ptr::null()) as HINSTANCE;
                    open_legal_window(hwnd, 1, hinstance);
                }
                ID_SET_DOC_PRIVACY => {
                    let hinstance = GetModuleHandleW(std::ptr::null()) as HINSTANCE;
                    open_legal_window(hwnd, 2, hinstance);
                }
                ID_SET_DOC_DISCLAIMER => {
                    let hinstance = GetModuleHandleW(std::ptr::null()) as HINSTANCE;
                    open_legal_window(hwnd, 3, hinstance);
                }
                ID_SET_DOC_THIRDPARTY => {
                    let hinstance = GetModuleHandleW(std::ptr::null()) as HINSTANCE;
                    open_legal_window(hwnd, 4, hinstance);
                }
                ID_SET_CHECK_UPDATE => {
                    start_update_check(hwnd);
                }
                ID_SET_SAVE => {
                    save_settings_from_dialog(hwnd);
                }
                ID_SET_CLOSE => {
                    DestroyWindow(hwnd);
                }
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            if SETTINGS_HWND.load(Ordering::SeqCst) == hwnd as isize {
                SETTINGS_HWND.store(0, Ordering::SeqCst);
            }
            if let Some(rt) = RUNTIME.get() {
                let main = rt.main_hwnd as HWND;
                if IsWindow(main) != 0 {
                    EnableWindow(main, 1);
                    SetForegroundWindow(main);
                    redraw_all(main);
                }
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn open_legal_window(owner: HWND, kind: u8, hinstance: HINSTANCE) {
    let existing = LEGAL_HWND.load(Ordering::SeqCst);
    if existing != 0 && IsWindow(existing as HWND) != 0 {
        DestroyWindow(existing as HWND);
    }
    LEGAL_KIND.store(kind as u32, Ordering::SeqCst);
    let title = format!("{} · PhoneBridgeSwitch", legal_title(kind));
    let hwnd = create_dialog_window(LEGAL_CLASS, &title, 760, 600, owner, hinstance, true);
    if hwnd.is_null() {
        return;
    }
    LEGAL_HWND.store(hwnd as isize, Ordering::SeqCst);
    let title_text = legal_title(kind);
    create_label(
        hwnd,
        hinstance,
        title_text,
        32,
        24,
        696,
        34,
        ID_LEGAL_TITLE,
        theme().font_h1,
        0,
    );
    let edit = create_edit(
        hwnd,
        hinstance,
        "",
        32,
        64,
        696,
        468,
        ID_LEGAL_TEXT,
        theme().font_small,
        ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL | WS_VSCROLL | WS_BORDER,
    );
    let body = legal_text(kind)
        .replace("\r\n", "\n")
        .replace('\n', "\r\n");
    set_text(edit as isize, &body);
    create_button(
        hwnd,
        hinstance,
        trs("关闭", "Close"),
        BTN_PRIMARY,
        632,
        548,
        96,
        36,
        ID_LEGAL_CLOSE,
    );
    redraw_all(hwnd);
    SetForegroundWindow(hwnd);
}

unsafe extern "system" fn legal_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint_page_with_strip(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let ctl = WindowFromDC(hdc);
            let id = if ctl.is_null() { 0 } else { GetDlgCtrlID(ctl) as usize };
            let p = palette();
            if id == ID_LEGAL_TEXT {
                SetBkMode(hdc, OPAQUE as i32);
                SetBkColor(hdc, p.input);
                SetTextColor(hdc, p.text);
                theme().input_brush() as LRESULT
            } else {
                SetBkMode(hdc, OPAQUE as i32);
                SetBkColor(hdc, p.page);
                SetTextColor(hdc, p.text);
                theme().page_brush() as LRESULT
            }
        }
        WM_COMMAND => {
            let id = (wparam & 0xffff) as usize;
            if id == ID_LEGAL_CLOSE {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            if LEGAL_HWND.load(Ordering::SeqCst) == hwnd as isize {
                LEGAL_HWND.store(0, Ordering::SeqCst);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn consent_combined_text() -> String {
    let mut out = String::new();
    for kind in 1..=4u8 {
        if kind > 1 {
            out.push_str("\r\n\r\n");
        }
        out.push_str(legal_title(kind));
        out.push_str("\r\n");
        out.push_str(&"=".repeat(56));
        out.push_str("\r\n\r\n");
        out.push_str(&legal_text(kind).replace("\r\n", "\n").replace('\n', "\r\n"));
    }
    out
}

unsafe fn build_consent_controls(hwnd: HWND, hinstance: HINSTANCE) {
    create_label(
        hwnd,
        hinstance,
        trs(
            "首次使用 · 用户协议与免责声明",
            "Before you start · Terms & disclaimers",
        ),
        32,
        22,
        796,
        36,
        ID_CONSENT_TITLE,
        theme().font_title,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "使用本软件前，请完整阅读并同意《用户许可协议》《隐私政策》《免责声明》和《第三方开源许可》。",
            "Before using this app, read and agree to the EULA, Privacy Policy, Disclaimer and Third-party notices below.",
        ),
        32,
        60,
        796,
        40,
        ID_CONSENT_SUB,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("用户许可协议", "EULA"),
        BTN_TONAL,
        32,
        102,
        140,
        32,
        ID_CONSENT_DOC_EULA,
    );
    create_button(
        hwnd,
        hinstance,
        trs("隐私政策", "Privacy Policy"),
        BTN_TONAL,
        180,
        102,
        132,
        32,
        ID_CONSENT_DOC_PRIVACY,
    );
    create_button(
        hwnd,
        hinstance,
        trs("免责声明", "Disclaimer"),
        BTN_TONAL,
        320,
        102,
        118,
        32,
        ID_CONSENT_DOC_DISCLAIMER,
    );
    create_button(
        hwnd,
        hinstance,
        trs("第三方开源许可", "Third-party notices"),
        BTN_TONAL,
        446,
        102,
        172,
        32,
        ID_CONSENT_DOC_THIRDPARTY,
    );
    let edit = create_edit(
        hwnd,
        hinstance,
        "",
        32,
        144,
        796,
        400,
        ID_CONSENT_TEXT,
        theme().font_small,
        ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL | WS_VSCROLL | WS_BORDER,
    );
    set_text(edit as isize, &consent_combined_text());
    create_button(
        hwnd,
        hinstance,
        trs(
            "☐ 请确认你已阅读并同意以上全部协议",
            "☐ I confirm that I have read and agree to all agreements above",
        ),
        BTN_SECONDARY,
        32,
        554,
        796,
        40,
        ID_CONSENT_READ,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "请先勾选上方确认项，再点击“同意并继续”完成二次确认。",
            "Check the box above, then click “Agree & continue” to confirm again.",
        ),
        32,
        600,
        796,
        18,
        ID_CONSENT_HINT,
        theme().font_tiny,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("不同意并退出", "Decline & exit"),
        BTN_SECONDARY,
        32,
        632,
        170,
        40,
        ID_CONSENT_EXIT,
    );
    let agree = create_button(
        hwnd,
        hinstance,
        trs("同意并继续", "Agree & continue"),
        BTN_PRIMARY,
        632,
        632,
        196,
        40,
        ID_CONSENT_AGREE,
    );
    EnableWindow(agree, 0);
}

unsafe fn open_consent_window(owner: HWND, hinstance: HINSTANCE) -> Option<HWND> {
    CONSENT_CHECKED.store(false, Ordering::SeqCst);
    let title = tr(
        "PhoneBridgeSwitch · 首次使用协议与免责声明",
        "PhoneBridgeSwitch · First-run terms & disclaimers",
    );
    let hwnd = create_dialog_window(CONSENT_CLASS, &title, 860, 700, owner, hinstance, true);
    if hwnd.is_null() {
        return None;
    }
    CONSENT_HWND.store(hwnd as isize, Ordering::SeqCst);
    build_consent_controls(hwnd, hinstance);
    redraw_all(hwnd);
    SetForegroundWindow(hwnd);
    Some(hwnd)
}

unsafe fn consent_close_and_exit(hwnd: HWND) {
    if CONSENT_HWND.load(Ordering::SeqCst) == hwnd as isize {
        CONSENT_HWND.store(0, Ordering::SeqCst);
    }
    if IsWindow(hwnd) != 0 {
        DestroyWindow(hwnd);
    }
    if let Some(rt) = RUNTIME.get() {
        request_exit(rt.main_hwnd as HWND);
    } else {
        PostQuitMessage(0);
    }
}

unsafe fn consent_accept(hwnd: HWND) {
    if !CONSENT_CHECKED.load(Ordering::SeqCst) {
        return;
    }
    let mut s = current_settings();
    s.legal_accepted = true;
    if let Err(e) = apply_settings(&s) {
        file_log("ERROR", &format!("保存首次使用协议同意状态失败: {}", e));
        let msg = tr(
            &format!("无法保存协议同意状态，不能继续使用：{}", e),
            &format!("Could not save your acceptance; cannot continue: {}", e),
        );
        let msg_w = wide(&msg);
        let title_w = wide(trs("PhoneBridgeSwitch", "PhoneBridgeSwitch"));
        MessageBoxW(
            hwnd,
            msg_w.as_ptr(),
            title_w.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
        return;
    }
    file_log("INFO", "用户已阅读并二次确认同意全部协议与免责声明。");
    if CONSENT_HWND.load(Ordering::SeqCst) == hwnd as isize {
        CONSENT_HWND.store(0, Ordering::SeqCst);
    }
    DestroyWindow(hwnd);
    let hinstance = GetModuleHandleW(std::ptr::null()) as HINSTANCE;
    launch_after_gates(hinstance);
}

unsafe extern "system" fn consent_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint_page_with_strip(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let ctl = WindowFromDC(hdc);
            let id = if ctl.is_null() { 0 } else { GetDlgCtrlID(ctl) as usize };
            let p = palette();
            if id == ID_CONSENT_TEXT {
                SetBkMode(hdc, OPAQUE as i32);
                SetBkColor(hdc, p.input);
                SetTextColor(hdc, p.text);
                theme().input_brush() as LRESULT
            } else {
                let color = match id {
                    ID_CONSENT_TITLE => p.text,
                    ID_CONSENT_SUB | ID_CONSENT_HINT => p.muted,
                    _ => p.text,
                };
                SetBkMode(hdc, OPAQUE as i32);
                SetBkColor(hdc, p.page);
                SetTextColor(hdc, color);
                theme().page_brush() as LRESULT
            }
        }
        WM_COMMAND => {
            let id = (wparam & 0xffff) as usize;
            let hinstance = GetModuleHandleW(std::ptr::null()) as HINSTANCE;
            match id {
                ID_CONSENT_DOC_EULA => open_legal_window(hwnd, 1, hinstance),
                ID_CONSENT_DOC_PRIVACY => open_legal_window(hwnd, 2, hinstance),
                ID_CONSENT_DOC_DISCLAIMER => open_legal_window(hwnd, 3, hinstance),
                ID_CONSENT_DOC_THIRDPARTY => open_legal_window(hwnd, 4, hinstance),
                ID_CONSENT_READ => {
                    let next = !CONSENT_CHECKED.load(Ordering::SeqCst);
                    CONSENT_CHECKED.store(next, Ordering::SeqCst);
                    let read_btn = GetDlgItem(hwnd, ID_CONSENT_READ as i32);
                    if !read_btn.is_null() {
                        set_button_style(
                            read_btn,
                            if next { BTN_TONAL } else { BTN_SECONDARY },
                        );
                        set_text(
                            read_btn as isize,
                            if next {
                                trs(
                                    "☑ 请确认你已阅读并同意以上全部协议",
                                    "☑ I confirm that I have read and agree to all agreements above",
                                )
                            } else {
                                trs(
                                    "☐ 请确认你已阅读并同意以上全部协议",
                                    "☐ I confirm that I have read and agree to all agreements above",
                                )
                            },
                        );
                    }
                    let agree = GetDlgItem(hwnd, ID_CONSENT_AGREE as i32);
                    if !agree.is_null() {
                        EnableWindow(agree, if next { 1 } else { 0 });
                        InvalidateRect(agree, std::ptr::null(), 0);
                    }
                }
                ID_CONSENT_AGREE => {
                    if CONSENT_CHECKED.load(Ordering::SeqCst) {
                        let msg = tr(
                            "请再次确认：\r\n\r\n您已阅读并同意《用户许可协议》《隐私政策》《免责声明》和《第三方开源许可》，并自愿承担使用本软件的风险。\r\n\r\n是否同意并继续？",
                            "Please confirm again:\r\n\r\nYou have read and agree to the EULA, Privacy Policy, Disclaimer and Third-party notices, and accept the risks of using this software.\r\n\r\nAgree and continue?",
                        );
                        let title = tr("请确认你已阅读", "Please confirm you have read");
                        let msg_w = wide(&msg);
                        let title_w = wide(&title);
                        let ans = MessageBoxW(
                            hwnd,
                            msg_w.as_ptr(),
                            title_w.as_ptr(),
                            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                        );
                        if ans == IDYES {
                            consent_accept(hwnd);
                        }
                    }
                }
                ID_CONSENT_EXIT => consent_close_and_exit(hwnd),
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            consent_close_and_exit(hwnd);
            0
        }
        WM_DESTROY => {
            if CONSENT_HWND.load(Ordering::SeqCst) == hwnd as isize {
                CONSENT_HWND.store(0, Ordering::SeqCst);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn launch_after_gates(hinstance: HINSTANCE) {
    let locked = has_password(&current_settings());
    if locked {
        if open_login_window(hinstance).is_none() {
            file_log("ERROR", "创建登录窗口失败，直接显示主窗口。");
            if let Some(rt) = RUNTIME.get() {
                let hwnd = rt.main_hwnd as HWND;
                EnableWindow(hwnd, 1);
                show_main_window(hwnd);
                UpdateWindow(hwnd);
                update_ui(rt, hinstance);
                if add_tray_icon(hwnd) {
                    push_log_level(
                        &rt.shared,
                        "INFO",
                        trs(
                            "系统托盘图标已创建；关闭窗口后程序仍在后台运行。",
                            "Tray icon created; closing the window keeps the app running in the background.",
                        ),
                    );
                }
            }
        } else {
            file_log("INFO", "已设置本地登录密码，等待用户登录解锁。");
        }
    } else if let Some(rt) = RUNTIME.get() {
        let hwnd = rt.main_hwnd as HWND;
        EnableWindow(hwnd, 1);
        show_main_window(hwnd);
        UpdateWindow(hwnd);
        update_ui(rt, hinstance);
        if add_tray_icon(hwnd) {
            let msg = tr(
                "系统托盘图标已创建；关闭窗口后程序仍在后台运行。",
                "Tray icon created; closing the window keeps the app running in the background.",
            );
            push_log_level(&rt.shared, "INFO", &msg);
        } else {
            let msg = tr(
                "创建系统托盘图标失败；可通过重新运行程序唤回窗口。",
                "Failed to create tray icon; run the app again to restore the window.",
            );
            push_log_level(&rt.shared, "ERROR", &msg);
        }
    }
}

unsafe fn open_login_window(hinstance: HINSTANCE) -> Option<HWND> {
    let cur = current_settings();
    let title = tr("PhoneBridgeSwitch · 登录", "PhoneBridgeSwitch · Sign in");
    let hwnd = create_dialog_window(LOGIN_CLASS, &title, 440, 340, std::ptr::null_mut(), hinstance, true);
    if hwnd.is_null() {
        return None;
    }
    LOGIN_HWND.store(hwnd as isize, Ordering::SeqCst);
    create_label(
        hwnd,
        hinstance,
        trs("本地账户登录", "Local sign-in"),
        32,
        26,
        376,
        38,
        ID_LOGIN_TITLE,
        theme().font_title,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "输入用户名和密码以解锁 PhoneBridgeSwitch。",
            "Enter your username and password to unlock PhoneBridgeSwitch.",
        ),
        32,
        66,
        376,
        40,
        ID_LOGIN_SUB,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs("用户名", "Username"),
        32,
        112,
        376,
        18,
        ID_LOGIN_USER_LABEL,
        theme().font_small,
        0,
    );
    let user_edit = create_edit(
        hwnd,
        hinstance,
        &cur.username,
        32,
        132,
        376,
        30,
        ID_LOGIN_USER,
        theme().font_small,
        ES_AUTOHSCROLL | WS_BORDER,
    );
    create_label(
        hwnd,
        hinstance,
        trs("密码", "Password"),
        32,
        174,
        376,
        18,
        ID_LOGIN_PW_LABEL,
        theme().font_small,
        0,
    );
    let pw_edit = create_edit(
        hwnd,
        hinstance,
        "",
        32,
        194,
        376,
        30,
        ID_LOGIN_PW,
        theme().font_small,
        ES_PASSWORD | ES_AUTOHSCROLL | WS_BORDER,
    );
    create_label(
        hwnd,
        hinstance,
        "",
        32,
        230,
        376,
        20,
        ID_LOGIN_ERROR,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("退出", "Exit"),
        BTN_SECONDARY,
        32,
        276,
        96,
        40,
        ID_LOGIN_EXIT,
    );
    create_button(
        hwnd,
        hinstance,
        trs("解锁", "Unlock"),
        BTN_PRIMARY,
        236,
        276,
        172,
        40,
        ID_LOGIN_UNLOCK,
    );
    redraw_all(hwnd);
    SetForegroundWindow(hwnd);
    if !user_edit.is_null() && !pw_edit.is_null() {
        if cur.username.trim().is_empty() {
            SetFocus(user_edit);
        } else {
            SetFocus(pw_edit);
        }
    }
    Some(hwnd)
}

unsafe fn login_close_and_exit(login: HWND) {
    if LOGIN_HWND.load(Ordering::SeqCst) == login as isize {
        LOGIN_HWND.store(0, Ordering::SeqCst);
    }
    DestroyWindow(login);
    if let Some(rt) = RUNTIME.get() {
        request_exit(rt.main_hwnd as HWND);
    } else {
        PostQuitMessage(0);
    }
}

unsafe fn login_attempt(hwnd: HWND) {
    let cur = current_settings();
    let user = get_control_text(GetDlgItem(hwnd, ID_LOGIN_USER as i32) as isize);
    let pw = get_control_text(GetDlgItem(hwnd, ID_LOGIN_PW as i32) as isize);
    if verify_login(&cur, &user, &pw) {
        if LOGIN_HWND.load(Ordering::SeqCst) == hwnd as isize {
            LOGIN_HWND.store(0, Ordering::SeqCst);
        }
        DestroyWindow(hwnd);
        file_log("INFO", "本地登录验证成功。");
        if let Some(rt) = RUNTIME.get() {
            let main = rt.main_hwnd as HWND;
            EnableWindow(main, 1);
            show_main_window(main);
            if add_tray_icon(main) {
                let msg = tr(
                    "登录成功；系统托盘图标已创建。",
                    "Signed in; tray icon created.",
                );
                push_log_level(&rt.shared, "INFO", &msg);
            } else {
                let msg = tr(
                    "创建系统托盘图标失败；可通过重新运行程序唤回窗口。",
                    "Failed to create tray icon; run the app again to restore the window.",
                );
                push_log_level(&rt.shared, "ERROR", &msg);
            }
        }
    } else {
        set_text(
            GetDlgItem(hwnd, ID_LOGIN_ERROR as i32) as isize,
            trs("用户名或密码错误，请重试。", "Incorrect username or password. Try again."),
        );
        file_log("WARN", "本地登录验证失败。");
        SetFocus(GetDlgItem(hwnd, ID_LOGIN_PW as i32));
    }
}

unsafe extern "system" fn login_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint_page_with_strip(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let ctl = WindowFromDC(hdc);
            let id = if ctl.is_null() { 0 } else { GetDlgCtrlID(ctl) as usize };
            let p = palette();
            let color = match id {
                ID_LOGIN_TITLE => p.text,
                ID_LOGIN_ERROR => p.error,
                ID_LOGIN_SUB => p.muted,
                ID_LOGIN_USER_LABEL | ID_LOGIN_PW_LABEL => p.text2,
                _ => p.text,
            };
            SetBkMode(hdc, OPAQUE as i32);
            SetBkColor(hdc, p.page);
            SetTextColor(hdc, color);
            theme().page_brush() as LRESULT
        }
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            let p = palette();
            SetBkMode(hdc, OPAQUE as i32);
            SetBkColor(hdc, p.input);
            SetTextColor(hdc, p.text);
            theme().input_brush() as LRESULT
        }
        WM_COMMAND => {
            let id = (wparam & 0xffff) as usize;
            match id {
                ID_LOGIN_UNLOCK => login_attempt(hwnd),
                ID_LOGIN_EXIT => login_close_and_exit(hwnd),
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            login_close_and_exit(hwnd);
            0
        }
        WM_DESTROY => {
            if LOGIN_HWND.load(Ordering::SeqCst) == hwnd as isize {
                LOGIN_HWND.store(0, Ordering::SeqCst);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ---------------------------------------------------------------------------
// Registration & entry point
// ---------------------------------------------------------------------------

unsafe fn register_window_classes(hinstance: HINSTANCE, icon: HICON, cursor: HCURSOR) {
    let main_class = wide(CLASS_NAME);
    let main_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: icon,
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: main_class.as_ptr(),
        hIconSm: icon,
    };
    RegisterClassExW(&main_wc);

    let panel_class = wide(PANEL_CLASS);
    let panel_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(panel_proc),
        cbClsExtra: 0,
        cbWndExtra: 8,
        hInstance: hinstance,
        hIcon: std::ptr::null_mut(),
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: panel_class.as_ptr(),
        hIconSm: std::ptr::null_mut(),
    };
    RegisterClassExW(&panel_wc);

    let button_class = wide(BUTTON_CLASS);
    let button_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(button_proc),
        cbClsExtra: 0,
        cbWndExtra: 32,
        hInstance: hinstance,
        hIcon: std::ptr::null_mut(),
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: button_class.as_ptr(),
        hIconSm: std::ptr::null_mut(),
    };
    RegisterClassExW(&button_wc);

    let progress_class = wide(PROGRESS_CLASS);
    let progress_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(progress_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: icon,
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: progress_class.as_ptr(),
        hIconSm: icon,
    };
    RegisterClassExW(&progress_wc);

    let bar_class = wide(BAR_CLASS);
    let bar_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(progress_bar_proc),
        cbClsExtra: 0,
        cbWndExtra: 8,
        hInstance: hinstance,
        hIcon: std::ptr::null_mut(),
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: bar_class.as_ptr(),
        hIconSm: std::ptr::null_mut(),
    };
    RegisterClassExW(&bar_wc);

    let settings_class = wide(SETTINGS_CLASS);
    let settings_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(settings_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: icon,
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: settings_class.as_ptr(),
        hIconSm: icon,
    };
    RegisterClassExW(&settings_wc);

    let legal_class = wide(LEGAL_CLASS);
    let legal_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(legal_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: icon,
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: legal_class.as_ptr(),
        hIconSm: icon,
    };
    RegisterClassExW(&legal_wc);

    let login_class = wide(LOGIN_CLASS);
    let login_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(login_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: icon,
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: login_class.as_ptr(),
        hIconSm: icon,
    };
    RegisterClassExW(&login_wc);

    let consent_class = wide(CONSENT_CLASS);
    let consent_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(consent_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: icon,
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: consent_class.as_ptr(),
        hIconSm: icon,
    };
    RegisterClassExW(&consent_wc);

    let update_class = wide(UPDATE_CLASS);
    let update_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(update_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: icon,
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: update_class.as_ptr(),
        hIconSm: icon,
    };
    RegisterClassExW(&update_wc);
}

fn main() {
    install_panic_hook();
    init_settings();
    init_file_logging();

    unsafe {
        SetProcessDPIAware();
        init_theme();
    }

    let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) as HINSTANCE };
    let class_w = wide(CLASS_NAME);
    let login_class_w = wide(LOGIN_CLASS);
    let consent_class_w = wide(CONSENT_CLASS);

    // Single-instance check: focus a pending consent/login window first, otherwise
    // bring the existing main window (possibly hidden in the tray) back to the front.
    unsafe {
        let existing_consent = FindWindowW(consent_class_w.as_ptr(), std::ptr::null());
        if !existing_consent.is_null() {
            SetForegroundWindow(existing_consent);
            file_log("INFO", "检测到已有实例正在等待同意首次使用协议，已切换到协议窗口。");
            return;
        }
        let existing_login = FindWindowW(login_class_w.as_ptr(), std::ptr::null());
        if !existing_login.is_null() {
            SetForegroundWindow(existing_login);
            file_log("INFO", "检测到已有实例正在等待登录，已切换到登录窗口。");
            return;
        }
        let existing = FindWindowW(class_w.as_ptr(), std::ptr::null());
        if !existing.is_null() {
            show_main_window(existing);
            file_log("INFO", "检测到已有实例，已显示现有窗口并退出本次启动。");
            return;
        }
    }

    let cursor = unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) };
    let mut icon = unsafe { LoadIconW(hinstance, APP_ICON_ID as *const u16) };
    if icon.is_null() {
        icon = unsafe { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) };
    }
    APP_ICON.store(icon as isize, Ordering::SeqCst);

    unsafe {
        register_window_classes(hinstance, icon, cursor);
    }

    let style = WS_OVERLAPPED
        | WS_CAPTION
        | WS_SYSMENU
        | WS_MINIMIZEBOX
        | WS_MAXIMIZEBOX
        | WS_THICKFRAME
        | WS_CLIPCHILDREN;
    let mut wr = RECT {
        left: 0,
        top: 0,
        right: 900,
        bottom: 744,
    };
    unsafe {
        AdjustWindowRectEx(&mut wr, style, 0, 0);
    }
    let win_w = wr.right - wr.left;
    let win_h = wr.bottom - wr.top;
    let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let sh = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let win_x = ((sw - win_w) / 2).max(0);
    let win_y = ((sh - win_h) / 2).max(0);

    let title = tr(
        "手机桥接转发开关 · PhoneBridgeSwitch",
        "Phone Bridge Switch · PhoneBridgeSwitch",
    );
    let title_w = wide(&title);
    let create_style = style;
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_w.as_ptr(),
            title_w.as_ptr(),
            create_style,
            win_x,
            win_y,
            win_w,
            win_h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null_mut(),
        )
    };
    if hwnd.is_null() {
        file_log("ERROR", "创建主窗口失败。");
        return;
    }

    unsafe {
        let controls = build_main_controls(hwnd, hinstance);

        let shared = Arc::new(Mutex::new(UiSnapshot::default()));
        {
            if let Ok(mut s) = shared.lock() {
                s.log = if is_en() {
                    format!(
                        "[{}] Started PhoneBridgeSwitch v{}; log file: {}\n",
                        now_hms(),
                        env!("CARGO_PKG_VERSION"),
                        log_file_path().display()
                    )
                } else {
                    format!(
                        "[{}] 启动 PhoneBridgeSwitch v{}；日志文件：{}\n",
                        now_hms(),
                        env!("CARGO_PKG_VERSION"),
                        log_file_path().display()
                    )
                };
                s.log_version = 1;
            }
        }
        let (tx, rx) = mpsc::channel::<WorkerCommand>();
        let shared_worker = shared.clone();
        let worker = thread::spawn(move || {
            let mut controller = Controller::new(shared_worker);
            controller.set_busy(false);
            controller.refresh_status();
            loop {
                match rx.recv_timeout(Duration::from_millis(300)) {
                    Ok(WorkerCommand::Enable) => controller.enable(),
                    Ok(WorkerCommand::Disable) => controller.disable(true),
                    Ok(WorkerCommand::Refresh) => controller.refresh_status(),
                    Ok(WorkerCommand::Shutdown) => {
                        controller.shutdown();
                        break;
                    }
                    Err(RecvTimeoutError::Timeout) => controller.tick(),
                    Err(RecvTimeoutError::Disconnected) => {
                        controller.shutdown();
                        break;
                    }
                }
            }
        });

        let rt = Runtime {
            tx: Mutex::new(tx),
            shared,
            main_hwnd: hwnd as isize,
            controls: Mutex::new(controls),
            worker: Mutex::new(Some(worker)),
            last_log_version: AtomicU64::new(u64::MAX),
            progress_hwnd: AtomicIsize::new(0),
            progress: Mutex::new(None),
            progress_done_at: Mutex::new(None),
            close_balloon_shown: AtomicBool::new(false),
        };
        let _ = RUNTIME.set(rt);

        if let Some(rt) = RUNTIME.get() {
            if let Ok(c) = rt.controls.lock() {
                layout_main_controls(hwnd, &c);
            }
        }

        SetTimer(hwnd, TIMER_ID, 250, None);

        if let Some(rt) = RUNTIME.get() {
            update_ui(rt, hinstance);
        }

        if !current_settings().legal_accepted {
            if open_consent_window(hwnd, hinstance).is_none() {
                file_log("ERROR", "创建首次使用协议窗口失败，程序退出。");
                request_exit(hwnd);
            } else {
                file_log("INFO", "首次使用：等待用户阅读并同意全部协议与免责声明。");
            }
        } else {
            // Hidden main window until legal gate, login gate (if locked) passes.
            EnableWindow(hwnd, 1);
            launch_after_gates(hinstance);
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consent_text_includes_all_four_legal_documents() {
        let text = consent_combined_text();
        for kind in 1..=4u8 {
            assert!(
                text.contains(legal_title(kind)),
                "missing legal title kind {}",
                kind
            );
            assert!(
                !legal_text(kind).trim().is_empty(),
                "empty legal text kind {}",
                kind
            );
        }
    }

    #[test]
    fn update_notice_includes_version_notes_disclaimer_and_links() {
        let info = update::UpdateCheck {
            current: "1.4.0".to_string(),
            latest: "1.5.0".to_string(),
            newer: true,
            url: "https://github.com/mocssd/PhoneBridgeSwitch/releases/download/V1.5.0/PhoneBridgeSwitch.exe".to_string(),
            notes: "修复若干问题\n改进更新提示".to_string(),
            sha256: "ABCDEF".to_string(),
        };
        let notice = build_update_notice(&info);
        assert!(notice.version_line.contains("1.5.0"));
        assert!(notice.version_line.contains("1.4.0"));
        assert!(notice.notes_body.contains("修复若干问题"));
        assert!(notice.notes_body.contains("改进更新提示"));
        assert!(notice.risk_body.contains("不承担"));
        assert!(notice.audit_body.contains("审计"));
        assert!(notice.audit_body.contains("构建"));
        assert!(notice.sha_line.contains("ABCDEF"));
        assert_eq!(notice.repo_url, update::REPO_URL);
        assert_eq!(notice.download_url, info.url);
        assert!(notice.subtitle.contains("不会自动"));
        assert!(!notice.later_button.is_empty());
        assert!(!notice.confirm_button.is_empty());
    }

    #[test]
    fn update_notice_falls_back_to_releases_and_notes_placeholder() {
        let info = update::UpdateCheck {
            current: "1.4.0".to_string(),
            latest: "1.5.0".to_string(),
            newer: true,
            url: String::new(),
            notes: String::new(),
            sha256: String::new(),
        };
        let notice = build_update_notice(&info);
        assert_eq!(notice.download_url, update::RELEASES_URL);
        assert!(update::is_allowed_update_link(&notice.download_url));
        assert!(!notice.notes_body.trim().is_empty());
        assert!(!notice.sha_line.trim().is_empty());
    }

    #[test]
    fn update_notice_dialog_text_uses_crlf_for_multiline() {
        assert_eq!(to_crlf("一\n二\r\n三\r四"), "一\r\n二\r\n三\r\n四");
    }
}
