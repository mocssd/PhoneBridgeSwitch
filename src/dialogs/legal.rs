use std::sync::atomic::{AtomicIsize, Ordering};

use winapi::shared::minwindef::{HINSTANCE, LPARAM, LRESULT, UINT, WPARAM};
use winapi::shared::windef::{HDC, HWND};
use winapi::um::wingdi::{
    SetBkColor,
    SetBkMode, SetTextColor, OPAQUE,
};
use winapi::um::winuser::{
    DefWindowProcW, DestroyWindow, GetDlgItem, GetFocus, GetWindow, IsWindow,
    IsWindowVisible, SetFocus, ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY, GW_OWNER, VK_ESCAPE,
    WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_ERASEBKGND,
    WM_KEYDOWN, WM_PAINT, WS_BORDER, WS_VSCROLL,
};
use crate::constants::*;
use crate::dialogs::settings::*;
use crate::legal::{legal_text, legal_title};
use crate::settings::*;
use crate::state::*;
use crate::theme::*;
use crate::widgets::*;

static LEGAL_RETURN_FOCUS: AtomicIsize = AtomicIsize::new(0);

pub(crate) unsafe fn open_legal_window(owner: HWND, kind: u8, hinstance: HINSTANCE) {
    let existing = LEGAL_HWND.load(Ordering::SeqCst);
    if existing != 0 && IsWindow(existing as HWND) != 0 {
        DestroyWindow(existing as HWND);
    }
    LEGAL_RETURN_FOCUS.store(GetFocus() as isize, Ordering::SeqCst);
    LEGAL_KIND.store(kind as u32, Ordering::SeqCst);
    let title = format!("{} · PhoneBridgeSwitch", legal_title(kind));
    let hwnd = create_dialog_window(LEGAL_CLASS, &title, 760, 600, owner, hinstance);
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
    show_dialog_window(hwnd);
    let close_btn = GetDlgItem(hwnd, ID_LEGAL_CLOSE as i32);
    if !close_btn.is_null() {
        SetFocus(close_btn);
    }
}

pub(crate) unsafe extern "system" fn legal_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint_page(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            let p = palette();
            SetBkMode(hdc, OPAQUE as i32);
            SetBkColor(hdc, p.input);
            SetTextColor(hdc, p.text);
            theme().input_brush() as LRESULT
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let p = palette();
            SetBkMode(hdc, OPAQUE as i32);
            SetBkColor(hdc, p.page);
            SetTextColor(hdc, p.text);
            theme().page_brush() as LRESULT
        }
        WM_KEYDOWN => {
            if wparam == VK_ESCAPE as WPARAM {
                DestroyWindow(hwnd);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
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
            let owner = GetWindow(hwnd, GW_OWNER);
            let return_focus = LEGAL_RETURN_FOCUS.swap(0, Ordering::SeqCst) as HWND;
            if !return_focus.is_null() && IsWindow(return_focus) != 0 && IsWindowVisible(return_focus) != 0 {
                SetFocus(return_focus);
            } else if !owner.is_null() && IsWindow(owner) != 0 {
                SetFocus(owner);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
