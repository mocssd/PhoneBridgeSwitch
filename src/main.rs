#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod app;
mod backend;
mod constants;
mod controls;
mod dialogs;
mod legal;
mod main_window;
mod msgbox;
mod settings;
mod state;
mod theme;
mod tray;
mod update;
mod update_ui;
mod widgets;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::{self};
use std::time::Duration;

use winapi::shared::minwindef::HINSTANCE;
use winapi::shared::windef::RECT;
use winapi::um::libloaderapi::GetModuleHandleW;
use winapi::um::winuser::{
    AdjustWindowRectEx,
    CreateWindowExW, DispatchMessageW, EnableWindow, FindWindowW, GetMessageW,
    GetSystemMetrics, LoadCursorW, LoadIconW, MSG, SetForegroundWindow, SetProcessDPIAware, SetTimer, TranslateMessage, IDC_ARROW, IDI_APPLICATION,
    SM_CXSCREEN, SM_CYSCREEN, WS_CAPTION,
    WS_CLIPCHILDREN, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_OVERLAPPED,
    WS_SYSMENU, WS_THICKFRAME,
};
use crate::app::register_window_classes;
use crate::backend::*;
use crate::constants::*;
use crate::dialogs::consent::open_consent_window;
use crate::dialogs::login::launch_after_gates;
use crate::main_window::{build_main_controls, layout_main_controls, update_ui};
use crate::settings::*;
use crate::state::*;
use crate::theme::*;
use crate::tray::{request_exit, show_main_window};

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
