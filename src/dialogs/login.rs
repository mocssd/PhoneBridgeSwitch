use std::sync::atomic::Ordering;

use winapi::shared::minwindef::{HINSTANCE, LPARAM, LRESULT, UINT, WPARAM};
use winapi::shared::windef::{HDC, HWND};
use winapi::um::wingdi::{
    SetBkColor,
    SetBkMode, SetTextColor, OPAQUE,
};
use winapi::um::winuser::{
    DefWindowProcW, DestroyWindow, EnableWindow, GetDlgCtrlID, GetDlgItem, PostQuitMessage,
    SetFocus, UpdateWindow, ES_AUTOHSCROLL, ES_PASSWORD, VK_ESCAPE, WM_CLOSE,
    WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN,
    WM_PAINT, WS_BORDER,
};
use crate::backend::*;
use crate::constants::*;
use crate::dialogs::settings::*;
use crate::main_window::*;
use crate::settings::*;
use crate::state::*;
use crate::theme::*;
use crate::tray::*;
use crate::widgets::*;

pub(crate) unsafe fn launch_after_gates(hinstance: HINSTANCE) {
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

pub(crate) unsafe fn open_login_window(hinstance: HINSTANCE) -> Option<HWND> {
    let cur = current_settings();
    let title = tr("PhoneBridgeSwitch · 登录", "PhoneBridgeSwitch · Sign in");
    let hwnd = create_dialog_window(LOGIN_CLASS, &title, 440, 340, std::ptr::null_mut(), hinstance);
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
    show_dialog_window(hwnd);
    if !user_edit.is_null() && !pw_edit.is_null() {
        if cur.username.trim().is_empty() {
            SetFocus(user_edit);
        } else {
            SetFocus(pw_edit);
        }
    }
    Some(hwnd)
}

pub(crate) unsafe fn login_close_and_exit(login: HWND) {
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

pub(crate) unsafe fn login_attempt(hwnd: HWND) {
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

pub(crate) unsafe extern "system" fn login_proc(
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
        WM_KEYDOWN => {
            if wparam == VK_ESCAPE as WPARAM {
                login_close_and_exit(hwnd);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let ctl = lparam as HWND;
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
