use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command as ProcessCommand;
use std::sync::atomic::Ordering;

use winapi::shared::minwindef::{DWORD, UINT};
use winapi::shared::windef::{HICON, HWND, POINT};
use winapi::um::shellapi::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use winapi::um::winbase::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use winapi::um::winuser::{
    AppendMenuW, CloseClipboard, CreatePopupMenu, DestroyMenu, DestroyWindow, EmptyClipboard, GetCursorPos, LoadIconW, MessageBoxW,
    OpenClipboard, PostMessageW, SetClipboardData, SetForegroundWindow, SetWindowPos, ShowWindow, TrackPopupMenu, CF_UNICODETEXT, IDI_APPLICATION,
    MB_ICONERROR, MB_OK, MF_STRING, SWP_NOZORDER, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SW_HIDE, SW_RESTORE, SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RIGHTBUTTON, WM_NULL,
};
use crate::backend::*;
use crate::constants::*;
use crate::settings::*;
use crate::state::*;
use crate::theme::*;
use crate::widgets::*;

pub(crate) fn copy_to_buf<const N: usize>(text: &str, buf: &mut [u16; N]) {
    for x in buf.iter_mut() {
        *x = 0;
    }
    for (dst, ch) in buf.iter_mut().take(N.saturating_sub(1)).zip(text.encode_utf16()) {
        *dst = ch;
    }
}

pub(crate) unsafe fn base_nid(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as DWORD;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid
}

pub(crate) unsafe fn tray_tip_text() -> &'static str {
    trs(
        "PhoneBridgeSwitch · 手机桥接转发开关",
        "PhoneBridgeSwitch · Phone bridge switch",
    )
}

pub(crate) unsafe fn add_tray_icon(hwnd: HWND) -> bool {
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

pub(crate) unsafe fn update_tray_tip(hwnd: HWND) {
    let mut nid = base_nid(hwnd);
    nid.uFlags = NIF_TIP;
    copy_to_buf(tray_tip_text(), &mut nid.szTip);
    Shell_NotifyIconW(NIM_MODIFY, &mut nid);
}

pub(crate) unsafe fn remove_tray_icon(hwnd: HWND) {
    let mut nid = base_nid(hwnd);
    Shell_NotifyIconW(NIM_DELETE, &mut nid);
}

pub(crate) unsafe fn show_tray_balloon(hwnd: HWND, title: &str, text: &str) {
    let mut nid = base_nid(hwnd);
    nid.uFlags = NIF_INFO;
    nid.dwInfoFlags = NIIF_INFO;
    copy_to_buf(title, &mut nid.szInfoTitle);
    copy_to_buf(text, &mut nid.szInfo);
    Shell_NotifyIconW(NIM_MODIFY, &mut nid);
}

pub(crate) unsafe fn show_main_window(hwnd: HWND) {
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

pub(crate) unsafe fn show_tray_menu(hwnd: HWND) {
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

pub(crate) unsafe fn hide_to_tray(hwnd: HWND) {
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

pub(crate) unsafe fn request_exit(hwnd: HWND) {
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

pub(crate) unsafe fn open_in_explorer(hwnd: HWND, target: &Path, select_file: bool) {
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

pub(crate) unsafe fn open_logs_location(hwnd: HWND) {
    let dir = logs_dir();
    let _ = std::fs::create_dir_all(&dir);
    // Opening the logs folder via `explorer.exe /n,"<dir>"` is reliable on
    // systems where ShellExecute/`/select` silently reuses a hidden Explorer
    // window and shows nothing to the user.
    open_in_explorer(hwnd, &dir, false);
}

pub(crate) unsafe fn copy_to_clipboard(hwnd: HWND, text: &str) {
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
