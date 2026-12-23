use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};
use std::time::Duration;

use super::logging::{app_data_dir, short, CREATE_NO_WINDOW};

pub const ADB_BUNDLE_ID: &str = "37.0.3";

// Bundled Android platform-tools (adb.exe + its two DLL dependencies).
// These are extracted next to the app data on first use so the shipped exe is
// completely self-contained.
static BUNDLED_ADB_EXE: &[u8] = include_bytes!("../../vendor/adb/adb.exe");
static BUNDLED_ADB_WIN_API: &[u8] = include_bytes!("../../vendor/adb/AdbWinApi.dll");
static BUNDLED_ADB_WIN_USB: &[u8] = include_bytes!("../../vendor/adb/AdbWinUsbApi.dll");
fn write_file_if_needed(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Ok(existing) = fs::read(path) {
        if existing == bytes {
            return Ok(());
        }
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("创建目录 {} 失败: {}", parent.display(), e))?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    fs::write(&tmp, bytes).map_err(|e| format!("写入 {} 失败: {}", tmp.display(), e))?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("写入 {} 失败: {}", path.display(), e)
    })
}

pub fn ensure_bundled_adb() -> Result<PathBuf, String> {
    let dir = app_data_dir().join("adb").join(ADB_BUNDLE_ID);
    fs::create_dir_all(&dir).map_err(|e| format!("创建内置 ADB 目录失败: {}", e))?;
    write_file_if_needed(&dir.join("adb.exe"), BUNDLED_ADB_EXE)?;
    write_file_if_needed(&dir.join("AdbWinApi.dll"), BUNDLED_ADB_WIN_API)?;
    write_file_if_needed(&dir.join("AdbWinUsbApi.dll"), BUNDLED_ADB_WIN_USB)?;
    Ok(dir.join("adb.exe"))
}

pub fn adb_output(adb: &Path, args: &[&str]) -> Result<(bool, String), String> {
    let mut cmd = ProcessCommand::new(adb);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);
    let out = cmd
        .output()
        .map_err(|e| format!("无法运行 adb ({}): {}", adb.display(), e))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    let mut text = stdout.trim().to_string();
    if !stderr.trim().is_empty() {
        if !text.is_empty() {
            text.push_str(" | ");
        }
        text.push_str(stderr.trim());
    }
    Ok((out.status.success(), text))
}

pub fn list_devices(adb: &Path) -> Result<Vec<String>, String> {
    let (ok, text) = adb_output(adb, &["devices"])?;
    if !ok {
        return Err(short(&text));
    }
    let mut devices = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("List of devices") || line.starts_with('*') {
            continue;
        }
        let mut parts = line.split_whitespace();
        if let (Some(serial), Some(state)) = (parts.next(), parts.next()) {
            if state == "device" {
                devices.push(serial.to_string());
            }
        }
    }
    Ok(devices)
}

#[derive(Debug, Clone)]
pub struct AdbForward {
    pub serial: String,
    pub local: String,
    pub remote: String,
}

pub fn list_forwards(adb: &Path) -> Result<Vec<AdbForward>, String> {
    let (ok, text) = adb_output(adb, &["forward", "--list"])?;
    if !ok {
        return Err(short(&text));
    }
    let mut out = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 3 && parts[1].starts_with("tcp:") && parts[2].starts_with("tcp:") {
            out.push(AdbForward {
                serial: parts[0].to_string(),
                local: parts[1].to_string(),
                remote: parts[2].to_string(),
            });
        }
    }
    Ok(out)
}

pub fn ensure_forward(adb: &Path, serial: &str) -> Result<(), String> {
    if let Ok(entries) = list_forwards(adb) {
        for e in entries {
            if e.local == "tcp:8080" && e.serial != serial {
                let _ = adb_output(
                    adb,
                    &["-s", e.serial.as_str(), "forward", "--remove", "tcp:8080"],
                );
            }
        }
    }
    let (ok, text) = adb_output(adb, &["-s", serial, "forward", "tcp:8080", "tcp:8080"])?;
    if ok {
        Ok(())
    } else {
        Err(short(&text))
    }
}

pub fn remove_forward(adb: &Path, serial: Option<&str>) {
    // Retry a few times and verify, because the device link can be briefly
    // busy/offline right when a tunnel validation fails.
    for attempt in 0..3 {
        let serials: Vec<String> = if let Some(s) = serial {
            vec![s.to_string()]
        } else {
            list_forwards(adb)
                .map(|entries| {
                    entries
                        .into_iter()
                        .filter(|e| e.local == "tcp:8080")
                        .map(|e| e.serial)
                        .collect()
                })
                .unwrap_or_default()
        };
        if serials.is_empty() {
            let _ = adb_output(adb, &["forward", "--remove", "tcp:8080"]);
        } else {
            for s in &serials {
                let _ = adb_output(adb, &["-s", s.as_str(), "forward", "--remove", "tcp:8080"]);
            }
        }
        let still_present = list_forwards(adb)
            .map(|entries| entries.iter().any(|e| e.local == "tcp:8080"))
            .unwrap_or(false);
        if !still_present {
            return;
        }
        if attempt < 2 {
            std::thread::sleep(Duration::from_millis(180));
        }
    }
}

// ---------------------------------------------------------------------------
// Network health check: CONNECT + real TLS ServerHello validation
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_adb_assets_present() {
        assert!(BUNDLED_ADB_EXE.len() > 8_000_000);
        assert!(BUNDLED_ADB_WIN_API.len() > 50_000);
        assert!(BUNDLED_ADB_WIN_USB.len() > 50_000);
    }
}
