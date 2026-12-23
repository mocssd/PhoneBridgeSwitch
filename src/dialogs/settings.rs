use std::sync::atomic::Ordering;

use winapi::shared::minwindef::{HINSTANCE, LPARAM, LRESULT, UINT, WPARAM};
use winapi::shared::windef::{HBRUSH, HDC, HWND, RECT};
use winapi::um::libloaderapi::GetModuleHandleW;
use winapi::um::wingdi::{
    SetBkColor,
    SetBkMode, SetTextColor, OPAQUE,
};
use winapi::um::winuser::{
    AdjustWindowRectEx, BeginPaint,
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnableWindow, EndPaint, FillRect, GetClientRect, GetDlgCtrlID, GetDlgItem,
    GetSystemMetrics, GetWindowRect,
    InvalidateRect, IsWindow, PAINTSTRUCT,
    SetFocus, SetForegroundWindow, SetWindowLongPtrW,
    WindowFromDC, ES_AUTOHSCROLL, ES_PASSWORD,
    SM_CXSCREEN, SM_CYSCREEN, WM_CLOSE,
    WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_ERASEBKGND, WM_PAINT, WS_BORDER, WS_CAPTION,
    WS_CLIPCHILDREN, WS_POPUP,
    WS_SYSMENU, WS_VISIBLE,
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

pub(crate) fn draft_is_en() -> bool {
    DRAFT_LANG.load(Ordering::Relaxed) == 1
}

pub(crate) fn draft_is_dark() -> bool {
    DRAFT_THEME.load(Ordering::Relaxed) == 1
}

pub(crate) unsafe fn set_button_style(btn: HWND, style: usize) {
    if btn.is_null() {
        return;
    }
    SetWindowLongPtrW(btn, 0, style as isize);
    InvalidateRect(btn, std::ptr::null(), 0);
}

pub(crate) unsafe fn create_dialog_window(
    class_name: &str,
    title: &str,
    client_w: i32,
    client_h: i32,
    owner: HWND,
    hinstance: HINSTANCE,
    visible: bool,
) -> HWND {
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: client_w,
        bottom: client_h,
    };
    AdjustWindowRectEx(&mut rc, style, 0, 0);
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    let (x, y) = if !owner.is_null() && IsWindow(owner) != 0 {
        let mut wr: RECT = std::mem::zeroed();
        GetWindowRect(owner, &mut wr);
        (
            wr.left + ((wr.right - wr.left) - w) / 2,
            wr.top + ((wr.bottom - wr.top) - h) / 2,
        )
    } else {
        (
            (GetSystemMetrics(SM_CXSCREEN) - w) / 2,
            (GetSystemMetrics(SM_CYSCREEN) - h) / 2,
        )
    };
    let class_w = wide(class_name);
    let title_w = wide(title);
    let style_use = if visible { style | WS_VISIBLE } else { style };
    CreateWindowExW(
        0,
        class_w.as_ptr(),
        title_w.as_ptr(),
        style_use,
        x.max(0),
        y.max(0),
        w,
        h,
        owner,
        std::ptr::null_mut(),
        hinstance,
        std::ptr::null_mut(),
    )
}

pub(crate) unsafe fn paint_page_with_strip(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let p = palette();
    FillRect(hdc, &rc, theme().page_brush() as HBRUSH);
    fill_rounded(hdc, 0, 0, rc.right, 8, 0, p.accent, p.accent);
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

pub(crate) unsafe fn build_settings_controls(hwnd: HWND, hinstance: HINSTANCE, cur: &AppSettings) {
    // Painted background cards first.
    create_panel(hwnd, hinstance, 0, 24, 94, 712, 202);
    create_panel(hwnd, hinstance, 0, 24, 306, 712, 154);
    create_panel(hwnd, hinstance, 0, 24, 470, 712, 208);
    create_panel(hwnd, hinstance, 0, 24, 690, 712, 112);

    // Header
    create_label(
        hwnd,
        hinstance,
        trs("设置", "Settings"),
        32,
        24,
        696,
        38,
        ID_SET_TITLE,
        theme().font_title,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "本地账户、界面语言、存储限额与更新源。所有设置仅保存在本机。",
            "Local account, language, retention limits and update source. All settings stay on this device.",
        ),
        32,
        62,
        696,
        20,
        ID_SET_SUBTITLE,
        theme().font_small,
        0,
    );

    // Account card
    create_label(
        hwnd,
        hinstance,
        trs("本地账户", "Local account"),
        48,
        108,
        300,
        24,
        ID_SET_ACC_TITLE,
        theme().font_h2,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "用于本机启动解锁；密码仅保存加盐哈希，不保存明文。",
            "Used to unlock the app at startup; only a salted hash is stored, never plaintext.",
        ),
        48,
        132,
        660,
        18,
        ID_SET_ACC_DESC,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs("用户名", "Username"),
        48,
        166,
        124,
        24,
        ID_SET_USER_LABEL,
        theme().font_small,
        0,
    );
    let _ = create_edit(
        hwnd,
        hinstance,
        &cur.username,
        180,
        162,
        182,
        28,
        ID_SET_USER,
        theme().font_small,
        ES_AUTOHSCROLL | WS_BORDER,
    );
    create_label(
        hwnd,
        hinstance,
        trs("新密码", "New password"),
        48,
        202,
        124,
        24,
        ID_SET_PW_LABEL,
        theme().font_small,
        0,
    );
    let edit_pw = create_edit(
        hwnd,
        hinstance,
        "",
        180,
        198,
        182,
        28,
        ID_SET_PW,
        theme().font_small,
        ES_PASSWORD | ES_AUTOHSCROLL | WS_BORDER,
    );
    create_label(
        hwnd,
        hinstance,
        trs("确认新密码", "Confirm password"),
        48,
        238,
        124,
        24,
        ID_SET_PW2_LABEL,
        theme().font_small,
        0,
    );
    let edit_pw2 = create_edit(
        hwnd,
        hinstance,
        "",
        180,
        234,
        182,
        28,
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
            "设置密码后，下次启动需输入用户名和密码。\n留空并保存表示保持原密码不变；\n忘记密码可删除本机 settings.ini 重置。",
            "Set a password to require sign-in next launch.\nLeave blank to keep the current one.\nForgot it? Delete settings.ini to reset.",
        ),
        408,
        160,
        304,
        86,
        ID_SET_USER_NOTE,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("清除已设密码", "Clear saved password"),
        BTN_TONAL,
        408,
        250,
        180,
        28,
        ID_SET_CLEAR_PW,
    );

    // Appearance card
    create_label(
        hwnd,
        hinstance,
        trs("语言与外观", "Language & appearance"),
        48,
        318,
        300,
        24,
        ID_SET_APP_TITLE,
        theme().font_h2,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs("界面语言", "Language"),
        48,
        356,
        120,
        24,
        ID_SET_APP_LANG_LABEL,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        "中文",
        BTN_SECONDARY,
        180,
        350,
        108,
        36,
        ID_SET_LANG_ZH,
    );
    create_button(
        hwnd,
        hinstance,
        "English",
        BTN_SECONDARY,
        296,
        350,
        108,
        36,
        ID_SET_LANG_EN,
    );
    create_label(
        hwnd,
        hinstance,
        trs("主题模式", "Theme"),
        48,
        404,
        120,
        24,
        ID_SET_APP_THEME_LABEL,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("浅色", "Light"),
        BTN_SECONDARY,
        180,
        398,
        108,
        36,
        ID_SET_THEME_LIGHT,
    );
    create_button(
        hwnd,
        hinstance,
        trs("深色", "Dark"),
        BTN_SECONDARY,
        296,
        398,
        108,
        36,
        ID_SET_THEME_DARK,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "语言与主题在点击“保存并应用”后立即生效。",
            "Language and theme apply immediately after “Save & apply”.",
        ),
        430,
        356,
        286,
        60,
        ID_SET_APP_NOTE,
        theme().font_small,
        0,
    );

    // Storage, logs & update card
    create_label(
        hwnd,
        hinstance,
        trs("存储、日志与更新", "Storage, logs & updates"),
        48,
        482,
        360,
        24,
        ID_SET_STORE_TITLE,
        theme().font_h2,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "日志和备份只保留最新指定数量；超过上限时自动删除最旧的一份。",
            "Only the newest logs and backups are kept; when the limit is exceeded the oldest one is deleted.",
        ),
        48,
        507,
        660,
        18,
        ID_SET_STORE_DESC,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "日志文件上限（含当前）",
            "Log files to keep",
        ),
        48,
        538,
        192,
        20,
        ID_SET_LOG_LABEL,
        theme().font_small,
        0,
    );
    let _ = create_edit(
        hwnd,
        hinstance,
        &cur.log_keep.to_string(),
        252,
        534,
        76,
        26,
        ID_SET_LOG_KEEP,
        theme().font_small,
        ES_AUTOHSCROLL | WS_BORDER,
    );
    create_label(
        hwnd,
        hinstance,
        &tr(
            &format!("个文件（含当前，1–{}）", LOG_KEEP_MAX),
            &format!("files (incl. active, 1–{})", LOG_KEEP_MAX),
        ),
        340,
        538,
        200,
        20,
        ID_SET_LOG_HINT,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs("备份保留上限", "Backups to keep"),
        48,
        578,
        192,
        20,
        ID_SET_BACKUP_LABEL,
        theme().font_small,
        0,
    );
    let _ = create_edit(
        hwnd,
        hinstance,
        &cur.backup_keep.to_string(),
        252,
        574,
        76,
        26,
        ID_SET_BACKUP_KEEP,
        theme().font_small,
        ES_AUTOHSCROLL | WS_BORDER,
    );
    create_label(
        hwnd,
        hinstance,
        &tr(
            &format!("份（1–{}，超出删最旧）", BACKUP_KEEP_MAX),
            &format!("backups (1–{}, oldest removed)", BACKUP_KEEP_MAX),
        ),
        340,
        578,
        330,
        20,
        ID_SET_BACKUP_HINT,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "更新源：GitHub 仓库 mocssd/PhoneBridgeSwitch（固定）",
            "Update source: GitHub repo mocssd/PhoneBridgeSwitch (fixed)",
        ),
        48,
        618,
        500,
        20,
        ID_SET_UPDATE_SOURCE,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("检查更新", "Check update"),
        BTN_TONAL,
        580,
        610,
        110,
        34,
        ID_SET_CHECK_UPDATE,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "仅在点击“检查更新”时访问项目 GitHub 仓库的固定清单；不后台自动联网。",
            "Contacted only when you click Check update; the manifest is fixed to the project's GitHub repository. No automatic background requests.",
        ),
        48,
        650,
        660,
        18,
        ID_SET_UPDATE_STATUS,
        theme().font_tiny,
        0,
    );

    // Legal card
    create_label(
        hwnd,
        hinstance,
        trs("协议与法律声明", "Agreements & legal"),
        48,
        702,
        300,
        24,
        ID_SET_LEGAL_TITLE,
        theme().font_h2,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "点击查看完整文本；首次使用必须阅读并二次确认同意后才能进入主界面。",
            "Open the full texts below. First-time use requires reading and confirming agreement twice before entering the app.",
        ),
        48,
        724,
        660,
        20,
        ID_SET_LEGAL_DESC,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("用户许可协议", "EULA"),
        BTN_TONAL,
        48,
        754,
        132,
        32,
        ID_SET_DOC_EULA,
    );
    create_button(
        hwnd,
        hinstance,
        trs("隐私协议", "Privacy Policy"),
        BTN_TONAL,
        188,
        754,
        128,
        32,
        ID_SET_DOC_PRIVACY,
    );
    create_button(
        hwnd,
        hinstance,
        trs("免责声明", "Disclaimer"),
        BTN_TONAL,
        324,
        754,
        118,
        32,
        ID_SET_DOC_DISCLAIMER,
    );
    create_button(
        hwnd,
        hinstance,
        trs("第三方开源许可", "Third-party notices"),
        BTN_TONAL,
        450,
        754,
        168,
        32,
        ID_SET_DOC_THIRDPARTY,
    );

    // Footer
    create_label(
        hwnd,
        hinstance,
        "",
        32,
        816,
        470,
        22,
        ID_SET_ERROR,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("保存并应用", "Save & apply"),
        BTN_PRIMARY,
        526,
        806,
        122,
        40,
        ID_SET_SAVE,
    );
    create_button(
        hwnd,
        hinstance,
        trs("关闭", "Close"),
        BTN_SECONDARY,
        656,
        806,
        80,
        40,
        ID_SET_CLOSE,
    );
    push_panels_to_bottom(hwnd);
}

pub(crate) unsafe fn open_settings_window(main_hwnd: HWND) {
    let existing = SETTINGS_HWND.load(Ordering::SeqCst);
    if existing != 0 && IsWindow(existing as HWND) != 0 {
        SetForegroundWindow(existing as HWND);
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

    let hinstance = GetModuleHandleW(std::ptr::null()) as HINSTANCE;
    let title = tr("设置 · PhoneBridgeSwitch", "Settings · PhoneBridgeSwitch");
    let hwnd = create_dialog_window(
        SETTINGS_CLASS,
        &title,
        760,
        870,
        main_hwnd,
        hinstance,
        true,
    );
    if hwnd.is_null() {
        file_log("ERROR", "创建设置窗口失败");
        return;
    }
    SETTINGS_HWND.store(hwnd as isize, Ordering::SeqCst);
    EnableWindow(main_hwnd, 0);
    build_settings_controls(hwnd, hinstance, &cur);
    refresh_settings_toggles(hwnd);
    redraw_all(hwnd);
    SetForegroundWindow(hwnd);
}

pub(crate) unsafe fn save_settings_from_dialog(hwnd: HWND) {
    let err_ctl = GetDlgItem(hwnd, ID_SET_ERROR as i32);
    let user_ctl = GetDlgItem(hwnd, ID_SET_USER as i32);
    let pw_ctl = GetDlgItem(hwnd, ID_SET_PW as i32);
    let pw2_ctl = GetDlgItem(hwnd, ID_SET_PW2 as i32);
    let log_ctl = GetDlgItem(hwnd, ID_SET_LOG_KEEP as i32);
    let backup_ctl = GetDlgItem(hwnd, ID_SET_BACKUP_KEEP as i32);
    let username = get_control_text(user_ctl as isize).trim().to_string();
    let pw = get_control_text(pw_ctl as isize);
    let pw2 = get_control_text(pw2_ctl as isize);
    let log_keep_text = get_control_text(log_ctl as isize).trim().to_string();
    let backup_keep_text = get_control_text(backup_ctl as isize).trim().to_string();

    if username.is_empty() {
        set_text(err_ctl as isize, trs("用户名不能为空", "Username cannot be empty"));
        SetFocus(user_ctl);
        return;
    }
    if username.chars().count() > 32 {
        set_text(
            err_ctl as isize,
            trs("用户名不能超过 32 个字符", "Username must be at most 32 characters"),
        );
        SetFocus(user_ctl);
        return;
    }
    if !pw.is_empty() || !pw2.is_empty() {
        if pw != pw2 {
            set_text(
                err_ctl as isize,
                trs("两次输入的密码不一致", "Passwords do not match"),
            );
            SetFocus(pw2_ctl);
            return;
        }
        let n = pw.chars().count();
        if n < 4 {
            set_text(
                err_ctl as isize,
                trs("密码至少需要 4 个字符", "Password must be at least 4 characters"),
            );
            SetFocus(pw_ctl);
            return;
        }
        if n > 64 {
            set_text(
                err_ctl as isize,
                trs("密码不能超过 64 个字符", "Password must be at most 64 characters"),
            );
            SetFocus(pw_ctl);
            return;
        }
    }
    let log_keep = match log_keep_text.parse::<u32>() {
        Ok(n) if (LOG_KEEP_MIN..=LOG_KEEP_MAX).contains(&n) => n,
        _ => {
            set_text(
                err_ctl as isize,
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
            set_text(
                err_ctl as isize,
                &tr(
                    &format!("备份保留上限需为 {}–{} 的整数", BACKUP_KEEP_MIN, BACKUP_KEEP_MAX),
                    &format!("Backups to keep must be an integer from {} to {}", BACKUP_KEEP_MIN, BACKUP_KEEP_MAX),
                ),
            );
            SetFocus(backup_ctl);
            return;
        }
    };
    let mut s = current_settings();
    s.language = if draft_is_en() { Lang::En } else { Lang::Zh };
    s.theme = if draft_is_dark() { ThemeMode::Dark } else { ThemeMode::Light };
    s.username = username;
    s.log_keep = log_keep;
    s.backup_keep = backup_keep;
    if !pw.is_empty() {
        set_password(&mut s, &pw);
    } else if DRAFT_CLEAR_PW.load(Ordering::Relaxed) {
        clear_password(&mut s);
    }

    if let Err(e) = apply_settings(&s) {
        let msg = format!("{}: {}", trs("保存设置失败", "Failed to save settings"), e);
        set_text(err_ctl as isize, &msg);
        file_log("ERROR", &format!("设置保存失败: {}", e));
        return;
    }
    file_log(
        "INFO",
        &format!(
            "设置已保存: language={:?}, theme={:?}, username={}, password_set={}, log_keep={}, backup_keep={}",
            s.language,
            s.theme,
            s.username,
            has_password(&s),
            s.log_keep,
            s.backup_keep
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
            paint_page_with_strip(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let ctl = WindowFromDC(hdc);
            let id = if ctl.is_null() { 0 } else { GetDlgCtrlID(ctl) as usize };
            let p = palette();
            let on_card = (510..=539).contains(&id);
            let bg = if on_card { p.card } else { p.page };
            let color = match id {
                ID_SET_TITLE | ID_SET_ACC_TITLE | ID_SET_APP_TITLE | ID_SET_STORE_TITLE
                | ID_SET_LEGAL_TITLE => p.text,
                ID_SET_ERROR => p.error,
                ID_SET_SUBTITLE | ID_SET_ACC_DESC | ID_SET_USER_NOTE | ID_SET_APP_NOTE
                | ID_SET_LEGAL_DESC | ID_SET_STORE_DESC | ID_SET_UPDATE_STATUS => p.muted,
                ID_SET_USER_LABEL | ID_SET_PW_LABEL | ID_SET_PW2_LABEL | ID_SET_APP_LANG_LABEL
                | ID_SET_APP_THEME_LABEL | ID_SET_LOG_LABEL | ID_SET_BACKUP_LABEL
                | ID_SET_UPDATE_SOURCE | ID_SET_LOG_HINT | ID_SET_BACKUP_HINT => p.text2,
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
                    DRAFT_LANG.store(0, Ordering::SeqCst);
                    refresh_settings_toggles(hwnd);
                }
                ID_SET_LANG_EN => {
                    DRAFT_LANG.store(1, Ordering::SeqCst);
                    refresh_settings_toggles(hwnd);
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
            if let Some(rt) = RUNTIME.get() {
                let main = rt.main_hwnd as HWND;
                if IsWindow(main) != 0 {
                    EnableWindow(main, 1);
                    SetForegroundWindow(main);
                    redraw_all(main);
                }
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
