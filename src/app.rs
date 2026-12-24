
use winapi::shared::minwindef::{HINSTANCE, UINT};
use winapi::shared::windef::{HCURSOR, HICON};
use winapi::um::winuser::{
    RegisterClassExW, WNDCLASSEXW, CS_HREDRAW, CS_VREDRAW,
};
use crate::constants::*;
use crate::controls::{combo_popup_proc, combo_proc, edit_proc, label_proc};
use crate::dialogs::consent::consent_proc;
use crate::dialogs::legal::legal_proc;
use crate::dialogs::login::login_proc;
use crate::dialogs::settings::settings_proc;
use crate::main_window::{progress_proc, wnd_proc};
use crate::msgbox::msgbox_proc;
use crate::theme::wide;
use crate::update_ui::update_proc;
use crate::widgets::{button_proc, panel_proc, progress_bar_proc};

pub(crate) unsafe fn register_window_classes(hinstance: HINSTANCE, icon: HICON, cursor: HCURSOR) {
    let main_class = wide(CLASS_NAME);
    let main_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: icon,
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: main_class.as_ptr(),
        hIconSm: icon,
    };
    RegisterClassExW(&main_wc);

    let panel_class = wide(PANEL_CLASS);
    let panel_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(panel_proc),
        cbClsExtra: 0,
        cbWndExtra: 8,
        hInstance: hinstance,
        hIcon: std::ptr::null_mut(),
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: panel_class.as_ptr(),
        hIconSm: std::ptr::null_mut(),
    };
    RegisterClassExW(&panel_wc);

    let button_class = wide(BUTTON_CLASS);
    let button_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(button_proc),
        cbClsExtra: 0,
        cbWndExtra: 32,
        hInstance: hinstance,
        hIcon: std::ptr::null_mut(),
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: button_class.as_ptr(),
        hIconSm: std::ptr::null_mut(),
    };
    RegisterClassExW(&button_wc);

    let progress_class = wide(PROGRESS_CLASS);
    let progress_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(progress_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: icon,
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: progress_class.as_ptr(),
        hIconSm: icon,
    };
    RegisterClassExW(&progress_wc);

    let bar_class = wide(BAR_CLASS);
    let bar_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(progress_bar_proc),
        cbClsExtra: 0,
        cbWndExtra: 8,
        hInstance: hinstance,
        hIcon: std::ptr::null_mut(),
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: bar_class.as_ptr(),
        hIconSm: std::ptr::null_mut(),
    };
    RegisterClassExW(&bar_wc);

    let settings_class = wide(SETTINGS_CLASS);
    let settings_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(settings_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: icon,
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: settings_class.as_ptr(),
        hIconSm: icon,
    };
    RegisterClassExW(&settings_wc);

    let legal_class = wide(LEGAL_CLASS);
    let legal_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(legal_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: icon,
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: legal_class.as_ptr(),
        hIconSm: icon,
    };
    RegisterClassExW(&legal_wc);

    let login_class = wide(LOGIN_CLASS);
    let login_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(login_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: icon,
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: login_class.as_ptr(),
        hIconSm: icon,
    };
    RegisterClassExW(&login_wc);

    let consent_class = wide(CONSENT_CLASS);
    let consent_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(consent_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: icon,
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: consent_class.as_ptr(),
        hIconSm: icon,
    };
    RegisterClassExW(&consent_wc);

    let update_class = wide(UPDATE_CLASS);
    let update_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(update_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: icon,
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: update_class.as_ptr(),
        hIconSm: icon,
    };
    RegisterClassExW(&update_wc);

    let label_class = wide(LABEL_CLASS);
    let label_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: 0,
        lpfnWndProc: Some(label_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: std::ptr::null_mut(),
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: label_class.as_ptr(),
        hIconSm: std::ptr::null_mut(),
    };
    RegisterClassExW(&label_wc);

    let edit_class = wide(EDIT_CLASS);
    let edit_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: 0,
        lpfnWndProc: Some(edit_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: std::ptr::null_mut(),
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: edit_class.as_ptr(),
        hIconSm: std::ptr::null_mut(),
    };
    RegisterClassExW(&edit_wc);

    let combo_class = wide(COMBO_CLASS);
    let combo_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: 0,
        lpfnWndProc: Some(combo_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: std::ptr::null_mut(),
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: combo_class.as_ptr(),
        hIconSm: std::ptr::null_mut(),
    };
    RegisterClassExW(&combo_wc);

    let combo_popup_class = wide(COMBO_POPUP_CLASS);
    let combo_popup_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: 0,
        lpfnWndProc: Some(combo_popup_proc),
        cbClsExtra: 0,
        cbWndExtra: 8,
        hInstance: hinstance,
        hIcon: std::ptr::null_mut(),
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: combo_popup_class.as_ptr(),
        hIconSm: std::ptr::null_mut(),
    };
    RegisterClassExW(&combo_popup_wc);

    let msgbox_class = wide(MSGBOX_CLASS);
    let msgbox_wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: 0,
        lpfnWndProc: Some(msgbox_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: icon,
        hCursor: cursor,
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: msgbox_class.as_ptr(),
        hIconSm: icon,
    };
    RegisterClassExW(&msgbox_wc);
}
