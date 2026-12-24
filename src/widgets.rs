use winapi::ctypes::c_void;
use std::sync::atomic::Ordering;

use winapi::shared::minwindef::{DWORD, HINSTANCE, LPARAM, LRESULT, UINT, WPARAM};
use winapi::shared::windef::{HBRUSH, HFONT, HICON, HMENU, HWND, POINT, RECT};
use winapi::um::wingdi::{
    SelectObject,
    SetBkMode, SetTextColor,
    TRANSPARENT,
};
use winapi::um::winuser::{
    BeginPaint,
    CreateWindowExW, DefWindowProcW, DrawIconEx,
    DrawTextW, EndPaint, FillRect,
    GetCapture, GetClientRect, GetDlgCtrlID, GetFocus, GetKeyState, GetNextDlgTabItem, GetParent, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW,
    InvalidateRect, IsWindowEnabled, LoadCursorW, PAINTSTRUCT, PtInRect, RedrawWindow, ReleaseCapture, SendMessageW, SetCapture, SetCursor,
    SetFocus, SetWindowLongPtrW, SetWindowPos, TrackMouseEvent, DT_CENTER, DT_NOPREFIX,
    DT_SINGLELINE, DT_VCENTER, HTCLIENT, IDC_HAND,
    RDW_ALLCHILDREN, RDW_INVALIDATE, RDW_UPDATENOW, SWP_NOMOVE, SWP_NOSIZE, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_SHIFT, VK_SPACE, VK_TAB, WM_CAPTURECHANGED,
    WM_COMMAND, WM_ENABLE, WM_ERASEBKGND, WM_KILLFOCUS, WM_MOUSEWHEEL, WM_SETFOCUS,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSELEAVE, WM_MOUSEMOVE, WM_PAINT,
    WM_SETCURSOR, WS_CHILD, WS_CLIPSIBLINGS, WS_TABSTOP, WS_VISIBLE, SWP_NOACTIVATE,
};
use crate::constants::*;
use crate::theme::*;
use crate::state::*;

pub(crate) use crate::controls::{
    combo_add_item, combo_clear, combo_select_index, combo_selected_data,
    create_combo, create_edit, create_label, set_cue_banner,
};

pub(crate) unsafe fn create_panel(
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
    // Background cards are opaque windows and MUST stay in the normal child
    // clipping set. WS_EX_TRANSPARENT told Windows that the parent does not
    // need to clip around this child, so any parent repaint (live language
    // switch, theme refresh, invalidation) erased the card back to page colour
    // and left only the labels/buttons painting their own rectangular patches.
    // HWND_BOTTOM below keeps the cards under every interactive control, so
    // they do not swallow clicks either.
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

pub(crate) unsafe fn create_button(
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

pub(crate) unsafe fn get_control_text(hwnd: isize) -> String {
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

pub(crate) unsafe fn redraw_all(hwnd: HWND) {
    // Never ask Windows to erase the background: all windows paint every pixel
    // themselves via an off-screen buffer. RDW_ERASE is the classic source of
    // the white flash when dialogs or settings open.
    RedrawWindow(
        hwnd,
        std::ptr::null(),
        std::ptr::null_mut(),
        RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW,
    );
}

// ---------------------------------------------------------------------------
// Custom painted panel / button / progress window
// ---------------------------------------------------------------------------

pub(crate) unsafe extern "system" fn panel_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let _hdc = BeginPaint(hwnd, &mut ps);
            let style = GetWindowLongPtrW(hwnd, 0);
            draw_double_buffered(hwnd, &ps, |hdc, w, h| unsafe {
                let rc = RECT { left: 0, top: 0, right: w, bottom: h };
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
            });
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub(crate) unsafe fn button_text(hwnd: HWND) -> Vec<u16> {
    let len = GetWindowTextLengthW(hwnd);
    let mut buf = vec![0u16; len.max(1) as usize + 1];
    if len > 0 {
        GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    }
    buf
}

pub(crate) unsafe extern "system" fn button_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let _hdc = BeginPaint(hwnd, &mut ps);
            draw_double_buffered(hwnd, &ps, |hdc, w, h| unsafe {
                let mut rc = RECT { left: 0, top: 0, right: w, bottom: h };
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
            if enabled && GetFocus() == hwnd {
                // 2px accent focus ring, always visible in both themes.
                fill_rounded(hdc, 1, 1, rc.right - 1, rc.bottom - 1, 19, bg, p.accent);
                fill_rounded(hdc, 2, 2, rc.right - 2, rc.bottom - 2, 18, bg, p.accent);
            }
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
            });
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
        WM_SETFOCUS => {
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_KILLFOCUS => {
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_MOUSEWHEEL => SendMessageW(GetParent(hwnd), WM_MOUSEWHEEL, wparam, lparam),
        WM_KEYDOWN => {
            if wparam == VK_ESCAPE as WPARAM {
                // Let the owning window decide (message boxes close; others ignore).
                return SendMessageW(GetParent(hwnd), WM_KEYDOWN, wparam, lparam);
            }
            if wparam == VK_TAB as WPARAM {
                let parent = GetParent(hwnd);
                let shift = (GetKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0;
                let next = GetNextDlgTabItem(parent, hwnd, if shift { 1 } else { 0 });
                if !next.is_null() {
                    SetFocus(next);
                }
                return 0;
            }
            if (wparam == VK_SPACE as WPARAM || wparam == 0x0D) && IsWindowEnabled(hwnd) != 0 {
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

pub(crate) unsafe fn set_progress_bar(hwnd: HWND, percent: u8) {
    let p = percent.min(100);
    SetWindowLongPtrW(hwnd, 0, p as isize);
    InvalidateRect(hwnd, std::ptr::null(), 0);
}

pub(crate) unsafe extern "system" fn progress_bar_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let _hdc = BeginPaint(hwnd, &mut ps);
            draw_double_buffered(hwnd, &ps, |hdc, w, h| unsafe {
                let rc = RECT { left: 0, top: 0, right: w, bottom: h };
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
            });
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
