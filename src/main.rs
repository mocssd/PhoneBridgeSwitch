#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod backend;

use backend::*;

use winapi::ctypes::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use winapi::shared::minwindef::{DWORD, HINSTANCE, LPARAM, LRESULT, UINT, WPARAM};
use winapi::shared::windef::{HBRUSH, HCURSOR, HDC, HFONT, HICON, HMENU, HWND, POINT, RECT};
use winapi::um::libloaderapi::GetModuleHandleW;
use winapi::um::shellapi::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use winapi::um::winbase::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use winapi::um::wingdi::{
    CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, RoundRect, SelectObject, SetBkColor,
    SetBkMode, SetTextColor, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, DEFAULT_CHARSET,
    DEFAULT_PITCH, FF_DONTCARE, FW_BOLD, FW_NORMAL, OUT_DEFAULT_PRECIS, PS_SOLID, TRANSPARENT,
};
use winapi::um::winuser::{
    AdjustWindowRectEx, AppendMenuW, BeginPaint, CloseClipboard, CreatePopupMenu,
    CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, DrawIconEx,
    DrawTextW, EmptyClipboard, EnableWindow, EndPaint, FillRect, FindWindowW, GetCapture,
    GetClientRect, GetCursorPos, GetDlgCtrlID, GetMessageW, GetParent, GetSystemMetrics,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, InvalidateRect,
    IsWindowEnabled, LoadCursorW, LoadIconW, MSG, OpenClipboard, PAINTSTRUCT, PostMessageW,
    PostQuitMessage, PtInRect, RegisterClassExW, ReleaseCapture, SendMessageW, SetCapture,
    SetClipboardData, SetCursor, SetForegroundWindow, SetProcessDPIAware, SetTimer,
    SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, TrackMouseEvent, TrackPopupMenu,
    TranslateMessage, UpdateWindow, WindowFromDC, WNDCLASSEXW, CF_UNICODETEXT, CS_HREDRAW,
    CS_VREDRAW, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, EM_SCROLLCARET, EM_SETSEL,
    ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY, HTCLIENT, IDC_ARROW, IDC_HAND, IDI_APPLICATION,
    MF_STRING, SM_CXSCREEN, SM_CYSCREEN, SS_LEFT, SS_NOPREFIX, SS_RIGHT, SWP_NOZORDER, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_RESTORE,
    SW_SHOW, SW_SHOWNORMAL, TME_LEAVE, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON,
    TRACKMOUSEEVENT, VK_SPACE, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT,
    WM_CTLCOLORSTATIC, WM_DESTROY, WM_ENABLE, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSELEAVE, WM_MOUSEMOVE, WM_NULL, WM_PAINT, WM_SETCURSOR, WM_TIMER,
    WS_CAPTION, WS_CHILD, WS_CLIPSIBLINGS, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_POPUP,
    WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

const CLASS_NAME: &str = "PhoneProxySwitchWnd";
const PANEL_CLASS: &str = "PhoneProxySwitchPanel";
const BUTTON_CLASS: &str = "PhoneProxySwitchButton";
const PROGRESS_CLASS: &str = "PhoneProxySwitchProgressWnd";
const BAR_CLASS: &str = "PhoneProxySwitchBar";
const APP_ICON_ID: usize = 1;
const TIMER_ID: usize = 1;
const WM_TRAY: UINT = WM_APP + 1;

// Button / action IDs
const ID_ENABLE: usize = 101;
const ID_DISABLE: usize = 102;
const ID_REFRESH: usize = 103;
const ID_OPEN_LOGS: usize = 104;
const ID_OPEN_BACKUP: usize = 105;
const ID_COPY_ADDR: usize = 106;
const ID_TRAY_SHOW: usize = 201;
const ID_TRAY_EXIT: usize = 202;
const ID_PROG_CLOSE: usize = 203;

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

// Button visual styles
const BTN_PRIMARY: usize = 0;
const BTN_SECONDARY: usize = 1;
const BTN_GHOST: usize = 2;

// Design tokens (explicit color / spacing / type tokens)
const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}
const C_PAGE: u32 = rgb(242, 246, 244);
const C_CARD: u32 = rgb(255, 255, 255);
const C_BORDER: u32 = rgb(215, 226, 222);
const C_PRIMARY: u32 = rgb(15, 118, 110);
const C_PRIMARY_HOVER: u32 = rgb(17, 94, 89);
const C_PRIMARY_DOWN: u32 = rgb(13, 78, 74);
const C_HEADER: u32 = rgb(12, 74, 70);
const C_HEADER_SUB: u32 = rgb(204, 251, 241);
const C_TEXT: u32 = rgb(15, 23, 42);
const C_TEXT2: u32 = rgb(71, 85, 105);
const C_MUTED: u32 = rgb(100, 116, 139);
const C_SUCCESS: u32 = rgb(15, 118, 110);
const C_WARN: u32 = rgb(180, 83, 9);
const C_ERROR: u32 = rgb(185, 28, 28);
const C_SOFT: u32 = rgb(232, 244, 241);
const C_SOFT_DOWN: u32 = rgb(214, 235, 230);
const C_DISABLED_PRIMARY: u32 = rgb(159, 201, 195);
const C_DISABLED_BG: u32 = rgb(248, 250, 252);
const C_DISABLED_BORDER: u32 = rgb(203, 213, 225);
const C_BAR_TRACK: u32 = rgb(232, 244, 241);
const C_BAR_TRACK_BORDER: u32 = rgb(148, 179, 172);

struct Theme {
    page_brush: isize,
    card_brush: isize,
    header_brush: isize,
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

fn theme() -> &'static Theme {
    THEME.get().expect("theme not initialized")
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
    let page = CreateSolidBrush(C_PAGE) as isize;
    let card = CreateSolidBrush(C_CARD) as isize;
    let header = CreateSolidBrush(C_HEADER) as isize;
    let t = Theme {
        page_brush: page,
        card_brush: card,
        header_brush: header,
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
    match STATUS_KIND.load(Ordering::Relaxed) {
        1 => C_SUCCESS,
        2 => C_WARN,
        3 => C_ERROR,
        _ => C_TEXT2,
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
    let hwnd = CreateWindowExW(
        0,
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
            let page_brush = theme().page_brush as HBRUSH;
            FillRect(hdc, &rc, page_brush);
            if style == 1 {
                fill_rounded(hdc, 0, 0, rc.right, rc.bottom, 28, C_HEADER, C_HEADER);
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
                    C_CARD,
                    C_BORDER,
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

            let (bg, fg, border) = match style {
                s if s == BTN_PRIMARY as isize => {
                    if !enabled {
                        (C_DISABLED_PRIMARY, rgb(240, 249, 247), C_DISABLED_PRIMARY)
                    } else if pressed {
                        (C_PRIMARY_DOWN, C_CARD, C_PRIMARY_DOWN)
                    } else if hover {
                        (C_PRIMARY_HOVER, C_CARD, C_PRIMARY_HOVER)
                    } else {
                        (C_PRIMARY, C_CARD, C_PRIMARY)
                    }
                }
                s if s == BTN_SECONDARY as isize => {
                    if !enabled {
                        (C_DISABLED_BG, C_MUTED, C_DISABLED_BORDER)
                    } else if pressed {
                        (C_SOFT_DOWN, C_PRIMARY_DOWN, C_PRIMARY)
                    } else if hover {
                        (C_SOFT, C_PRIMARY_HOVER, C_PRIMARY)
                    } else {
                        (C_CARD, C_PRIMARY, C_PRIMARY)
                    }
                }
                _ => {
                    if !enabled {
                        (C_PAGE, C_MUTED, C_PAGE)
                    } else if pressed {
                        (C_SOFT_DOWN, C_PRIMARY_DOWN, C_SOFT_DOWN)
                    } else if hover {
                        (C_SOFT, C_PRIMARY_HOVER, C_SOFT)
                    } else {
                        (C_PAGE, C_TEXT2, C_PAGE)
                    }
                }
            };

            fill_rounded(hdc, 0, 0, rc.right, rc.bottom, 20, bg, border);
            let text = button_text(hwnd);
            let font = if rc.bottom <= 36 {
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
            fill_rounded(
                hdc,
                0,
                0,
                rc.right,
                rc.bottom,
                rc.bottom,
                C_BAR_TRACK,
                C_BAR_TRACK_BORDER,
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
                    C_PRIMARY,
                    C_PRIMARY,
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
            // Thin brand accent strip at the top of the dialog.
            fill_rounded(hdc, 0, 0, rc.right, 7, 0, C_PRIMARY, C_PRIMARY);
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let ctl = WindowFromDC(hdc);
            let id = if ctl.is_null() { 0 } else { GetDlgCtrlID(ctl) as usize };
            SetBkMode(hdc, TRANSPARENT as i32);
            let color = match id {
                ID_PROG_TITLE => C_TEXT,
                ID_PROG_STEP => {
                    if progress_is_error() {
                        C_ERROR
                    } else {
                        C_PRIMARY
                    }
                }
                ID_PROG_DETAIL => C_TEXT2,
                _ => C_TEXT,
            };
            SetTextColor(hdc, color);
            theme().card_brush as LRESULT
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

#[derive(Clone, Copy)]
struct Controls {
    header_badge: isize,
    status_main: isize,
    detail: isize,
    backup_line: isize,
    edit_log: isize,
    btn_enable: isize,
    btn_disable: isize,
    btn_refresh: isize,
}

struct Runtime {
    tx: Mutex<Sender<WorkerCommand>>,
    shared: Arc<Mutex<UiSnapshot>>,
    main_hwnd: isize,
    controls: Controls,
    worker: Mutex<Option<JoinHandle<()>>>,
    last_log_version: AtomicU64,
    progress_hwnd: AtomicIsize,
    progress: Mutex<Option<ProgressHandles>>,
    progress_done_at: Mutex<Option<Instant>>,
    close_balloon_shown: AtomicBool,
}

fn badge_text(snap: &UiSnapshot) -> &'static str {
    if snap.busy {
        "● 处理中…"
    } else if snap.enabled {
        "● 运行中"
    } else {
        "● 待命"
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
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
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

    let class_w = wide(PROGRESS_CLASS);
    let title_w = wide(if p.title.is_empty() { "正在开启代理" } else { &p.title });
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

    let close = create_button(hwnd, hinstance, "关闭", BTN_PRIMARY, 512, 244, 96, 36, ID_PROG_CLOSE);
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
                let cap = wide(if p.title.is_empty() { "正在开启代理" } else { &p.title });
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
    let snap = match rt.shared.lock() {
        Ok(s) => s.clone(),
        Err(_) => return,
    };
    set_text(rt.controls.header_badge, badge_text(&snap));
    STATUS_KIND.store(snap.status_kind as u32, Ordering::Relaxed);
    set_text(rt.controls.status_main, &snap.status_main);
    set_text(rt.controls.detail, &snap.detail);
    let backup_text = if snap.backup_path.is_empty() {
        "最近备份：尚未创建（开启代理时会自动备份系统代理、hosts 与网络配置）".to_string()
    } else {
        format!("最近备份：{}", snap.backup_path)
    };
    set_text(rt.controls.backup_line, &backup_text);
    InvalidateRect(rt.controls.status_main as HWND, std::ptr::null(), 1);
    InvalidateRect(rt.controls.header_badge as HWND, std::ptr::null(), 1);

    let can_enable = !snap.enabled && !snap.busy;
    EnableWindow(rt.controls.btn_enable as HWND, if can_enable { 1 } else { 0 });
    EnableWindow(rt.controls.btn_disable as HWND, if !snap.busy { 1 } else { 0 });
    EnableWindow(rt.controls.btn_refresh as HWND, if !snap.busy { 1 } else { 0 });

    let last = rt.last_log_version.load(Ordering::Relaxed);
    if last != snap.log_version {
        rt.last_log_version.store(snap.log_version, Ordering::Relaxed);
        // Win32 multiline EDIT controls need CRLF to render line breaks.
        let log_text = snap.log.replace("\r\n", "\n").replace('\n', "\r\n");
        set_text(rt.controls.edit_log, &log_text);
        let len = GetWindowTextLengthW(rt.controls.edit_log as HWND);
        SendMessageW(
            rt.controls.edit_log as HWND,
            EM_SETSEL as UINT,
            len as WPARAM,
            len as LPARAM,
        );
        SendMessageW(
            rt.controls.edit_log as HWND,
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
    let tip = wide("PhoneProxySwitch · 手机代理转发开关");
    let mut tip_buf = [0u16; 128];
    for (i, v) in tip.iter().take(127).enumerate() {
        tip_buf[i] = *v;
    }
    nid.szTip = tip_buf;
    Shell_NotifyIconW(NIM_ADD, &mut nid) != 0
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
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let show = wide("显示主窗口");
    let exit = wide("退出并恢复代理");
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
            "窗口已隐藏到系统托盘，代理保持后台运行；退出请右键托盘图标选择“退出并恢复代理”。",
        );
        if !rt.close_balloon_shown.swap(true, Ordering::SeqCst) {
            show_tray_balloon(
                hwnd,
                "PhoneProxySwitch 仍在后台运行",
                "代理保持开启。右键托盘图标选择“退出并恢复代理”可完全退出。",
            );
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

unsafe fn open_folder(hwnd: HWND, path: &Path) {
    let _ = std::fs::create_dir_all(path);
    let op = wide("open");
    let p = wide(&path.to_string_lossy());
    let r = ShellExecuteW(
        hwnd,
        op.as_ptr(),
        p.as_ptr(),
        std::ptr::null(),
        std::ptr::null(),
        SW_SHOWNORMAL,
    );
    if (r as isize) <= 32 {
        file_log("ERROR", &format!("打开目录失败: {}", path.display()));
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
                s.status_main = "● 正在开启代理…".to_string();
                s.status_kind = 0;
                s.detail = "正在备份当前网络设置并验证上游代理链路…".to_string();
                s.progress = Some(ProgressUi {
                    percent: 2,
                    title: "正在开启代理".to_string(),
                    step: "正在备份当前网络设置…".to_string(),
                    detail: "正在准备备份 Windows 系统代理、hosts 与其他网络配置…".to_string(),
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
            push_log_level(&rt.shared, "INFO", "已复制本地代理地址: http://127.0.0.1:8080");
        }
        ID_OPEN_LOGS => {
            open_folder(hwnd, &logs_dir());
        }
        ID_OPEN_BACKUP => {
            let path = rt
                .shared
                .lock()
                .ok()
                .map(|s| s.backup_path.clone())
                .unwrap_or_default();
            if !path.is_empty() && Path::new(&path).is_dir() {
                open_folder(hwnd, Path::new(&path));
            } else if let Some(latest) = latest_backup_dir() {
                open_folder(hwnd, &latest);
            } else {
                open_folder(hwnd, &backups_root());
            }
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
        WM_COMMAND => {
            let id = (wparam & 0xffff) as usize;
            handle_main_command(hwnd, id);
            0
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let ctl = WindowFromDC(hdc);
            let id = if ctl.is_null() { 0 } else { GetDlgCtrlID(ctl) as usize };
            SetBkMode(hdc, TRANSPARENT as i32);
            let header = matches!(id, ID_HDR_TITLE | ID_HDR_SUB | ID_HDR_BADGE);
            let on_page = matches!(id, ID_ACTION_HINT | ID_FOOTER);
            let color = match id {
                ID_HDR_TITLE | ID_HDR_BADGE => C_CARD,
                ID_HDR_SUB => C_HEADER_SUB,
                ID_ADDR_LABEL | ID_CARD_TITLE | ID_BACKUP_LINE | ID_LOG_HINT | ID_FOOTER => C_MUTED,
                ID_ADDR_VALUE => C_TEXT,
                ID_ADDR_INFO | ID_DETAIL | ID_ACTION_HINT => C_TEXT2,
                ID_STATUS_MAIN => status_color(),
                _ => C_TEXT,
            };
            SetTextColor(hdc, color);
            let brush = if header {
                theme().header_brush
            } else if on_page {
                theme().page_brush
            } else {
                theme().card_brush
            };
            brush as LRESULT
        }
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            SetBkColor(hdc, C_CARD);
            SetTextColor(hdc, C_TEXT2);
            theme().card_brush as LRESULT
        }
        WM_TIMER => {
            if let Some(rt) = RUNTIME.get() {
                let hinstance = GetModuleHandleW(std::ptr::null()) as HINSTANCE;
                update_ui(rt, hinstance);
            }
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
        hbrBackground: theme().page_brush as HBRUSH,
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
        hbrBackground: theme().card_brush as HBRUSH,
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
}

fn main() {
    install_panic_hook();
    init_file_logging();

    unsafe {
        SetProcessDPIAware();
        init_theme();
    }

    let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) as HINSTANCE };
    let class_w = wide(CLASS_NAME);

    // Single-instance check: if the app is already running (including hidden in
    // the tray), just bring the existing window back instead of starting twice.
    unsafe {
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

    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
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

    let title_w = wide("手机代理转发开关 · PhoneProxySwitch");
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_w.as_ptr(),
            title_w.as_ptr(),
            style | WS_VISIBLE,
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

    unsafe {
        // Background cards first (kept below labels/buttons via WS_CLIPSIBLINGS).
        create_panel(hwnd, hinstance, 1, 24, 20, 852, 132);
        create_panel(hwnd, hinstance, 0, 24, 164, 852, 104);
        create_panel(hwnd, hinstance, 0, 24, 346, 852, 162);
        create_panel(hwnd, hinstance, 0, 24, 522, 852, 190);

        // Hero header text
        create_label(hwnd, hinstance, "手机代理转发开关", 112, 30, 520, 40, ID_HDR_TITLE, theme().font_title, 0);
        create_label(hwnd, hinstance, "PhoneProxySwitch · USB / ADB 一键代理 · 自动检测 · 自动恢复 · 后台托盘运行", 114, 74, 620, 24, ID_HDR_SUB, theme().font_small, 0);
        let header_badge = create_label(hwnd, hinstance, "● 待命", 640, 48, 212, 30, ID_HDR_BADGE, theme().font_h2, SS_RIGHT);

        // Address card
        create_label(hwnd, hinstance, "本地 HTTP 代理地址", 44, 176, 340, 20, ID_ADDR_LABEL, theme().font_small, 0);
        create_label(hwnd, hinstance, "http://127.0.0.1:8080", 44, 198, 340, 42, ID_ADDR_VALUE, theme().font_mono, 0);
        create_label(hwnd, hinstance, "IP 127.0.0.1  ·  端口 8080  ·  认证：无\n路径：本机 → ADB / USB → 手机 Every Proxy 8080", 402, 190, 348, 52, ID_ADDR_INFO, theme().font_small, 0);
        create_button(hwnd, hinstance, "复制地址", BTN_SECONDARY, 760, 206, 96, 34, ID_COPY_ADDR);

        // Actions
        let btn_enable = create_button(hwnd, hinstance, "开启代理", BTN_PRIMARY, 24, 282, 220, 48, ID_ENABLE);
        let btn_disable = create_button(hwnd, hinstance, "关闭代理并恢复", BTN_SECONDARY, 256, 282, 204, 48, ID_DISABLE);
        let btn_refresh = create_button(hwnd, hinstance, "重新检测", BTN_GHOST, 472, 282, 116, 48, ID_REFRESH);
        create_label(hwnd, hinstance, "关闭窗口后在托盘后台运行", 604, 296, 272, 20, ID_ACTION_HINT, theme().font_small, SS_RIGHT);

        // Status card
        create_label(hwnd, hinstance, "运行状态", 44, 358, 200, 22, ID_CARD_TITLE, theme().font_h2, 0);
        create_button(hwnd, hinstance, "打开日志", BTN_SECONDARY, 660, 352, 92, 30, ID_OPEN_LOGS);
        create_button(hwnd, hinstance, "打开备份", BTN_SECONDARY, 760, 352, 92, 30, ID_OPEN_BACKUP);
        let status_main = create_label(hwnd, hinstance, "正在检测…", 44, 382, 808, 32, ID_STATUS_MAIN, theme().font_h1, 0);
        let detail = create_label(hwnd, hinstance, "正在检测 ADB 设备、端口 8080 与 Windows 系统代理…", 44, 416, 812, 50, ID_DETAIL, theme().font_small, 0);
        let backup_line = create_label(hwnd, hinstance, "最近备份：尚未创建（开启代理时会自动备份系统代理、hosts 与网络配置）", 44, 470, 812, 22, ID_BACKUP_LINE, theme().font_small, 0);

        // Log card
        create_label(hwnd, hinstance, "运行日志", 44, 534, 200, 22, ID_CARD_TITLE, theme().font_h2, 0);
        create_label(hwnd, hinstance, "自动写入 logs\\phone-proxy-switch.log", 460, 536, 396, 20, ID_LOG_HINT, theme().font_small, SS_RIGHT);
        let edit_class = wide("EDIT");
        let empty_w = wide("");
        let edit_log = CreateWindowExW(
            0,
            edit_class.as_ptr(),
            empty_w.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_VSCROLL | ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL,
            44,
            562,
            812,
            136,
            hwnd,
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null_mut(),
        );
        if !edit_log.is_null() {
            SendMessageW(edit_log, 0x0030, theme().font_log as WPARAM, 1);
        }

        // Footer hint
        create_label(hwnd, hinstance, "提示：关闭窗口将隐藏到托盘并保持代理；退出请右键托盘图标 → “退出并恢复代理”。", 24, 716, 852, 20, ID_FOOTER, theme().font_tiny, 0);

        let shared = Arc::new(Mutex::new(UiSnapshot::default()));
        {
            if let Ok(mut s) = shared.lock() {
                s.log = format!(
                    "[{}] 启动 PhoneProxySwitch v{}；日志文件：{}\n",
                    now_hms(),
                    env!("CARGO_PKG_VERSION"),
                    log_file_path().display()
                );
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
            controls: Controls {
                header_badge: header_badge as isize,
                status_main: status_main as isize,
                detail: detail as isize,
                backup_line: backup_line as isize,
                edit_log: edit_log as isize,
                btn_enable: btn_enable as isize,
                btn_disable: btn_disable as isize,
                btn_refresh: btn_refresh as isize,
            },
            worker: Mutex::new(Some(worker)),
            last_log_version: AtomicU64::new(u64::MAX),
            progress_hwnd: AtomicIsize::new(0),
            progress: Mutex::new(None),
            progress_done_at: Mutex::new(None),
            close_balloon_shown: AtomicBool::new(false),
        };
        let _ = RUNTIME.set(rt);

        SetTimer(hwnd, TIMER_ID, 250, None);
        ShowWindow(hwnd, SW_SHOW);
        // Explicitly set WS_VISIBLE so the window always appears even if the
        // launcher provided a SW_HIDE STARTUPINFO.
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_SHOWWINDOW,
        );
        UpdateWindow(hwnd);
        if let Some(rt) = RUNTIME.get() {
            update_ui(rt, hinstance);
            if add_tray_icon(hwnd) {
                push_log_level(&rt.shared, "INFO", "系统托盘图标已创建；关闭窗口后程序仍在后台运行。");
            } else {
                push_log_level(&rt.shared, "ERROR", "创建系统托盘图标失败；可通过重新运行程序唤回窗口。");
            }
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
