use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use winapi::shared::minwindef::{HINSTANCE, LPARAM, LRESULT, UINT, WPARAM};
use winapi::shared::windef::{HDC, HWND, RECT};
use winapi::um::libloaderapi::GetModuleHandleW;
use winapi::um::wingdi::{
    SetBkColor,
    SetBkMode, SetTextColor, OPAQUE,
};
use winapi::um::winuser::{
    AdjustWindowRectEx, BeginPaint,
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnableWindow, EndPaint, EnumChildWindows, GetClientRect, GetClassNameW, GetDlgCtrlID, GetWindowRect, GetWindowTextLengthW,
    InvalidateRect, IsWindow, PAINTSTRUCT, PostQuitMessage, RedrawWindow, SendMessageW, SetForegroundWindow, SetWindowPos,
    SetWindowTextW, ShowWindow, EM_SCROLLCARET, EM_SETSEL, ES_AUTOVSCROLL,
    ES_MULTILINE, ES_READONLY, SS_RIGHT, SWP_NOZORDER, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOW, WM_ACTIVATE, WM_CLOSE,
    RDW_ALLCHILDREN, RDW_INVALIDATE,
    WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_PAINT, WM_SHOWWINDOW, WM_SIZE, WM_TIMER, WS_CAPTION, WS_CHILD,
    WS_CLIPCHILDREN, WS_EX_COMPOSITED, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_POPUP,
    WS_SYSMENU, WS_THICKFRAME, WS_VISIBLE, WS_VSCROLL, SWP_NOACTIVATE, SIZE_MINIMIZED,
    MINMAXINFO,
};
use crate::backend::*;
use crate::constants::*;
use crate::dialogs::settings::*;
use crate::settings::*;
use crate::state::*;
use crate::theme::*;
use crate::tray::*;
use crate::update_ui::*;
use crate::widgets::*;

pub(crate) fn progress_allowed_close() -> bool {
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

pub(crate) fn progress_is_error() -> bool {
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

pub(crate) unsafe extern "system" fn progress_proc(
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
                fill_rect_color(hdc, &rc, p.card);
                // Thin brand accent strip at the top of the dialog.
                fill_rounded(hdc, 0, 0, rc.right, 7, 0, p.accent, p.accent);
            });
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let ctl = lparam as HWND;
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



pub(crate) unsafe fn move_child(h: isize, x: i32, y: i32, w: i32, hgt: i32) {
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
pub(crate) unsafe fn layout_main_controls(hwnd: HWND, c: &Controls) {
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

pub(crate) fn badge_text(snap: &UiSnapshot) -> &'static str {
    if snap.busy {
        trs("● 处理中…", "● Working…")
    } else if snap.enabled {
        trs("● 运行中", "● Running")
    } else {
        trs("● 待命", "● Standby")
    }
}

pub(crate) fn proxy_addr_info_text() -> String {
    let cfg = current_settings();
    if is_en() {
        format!(
            "IP 127.0.0.1  ·  Port {}  ·  Auth: none\nPath: PC → ADB / USB → phone Every Proxy {}",
            cfg.local_port, cfg.remote_port
        )
    } else {
        format!(
            "IP 127.0.0.1  ·  端口 {}  ·  认证：无\n路径：本机 → ADB / USB → 手机 Every Proxy {}",
            cfg.local_port, cfg.remote_port
        )
    }
}

pub(crate) unsafe fn dismiss_progress(rt: &Runtime) {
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

pub(crate) unsafe fn create_progress_window(owner: HWND, hinstance: HINSTANCE, p: &ProgressUi) -> Option<ProgressHandles> {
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
        WS_EX_COMPOSITED,
        class_w.as_ptr(),
        title_w.as_ptr(),
        style,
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

    show_dialog_window(hwnd);

    Some(ProgressHandles {
        hwnd: hwnd as isize,
        title: title as isize,
        step: step as isize,
        detail: detail as isize,
        bar: bar as isize,
        close: close as isize,
    })
}

pub(crate) unsafe fn sync_progress_ui(rt: &Runtime, progress: Option<&ProgressUi>, hinstance: HINSTANCE) {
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

pub(crate) unsafe fn update_ui(rt: &Runtime, hinstance: HINSTANCE) {
    let controls = match rt.controls.lock() {
        Ok(c) => *c,
        Err(_) => return,
    };
    let snap = match rt.shared.lock() {
        Ok(s) => s.clone(),
        Err(_) => return,
    };
    set_text(controls.header_badge, badge_text(&snap));
    set_text(controls.addr_value, &local_proxy_url());
    set_text(controls.addr_info, &proxy_addr_info_text());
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

pub(crate) unsafe fn handle_main_command(hwnd: HWND, id: usize) {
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
            let url = local_proxy_url();
            copy_to_clipboard(hwnd, &url);
            let msg = tr(
                &format!("已复制本地代理地址: {}", url),
                &format!("Copied local proxy address: {}", url),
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

pub(crate) unsafe extern "system" fn wnd_proc(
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
                resize_settings_page(hwnd);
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
            let ctl = lparam as HWND;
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
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let _hdc = BeginPaint(hwnd, &mut ps);
            draw_double_buffered(hwnd, &ps, |hdc, w, h| unsafe {
                let rc = RECT { left: 0, top: 0, right: w, bottom: h };
                let p = palette();
                fill_rect_color(hdc, &rc, p.page);
            });
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_ACTIVATE => {
            let state = (wparam as u32) & 0xffff;
            if state != 0 {
                // Invalidating only the root leaves child panels stale after
                // a modal dialog deactivates/reactivates the window. Queue
                // the whole tree without RDW_UPDATENOW so nothing blocks.
                RedrawWindow(
                    hwnd,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    RDW_INVALIDATE | RDW_ALLCHILDREN,
                );
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_SHOWWINDOW => {
            if wparam != 0 {
                RedrawWindow(
                    hwnd,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    RDW_INVALIDATE | RDW_ALLCHILDREN,
                );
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

pub(crate) unsafe fn build_main_controls(hwnd: HWND, hinstance: HINSTANCE) -> Controls {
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
        &local_proxy_url(),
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
        &proxy_addr_info_text(),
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
        &UiSnapshot::default().detail,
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

pub(crate) unsafe extern "system" fn enum_collect_child(hwnd: HWND, lparam: LPARAM) -> i32 {
    let vec = &mut *(lparam as *mut Vec<HWND>);
    vec.push(hwnd);
    1
}

// Child windows created later are inserted BELOW existing siblings on Windows,
// so background cards end up on top unless we explicitly push them back to the
// bottom of the sibling Z-order after all content controls exist.
pub(crate) unsafe fn push_panels_to_bottom(parent: HWND) {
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

/// Re-text the existing main-window controls after a live language switch,
/// without rebuilding (and thereby destroying) any open child settings page.
pub(crate) unsafe fn refresh_main_language(rt: &Runtime) {
    let controls = match rt.controls.lock() {
        Ok(guard) => *guard,
        Err(_) => return,
    };
    let set = |hwnd: isize, text: &str| {
        if hwnd != 0 && IsWindow(hwnd as HWND) != 0 {
            set_text(hwnd, text);
        }
    };
    set(controls.hdr_title, trs("手机桥接转发开关", "Phone Bridge Switch"));
    set(
        controls.hdr_sub,
        trs(
            "PhoneBridgeSwitch · USB / ADB 一键代理 · 自动检测 · 自动恢复 · 后台托盘运行",
            "USB / ADB proxy · auto-detect · auto-recover · tray background",
        ),
    );
    set(controls.addr_label, trs("本地 HTTP 代理地址", "Local HTTP proxy address"));
    set(controls.btn_copy, trs("复制地址", "Copy address"));
    set(controls.btn_enable, trs("开启代理", "Enable proxy"));
    set(controls.btn_disable, trs("关闭代理并恢复", "Disable & restore"));
    set(controls.btn_refresh, trs("重新检测", "Refresh"));
    set(controls.btn_settings, trs("设置", "Settings"));
    set(
        controls.action_hint,
        trs("关闭窗口后在托盘后台运行", "Close window → runs in tray"),
    );
    set(controls.status_title, trs("运行状态", "Status"));
    set(controls.btn_logs, trs("打开日志", "Open logs"));
    set(controls.btn_backup, trs("打开备份", "Open backup"));
    set(controls.btn_update, trs("检查更新", "Check update"));
    set(controls.log_title, trs("运行日志", "Log"));
    set(
        controls.log_hint,
        trs(
            "自动写入 logs\\phone-bridge-switch.log",
            "Auto-written to logs\\phone-bridge-switch.log",
        ),
    );
    set(
        controls.footer,
        trs(
            "提示：关闭窗口将隐藏到托盘并保持代理；退出请右键托盘图标 → “退出并恢复代理”。",
            "Tip: closing the window hides it to tray and keeps the proxy on. To exit: right-click the tray icon → “Exit and restore proxy”.",
        ),
    );

    let main = rt.main_hwnd as HWND;
    if !main.is_null() && IsWindow(main) != 0 {
        let title = tr(
            "手机桥接转发开关 · PhoneBridgeSwitch",
            "Phone Bridge Switch · PhoneBridgeSwitch",
        );
        let title_w = wide(&title);
        SetWindowTextW(main, title_w.as_ptr());
        update_tray_tip(main);
        let hinstance = GetModuleHandleW(std::ptr::null()) as HINSTANCE;
        update_ui(rt, hinstance);
        InvalidateRect(main, std::ptr::null(), 0);
    }
}

pub(crate) unsafe fn rebuild_main_ui(rt: &Runtime, hinstance: HINSTANCE) {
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
    apply_window_frame_theme(main);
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
