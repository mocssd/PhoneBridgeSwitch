use std::sync::atomic::Ordering;

use winapi::shared::minwindef::{HINSTANCE, LPARAM, LRESULT, UINT, WPARAM};
use winapi::shared::windef::{HDC, HWND};
use winapi::um::libloaderapi::GetModuleHandleW;
use winapi::um::wingdi::{
    SetBkColor,
    SetBkMode, SetTextColor, OPAQUE,
};
use winapi::um::winuser::{
    DefWindowProcW, DestroyWindow, EnableWindow, GetDlgCtrlID, GetDlgItem,
    InvalidateRect, IsWindow, MessageBoxW, PostQuitMessage, SetForegroundWindow,
    WindowFromDC, ES_AUTOVSCROLL,
    ES_MULTILINE, ES_READONLY,
    MB_ICONERROR, MB_ICONWARNING, MB_DEFBUTTON2, MB_OK, MB_YESNO, IDYES, WM_CLOSE,
    WM_COMMAND, WM_CTLCOLORSTATIC, WM_DESTROY, WM_ERASEBKGND, WM_PAINT, WS_BORDER, WS_VSCROLL,
};
use crate::backend::*;
use crate::constants::*;
use crate::dialogs::legal::*;
use crate::dialogs::login::*;
use crate::dialogs::settings::*;
use crate::legal::{legal_text, legal_title};
use crate::settings::*;
use crate::state::*;
use crate::theme::*;
use crate::tray::*;
use crate::widgets::*;

pub(crate) fn consent_combined_text() -> String {
    let mut out = String::new();
    for kind in 1..=4u8 {
        if kind > 1 {
            out.push_str("\r\n\r\n");
        }
        out.push_str(legal_title(kind));
        out.push_str("\r\n");
        out.push_str(&"=".repeat(56));
        out.push_str("\r\n\r\n");
        out.push_str(&legal_text(kind).replace("\r\n", "\n").replace('\n', "\r\n"));
    }
    out
}

pub(crate) unsafe fn build_consent_controls(hwnd: HWND, hinstance: HINSTANCE) {
    create_label(
        hwnd,
        hinstance,
        trs(
            "首次使用 · 用户协议与免责声明",
            "Before you start · Terms & disclaimers",
        ),
        32,
        22,
        796,
        36,
        ID_CONSENT_TITLE,
        theme().font_title,
        0,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "使用本软件前，请完整阅读并同意《用户许可协议》《隐私政策》《免责声明》和《第三方开源许可》。",
            "Before using this app, read and agree to the EULA, Privacy Policy, Disclaimer and Third-party notices below.",
        ),
        32,
        60,
        796,
        40,
        ID_CONSENT_SUB,
        theme().font_small,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("用户许可协议", "EULA"),
        BTN_TONAL,
        32,
        102,
        140,
        32,
        ID_CONSENT_DOC_EULA,
    );
    create_button(
        hwnd,
        hinstance,
        trs("隐私政策", "Privacy Policy"),
        BTN_TONAL,
        180,
        102,
        132,
        32,
        ID_CONSENT_DOC_PRIVACY,
    );
    create_button(
        hwnd,
        hinstance,
        trs("免责声明", "Disclaimer"),
        BTN_TONAL,
        320,
        102,
        118,
        32,
        ID_CONSENT_DOC_DISCLAIMER,
    );
    create_button(
        hwnd,
        hinstance,
        trs("第三方开源许可", "Third-party notices"),
        BTN_TONAL,
        446,
        102,
        172,
        32,
        ID_CONSENT_DOC_THIRDPARTY,
    );
    let edit = create_edit(
        hwnd,
        hinstance,
        "",
        32,
        144,
        796,
        400,
        ID_CONSENT_TEXT,
        theme().font_small,
        ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL | WS_VSCROLL | WS_BORDER,
    );
    set_text(edit as isize, &consent_combined_text());
    create_button(
        hwnd,
        hinstance,
        trs(
            "☐ 请确认你已阅读并同意以上全部协议",
            "☐ I confirm that I have read and agree to all agreements above",
        ),
        BTN_SECONDARY,
        32,
        554,
        796,
        40,
        ID_CONSENT_READ,
    );
    create_label(
        hwnd,
        hinstance,
        trs(
            "请先勾选上方确认项，再点击“同意并继续”完成二次确认。",
            "Check the box above, then click “Agree & continue” to confirm again.",
        ),
        32,
        600,
        796,
        18,
        ID_CONSENT_HINT,
        theme().font_tiny,
        0,
    );
    create_button(
        hwnd,
        hinstance,
        trs("不同意并退出", "Decline & exit"),
        BTN_SECONDARY,
        32,
        632,
        170,
        40,
        ID_CONSENT_EXIT,
    );
    let agree = create_button(
        hwnd,
        hinstance,
        trs("同意并继续", "Agree & continue"),
        BTN_PRIMARY,
        632,
        632,
        196,
        40,
        ID_CONSENT_AGREE,
    );
    EnableWindow(agree, 0);
}

pub(crate) unsafe fn open_consent_window(owner: HWND, hinstance: HINSTANCE) -> Option<HWND> {
    CONSENT_CHECKED.store(false, Ordering::SeqCst);
    let title = tr(
        "PhoneBridgeSwitch · 首次使用协议与免责声明",
        "PhoneBridgeSwitch · First-run terms & disclaimers",
    );
    let hwnd = create_dialog_window(CONSENT_CLASS, &title, 860, 700, owner, hinstance, true);
    if hwnd.is_null() {
        return None;
    }
    CONSENT_HWND.store(hwnd as isize, Ordering::SeqCst);
    build_consent_controls(hwnd, hinstance);
    redraw_all(hwnd);
    SetForegroundWindow(hwnd);
    Some(hwnd)
}

pub(crate) unsafe fn consent_close_and_exit(hwnd: HWND) {
    if CONSENT_HWND.load(Ordering::SeqCst) == hwnd as isize {
        CONSENT_HWND.store(0, Ordering::SeqCst);
    }
    if IsWindow(hwnd) != 0 {
        DestroyWindow(hwnd);
    }
    if let Some(rt) = RUNTIME.get() {
        request_exit(rt.main_hwnd as HWND);
    } else {
        PostQuitMessage(0);
    }
}

pub(crate) unsafe fn consent_accept(hwnd: HWND) {
    if !CONSENT_CHECKED.load(Ordering::SeqCst) {
        return;
    }
    let mut s = current_settings();
    s.legal_accepted = true;
    if let Err(e) = apply_settings(&s) {
        file_log("ERROR", &format!("保存首次使用协议同意状态失败: {}", e));
        let msg = tr(
            &format!("无法保存协议同意状态，不能继续使用：{}", e),
            &format!("Could not save your acceptance; cannot continue: {}", e),
        );
        let msg_w = wide(&msg);
        let title_w = wide(trs("PhoneBridgeSwitch", "PhoneBridgeSwitch"));
        MessageBoxW(
            hwnd,
            msg_w.as_ptr(),
            title_w.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
        return;
    }
    file_log("INFO", "用户已阅读并二次确认同意全部协议与免责声明。");
    if CONSENT_HWND.load(Ordering::SeqCst) == hwnd as isize {
        CONSENT_HWND.store(0, Ordering::SeqCst);
    }
    DestroyWindow(hwnd);
    let hinstance = GetModuleHandleW(std::ptr::null()) as HINSTANCE;
    launch_after_gates(hinstance);
}

pub(crate) unsafe extern "system" fn consent_proc(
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
            if id == ID_CONSENT_TEXT {
                SetBkMode(hdc, OPAQUE as i32);
                SetBkColor(hdc, p.input);
                SetTextColor(hdc, p.text);
                theme().input_brush() as LRESULT
            } else {
                let color = match id {
                    ID_CONSENT_TITLE => p.text,
                    ID_CONSENT_SUB | ID_CONSENT_HINT => p.muted,
                    _ => p.text,
                };
                SetBkMode(hdc, OPAQUE as i32);
                SetBkColor(hdc, p.page);
                SetTextColor(hdc, color);
                theme().page_brush() as LRESULT
            }
        }
        WM_COMMAND => {
            let id = (wparam & 0xffff) as usize;
            let hinstance = GetModuleHandleW(std::ptr::null()) as HINSTANCE;
            match id {
                ID_CONSENT_DOC_EULA => open_legal_window(hwnd, 1, hinstance),
                ID_CONSENT_DOC_PRIVACY => open_legal_window(hwnd, 2, hinstance),
                ID_CONSENT_DOC_DISCLAIMER => open_legal_window(hwnd, 3, hinstance),
                ID_CONSENT_DOC_THIRDPARTY => open_legal_window(hwnd, 4, hinstance),
                ID_CONSENT_READ => {
                    let next = !CONSENT_CHECKED.load(Ordering::SeqCst);
                    CONSENT_CHECKED.store(next, Ordering::SeqCst);
                    let read_btn = GetDlgItem(hwnd, ID_CONSENT_READ as i32);
                    if !read_btn.is_null() {
                        set_button_style(
                            read_btn,
                            if next { BTN_TONAL } else { BTN_SECONDARY },
                        );
                        set_text(
                            read_btn as isize,
                            if next {
                                trs(
                                    "☑ 请确认你已阅读并同意以上全部协议",
                                    "☑ I confirm that I have read and agree to all agreements above",
                                )
                            } else {
                                trs(
                                    "☐ 请确认你已阅读并同意以上全部协议",
                                    "☐ I confirm that I have read and agree to all agreements above",
                                )
                            },
                        );
                    }
                    let agree = GetDlgItem(hwnd, ID_CONSENT_AGREE as i32);
                    if !agree.is_null() {
                        EnableWindow(agree, if next { 1 } else { 0 });
                        InvalidateRect(agree, std::ptr::null(), 0);
                    }
                }
                ID_CONSENT_AGREE => {
                    if CONSENT_CHECKED.load(Ordering::SeqCst) {
                        let msg = tr(
                            "请再次确认：\r\n\r\n您已阅读并同意《用户许可协议》《隐私政策》《免责声明》和《第三方开源许可》，并自愿承担使用本软件的风险。\r\n\r\n是否同意并继续？",
                            "Please confirm again:\r\n\r\nYou have read and agree to the EULA, Privacy Policy, Disclaimer and Third-party notices, and accept the risks of using this software.\r\n\r\nAgree and continue?",
                        );
                        let title = tr("请确认你已阅读", "Please confirm you have read");
                        let msg_w = wide(&msg);
                        let title_w = wide(&title);
                        let ans = MessageBoxW(
                            hwnd,
                            msg_w.as_ptr(),
                            title_w.as_ptr(),
                            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                        );
                        if ans == IDYES {
                            consent_accept(hwnd);
                        }
                    }
                }
                ID_CONSENT_EXIT => consent_close_and_exit(hwnd),
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            consent_close_and_exit(hwnd);
            0
        }
        WM_DESTROY => {
            if CONSENT_HWND.load(Ordering::SeqCst) == hwnd as isize {
                CONSENT_HWND.store(0, Ordering::SeqCst);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consent_text_includes_all_four_legal_documents() {
        let text = consent_combined_text();
        for kind in 1..=4u8 {
            assert!(
                text.contains(legal_title(kind)),
                "missing legal title kind {}",
                kind
            );
            assert!(
                !legal_text(kind).trim().is_empty(),
                "empty legal text kind {}",
                kind
            );
        }
    }
}
