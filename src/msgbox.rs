// Custom-drawn modal message box. Replaces every native MessageBoxW call so
// prompts and confirmations share the same palette, typography and rounded
// buttons as the rest of the application.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use winapi::shared::minwindef::{HINSTANCE, LPARAM, LRESULT, UINT, WPARAM};
use winapi::shared::windef::{HWND, RECT};
use winapi::um::libloaderapi::GetModuleHandleW;
use winapi::um::wingdi::{SelectObject, SetBkMode, SetTextColor, TRANSPARENT};
use winapi::um::winuser::{
    AdjustWindowRectEx, BeginPaint, CreateWindowExW, DefWindowProcW, DestroyWindow, DrawTextW,
    EnableWindow, EndPaint, GetAncestor, GetDC, GetFocus, GetForegroundWindow, GetMessageW,
    GetWindowRect, GetWindowTextW, IsDialogMessageW, IsWindow, IsWindowEnabled,
    IsWindowVisible, PostMessageW, PostQuitMessage, RedrawWindow, ReleaseDC, SetFocus, SetForegroundWindow,
    ShowWindow, TranslateMessage, DispatchMessageW, UpdateWindow, DT_CALCRECT, DT_EDITCONTROL,
    DT_LEFT, DT_NOPREFIX, DT_TOP, DT_WORDBREAK, GA_ROOT, IDCANCEL, IDNO, IDOK, IDYES,
    MB_DEFBUTTON2, MB_YESNO, MSG, RDW_ALLCHILDREN, RDW_INVALIDATE, SW_HIDE,
    SW_SHOW, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RIGHT, VK_TAB, VK_UP, WM_CLOSE, WM_COMMAND,
    WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_NCDESTROY, WM_PAINT, WS_CAPTION,
    WS_CLIPCHILDREN, WS_POPUP, WS_SYSMENU,
};

use crate::constants::*;
use crate::dialogs::settings::work_area_rect;
use crate::settings::trs;
use crate::theme::*;
use crate::widgets::create_button;

#[derive(Clone)]
struct MsgState {
    text: String,
    yesno: bool,
    default_yes: bool,
}

static BOXES: OnceLock<Mutex<HashMap<isize, MsgState>>> = OnceLock::new();

fn boxes() -> &'static Mutex<HashMap<isize, MsgState>> {
    BOXES.get_or_init(|| Mutex::new(HashMap::new()))
}

unsafe fn measure_body(text: &str, width: i32) -> i32 {
    let hdc = GetDC(std::ptr::null_mut());
    if hdc.is_null() {
        return 60;
    }
    let old = SelectObject(hdc, theme().font_small as *mut winapi::ctypes::c_void);
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n").replace('\n', "\r\n");
    let w = wide(&normalized);
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: width.max(40),
        bottom: 0,
    };
    DrawTextW(
        hdc,
        w.as_ptr(),
        -1,
        &mut rc,
        DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL,
    );
    if !old.is_null() {
        SelectObject(hdc, old);
    }
    ReleaseDC(std::ptr::null_mut(), hdc);
    rc.bottom.max(36)
}

pub(crate) unsafe fn message_box(owner: HWND, title: &str, text: &str, flags: UINT) -> i32 {
    let yesno = flags & MB_YESNO != 0;
    let defno = flags & MB_DEFBUTTON2 != 0;
    let client_w = 560i32;
    let text_w = client_w - 56;
    let text_h = measure_body(text, text_w);
    let client_h = (54 + text_h + 24 + 40 + 28).max(196);

    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: client_w,
        bottom: client_h,
    };
    AdjustWindowRectEx(&mut rc, style, 0, 0);
    let win_w = rc.right - rc.left;
    let win_h = rc.bottom - rc.top;
    // Modal/owner operations always target the top-level root window. When a
    // dialog is opened from the embedded settings child page, passing that
    // child as popup owner breaks activation/z-order and causes ghosting.
    let modal_owner = if !owner.is_null() && IsWindow(owner) != 0 {
        let root = GetAncestor(owner, GA_ROOT);
        if root.is_null() { owner } else { root }
    } else {
        std::ptr::null_mut()
    };
    let work = work_area_rect(modal_owner);
    let (x, y) = if !modal_owner.is_null() {
        let mut wr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        GetWindowRect(modal_owner, &mut wr);
        (
            wr.left + ((wr.right - wr.left) - win_w) / 2,
            wr.top + ((wr.bottom - wr.top) - win_h) / 2,
        )
    } else {
        (
            work.left + ((work.right - work.left) - win_w) / 2,
            work.top + ((work.bottom - work.top) - win_h) / 2,
        )
    };
    // Keep the whole message box inside the owner's monitor work area,
    // including secondary monitors with negative coordinates.
    let x = x.clamp(work.left, (work.right - win_w).max(work.left));
    let y = y.clamp(work.top, (work.bottom - win_h).max(work.top));

    let previous_focus = GetFocus();
    let hinstance = GetModuleHandleW(std::ptr::null()) as HINSTANCE;
    let class_w = wide(MSGBOX_CLASS);
    let title_w = wide(title);
    let hwnd = CreateWindowExW(
        0,
        class_w.as_ptr(),
        title_w.as_ptr(),
        style,
        x,
        y,
        win_w,
        win_h,
        modal_owner,
        std::ptr::null_mut(),
        hinstance,
        std::ptr::null_mut(),
    );
    if hwnd.is_null() {
        return if yesno { IDNO } else { IDOK };
    }
    if let Ok(mut map) = boxes().lock() {
        map.insert(
            hwnd as isize,
            MsgState {
                text: text.to_string(),
                yesno,
                default_yes: !defno,
            },
        );
    }

    let btn_y = client_h - 28 - 40;
    let default_btn;
    if yesno {
        let no_w = 112;
        let yes_w = 132;
        let gap = 12;
        let margin = 28;
        let yes_x = client_w - margin - yes_w;
        let no_x = yes_x - gap - no_w;
        let no_btn = create_button(
            hwnd,
            hinstance,
            trs("否", "No"),
            BTN_SECONDARY,
            no_x,
            btn_y,
            no_w,
            40,
            ID_MSGBOX_NO,
        );
        let yes_btn = create_button(
            hwnd,
            hinstance,
            trs("是", "Yes"),
            BTN_PRIMARY,
            yes_x,
            btn_y,
            yes_w,
            40,
            ID_MSGBOX_YES,
        );
        default_btn = if defno { no_btn } else { yes_btn };
    } else {
        let ok_w = 120;
        default_btn = create_button(
            hwnd,
            hinstance,
            trs("确定", "OK"),
            BTN_PRIMARY,
            client_w - 28 - ok_w,
            btn_y,
            ok_w,
            40,
            ID_MSGBOX_OK,
        );
    }

    let owner_was_enabled =
        !modal_owner.is_null() && IsWindowEnabled(modal_owner) != 0;
    if owner_was_enabled {
        EnableWindow(modal_owner, 0);
    }
    apply_window_frame_theme(hwnd);
    disable_dwm_transitions(hwnd);
    ShowWindow(hwnd, SW_SHOW);
    UpdateWindow(hwnd);
    SetForegroundWindow(hwnd);
    if !default_btn.is_null() {
        SetFocus(default_btn);
    }

    let mut result = if yesno { IDNO } else { IDOK };
    let mut msg: MSG = std::mem::zeroed();
    // Filter to this dialog window so unrelated posted messages cannot end the
    // modal loop. Only let IsDialogMessageW handle navigation keys (Tab/arrows):
    // it would otherwise translate Enter into IDOK/IDCANCEL and bypass the
    // focused self-drawn button, so Enter is dispatched to that button instead
    // and resolves to its own ID (YES/NO/OK).
    loop {
        let r = GetMessageW(&mut msg, hwnd, 0, 0);
        if r <= 0 {
            if r == 0 {
                PostQuitMessage(msg.wParam as i32);
            }
            break;
        }
        if msg.message == WM_MSGBOX_DONE {
            result = msg.wParam as i32;
            break;
        }
        if is_dialog_navigation_key(msg.message, msg.wParam) && IsDialogMessageW(hwnd, &mut msg) != 0 {
            continue;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    // Per Win32 modal rules, enable (and preferably activate) the owner BEFORE
    // hiding/destroying the dialog. SW_HIDE activates another window, and a
    // still-disabled owner cannot be chosen, so occasionally another app or the
    // desktop could flash for a frame between hiding the box and EnableWindow.
    // Keep transitions disabled here as well: the attribute is idempotent and
    // guards against any DWM state reset after the initial show.
    if !modal_owner.is_null() && IsWindow(modal_owner) != 0 && owner_was_enabled {
        EnableWindow(modal_owner, 1);
        if GetForegroundWindow() != modal_owner {
            SetForegroundWindow(modal_owner);
        }
    }
    if IsWindow(hwnd) != 0 {
        disable_dwm_transitions(hwnd);
        ShowWindow(hwnd, SW_HIDE);
        DestroyWindow(hwnd);
    }
    if !modal_owner.is_null() && IsWindow(modal_owner) != 0 {
        if GetForegroundWindow() != modal_owner {
            SetForegroundWindow(modal_owner);
        }
        if !previous_focus.is_null()
            && IsWindow(previous_focus) != 0
            && IsWindowVisible(previous_focus) != 0
            && IsWindowEnabled(previous_focus) != 0
        {
            SetFocus(previous_focus);
        } else {
            SetFocus(modal_owner);
        }
        // Queue a non-blocking full-tree repaint: the page/cards are separate
        // child windows, and invalidating only the root leaves the card panels
        // stale (page-coloured rectangles behind labels). No RDW_UPDATENOW /
        // DwmFlush here, so the owner never disappears or leaves a DWM ghost.
        RedrawWindow(
            modal_owner,
            std::ptr::null(),
            std::ptr::null_mut(),
            RDW_INVALIDATE | RDW_ALLCHILDREN,
        );
    }
    result
}

/// Keys that the dialog manager may consume for focus navigation. Enter,
/// Space and Escape are deliberately excluded so they reach the focused
/// custom button / message-box window and produce that button's own ID.
fn is_dialog_navigation_key(message: UINT, wparam: WPARAM) -> bool {
    message == WM_KEYDOWN
        && matches!(
            wparam as i32,
            VK_TAB | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN
        )
}

unsafe fn finish_box(hwnd: HWND, result: i32) {
    // Keep the window alive until the modal loop receives this message and
    // destroys it, otherwise posting to a destroyed HWND would be lost.
    if IsWindow(hwnd) != 0 {
        let _ = PostMessageW(hwnd, WM_MSGBOX_DONE, result as WPARAM, 0);
    }
}

pub(crate) unsafe extern "system" fn msgbox_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let state = boxes()
                .lock()
                .ok()
                .and_then(|m| m.get(&(hwnd as isize)).cloned());
            let Some(state) = state else {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            };
            let mut ps = std::mem::zeroed();
            let _hdc = BeginPaint(hwnd, &mut ps);
            draw_double_buffered(hwnd, &ps, |mem, w, h| unsafe {
                let p = palette();
                let full = RECT { left: 0, top: 0, right: w, bottom: h };
                fill_rect_color(mem, &full, p.card);
                fill_rounded(mem, 0, 0, w, 7, 0, p.accent, p.accent);

                // Title (window caption).
                let mut title_buf = [0u16; 256];
                let n = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
                if n > 0 {
                    let old_font = SelectObject(mem, theme().font_h2 as *mut winapi::ctypes::c_void);
                    let mut trc = RECT {
                        left: 28,
                        top: 20,
                        right: w - 28,
                        bottom: 50,
                    };
                    SetBkMode(mem, TRANSPARENT as i32);
                    SetTextColor(mem, p.text);
                    DrawTextW(
                        mem,
                        title_buf.as_ptr(),
                        n,
                        &mut trc,
                        DT_LEFT | DT_TOP | DT_NOPREFIX,
                    );
                    SelectObject(mem, old_font);
                }

                // Body.
                let old_font = SelectObject(mem, theme().font_small as *mut winapi::ctypes::c_void);
                let normalized = state
                    .text
                    .replace("\r\n", "\n")
                    .replace('\r', "\n")
                    .replace('\n', "\r\n");
                let body_w = wide(&normalized);
                let mut brc = RECT {
                    left: 28,
                    top: 56,
                    right: w - 28,
                    bottom: h - 68,
                };
                SetBkMode(mem, TRANSPARENT as i32);
                SetTextColor(mem, p.text2);
                DrawTextW(
                    mem,
                    body_w.as_ptr(),
                    -1,
                    &mut brc,
                    DT_LEFT | DT_TOP | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL,
                );
                SelectObject(mem, old_font);
            });
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_COMMAND => {
            let id = (wparam & 0xffff) as i32;
            match id {
                x if x == ID_MSGBOX_OK as i32 => {
                    finish_box(hwnd, IDOK);
                    0
                }
                x if x == IDOK => {
                    let state = boxes()
                        .lock()
                        .ok()
                        .and_then(|m| m.get(&(hwnd as isize)).map(|s| (s.yesno, s.default_yes)));
                    let result = match state {
                        Some((true, true)) => IDYES,
                        Some((true, false)) => IDNO,
                        _ => IDOK,
                    };
                    finish_box(hwnd, result);
                    0
                }
                x if x == ID_MSGBOX_YES as i32 => {
                    finish_box(hwnd, IDYES);
                    0
                }
                x if x == ID_MSGBOX_NO as i32 => {
                    finish_box(hwnd, IDNO);
                    0
                }
                // Fallback for programmatic IDOK/IDCANCEL commands (e.g. WM_CLOSE path);
                // keyboard Enter now reaches each self-drawn button directly.
                x if x == IDCANCEL => {
                    let yesno = boxes()
                        .lock()
                        .ok()
                        .and_then(|m| m.get(&(hwnd as isize)).map(|s| s.yesno))
                        .unwrap_or(false);
                    finish_box(hwnd, if yesno { IDNO } else { IDOK });
                    0
                }
                _ => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
        WM_CLOSE => {
            let yesno = boxes()
                .lock()
                .ok()
                .and_then(|m| m.get(&(hwnd as isize)).map(|s| s.yesno))
                .unwrap_or(false);
            finish_box(hwnd, if yesno { IDNO } else { IDOK });
            0
        }
        WM_KEYDOWN => {
            if wparam == VK_ESCAPE as WPARAM {
                let yesno = boxes()
                    .lock()
                    .ok()
                    .and_then(|m| m.get(&(hwnd as isize)).map(|s| s.yesno))
                    .unwrap_or(false);
                finish_box(hwnd, if yesno { IDNO } else { IDOK });
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DESTROY => 0,
        WM_NCDESTROY => {
            if let Ok(mut map) = boxes().lock() {
                map.remove(&(hwnd as isize));
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_navigation_keys_go_to_dialog_manager() {
        assert!(is_dialog_navigation_key(WM_KEYDOWN, VK_TAB as WPARAM));
        assert!(is_dialog_navigation_key(WM_KEYDOWN, VK_LEFT as WPARAM));
        assert!(is_dialog_navigation_key(WM_KEYDOWN, VK_RIGHT as WPARAM));
        assert!(is_dialog_navigation_key(WM_KEYDOWN, VK_UP as WPARAM));
        assert!(is_dialog_navigation_key(WM_KEYDOWN, VK_DOWN as WPARAM));
        // Enter, Escape and Space must reach the focused button/window.
        assert!(!is_dialog_navigation_key(WM_KEYDOWN, 0x0D));
        assert!(!is_dialog_navigation_key(WM_KEYDOWN, VK_ESCAPE as WPARAM));
        assert!(!is_dialog_navigation_key(WM_KEYDOWN, 0x20));
        assert!(!is_dialog_navigation_key(
            winapi::um::winuser::WM_KEYUP,
            VK_TAB as WPARAM
        ));
    }
}
