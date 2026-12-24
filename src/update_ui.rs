use std::sync::atomic::Ordering;
use std::thread::{self};

use winapi::shared::minwindef::{HINSTANCE, LPARAM, LRESULT, UINT, WPARAM};
use winapi::shared::windef::{HDC, HWND};
use winapi::um::libloaderapi::GetModuleHandleW;
use winapi::um::shellapi::ShellExecuteW;
use winapi::um::wingdi::{
    SetBkColor,
    SetBkMode, SetTextColor, OPAQUE,
};
use winapi::um::winuser::{
    DefWindowProcW, DestroyWindow, EnableWindow, GetDlgCtrlID, GetDlgItem, IsWindow, PostMessageW,
    SetFocus, ES_MULTILINE, ES_READONLY, VK_ESCAPE,
    MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, SW_SHOWNORMAL, WM_CLOSE,
    WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN,
    WM_PAINT,
};
use crate::backend::*;
use crate::constants::*;
use crate::dialogs::settings::*;
use crate::main_window::*;
use crate::msgbox::message_box;
use crate::settings::*;
use crate::state::*;
use crate::theme::*;
use crate::update;
use crate::widgets::*;

struct UpdateThreadResult {
    result: Result<update::UpdateCheck, String>,
}

pub(crate) unsafe fn open_external_url(url: &str) -> Result<(), String> {
    let lower = url.trim().to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(tr(
            "链接不是有效的 http/https 地址",
            "Link is not a valid http/https address",
        ));
    }
    let op = wide("open");
    let target = wide(url.trim());
    let r = ShellExecuteW(
        std::ptr::null_mut(),
        op.as_ptr(),
        target.as_ptr(),
        std::ptr::null(),
        std::ptr::null(),
        SW_SHOWNORMAL,
    );
    if r as isize > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecuteW = {}", r as isize))
    }
}

pub(crate) struct UpdateNoticeText {
    window_title: String,
    heading: String,
    version_line: String,
    subtitle: String,
    notes_label: String,
    notes_body: String,
    risk_title: String,
    risk_body: String,
    audit_body: String,
    repo_label: String,
    repo_url: String,
    download_label: String,
    download_url: String,
    sha_line: String,
    hint: String,
    later_button: String,
    confirm_button: String,
}

pub(crate) fn build_update_notice(info: &update::UpdateCheck) -> UpdateNoticeText {
    let notes = info.notes.trim();
    let notes_body = if notes.is_empty() {
        tr(
            "维护者未填写更新说明，请前往 GitHub 仓库查看发布说明。",
            "The maintainer did not provide release notes; check the GitHub repository for details.",
        )
    } else {
        notes.to_string()
    };
    let download_url = if info.url.trim().is_empty() {
        update::RELEASES_URL.to_string()
    } else {
        info.url.trim().to_string()
    };
    let sha = info.sha256.trim();
    let sha_line = if sha.is_empty() {
        tr(
            "SHA-256：更新清单未提供",
            "SHA-256: not provided in the update manifest",
        )
    } else {
        format!("SHA-256：{}", sha)
    };
    UpdateNoticeText {
        window_title: tr(
            "发现新版本 · PhoneBridgeSwitch",
            "Update available · PhoneBridgeSwitch",
        ),
        heading: tr("发现新版本", "Update available"),
        version_line: tr(
            &format!("最新版本：{}　·　当前版本：{}", info.latest, info.current),
            &format!("Latest version: {}　·　Current version: {}", info.latest, info.current),
        ),
        subtitle: tr(
            "仅作提醒，不会自动下载、替换或安装；是否前往 GitHub 由您确认。",
            "Notification only: nothing is downloaded or installed automatically. Opening GitHub is your choice.",
        ),
        notes_label: tr("更新内容", "Release notes"),
        notes_body,
        risk_title: tr("更新前请自行判断", "Assess the risks before updating"),
        risk_body: tr(
            "该工具涉及网络配置、系统代理、ADB 转发等敏感操作，不同版本的行为和兼容性可能发生变化。请在更新前自行判断并评估风险。\n因使用新版本、更新过程或相关操作产生的直接、间接、附带、特殊或后果性损失，作者不承担相应责任；适用法律强制规定不得排除或限制的责任除外。",
            "This tool performs sensitive operations such as network configuration, system proxy and ADB forwarding, and behavior or compatibility may change between versions. Please assess the risks before updating.\nTo the maximum extent permitted by applicable law, the author is not liable for direct, indirect, incidental, special or consequential losses arising from using a new version or the update process; liability that cannot be excluded or limited under mandatory law remains unaffected.",
        ),
        audit_body: tr(
            "更新前请自行从 GitHub 拉取源码并审计，或让 AI 助手代为审计；审计完成后可自行构建。\n如想节省时间，也可以直接下载作者已构建并签名的版本。",
            "Before updating, pull and audit the source from GitHub yourself, or ask an AI assistant to audit it for you; you can build it after auditing.\nIf you want to save time, you can also download the version prebuilt and signed by the author.",
        ),
        repo_label: tr("GitHub 仓库：", "GitHub repository: "),
        repo_url: update::REPO_URL.to_string(),
        download_label: tr("下载：", "Download: "),
        download_url,
        sha_line,
        hint: tr(
            "点击链接只会用默认浏览器打开 GitHub，不会在本软件内下载或运行任何文件。",
            "Links open GitHub in your default browser only; this app never downloads or runs any file.",
        ),
        later_button: tr("暂不更新", "Not now"),
        confirm_button: tr("确认并前往 GitHub", "Confirm and open GitHub"),
    }
}

pub(crate) fn to_crlf(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}

/// Link rows are compact single-line buttons, so omit the scheme from the
/// visible caption to keep long release URLs readable inside the dialog. The
/// actual `https://` URL is still used for validation and opening.
pub(crate) fn display_link(url: &str) -> &str {
    let url = url.trim();
    url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url)
}

fn current_update_download_url() -> String {
    UPDATE_DOWNLOAD_URL
        .lock()
        .map(|url| url.clone())
        .unwrap_or_else(|_| update::RELEASES_URL.to_string())
}

pub(crate) unsafe fn open_update_url(url: &str) -> Result<(), String> {
    let url = url.trim();
    if !update::is_allowed_update_link(url) {
        return Err(tr(
            "该链接不在项目 GitHub 仓库允许范围内，已阻止打开。",
            "This link is outside the project's GitHub repository and was blocked.",
        ));
    }
    open_external_url(url)?;
    if let Some(rt) = RUNTIME.get() {
        let msg = tr(
            &format!("已在默认浏览器打开更新链接：{}", url),
            &format!("Opened update link in the default browser: {}", url),
        );
        push_log_level(&rt.shared, "INFO", &msg);
    }
    Ok(())
}

pub(crate) unsafe fn show_update_open_error(owner: HWND, err: &str) {
    let summary = tr(
        &format!("无法打开更新链接: {}", err),
        &format!("Failed to open the update link: {}", err),
    );
    if let Some(rt) = RUNTIME.get() {
        push_log_level(&rt.shared, "ERROR", &summary);
    }
    message_box(
        owner,
        trs("无法打开链接", "Unable to open link"),
        &summary,
        MB_OK | MB_ICONERROR,
    );
}

/// Show the built-in update notice. It never downloads or installs anything:
/// links only open GitHub in the default browser after an explicit click or
/// after the user confirms with the primary action.
pub(crate) unsafe fn show_update_notice(owner: HWND, info: &update::UpdateCheck) {
    let existing = UPDATE_HWND.load(Ordering::SeqCst);
    if existing != 0 && IsWindow(existing as HWND) != 0 {
        DestroyWindow(existing as HWND);
    }
    let hinstance = GetModuleHandleW(std::ptr::null()) as HINSTANCE;
    let notice = build_update_notice(info);
    let hwnd = create_dialog_window(
        UPDATE_CLASS,
        &notice.window_title,
        760,
        722,
        owner,
        hinstance,
    );
    if hwnd.is_null() {
        let summary = tr(
            "创建更新提醒窗口失败，未执行任何更新操作。",
            "Failed to create the update notice window; no update action was taken.",
        );
        if let Some(rt) = RUNTIME.get() {
            push_log_level(&rt.shared, "ERROR", &summary);
        }
        let title = trs("发现新版本", "Update available");
        let msg = format!(
            "{}\n\n{} {}",
            summary,
            tr("GitHub 仓库：", "GitHub repository:"),
            update::REPO_URL
        );
        message_box(owner, title, &msg, MB_OK | MB_ICONWARNING);
        return;
    }
    UPDATE_HWND.store(hwnd as isize, Ordering::SeqCst);
    if let Ok(mut stored) = UPDATE_DOWNLOAD_URL.lock() {
        *stored = notice.download_url.clone();
    }
    let repo_link_text = format!("{}{}", notice.repo_label, display_link(&notice.repo_url));
    let download_link_text = format!(
        "{}{}",
        notice.download_label,
        display_link(&notice.download_url)
    );

    // Header (page background)
    create_label(
        hwnd,
        hinstance,
        &notice.heading,
        32,
        12,
        696,
        38,
        ID_UPDATE_TITLE,
        theme().font_title,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        &notice.version_line,
        32,
        50,
        696,
        24,
        ID_UPDATE_VERSION,
        theme().font_h2,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        &notice.subtitle,
        32,
        76,
        696,
        18,
        ID_UPDATE_SUBTITLE,
        theme().font_tiny,
        0,
    );

    // Content card. The notes viewport is 184px tall (160px inner height),
    // which shows the current bilingual release notes in full without
    // scrolling; longer notes use the self-drawn scrollbar inside
    // PhoneBridgeSwitchEdit. The two link rows are single-line buttons to
    // keep the disclaimer and links readable without clipping.
    create_panel(hwnd, hinstance, 0, 24, 100, 712, 540);
    create_label(
        hwnd,
        hinstance,
        &notice.notes_label,
        48,
        110,
        664,
        18,
        ID_UPDATE_NOTES_LABEL,
        theme().font_small,
        0,
    );
    let notes_edit = create_edit(
        hwnd,
        hinstance,
        "",
        48,
        130,
        664,
        184,
        ID_UPDATE_NOTES,
        theme().font_small,
        ES_MULTILINE | ES_READONLY,
    );
    set_text(notes_edit as isize, &to_crlf(&notice.notes_body));
    create_label(
        hwnd,
        hinstance,
        &notice.risk_title,
        48,
        320,
        664,
        20,
        ID_UPDATE_RISK_TITLE,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        &to_crlf(&notice.risk_body),
        48,
        342,
        664,
        120,
        ID_UPDATE_RISK_TEXT,
        theme().font_small,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        &to_crlf(&notice.audit_body),
        48,
        466,
        664,
        60,
        ID_UPDATE_AUDIT_TEXT,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        &repo_link_text,
        BTN_LINK,
        48,
        530,
        664,
        30,
        ID_UPDATE_REPO_LINK,
    );
    create_button(
        hwnd,
        hinstance,
        &download_link_text,
        BTN_LINK,
        48,
        562,
        664,
        30,
        ID_UPDATE_DOWNLOAD_LINK,
    );
    create_label(
        hwnd,
        hinstance,
        &notice.sha_line,
        48,
        594,
        664,
        18,
        ID_UPDATE_SHA_LABEL,
        theme().font_tiny,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        &notice.hint,
        48,
        614,
        664,
        18,
        ID_UPDATE_HINT,
        theme().font_tiny,
        0,
    );

    // Footer actions (page background)
    create_button(
        hwnd,
        hinstance,
        &notice.later_button,
        BTN_SECONDARY,
        32,
        650,
        180,
        40,
        ID_UPDATE_LATER,
    );
    create_button(
        hwnd,
        hinstance,
        &notice.confirm_button,
        BTN_PRIMARY,
        448,
        650,
        280,
        40,
        ID_UPDATE_GO,
    );

    push_panels_to_bottom(hwnd);
    show_dialog_window(hwnd);
    // Focus the safe default so an accidental Space/Enter does not open a browser.
    let later = GetDlgItem(hwnd, ID_UPDATE_LATER as i32);
    if !later.is_null() {
        SetFocus(later);
    }
}

pub(crate) unsafe extern "system" fn update_proc(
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
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let ctl = lparam as HWND;
            let id = if ctl.is_null() { 0 } else { GetDlgCtrlID(ctl) as usize };
            let p = palette();
            if id == ID_UPDATE_NOTES {
                SetBkMode(hdc, OPAQUE as i32);
                SetBkColor(hdc, p.input);
                SetTextColor(hdc, p.text);
                theme().input_brush() as LRESULT
            } else {
                let on_page = matches!(
                    id,
                    ID_UPDATE_TITLE | ID_UPDATE_VERSION | ID_UPDATE_SUBTITLE
                );
                let bg = if on_page { p.page } else { p.card };
                let color = match id {
                    ID_UPDATE_TITLE => p.text,
                    ID_UPDATE_VERSION => p.accent,
                    ID_UPDATE_SUBTITLE | ID_UPDATE_HINT => p.muted,
                    ID_UPDATE_RISK_TITLE => p.warn,
                    ID_UPDATE_RISK_TEXT | ID_UPDATE_AUDIT_TEXT | ID_UPDATE_SHA_LABEL => p.text2,
                    _ => p.text,
                };
                SetBkMode(hdc, OPAQUE as i32);
                SetBkColor(hdc, bg);
                SetTextColor(hdc, color);
                if on_page {
                    theme().page_brush() as LRESULT
                } else {
                    theme().card_brush() as LRESULT
                }
            }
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
                ID_UPDATE_LATER => {
                    DestroyWindow(hwnd);
                }
                ID_UPDATE_GO => {
                    let url = current_update_download_url();
                    match open_update_url(&url) {
                        Ok(()) => {
                            DestroyWindow(hwnd);
                        }
                        Err(err) => show_update_open_error(hwnd, &err),
                    }
                }
                ID_UPDATE_REPO_LINK => {
                    if let Err(err) = open_update_url(update::REPO_URL) {
                        show_update_open_error(hwnd, &err);
                    }
                }
                ID_UPDATE_DOWNLOAD_LINK => {
                    let url = current_update_download_url();
                    if let Err(err) = open_update_url(&url) {
                        show_update_open_error(hwnd, &err);
                    }
                }
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_KEYDOWN => {
            if wparam == VK_ESCAPE as WPARAM {
                DestroyWindow(hwnd);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DESTROY => {
            if UPDATE_HWND.load(Ordering::SeqCst) == hwnd as isize {
                UPDATE_HWND.store(0, Ordering::SeqCst);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Run the update check on a background thread so the UI stays responsive.
/// The source is fixed to the project-owned repository manifest.
pub(crate) unsafe fn start_update_check(owner: HWND) {
    if UPDATE_CHECKING.swap(true, Ordering::SeqCst) {
        message_box(
            owner,
            trs("检查更新", "Check update"),
            &tr(
                "正在检查更新，请稍候…",
                "An update check is already running, please wait…",
            ),
            MB_OK | MB_ICONINFORMATION,
        );
        return;
    }
    let source = update::DEFAULT_UPDATE_URL;
    let settings_raw = SETTINGS_HWND.load(Ordering::SeqCst);
    let settings = if settings_raw != 0 && IsWindow(settings_raw as HWND) != 0 {
        Some(settings_raw as HWND)
    } else {
        None
    };
    if let Some(sh) = settings {
        set_text(
            GetDlgItem(sh, ID_SET_UPDATE_STATUS as i32) as isize,
            trs("正在检查更新…", "Checking for updates…"),
        );
        EnableWindow(GetDlgItem(sh, ID_SET_CHECK_UPDATE as i32), 0);
    }
    if let Some(rt) = RUNTIME.get() {
        let msg = tr(
            &format!("正在检查更新：{}", source),
            &format!("Checking for updates: {}", source),
        );
        push_log_level(&rt.shared, "INFO", &msg);
    }
    let main_raw = RUNTIME
        .get()
        .map(|rt| rt.main_hwnd)
        .unwrap_or(owner as isize);
    thread::spawn(move || {
        let result = update::check_for_update(env!("CARGO_PKG_VERSION"));
        let payload = Box::new(UpdateThreadResult { result });
        let raw = Box::into_raw(payload);
        let main = main_raw as HWND;
        if main.is_null() || IsWindow(main) == 0 {
            let _ = Box::from_raw(raw);
            UPDATE_CHECKING.store(false, Ordering::SeqCst);
            return;
        }
        if PostMessageW(main, WM_UPDATE_RESULT, 0, raw as LPARAM) == 0 {
            let _ = Box::from_raw(raw);
            UPDATE_CHECKING.store(false, Ordering::SeqCst);
        }
    });
}

pub(crate) unsafe fn finish_update_check(main: HWND, lparam: LPARAM) {
    let payload = Box::from_raw(lparam as *mut UpdateThreadResult);
    UPDATE_CHECKING.store(false, Ordering::SeqCst);
    let settings_raw = SETTINGS_HWND.load(Ordering::SeqCst);
    let settings = if settings_raw != 0 && IsWindow(settings_raw as HWND) != 0 {
        Some(settings_raw as HWND)
    } else {
        None
    };
    if let Some(sh) = settings {
        EnableWindow(GetDlgItem(sh, ID_SET_CHECK_UPDATE as i32), 1);
    }
    let owner = settings.unwrap_or(main);
    match payload.result {
        Ok(info) => {
            let summary = if info.newer {
                tr(
                    &format!("发现新版本 {}（当前 {}）", info.latest, info.current),
                    &format!("Update available: {} (current {})", info.latest, info.current),
                )
            } else {
                tr(
                    &format!("已是最新版本（当前 {}，清单版本 {}）", info.current, info.latest),
                    &format!("Up to date (current {}, manifest {})", info.current, info.latest),
                )
            };
            if let Some(rt) = RUNTIME.get() {
                push_log_level(&rt.shared, "INFO", &summary);
            }
            if let Some(sh) = settings {
                set_text(
                    GetDlgItem(sh, ID_SET_UPDATE_STATUS as i32) as isize,
                    &summary,
                );
            }
            if info.newer {
                // Built-in notice only: no download, replacement or install.
                // Opening GitHub requires an explicit click or confirmation.
                show_update_notice(owner, &info);
            } else {
                message_box(
                    owner,
                    trs("已是最新版本", "You're up to date"),
                    &summary,
                    MB_OK | MB_ICONINFORMATION,
                );
            }
        }
        Err(err) => {
            let summary = format!("{}: {}", trs("检查更新失败", "Update check failed"), err);
            if let Some(rt) = RUNTIME.get() {
                push_log_level(&rt.shared, "ERROR", &summary);
            }
            if let Some(sh) = settings {
                set_text(
                    GetDlgItem(sh, ID_SET_UPDATE_STATUS as i32) as isize,
                    &summary,
                );
            }
            let title = trs("检查更新失败", "Update check failed");
            let msg = format!(
                "{}\n\n{}",
                summary,
                tr(
                    "请检查网络连接后重试（更新源固定为项目 GitHub 仓库）。",
                    "Check your network connection and try again (the update source is fixed to the project's GitHub repository)."
                )
            );
            message_box(owner, title, &msg, MB_OK | MB_ICONWARNING);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_notice_includes_version_notes_disclaimer_and_links() {
        let info = update::UpdateCheck {
            current: "1.4.0".to_string(),
            latest: "1.5.0".to_string(),
            newer: true,
            url: "https://github.com/mocssd/PhoneBridgeSwitch/releases/download/V1.5.0/PhoneBridgeSwitch.exe".to_string(),
            notes: "修复若干问题\n改进更新提示".to_string(),
            sha256: "ABCDEF".to_string(),
        };
        let notice = build_update_notice(&info);
        assert!(notice.version_line.contains("1.5.0"));
        assert!(notice.version_line.contains("1.4.0"));
        assert!(notice.notes_body.contains("修复若干问题"));
        assert!(notice.notes_body.contains("改进更新提示"));
        assert!(notice.risk_body.contains("不承担"));
        assert!(notice.audit_body.contains("审计"));
        assert!(notice.audit_body.contains("构建"));
        assert!(notice.sha_line.contains("ABCDEF"));
        assert_eq!(notice.repo_url, update::REPO_URL);
        assert_eq!(notice.download_url, info.url);
        assert_eq!(display_link(&notice.repo_url), "github.com/mocssd/PhoneBridgeSwitch");
        assert_eq!(
            display_link(&notice.download_url),
            "github.com/mocssd/PhoneBridgeSwitch/releases/download/V1.5.0/PhoneBridgeSwitch.exe"
        );
        assert_eq!(display_link("http://example.test/a"), "example.test/a");
        assert_eq!(display_link("github.com/mocssd/PhoneBridgeSwitch"), "github.com/mocssd/PhoneBridgeSwitch");
        assert!(notice.subtitle.contains("不会自动"));
        assert!(!notice.later_button.is_empty());
        assert!(!notice.confirm_button.is_empty());
    }

    #[test]
    fn update_notice_falls_back_to_releases_and_notes_placeholder() {
        let info = update::UpdateCheck {
            current: "1.4.0".to_string(),
            latest: "1.5.0".to_string(),
            newer: true,
            url: String::new(),
            notes: String::new(),
            sha256: String::new(),
        };
        let notice = build_update_notice(&info);
        assert_eq!(notice.download_url, update::RELEASES_URL);
        assert!(update::is_allowed_update_link(&notice.download_url));
        assert!(!notice.notes_body.trim().is_empty());
        assert!(!notice.sha_line.trim().is_empty());
    }

    #[test]
    fn update_notice_dialog_text_uses_crlf_for_multiline() {
        assert_eq!(to_crlf("一\n二\r\n三\r四"), "一\r\n二\r\n三\r\n四");
    }
}
