// Pure-Rust self-drawn controls.
//
// Every visible widget in the app (except the surrounding OS window frame) is
// painted by Rust code in this module or `widgets.rs`. No native STATIC, EDIT,
// COMBOBOX or message-box controls are used. All painting goes through an
// off-screen bitmap so child controls never flash or erase each other.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use winapi::shared::minwindef::{DWORD, HINSTANCE, LPARAM, LRESULT, UINT, WPARAM};
use winapi::shared::windef::{HBRUSH, HDC, HWND, POINT, RECT, SIZE};
use winapi::um::libloaderapi::GetModuleHandleW;
use winapi::um::winbase::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use winapi::um::wingdi::{
    GetTextColor, GetTextExtentPoint32W, IntersectClipRect, MoveToEx, LineTo, RestoreDC, SaveDC,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use winapi::um::winuser::{
    BeginPaint, ClientToScreen, CloseClipboard, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DrawTextW, EmptyClipboard, EndPaint, FillRect, GetCapture, GetClassNameW,
    GetClientRect, GetClipboardData, GetKeyState, GetNextDlgTabItem, GetParent,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowRect,
    InvalidateRect, IsWindow, KillTimer, LoadCursorW, OpenClipboard,
    ReleaseCapture, ScreenToClient, SendMessageW, SetCapture, SetClipboardData, SetCursor, SetFocus,
    SetTimer, SetWindowLongPtrW, ShowWindow, UpdateWindow, CF_UNICODETEXT, DT_CALCRECT,
    DT_CENTER, DT_EDITCONTROL, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE,
    DT_TOP, DT_VCENTER, DT_WORDBREAK, ES_MULTILINE, ES_PASSWORD, ES_READONLY, EM_SCROLLCARET,
    EM_SETSEL, HTCLIENT,
    IDC_HAND, IDC_IBEAM, SM_CYSCREEN, SS_CENTER, SS_RIGHT, SW_SHOWNOACTIVATE, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN,
    VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE,
    VK_TAB, VK_UP, WM_CAPTURECHANGED, WM_CHAR, WM_COPY, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_CUT,
    WM_DESTROY, WM_ENABLE, WM_ERASEBKGND, WM_GETTEXT, WM_GETTEXTLENGTH, WM_KEYDOWN, WM_KILLFOCUS,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCDESTROY, WM_PAINT, WM_SETFOCUS,
    WM_SETCURSOR, WM_SETTEXT, WM_TIMER, WM_COMMAND, WS_CHILD, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_POPUP, WS_TABSTOP, WS_VISIBLE,
};

use crate::constants::*;
use crate::theme::*;

const COMBO_ROW_H: i32 = 30;
const COMBO_MAX_ROWS: usize = 6;
const EDIT_TIMER: usize = 1;
const BLINK_MS: u32 = 530;

// ---------------------------------------------------------------------------
// Shared state
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct LabelState {
    text: String,
    font: isize,
    extra: u32,
}

#[derive(Clone)]
struct EditState {
    text: String,
    font: isize,
    password: bool,
    multiline: bool,
    readonly: bool,
    cue: String,
    focused: bool,
    caret: usize,
    scroll: i32,
    stick_bottom: bool,
    dragging: bool,
    drag_offset: i32,
    hover_thumb: bool,
    blink: bool,
    thumb_y: i32,
    thumb_h: i32,
    view_h: i32,
    max_scroll: i32,
    /// First UTF-16 code unit of an incoming surrogate pair from WM_CHAR.
    pending_high: Option<u16>,
}

#[derive(Clone)]
struct ComboState {
    items: Vec<(String, isize)>,
    selected: Option<usize>,
    font: isize,
    popup: isize,
    focused: bool,
    hover: Option<usize>,
    start: usize,
    click_opened: bool,
}

static LABELS: OnceLock<Mutex<HashMap<isize, LabelState>>> = OnceLock::new();
static EDITS: OnceLock<Mutex<HashMap<isize, EditState>>> = OnceLock::new();
static COMBOS: OnceLock<Mutex<HashMap<isize, ComboState>>> = OnceLock::new();

fn labels() -> &'static Mutex<HashMap<isize, LabelState>> {
    LABELS.get_or_init(|| Mutex::new(HashMap::new()))
}
fn edits() -> &'static Mutex<HashMap<isize, EditState>> {
    EDITS.get_or_init(|| Mutex::new(HashMap::new()))
}
fn combos() -> &'static Mutex<HashMap<isize, ComboState>> {
    COMBOS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Strip characters that cannot enter a single-line edit (control chars,
/// newlines) and keep only newlines plus printable characters in multiline
/// fields (which are read-only in this app, so this is a defensive helper).
fn sanitize_insert_text(text: &str, multiline: bool) -> String {
    normalize_newlines(text)
        .chars()
        .filter(|c| {
            let cp = *c as u32;
            if cp < 0x20 {
                multiline && *c == '\n'
            } else {
                cp != 0x7f && !c.is_control()
            }
        })
        .collect()
}

/// Combine a UTF-16 high/low surrogate pair received through WM_CHAR.
fn combine_surrogates(high: u16, low: u16) -> Option<char> {
    if !(0xD800..=0xDBFF).contains(&high) || !(0xDC00..=0xDFFF).contains(&low) {
        return None;
    }
    let cp = 0x10000 + ((((high as u32) - 0xD800) << 10) | ((low as u32) - 0xDC00));
    char::from_u32(cp)
}

fn crlf_wide(text: &str) -> Vec<u16> {
    let normalized = normalize_newlines(text).replace('\n', "\r\n");
    wide(&normalized)
}


unsafe fn copy_text_to_buffer(text: &str, buf: *mut u16, cap: usize) -> LRESULT {
    if buf.is_null() || cap == 0 {
        return 0;
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    let count = units.len().min(cap.saturating_sub(1));
    for (i, unit) in units.iter().take(count).enumerate() {
        *buf.add(i) = *unit;
    }
    *buf.add(count) = 0;
    count as LRESULT
}

unsafe fn measure_text_w(hdc: HDC, text: &str) -> i32 {
    if text.is_empty() {
        return 0;
    }
    let w = wide(text);
    let mut sz = SIZE { cx: 0, cy: 0 };
    GetTextExtentPoint32W(hdc, w.as_ptr(), (w.len() - 1) as i32, &mut sz);
    sz.cx
}

unsafe fn measure_multiline(hdc: HDC, text: &str, width: i32) -> i32 {
    if text.is_empty() {
        return 0;
    }
    let w = crlf_wide(text);
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: width.max(1),
        bottom: 0,
    };
    DrawTextW(
        hdc,
        w.as_ptr(),
        -1,
        &mut rc,
        DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL,
    )
    .max(0)
}

unsafe fn draw_outline(hdc: HDC, w: i32, h: i32, color: u32) {
    if w <= 1 || h <= 1 {
        return;
    }
    let top = RECT { left: 0, top: 0, right: w, bottom: 1 };
    let bottom = RECT { left: 0, top: h - 1, right: w, bottom: h };
    let left = RECT { left: 0, top: 0, right: 1, bottom: h };
    let right = RECT { left: w - 1, top: 0, right: w, bottom: h };
    fill_rect_color(hdc, &top, color);
    fill_rect_color(hdc, &bottom, color);
    fill_rect_color(hdc, &left, color);
    fill_rect_color(hdc, &right, color);
}

// ---------------------------------------------------------------------------
// Self-drawn label
// ---------------------------------------------------------------------------

pub(crate) unsafe fn create_label(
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
    let class_w = wide(LABEL_CLASS);
    let empty = wide("");
    let hwnd = CreateWindowExW(
        0,
        class_w.as_ptr(),
        empty.as_ptr(),
        WS_CHILD | WS_VISIBLE,
        x,
        y,
        w,
        h,
        parent,
        id as usize as winapi::shared::windef::HMENU,
        hinstance,
        std::ptr::null_mut(),
    );
    if !hwnd.is_null() {
        if let Ok(mut map) = labels().lock() {
            map.insert(
                hwnd as isize,
                LabelState {
                    text: text.to_string(),
                    font,
                    extra: extra_style,
                },
            );
        }
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
    hwnd
}

pub(crate) unsafe extern "system" fn label_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let state = labels()
                .lock()
                .ok()
                .and_then(|m| m.get(&(hwnd as isize)).cloned());
            let Some(state) = state else {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            };
            let mut ps = std::mem::zeroed();
            let _hdc = BeginPaint(hwnd, &mut ps);
            draw_double_buffered(hwnd, &ps, |mem, w, h| unsafe {
                let mut rc = RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: h,
                };
                let saved = SaveDC(mem);
                let brush = SendMessageW(
                    GetParent(hwnd),
                    WM_CTLCOLORSTATIC,
                    mem as WPARAM,
                    hwnd as LPARAM,
                ) as HBRUSH;
                let fg = GetTextColor(mem) as u32;
                if !brush.is_null() {
                    FillRect(mem, &rc, brush);
                } else {
                    let p = palette();
                    fill_rect_color(mem, &rc, p.card);
                }
                let old_font = if state.font != 0 {
                    SelectObject(mem, state.font as *mut winapi::ctypes::c_void)
                } else {
                    std::ptr::null_mut()
                };
                SetBkMode(mem, TRANSPARENT as i32);
                SetTextColor(mem, fg);
                let mut flags = DT_TOP | DT_NOPREFIX | DT_WORDBREAK;
                if state.extra & (SS_RIGHT as u32) != 0 {
                    flags |= DT_RIGHT;
                } else if state.extra & (SS_CENTER as u32) != 0 {
                    flags |= DT_CENTER;
                } else {
                    flags |= DT_LEFT;
                }
                let text_w = wide(&state.text);
                DrawTextW(mem, text_w.as_ptr(), -1, &mut rc, flags);
                if !old_font.is_null() {
                    SelectObject(mem, old_font);
                }
                RestoreDC(mem, saved);
            });
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_SETTEXT => {
            let text = if lparam == 0 {
                String::new()
            } else {
                let ptr = lparam as *const u16;
                let mut len = 0usize;
                while *ptr.add(len) != 0 {
                    len += 1;
                }
                String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
            };
            if let Ok(mut map) = labels().lock() {
                if let Some(state) = map.get_mut(&(hwnd as isize)) {
                    if state.text == text {
                        return 1;
                    }
                    state.text = text;
                }
            }
            InvalidateRect(hwnd, std::ptr::null(), 0);
            1
        }
        WM_GETTEXT => {
            let text = labels()
                .lock()
                .ok()
                .and_then(|m| m.get(&(hwnd as isize)).map(|s| s.text.clone()))
                .unwrap_or_default();
            copy_text_to_buffer(&text, lparam as *mut u16, wparam)
        }
        WM_GETTEXTLENGTH => labels()
            .lock()
            .ok()
            .and_then(|m| m.get(&(hwnd as isize)).map(|s| s.text.encode_utf16().count() as LRESULT))
            .unwrap_or(0),
        WM_NCDESTROY => {
            if let Ok(mut map) = labels().lock() {
                map.remove(&(hwnd as isize));
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ---------------------------------------------------------------------------
// Self-drawn edit (single-line input + read-only multiline viewer)
// ---------------------------------------------------------------------------

pub(crate) unsafe fn create_edit(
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
    let class_w = wide(EDIT_CLASS);
    let empty = wide("");
    let hwnd = CreateWindowExW(
        0,
        class_w.as_ptr(),
        empty.as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP,
        x,
        y,
        w,
        h,
        parent,
        id as usize as winapi::shared::windef::HMENU,
        hinstance,
        std::ptr::null_mut(),
    );
    if !hwnd.is_null() {
        let normalized = normalize_newlines(text);
        let caret = normalized.chars().count();
        if let Ok(mut map) = edits().lock() {
            map.insert(
                hwnd as isize,
                EditState {
                    text: normalized,
                    font,
                    password: extra_style & (ES_PASSWORD as u32) != 0,
                    multiline: extra_style & (ES_MULTILINE as u32) != 0,
                    readonly: extra_style & (ES_READONLY as u32) != 0,
                    cue: String::new(),
                    focused: false,
                    caret,
                    scroll: 0,
                    stick_bottom: false,
                    dragging: false,
                    drag_offset: 0,
                    hover_thumb: false,
                    blink: true,
                    thumb_y: 0,
                    thumb_h: 0,
                    view_h: 0,
                    max_scroll: 0,
                    pending_high: None,
                },
            );
        }
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
    hwnd
}

pub(crate) unsafe fn set_cue_banner(edit: HWND, text: &str) {
    if edit.is_null() {
        return;
    }
    if let Ok(mut map) = edits().lock() {
        if let Some(state) = map.get_mut(&(edit as isize)) {
            state.cue = text.to_string();
        }
    }
    InvalidateRect(edit, std::ptr::null(), 0);
}

unsafe fn edit_get_text(hwnd: HWND) -> Option<EditState> {
    edits().lock().ok().and_then(|m| m.get(&(hwnd as isize)).cloned())
}

unsafe fn edit_update<F: FnOnce(&mut EditState)>(hwnd: HWND, f: F) {
    if let Ok(mut map) = edits().lock() {
        if let Some(state) = map.get_mut(&(hwnd as isize)) {
            f(state);
        }
    }
}

unsafe fn clipboard_get_text() -> Option<String> {
    if OpenClipboard(std::ptr::null_mut()) == 0 {
        return None;
    }
    let handle = GetClipboardData(CF_UNICODETEXT as UINT);
    let mut result = None;
    if !handle.is_null() {
        let ptr = GlobalLock(handle) as *const u16;
        if !ptr.is_null() {
            let mut len = 0usize;
            while *ptr.add(len) != 0 && len < 1_000_000 {
                len += 1;
            }
            result = Some(String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len)));
            GlobalUnlock(handle);
        }
    }
    CloseClipboard();
    result
}

unsafe fn clipboard_set_text(text: &str) {
    if OpenClipboard(std::ptr::null_mut()) == 0 {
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
        // SetClipboardData takes ownership of hmem on success.
        SetClipboardData(CF_UNICODETEXT as UINT, hmem);
    }
    CloseClipboard();
}

unsafe fn edit_insert_text(hwnd: HWND, insert: &str) {
    let multiline = edit_get_text(hwnd).map(|s| s.multiline).unwrap_or(false);
    let clean = sanitize_insert_text(insert, multiline);
    edit_update(hwnd, |state| {
        if state.readonly {
            return;
        }
        let mut chars: Vec<char> = state.text.chars().collect();
        let pos = state.caret.min(chars.len());
        let added: Vec<char> = clean.chars().collect();
        let count = added.len();
        for (offset, ch) in added.into_iter().enumerate() {
            chars.insert(pos + offset, ch);
        }
        state.text = chars.into_iter().collect();
        state.caret = pos + count;
        state.blink = true;
    });
    InvalidateRect(hwnd, std::ptr::null(), 0);
}

unsafe fn edit_default_action(hwnd: HWND) {
    let parent = GetParent(hwnd);
    let mut buf = [0u16; 80];
    let n = GetClassNameW(parent, buf.as_mut_ptr(), buf.len() as i32);
    let class = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
    let id = if class == LOGIN_CLASS {
        ID_LOGIN_UNLOCK
    } else if class == SETTINGS_CLASS {
        ID_SET_SAVE
    } else {
        return;
    };
    SendMessageW(parent, WM_COMMAND, id as WPARAM, 0);
}

unsafe fn edit_hscroll_for(state: &EditState, hdc: HDC, avail: i32) -> i32 {
    let before: String = if state.password {
        "•".repeat(state.caret.min(state.text.chars().count()))
    } else {
        state.text.chars().take(state.caret).collect()
    };
    let before_w = measure_text_w(hdc, &before);
    (before_w - avail).max(0)
}

pub(crate) unsafe extern "system" fn edit_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let Some(state) = edit_get_text(hwnd) else {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            };
            let mut ps = std::mem::zeroed();
            let _hdc = BeginPaint(hwnd, &mut ps);
            let mut painted_scroll = state.scroll;
            let mut thumb_y = state.thumb_y;
            let mut thumb_h = state.thumb_h;
            let mut view_h = state.view_h;
            let mut max_scroll = state.max_scroll;
            draw_double_buffered(hwnd, &ps, |mem, w, h| unsafe {
                let full = RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: h,
                };
                let saved = SaveDC(mem);
                let brush = SendMessageW(
                    GetParent(hwnd),
                    WM_CTLCOLOREDIT,
                    mem as WPARAM,
                    hwnd as LPARAM,
                ) as HBRUSH;
                let fg = GetTextColor(mem) as u32;
                if !brush.is_null() {
                    FillRect(mem, &full, brush);
                } else {
                    let p = palette();
                    fill_rect_color(mem, &full, p.input);
                }
                let p = palette();
                let border = if state.focused { p.accent } else { p.border };
                draw_outline(mem, w, h, border);

                let old_font = if state.font != 0 {
                    SelectObject(mem, state.font as *mut winapi::ctypes::c_void)
                } else {
                    std::ptr::null_mut()
                };
                SetBkMode(mem, TRANSPARENT as i32);
                SetTextColor(mem, fg);

                if state.multiline {
                    let pad = 12;
                    let viewport = (h - pad * 2).max(1);
                    let scrollbar_w = 16;
                    let content_w = (w - pad * 2 - scrollbar_w).max(20);
                    let total_h = measure_multiline(mem, &state.text, content_w);
                    let max_sc = (total_h - viewport).max(0);
                    let mut sc = if state.scroll == i32::MAX {
                        max_sc
                    } else {
                        state.scroll.clamp(0, max_sc)
                    };
                    if max_sc == 0 {
                        sc = 0;
                    }
                    painted_scroll = sc;
                    max_scroll = max_sc;
                    view_h = viewport;
                    let saved_clip = SaveDC(mem);
                    IntersectClipRect(mem, pad, pad, w - pad - scrollbar_w, h - pad);
                    let text_w = crlf_wide(&state.text);
                    let mut trc = RECT {
                        left: pad,
                        top: pad - sc,
                        right: pad + content_w,
                        bottom: pad - sc + total_h.max(viewport) + 8,
                    };
                    DrawTextW(
                        mem,
                        text_w.as_ptr(),
                        -1,
                        &mut trc,
                        DT_LEFT | DT_TOP | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL,
                    );
                    RestoreDC(mem, saved_clip);

                    if total_h > viewport && max_sc > 0 {
                        let track_top = pad;
                        let track_bottom = h - pad;
                        let tx0 = w - 11;
                        let tx1 = w - 7;
                        fill_rounded(
                            mem,
                            tx0,
                            track_top,
                            tx1,
                            track_bottom,
                            4,
                            p.border,
                            p.border,
                        );
                        let th = (((viewport as i64) * (viewport as i64)) / (total_h.max(1) as i64))
                            .max(26) as i32;
                        let th = th.min(viewport);
                        let ty = track_top
                            + (((viewport - th) as i64 * sc as i64) / (max_sc.max(1) as i64)) as i32;
                        thumb_y = ty;
                        thumb_h = th;
                        let thumb_color = if state.dragging || state.hover_thumb || state.focused {
                            p.accent
                        } else {
                            p.muted
                        };
                        fill_rounded(mem, tx0, ty, tx1, ty + th, 4, thumb_color, thumb_color);
                    } else {
                        thumb_y = 0;
                        thumb_h = 0;
                    }
                } else {
                    let pad = 10;
                    let avail = (w - pad * 2).max(1);
                    let disp = if state.password {
                        "•".repeat(state.text.chars().count())
                    } else {
                        state.text.clone()
                    };
                    let hs = edit_hscroll_for(&state, mem, avail);
                    let saved_clip = SaveDC(mem);
                    IntersectClipRect(mem, pad, 2, w - pad, h - 2);
                    if !disp.is_empty() {
                        let total_w = measure_text_w(mem, &disp);
                        let disp_w = wide(&disp);
                        let mut trc = RECT {
                            left: pad - hs,
                            top: 0,
                            right: pad - hs + total_w + 24,
                            bottom: h,
                        };
                        DrawTextW(
                            mem,
                            disp_w.as_ptr(),
                            -1,
                            &mut trc,
                            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                        );
                    } else if !state.cue.is_empty() {
                        SetTextColor(mem, p.muted);
                        let cue_w = wide(&state.cue);
                        let mut trc = RECT {
                            left: pad,
                            top: 0,
                            right: w - pad,
                            bottom: h,
                        };
                        DrawTextW(
                            mem,
                            cue_w.as_ptr(),
                            -1,
                            &mut trc,
                            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
                        );
                    }
                    if state.focused && state.blink && !state.readonly {
                        let before: String = if state.password {
                            "•".repeat(state.caret.min(state.text.chars().count()))
                        } else {
                            state.text.chars().take(state.caret).collect()
                        };
                        let cx = pad + measure_text_w(mem, &before) - hs;
                        if cx >= pad - 1 && cx <= w - pad {
                            let caret_rc = RECT {
                                left: cx,
                                top: 6,
                                right: cx + 1,
                                bottom: h - 6,
                            };
                            fill_rect_color(mem, &caret_rc, fg);
                        }
                    }
                    RestoreDC(mem, saved_clip);
                }
                if !old_font.is_null() {
                    SelectObject(mem, old_font);
                }
                RestoreDC(mem, saved);
            });
            edit_update(hwnd, |s| {
                s.scroll = painted_scroll;
                s.thumb_y = thumb_y;
                s.thumb_h = thumb_h;
                s.view_h = view_h;
                s.max_scroll = max_scroll;
            });
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_SETCURSOR => {
            if (lparam as UINT & 0xffff) == HTCLIENT as UINT {
                let cur = LoadCursorW(std::ptr::null_mut(), IDC_IBEAM as *const u16);
                if !cur.is_null() {
                    SetCursor(cur);
                    return 1;
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_SETFOCUS => {
            edit_update(hwnd, |s| {
                s.focused = true;
                s.blink = true;
                if !s.multiline {
                    s.caret = s.caret.min(s.text.chars().count());
                }
            });
            SetTimer(hwnd, EDIT_TIMER, BLINK_MS, None);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_KILLFOCUS => {
            edit_update(hwnd, |s| {
                s.focused = false;
                s.dragging = false;
                s.blink = true;
                s.pending_high = None;
            });
            KillTimer(hwnd, EDIT_TIMER);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_TIMER => {
            if wparam == EDIT_TIMER {
                edit_update(hwnd, |s| s.blink = !s.blink);
                InvalidateRect(hwnd, std::ptr::null(), 0);
                0
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_ENABLE => {
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_SETTEXT => {
            let text = if lparam == 0 {
                String::new()
            } else {
                let ptr = lparam as *const u16;
                let mut len = 0usize;
                while *ptr.add(len) != 0 {
                    len += 1;
                }
                String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
            };
            let normalized = normalize_newlines(&text);
            let chars = normalized.chars().count();
            edit_update(hwnd, |s| {
                s.text = normalized;
                s.caret = chars;
                s.pending_high = None;
                if s.readonly && s.multiline {
                    if s.stick_bottom {
                        s.scroll = i32::MAX;
                    } else {
                        s.scroll = s.scroll.clamp(0, s.max_scroll);
                    }
                }
            });
            InvalidateRect(hwnd, std::ptr::null(), 0);
            1
        }
        WM_GETTEXT => {
            let text = edit_get_text(hwnd).map(|s| s.text).unwrap_or_default();
            copy_text_to_buffer(&text, lparam as *mut u16, wparam)
        }
        WM_GETTEXTLENGTH => edit_get_text(hwnd)
            .map(|s| s.text.encode_utf16().count() as LRESULT)
            .unwrap_or(0),
        x if x == EM_SETSEL as UINT || x == EM_SCROLLCARET as UINT => {
            if msg == EM_SCROLLCARET as UINT {
                edit_update(hwnd, |s| {
                    if s.readonly && s.multiline {
                        s.stick_bottom = true;
                        s.scroll = i32::MAX;
                        s.blink = true;
                    }
                });
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_LBUTTONDOWN => {
            SetFocus(hwnd);
            let x = (lparam & 0xffff) as i16 as i32;
            let y = ((lparam >> 16) & 0xffff) as i16 as i32;
            let state = edit_get_text(hwnd);
            if let Some(state) = state {
                if state.multiline && state.readonly {
                    edit_update(hwnd, |s| s.blink = true);
                    if x >= 0 && state.max_scroll > 0 {
                        let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                        GetClientRect(hwnd, &mut rc);
                        if x >= rc.right - 18 {
                            if y >= state.thumb_y && y <= state.thumb_y + state.thumb_h.max(1) {
                                edit_update(hwnd, |s| {
                                    s.dragging = true;
                                    s.drag_offset = y - s.thumb_y;
                                    s.stick_bottom = false;
                                });
                                SetCapture(hwnd);
                            } else {
                                let viewport = state.view_h.max(1);
                                let seen = (y - 12).clamp(0, viewport);
                                let new_scroll = ((state.max_scroll as i64 * seen as i64) / viewport as i64)
                                    as i32;
                                edit_update(hwnd, |s| {
                                    s.scroll = new_scroll;
                                    s.stick_bottom = false;
                                    s.dragging = true;
                                    s.drag_offset = s.thumb_h.max(1) / 2;
                                });
                                SetCapture(hwnd);
                            }
                        } else {
                            edit_update(hwnd, |s| s.hover_thumb = false);
                        }
                    }
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                } else if !state.readonly && !state.multiline {
                    let mut target_caret = 0usize;
                    let hdc = winapi::um::winuser::GetDC(hwnd);
                    if !hdc.is_null() {
                        let old_font = if state.font != 0 {
                            SelectObject(hdc, state.font as *mut winapi::ctypes::c_void)
                        } else {
                            std::ptr::null_mut()
                        };
                        let mut c_rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                        GetClientRect(hwnd, &mut c_rc);
                        let avail = (c_rc.right - 20).max(1);
                        let hs = edit_hscroll_for(&state, hdc, avail);
                        let disp: Vec<char> = if state.password {
                            "•".repeat(state.text.chars().count()).chars().collect()
                        } else {
                            state.text.chars().collect()
                        };
                        let target = x - 10 + hs;
                        let mut acc = 0i32;
                        for (i, ch) in disp.iter().enumerate() {
                            let cw = measure_text_w(hdc, &ch.to_string());
                            if acc + cw / 2 >= target {
                                break;
                            }
                            acc += cw;
                            target_caret = i + 1;
                        }
                        if !old_font.is_null() {
                            SelectObject(hdc, old_font);
                        }
                        winapi::um::winuser::ReleaseDC(hwnd, hdc);
                    }
                    edit_update(hwnd, |s| {
                        s.caret = target_caret.min(s.text.chars().count());
                        s.blink = true;
                    });
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
            0
        }
        WM_MOUSEMOVE => {
            let state = edit_get_text(hwnd);
            if let Some(state) = state {
                if state.multiline && state.readonly {
                    let x = (lparam & 0xffff) as i16 as i32;
                    let y = ((lparam >> 16) & 0xffff) as i16 as i32;
                    if state.dragging {
                        let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                        GetClientRect(hwnd, &mut rc);
                        let track_top = 12;
                        let track_h = (rc.bottom - 24 - state.thumb_h).max(1);
                        let rel = (y - state.drag_offset - track_top).clamp(0, track_h);
                        let new_scroll = ((state.max_scroll as i64 * rel as i64) / track_h as i64) as i32;
                        edit_update(hwnd, |s| {
                            s.scroll = new_scroll;
                            s.stick_bottom = false;
                        });
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    } else if x >= rc_scroll_x(hwnd) {
                        let over = y >= state.thumb_y && y <= state.thumb_y + state.thumb_h.max(1);
                        if over != state.hover_thumb {
                            edit_update(hwnd, |s| s.hover_thumb = over);
                            InvalidateRect(hwnd, std::ptr::null(), 0);
                        }
                    }
                }
            }
            0
        }
        WM_LBUTTONUP => {
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
            edit_update(hwnd, |s| {
                s.dragging = false;
            });
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_CAPTURECHANGED => {
            edit_update(hwnd, |s| s.dragging = false);
            0
        }
        WM_MOUSEWHEEL => {
            let state = match edit_get_text(hwnd) {
                Some(s) if s.multiline && s.readonly => s,
                _ => {
                    // Let the settings window scroll its whole page when a
                    // single-line input receives the wheel message.
                    return SendMessageW(GetParent(hwnd), WM_MOUSEWHEEL, wparam, lparam);
                }
            };
            let delta = ((wparam >> 16) & 0xffff) as i16 as i32;
            let step = (delta / 120) * 54;
            if step != 0 && state.max_scroll > 0 {
                edit_update(hwnd, |s| {
                    let cur = if s.scroll == i32::MAX { s.max_scroll } else { s.scroll };
                    s.scroll = (cur - step).clamp(0, s.max_scroll);
                    s.stick_bottom = false;
                });
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        x if x == WM_COPY as UINT => {
            if let Some(state) = edit_get_text(hwnd) {
                if !state.password {
                    clipboard_set_text(&state.text);
                }
            }
            0
        }
        x if x == WM_CUT as UINT => {
            // No selection model; never allow a password edit to leak via cut.
            0
        }
        WM_CHAR => {
            let state = match edit_get_text(hwnd) {
                Some(s) if !s.readonly && !s.multiline => s,
                _ => return 0,
            };
            let unit = wparam as u16;
            let ch = wparam as u32;
            if ch == 8 {
                edit_update(hwnd, |s| {
                    s.pending_high = None;
                    let mut chars: Vec<char> = s.text.chars().collect();
                    if s.caret > 0 && s.caret <= chars.len() {
                        chars.remove(s.caret - 1);
                        s.caret -= 1;
                        s.text = chars.into_iter().collect();
                        s.blink = true;
                    }
                });
                let _ = state;
                InvalidateRect(hwnd, std::ptr::null(), 0);
            } else if (0xD800..=0xDBFF).contains(&unit) {
                edit_update(hwnd, |s| s.pending_high = Some(unit));
            } else if (0xDC00..=0xDFFF).contains(&unit) {
                let high = state.pending_high;
                edit_update(hwnd, |s| s.pending_high = None);
                if let Some(hi) = high {
                    if let Some(c) = combine_surrogates(hi, unit) {
                        edit_insert_text(hwnd, &c.to_string());
                    }
                }
            } else {
                edit_update(hwnd, |s| s.pending_high = None);
                if ch >= 32 && ch != 127 {
                    if let Some(c) = char::from_u32(ch) {
                        let s = c.to_string();
                        edit_insert_text(hwnd, &s);
                    }
                }
            }
            0
        }
        WM_KEYDOWN => {
            let state = match edit_get_text(hwnd) {
                Some(s) => s,
                None => return 0,
            };
            let vk = wparam as i32;
            let ctrl = (GetKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0;
            if ctrl {
                match vk {
                    0x41 => return 0, // Ctrl+A (selection is not modelled)
                    0x43 => {
                        if !state.password {
                            clipboard_set_text(&state.text);
                        }
                        return 0;
                    }
                    0x56 => {
                        if !state.readonly {
                            if let Some(pasted) = clipboard_get_text() {
                                if state.multiline {
                                    // multiline fields are read-only in this app
                                } else {
                                    edit_insert_text(hwnd, &pasted);
                                }
                            }
                        }
                        return 0;
                    }
                    _ => {}
                }
            }
            if vk == VK_ESCAPE {
                // Let the page/dialog decide (settings/law windows close on Esc).
                return SendMessageW(GetParent(hwnd), WM_KEYDOWN, wparam, lparam);
            }
            if !state.readonly && !state.multiline {
                match vk {
                    x if x == VK_BACK => {
                        edit_update(hwnd, |s| {
                            let mut chars: Vec<char> = s.text.chars().collect();
                            if s.caret > 0 && s.caret <= chars.len() {
                                chars.remove(s.caret - 1);
                                s.caret -= 1;
                                s.text = chars.into_iter().collect();
                                s.blink = true;
                            }
                        });
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        0
                    }
                    x if x == VK_DELETE => {
                        edit_update(hwnd, |s| {
                            let mut chars: Vec<char> = s.text.chars().collect();
                            if s.caret < chars.len() {
                                chars.remove(s.caret);
                                s.text = chars.into_iter().collect();
                                s.blink = true;
                            }
                        });
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        0
                    }
                    x if x == VK_LEFT => {
                        edit_update(hwnd, |s| {
                            s.caret = s.caret.saturating_sub(1);
                            s.blink = true;
                        });
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        0
                    }
                    x if x == VK_RIGHT => {
                        edit_update(hwnd, |s| {
                            s.caret = (s.caret + 1).min(s.text.chars().count());
                            s.blink = true;
                        });
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        0
                    }
                    x if x == VK_HOME => {
                        edit_update(hwnd, |s| {
                            s.caret = 0;
                            s.blink = true;
                        });
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        0
                    }
                    x if x == VK_END => {
                        edit_update(hwnd, |s| {
                            s.caret = s.text.chars().count();
                            s.blink = true;
                        });
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        0
                    }
                    x if x == VK_RETURN => {
                        edit_default_action(hwnd);
                        0
                    }
                    x if x == VK_TAB => {
                        let parent = GetParent(hwnd);
                        let shift = (GetKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0;
                        let next = GetNextDlgTabItem(parent, hwnd, if shift { 1 } else { 0 });
                        if !next.is_null() {
                            SetFocus(next);
                        }
                        0
                    }
                    _ => DefWindowProcW(hwnd, msg, wparam, lparam),
                }
            } else if state.readonly && state.multiline {
                let viewport = state.view_h.max(1);
                match vk {
                    x if x == VK_PRIOR => {
                        edit_update(hwnd, |s| {
                            let cur = if s.scroll == i32::MAX { s.max_scroll } else { s.scroll };
                            s.scroll = (cur - viewport).clamp(0, s.max_scroll);
                            s.stick_bottom = false;
                        });
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        0
                    }
                    x if x == VK_NEXT || x == VK_SPACE => {
                        edit_update(hwnd, |s| {
                            let cur = if s.scroll == i32::MAX { s.max_scroll } else { s.scroll };
                            s.scroll = (cur + viewport).clamp(0, s.max_scroll);
                            s.stick_bottom = false;
                        });
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        0
                    }
                    x if x == VK_UP => {
                        edit_update(hwnd, |s| {
                            let cur = if s.scroll == i32::MAX { s.max_scroll } else { s.scroll };
                            s.scroll = (cur - 42).clamp(0, s.max_scroll);
                            s.stick_bottom = false;
                        });
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        0
                    }
                    x if x == VK_DOWN => {
                        edit_update(hwnd, |s| {
                            let cur = if s.scroll == i32::MAX { s.max_scroll } else { s.scroll };
                            s.scroll = (cur + 42).clamp(0, s.max_scroll);
                            s.stick_bottom = false;
                        });
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        0
                    }
                    x if x == VK_HOME => {
                        edit_update(hwnd, |s| {
                            s.scroll = 0;
                            s.stick_bottom = false;
                        });
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        0
                    }
                    x if x == VK_END => {
                        edit_update(hwnd, |s| {
                            s.scroll = i32::MAX;
                            s.stick_bottom = true;
                        });
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        0
                    }
                    x if x == VK_TAB => {
                        let parent = GetParent(hwnd);
                        let shift = (GetKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0;
                        let next = GetNextDlgTabItem(parent, hwnd, if shift { 1 } else { 0 });
                        if !next.is_null() {
                            SetFocus(next);
                        }
                        0
                    }
                    _ => DefWindowProcW(hwnd, msg, wparam, lparam),
                }
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_DESTROY => {
            KillTimer(hwnd, EDIT_TIMER);
            0
        }
        WM_NCDESTROY => {
            if let Ok(mut map) = edits().lock() {
                map.remove(&(hwnd as isize));
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn rc_scroll_x(hwnd: HWND) -> i32 {
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    GetClientRect(hwnd, &mut rc);
    rc.right - 18
}

// ---------------------------------------------------------------------------
// Self-drawn combo box + popup list
// ---------------------------------------------------------------------------

pub(crate) unsafe fn create_combo(
    parent: HWND,
    hinstance: HINSTANCE,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: usize,
    font: isize,
) -> HWND {
    let class_w = wide(COMBO_CLASS);
    let empty = wide("");
    let hwnd = CreateWindowExW(
        0,
        class_w.as_ptr(),
        empty.as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP,
        x,
        y,
        w,
        h,
        parent,
        id as usize as winapi::shared::windef::HMENU,
        hinstance,
        std::ptr::null_mut(),
    );
    if !hwnd.is_null() {
        if let Ok(mut map) = combos().lock() {
            map.insert(
                hwnd as isize,
                ComboState {
                    items: Vec::new(),
                    selected: None,
                    font,
                    popup: 0,
                    focused: false,
                    hover: None,
                    start: 0,
                    click_opened: false,
                },
            );
        }
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
    hwnd
}

pub(crate) unsafe fn combo_clear(hwnd: HWND) {
    if hwnd.is_null() {
        return;
    }
    if let Ok(mut map) = combos().lock() {
        if let Some(state) = map.get_mut(&(hwnd as isize)) {
            state.items.clear();
            state.selected = None;
            state.hover = None;
            state.start = 0;
        }
    }
    InvalidateRect(hwnd, std::ptr::null(), 0);
}

pub(crate) unsafe fn combo_add_item(hwnd: HWND, text: &str, data: isize) -> usize {
    if hwnd.is_null() {
        return usize::MAX;
    }
    let mut index = usize::MAX;
    if let Ok(mut map) = combos().lock() {
        if let Some(state) = map.get_mut(&(hwnd as isize)) {
            state.items.push((text.to_string(), data));
            index = state.items.len() - 1;
        }
    }
    InvalidateRect(hwnd, std::ptr::null(), 0);
    index
}

pub(crate) unsafe fn combo_select_index(hwnd: HWND, index: usize) {
    if hwnd.is_null() {
        return;
    }
    if let Ok(mut map) = combos().lock() {
        if let Some(state) = map.get_mut(&(hwnd as isize)) {
            if index < state.items.len() {
                state.selected = Some(index);
            }
        }
    }
    InvalidateRect(hwnd, std::ptr::null(), 0);
}

pub(crate) unsafe fn combo_selected_index(hwnd: HWND) -> Option<usize> {
    if hwnd.is_null() {
        return None;
    }
    combos()
        .lock()
        .ok()
        .and_then(|m| m.get(&(hwnd as isize)).and_then(|s| s.selected))
}

pub(crate) unsafe fn combo_selected_data(hwnd: HWND) -> Option<isize> {
    let idx = combo_selected_index(hwnd)?;
    combos().lock().ok().and_then(|m| {
        m.get(&(hwnd as isize))
            .and_then(|s| s.items.get(idx).map(|(_, data)| *data))
    })
}

unsafe fn combo_state(hwnd: HWND) -> Option<ComboState> {
    combos().lock().ok().and_then(|m| m.get(&(hwnd as isize)).cloned())
}

unsafe fn combo_update<F: FnOnce(&mut ComboState)>(hwnd: HWND, f: F) {
    if let Ok(mut map) = combos().lock() {
        if let Some(state) = map.get_mut(&(hwnd as isize)) {
            f(state);
        }
    }
}

unsafe fn close_combo_popup(combo: HWND) {
    let popup = combos().lock().ok().and_then(|mut map| {
        map.get_mut(&(combo as isize)).and_then(|s| {
            let p = s.popup;
            s.popup = 0;
            s.hover = None;
            s.click_opened = false;
            if p != 0 { Some(p) } else { None }
        })
    });
    if let Some(p) = popup {
        let popup_hwnd = p as HWND;
        if IsWindow(popup_hwnd) != 0 {
            DestroyWindow(popup_hwnd);
        }
    }
    if GetCapture() == combo {
        ReleaseCapture();
    }
}

unsafe fn combo_open_popup(combo: HWND) {
    let Some(state) = combo_state(combo) else {
        return;
    };
    if state.popup != 0 || state.items.is_empty() {
        return;
    }
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    GetWindowRect(combo, &mut rc);
    let count = state.items.len();
    let visible = count.min(COMBO_MAX_ROWS);
    let popup_w = rc.right - rc.left;
    let popup_h = 8 + visible as i32 * COMBO_ROW_H;
    let x = rc.left;
    let mut y = rc.bottom + 2;
    if y + popup_h > GetSystemMetrics(SM_CYSCREEN) {
        y = (rc.top - popup_h - 2).max(0);
    }
    let start = state
        .selected
        .unwrap_or(0)
        .saturating_sub(visible / 2)
        .min(count.saturating_sub(visible));
    let class_w = wide(COMBO_POPUP_CLASS);
    let empty = wide("");
    let popup = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        class_w.as_ptr(),
        empty.as_ptr(),
        WS_POPUP,
        x,
        y,
        popup_w,
        popup_h,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        GetModuleHandleW(std::ptr::null()) as HINSTANCE,
        std::ptr::null_mut(),
    );
    if popup.is_null() {
        return;
    }
    SetWindowLongPtrW(popup, 0, combo as isize);
    combo_update(combo, |s| {
        s.popup = popup as isize;
        s.hover = s.selected;
        s.start = start;
    });
    ShowWindow(popup, SW_SHOWNOACTIVATE);
    UpdateWindow(popup);
    SetCapture(combo);
}

unsafe fn combo_popup_hit(combo: HWND, popup: HWND, lparam: LPARAM) -> Option<usize> {
    let state = combo_state(combo)?;
    if popup.is_null() || state.popup == 0 {
        return None;
    }
    let x = (lparam & 0xffff) as i16 as i32;
    let y = ((lparam >> 16) & 0xffff) as i16 as i32;
    let mut pt = POINT { x, y };
    ClientToScreen(combo, &mut pt);
    ScreenToClient(popup, &mut pt);
    let mut prc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    GetClientRect(popup, &mut prc);
    if pt.x < 0 || pt.x >= prc.right || pt.y < 4 || pt.y >= prc.bottom - 4 {
        return None;
    }
    let row = ((pt.y - 4) / COMBO_ROW_H) as usize;
    let idx = state.start + row;
    if idx < state.items.len() {
        Some(idx)
    } else {
        None
    }
}

unsafe fn combo_commit(combo: HWND, index: usize) {
    let valid = combo_state(combo)
        .map(|s| index < s.items.len())
        .unwrap_or(false);
    if valid {
        combo_update(combo, |s| s.selected = Some(index));
    }
    close_combo_popup(combo);
    InvalidateRect(combo, std::ptr::null(), 0);
}

pub(crate) unsafe extern "system" fn combo_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let Some(state) = combo_state(hwnd) else {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            };
            let mut ps = std::mem::zeroed();
            let _hdc = BeginPaint(hwnd, &mut ps);
            draw_double_buffered(hwnd, &ps, |mem, w, h| unsafe {
                let p = palette();
                let border = if state.focused || state.popup != 0 {
                    p.accent
                } else {
                    p.border
                };
                let full = RECT { left: 0, top: 0, right: w, bottom: h };
                fill_rect_color(mem, &full, p.card);
                fill_rounded(mem, 0, 0, w, h, 16, p.input, border);
                let saved = SaveDC(mem);
                let old_font = if state.font != 0 {
                    SelectObject(mem, state.font as *mut winapi::ctypes::c_void)
                } else {
                    SelectObject(mem, theme().font_small as *mut winapi::ctypes::c_void)
                };
                SetBkMode(mem, TRANSPARENT as i32);
                SetTextColor(mem, p.text);
                let selected_text = state
                    .selected
                    .and_then(|i| state.items.get(i).map(|(t, _)| t.as_str()))
                    .unwrap_or("");
                if !selected_text.is_empty() {
                    let text_w = wide(selected_text);
                    let mut trc = RECT {
                        left: 12,
                        top: 0,
                        right: w - 30,
                        bottom: h,
                    };
                    DrawTextW(
                        mem,
                        text_w.as_ptr(),
                        -1,
                        &mut trc,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
                    );
                }
                // Custom chevron.
                let pen = winapi::um::wingdi::CreatePen(
                    winapi::um::wingdi::PS_SOLID as i32,
                    2,
                    p.muted,
                );
                let old_pen = SelectObject(mem, pen as *mut winapi::ctypes::c_void);
                let cx = w - 20;
                let cy = h / 2;
                MoveToEx(mem, cx, cy - 2, std::ptr::null_mut());
                LineTo(mem, cx + 5, cy + 3);
                LineTo(mem, cx + 10, cy - 2);
                SelectObject(mem, old_pen);
                winapi::um::wingdi::DeleteObject(pen as *mut winapi::ctypes::c_void);
                SelectObject(mem, old_font);
                RestoreDC(mem, saved);
            });
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_SETFOCUS => {
            combo_update(hwnd, |s| s.focused = true);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_KILLFOCUS => {
            combo_update(hwnd, |s| s.focused = false);
            close_combo_popup(hwnd);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_LBUTTONDOWN => {
            if let Some(state) = combo_state(hwnd) {
                SetFocus(hwnd);
                if state.popup != 0 {
                    let popup = state.popup as HWND;
                    if combo_popup_hit(hwnd, popup, lparam).is_none() {
                        close_combo_popup(hwnd);
                    }
                } else {
                    combo_open_popup(hwnd);
                    combo_update(hwnd, |s| s.click_opened = true);
                }
            }
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_MOUSEMOVE => {
            if let Some(state) = combo_state(hwnd) {
                if state.popup != 0 {
                    let popup = state.popup as HWND;
                    let hit = combo_popup_hit(hwnd, popup, lparam);
                    if hit != state.hover {
                        combo_update(hwnd, |s| s.hover = hit);
                        InvalidateRect(popup, std::ptr::null(), 0);
                    }
                }
            }
            0
        }
        WM_LBUTTONUP => {
            if let Some(state) = combo_state(hwnd) {
                if state.popup != 0 {
                    let popup = state.popup as HWND;
                    let hit = combo_popup_hit(hwnd, popup, lparam);
                    if state.click_opened {
                        // The release that follows the opening click lands on the field, not the list.
                        combo_update(hwnd, |s| s.click_opened = false);
                    } else if let Some(idx) = hit {
                        combo_commit(hwnd, idx);
                    } else {
                        close_combo_popup(hwnd);
                    }
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
            0
        }
        WM_MOUSEWHEEL => {
            let opened = combo_state(hwnd).map(|s| s.popup != 0).unwrap_or(false);
            if opened {
                if let Some(state) = combo_state(hwnd) {
                    if state.popup != 0 {
                        let popup = state.popup as HWND;
                        let delta = ((wparam >> 16) & 0xffff) as i16 as i32;
                        let count = state.items.len();
                        let visible = count.min(COMBO_MAX_ROWS);
                        let step = if delta > 0 { -1 } else { 1 };
                        let max_start = count.saturating_sub(visible);
                        let new_start =
                            (state.start as i32 + step).clamp(0, max_start as i32) as usize;
                        if new_start != state.start {
                            combo_update(hwnd, |s| s.start = new_start);
                            InvalidateRect(popup, std::ptr::null(), 0);
                        }
                    }
                }
                0
            } else {
                // Closed dropdown: let a scrollable settings page handle the wheel.
                SendMessageW(GetParent(hwnd), WM_MOUSEWHEEL, wparam, lparam)
            }
        }
        WM_CAPTURECHANGED => {
            let open = combo_state(hwnd).map(|s| s.popup != 0).unwrap_or(false);
            if open {
                close_combo_popup(hwnd);
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_KEYDOWN => {
            let Some(state) = combo_state(hwnd) else {
                return 0;
            };
            let vk = wparam as i32;
            if state.popup != 0 {
                let popup = state.popup as HWND;
                let count = state.items.len();
                let visible = count.min(COMBO_MAX_ROWS);
                match vk {
                    x if x == VK_ESCAPE => {
                        close_combo_popup(hwnd);
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                    x if x == VK_RETURN || x == VK_SPACE => {
                        if let Some(idx) = state.hover.or(state.selected) {
                            combo_commit(hwnd, idx);
                        } else {
                            close_combo_popup(hwnd);
                        }
                    }
                    x if x == VK_UP || x == VK_DOWN => {
                        let cur = state.hover.or(state.selected).unwrap_or(0) as i32;
                        let next = if x == VK_UP { cur - 1 } else { cur + 1 }
                            .clamp(0, count.saturating_sub(1) as i32) as usize;
                        let mut start = state.start;
                        if next < start {
                            start = next;
                        } else if next >= start + visible {
                            start = next + 1 - visible;
                        }
                        let max_start = count.saturating_sub(visible);
                        combo_update(hwnd, |s| {
                            s.hover = Some(next);
                            s.start = start.min(max_start);
                        });
                        InvalidateRect(popup, std::ptr::null(), 0);
                    }
                    _ => {}
                }
                0
            } else {
                if vk == VK_RETURN || vk == VK_SPACE || vk == VK_DOWN || vk == VK_UP {
                    combo_open_popup(hwnd);
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                } else if vk == VK_TAB {
                    let parent = GetParent(hwnd);
                    let shift = (GetKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0;
                    let next = GetNextDlgTabItem(parent, hwnd, if shift { 1 } else { 0 });
                    if !next.is_null() {
                        SetFocus(next);
                    }
                } else if vk == VK_ESCAPE {
                    SendMessageW(GetParent(hwnd), WM_KEYDOWN, wparam, lparam);
                }
                0
            }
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
        WM_DESTROY => {
            close_combo_popup(hwnd);
            0
        }
        WM_NCDESTROY => {
            if let Ok(mut map) = combos().lock() {
                map.remove(&(hwnd as isize));
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub(crate) unsafe extern "system" fn combo_popup_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let combo = GetWindowLongPtrW(hwnd, 0) as HWND;
            let state = combo_state(combo).unwrap_or(ComboState {
                items: Vec::new(),
                selected: None,
                font: 0,
                popup: 0,
                focused: false,
                hover: None,
                start: 0,
                click_opened: false,
            });
            let mut ps = std::mem::zeroed();
            let _hdc = BeginPaint(hwnd, &mut ps);
            draw_double_buffered(hwnd, &ps, |mem, w, h| unsafe {
                let p = palette();
                let full = RECT { left: 0, top: 0, right: w, bottom: h };
                fill_rect_color(mem, &full, p.card);
                fill_rounded(mem, 0, 0, w, h, 14, p.card, p.border);
                let saved = SaveDC(mem);
                IntersectClipRect(mem, 2, 2, w - 2, h - 2);
                let old_font = if state.font != 0 {
                    SelectObject(mem, state.font as *mut winapi::ctypes::c_void)
                } else {
                    SelectObject(mem, theme().font_small as *mut winapi::ctypes::c_void)
                };
                SetBkMode(mem, TRANSPARENT as i32);
                let visible = ((h - 8) / COMBO_ROW_H).max(1) as usize;
                for offset in 0..visible {
                    let idx = state.start + offset;
                    let Some((text, _)) = state.items.get(idx) else {
                        break;
                    };
                    let y = 4 + offset as i32 * COMBO_ROW_H;
                    let row = RECT {
                        left: 4,
                        top: y,
                        right: w - 4,
                        bottom: y + COMBO_ROW_H,
                    };
                    let highlight = state.hover == Some(idx) || state.selected == Some(idx);
                    if highlight {
                        fill_rounded(
                            mem,
                            4,
                            y,
                            w - 4,
                            y + COMBO_ROW_H,
                            12,
                            p.soft,
                            p.soft,
                        );
                    }
                    SetTextColor(mem, if state.hover == Some(idx) { p.accent } else { p.text });
                    let text_w = wide(text);
                    let mut trc = RECT {
                        left: 14,
                        top: y,
                        right: w - 14,
                        bottom: y + COMBO_ROW_H,
                    };
                    DrawTextW(
                        mem,
                        text_w.as_ptr(),
                        -1,
                        &mut trc,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
                    );
                    let _ = row;
                }
                SelectObject(mem, old_font);
                RestoreDC(mem, saved);
            });
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_NCDESTROY => {
            let combo = GetWindowLongPtrW(hwnd, 0) as HWND;
            if !combo.is_null() {
                combo_update(combo, |s| {
                    s.popup = 0;
                    s.hover = None;
                });
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::{combine_surrogates, sanitize_insert_text};

    #[test]
    fn single_line_paste_strips_control_chars() {
        assert_eq!(sanitize_insert_text("abc\n123", false), "abc123");
        assert_eq!(sanitize_insert_text("a\r\nb\tc\u{0007}d", false), "abcd");
        assert_eq!(sanitize_insert_text("中文 123", false), "中文 123");
        assert_eq!(sanitize_insert_text("line1\r\nline2", true), "line1\nline2");
        assert_eq!(sanitize_insert_text("bad\u{0001}line\n2", true), "badline\n2");
    }

    #[test]
    fn surrogate_pair_combines_emoji() {
        assert_eq!(combine_surrogates(0xD83D, 0xDE00), Some('😀'));
        assert_eq!(combine_surrogates(0x4E2D, 0xDE00), None);
        assert_eq!(combine_surrogates(0xD83D, 0x4E2D), None);
    }
}
