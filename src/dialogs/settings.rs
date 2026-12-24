use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

use winapi::shared::minwindef::{HINSTANCE, LPARAM, LRESULT, UINT, WPARAM};
use winapi::shared::windef::{HDC, HWND, RECT};
use winapi::um::libloaderapi::GetModuleHandleW;
use winapi::um::wingdi::{
    SetBkColor,
    SetBkMode, SetTextColor, OPAQUE,
};
use winapi::um::winuser::{
    AdjustWindowRectEx, BeginPaint, CreateWindowExW, DefWindowProcW, DestroyWindow, EnableWindow,
    EndPaint, GetAncestor, GetClientRect, GetDlgCtrlID, GetDlgItem, GetMonitorInfoW, GetSystemMetrics,
    GetWindow, GetWindowRect, InvalidateRect, IsWindow, MonitorFromWindow, PostMessageW, SetFocus,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW,
    ES_AUTOHSCROLL, ES_PASSWORD, GA_ROOT, GWLP_ID, GW_CHILD, GW_HWNDNEXT,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, SM_CXSCREEN, SM_CYSCREEN,
    SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOW, VK_ESCAPE,
    WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_ERASEBKGND,
    WM_KEYDOWN, WM_PAINT, WM_SIZE, WS_BORDER, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN,
    WS_CLIPSIBLINGS, WS_EX_COMPOSITED, WS_POPUP, WS_SYSMENU,
};
use crate::backend::*;
use crate::constants::*;
use crate::dialogs::legal::*;
use crate::main_window::*;
use crate::settings::*;
use crate::state::*;
use crate::theme::*;
use crate::update_ui::*;
use crate::widgets::*;

static DEVICE_OPTIONS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
/// Last completed ADB query, cached so a live language switch can relabel the
/// dropdown without spawning another query or losing the draft selection.
static DEVICE_SNAPSHOT: OnceLock<Mutex<Option<(Vec<String>, Option<String>)>>> = OnceLock::new();
/// 0 = none, 1 = async ADB-device read failure, 2 = validation/save error.
static SETTINGS_ERROR_FROM_DEVICE: AtomicU8 = AtomicU8::new(0);

fn device_options() -> &'static Mutex<Vec<String>> {
    DEVICE_OPTIONS.get_or_init(|| Mutex::new(Vec::new()))
}

fn device_snapshot() -> &'static Mutex<Option<(Vec<String>, Option<String>)>> {
    DEVICE_SNAPSHOT.get_or_init(|| Mutex::new(None))
}

struct DeviceFetchResult {
    devices: Result<Vec<String>, String>,
    selected_serial: String,
}

/// Fill the ADB device dropdown from an already fetched device list while
/// preserving the remembered/selected serial even when it is offline.
unsafe fn fill_device_combo(
    hwnd: HWND,
    devices: Vec<String>,
    err: Option<String>,
    selected_serial: &str,
) -> Result<(), String> {
    let combo = GetDlgItem(hwnd, ID_SET_ADB_SERIAL as i32);
    if combo.is_null() {
        return Err("设备下拉框不存在".to_string());
    }
    let selected = normalize_adb_serial(selected_serial);
    let mut options: Vec<String> = vec![String::new()];
    let mut labels: Vec<String> = vec![trs(
        "自动选择（首个在线设备）",
        "Auto (first online device)",
    )
    .to_string()];
    for serial in &devices {
        options.push(serial.clone());
        labels.push(serial.clone());
    }
    if !selected.is_empty() && !devices.iter().any(|d| d == &selected) {
        options.push(selected.clone());
        labels.push(tr(
            &format!("{}（已记住 · 当前离线）", selected),
            &format!("{} (remembered · offline)", selected),
        ));
    }
    if let Ok(mut slot) = device_options().lock() {
        *slot = options.clone();
    }
    if let Ok(mut slot) = device_snapshot().lock() {
        *slot = Some((devices.clone(), err.clone()));
    }
    combo_clear(combo);
    let mut selected_index = 0usize;
    for (i, label) in labels.iter().enumerate() {
        combo_add_item(combo, label, i as isize);
        if options.get(i).map(|s| s.as_str()) == Some(selected.as_str()) {
            selected_index = i;
        }
    }
    combo_select_index(combo, selected_index);

    let hint = GetDlgItem(hwnd, ID_SET_DEVICE_HINT as i32);
    if !hint.is_null() {
        let hint_text = if let Some(e) = &err {
            format!("{}: {}", trs("读取失败", "Read failed"), short(e))
        } else if devices.is_empty() {
            tr("未检测到在线设备", "No online device")
        } else {
            tr(
                &format!("在线 {} 台", devices.len()),
                &format!("{} online", devices.len()),
            )
        };
        set_text(hint as isize, &hint_text);
    }
    match err {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

unsafe fn set_device_loading(hwnd: HWND, loading: bool) {
    let combo = GetDlgItem(hwnd, ID_SET_ADB_SERIAL as i32);
    let refresh = GetDlgItem(hwnd, ID_SET_ADB_REFRESH as i32);
    if !combo.is_null() {
        EnableWindow(combo, if loading { 0 } else { 1 });
    }
    if !refresh.is_null() {
        EnableWindow(refresh, if loading { 0 } else { 1 });
    }
    if loading {
        if let Ok(mut slot) = device_options().lock() {
            slot.clear();
        }
        if let Ok(mut slot) = device_snapshot().lock() {
            *slot = None;
        }
        if !combo.is_null() {
            combo_clear(combo);
            combo_add_item(
                combo,
                trs("正在读取设备…", "Reading devices…"),
                0,
            );
            combo_select_index(combo, 0);
        }
        let hint = GetDlgItem(hwnd, ID_SET_DEVICE_HINT as i32);
        if !hint.is_null() {
            set_text(hint as isize, trs("正在读取设备…", "Reading devices…"));
        }
    }
}

/// Kick off `adb devices` on a worker thread so opening Settings and clicking
/// Refresh never block the UI thread. The result is delivered through
/// WM_APP_DEVICES_READY with a boxed payload owned by the UI thread.
unsafe fn start_populate_device_combo(hwnd: HWND, selected_serial: &str) {
    set_device_loading(hwnd, true);
    let hwnd_val = hwnd as isize;
    let selected = normalize_adb_serial(selected_serial);
    std::thread::spawn(move || {
        let devices = list_connected_serials();
        let payload = Box::new(DeviceFetchResult {
            devices,
            selected_serial: selected,
        });
        let raw = Box::into_raw(payload);
        let posted = PostMessageW(hwnd_val as HWND, WM_APP_DEVICES_READY, 0, raw as LPARAM);
        if posted == 0 {
            // Window was destroyed before the worker finished.
            unsafe {
                drop(Box::from_raw(raw));
            }
        }
    });
}

unsafe fn set_settings_error(hwnd: HWND, text: &str, from_device: bool) {
    let err_ctl = GetDlgItem(hwnd, ID_SET_ERROR as i32);
    if !err_ctl.is_null() {
        set_text(err_ctl as isize, text);
    }
    SETTINGS_ERROR_FROM_DEVICE.store(
        if text.is_empty() {
            0
        } else if from_device {
            1
        } else {
            2
        },
        Ordering::SeqCst,
    );
}

/// Write a validation/save error. Marks the current error as non-device so a
/// concurrent device refresh cannot wipe it.
unsafe fn set_other_settings_error(hwnd: HWND, text: &str) {
    set_settings_error(hwnd, text, false);
}

unsafe fn finish_populate_device_combo(hwnd: HWND, payload: DeviceFetchResult) {
    let combo = GetDlgItem(hwnd, ID_SET_ADB_SERIAL as i32);
    let refresh = GetDlgItem(hwnd, ID_SET_ADB_REFRESH as i32);
    if !combo.is_null() {
        EnableWindow(combo, 1);
    }
    if !refresh.is_null() {
        EnableWindow(refresh, 1);
    }
    match payload.devices {
        Ok(devices) => {
            let _ = fill_device_combo(hwnd, devices, None, &payload.selected_serial);
            // Only clear the error banner if it was written by an earlier
            // device-listing failure; never erase a Save validation error.
            if SETTINGS_ERROR_FROM_DEVICE.load(Ordering::SeqCst) == 1 {
                set_settings_error(hwnd, "", false);
            }
        }
        Err(e) => {
            let _ = fill_device_combo(hwnd, Vec::new(), Some(e.clone()), &payload.selected_serial);
            // The device hint under the combo always shows the read failure;
            // keep a validation/save error in the main banner instead of
            // overwriting it with a background refresh failure.
            if SETTINGS_ERROR_FROM_DEVICE.load(Ordering::SeqCst) != 2 {
                let msg = format!(
                    "{}: {}",
                    trs("读取 ADB 设备失败", "Failed to list ADB devices"),
                    short(&e)
                );
                set_settings_error(hwnd, &msg, true);
            }
        }
    }
}

unsafe fn selected_device_serial(hwnd: HWND) -> Option<String> {
    let combo = GetDlgItem(hwnd, ID_SET_ADB_SERIAL as i32);
    let idx = combo_selected_data(combo)? as usize;
    let options = device_options().lock().ok()?;
    options.get(idx).cloned()
}

pub(crate) fn draft_is_en() -> bool {
    DRAFT_LANG.load(Ordering::Relaxed) == 1
}

pub(crate) fn draft_is_dark() -> bool {
    DRAFT_THEME.load(Ordering::Relaxed) == 1
}

/// Labels rendered on the card background (explicit list instead of a numeric
/// ID range so adding an unrelated label cannot silently change its brush).
fn settings_label_on_card(id: usize) -> bool {
    matches!(
        id,
        ID_SET_ACC_TITLE
            | ID_SET_ACC_DESC
            | ID_SET_USER_LABEL
            | ID_SET_USER_NOTE
            | ID_SET_PW_LABEL
            | ID_SET_PW2_LABEL
            | ID_SET_STORE_TITLE
            | ID_SET_STORE_DESC
            | ID_SET_LOG_LABEL
            | ID_SET_BACKUP_LABEL
            | ID_SET_APP_TITLE
            | ID_SET_APP_LANG_LABEL
            | ID_SET_APP_THEME_LABEL
            | ID_SET_APP_NOTE
            | ID_SET_UPDATE_SOURCE
            | ID_SET_UPDATE_STATUS
            | ID_SET_LOG_HINT
            | ID_SET_BACKUP_HINT
            | ID_SET_DEVICE_TITLE
            | ID_SET_DEVICE_DESC
            | ID_SET_LEGAL_TITLE
            | ID_SET_LEGAL_DESC
            | ID_SET_ADB_LABEL
            | ID_SET_LOCAL_LABEL
            | ID_SET_REMOTE_LABEL
            | ID_SET_LOCAL_HINT
            | ID_SET_REMOTE_HINT
            | ID_SET_DEVICE_HINT
    )
}

pub(crate) unsafe fn set_button_style(btn: HWND, style: usize) {
    if btn.is_null() {
        return;
    }
    SetWindowLongPtrW(btn, 0, style as isize);
    InvalidateRect(btn, std::ptr::null(), 0);
}

pub(crate) fn work_area_rect(owner: HWND) -> RECT {
    unsafe {
        // Follow the owner window's monitor so dialogs opened from a window on
        // a secondary display (possibly negative coordinates) stay on it
        // instead of being clamped to the primary monitor.
        if !owner.is_null() && IsWindow(owner) != 0 {
            let monitor = MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST);
            if !monitor.is_null() {
                let mut mi: MONITORINFO = std::mem::zeroed();
                mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                if GetMonitorInfoW(monitor, &mut mi) != 0 {
                    return mi.rcWork;
                }
            }
        }
        let mut rc: RECT = std::mem::zeroed();
        if SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            &mut rc as *mut RECT as *mut _,
            0,
        ) != 0
        {
            rc
        } else {
            RECT {
                left: 0,
                top: 0,
                right: GetSystemMetrics(SM_CXSCREEN),
                bottom: GetSystemMetrics(SM_CYSCREEN),
            }
        }
    }
}

/// Create an owner-owned popup dialog, hidden until `show_dialog_window`.
///
/// Fixed-layout dialogs keep their designed client size. Coordinates are
/// centered on the owner and clamped to the owner's monitor work area.
pub(crate) unsafe fn create_dialog_window(
    class_name: &str,
    title: &str,
    client_w: i32,
    client_h: i32,
    owner: HWND,
    hinstance: HINSTANCE,
) -> HWND {
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: client_w,
        bottom: client_h,
    };
    AdjustWindowRectEx(&mut rc, style, 0, 0);
    // AdjustWindowRectEx expands the client rect into the full outer rect, so
    // the frame is the difference between the adjusted and requested sizes.
    let non_client_w = (rc.right - rc.left) - client_w;
    let non_client_h = (rc.bottom - rc.top) - client_h;
    let w = client_w + non_client_w;
    let h = client_h + non_client_h;

    // Popups opened from the embedded settings child page must be owned by the
    // top-level window, otherwise activation/z-order follow the child page and
    // closing the popup can ghost over the owner or lose foreground.
    let owner = if !owner.is_null() && IsWindow(owner) != 0 {
        let root = GetAncestor(owner, GA_ROOT);
        if root.is_null() { owner } else { root }
    } else {
        owner
    };

    // Keep the dialog inside the owner's monitor work area (taskbar excluded).
    let work = work_area_rect(owner);
    let work_h = (work.bottom - work.top).max(240);
    let (mut x, mut y) = if !owner.is_null() && IsWindow(owner) != 0 {
        let mut wr: RECT = std::mem::zeroed();
        GetWindowRect(owner, &mut wr);
        (
            wr.left + ((wr.right - wr.left) - w) / 2,
            wr.top + ((wr.bottom - wr.top) - h) / 2,
        )
    } else {
        (
            work.left + ((work.right - work.left) - w) / 2,
            work.top + ((work.bottom - work.top) - h) / 2,
        )
    };
    let min_x = work.left + 8;
    let max_x = (work.right - w - 8).max(min_x);
    let min_y = if h <= work_h - 16 { work.top + 8 } else { work.top };
    let max_y = (work.bottom - h - 8).max(min_y);
    x = x.clamp(min_x, max_x);
    y = y.clamp(min_y, max_y);
    let class_w = wide(class_name);
    let title_w = wide(title);
    // Always create hidden: the caller builds every custom control first and
    // only then calls show_dialog_window(), so the window appears fully drawn
    // in one frame instead of flashing an empty client area.
    CreateWindowExW(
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
    )
}

pub(crate) unsafe fn show_dialog_window(hwnd: HWND) {
    apply_window_frame_theme(hwnd);
    disable_dwm_transitions(hwnd);
    redraw_all(hwnd);
    winapi::um::winuser::ShowWindow(hwnd, SW_SHOW);
    winapi::um::winuser::UpdateWindow(hwnd);
    SetForegroundWindow(hwnd);
}

pub(crate) unsafe fn paint_page(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let _hdc = BeginPaint(hwnd, &mut ps);
    draw_double_buffered(hwnd, &ps, |hdc, w, h| unsafe {
        let rc = RECT { left: 0, top: 0, right: w, bottom: h };
        let p = palette();
        fill_rect_color(hdc, &rc, p.page);
    });
    EndPaint(hwnd, &mut ps);
}

pub(crate) unsafe fn refresh_settings_toggles(hwnd: HWND) {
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

unsafe fn set_settings_text(hwnd: HWND, id: usize, text: &str) {
    let ctl = GetDlgItem(hwnd, id as i32);
    if !ctl.is_null() {
        set_text(ctl as isize, text);
    }
}

/// Re-text every static label/button on the open settings page in place.
/// Caller must update the active global language before calling this.
unsafe fn refresh_settings_language_texts(hwnd: HWND) {
    set_settings_text(hwnd, ID_SET_TITLE, trs("设置", "Settings"));
    set_settings_text(
        hwnd,
        ID_SET_SUBTITLE,
        trs(
            "设备与转发、本地账户、外观与存储。所有设置仅保存在本机。",
            "Device & forwarding, local account, appearance and storage. Settings stay on this device.",
        ),
    );
    set_settings_text(hwnd, ID_SET_ACC_TITLE, trs("本地账户", "Local account"));
    set_settings_text(
        hwnd,
        ID_SET_ACC_DESC,
        trs(
            "密码仅保存加盐哈希，不保存明文。",
            "Only a salted hash is stored, never plaintext.",
        ),
    );
    set_settings_text(hwnd, ID_SET_USER_LABEL, trs("用户名", "Username"));
    set_settings_text(hwnd, ID_SET_PW_LABEL, trs("新密码", "New password"));
    set_settings_text(hwnd, ID_SET_PW2_LABEL, trs("确认新密码", "Confirm password"));
    set_settings_text(
        hwnd,
        ID_SET_USER_NOTE,
        trs(
            "仅保存加盐哈希，留空保持不变。\n忘记密码可删 settings.ini。",
            "Salted hash only; blank keeps.\nForgot it? Delete settings.ini.",
        ),
    );
    set_settings_text(hwnd, ID_SET_DEVICE_TITLE, trs("设备与转发", "Device & forwarding"));
    set_settings_text(
        hwnd,
        ID_SET_DEVICE_DESC,
        trs(
            "优先使用记住的 ADB 序列号；端口在下次开启时生效。",
            "Remembered ADB serial is preferred; ports apply on next start.",
        ),
    );
    set_settings_text(hwnd, ID_SET_ADB_LABEL, trs("ADB 设备", "ADB device"));
    set_settings_text(hwnd, ID_SET_ADB_REFRESH, trs("刷新设备", "Refresh"));
    set_settings_text(hwnd, ID_SET_LOCAL_LABEL, trs("本地端口", "Local port"));
    set_settings_text(
        hwnd,
        ID_SET_LOCAL_HINT,
        &tr(
            &format!("本机端口 · {}–{}", PORT_MIN, PORT_MAX),
            &format!("Local · {}–{}", PORT_MIN, PORT_MAX),
        ),
    );
    set_settings_text(hwnd, ID_SET_REMOTE_LABEL, trs("远端端口", "Remote port"));
    set_settings_text(
        hwnd,
        ID_SET_REMOTE_HINT,
        trs("手机 Every Proxy 端口", "Every Proxy port"),
    );
    set_settings_text(hwnd, ID_SET_APP_TITLE, trs("语言与外观", "Language & appearance"));
    set_settings_text(
        hwnd,
        ID_SET_APP_NOTE,
        trs(
            "语言切换立即生效；其余设置保存后生效。",
            "Language applies immediately; others need Save.",
        ),
    );
    set_settings_text(hwnd, ID_SET_APP_LANG_LABEL, trs("界面语言", "Language"));
    set_settings_text(hwnd, ID_SET_LANG_ZH, "中文");
    set_settings_text(hwnd, ID_SET_LANG_EN, "English");
    set_settings_text(hwnd, ID_SET_APP_THEME_LABEL, trs("主题模式", "Theme"));
    set_settings_text(hwnd, ID_SET_THEME_LIGHT, trs("浅色", "Light"));
    set_settings_text(hwnd, ID_SET_THEME_DARK, trs("深色", "Dark"));
    set_settings_text(
        hwnd,
        ID_SET_STORE_TITLE,
        trs("存储、日志与更新", "Storage, logs & updates"),
    );
    set_settings_text(
        hwnd,
        ID_SET_STORE_DESC,
        trs(
            "超过上限时自动删除最旧的日志或备份。",
            "Oldest logs/backups are removed over the limit.",
        ),
    );
    set_settings_text(hwnd, ID_SET_LOG_LABEL, trs("日志文件保留上限", "Log files to keep"));
    set_settings_text(
        hwnd,
        ID_SET_LOG_HINT,
        &tr(
            &format!("1–{} 个文件", LOG_KEEP_MAX),
            &format!("1–{} files", LOG_KEEP_MAX),
        ),
    );
    set_settings_text(hwnd, ID_SET_BACKUP_LABEL, trs("备份保留上限", "Backups to keep"));
    set_settings_text(
        hwnd,
        ID_SET_BACKUP_HINT,
        &tr(
            &format!("1–{} 份", BACKUP_KEEP_MAX),
            &format!("1–{} backups", BACKUP_KEEP_MAX),
        ),
    );
    set_settings_text(
        hwnd,
        ID_SET_UPDATE_SOURCE,
        trs("更新源：GitHub（固定）", "Update source: GitHub (fixed)"),
    );
    set_settings_text(hwnd, ID_SET_CHECK_UPDATE, trs("检查更新", "Check update"));
    if UPDATE_CHECKING.load(Ordering::SeqCst) {
        set_settings_text(
            hwnd,
            ID_SET_UPDATE_STATUS,
            trs("正在检查更新…", "Checking for updates…"),
        );
    } else {
        set_settings_text(
            hwnd,
            ID_SET_UPDATE_STATUS,
            trs(
                "固定仓库 mocssd/PhoneBridgeSwitch；仅点击检查时联网。",
                "Fixed repo mocssd/PhoneBridgeSwitch; network access only on click.",
            ),
        );
    }
    set_settings_text(hwnd, ID_SET_LEGAL_TITLE, trs("协议与法律声明", "Agreements & legal"));
    set_settings_text(
        hwnd,
        ID_SET_LEGAL_DESC,
        trs(
            "首次使用需二次确认同意；完整文本可随时在此查看。",
            "Consent twice on first use; full texts are below.",
        ),
    );
    set_settings_text(hwnd, ID_SET_DOC_EULA, trs("用户许可协议", "EULA"));
    set_settings_text(hwnd, ID_SET_DOC_PRIVACY, trs("隐私协议", "Privacy Policy"));
    set_settings_text(hwnd, ID_SET_DOC_DISCLAIMER, trs("免责声明", "Disclaimer"));
    set_settings_text(
        hwnd,
        ID_SET_DOC_THIRDPARTY,
        trs("第三方开源许可", "Third-party notices"),
    );
    set_settings_text(hwnd, ID_SET_SAVE, trs("保存并应用", "Save & apply"));
    set_settings_text(hwnd, ID_SET_CLOSE, trs("关闭", "Close"));

    let pw = GetDlgItem(hwnd, ID_SET_PW as i32);
    if !pw.is_null() {
        set_cue_banner(pw, trs("留空保持不变", "Leave blank to keep"));
    }
    let pw2 = GetDlgItem(hwnd, ID_SET_PW2 as i32);
    if !pw2.is_null() {
        set_cue_banner(pw2, trs("再次输入新密码", "Repeat new password"));
    }
}

/// Click-to-apply language switch: update the live UI, persist only the
/// language field, and refresh the hidden main page without rebuilding it.
unsafe fn switch_language_live(hwnd: HWND, en: bool) {
    DRAFT_LANG.store(if en { 1 } else { 0 }, Ordering::SeqCst);
    let target = if en { Lang::En } else { Lang::Zh };
    let mut save_error: Option<String> = None;
    let mut s = current_settings();
    if s.language != target {
        s.language = target;
        if let Err(e) = apply_settings(&s) {
            set_lang(target);
            save_error = Some(format!(
                "{}: {}",
                trs("无法保存语言设置", "Failed to save language setting"),
                short(&e)
            ));
        }
    } else {
        set_lang(target);
    }

    refresh_settings_language_texts(hwnd);
    set_settings_error(hwnd, "", false);
    refresh_settings_toggles(hwnd);
    if let Some(msg) = save_error {
        set_other_settings_error(hwnd, &msg);
    }

    if let Some(rt) = RUNTIME.get() {
        refresh_main_language(rt);
        if let Ok(tx) = rt.tx.lock() {
            let _ = tx.send(WorkerCommand::Refresh);
        }
    }

    // The device dropdown's auto/offline labels and hint are language-bound.
    // Relabel from the cached result in place; a still-running query will
    // render in the new language when it completes.
    let cached = device_snapshot().lock().ok().and_then(|g| g.clone());
    if let Some((devices, err)) = cached {
        let selected = selected_device_serial(hwnd)
            .unwrap_or_else(|| current_settings().adb_serial);
        let _ = fill_device_combo(hwnd, devices, err, &selected);
    } else {
        let combo = GetDlgItem(hwnd, ID_SET_ADB_SERIAL as i32);
        if !combo.is_null() {
            let loading_text = trs("正在读取设备…", "Reading devices…");
            combo_clear(combo);
            combo_add_item(combo, loading_text, 0);
            combo_select_index(combo, 0);
        }
        set_settings_text(
            hwnd,
            ID_SET_DEVICE_HINT,
            trs("正在读取设备…", "Reading devices…"),
        );
    }
    InvalidateRect(hwnd, std::ptr::null(), 0);
}

pub(crate) unsafe fn build_settings_controls(hwnd: HWND, hinstance: HINSTANCE, cur: &AppSettings) {
    // Painted background cards first (IDs allow the responsive layout to move
    // them together with their controls when the main window is resized).
    let p_acc = create_panel(hwnd, hinstance, 0, 0, 0, 10, 10);
    SetWindowLongPtrW(p_acc, GWLP_ID, ID_SET_PANEL_ACC as isize);
    let p_device = create_panel(hwnd, hinstance, 0, 0, 0, 10, 10);
    SetWindowLongPtrW(p_device, GWLP_ID, ID_SET_PANEL_DEVICE as isize);
    let p_app = create_panel(hwnd, hinstance, 0, 0, 0, 10, 10);
    SetWindowLongPtrW(p_app, GWLP_ID, ID_SET_PANEL_APP as isize);
    let p_store = create_panel(hwnd, hinstance, 0, 0, 0, 10, 10);
    SetWindowLongPtrW(p_store, GWLP_ID, ID_SET_PANEL_STORE as isize);
    let p_legal = create_panel(hwnd, hinstance, 0, 0, 0, 10, 10);
    SetWindowLongPtrW(p_legal, GWLP_ID, ID_SET_PANEL_LEGAL as isize);

    // Header
    create_label(
        hwnd,
        hinstance,
        trs("设置", "Settings"),
        0, 0, 10, 10,
        ID_SET_TITLE,
        theme().font_title,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "设备与转发、本地账户、外观与存储。所有设置仅保存在本机。",
            "Device & forwarding, local account, appearance and storage. Settings stay on this device.",
        ),
        0, 0, 10, 10,
        ID_SET_SUBTITLE,
        theme().font_small,
        0,
    );

    // Local account card
    create_label(
        hwnd,
        hinstance,
        trs("本地账户", "Local account"),
        0, 0, 10, 10,
        ID_SET_ACC_TITLE,
        theme().font_h2,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "密码仅保存加盐哈希，不保存明文。",
            "Only a salted hash is stored, never plaintext.",
        ),
        0, 0, 10, 10,
        ID_SET_ACC_DESC,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs("用户名", "Username"),
        0, 0, 10, 10,
        ID_SET_USER_LABEL,
        theme().font_small,
        0,
    );
    let _ = create_edit(
        hwnd,
        hinstance,
        &cur.username,
        0, 0, 10, 10,
        ID_SET_USER,
        theme().font_small,
        ES_AUTOHSCROLL | WS_BORDER,
    );
    create_label(
        hwnd,
        hinstance,
        trs("新密码", "New password"),
        0, 0, 10, 10,
        ID_SET_PW_LABEL,
        theme().font_small,
        0,
    );
    let edit_pw = create_edit(
        hwnd,
        hinstance,
        "",
        0, 0, 10, 10,
        ID_SET_PW,
        theme().font_small,
        ES_PASSWORD | ES_AUTOHSCROLL | WS_BORDER,
    );
    create_label(
        hwnd,
        hinstance,
        trs("确认新密码", "Confirm password"),
        0, 0, 10, 10,
        ID_SET_PW2_LABEL,
        theme().font_small,
        0,
    );
    let edit_pw2 = create_edit(
        hwnd,
        hinstance,
        "",
        0, 0, 10, 10,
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
            "仅保存加盐哈希，留空保持不变。\n忘记密码可删 settings.ini。",
            "Salted hash only; blank keeps.\nForgot it? Delete settings.ini.",
        ),
        0, 0, 10, 10,
        ID_SET_USER_NOTE,
        theme().font_tiny,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("清除已设密码", "Clear password"),
        BTN_TONAL,
        0, 0, 10, 10,
        ID_SET_CLEAR_PW,
    );

    // Device & forwarding card
    create_label(
        hwnd,
        hinstance,
        trs("设备与转发", "Device & forwarding"),
        0, 0, 10, 10,
        ID_SET_DEVICE_TITLE,
        theme().font_h2,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "优先使用记住的 ADB 序列号；端口在下次开启时生效。",
            "Remembered ADB serial is preferred; ports apply on next start.",
        ),
        0, 0, 10, 10,
        ID_SET_DEVICE_DESC,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs("ADB 设备", "ADB device"),
        0, 0, 10, 10,
        ID_SET_ADB_LABEL,
        theme().font_small,
        0,
    );
    let _ = create_combo(
        hwnd,
        hinstance,
        0, 0, 10, 10,
        ID_SET_ADB_SERIAL,
        theme().font_small,
    );
    create_button(
        hwnd,
        hinstance,
        trs("刷新设备", "Refresh"),
        BTN_TONAL,
        0, 0, 10, 10,
        ID_SET_ADB_REFRESH,
    );
    create_label(
        hwnd,
        hinstance,
        "…",
        0, 0, 10, 10,
        ID_SET_DEVICE_HINT,
        theme().font_tiny,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs("本地端口", "Local port"),
        0, 0, 10, 10,
        ID_SET_LOCAL_LABEL,
        theme().font_small,
        0,
    );
    let _ = create_edit(
        hwnd,
        hinstance,
        &cur.local_port.to_string(),
        0, 0, 10, 10,
        ID_SET_LOCAL_PORT,
        theme().font_small,
        ES_AUTOHSCROLL | WS_BORDER,
    );
    create_label(
        hwnd,
        hinstance,
        &tr(
            &format!("本机端口 · {}–{}", PORT_MIN, PORT_MAX),
            &format!("Local · {}–{}", PORT_MIN, PORT_MAX),
        ),
        0, 0, 10, 10,
        ID_SET_LOCAL_HINT,
        theme().font_tiny,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs("远端端口", "Remote port"),
        0, 0, 10, 10,
        ID_SET_REMOTE_LABEL,
        theme().font_small,
        0,
    );
    let _ = create_edit(
        hwnd,
        hinstance,
        &cur.remote_port.to_string(),
        0, 0, 10, 10,
        ID_SET_REMOTE_PORT,
        theme().font_small,
        ES_AUTOHSCROLL | WS_BORDER,
    );
    create_label(
        hwnd,
        hinstance,
        trs("手机 Every Proxy 端口", "Every Proxy port"),
        0, 0, 10, 10,
        ID_SET_REMOTE_HINT,
        theme().font_tiny,
        0,
    );

    // Appearance card
    create_label(
        hwnd,
        hinstance,
        trs("语言与外观", "Language & appearance"),
        0, 0, 10, 10,
        ID_SET_APP_TITLE,
        theme().font_h2,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "语言切换立即生效；其余设置保存后生效。",
            "Language applies immediately; others need Save.",
        ),
        0, 0, 10, 10,
        ID_SET_APP_NOTE,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs("界面语言", "Language"),
        0, 0, 10, 10,
        ID_SET_APP_LANG_LABEL,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        "中文",
        BTN_SECONDARY,
        0, 0, 10, 10,
        ID_SET_LANG_ZH,
    );
    create_button(
        hwnd,
        hinstance,
        "English",
        BTN_SECONDARY,
        0, 0, 10, 10,
        ID_SET_LANG_EN,
    );
    create_label(
        hwnd,
        hinstance,
        trs("主题模式", "Theme"),
        0, 0, 10, 10,
        ID_SET_APP_THEME_LABEL,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("浅色", "Light"),
        BTN_SECONDARY,
        0, 0, 10, 10,
        ID_SET_THEME_LIGHT,
    );
    create_button(
        hwnd,
        hinstance,
        trs("深色", "Dark"),
        BTN_SECONDARY,
        0, 0, 10, 10,
        ID_SET_THEME_DARK,
    );

    // Storage, logs & updates card
    create_label(
        hwnd,
        hinstance,
        trs("存储、日志与更新", "Storage, logs & updates"),
        0, 0, 10, 10,
        ID_SET_STORE_TITLE,
        theme().font_h2,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "超过上限时自动删除最旧的日志或备份。",
            "Oldest logs/backups are removed over the limit.",
        ),
        0, 0, 10, 10,
        ID_SET_STORE_DESC,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs("日志文件保留上限", "Log files to keep"),
        0, 0, 10, 10,
        ID_SET_LOG_LABEL,
        theme().font_small,
        0,
    );
    let _ = create_edit(
        hwnd,
        hinstance,
        &cur.log_keep.to_string(),
        0, 0, 10, 10,
        ID_SET_LOG_KEEP,
        theme().font_small,
        ES_AUTOHSCROLL | WS_BORDER,
    );
    create_label(
        hwnd,
        hinstance,
        &tr(
            &format!("1–{} 个文件", LOG_KEEP_MAX),
            &format!("1–{} files", LOG_KEEP_MAX),
        ),
        0, 0, 10, 10,
        ID_SET_LOG_HINT,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs("备份保留上限", "Backups to keep"),
        0, 0, 10, 10,
        ID_SET_BACKUP_LABEL,
        theme().font_small,
        0,
    );
    let _ = create_edit(
        hwnd,
        hinstance,
        &cur.backup_keep.to_string(),
        0, 0, 10, 10,
        ID_SET_BACKUP_KEEP,
        theme().font_small,
        ES_AUTOHSCROLL | WS_BORDER,
    );
    create_label(
        hwnd,
        hinstance,
        &tr(
            &format!("1–{} 份", BACKUP_KEEP_MAX),
            &format!("1–{} backups", BACKUP_KEEP_MAX),
        ),
        0, 0, 10, 10,
        ID_SET_BACKUP_HINT,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "更新源：GitHub（固定）",
            "Update source: GitHub (fixed)",
        ),
        0, 0, 10, 10,
        ID_SET_UPDATE_SOURCE,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("检查更新", "Check update"),
        BTN_TONAL,
        0, 0, 10, 10,
        ID_SET_CHECK_UPDATE,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "固定仓库 mocssd/PhoneBridgeSwitch；仅点击检查时联网。",
            "Fixed repo mocssd/PhoneBridgeSwitch; network access only on click.",
        ),
        0, 0, 10, 10,
        ID_SET_UPDATE_STATUS,
        theme().font_tiny,
        0,
    );

    // Legal card
    create_label(
        hwnd,
        hinstance,
        trs("协议与法律声明", "Agreements & legal"),
        0, 0, 10, 10,
        ID_SET_LEGAL_TITLE,
        theme().font_h2,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "首次使用需二次确认同意；完整文本可随时在此查看。",
            "Consent twice on first use; full texts are below.",
        ),
        0, 0, 10, 10,
        ID_SET_LEGAL_DESC,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("用户许可协议", "EULA"),
        BTN_TONAL,
        0, 0, 10, 10,
        ID_SET_DOC_EULA,
    );
    create_button(
        hwnd,
        hinstance,
        trs("隐私协议", "Privacy Policy"),
        BTN_TONAL,
        0, 0, 10, 10,
        ID_SET_DOC_PRIVACY,
    );
    create_button(
        hwnd,
        hinstance,
        trs("免责声明", "Disclaimer"),
        BTN_TONAL,
        0, 0, 10, 10,
        ID_SET_DOC_DISCLAIMER,
    );
    create_button(
        hwnd,
        hinstance,
        trs("第三方开源许可", "Third-party notices"),
        BTN_TONAL,
        0, 0, 10, 10,
        ID_SET_DOC_THIRDPARTY,
    );

    // Footer
    create_label(
        hwnd,
        hinstance,
        "",
        0, 0, 10, 10,
        ID_SET_ERROR,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("保存并应用", "Save & apply"),
        BTN_PRIMARY,
        0, 0, 10, 10,
        ID_SET_SAVE,
    );
    create_button(
        hwnd,
        hinstance,
        trs("关闭", "Close"),
        BTN_SECONDARY,
        0, 0, 10, 10,
        ID_SET_CLOSE,
    );
    push_panels_to_bottom(hwnd);
    layout_settings_controls(hwnd);
}

unsafe fn move_setting_control(parent: HWND, id: usize, x: i32, y: i32, w: i32, h: i32) {
    let ctl = GetDlgItem(parent, id as i32);
    if !ctl.is_null() {
        SetWindowPos(
            ctl,
            std::ptr::null_mut(),
            x,
            y,
            w.max(1),
            h.max(1),
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// Two-column responsive layout for the embedded settings page. Designed to fit
/// the minimum main-window client area (900x700) without scrolling; widths grow
/// with the window while the footer stays anchored below the cards.
pub(crate) unsafe fn layout_settings_controls(hwnd: HWND) {
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut cr);
    let w = (cr.right - cr.left).max(1);
    let h = (cr.bottom - cr.top).max(1);
    if w <= 1 || h <= 1 {
        return;
    }
    const MARGIN: i32 = 24;
    const GAP: i32 = 16;
    const CARD_GAP: i32 = 12;
    const TOP: i32 = 84;
    let avail = (w - MARGIN * 2).max(240);
    let left_w = ((avail - GAP) / 2).max(180);
    let right_w = (avail - GAP - left_w).max(180);
    let lx = MARGIN;
    let rx = lx + left_w + GAP;

    // Header
    move_setting_control(hwnd, ID_SET_TITLE, lx, 18, avail, 32);
    move_setting_control(hwnd, ID_SET_SUBTITLE, lx, 52, avail, 20);

    // Left column: account + device
    let acc_y = TOP;
    let acc_h = 226;
    let device_y = acc_y + acc_h + CARD_GAP;
    let device_h = 208;
    move_setting_control(hwnd, ID_SET_PANEL_ACC, lx, acc_y, left_w, acc_h);
    move_setting_control(hwnd, ID_SET_PANEL_DEVICE, lx, device_y, left_w, device_h);

    let lc = lx + 16;
    let lcw = left_w - 32;
    move_setting_control(hwnd, ID_SET_ACC_TITLE, lc, acc_y + 12, lcw, 22);
    move_setting_control(hwnd, ID_SET_ACC_DESC, lc, acc_y + 36, lcw, 18);
    let edit_x = lc + 128;
    let edit_w = lcw - 128;
    move_setting_control(hwnd, ID_SET_USER_LABEL, lc, acc_y + 65, 120, 20);
    move_setting_control(hwnd, ID_SET_USER, edit_x, acc_y + 62, edit_w, 28);
    move_setting_control(hwnd, ID_SET_PW_LABEL, lc, acc_y + 99, 120, 20);
    move_setting_control(hwnd, ID_SET_PW, edit_x, acc_y + 96, edit_w, 28);
    move_setting_control(hwnd, ID_SET_PW2_LABEL, lc, acc_y + 133, 120, 20);
    move_setting_control(hwnd, ID_SET_PW2, edit_x, acc_y + 130, edit_w, 28);
    let clear_w = 168;
    let clear_x = lx + left_w - 16 - clear_w;
    move_setting_control(hwnd, ID_SET_CLEAR_PW, clear_x, acc_y + 166, clear_w, 30);
    let note_w = (clear_x - 12 - lc).max(80);
    move_setting_control(hwnd, ID_SET_USER_NOTE, lc, acc_y + 162, note_w, 54);

    move_setting_control(hwnd, ID_SET_DEVICE_TITLE, lc, device_y + 12, lcw, 22);
    move_setting_control(hwnd, ID_SET_DEVICE_DESC, lc, device_y + 36, lcw, 38);
    let adb_label_y = device_y + 93;
    let combo_x = lc + 84;
    let refresh_w = 88;
    let refresh_x = lx + left_w - 16 - refresh_w;
    let combo_w = (refresh_x - 8 - combo_x).max(100);
    move_setting_control(hwnd, ID_SET_ADB_LABEL, lc, adb_label_y, 76, 20);
    move_setting_control(hwnd, ID_SET_ADB_SERIAL, combo_x, device_y + 86, combo_w, 34);
    move_setting_control(hwnd, ID_SET_ADB_REFRESH, refresh_x, device_y + 88, refresh_w, 30);
    move_setting_control(hwnd, ID_SET_DEVICE_HINT, combo_x, device_y + 124, lcw - 84, 18);

    let ports_y = device_y + 150;
    let mid = lx + left_w / 2 + 8;
    move_setting_control(hwnd, ID_SET_LOCAL_LABEL, lc, ports_y + 3, 76, 20);
    move_setting_control(hwnd, ID_SET_LOCAL_PORT, lc + 84, ports_y, 64, 28);
    move_setting_control(hwnd, ID_SET_REMOTE_LABEL, mid, ports_y + 3, 84, 20);
    move_setting_control(hwnd, ID_SET_REMOTE_PORT, mid + 92, ports_y, 64, 28);
    let hint_y = ports_y + 34;
    let local_hint_w = (mid - 8 - lc).max(80);
    let remote_hint_w = (lx + left_w - 16 - mid).max(80);
    move_setting_control(hwnd, ID_SET_LOCAL_HINT, lc, hint_y, local_hint_w, 18);
    move_setting_control(hwnd, ID_SET_REMOTE_HINT, mid, hint_y, remote_hint_w, 18);

    // Right column: appearance + storage + legal
    let app_y = TOP;
    let app_h = 140;
    let store_y = app_y + app_h + CARD_GAP;
    let store_h = 216;
    let legal_y = store_y + store_h + CARD_GAP;
    let legal_h = 156;
    move_setting_control(hwnd, ID_SET_PANEL_APP, rx, app_y, right_w, app_h);
    move_setting_control(hwnd, ID_SET_PANEL_STORE, rx, store_y, right_w, store_h);
    move_setting_control(hwnd, ID_SET_PANEL_LEGAL, rx, legal_y, right_w, legal_h);

    let rc = rx + 16;
    let rcw = right_w - 32;
    move_setting_control(hwnd, ID_SET_APP_TITLE, rc, app_y + 12, rcw, 22);
    move_setting_control(hwnd, ID_SET_APP_NOTE, rc, app_y + 36, rcw, 18);
    move_setting_control(hwnd, ID_SET_APP_LANG_LABEL, rc, app_y + 63, 72, 20);
    move_setting_control(hwnd, ID_SET_LANG_ZH, rc + 80, app_y + 58, 92, 30);
    move_setting_control(hwnd, ID_SET_LANG_EN, rc + 178, app_y + 58, 92, 30);
    move_setting_control(hwnd, ID_SET_APP_THEME_LABEL, rc, app_y + 99, 72, 20);
    move_setting_control(hwnd, ID_SET_THEME_LIGHT, rc + 80, app_y + 94, 92, 30);
    move_setting_control(hwnd, ID_SET_THEME_DARK, rc + 178, app_y + 94, 92, 30);

    move_setting_control(hwnd, ID_SET_STORE_TITLE, rc, store_y + 12, rcw, 22);
    move_setting_control(hwnd, ID_SET_STORE_DESC, rc, store_y + 36, rcw, 18);
    let input_x = rc + 160;
    let hint_x = rc + 232;
    let hint_w = (rc + rcw - hint_x).max(80);
    move_setting_control(hwnd, ID_SET_LOG_LABEL, rc, store_y + 71, 156, 20);
    move_setting_control(hwnd, ID_SET_LOG_KEEP, input_x, store_y + 66, 64, 28);
    move_setting_control(hwnd, ID_SET_LOG_HINT, hint_x, store_y + 71, hint_w, 20);
    move_setting_control(hwnd, ID_SET_BACKUP_LABEL, rc, store_y + 107, 156, 20);
    move_setting_control(hwnd, ID_SET_BACKUP_KEEP, input_x, store_y + 102, 64, 28);
    move_setting_control(hwnd, ID_SET_BACKUP_HINT, hint_x, store_y + 107, hint_w, 20);
    let update_btn_w = 96;
    let update_btn_x = rx + right_w - 16 - update_btn_w;
    move_setting_control(hwnd, ID_SET_UPDATE_SOURCE, rc, store_y + 141, update_btn_x - 8 - rc, 20);
    move_setting_control(hwnd, ID_SET_CHECK_UPDATE, update_btn_x, store_y + 134, update_btn_w, 30);
    move_setting_control(hwnd, ID_SET_UPDATE_STATUS, rc, store_y + 172, rcw, 36);

    move_setting_control(hwnd, ID_SET_LEGAL_TITLE, rc, legal_y + 12, rcw, 22);
    move_setting_control(hwnd, ID_SET_LEGAL_DESC, rc, legal_y + 34, rcw, 40);
    let legal_btn_w = ((rcw - 8) / 2).max(100);
    let legal_btn_x2 = rc + legal_btn_w + 8;
    let row1 = legal_y + 76;
    let row2 = legal_y + 110;
    move_setting_control(hwnd, ID_SET_DOC_EULA, rc, row1, legal_btn_w, 30);
    move_setting_control(hwnd, ID_SET_DOC_PRIVACY, legal_btn_x2, row1, legal_btn_w, 30);
    move_setting_control(hwnd, ID_SET_DOC_DISCLAIMER, rc, row2, legal_btn_w, 30);
    move_setting_control(hwnd, ID_SET_DOC_THIRDPARTY, legal_btn_x2, row2, legal_btn_w, 30);

    // Anchored footer
    let footer_y = (h - 50).max(legal_y + legal_h + 8);
    let save_w = 124;
    let close_w = 88;
    let save_x = w - MARGIN - save_w;
    let close_x = save_x - 10 - close_w;
    move_setting_control(hwnd, ID_SET_ERROR, MARGIN, footer_y, (close_x - 12 - MARGIN).max(80), 38);
    move_setting_control(hwnd, ID_SET_SAVE, save_x, footer_y, save_w, 38);
    move_setting_control(hwnd, ID_SET_CLOSE, close_x, footer_y, close_w, 38);
}

unsafe fn set_main_children_visible(main: HWND, visible: bool, skip: HWND) {
    let mut child = GetWindow(main, GW_CHILD);
    while !child.is_null() {
        let next = GetWindow(child, GW_HWNDNEXT);
        if child != skip {
            ShowWindow(child, if visible { SW_SHOW } else { SW_HIDE });
        }
        child = next;
    }
}

pub(crate) unsafe fn resize_settings_page(main: HWND) {
    let raw = SETTINGS_HWND.load(Ordering::SeqCst);
    if raw == 0 {
        return;
    }
    let page = raw as HWND;
    if IsWindow(page) == 0 {
        return;
    }
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(main, &mut cr);
    SetWindowPos(
        page,
        std::ptr::null_mut(),
        0,
        0,
        (cr.right - cr.left).max(1),
        (cr.bottom - cr.top).max(1),
        SWP_NOZORDER | SWP_NOACTIVATE,
    );
}

pub(crate) unsafe fn open_settings_window(main_hwnd: HWND) {
    let existing = SETTINGS_HWND.load(Ordering::SeqCst);
    if existing != 0 && IsWindow(existing as HWND) != 0 {
        SetFocus(existing as HWND);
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
    SETTINGS_ERROR_FROM_DEVICE.store(0, Ordering::SeqCst);

    let hinstance = GetModuleHandleW(std::ptr::null()) as HINSTANCE;
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(main_hwnd, &mut cr);
    let w = (cr.right - cr.left).max(1);
    let h = (cr.bottom - cr.top).max(1);
    // The settings page replaces the main page inside the same window: hide the
    // dashboard controls first, then add the page as the top child window.
    set_main_children_visible(main_hwnd, false, std::ptr::null_mut());
    let class_w = wide(SETTINGS_CLASS);
    let empty = wide("");
    let style = WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS;
    let hwnd = CreateWindowExW(
        0,
        class_w.as_ptr(),
        empty.as_ptr(),
        style,
        0,
        0,
        w,
        h,
        main_hwnd,
        std::ptr::null_mut(),
        hinstance,
        std::ptr::null_mut(),
    );
    if hwnd.is_null() {
        set_main_children_visible(main_hwnd, true, std::ptr::null_mut());
        file_log("ERROR", "创建设置页面失败");
        return;
    }
    SETTINGS_HWND.store(hwnd as isize, Ordering::SeqCst);
    build_settings_controls(hwnd, hinstance, &cur);
    start_populate_device_combo(hwnd, &cur.adb_serial);
    refresh_settings_toggles(hwnd);
    ShowWindow(hwnd, SW_SHOW);
    let first = GetDlgItem(hwnd, ID_SET_USER as i32);
    if !first.is_null() {
        SetFocus(first);
    } else {
        SetFocus(hwnd);
    }
}

pub(crate) unsafe fn save_settings_from_dialog(hwnd: HWND) {
    let user_ctl = GetDlgItem(hwnd, ID_SET_USER as i32);
    let pw_ctl = GetDlgItem(hwnd, ID_SET_PW as i32);
    let pw2_ctl = GetDlgItem(hwnd, ID_SET_PW2 as i32);
    let log_ctl = GetDlgItem(hwnd, ID_SET_LOG_KEEP as i32);
    let backup_ctl = GetDlgItem(hwnd, ID_SET_BACKUP_KEEP as i32);
    let local_port_ctl = GetDlgItem(hwnd, ID_SET_LOCAL_PORT as i32);
    let remote_port_ctl = GetDlgItem(hwnd, ID_SET_REMOTE_PORT as i32);
    let username = get_control_text(user_ctl as isize).trim().to_string();
    let pw = get_control_text(pw_ctl as isize);
    let pw2 = get_control_text(pw2_ctl as isize);
    let log_keep_text = get_control_text(log_ctl as isize).trim().to_string();
    let backup_keep_text = get_control_text(backup_ctl as isize).trim().to_string();
    let local_port_text = get_control_text(local_port_ctl as isize).trim().to_string();
    let remote_port_text = get_control_text(remote_port_ctl as isize).trim().to_string();

    if username.is_empty() {
        set_other_settings_error(hwnd, trs("用户名不能为空", "Username cannot be empty"));
        SetFocus(user_ctl);
        return;
    }
    if username.chars().count() > 32 {
        set_other_settings_error(
            hwnd,
            trs("用户名不能超过 32 个字符", "Username must be at most 32 characters"),
        );
        SetFocus(user_ctl);
        return;
    }
    if !pw.is_empty() || !pw2.is_empty() {
        if pw != pw2 {
            set_other_settings_error(
                hwnd,
                trs("两次输入的密码不一致", "Passwords do not match"),
            );
            SetFocus(pw2_ctl);
            return;
        }
        let n = pw.chars().count();
        if n < 4 {
            set_other_settings_error(
                hwnd,
                trs("密码至少需要 4 个字符", "Password must be at least 4 characters"),
            );
            SetFocus(pw_ctl);
            return;
        }
        if n > 64 {
            set_other_settings_error(
                hwnd,
                trs("密码不能超过 64 个字符", "Password must be at most 64 characters"),
            );
            SetFocus(pw_ctl);
            return;
        }
    }
    let log_keep = match log_keep_text.parse::<u32>() {
        Ok(n) if (LOG_KEEP_MIN..=LOG_KEEP_MAX).contains(&n) => n,
        _ => {
            set_other_settings_error(
                hwnd,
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
            set_other_settings_error(
                hwnd,
                &tr(
                    &format!("备份保留上限需为 {}–{} 的整数", BACKUP_KEEP_MIN, BACKUP_KEEP_MAX),
                    &format!("Backups to keep must be an integer from {} to {}", BACKUP_KEEP_MIN, BACKUP_KEEP_MAX),
                ),
            );
            SetFocus(backup_ctl);
            return;
        }
    };
    let local_port = match parse_port_text(&local_port_text) {
        Some(p) => p,
        None => {
            set_other_settings_error(
                hwnd,
                &tr(
                    &format!("本地端口需为 {}–{} 的整数", PORT_MIN, PORT_MAX),
                    &format!("Local port must be an integer from {} to {}", PORT_MIN, PORT_MAX),
                ),
            );
            SetFocus(local_port_ctl);
            return;
        }
    };
    let remote_port = match parse_port_text(&remote_port_text) {
        Some(p) => p,
        None => {
            set_other_settings_error(
                hwnd,
                &tr(
                    &format!("远端端口需为 {}–{} 的整数", PORT_MIN, PORT_MAX),
                    &format!("Remote port must be an integer from {} to {}", PORT_MIN, PORT_MAX),
                ),
            );
            SetFocus(remote_port_ctl);
            return;
        }
    };
    let cur = current_settings();
    let runtime_active = RUNTIME
        .get()
        .and_then(|rt| {
            rt.shared
                .lock()
                .ok()
                .map(|s| s.enabled || s.busy)
        })
        .unwrap_or(false);
    if runtime_active && (local_port != cur.local_port || remote_port != cur.remote_port) {
        set_other_settings_error(
            hwnd,
            trs(
                "请先关闭代理并等待当前操作完成后再修改端口",
                "Disable the proxy and wait for the current operation to finish before changing ports",
            ),
        );
        SetFocus(local_port_ctl);
        return;
    }
    // Changing the local port to the address of an already-enabled foreign
    // system proxy would silently hijack that proxy. Only allow it when the
    // address is our own recorded residual waiting to be cleaned.
    if local_port != cur.local_port {
        if let Ok(proxy) = read_proxy_state() {
            let applied_marker = load_state().applied_port;
            if proxy.proxy_enable == Some(1)
                && proxy
                    .proxy_server
                    .as_deref()
                    .map(str::trim)
                    .map(|s| s == proxy_addr_for_port(local_port))
                    .unwrap_or(false)
                && residual_ours_port(&proxy, applied_marker) != Some(local_port)
            {
                set_other_settings_error(
                    hwnd,
                    &tr(
                        &format!(
                            "本地端口 {} 与你当前已启用的系统代理 127.0.0.1:{} 相同，开启时会接管该代理；请更换本地端口，或先关闭原系统代理。",
                            local_port, local_port
                        ),
                        &format!(
                            "Local port {} matches your currently enabled system proxy 127.0.0.1:{}; enabling would take over that proxy. Choose another local port or turn off the existing system proxy first.",
                            local_port, local_port
                        ),
                    ),
                );
                SetFocus(local_port_ctl);
                return;
            }
        }
    }
    let adb_serial = selected_device_serial(hwnd).unwrap_or_else(|| cur.adb_serial.clone());

    let mut s = cur;
    s.language = if draft_is_en() { Lang::En } else { Lang::Zh };
    s.theme = if draft_is_dark() { ThemeMode::Dark } else { ThemeMode::Light };
    s.username = username;
    s.log_keep = log_keep;
    s.backup_keep = backup_keep;
    s.adb_serial = adb_serial;
    s.local_port = local_port;
    s.remote_port = remote_port;
    if !pw.is_empty() {
        set_password(&mut s, &pw);
    } else if DRAFT_CLEAR_PW.load(Ordering::Relaxed) {
        clear_password(&mut s);
    }

    if let Err(e) = apply_settings(&s) {
        let msg = format!("{}: {}", trs("保存设置失败", "Failed to save settings"), e);
        set_other_settings_error(hwnd, &msg);
        file_log("ERROR", &format!("设置保存失败: {}", e));
        return;
    }
    file_log(
        "INFO",
        &format!(
            "设置已保存: language={:?}, theme={:?}, username={}, password_set={}, log_keep={}, backup_keep={}, adb_serial={}, local_port={}, remote_port={}",
            s.language,
            s.theme,
            s.username,
            has_password(&s),
            s.log_keep,
            s.backup_keep,
            if s.adb_serial.is_empty() { "<auto>" } else { &s.adb_serial },
            s.local_port,
            s.remote_port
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
        let device_label = if s.adb_serial.is_empty() {
            tr("自动选择（首个在线设备）", "Auto (first online device)")
        } else {
            s.adb_serial.clone()
        };
        let forward_msg = tr(
            &format!(
                "设备与转发设置已应用：ADB 设备 {}；本地端口 127.0.0.1:{}，远端端口 {}（下次开启代理时生效）。",
                device_label, s.local_port, s.remote_port
            ),
            &format!(
                "Device & forwarding settings applied: ADB device {}; local port 127.0.0.1:{}, remote port {} (used next time the proxy starts).",
                device_label, s.local_port, s.remote_port
            ),
        );
        push_log_level(&rt.shared, "INFO", &forward_msg);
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

pub(crate) unsafe extern "system" fn settings_proc(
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
                DestroyWindow(hwnd);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_SIZE => {
            layout_settings_controls(hwnd);
            0
        }
        WM_APP_DEVICES_READY => {
            let raw = lparam as *mut DeviceFetchResult;
            if !raw.is_null() {
                let payload = *Box::from_raw(raw);
                finish_populate_device_combo(hwnd, payload);
            }
            0
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let ctl = lparam as HWND;
            let id = if ctl.is_null() { 0 } else { GetDlgCtrlID(ctl) as usize };
            let p = palette();
            let on_card = settings_label_on_card(id);
            let bg = if on_card { p.card } else { p.page };
            let color = match id {
                ID_SET_TITLE | ID_SET_ACC_TITLE | ID_SET_APP_TITLE | ID_SET_STORE_TITLE
                | ID_SET_LEGAL_TITLE | ID_SET_DEVICE_TITLE => p.text,
                ID_SET_ERROR => p.error,
                ID_SET_SUBTITLE | ID_SET_ACC_DESC | ID_SET_USER_NOTE | ID_SET_APP_NOTE
                | ID_SET_LEGAL_DESC | ID_SET_STORE_DESC | ID_SET_UPDATE_STATUS
                | ID_SET_DEVICE_DESC | ID_SET_DEVICE_HINT => p.muted,
                ID_SET_USER_LABEL | ID_SET_PW_LABEL | ID_SET_PW2_LABEL | ID_SET_APP_LANG_LABEL
                | ID_SET_APP_THEME_LABEL | ID_SET_LOG_LABEL | ID_SET_BACKUP_LABEL
                | ID_SET_UPDATE_SOURCE | ID_SET_LOG_HINT | ID_SET_BACKUP_HINT
                | ID_SET_ADB_LABEL | ID_SET_LOCAL_LABEL | ID_SET_REMOTE_LABEL
                | ID_SET_LOCAL_HINT | ID_SET_REMOTE_HINT => p.text2,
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
                    switch_language_live(hwnd, false);
                }
                ID_SET_LANG_EN => {
                    switch_language_live(hwnd, true);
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
                ID_SET_ADB_REFRESH => {
                    let current_serial = selected_device_serial(hwnd)
                        .unwrap_or_else(|| current_settings().adb_serial);
                    start_populate_device_combo(hwnd, &current_serial);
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
            SETTINGS_ERROR_FROM_DEVICE.store(0, Ordering::SeqCst);
            if let Some(rt) = RUNTIME.get() {
                let main = rt.main_hwnd as HWND;
                if IsWindow(main) != 0 && !SHUTTING_DOWN.load(Ordering::SeqCst) {
                    set_main_children_visible(main, true, std::ptr::null_mut());
                    SetForegroundWindow(main);
                    redraw_all(main);
                    let settings_btn = GetDlgItem(main, ID_SETTINGS as i32);
                    if !settings_btn.is_null() {
                        SetFocus(settings_btn);
                    } else {
                        SetFocus(main);
                    }
                }
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
