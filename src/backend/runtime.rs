use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::settings::{is_en, tr};
use super::adb::{ensure_bundled_adb, ensure_forward, list_devices, list_forwards, remove_forward};
use super::backup::{create_network_backup, latest_backup_dir};
use super::logging::{file_log, logs_dir, now_hms, short};
use super::proxy::{read_proxy_state, restore_proxy_settings, set_system_proxy_ours, system_proxy_summary, ProxyBackup, OUR_ADDR};
use super::state::{load_state, save_state};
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
        Self {
            enabled: false,
            busy: true,
            adb_unavailable: false,
            status_main: tr("正在检测…", "Checking…"),
            status_kind: 0,
            detail: tr(
                "正在检测 ADB 设备、端口 8080 与 Windows 系统代理…",
                "Checking ADB device, port 8080 and Windows system proxy…",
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
    serial: Option<String>,
    port_ok: bool,
    last_refresh: Instant,
    last_rebuild: Instant,
    last_backup: Option<PathBuf>,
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
            serial: None,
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

    fn remove_forward_best_effort(&self, serial: Option<&str>) {
        if let Some(adb) = self.adb_path() {
            remove_forward(adb, serial);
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
        let (was_enabled, backup) = load_state();
        if was_enabled {
            self.log("检测到上次未正常关闭代理，正在自动恢复原系统代理…");
            match restore_proxy_settings(backup.as_ref()) {
                Ok(()) => self.log("已自动恢复原 Windows 系统代理设置。"),
                Err(e) => self.log_err(&format!("自动恢复系统代理失败: {}", e)),
            }
            self.remove_forward_best_effort(None);
            let _ = save_state(false, None);
        }
    }

    fn detect_serial(&self) -> Option<String> {
        list_devices(self.adb_path()?).ok().and_then(|v| v.into_iter().next())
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
        let serial = devices[0].clone();
        self.log(&format!("{}: {}", tr("检测到 ADB 设备", "ADB device detected"), serial));

        if let Err(e) = ensure_forward(&adb, &serial) {
            self.fail_progress(&format!(
                "{}{}",
                tr("建立 ADB 转发失败: ", "Failed to create ADB port forward: "),
                if is_en() {
                    format!("{}. If port 8080 is in use, close the program that occupies it first.", e)
                } else {
                    format!("{}。如果 8080 端口被其他程序占用，请先关闭占用程序。", e)
                }
            ));
            return;
        }
        self.log(&tr(
            "ADB 转发已建立: 127.0.0.1:8080 -> 手机 127.0.0.1:8080",
            "ADB forward created: 127.0.0.1:8080 -> phone 127.0.0.1:8080",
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
        if let Err(e) = check_proxy_tls_default(HEALTH_HOST, HEALTH_PORT) {
            self.log_err(&format!("{}: {}", tr("代理链路验证失败", "Proxy link check failed"), e));
            self.log(&tr(
                "请检查手机 Every Proxy 的 HTTP Proxy 开关以及手机 VPN 是否已开启；未通过验证时不会修改 Windows 系统代理。",
                "Check that Every Proxy's HTTP Proxy switch and the phone VPN are on. Windows proxy settings are not modified unless verification passes.",
            ));
            let _ = remove_forward(&adb, Some(&serial));
            self.fail_progress(&format!(
                "{}{}",
                tr("上游代理不可用：", "Upstream proxy unavailable: "),
                if is_en() {
                    format!("{}. Make sure Every Proxy and the phone VPN are on (Windows proxy was not modified).", e)
                } else {
                    format!("{}。请确认手机 Every Proxy 与 VPN 已开启（系统代理未被修改）。", e)
                }
            ));
            return;
        }
        self.log(&format!(
            "{}: 127.0.0.1:8080 -> {}:{}",
            tr("代理链路 TLS 验证通过", "Proxy link TLS check passed"),
            HEALTH_HOST,
            HEALTH_PORT
        ));

        let backup = match read_proxy_state() {
            Ok(b) => b,
            Err(e) => {
                self.fail_progress(&format!(
                    "{}{}",
                    tr("读取 Windows 当前系统代理失败: ", "Failed to read current Windows proxy: "),
                    e
                ));
                return;
            }
        };
        self.backup = Some(backup);
        // Persist the backup BEFORE touching the registry so a crash can always
        // be recovered on the next launch.
        if let Err(e) = save_state(true, self.backup.as_ref()) {
            self.backup = None;
            let _ = remove_forward(&adb, Some(&serial));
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
        if let Err(e) = set_system_proxy_ours() {
            let _ = restore_proxy_settings(self.backup.as_ref());
            let _ = save_state(false, None);
            self.backup = None;
            let _ = remove_forward(&adb, Some(&serial));
            self.fail_progress(&format!(
                "{}{}",
                tr("设置 Windows 系统代理失败: ", "Failed to set Windows system proxy: "),
                e
            ));
            return;
        }
        self.enabled = true;
        self.serial = Some(serial);
        self.port_ok = true;
        self.last_refresh = Instant::now();
        self.last_rebuild = Instant::now();
        self.log(&tr(
            "已开启代理并将 Windows 系统代理设为 127.0.0.1:8080。",
            "Proxy enabled and Windows system proxy set to 127.0.0.1:8080.",
        ));
        self.log(&tr(
            "其他软件手动设置 HTTP 代理时：IP 地址 127.0.0.1，端口 8080，用户名和密码留空。",
            "When configuring HTTP proxy manually in other apps: IP 127.0.0.1, port 8080, username and password blank.",
        ));
        let done_detail = if is_en() {
            format!(
                "Proxy TLS check passed; Windows system proxy set to {}\nBackup location: {}\nFor emergency recovery, run restore.cmd in the backup folder.",
                OUR_ADDR, backup_dir
            )
        } else {
            format!(
                "代理链路 TLS 验证通过；系统代理已设为 {}\n备份位置：{}\n如需应急恢复，可运行备份目录中的 restore.cmd。",
                OUR_ADDR, backup_dir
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
            match restore_proxy_settings(self.backup.as_ref()) {
                Ok(()) => self.log(&tr(
                    "已关闭代理并恢复原 Windows 系统代理设置。",
                    "Proxy disabled and original Windows system proxy settings restored.",
                )),
                Err(e) => self.log_err(&format!(
                    "{}{}",
                    tr("恢复系统代理时出错: ", "Error restoring system proxy: "),
                    e
                )),
            }
            self.remove_forward_best_effort(self.serial.as_deref());
            self.enabled = false;
            self.backup = None;
            self.serial = None;
            self.port_ok = false;
            let _ = save_state(false, None);
            self.log(&tr("ADB 转发 tcp:8080 已移除。", "ADB forward tcp:8080 removed."));
        } else if user_initiated {
            let current = read_proxy_state().unwrap_or_default();
            if current.proxy_enable == Some(1)
                && current.proxy_server.as_deref() == Some(OUR_ADDR)
            {
                match restore_proxy_settings(None) {
                    Ok(()) => self.log(&tr(
                        "检测到残留的系统代理 127.0.0.1:8080，已关闭并恢复直连。",
                        "Residual system proxy 127.0.0.1:8080 detected; disabled and restored to direct connection.",
                    )),
                    Err(e) => self.log_err(&format!(
                        "{}{}",
                        tr("关闭残留系统代理失败: ", "Failed to clear residual system proxy: "),
                        e
                    )),
                }
            } else {
                self.log(&tr(
                    "当前未由本软件开启代理，无需恢复系统代理。",
                    "The proxy was not enabled by this app; no system proxy restore needed.",
                ));
            }
            self.remove_forward_best_effort(None);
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
            let ours = current.proxy_enable == Some(1)
                && current.proxy_server.as_deref() == Some(OUR_ADDR);
            if !ours {
                self.log(&tr(
                    "检测到 Windows 系统代理已被外部手动关闭或修改，停止自动监控（不会覆盖你的手动设置）。",
                    "Windows system proxy was changed manually; stopped monitoring and left your manual settings untouched.",
                ));
                self.remove_forward_best_effort(self.serial.as_deref());
                self.enabled = false;
                self.backup = None;
                self.serial = None;
                self.port_ok = false;
                let _ = save_state(false, None);
            }
        }
    }

    pub fn refresh_status(&mut self) {
        let adb_err = self
            .adb_error
            .clone()
            .unwrap_or_else(|| tr("内置 ADB 不可用", "Bundled ADB unavailable"));
        let devices_res = match self.adb_path() {
            Some(adb) => list_devices(adb),
            None => Err(adb_err.clone()),
        };
        let (device_text, first_serial) = match &devices_res {
            Ok(v) if !v.is_empty() => (
                format!("{}{}", tr("已连接 ", "Connected "), v[0]),
                Some(v[0].clone()),
            ),
            Ok(_) => (
                tr(
                    "未检测到设备（请检查 USB 调试）",
                    "No device found (check USB debugging)",
                ),
                None,
            ),
            Err(e) => (
                format!("{}{}", tr("ADB 异常: ", "ADB error: "), short(e)),
                None,
            ),
        };
        if self.serial.is_none() {
            if let Some(s) = &first_serial {
                self.serial = Some(s.clone());
            }
        }

        let forwards_res = match self.adb_path() {
            Some(adb) => list_forwards(adb),
            None => Err(adb_err.clone()),
        };
        let (forward_text, forwarding_to_our_port) = match forwards_res {
            Ok(entries) => {
                let ours = entries
                    .iter()
                    .find(|e| e.local == "tcp:8080" && e.remote == "tcp:8080");
                match ours {
                    Some(e) => (format!("{}{}{}", tr("已建立（", "Active ("), e.serial, "）"), true),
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
        let port_ok = if self.enabled { tcp_port_ok() } else { false };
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
            let serial = self.serial.clone().or_else(|| self.detect_serial());
            if let (Some(serial), Some(adb)) = (serial, self.adb.clone()) {
                match ensure_forward(&adb, &serial) {
                    Ok(()) => self.log(&format!(
                        "{}{}）。",
                        tr("已自动重建 ADB 转发（", "ADB forward rebuilt ("),
                        serial
                    )),
                    Err(e) => self.log_err(&format!(
                        "{}{}",
                        tr("自动重建 ADB 转发失败: ", "Failed to rebuild ADB forward: "),
                        e
                    )),
                }
            } else {
                self.log(&tr(
                    "ADB 设备未连接，无法自动重建转发。",
                    "ADB device not connected; cannot rebuild forward automatically.",
                ));
            }
        }

        let sys_text = system_proxy_summary();
        let (status_main, status_kind) = if self.enabled {
            if port_ok && forwarding_to_our_port {
                (
                    format!(
                        "{}（{}）",
                        tr("● 已开启 · 转发环境正常", "● Enabled · forwarding environment OK"),
                        OUR_ADDR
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
            if cur.proxy_enable == Some(1) && cur.proxy_server.as_deref() == Some(OUR_ADDR) {
                (
                    tr(
                        "● 未开启（检测到残留系统代理 127.0.0.1:8080，请点“关闭代理并恢复”）",
                        "● Off (residual system proxy 127.0.0.1:8080 found; click “Disable & restore”)",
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
                    "ADB: {}    Forward: {}    Local port 127.0.0.1:8080: {}\nSystem proxy: {}",
                    device_text,
                    forward_text,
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
                "ADB：{}    转发：{}    本地端口 127.0.0.1:8080：{}\n系统代理：{}",
                device_text,
                forward_text,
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
            let _ = save_state(false, None);
        }
        self.log("应用退出，后台监控已停止。");
    }
}

pub fn tcp_port_ok() -> bool {
    let addr: SocketAddr = OUR_ADDR.parse().unwrap();
    TcpStream::connect_timeout(&addr, Duration::from_millis(450)).is_ok()
}

#[cfg(test)]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_adb_failure_has_no_external_fallback() {
        let (path, error) = controller_adb_state(Err("解压失败".to_string()));
        assert!(path.is_none());
        assert_eq!(error.as_deref(), Some("解压失败"));
        let ok = controller_adb_state(Ok(PathBuf::from("C:\\appdata\\adb.exe")));
        assert_eq!(ok.0, Some(PathBuf::from("C:\\appdata\\adb.exe")));
        assert!(ok.1.is_none());
    }
}
