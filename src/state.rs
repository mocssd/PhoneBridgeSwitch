use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, AtomicU8};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Instant;

use crate::backend::{UiSnapshot, WorkerCommand};
#[derive(Clone, Copy, Default)]
pub(crate) struct Controls {
    pub(crate) panel_header: isize,
    pub(crate) panel_addr: isize,
    pub(crate) panel_status: isize,
    pub(crate) panel_log: isize,
    pub(crate) hdr_title: isize,
    pub(crate) hdr_sub: isize,
    pub(crate) header_badge: isize,
    pub(crate) addr_label: isize,
    pub(crate) addr_value: isize,
    pub(crate) addr_info: isize,
    pub(crate) btn_copy: isize,
    pub(crate) btn_enable: isize,
    pub(crate) btn_disable: isize,
    pub(crate) btn_refresh: isize,
    pub(crate) btn_settings: isize,
    pub(crate) action_hint: isize,
    pub(crate) status_title: isize,
    pub(crate) btn_logs: isize,
    pub(crate) btn_backup: isize,
    pub(crate) btn_update: isize,
    pub(crate) status_main: isize,
    pub(crate) detail: isize,
    pub(crate) backup_line: isize,
    pub(crate) log_title: isize,
    pub(crate) log_hint: isize,
    pub(crate) edit_log: isize,
    pub(crate) footer: isize,
}

pub(crate) struct ProgressHandles {
    pub(crate) hwnd: isize,
    pub(crate) title: isize,
    pub(crate) step: isize,
    pub(crate) detail: isize,
    pub(crate) bar: isize,
    pub(crate) close: isize,
}

pub(crate) struct Runtime {
    pub(crate) tx: Mutex<Sender<WorkerCommand>>,
    pub(crate) shared: Arc<Mutex<UiSnapshot>>,
    pub(crate) main_hwnd: isize,
    pub(crate) controls: Mutex<Controls>,
    pub(crate) worker: Mutex<Option<JoinHandle<()>>>,
    pub(crate) last_log_version: AtomicU64,
    pub(crate) progress_hwnd: AtomicIsize,
    pub(crate) progress: Mutex<Option<ProgressHandles>>,
    pub(crate) progress_done_at: Mutex<Option<Instant>>,
    pub(crate) close_balloon_shown: AtomicBool,
}

pub(crate) static RUNTIME: OnceLock<Runtime> = OnceLock::new();
pub(crate) static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);
pub(crate) static STATUS_KIND: AtomicU32 = AtomicU32::new(0);
pub(crate) static APP_ICON: AtomicIsize = AtomicIsize::new(0);
pub(crate) static SETTINGS_HWND: AtomicIsize = AtomicIsize::new(0);
pub(crate) static LEGAL_HWND: AtomicIsize = AtomicIsize::new(0);
pub(crate) static LEGAL_KIND: AtomicU32 = AtomicU32::new(1);
pub(crate) static LOGIN_HWND: AtomicIsize = AtomicIsize::new(0);
pub(crate) static CONSENT_HWND: AtomicIsize = AtomicIsize::new(0);
pub(crate) static CONSENT_CHECKED: AtomicBool = AtomicBool::new(false);
pub(crate) static DRAFT_LANG: AtomicU8 = AtomicU8::new(0);
pub(crate) static DRAFT_THEME: AtomicU8 = AtomicU8::new(0);
pub(crate) static DRAFT_CLEAR_PW: AtomicBool = AtomicBool::new(false);
pub(crate) static UPDATE_CHECKING: AtomicBool = AtomicBool::new(false);
pub(crate) static UPDATE_HWND: AtomicIsize = AtomicIsize::new(0);
pub(crate) static UPDATE_DOWNLOAD_URL: Mutex<String> = Mutex::new(String::new());
