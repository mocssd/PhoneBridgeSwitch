use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::settings::{clamp_port, current_settings, is_en, tr, DEFAULT_PORT};
use super::adb::{choose_device, ensure_bundled_adb, ensure_forward, list_devices, list_forwards, remove_forward};
use super::backup::{create_network_backup, latest_backup_dir};
use super::logging::{file_log, logs_dir, now_hms, short};
use super::proxy::{
    is_our_proxy_at, proxy_addr_for_port, read_proxy_state, residual_ours_port, restore_proxy_settings,
    restore_proxy_settings_legacy, set_system_proxy_ours, system_proxy_summary, ProxyBackup,
};
use super::state::{load_state, save_state, ActiveForward, LoadedState};
use super::tls::{check_proxy_tls_default, HEALTH_HOST, HEALTH_PORT};

// ---------------------------------------------------------------------------
// Shared UI state, logging buffer, worker controller
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct ProgressUi {
    pub percent: u8,
    pub title: String,
    pub step: String,
    pub detail: String,
    #[allow(dead_code)]
    pub backup_path: String,
    pub done: bool,
    pub error: bool,
}

#[derive(Clone)]
pub struct UiSnapshot {
    pub enabled: bool,
    pub busy: bool,
    pub adb_unavailable: bool,
    pub status_main: String,
    /// 0 neutral, 1 success, 2 warning, 3 error
    pub status_kind: u8,
    pub detail: String,
    pub log: String,
    pub log_version: u64,
    pub backup_path: String,
    #[allow(dead_code)]
    pub log_dir: String,
    pub progress: Option<ProgressUi>,
}

impl Default for UiSnapshot {
    fn default() -> Self {
        let local_port = current_settings().local_port;
        Self {
            enabled: false,
            busy: true,
            adb_unavailable: false,
            status_main: tr("正在检测…", "Checking…"),
            status_kind: 0,
            detail: tr(
                &format!("正在检测 ADB 设备、端口 {} 与 Windows 系统代理…", local_port),
                &format!("Checking ADB device, port {} and Windows system proxy…", local_port),
            ),
            log: String::new(),
            log_version: 0,
            backup_path: String::new(),
            log_dir: logs_dir().display().to_string(),
            progress: None,
        }
    }
}

pub enum WorkerCommand {
    Enable,
    Disable,
    Refresh,
    Shutdown,
}

pub fn push_log_level(shared: &Arc<Mutex<UiSnapshot>>, level: &str, msg: &str) {
    file_log(level, msg);
    if let Ok(mut s) = shared.lock() {
        s.log.push_str(&format!("[{}] {}\n", now_hms(), msg));
        while s.log.len() > 18000 {
            if let Some(pos) = s.log.find('\n') {
                s.log.drain(..=pos);
            } else {
                break;
            }
        }
        s.log_version = s.log_version.wrapping_add(1);
    }
}

pub struct Controller {
    shared: Arc<Mutex<UiSnapshot>>,
    adb: Option<PathBuf>,
    adb_error: Option<String>,
    enabled: bool,
    busy: bool,
    note: Option<String>,
    backup: Option<ProxyBackup>,
    active_forward: Option<ActiveForward>,
    /// Marker persisted in state.cfg for the port we last wrote to the
    /// Windows system proxy. `None` means no residual can be attributed to us.
    applied_port: Option<u16>,
    port_ok: bool,
    last_refresh: Instant,
    last_rebuild: Instant,
    last_backup: Option<PathBuf>,
}

/// Choose the crash-recovery target from persisted state.
/// - New state with an active serial: only that device's forward on its port.
/// - Legacy state without active_* keys: keep v1.4 full cleanup on 8080.
/// Choose the snapshot to persist for an `enable()` attempt.
/// - No residual proxy from us: the fresh pre-enable snapshot is the truth.
/// - Residual from us: keep the pending snapshot loaded at startup/previous
///   failure instead of overwriting it with our own proxy settings.
/// - Residual with no pending snapshot: leave `None` so restore falls back to
///   clearing our proxy (`ClearOurs`).
fn snapshot_for_enable(
    residual_port: Option<u16>,
    pending: Option<&ProxyBackup>,
    fresh: &ProxyBackup,
) -> Option<ProxyBackup> {
    if residual_port.is_some() {
        pending.cloned()
    } else {
        Some(fresh.clone())
    }
}

fn recovery_target(previous: &LoadedState) -> (Option<String>, u16) {
    match previous.active.as_ref() {
        Some(a) if !a.serial.is_empty() => (Some(a.serial.clone()), clamp_port(a.local_port)),
        Some(a) => (None, clamp_port(a.local_port)),
        None => (None, DEFAULT_PORT),
    }
}

/// True when an ADB forward error already explains a local-port conflict, so
/// no extra "close the program occupying it" hint should be appended. Covers
/// both the local listener message and the other-device forward conflict in
/// Chinese and English.
fn is_local_port_conflict_error(error: &str) -> bool {
    error.contains("占用")
        || error.contains("already in use")
        || error.contains("already forwarded")
}

fn controller_adb_state(result: Result<PathBuf, String>) -> (Option<PathBuf>, Option<String>) {
    match result {
        Ok(path) => (Some(path), None),
        Err(e) => (None, Some(e)),
    }
}

impl Controller {
    pub fn new(shared: Arc<Mutex<UiSnapshot>>) -> Self {
        let (adb, adb_error) = controller_adb_state(ensure_bundled_adb());
        if let Some(path) = &adb {
            push_log_level(
                &shared,
                "INFO",
                &tr(
                    &format!("使用内置 ADB: {}", path.display()),
                    &format!("Using bundled ADB: {}", path.display()),
                ),
            );
        } else {
            let err = adb_error.as_deref().unwrap_or("未知错误");
            push_log_level(
                &shared,
                "ERROR",
                &tr(
                    &format!(
                        "内置 ADB 解压失败: {}；不会改用外部 adb，请检查本地数据目录权限或磁盘空间。",
                        err
                    ),
                    &format!(
                        "Failed to unpack bundled ADB: {}; external adb will not be used. Check permissions or free space in the local app data directory.",
                        err
                    ),
                ),
            );
        }
        let latest = latest_backup_dir();
        if let Some(p) = &latest {
            if let Ok(mut s) = shared.lock() {
                s.backup_path = p.display().to_string();
            }
        }
        let mut c = Self {
            shared,
            adb,
            adb_error,
            enabled: false,
            busy: true,
            note: None,
            backup: None,
            active_forward: None,
            applied_port: None,
            port_ok: false,
            last_refresh: Instant::now(),
            last_rebuild: Instant::now(),
            last_backup: latest,
        };
        c.recover_previous_session();
        let adb_desc = c
            .adb
            .as_deref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| {
                format!(
                    "<unavailable: {}>",
                    c.adb_error.as_deref().unwrap_or("unknown error")
                )
            });
        file_log(
            "INFO",
            &format!(
                "控制器初始化完成: adb={}, 最新备份={}",
                adb_desc,
                c.last_backup
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "(无)".to_string())
            ),
        );
        // (file_log keeps a stable diagnostic tail regardless of UI language.)
        c
    }

    fn adb_path(&self) -> Option<&Path> {
        self.adb.as_deref()
    }

    fn remove_forward_best_effort(&self, serial: Option<&str>, local_port: u16) {
        if let Some(adb) = self.adb_path() {
            remove_forward(adb, serial, local_port);
        }
    }

    fn log(&self, msg: &str) {
        push_log_level(&self.shared, "INFO", msg);
    }

    fn log_err(&self, msg: &str) {
        push_log_level(&self.shared, "ERROR", msg);
    }

    pub fn set_busy(&mut self, busy: bool) {
        self.busy = busy;
        if let Ok(mut s) = self.shared.lock() {
            s.busy = busy;
        }
    }

    fn set_progress(&self, title: &str, step: &str, detail: &str, percent: u8, backup_path: &str) {
        if let Ok(mut s) = self.shared.lock() {
            s.progress = Some(ProgressUi {
                percent,
                title: title.to_string(),
                step: step.to_string(),
                detail: detail.to_string(),
                backup_path: backup_path.to_string(),
                done: false,
                error: false,
            });
        }
    }

    fn finish_progress(&self, title: &str, step: &str, detail: &str, backup_path: &str) {
        if let Ok(mut s) = self.shared.lock() {
            s.progress = Some(ProgressUi {
                percent: 100,
                title: title.to_string(),
                step: step.to_string(),
                detail: detail.to_string(),
                backup_path: backup_path.to_string(),
                done: true,
                error: false,
            });
        }
    }

    fn fail_progress(&mut self, error: &str) {
        self.log_err(error);
        let backup_path = self
            .last_backup
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        if let Ok(mut s) = self.shared.lock() {
            s.progress = Some(ProgressUi {
                percent: 100,
                title: tr("开启失败", "Failed to start"),
                step: tr("开启代理失败", "Could not enable the proxy"),
                detail: error.to_string(),
                backup_path,
                done: true,
                error: true,
            });
        }
        self.note = Some(tr(
            "开启失败，查看日志了解详情",
            "Failed to enable; check the log for details",
        ));
        self.set_busy(false);
        self.refresh_status();
    }

    fn recover_previous_session(&mut self) {
        let previous = load_state();
        let current_proxy = read_proxy_state().ok();

        if previous.enabled {
            self.applied_port = previous.applied_port;
            self.backup = previous.backup.clone();
            let (serial_opt, local_port) = recovery_target(&previous);
            self.log("检测到上次未正常关闭代理，正在自动恢复原系统代理…");
            // States with an explicit applied-port marker use the marker rule.
            // Legacy v1.5.0-and-earlier states keep the old heuristic once.
            let restore_result = if previous.applied_port.is_some() {
                restore_proxy_settings(previous.backup.as_ref(), previous.applied_port)
            } else {
                restore_proxy_settings_legacy(previous.backup.as_ref(), local_port)
            };
            match restore_result {
                Ok(()) => {
                    self.log("已自动恢复原 Windows 系统代理设置。");
                    self.applied_port = None;
                    self.backup = None;
                    let _ = save_state(false, None, None, None);
                }
                Err(e) => {
                    self.log_err(&format!("自动恢复系统代理失败: {}", e));
                    // Preserve the original snapshot, active target and marker so the
                    // next launch (or manual disable) can retry instead of only
                    // clearing the system proxy to direct.
                    let _ = save_state(
                        false,
                        self.backup.as_ref(),
                        previous.active.as_ref(),
                        self.applied_port,
                    );
                }
            }
            self.remove_forward_best_effort(serial_opt.as_deref(), local_port);
            return;
        }

        if let Some(port) = previous.applied_port {
            // The marker is only meaningful while Windows still points at the
            // exact proxy address we wrote. If the user changed the system
            // proxy away (for example back to direct), drop the stale marker
            // now so a future proxy on the same port is never mistaken for our
            // residual.
            let still_ours = current_proxy
                .as_ref()
                .map(|cur| residual_ours_port(cur, Some(port)).is_some())
                .unwrap_or(true);
            if !still_ours {
                self.log(&tr(
                    &format!(
                        "检测到过期的系统代理恢复标记（端口 {}），当前系统代理已不指向本程序，已清理该标记。",
                        port
                    ),
                    &format!(
                        "Found a stale system-proxy recovery marker (port {}); Windows no longer points at this app, so the marker was cleared.",
                        port
                    ),
                ));
                self.applied_port = None;
                self.backup = None;
                let _ = save_state(false, None, None, None);
                return;
            }
            self.applied_port = Some(port);
            self.backup = previous.backup.clone();
            self.log(&tr(
                &format!(
                    "检测到上次未完成恢复的系统代理残留（端口 {}），正在重试恢复…",
                    port
                ),
                &format!(
                    "Found a pending system-proxy residual from a previous failed restore (port {}); retrying restoration…",
                    port
                ),
            ));
            match restore_proxy_settings(self.backup.as_ref(), Some(port)) {
                Ok(()) => {
                    self.log("已恢复原 Windows 系统代理设置。");
                    self.applied_port = None;
                    self.backup = None;
                    let _ = save_state(false, None, None, None);
                }
                Err(e) => {
                    self.log_err(&format!("重试恢复系统代理失败: {}", e));
                    let _ = save_state(
                        false,
                        self.backup.as_ref(),
                        previous.active.as_ref(),
                        Some(port),
                    );
                }
            }
            return;
        }

        // Legacy snapshot preserved after a failed legacy restore (no marker).
        if let Some(backup) = previous.backup.as_ref() {
            let (serial_opt, local_port) = recovery_target(&previous);
            let still_ours = current_proxy
                .as_ref()
                .map(|cur| is_our_proxy_at(cur, local_port))
                .unwrap_or(true);
            if !still_ours {
                self.log(&tr(
                    "检测到过期的系统代理快照，当前系统代理已不指向本程序，已丢弃该快照。",
                    "Found a stale system-proxy snapshot; Windows no longer points at this app, so the snapshot was discarded.",
                ));
                let _ = save_state(false, None, None, None);
                return;
            }
            self.backup = Some(backup.clone());
            self.log(&tr(
                "检测到上次未完成恢复的系统代理快照，正在重试旧版恢复…",
                "Found a pending system-proxy snapshot from a failed legacy restore; retrying recovery…",
            ));
            match restore_proxy_settings_legacy(previous.backup.as_ref(), local_port) {
                Ok(()) => {
                    self.log("已恢复原 Windows 系统代理设置。");
                    self.backup = None;
                    let _ = save_state(false, None, None, None);
                }
                Err(e) => {
                    self.log_err(&format!("重试恢复系统代理失败: {}", e));
                    // Promote the confirmed local port to an explicit marker: the next
                    // launch and same-session "disable & restore" can both match
                    // the residual on this exact port instead of falling back
                    // to legacy 8080. Keep the original snapshot and active
                    // target alongside it.
                    let active_retry = ActiveForward {
                        serial: serial_opt.clone().unwrap_or_default(),
                        local_port,
                        remote_port: local_port,
                    };
                    self.applied_port = Some(local_port);
                    let _ = save_state(
                        false,
                        self.backup.as_ref(),
                        Some(&active_retry),
                        Some(local_port),
                    );
                }
            }
            self.remove_forward_best_effort(serial_opt.as_deref(), local_port);
        }
    }

    /// While disabled, clear an applied-port marker once Windows no longer
    /// points at it (e.g. the user switched back to direct or another proxy).
    fn reconcile_pending_marker(&mut self) {
        let Some(port) = self.applied_port else {
            return;
        };
        let Ok(current) = read_proxy_state() else {
            // Registry unreadable: keep the marker and snapshot for retry.
            return;
        };
        if residual_ours_port(&current, Some(port)).is_some() {
            return;
        }
        self.log(&tr(
            &format!(
                "检测到系统代理已不再指向本程序（端口 {}），已清除过期的恢复标记。",
                port
            ),
            &format!(
                "Windows no longer points at this app's proxy (port {}); cleared the stale recovery marker.",
                port
            ),
        ));
        self.applied_port = None;
        self.backup = None;
        let _ = save_state(false, None, None, None);
    }

    pub fn enable(&mut self) {
        if self.enabled {
            self.log(&tr("代理已经处于开启状态。", "The proxy is already enabled."));
            self.refresh_status();
            return;
        }
        self.set_busy(true);
        self.note = None;
        self.log(&tr("开始开启代理流程…", "Starting the proxy enable flow…"));
        let Some(adb) = self.adb.clone() else {
            let reason = self.adb_error.clone().unwrap_or_else(|| "未知错误".to_string());
            self.fail_progress(&tr(
                &format!("内置 ADB 不可用，无法开启代理: {}", reason),
                &format!("Bundled ADB is unavailable; cannot enable the proxy: {}", reason),
            ));
            return;
        };
        let cfg = current_settings();
        let local_port = cfg.local_port;
        let remote_port = cfg.remote_port;
        let local_addr = proxy_addr_for_port(local_port);
        let remote_addr = format!("127.0.0.1:{}", remote_port);

        // Stage 1: full network backup.
        self.set_progress(
            &tr("正在开启代理", "Starting proxy"),
            &tr("正在备份当前网络设置…", "Backing up current network settings…"),
            &tr(
                "正在备份 Windows 系统代理、hosts、DNS/路由等网络配置，并生成应急恢复脚本…",
                "Backing up Windows proxy, hosts, DNS/route settings and generating emergency restore scripts…",
            ),
            5,
            "",
        );
        let backup_info = match create_network_backup() {
            Ok(info) => info,
            Err(e) => {
                self.fail_progress(&format!(
                    "{}: {}",
                    tr(
                        "备份当前网络设置失败，已中止开启",
                        "Failed to back up current network settings; aborted"
                    ),
                    e
                ));
                return;
            }
        };
        for w in &backup_info.warnings {
            self.log(&format!("{}: {}", tr("备份提醒", "Backup warning"), w));
        }
        for old in &backup_info.pruned {
            self.log(&format!(
                "{}: {}",
                tr(
                    "备份数量超过上限，已删除最旧备份",
                    "Backup limit exceeded; removed oldest backup"
                ),
                old
            ));
        }
        let backup_dir = backup_info.dir.display().to_string();
        self.last_backup = Some(backup_info.dir.clone());
        if let Ok(mut s) = self.shared.lock() {
            s.backup_path = backup_dir.clone();
        }
        self.log(&format!(
            "{}{}",
            tr("已备份当前网络设置到: ", "Backed up current network settings to: "),
            backup_dir
        ));
        self.log(&format!(
            "{}ProxyEnable={}{}ProxyServer={}{}hosts {}",
            tr("备份的原始系统代理: ", "Original system proxy backed up: "),
            backup_info
                .proxy
                .proxy_enable
                .map(|v| v.to_string())
                .unwrap_or_else(|| tr("<未设置>", "<unset>")),
            tr("，", "; "),
            backup_info
                .proxy
                .proxy_server
                .as_deref()
                .map(|s| s.to_string())
                .unwrap_or_else(|| tr("<未设置>", "<unset>")),
            tr("；", "; "),
            if backup_info.hosts_backed_up {
                tr("已备份", "backed up")
            } else {
                tr("未备份", "not backed up")
            }
        ));
        self.log(&tr(
            "备份包含: 系统代理注册表、hosts、DNS/路由/WinHTTP 快照，以及 restore.cmd / restore.ps1 应急恢复脚本。",
            "Backup includes: system proxy registry, hosts, DNS/route/WinHTTP snapshots, and restore.cmd / restore.ps1 emergency scripts.",
        ));
        let residual_port = residual_ours_port(&backup_info.proxy, self.applied_port);
        if let Some(port) = residual_port {
            let residual_addr = proxy_addr_for_port(port);
            self.log(&tr(
                &format!(
                    "检测到系统代理 {} 是上次未清理的本程序残留，本次不会把它当作你的原始代理备份。",
                    residual_addr
                ),
                &format!(
                    "The current system proxy {} is an unrecovered residual from this app; it will not be saved as your original proxy snapshot.",
                    residual_addr
                ),
            ));
        }

        // Stage 2: enable proxy.
        let backup_detail = if is_en() {
            format!("Backup location: {}\nDetecting ADB devices…", backup_dir)
        } else {
            format!("备份位置：{}\n正在检测 ADB 设备…", backup_dir)
        };
        self.set_progress(
            &tr("正在开启代理", "Starting proxy"),
            &tr("正在开启代理…", "Enabling proxy…"),
            &backup_detail,
            28,
            &backup_dir,
        );

        let devices = match list_devices(&adb) {
            Ok(v) => v,
            Err(e) => {
                self.fail_progress(&format!(
                    "{}{}",
                    tr(
                        "运行 ADB 失败: ",
                        "Failed to run ADB: "
                    ),
                    if is_en() {
                        format!("{}. Make sure USB debugging is enabled and this PC is authorized.", e)
                    } else {
                        format!("{}。请确认 USB 调试已开启并已授权本机。", e)
                    }
                ));
                return;
            }
        };
        if devices.is_empty() {
            self.fail_progress(&tr(
                "未检测到已授权的 ADB 设备。请检查：USB 数据线已连接、手机已开启 USB 调试、电脑已允许调试授权。",
                "No authorized ADB device found. Check the USB cable, enable USB debugging on the phone, and allow this PC in the authorization prompt.",
            ));
            return;
        }
        let serial = match choose_device(&devices, &cfg.adb_serial) {
            Some(s) => s,
            None => {
                self.fail_progress(&tr(
                    "未检测到已授权的 ADB 设备。请检查：USB 数据线已连接、手机已开启 USB 调试、电脑已允许调试授权。",
                    "No authorized ADB device found. Check the USB cable, enable USB debugging on the phone, and allow this PC in the authorization prompt.",
                ));
                return;
            }
        };
        if !cfg.adb_serial.is_empty() {
            if serial == cfg.adb_serial {
                self.log(&tr(
                    &format!(
                        "使用已记住的 ADB 设备: {}（在线设备 {} 台）",
                        serial,
                        devices.len()
                    ),
                    &format!(
                        "Using remembered ADB device: {} ({} online)",
                        serial,
                        devices.len()
                    ),
                ));
            } else {
                self.log(&tr(
                    &format!(
                        "已记住的 ADB 设备 {} 当前离线，回退到 {}（在线设备 {} 台）",
                        cfg.adb_serial,
                        serial,
                        devices.len()
                    ),
                    &format!(
                        "Remembered ADB device {} is offline; falling back to {} ({} online)",
                        cfg.adb_serial,
                        serial,
                        devices.len()
                    ),
                ));
            }
        } else {
            self.log(&format!(
                "{}: {}（{} {}）",
                tr("检测到 ADB 设备", "ADB device detected"),
                serial,
                devices.len(),
                tr("台在线", "online")
            ));
        }

        if let Err(e) = ensure_forward(&adb, &serial, local_port, remote_port) {
            let detail = if is_local_port_conflict_error(&e) {
                e
            } else if is_en() {
                format!(
                    "{}. If local port {} is in use, close the program that occupies it or choose another local port in Settings.",
                    e, local_port
                )
            } else {
                format!(
                    "{}。如果本地端口 {} 被其他程序占用，请关闭占用程序或在“设置 → 设备与转发”中更换本地端口。",
                    e, local_port
                )
            };
            self.fail_progress(&format!(
                "{}{}",
                tr("建立 ADB 转发失败: ", "Failed to create ADB port forward: "),
                detail
            ));
            return;
        }
        self.log(&tr(
            &format!(
                "ADB 转发已建立: {} -> 手机 {}（设备 {}）",
                local_addr, remote_addr, serial
            ),
            &format!(
                "ADB forward created: {} -> phone {} (device {})",
                local_addr, remote_addr, serial
            ),
        ));

        let tls_detail = if is_en() {
            format!(
                "Backup location: {}\nVerifying upstream TLS link ({}:{})…",
                backup_dir, HEALTH_HOST, HEALTH_PORT
            )
        } else {
            format!(
                "备份位置：{}\n正在验证上游 TLS 链路（{}:{}）…",
                backup_dir, HEALTH_HOST, HEALTH_PORT
            )
        };
        self.set_progress(
            &tr("正在开启代理", "Starting proxy"),
            &tr("正在开启代理…", "Enabling proxy…"),
            &tls_detail,
            58,
            &backup_dir,
        );
        if let Err(e) = check_proxy_tls_default(HEALTH_HOST, HEALTH_PORT, local_port) {
            self.log_err(&format!("{}: {}", tr("代理链路验证失败", "Proxy link check failed"), e));
            self.log(&tr(
                "请检查手机 Every Proxy 的 HTTP Proxy 开关与端口，以及手机和电脑的网络连通性（连接同一 Wi-Fi 时无需开启 USB 共享网络）；未通过验证时不会修改 Windows 系统代理。",
                "Check Every Proxy's HTTP Proxy switch and port, and that the phone and PC can reach each other (same Wi-Fi does not require USB tethering). Windows proxy settings are not modified unless verification passes.",
            ));
            let _ = remove_forward(&adb, Some(&serial), local_port);
            self.fail_progress(&format!(
                "{}{}",
                tr("上游代理不可用：", "Upstream proxy unavailable: "),
                if is_en() {
                    format!("{}. Make sure Every Proxy is listening on phone port {} and the phone and PC can reach each other (same Wi-Fi needs no USB tethering; Windows proxy was not modified).", e, remote_port)
                } else {
                    format!("{}。请确认手机 Every Proxy 监听端口 {}，且手机与电脑网络互通（同一 Wi-Fi 无需 USB 共享网络；系统代理未被修改）。", e, remote_port)
                }
            ));
            return;
        }
        self.log(&format!(
            "{}: {} -> {}:{}",
            tr("代理链路 TLS 验证通过", "Proxy link TLS check passed"),
            local_addr,
            HEALTH_HOST,
            HEALTH_PORT
        ));

        // If the current proxy was our own unrecovered residual, keep any
        // original snapshot still pending from startup/previous failures;
        // never overwrite it with the unrecovered residual snapshot.
        self.backup = snapshot_for_enable(
            residual_port,
            self.backup.as_ref(),
            &backup_info.proxy,
        );
        let active = ActiveForward {
            serial: serial.clone(),
            local_port,
            remote_port,
        };
        // Persist the backup and active forward BEFORE touching the registry so
        // a crash can always be recovered with the exact serial and ports.
        if let Err(e) = save_state(true, self.backup.as_ref(), Some(&active), Some(local_port)) {
            self.backup = None;
            let _ = remove_forward(&adb, Some(&serial), local_port);
            self.fail_progress(&format!(
                "{}{}",
                tr(
                    "保存状态文件失败，已中止开启以避免无法自动恢复: ",
                    "Failed to save state file; aborted to avoid an unrecoverable state: "
                ),
                e
            ));
            return;
        }

        let write_detail = if is_en() {
            format!("Backup location: {}\nWriting Windows system proxy…", backup_dir)
        } else {
            format!("备份位置：{}\n正在写入 Windows 系统代理…", backup_dir)
        };
        self.set_progress(
            &tr("正在开启代理", "Starting proxy"),
            &tr("正在开启代理…", "Enabling proxy…"),
            &write_detail,
            84,
            &backup_dir,
        );
        if let Err(e) = set_system_proxy_ours(local_port) {
            self.applied_port = Some(local_port);
            match restore_proxy_settings(self.backup.as_ref(), Some(local_port)) {
                Ok(()) => {
                    self.applied_port = None;
                    self.backup = None;
                }
                Err(restore_err) => {
                    self.log_err(&format!(
                        "{}{}",
                        tr("恢复系统代理失败: ", "Failed to restore system proxy: "),
                        restore_err
                    ));
                    // Keep both marker and original snapshot for retry.
                }
            }
            let _ = save_state(
                false,
                self.backup.as_ref(),
                Some(&active),
                self.applied_port,
            );
            let _ = remove_forward(&adb, Some(&serial), local_port);
            self.fail_progress(&format!(
                "{}{}",
                tr("设置 Windows 系统代理失败: ", "Failed to set Windows system proxy: "),
                e
            ));
            return;
        }
        self.enabled = true;
        self.applied_port = Some(local_port);
        self.active_forward = Some(active);
        self.port_ok = true;
        self.last_refresh = Instant::now();
        self.last_rebuild = Instant::now();
        self.log(&tr(
            &format!(
                "已开启代理并将 Windows 系统代理设为 {}（转发到手机 {}，设备 {}）。",
                local_addr, remote_addr, serial
            ),
            &format!(
                "Proxy enabled and Windows system proxy set to {} (forwarding to phone {}, device {}).",
                local_addr, remote_addr, serial
            ),
        ));
        self.log(&tr(
            &format!(
                "其他软件手动设置 HTTP 代理时：IP 地址 127.0.0.1，端口 {}，用户名和密码留空。",
                local_port
            ),
            &format!(
                "When configuring HTTP proxy manually in other apps: IP 127.0.0.1, port {}, username and password blank.",
                local_port
            ),
        ));
        let done_detail = if is_en() {
            format!(
                "Proxy TLS check passed; Windows system proxy set to {}\nBackup location: {}\nFor emergency recovery, run restore.cmd in the backup folder.",
                local_addr, backup_dir
            )
        } else {
            format!(
                "代理链路 TLS 验证通过；系统代理已设为 {}\n备份位置：{}\n如需应急恢复，可运行备份目录中的 restore.cmd。",
                local_addr, backup_dir
            )
        };
        self.finish_progress(
            &tr("代理已开启", "Proxy enabled"),
            &tr("代理已开启", "Proxy enabled"),
            &done_detail,
            &backup_dir,
        );
        self.set_busy(false);
        self.refresh_status();
    }

    pub fn disable(&mut self, user_initiated: bool) {
        self.set_busy(true);
        if self.enabled {
            let active = self.active_forward.clone();
            let local_port = active
                .as_ref()
                .map(|a| a.local_port)
                .unwrap_or_else(|| current_settings().local_port);
            let serial = active.as_ref().map(|a| a.serial.as_str());
            let marker = self.applied_port.or(Some(local_port));
            match restore_proxy_settings(self.backup.as_ref(), marker) {
                Ok(()) => {
                    self.log(&tr(
                        "已关闭代理并恢复原 Windows 系统代理设置。",
                        "Proxy disabled and original Windows system proxy settings restored.",
                    ));
                    self.applied_port = None;
                    self.backup = None;
                }
                Err(e) => {
                    self.applied_port = marker;
                    self.log_err(&format!(
                        "{}{}",
                        tr("恢复系统代理时出错: ", "Error restoring system proxy: "),
                        e
                    ));
                    // Keep the original snapshot and marker so a later launch
                    // can retry the exact restoration.
                }
            }
            self.remove_forward_best_effort(serial, local_port);
            self.enabled = false;
            self.active_forward = None;
            self.port_ok = false;
            let _ = save_state(false, self.backup.as_ref(), None, self.applied_port);
            self.log(&tr(
                &format!("ADB 转发 tcp:{} 已移除。", local_port),
                &format!("ADB forward tcp:{} removed.", local_port),
            ));
        } else if user_initiated {
            let current = read_proxy_state().unwrap_or_default();
            if let Some(residual_port) = residual_ours_port(&current, self.applied_port) {
                let residual_addr = proxy_addr_for_port(residual_port);
                match restore_proxy_settings(self.backup.as_ref(), self.applied_port) {
                    Ok(()) => {
                        self.log(&tr(
                            &format!(
                                "检测到残留的系统代理 {}，已关闭并恢复原系统代理设置。",
                                residual_addr
                            ),
                            &format!(
                                "Residual system proxy {} detected; disabled and original system proxy restored.",
                                residual_addr
                            ),
                        ));
                        self.applied_port = None;
                        self.backup = None;
                        let _ = save_state(false, None, None, None);
                    }
                    Err(e) => self.log_err(&format!(
                        "{}{}",
                        tr("关闭残留系统代理失败: ", "Failed to clear residual system proxy: "),
                        e
                    )),
                }
                // Only clean forwards on the confirmed residual port; never touch
                // forwards just because the app was launched and closed.
                self.remove_forward_best_effort(None, residual_port);
            } else {
                self.reconcile_pending_marker();
                self.log(&tr(
                    "当前未由本软件开启代理，无需恢复系统代理。",
                    "The proxy was not enabled by this app; no system proxy restore needed.",
                ));
            }
        }
        self.note = None;
        self.set_busy(false);
        self.refresh_status();
    }

    fn watchdog(&mut self) {
        if !self.enabled {
            return;
        }
        // Respect manual changes: if the user turns off or edits the system proxy
        // outside this app, stop managing it instead of fighting the user.
        // After enabling, only ADB/environment checks run in refresh_status();
        // no TLS probe and no automatic disable based on upstream health.
        if let Ok(current) = read_proxy_state() {
            let local_port = self
                .active_forward
                .as_ref()
                .map(|a| a.local_port)
                .unwrap_or_else(|| current_settings().local_port);
            let marker = self.applied_port.or(Some(local_port));
            let ours = residual_ours_port(&current, marker).is_some();
            if !ours {
                self.log(&tr(
                    "检测到 Windows 系统代理已被外部手动关闭或修改，停止自动监控（不会覆盖你的手动设置）。",
                    "Windows system proxy was changed manually; stopped monitoring and left your manual settings untouched.",
                ));
                let serial = self
                    .active_forward
                    .as_ref()
                    .map(|a| a.serial.clone());
                self.remove_forward_best_effort(serial.as_deref(), local_port);
                self.enabled = false;
                self.backup = None;
                self.active_forward = None;
                self.port_ok = false;
                self.applied_port = None;
                let _ = save_state(false, None, None, None);
            }
        }
    }

    pub fn refresh_status(&mut self) {
        if !self.enabled && !self.busy {
            self.reconcile_pending_marker();
        }
        let adb_err = self
            .adb_error
            .clone()
            .unwrap_or_else(|| tr("内置 ADB 不可用", "Bundled ADB unavailable"));
        let cfg = current_settings();
        let (local_port, remote_port) = self
            .active_forward
            .as_ref()
            .map(|a| (a.local_port, a.remote_port))
            .unwrap_or((cfg.local_port, cfg.remote_port));
        let local_addr = proxy_addr_for_port(local_port);
        let remote_addr = format!("127.0.0.1:{}", remote_port);
        let local_spec = format!("tcp:{}", local_port);
        let remote_spec = format!("tcp:{}", remote_port);

        let devices_res = match self.adb_path() {
            Some(adb) => list_devices(adb),
            None => Err(adb_err.clone()),
        };
        let (device_text, selected_serial) = match &devices_res {
            Ok(v) if !v.is_empty() => {
                if let Some(active) = self.active_forward.as_ref() {
                    let online = v.iter().any(|d| d == &active.serial);
                    if online {
                        let text = if v.len() > 1 {
                            tr(
                                &format!("已连接 {} 台 · 当前 {}", v.len(), active.serial),
                                &format!("{} connected · using {}", v.len(), active.serial),
                            )
                        } else {
                            format!("{}{}", tr("已连接 ", "Connected "), active.serial)
                        };
                        (text, Some(active.serial.clone()))
                    } else {
                        (
                            tr(
                                &format!(
                                    "当前设备 {} 已离线（在线 {} 台）",
                                    active.serial,
                                    v.len()
                                ),
                                &format!(
                                    "Active device {} offline ({} online)",
                                    active.serial,
                                    v.len()
                                ),
                            ),
                            Some(active.serial.clone()),
                        )
                    }
                } else {
                    let chosen = choose_device(v, &cfg.adb_serial);
                    let text = match &chosen {
                        Some(sel)
                            if !cfg.adb_serial.is_empty() && cfg.adb_serial != *sel =>
                        {
                            tr(
                                &format!(
                                    "已记住 {}（离线）· 回退 {}",
                                    cfg.adb_serial, sel
                                ),
                                &format!(
                                    "Remembered {} (offline) · fallback {}",
                                    cfg.adb_serial, sel
                                ),
                            )
                        }
                        Some(sel) if v.len() > 1 => tr(
                            &format!("已连接 {} 台 · 当前 {}", v.len(), sel),
                            &format!("{} connected · using {}", v.len(), sel),
                        ),
                        Some(sel) => format!("{}{}", tr("已连接 ", "Connected "), sel),
                        None => tr(
                            "未检测到设备（请检查 USB 调试）",
                            "No device found (check USB debugging)",
                        ),
                    };
                    (text, chosen)
                }
            }
            Ok(_) => {
                if let Some(active) = self.active_forward.as_ref() {
                    (
                        tr(
                            &format!("当前设备 {} 已离线", active.serial),
                            &format!("Active device {} offline", active.serial),
                        ),
                        Some(active.serial.clone()),
                    )
                } else {
                    (
                        tr(
                            "未检测到设备（请检查 USB 调试）",
                            "No device found (check USB debugging)",
                        ),
                        None,
                    )
                }
            }
            Err(e) => (
                format!("{}{}", tr("ADB 异常: ", "ADB error: "), short(e)),
                self.active_forward
                    .as_ref()
                    .map(|a| a.serial.clone()),
            ),
        };

        let forwards_res = match self.adb_path() {
            Some(adb) => list_forwards(adb),
            None => Err(adb_err.clone()),
        };
        let (forward_text, mut forwarding_to_our_port) = match forwards_res {
            Ok(entries) => {
                let ours = entries.iter().find(|e| {
                    e.local == local_spec
                        && e.remote == remote_spec
                        && selected_serial
                            .as_deref()
                            .map(|s| e.serial == s)
                            .unwrap_or(true)
                });
                match ours {
                    Some(e) => (
                        format!("{}{}{}", tr("已建立（", "Active ("), e.serial, "）"),
                        true,
                    ),
                    None => (tr("未建立", "Not active"), false),
                }
            }
            Err(e) => (
                format!("{}{}", tr("查询失败: ", "Query failed: "), short(&e)),
                false,
            ),
        };

        // Before enabling: only ADB device/forward status is refreshed (every 3s).
        // After enabling: additionally probe the local forwarded port and try to
        // rebuild ADB forward if needed. No upstream TLS probe is performed.
        let mut port_ok = if self.enabled {
            tcp_port_ok(local_port)
        } else {
            false
        };
        self.port_ok = port_ok;
        if self.enabled
            && (!port_ok || !forwarding_to_our_port)
            && self.last_rebuild.elapsed() >= Duration::from_secs(3)
        {
            self.last_rebuild = Instant::now();
            self.log(&tr(
                "检测到本地转发环境异常，尝试自动重建 ADB 转发…",
                "Local forwarding environment issue detected; trying to rebuild ADB forward…",
            ));
            if let (Some(active), Some(adb)) = (self.active_forward.clone(), self.adb.clone()) {
                match ensure_forward(
                    &adb,
                    &active.serial,
                    active.local_port,
                    active.remote_port,
                ) {
                    Ok(()) => {
                        self.log(&tr(
                            &format!(
                                "已自动重建 ADB 转发（{}，{} → {}）。",
                                active.serial, local_addr, remote_addr
                            ),
                            &format!(
                                "ADB forward rebuilt ({}; {} → {}).",
                                active.serial, local_addr, remote_addr
                            ),
                        ));
                        port_ok = tcp_port_ok(local_port);
                        self.port_ok = port_ok;
                        forwarding_to_our_port = list_forwards(&adb)
                            .map(|entries| {
                                entries.iter().any(|e| {
                                    e.serial == active.serial
                                        && e.local == local_spec
                                        && e.remote == remote_spec
                                })
                            })
                            .unwrap_or(forwarding_to_our_port);
                    }
                    Err(e) => self.log_err(&format!(
                        "{}{}",
                        tr("自动重建 ADB 转发失败: ", "Failed to rebuild ADB forward: "),
                        e
                    )),
                }
            } else {
                self.log(&tr(
                    "ADB 转发配置缺失或内置 ADB 不可用，无法自动重建转发。",
                    "Forwarding configuration is missing or bundled ADB is unavailable; cannot rebuild forward automatically.",
                ));
            }
        }

        let sys_text = system_proxy_summary();
        let (status_main, status_kind) = if self.enabled {
            if port_ok && forwarding_to_our_port {
                (
                    format!(
                        "{}（{} → {}）",
                        tr("● 已开启 · 转发环境正常", "● Enabled · forwarding environment OK"),
                        local_addr, remote_addr
                    ),
                    1u8,
                )
            } else {
                (
                    tr(
                        "● 已开启 · 本地转发异常，正在尝试自动重建…",
                        "● Enabled · local forward issue, rebuilding automatically…",
                    ),
                    2u8,
                )
            }
        } else if self.adb.is_none() {
            (
                format!(
                    "● {}：{}",
                    tr("内置 ADB 不可用", "Bundled ADB unavailable"),
                    short(&adb_err)
                ),
                3u8,
            )
        } else if let Some(note) = &self.note {
            (format!("● {}", note), 2u8)
        } else if let Ok(cur) = read_proxy_state() {
            if let Some(residual_port) = residual_ours_port(&cur, self.applied_port) {
                let residual_addr = proxy_addr_for_port(residual_port);
                (
                    tr(
                        &format!(
                            "● 未开启（检测到残留系统代理 {}，请点“关闭代理并恢复”）",
                            residual_addr
                        ),
                        &format!(
                            "● Off (residual system proxy {} found; click “Disable & restore”)",
                            residual_addr
                        ),
                    ),
                    2u8,
                )
            } else {
                (
                    format!(
                        "{} {}",
                        tr("● 未开启 · Windows 系统代理:", "● Off · Windows system proxy:"),
                        sys_text
                    ),
                    0u8,
                )
            }
        } else {
            (tr("● 未开启", "● Off"), 0u8)
        };

        let detail = if is_en() {
            if self.enabled {
                format!(
                    "ADB: {}    Forward: {}    Local port {}: {}\nSystem proxy: {}",
                    device_text,
                    forward_text,
                    local_addr,
                    if port_ok { "reachable" } else { "unreachable" },
                    sys_text
                )
            } else {
                format!(
                    "ADB: {}    Forward: {}    System proxy: {}",
                    device_text, forward_text, sys_text
                )
            }
        } else if self.enabled {
            format!(
                "ADB：{}    转发：{}    本地端口 {}：{}\n系统代理：{}",
                device_text,
                forward_text,
                local_addr,
                if port_ok { "可连接" } else { "不可连接" },
                sys_text
            )
        } else {
            format!(
                "ADB：{}    转发：{}    系统代理：{}",
                device_text, forward_text, sys_text
            )
        };
        let backup_path = self
            .last_backup
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();

        if let Ok(mut s) = self.shared.lock() {
            s.enabled = self.enabled;
            s.busy = self.busy;
            s.adb_unavailable = self.adb.is_none();
            s.status_main = status_main;
            s.status_kind = status_kind;
            s.detail = detail;
            s.backup_path = backup_path;
        }
    }
    pub fn tick(&mut self) {
        if self.busy {
            return;
        }
        if self.enabled {
            self.watchdog();
        }
        if self.last_refresh.elapsed() >= Duration::from_secs(3) {
            self.last_refresh = Instant::now();
            self.refresh_status();
        }
    }

    pub fn shutdown(&mut self) {
        if self.enabled {
            self.disable(false);
        } else {
            self.reconcile_pending_marker();
            let _ = save_state(false, self.backup.as_ref(), None, self.applied_port);
        }
        self.log("应用退出，后台监控已停止。");
    }
}

pub fn tcp_port_ok(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], clamp_port(port)));
    TcpStream::connect_timeout(&addr, Duration::from_millis(450)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn bundled_adb_failure_has_no_external_fallback() {
        let (path, error) = controller_adb_state(Err("解压失败".to_string()));
        assert!(path.is_none());
        assert_eq!(error.as_deref(), Some("解压失败"));
        let ok = controller_adb_state(Ok(PathBuf::from("C:\\appdata\\adb.exe")));
        assert_eq!(ok.0, Some(PathBuf::from("C:\\appdata\\adb.exe")));
        assert!(ok.1.is_none());
    }

    #[test]
    fn local_port_conflict_errors_cover_both_languages() {
        assert!(is_local_port_conflict_error(
            "本地端口 18080 已被占用。请关闭占用该端口的程序，或在“设置 → 设备与转发”中更换本地端口。"
        ));
        assert!(is_local_port_conflict_error(
            "本地端口 18080 已被设备 SERIAL 的 ADB 转发占用，请先手动移除该转发或改用其他端口"
        ));
        assert!(is_local_port_conflict_error(
            "Local port 18080 is already in use. Close the program using it, or choose another local port in Settings → Device & forwarding."
        ));
        assert!(is_local_port_conflict_error(
            "Local port 18080 is already forwarded for device SERIAL; remove that forward or choose another port"
        ));
        assert!(!is_local_port_conflict_error("error: device offline"));
    }

    #[test]
    fn tcp_probe_uses_configured_port() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(tcp_port_ok(port));
        drop(listener);
    }

    #[test]
    fn recovery_target_prefers_active_serial_and_legacy_default() {
        let tagged = LoadedState {
            enabled: true,
            backup: None,
            active: Some(ActiveForward {
                serial: "RK1".to_string(),
                local_port: 18080,
                remote_port: 9000,
            }),
            applied_port: Some(18080),
        };
        assert_eq!(
            recovery_target(&tagged),
            (Some("RK1".to_string()), 18080)
        );

        let no_serial = LoadedState {
            active: Some(ActiveForward {
                serial: String::new(),
                local_port: 18081,
                remote_port: 9000,
            }),
            ..tagged
        };
        assert_eq!(recovery_target(&no_serial), (None, 18081));

        let legacy = LoadedState {
            active: None,
            ..no_serial
        };
        assert_eq!(recovery_target(&legacy), (None, DEFAULT_PORT));
    }

    #[test]
    fn enable_keeps_pending_snapshot_when_residual_is_ours() {
        let pending = ProxyBackup {
            proxy_enable: Some(1),
            proxy_server: Some("127.0.0.1:7890".to_string()),
            proxy_override: Some("<local>".to_string()),
            auto_config_url: None,
        };
        let residual = ProxyBackup {
            proxy_enable: Some(1),
            proxy_server: Some("127.0.0.1:18080".to_string()),
            proxy_override: Some("<local>".to_string()),
            auto_config_url: None,
        };
        assert_eq!(
            snapshot_for_enable(Some(18080), Some(&pending), &residual),
            Some(pending.clone())
        );
        assert_eq!(snapshot_for_enable(Some(18080), None, &residual), None);
        assert_eq!(
            snapshot_for_enable(None, Some(&pending), &residual),
            Some(residual)
        );
    }
}
