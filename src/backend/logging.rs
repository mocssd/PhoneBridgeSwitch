use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use crate::settings::current_settings;

pub(crate) const CREATE_NO_WINDOW: u32 = 0x08000000;
pub const LOG_MAX_BYTES: u64 = 2 * 1024 * 1024;

#[repr(C)]
struct WinSystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetLocalTime(st: *mut WinSystemTime);
}


fn local_time() -> WinSystemTime {
    let mut st: WinSystemTime = unsafe { std::mem::zeroed() };
    unsafe {
        GetLocalTime(&mut st);
    }
    st
}

pub fn now_hms() -> String {
    let st = local_time();
    format!("{:02}:{:02}:{:02}", st.hour, st.minute, st.second)
}

pub fn now_full() -> String {
    let st = local_time();
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        st.year, st.month, st.day, st.hour, st.minute, st.second, st.milliseconds
    )
}

pub fn now_stamp() -> String {
    let st = local_time();
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        st.year, st.month, st.day, st.hour, st.minute, st.second
    )
}

pub fn app_data_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        if !local.trim().is_empty() {
            return PathBuf::from(local).join("PhoneBridgeSwitch");
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("PhoneBridgeSwitchData")))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn logs_dir() -> PathBuf {
    app_data_dir().join("logs")
}

pub fn log_file_path() -> PathBuf {
    logs_dir().join("phone-bridge-switch.log")
}

pub fn backups_root() -> PathBuf {
    app_data_dir().join("backups")
}

fn log_archive_path(path: &Path, index: u32) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(format!(".{}", index));
    PathBuf::from(os)
}

/// Delete log archive files whose numeric suffix is beyond the configured
/// limit. `keep` counts the active log too, so archive indexes must be
/// `<= keep - 1`. Returns the removed paths.
fn prune_log_archives_in(dir: &Path, keep: u32) -> Vec<PathBuf> {
    let keep = keep.max(1);
    let max_archive = keep.saturating_sub(1);
    let active_name = log_file_path();
    let Some(base_name) = active_name.file_name().and_then(|n| n.to_str()) else {
        return Vec::new();
    };
    let prefix = format!("{}.", base_name);
    let mut removed = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return removed;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(suffix) = name.strip_prefix(&prefix) else {
            continue;
        };
        let Ok(index) = suffix.parse::<u32>() else {
            continue;
        };
        if index > max_archive && path.is_file() && fs::remove_file(&path).is_ok() {
            removed.push(path);
        }
    }
    removed.sort();
    removed
}

pub fn prune_logs_to_limit(keep: u32) -> Vec<PathBuf> {
    prune_log_archives_in(&logs_dir(), keep)
}

fn rotate_logs_if_needed(path: &Path, keep: u32) {
    let too_big = fs::metadata(path)
        .map(|m| m.len() > LOG_MAX_BYTES)
        .unwrap_or(false);
    if !too_big {
        return;
    }
    let keep = keep.max(1);
    // First drop any archives left over from a previously larger limit.
    if let Some(dir) = path.parent() {
        let _ = prune_log_archives_in(dir, keep);
    }
    if keep == 1 {
        // Only one log file is allowed: reset the active file in place.
        let _ = OpenOptions::new().write(true).truncate(true).open(path);
        return;
    }
    let max_archive = keep - 1;
    let _ = fs::remove_file(log_archive_path(path, max_archive));
    for idx in (1..max_archive).rev() {
        let src = log_archive_path(path, idx);
        if src.exists() {
            let _ = fs::rename(&src, log_archive_path(path, idx + 1));
        }
    }
    if path.exists() {
        if fs::rename(path, log_archive_path(path, 1)).is_err() {
            let _ = OpenOptions::new().write(true).truncate(true).open(path);
        }
    }
}

/// Append a line to the persistent log file. Never panics and never fails the caller.
pub fn file_log(level: &str, msg: &str) {
    static FILE_LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let lock = FILE_LOG_LOCK.get_or_init(|| Mutex::new(()));
    let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    let dir = logs_dir();
    let _ = fs::create_dir_all(&dir);
    let path = log_file_path();
    let keep = current_settings().log_keep;
    rotate_logs_if_needed(&path, keep);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "[{}] [{}] {}", now_full(), level, msg);
        let _ = f.flush();
    }
}

pub fn init_file_logging() {
    let _ = fs::create_dir_all(logs_dir());
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "(未知)".to_string());
    file_log(
        "INFO",
        &format!(
            "===== PhoneBridgeSwitch v{} 启动 | exe={} | 日志={} =====",
            env!("CARGO_PKG_VERSION"),
            exe,
            log_file_path().display()
        ),
    );
}

pub fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "(未知位置)".to_string());
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "非字符串 panic 内容".to_string()
        };
        file_log(
            "PANIC",
            &format!("程序发生未捕获 panic: {} | 位置: {}", payload, location),
        );
        default(info);
    }));
}

pub fn short(s: &str) -> String {
    let mut out: String = s.chars().take(180).collect();
    if s.chars().count() > 180 {
        out.push('…');
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_archive_prune_respects_limit() {
        let base = std::env::temp_dir().join(format!("pps-log-prune-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let name = log_file_path()
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap()
            .to_string();
        let active = base.join(&name);
        for idx in 1..=5 {
            let _ = fs::write(log_archive_path(&active, idx), b"archive");
        }
        fs::write(base.join("unrelated.log.1"), b"x").unwrap();
        let removed = prune_log_archives_in(&base, 3);
        assert_eq!(removed.len(), 3);
        assert!(log_archive_path(&active, 1).exists());
        assert!(log_archive_path(&active, 2).exists());
        assert!(!log_archive_path(&active, 3).exists());
        assert!(!log_archive_path(&active, 5).exists());
        let _ = prune_log_archives_in(&base, 1);
        assert!(!log_archive_path(&active, 1).exists());
        assert!(base.join("unrelated.log.1").exists());
        let _ = fs::remove_dir_all(&base);
    }
}
