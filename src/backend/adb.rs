use std::fs;
use std::io::Read;
use std::net::TcpListener;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::settings::{clamp_port, tr};
use super::logging::{app_data_dir, short, CREATE_NO_WINDOW};

pub const ADB_BUNDLE_ID: &str = "37.0.3";
const ADB_COMMAND_TIMEOUT: Duration = Duration::from_secs(8);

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

pub fn adb_output_timeout(
    adb: &Path,
    args: &[&str],
    timeout: Duration,
) -> Result<(bool, String), String> {
    let mut cmd = ProcessCommand::new(adb);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("无法运行 adb ({}): {}", adb.display(), e))?;

    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let stdout_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = stdout_pipe.as_mut() {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });
    let stderr_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = stderr_pipe.as_mut() {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });

    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_handle.join();
                    let _ = stderr_handle.join();
                    return Err(tr(
                        &format!(
                            "运行 adb 超时（{} 秒）: {}",
                            timeout.as_secs(),
                            adb.display()
                        ),
                        &format!(
                            "adb timed out after {}s: {}",
                            timeout.as_secs(),
                            adb.display()
                        ),
                    ));
                }
                thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_handle.join();
                let _ = stderr_handle.join();
                return Err(format!("等待 adb 失败: {}", e));
            }
        }
    };

    let stdout_bytes = stdout_handle.join().unwrap_or_default();
    let stderr_bytes = stderr_handle.join().unwrap_or_default();
    let stdout = String::from_utf8_lossy(&stdout_bytes).to_string();
    let stderr = String::from_utf8_lossy(&stderr_bytes).to_string();
    let mut text = stdout.trim().to_string();
    if !stderr.trim().is_empty() {
        if !text.is_empty() {
            text.push_str(" | ");
        }
        text.push_str(stderr.trim());
    }
    Ok((status.success(), text))
}

pub fn adb_output(adb: &Path, args: &[&str]) -> Result<(bool, String), String> {
    adb_output_timeout(adb, args, ADB_COMMAND_TIMEOUT)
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

/// List online ADB serials using the same bundled adb the controller uses.
pub fn list_connected_serials() -> Result<Vec<String>, String> {
    let adb = ensure_bundled_adb()?;
    list_devices(&adb)
}

/// Prefer the remembered serial when it is online; otherwise fall back to the
/// first online device. An empty preference always selects the first device.
pub fn choose_device(devices: &[String], preferred: &str) -> Option<String> {
    let preferred = preferred.trim();
    if !preferred.is_empty() {
        if let Some(found) = devices.iter().find(|d| d.as_str() == preferred) {
            return Some(found.clone());
        }
    }
    devices.first().cloned()
}

fn tcp_spec(port: u16) -> String {
    format!("tcp:{}", clamp_port(port))
}

pub fn local_port_available(port: u16) -> bool {
    let port = clamp_port(port);
    let v4 = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(listener) => listener,
        Err(_) => return false,
    };
    let available = match TcpListener::bind(("::1", port)) {
        Ok(v6) => {
            drop(v6);
            true
        }
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => false,
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::AddrNotAvailable | std::io::ErrorKind::Unsupported
            ) =>
        {
            // No IPv6 stack on this machine: do not report a false conflict.
            true
        }
        Err(_) => false,
    };
    drop(v4);
    available
}

fn local_port_in_use_message(port: u16) -> String {
    let port = clamp_port(port);
    tr(
        &format!(
            "本地端口 {} 已被占用。请关闭占用该端口的程序，或在“设置 → 设备与转发”中更换本地端口。",
            port
        ),
        &format!(
            "Local port {} is already in use. Close the program using it, or choose another local port in Settings → Device & forwarding.",
            port
        ),
    )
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ForwardPlan {
    Conflict(String),
    RebuildOwn,
    AlreadyActive,
    Create,
}

/// Decide what to do with an existing forward table without mutating it.
/// A same-port entry owned by another device is a hard conflict; only our own
/// device's stale forward may be rebuilt.
pub(crate) fn plan_forward(
    entries: &[AdbForward],
    serial: &str,
    local_spec: &str,
    remote_spec: &str,
) -> ForwardPlan {
    let mut own_same = false;
    let mut own_other = false;
    for e in entries {
        if e.local != local_spec {
            continue;
        }
        if e.serial != serial {
            return ForwardPlan::Conflict(e.serial.clone());
        }
        if e.remote == remote_spec {
            own_same = true;
        } else {
            own_other = true;
        }
    }
    if own_same {
        ForwardPlan::AlreadyActive
    } else if own_other {
        ForwardPlan::RebuildOwn
    } else {
        ForwardPlan::Create
    }
}

/// Serials whose forwarding rule on `local_spec` should be removed.
/// `Some(serial)` keeps the operation scoped to that device; `None` is only
/// used for legacy recovery or explicit full-port cleanup.
pub(crate) fn forward_targets_to_remove(
    entries: &[AdbForward],
    serial: Option<&str>,
    local_spec: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    for e in entries.iter().filter(|e| e.local == local_spec) {
        if serial.map(|s| s == e.serial).unwrap_or(true) && !out.contains(&e.serial) {
            out.push(e.serial.clone());
        }
    }
    out
}

pub fn ensure_forward(
    adb: &Path,
    serial: &str,
    local_port: u16,
    remote_port: u16,
) -> Result<(), String> {
    let local_spec = tcp_spec(local_port);
    let remote_spec = tcp_spec(remote_port);
    let local_port = clamp_port(local_port);
    let mut own_same_forward_exists = false;

    if let Ok(entries) = list_forwards(adb) {
        match plan_forward(&entries, serial, &local_spec, &remote_spec) {
            ForwardPlan::Conflict(other) => {
                return Err(tr(
                    &format!(
                        "本地端口 {} 已被设备 {} 的 ADB 转发占用，请先手动移除该转发或改用其他端口",
                        local_port, other
                    ),
                    &format!(
                        "Local port {} is already forwarded for device {}; remove that forward or choose another port",
                        local_port, other
                    ),
                ));
            }
            ForwardPlan::RebuildOwn => {
                let _ = adb_output(adb, &["-s", serial, "forward", "--remove", &local_spec]);
            }
            ForwardPlan::AlreadyActive => {
                own_same_forward_exists = true;
            }
            ForwardPlan::Create => {}
        }
    }

    // If the port is held by an existing forward for this same device/target,
    // adb already owns it and re-running `forward` refreshes the listener.
    // Otherwise the port must be free, so a foreign program is reported clearly
    // instead of surfacing a bare adb failure.
    if !own_same_forward_exists && !local_port_available(local_port) {
        return Err(local_port_in_use_message(local_port));
    }

    let (ok, text) = adb_output(
        adb,
        &["-s", serial, "forward", &local_spec, &remote_spec],
    )?;
    if ok {
        Ok(())
    } else {
        Err(short(&text))
    }
}

pub fn remove_forward(adb: &Path, serial: Option<&str>, local_port: u16) {
    let local_spec = tcp_spec(local_port);
    // Retry a few times and verify, because the device link can be briefly
    // busy/offline right when a tunnel validation fails.
    for attempt in 0..3 {
        let serials: Vec<String> = if let Some(s) = serial {
            vec![s.to_string()]
        } else {
            list_forwards(adb)
                .map(|entries| forward_targets_to_remove(&entries, None, &local_spec))
                .unwrap_or_default()
        };
        if serials.is_empty() {
            let _ = adb_output(adb, &["forward", "--remove", &local_spec]);
        } else {
            for s in &serials {
                let _ = adb_output(adb, &["-s", s.as_str(), "forward", "--remove", &local_spec]);
            }
        }
        let still_present = list_forwards(adb)
            .map(|entries| {
                entries.iter().any(|e| {
                    e.local == local_spec
                        && serial.map(|s| e.serial == s).unwrap_or(true)
                })
            })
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

    #[test]
    fn device_selection_prefers_remembered_then_first_online() {
        let devices = vec!["R58M1".to_string(), "192.168.1.20:5555".to_string()];
        assert_eq!(
            choose_device(&devices, "192.168.1.20:5555").as_deref(),
            Some("192.168.1.20:5555")
        );
        assert_eq!(choose_device(&devices, "OFFLINE").as_deref(), Some("R58M1"));
        assert_eq!(choose_device(&devices, "").as_deref(), Some("R58M1"));
        assert_eq!(choose_device(&[], "R58M1"), None);
    }

    #[test]
    fn local_port_availability_detects_listener() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(!local_port_available(port));
        drop(listener);
    }

    #[test]
    fn ensure_forward_reports_occupied_local_port() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        // list_forwards fails on the missing path, so the occupancy pre-check
        // is exercised without touching any real ADB server/device.
        let err = ensure_forward(
            Path::new(r"Z:\definitely-missing\adb.exe"),
            "SERIAL123",
            port,
            8080,
        )
        .unwrap_err();
        assert!(err.contains("已被占用") || err.contains("already in use"), "{}", err);
        drop(listener);
    }

    #[test]
    fn ensure_forward_detects_other_device_port_conflict() {
        let other = vec![AdbForward {
            serial: "B".to_string(),
            local: "tcp:18080".to_string(),
            remote: "tcp:9000".to_string(),
        }];
        assert_eq!(
            plan_forward(&other, "A", "tcp:18080", "tcp:8080"),
            ForwardPlan::Conflict("B".to_string())
        );

        let own_old = vec![AdbForward {
            serial: "A".to_string(),
            local: "tcp:18080".to_string(),
            remote: "tcp:8080".to_string(),
        }];
        assert_eq!(
            plan_forward(&own_old, "A", "tcp:18080", "tcp:9000"),
            ForwardPlan::RebuildOwn
        );
        assert_eq!(
            plan_forward(&own_old, "A", "tcp:18080", "tcp:8080"),
            ForwardPlan::AlreadyActive
        );
        assert_eq!(
            plan_forward(&[], "A", "tcp:18080", "tcp:8080"),
            ForwardPlan::Create
        );
        // A conflict wins over our own stale entry and always maps to no removal.
        let mixed = vec![
            AdbForward {
                serial: "A".to_string(),
                local: "tcp:18080".to_string(),
                remote: "tcp:8080".to_string(),
            },
            AdbForward {
                serial: "B".to_string(),
                local: "tcp:18080".to_string(),
                remote: "tcp:9000".to_string(),
            },
        ];
        assert_eq!(
            plan_forward(&mixed, "A", "tcp:18080", "tcp:8080"),
            ForwardPlan::Conflict("B".to_string())
        );
    }

    #[test]
    fn forward_targets_do_not_touch_other_devices() {
        let entries = vec![
            AdbForward {
                serial: "A".to_string(),
                local: "tcp:18080".to_string(),
                remote: "tcp:8080".to_string(),
            },
            AdbForward {
                serial: "B".to_string(),
                local: "tcp:18080".to_string(),
                remote: "tcp:9000".to_string(),
            },
            AdbForward {
                serial: "B".to_string(),
                local: "tcp:8080".to_string(),
                remote: "tcp:8080".to_string(),
            },
        ];
        assert_eq!(
            forward_targets_to_remove(&entries, Some("A"), "tcp:18080"),
            vec!["A".to_string()]
        );
        assert_eq!(
            forward_targets_to_remove(&entries, Some("C"), "tcp:18080"),
            Vec::<String>::new()
        );
        assert_eq!(
            forward_targets_to_remove(&entries, None, "tcp:18080"),
            vec!["A".to_string(), "B".to_string()]
        );
    }
}
