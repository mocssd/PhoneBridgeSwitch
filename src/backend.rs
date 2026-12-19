use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use winreg::RegKey;
use winreg::enums::*;

use crate::settings::{current_settings, is_en, tr};

pub const OUR_ADDR: &str = "127.0.0.1:8080";
pub const BYPASS: &str = "<local>;127.0.0.1;localhost;10.*;172.16.*;172.17.*;172.18.*;172.19.*;172.20.*;172.21.*;172.22.*;172.23.*;172.24.*;172.25.*;172.26.*;172.27.*;172.28.*;172.29.*;172.30.*;172.31.*;192.168.*";
pub const INTERNET_SETTINGS_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
pub const HEALTH_HOST: &str = "mail.google.com";
pub const HEALTH_PORT: u16 = 443;
pub const ADB_BUNDLE_ID: &str = "37.0.3";
pub const LOG_MAX_BYTES: u64 = 2 * 1024 * 1024;
const CREATE_NO_WINDOW: u32 = 0x08000000;

// Bundled Android platform-tools (adb.exe + its two DLL dependencies).
// These are extracted next to the app data on first use so the shipped exe is
// completely self-contained.
static BUNDLED_ADB_EXE: &[u8] = include_bytes!("../vendor/adb/adb.exe");
static BUNDLED_ADB_WIN_API: &[u8] = include_bytes!("../vendor/adb/AdbWinApi.dll");
static BUNDLED_ADB_WIN_USB: &[u8] = include_bytes!("../vendor/adb/AdbWinUsbApi.dll");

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

#[link(name = "wininet")]
extern "system" {
    fn InternetSetOptionW(
        h_internet: *mut c_void,
        dw_option: u32,
        lp_buffer: *mut c_void,
        dw_buffer_length: u32,
    ) -> i32;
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

fn refresh_wininet() {
    const INTERNET_OPTION_SETTINGS_CHANGED: u32 = 39;
    const INTERNET_OPTION_REFRESH: u32 = 37;
    unsafe {
        InternetSetOptionW(
            std::ptr::null_mut(),
            INTERNET_OPTION_SETTINGS_CHANGED,
            std::ptr::null_mut(),
            0,
        );
        InternetSetOptionW(
            std::ptr::null_mut(),
            INTERNET_OPTION_REFRESH,
            std::ptr::null_mut(),
            0,
        );
    }
}

// ---------------------------------------------------------------------------
// Windows system proxy state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProxyBackup {
    pub proxy_enable: Option<u32>,
    pub proxy_server: Option<String>,
    pub proxy_override: Option<String>,
    pub auto_config_url: Option<String>,
}

pub fn read_proxy_state() -> Result<ProxyBackup, String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey_with_flags(INTERNET_SETTINGS_KEY, KEY_READ)
        .map_err(|e| format!("打开注册表失败: {}", e))?;
    Ok(ProxyBackup {
        proxy_enable: key.get_value::<u32, _>("ProxyEnable").ok(),
        proxy_server: key.get_value::<String, _>("ProxyServer").ok(),
        proxy_override: key.get_value::<String, _>("ProxyOverride").ok(),
        auto_config_url: key.get_value::<String, _>("AutoConfigURL").ok(),
    })
}

pub fn set_system_proxy_ours() -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey_with_flags(INTERNET_SETTINGS_KEY, KEY_READ | KEY_SET_VALUE)
        .map_err(|e| format!("打开注册表写入失败: {}", e))?;
    key.set_value("ProxyEnable", &1u32)
        .map_err(|e| format!("写入 ProxyEnable 失败: {}", e))?;
    key.set_value("ProxyServer", &OUR_ADDR.to_string())
        .map_err(|e| format!("写入 ProxyServer 失败: {}", e))?;
    key.set_value("ProxyOverride", &BYPASS.to_string())
        .map_err(|e| format!("写入 ProxyOverride 失败: {}", e))?;
    // A stale PAC script would override the manual proxy; it is restored on disable.
    let _ = key.delete_value("AutoConfigURL");
    refresh_wininet();
    Ok(())
}

fn restore_u32(key: &RegKey, name: &str, value: Option<u32>) -> Result<(), String> {
    match value {
        Some(v) => key
            .set_value(name, &v)
            .map_err(|e| format!("恢复 {} 失败: {}", name, e)),
        None => {
            let _ = key.delete_value(name);
            Ok(())
        }
    }
}

fn restore_string(key: &RegKey, name: &str, value: Option<&str>) -> Result<(), String> {
    match value {
        Some(v) => key
            .set_value(name, &v.to_string())
            .map_err(|e| format!("恢复 {} 失败: {}", name, e)),
        None => {
            let _ = key.delete_value(name);
            Ok(())
        }
    }
}

pub fn restore_proxy_settings(backup: Option<&ProxyBackup>) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey_with_flags(INTERNET_SETTINGS_KEY, KEY_READ | KEY_SET_VALUE)
        .map_err(|e| format!("打开注册表写入失败: {}", e))?;
    match backup {
        Some(b) => {
            // If the "previous" state already pointed at our own address, do not
            // restore that dangling proxy after the user clicks disable.
            let mut enable = b.proxy_enable;
            if enable == Some(1) && b.proxy_server.as_deref() == Some(OUR_ADDR) {
                enable = Some(0);
            }
            restore_u32(&key, "ProxyEnable", enable)?;
            restore_string(&key, "ProxyServer", b.proxy_server.as_deref())?;
            restore_string(&key, "ProxyOverride", b.proxy_override.as_deref())?;
            restore_string(&key, "AutoConfigURL", b.auto_config_url.as_deref())?;
        }
        None => {
            // No backup available: only clean up if the current proxy is ours.
            let current = read_proxy_state().unwrap_or_default();
            if current.proxy_enable == Some(1)
                && current.proxy_server.as_deref() == Some(OUR_ADDR)
            {
                restore_u32(&key, "ProxyEnable", Some(0))?;
                restore_string(&key, "ProxyServer", None)?;
                restore_string(&key, "ProxyOverride", None)?;
            }
        }
    }
    refresh_wininet();
    Ok(())
}

pub fn system_proxy_summary() -> String {
    match read_proxy_state() {
        Ok(st) => {
            if st.proxy_enable == Some(1) {
                let server = st
                    .proxy_server
                    .unwrap_or_else(|| tr("(未填写地址)", "(no address)"));
                format!("{} [{}]", tr("已开启", "On"), short(&server))
            } else if let Some(pac) = st
                .auto_config_url
                .as_deref()
                .filter(|s| !s.trim().is_empty())
            {
                format!("{} [{}]", tr("PAC 已配置", "PAC configured"), short(pac))
            } else {
                tr("已关闭", "Off")
            }
        }
        Err(e) => format!("{}{}", tr("读取失败: ", "Read failed: "), short(&e)),
    }
}

pub fn state_file() -> PathBuf {
    let d = app_data_dir();
    let _ = fs::create_dir_all(&d);
    d.join("state.cfg")
}

fn hex_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.as_bytes() {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

fn hex_decode(s: &str) -> Option<String> {
    if s.len() % 2 != 0 {
        return None;
    }
    let mut bytes = Vec::with_capacity(s.len() / 2);
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let hi = chars[i].to_digit(16)?;
        let lo = chars[i + 1].to_digit(16)?;
        bytes.push(((hi << 4) | lo) as u8);
        i += 2;
    }
    String::from_utf8(bytes).ok()
}

fn encode_opt(v: &Option<String>) -> String {
    match v {
        None => "none".to_string(),
        Some(s) => format!("hex:{}", hex_encode(s)),
    }
}

fn decode_opt(v: &str) -> Option<String> {
    v.strip_prefix("hex:").and_then(hex_decode)
}

pub fn save_state(enabled: bool, backup: Option<&ProxyBackup>) -> Result<(), String> {
    let mut out = String::new();
    out.push_str(&format!("enabled={}\n", if enabled { 1 } else { 0 }));
    if enabled {
        if let Some(b) = backup {
            out.push_str(&format!(
                "backup_enable={}\n",
                b.proxy_enable
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "none".to_string())
            ));
            out.push_str(&format!(
                "backup_server={}\n",
                encode_opt(&b.proxy_server)
            ));
            out.push_str(&format!(
                "backup_override={}\n",
                encode_opt(&b.proxy_override)
            ));
            out.push_str(&format!(
                "backup_auto_config_url={}\n",
                encode_opt(&b.auto_config_url)
            ));
        }
    }
    fs::write(state_file(), out).map_err(|e| format!("写入状态文件失败: {}", e))
}

pub fn load_state() -> (bool, Option<ProxyBackup>) {
    let path = state_file();
    let Ok(text) = fs::read_to_string(path) else {
        return (false, None);
    };
    let mut enabled = false;
    let mut b = ProxyBackup::default();
    let mut any_backup = false;
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k {
            "enabled" => enabled = v.trim() == "1",
            "backup_enable" => {
                any_backup = true;
                b.proxy_enable = if v.trim() == "none" {
                    None
                } else {
                    v.trim().parse::<u32>().ok()
                };
            }
            "backup_server" => {
                any_backup = true;
                b.proxy_server = decode_opt(v.trim());
            }
            "backup_override" => {
                any_backup = true;
                b.proxy_override = decode_opt(v.trim());
            }
            "backup_auto_config_url" => {
                any_backup = true;
                b.auto_config_url = decode_opt(v.trim());
            }
            _ => {}
        }
    }
    if enabled {
        (true, if any_backup { Some(b) } else { None })
    } else {
        (false, None)
    }
}

// ---------------------------------------------------------------------------
// Network backup + restore script
// ---------------------------------------------------------------------------

pub struct NetworkBackupInfo {
    pub dir: PathBuf,
    pub proxy: ProxyBackup,
    pub hosts_backed_up: bool,
    pub warnings: Vec<String>,
    /// Names of oldest backups removed because the configured limit was exceeded.
    pub pruned: Vec<String>,
}

#[derive(Default)]
pub struct BackupPruneReport {
    pub removed: Vec<String>,
    pub errors: Vec<String>,
}

/// Keep the newest `keep` `backup-*` folders under `root` and delete the rest,
/// oldest first. Non-backup files and folders are never touched.
pub fn prune_backups_in(root: &Path, keep: usize) -> BackupPruneReport {
    let mut report = BackupPruneReport::default();
    let keep = keep.max(1);
    let Ok(entries) = fs::read_dir(root) else {
        return report;
    };
    let mut dirs: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let is_real_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if !is_real_dir {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()).map(|s| s.to_string()) else {
            continue;
        };
        if name.starts_with("backup-") {
            dirs.push((name, path));
        }
    }
    dirs.sort_by(|a, b| a.0.cmp(&b.0));
    let remove_count = dirs.len().saturating_sub(keep);
    for (name, path) in dirs.into_iter().take(remove_count) {
        match fs::remove_dir_all(&path) {
            Ok(()) => report.removed.push(name),
            Err(e) => report.errors.push(format!("{}: {}", name, e)),
        }
    }
    report
}

pub fn prune_backups(keep: u32) -> BackupPruneReport {
    prune_backups_in(&backups_root(), keep as usize)
}

fn hidden_command(program: &str, args: &[&str]) -> Result<(bool, String), String> {
    let output = ProcessCommand::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("运行 {} 失败: {}", program, e))?;
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    let mut text = stdout;
    if !stderr.trim().is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&stderr);
    }
    Ok((output.status.success(), text))
}

fn write_utf8_bom(path: &Path, text: &str) -> Result<(), String> {
    let mut bytes = Vec::with_capacity(text.len() + 3);
    bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    bytes.extend_from_slice(text.as_bytes());
    fs::write(path, bytes).map_err(|e| format!("写入 {} 失败: {}", path.display(), e))
}

fn ps_nullable_u32(v: Option<u32>) -> String {
    match v {
        Some(n) => n.to_string(),
        None => "$null".to_string(),
    }
}

fn ps_nullable_string(v: Option<&str>) -> String {
    match v {
        Some(s) => format!("'{}'", s.replace('\'', "''")),
        None => "$null".to_string(),
    }
}

fn restore_ps1(proxy: &ProxyBackup, hosts_backed_up: bool) -> String {
    let template = r##"param(
    [switch]$Elevated,
    [switch]$HostsOnly,
    [switch]$SkipHosts,
    [switch]$NoPause
)
$ErrorActionPreference = 'Stop'
$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$logPath = Join-Path $scriptDir 'restore-log.txt'

function Write-Log {
    param([string]$Message)
    $line = '[{0}] {1}' -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'), $Message
    Write-Host $line
    try { Add-Content -Path $logPath -Value $line -Encoding UTF8 } catch { }
}

if (-not $HostsOnly) {
    Write-Log '开始执行 PhoneBridgeSwitch 应急恢复脚本…'
    Get-Process -Name 'PhoneBridgeSwitch' -ErrorAction SilentlyContinue | ForEach-Object {
        try {
            Stop-Process -Id $_.Id -Force -ErrorAction Stop
            Write-Log ('已结束正在运行的 PhoneBridgeSwitch 进程 (PID {0})' -f $_.Id)
        } catch {
            Write-Log ('结束 PhoneBridgeSwitch 进程失败: {0}' -f $_.Exception.Message)
        }
    }

    $regPath = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Internet Settings'
    function Set-RegValue {
        param([string]$Name, $Value, [string]$Type)
        if ($null -eq $Value) {
            Remove-ItemProperty -Path $regPath -Name $Name -ErrorAction SilentlyContinue
            Write-Log ('已删除原不存在的注册表值: {0}' -f $Name)
        } else {
            Set-ItemProperty -Path $regPath -Name $Name -Value $Value -Type $Type
            Write-Log ('已恢复 {0} = {1}' -f $Name, $Value)
        }
    }

    Set-RegValue 'ProxyEnable' __PROXY_ENABLE__ 'DWord'
    Set-RegValue 'ProxyServer' __PROXY_SERVER__ 'String'
    Set-RegValue 'ProxyOverride' __PROXY_OVERRIDE__ 'String'
    Set-RegValue 'AutoConfigURL' __AUTO_CONFIG_URL__ 'String'

    $refreshCode = @'
using System;
using System.Runtime.InteropServices;
public static class PhoneBridgeSwitchRefresh {
    [DllImport("wininet.dll", SetLastError = true)]
    public static extern bool InternetSetOption(IntPtr hInternet, int dwOption, IntPtr lpBuffer, int dwBufferLength);
    public static void Refresh() {
        InternetSetOption(IntPtr.Zero, 39, IntPtr.Zero, 0);
        InternetSetOption(IntPtr.Zero, 37, IntPtr.Zero, 0);
    }
}
'@
    try {
        Add-Type -TypeDefinition $refreshCode -ErrorAction Stop
        [PhoneBridgeSwitchRefresh]::Refresh()
        Write-Log '已通知 Windows 刷新代理设置。'
    } catch {
        Write-Log ('刷新 WinINET 设置失败（通常不影响注册表恢复）: {0}' -f $_.Exception.Message)
    }

    $stateFile = Join-Path $env:LOCALAPPDATA 'PhoneBridgeSwitch\state.cfg'
    if (Test-Path $stateFile) {
        Remove-Item -Path $stateFile -Force -ErrorAction SilentlyContinue
        Write-Log '已清理 PhoneBridgeSwitch 状态文件，防止下次启动再次自动接管。'
    }
}

$hostsBackup = Join-Path $scriptDir 'hosts.backup'
$hostsTarget = Join-Path $env:SystemRoot 'System32\drivers\etc\hosts'
if (-not $SkipHosts) {
    if (Test-Path $hostsBackup) {
        $isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
        if (-not $isAdmin -and -not $Elevated) {
            Write-Log '恢复 hosts 需要管理员权限，正在请求提权…'
            try {
                $self = $MyInvocation.MyCommand.Path
                Start-Process -FilePath (Get-Process -Id $PID).Path -Verb RunAs -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', ('"' + $self + '"'), '-Elevated', '-HostsOnly')
            } catch {
                Write-Log ('提权失败或已取消: {0}' -f $_.Exception.Message)
                Write-Log ('请手动以管理员身份运行本脚本，或将 hosts.backup 复制到 {0}' -f $hostsTarget)
            }
        } else {
            try {
                if (Test-Path $hostsTarget) {
                    Copy-Item -Path $hostsTarget -Destination (Join-Path $scriptDir 'hosts.before-restore') -Force -ErrorAction SilentlyContinue
                }
                Copy-Item -Path $hostsBackup -Destination $hostsTarget -Force
                Write-Log 'hosts 文件已恢复。'
            } catch {
                Write-Log ('恢复 hosts 失败: {0}' -f $_.Exception.Message)
            }
        }
    } elseif (-not $HostsOnly) {
        Write-Log '备份中没有 hosts.backup，跳过 hosts 恢复。'
    }
}

if (-not $HostsOnly) {
    Write-Log '恢复流程完成。建议重新打开浏览器/邮箱客户端；如仍有异常可重启电脑。'
    if (-not $NoPause) {
        Read-Host '按回车键关闭' | Out-Null
    }
}
"##;
    template
        .replace("__PROXY_ENABLE__", &ps_nullable_u32(proxy.proxy_enable))
        .replace("__PROXY_SERVER__", &ps_nullable_string(proxy.proxy_server.as_deref()))
        .replace("__PROXY_OVERRIDE__", &ps_nullable_string(proxy.proxy_override.as_deref()))
        .replace("__AUTO_CONFIG_URL__", &ps_nullable_string(proxy.auto_config_url.as_deref()))
        .replace("__HOSTS_BACKED_UP__", if hosts_backed_up { "1" } else { "0" })
}

fn restore_cmd() -> &'static str {
    "@echo off\r\nchcp 65001 >nul\r\npowershell.exe -NoProfile -ExecutionPolicy Bypass -File \"%~dp0restore.ps1\"\r\n"
}

fn backup_readme(created: &str, proxy: &ProxyBackup, hosts_backed_up: bool) -> String {
    format!(
        "PhoneBridgeSwitch 网络设置备份\n\
         ============================\n\
         备份时间: {created}\n\
         备份目录: 本文件所在目录\n\n\
         原始 Windows 代理设置:\n\
         - ProxyEnable: {enable}\n\
         - ProxyServer: {server}\n\
         - ProxyOverride: {ov}\n\
         - AutoConfigURL: {pac}\n\
         - hosts 文件: {hosts}\n\n\
         目录内容:\n\
         - internet-settings.reg        HKCU Internet Settings 注册表导出\n\
         - internet-settings-values.txt 原始代理字段的可读记录\n\
         - hosts.backup                原 hosts 文件副本（如存在）\n\
         - network-config.txt          ipconfig / route / WinHTTP / DNS 等网络配置快照\n\
         - restore.ps1                  一键恢复脚本（PowerShell）\n\
         - restore.cmd                  双击即可运行的恢复入口\n\n\
         应急恢复方法:\n\
         1. 双击 restore.cmd；脚本会先停止 PhoneBridgeSwitch 进程。\n\
         2. 脚本会恢复系统代理注册表设置，并请求管理员权限恢复 hosts。\n\
         3. 如果只需要恢复系统代理，可运行:\n\
            powershell -NoProfile -ExecutionPolicy Bypass -File .\\restore.ps1 -SkipHosts -NoPause\n\n\
         提示: 本脚本不会自动删除备份文件，恢复过程会写入 restore-log.txt。\n",
        created = created,
        enable = proxy
            .proxy_enable
            .map(|v| v.to_string())
            .unwrap_or_else(|| "<未设置>".to_string()),
        server = proxy.proxy_server.as_deref().unwrap_or("<未设置>"),
        ov = proxy.proxy_override.as_deref().unwrap_or("<未设置>"),
        pac = proxy.auto_config_url.as_deref().unwrap_or("<未设置>"),
        hosts = if hosts_backed_up {
            "已备份到 hosts.backup"
        } else {
            "未找到 hosts 文件"
        }
    )
}

fn unique_backup_dir(root: &Path) -> PathBuf {
    let _ = fs::create_dir_all(root);
    let stamp = now_stamp();
    let base = root.join(format!("backup-{}", stamp));
    if !base.exists() {
        return base;
    }
    for i in 2..1000 {
        let p = root.join(format!("backup-{}-{:02}", stamp, i));
        if !p.exists() {
            return p;
        }
    }
    root.join(format!("backup-{}-{}", stamp, std::process::id()))
}

pub fn latest_backup_dir() -> Option<PathBuf> {
    let root = backups_root();
    let entries = fs::read_dir(root).ok()?;
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with("backup-"))
                    .unwrap_or(false)
        })
        .collect();
    dirs.sort();
    dirs.pop()
}

pub fn create_network_backup_in(root: &Path) -> Result<NetworkBackupInfo, String> {
    let dir = unique_backup_dir(root);
    fs::create_dir_all(&dir).map_err(|e| format!("创建备份目录失败 ({}): {}", dir.display(), e))?;

    let proxy = read_proxy_state().map_err(|e| format!("读取当前系统代理失败: {}", e))?;
    let mut warnings = Vec::new();
    let created = now_full();

    let values = format!(
        "created_at={}\nproxy_enable={}\nproxy_server={}\nproxy_override={}\nauto_config_url={}\n",
        created,
        proxy
            .proxy_enable
            .map(|v| v.to_string())
            .unwrap_or_else(|| "<absent>".to_string()),
        proxy.proxy_server.as_deref().unwrap_or("<absent>"),
        proxy.proxy_override.as_deref().unwrap_or("<absent>"),
        proxy.auto_config_url.as_deref().unwrap_or("<absent>"),
    );
    write_utf8_bom(&dir.join("internet-settings-values.txt"), &values)?;

    // Registry export as an additional human-friendly backup.
    let reg_path = dir.join("internet-settings.reg");
    match hidden_command(
        "reg.exe",
        &[
            "export",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
            &reg_path.to_string_lossy(),
            "/y",
        ],
    ) {
        Ok((true, _)) => {
            if !reg_path.is_file() {
                warnings.push("reg export 返回成功但未生成 internet-settings.reg（仍已保存可读值用于恢复）".to_string());
            }
        }
        Ok((false, out)) => warnings.push(format!(
            "reg export 返回失败（仍已保存可读值用于恢复）: {}",
            short(&out)
        )),
        Err(e) => warnings.push(format!("reg export 失败（仍已保存可读值用于恢复）: {}", e)),
    }

    // Hosts file backup.
    let hosts_src = PathBuf::from(r"C:\Windows\System32\drivers\etc\hosts");
    let hosts_dst = dir.join("hosts.backup");
    let hosts_backed_up = match fs::read(&hosts_src) {
        Ok(bytes) => match fs::write(&hosts_dst, bytes) {
            Ok(()) => true,
            Err(e) => {
                warnings.push(format!("写入 hosts.backup 失败: {}", e));
                false
            }
        },
        Err(e) => {
            warnings.push(format!("读取系统 hosts 文件失败（可能不存在或被限制）: {}", e));
            false
        }
    };

    // Network configuration snapshot (read-only commands).
    let mut net = String::new();
    net.push_str(&format!("PhoneBridgeSwitch network config snapshot\ncreated_at={created}\n"));
    for var in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY", "http_proxy", "https_proxy", "all_proxy", "no_proxy"] {
        let v = std::env::var(var).unwrap_or_else(|_| "<未设置>".to_string());
        net.push_str(&format!("env {var}={v}\n"));
    }
    net.push('\n');
    let commands: [(&str, &[&str]); 4] = [
        ("ipconfig /all", &["/all"]),
        ("route print -4", &["print", "-4"]),
        ("netsh winhttp show proxy", &["winhttp", "show", "proxy"]),
        ("netsh interface ipv4 show dnsservers", &["interface", "ipv4", "show", "dnsservers"]),
    ];
    for (label, args) in commands {
        net.push_str(&format!("===== {} =====\n", label));
        let program = label.split_whitespace().next().unwrap_or("");
        let exe = if program.ends_with(".exe") {
            program.to_string()
        } else {
            format!("{}.exe", program)
        };
        match hidden_command(&exe, args) {
            Ok((_, out)) => net.push_str(&out),
            Err(e) => net.push_str(&format!("[命令执行失败] {}\n", e)),
        }
        net.push('\n');
    }
    write_utf8_bom(&dir.join("network-config.txt"), &net)?;

    let script = restore_ps1(&proxy, hosts_backed_up);
    write_utf8_bom(&dir.join("restore.ps1"), &script)?;
    fs::write(dir.join("restore.cmd"), restore_cmd())
        .map_err(|e| format!("写入 restore.cmd 失败: {}", e))?;
    write_utf8_bom(&dir.join("README.txt"), &backup_readme(&created, &proxy, hosts_backed_up))?;

    // Verify mandatory output exists before reporting success.
    for required in ["internet-settings-values.txt", "network-config.txt", "restore.ps1", "restore.cmd", "README.txt"] {
        if !dir.join(required).is_file() {
            return Err(format!("备份文件缺失: {}", required));
        }
    }

    Ok(NetworkBackupInfo {
        dir,
        proxy,
        hosts_backed_up,
        warnings,
        pruned: Vec::new(),
    })
}

pub fn create_network_backup() -> Result<NetworkBackupInfo, String> {
    let root = backups_root();
    let mut info = create_network_backup_in(&root)?;
    let keep = current_settings().backup_keep;
    let report = prune_backups_in(&root, keep as usize);
    info.pruned = report.removed;
    for e in report.errors {
        info.warnings.push(format!(
            "{}: {}",
            tr("清理旧备份失败", "Failed to prune old backups"),
            e
        ));
    }
    Ok(info)
}

// ---------------------------------------------------------------------------
// Bundled adb extraction + adb commands
// ---------------------------------------------------------------------------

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

fn pseudo_random_bytes(seed_extra: u64, out: &mut [u8]) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x1234_5678);
    let mut x = nanos
        ^ (std::process::id() as u64).rotate_left(17)
        ^ seed_extra.rotate_left(33)
        ^ 0x9E37_79B9_7F4A_7C15;
    for b in out.iter_mut() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *b = (x & 0xFF) as u8;
    }
}

/// Build a TLS 1.2 ClientHello with SNI so a tunnel can be verified end to end.
pub fn build_tls_client_hello(host: &str) -> Vec<u8> {
    let host_b = host.as_bytes();
    let host_len = host_b.len().min(255);
    let host_b = &host_b[..host_len];

    let mut body = Vec::new();
    body.extend_from_slice(&[0x03, 0x03]); // TLS 1.2 legacy version
    let mut random = [0u8; 32];
    pseudo_random_bytes(host.len() as u64, &mut random);
    body.extend_from_slice(&random);
    body.push(0); // session id length

    // Cipher suites: ECDHE_RSA_AES128_GCM_SHA256, ECDHE_RSA_AES256_GCM_SHA384, TLS_AES_128_GCM_SHA256
    let ciphers: [u16; 3] = [0xC02F, 0xC030, 0x1301];
    body.extend_from_slice(&((ciphers.len() * 2) as u16).to_be_bytes());
    for c in ciphers {
        body.extend_from_slice(&c.to_be_bytes());
    }
    body.extend_from_slice(&[0x01, 0x00]); // compression methods: null

    let mut exts: Vec<u8> = Vec::new();
    // server_name (SNI)
    let mut sni = Vec::new();
    sni.extend_from_slice(&((host_len + 3) as u16).to_be_bytes());
    sni.push(0);
    sni.extend_from_slice(&(host_len as u16).to_be_bytes());
    sni.extend_from_slice(host_b);
    exts.extend_from_slice(&0x0000u16.to_be_bytes());
    exts.extend_from_slice(&(sni.len() as u16).to_be_bytes());
    exts.extend_from_slice(&sni);

    // supported_groups: x25519, secp256r1
    exts.extend_from_slice(&0x000Au16.to_be_bytes());
    exts.extend_from_slice(&6u16.to_be_bytes());
    exts.extend_from_slice(&4u16.to_be_bytes());
    exts.extend_from_slice(&0x001Du16.to_be_bytes());
    exts.extend_from_slice(&0x0017u16.to_be_bytes());

    // ec_point_formats: uncompressed
    exts.extend_from_slice(&0x000Bu16.to_be_bytes());
    exts.extend_from_slice(&2u16.to_be_bytes());
    exts.extend_from_slice(&[0x01, 0x00]);

    // signature_algorithms
    let sig_algs: [u16; 4] = [0x0403, 0x0804, 0x0401, 0x0805];
    exts.extend_from_slice(&0x000Du16.to_be_bytes());
    exts.extend_from_slice(&((sig_algs.len() * 2 + 2) as u16).to_be_bytes());
    exts.extend_from_slice(&((sig_algs.len() * 2) as u16).to_be_bytes());
    for s in sig_algs {
        exts.extend_from_slice(&s.to_be_bytes());
    }

    body.extend_from_slice(&(exts.len() as u16).to_be_bytes());
    body.extend_from_slice(&exts);

    let mut hs = Vec::with_capacity(body.len() + 4);
    hs.push(0x01); // ClientHello
    hs.push(((body.len() >> 16) & 0xFF) as u8);
    hs.push(((body.len() >> 8) & 0xFF) as u8);
    hs.push((body.len() & 0xFF) as u8);
    hs.extend_from_slice(&body);

    let mut record = Vec::with_capacity(hs.len() + 5);
    record.push(0x16); // handshake record
    record.extend_from_slice(&[0x03, 0x01]); // TLS 1.0 record version for compatibility
    record.extend_from_slice(&(hs.len() as u16).to_be_bytes());
    record.extend_from_slice(&hs);
    record
}

fn read_until_headers_end(stream: &mut TcpStream) -> Result<Vec<u8>, String> {
    let mut buf = Vec::with_capacity(512);
    let mut chunk = [0u8; 512];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => {
                if buf.is_empty() {
                    return Err("代理在返回 CONNECT 响应前断开连接".to_string());
                }
                return Ok(buf);
            }
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n")
                    || buf.windows(2).any(|w| w == b"\n\n")
                {
                    return Ok(buf);
                }
                if buf.len() > 16384 {
                    return Err("CONNECT 响应头过大".to_string());
                }
            }
            Err(e) => {
                let kind = e.kind();
                if kind == std::io::ErrorKind::WouldBlock || kind == std::io::ErrorKind::TimedOut {
                    return Err("读取 CONNECT 响应超时".to_string());
                }
                return Err(format!("读取 CONNECT 响应失败: {}", e));
            }
        }
    }
}

fn read_exact_with_timeout(stream: &mut TcpStream, buf: &mut [u8]) -> Result<(), String> {
    let mut filled = 0usize;
    while filled < buf.len() {
        match stream.read(&mut buf[filled..]) {
            Ok(0) => {
                return Err(format!(
                    "TLS 握手期间连接被关闭（已读取 {}/{} 字节）",
                    filled,
                    buf.len()
                ))
            }
            Ok(n) => filled += n,
            Err(e) => {
                let kind = e.kind();
                if kind == std::io::ErrorKind::WouldBlock || kind == std::io::ErrorKind::TimedOut {
                    return Err("TLS 握手响应超时".to_string());
                }
                return Err(format!("读取 TLS 响应失败: {}", e));
            }
        }
    }
    Ok(())
}

fn parse_connect_status(head: &[u8]) -> Result<u16, String> {
    let text = String::from_utf8_lossy(head);
    let first = text.lines().next().unwrap_or("").trim();
    let mut parts = first.split_whitespace();
    let proto = parts.next().unwrap_or("");
    let code = parts.next().unwrap_or("");
    if !proto.starts_with("HTTP/") {
        return Err(format!("CONNECT 响应不是 HTTP 协议: {}", short(first)));
    }
    let code: u16 = code
        .parse()
        .map_err(|_| format!("无法解析 CONNECT 状态码: {}", short(first)))?;
    if code != 200 {
        return Err(format!("CONNECT 返回 HTTP {}: {}", code, short(first)));
    }
    Ok(code)
}

/// Check that the HTTP proxy at `proxy_addr` can CONNECT to `host:port` and that
/// the tunnel really reaches a TLS server (validating ServerHello, not just 200).
pub fn check_proxy_tls(proxy_addr: &SocketAddr, host: &str, port: u16) -> Result<(), String> {
    let mut stream = TcpStream::connect_timeout(proxy_addr, Duration::from_millis(800))
        .map_err(|e| format!("连接本地代理端口失败: {}", e))?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(Duration::from_millis(1500)));
    let _ = stream.set_read_timeout(Some(Duration::from_millis(4500)));

    let req = format!(
        "CONNECT {}:{} HTTP/1.1\r\nHost: {}:{}\r\nProxy-Connection: keep-alive\r\n\r\n",
        host, port, host, port
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("发送 CONNECT 请求失败: {}", e))?;
    let _ = stream.flush();

    let head = read_until_headers_end(&mut stream)?;
    parse_connect_status(&head)?;

    let _ = stream.set_read_timeout(Some(Duration::from_millis(3500)));
    let hello = build_tls_client_hello(host);
    stream
        .write_all(&hello)
        .map_err(|e| format!("发送 TLS ClientHello 失败: {}", e))?;
    let _ = stream.flush();

    let mut rec = [0u8; 5];
    read_exact_with_timeout(&mut stream, &mut rec)
        .map_err(|e| format!("CONNECT 返回 200，但 TLS 握手无有效响应: {}", e))?;
    if rec[0] != 0x16 {
        return Err(format!(
            "CONNECT 返回 200，但隧道返回的不是 TLS 握手记录 (type=0x{:02x})",
            rec[0]
        ));
    }
    let rec_len = u16::from_be_bytes([rec[3], rec[4]]) as usize;
    if rec_len < 4 || rec_len > 18432 {
        return Err(format!("TLS 记录长度异常: {}", rec_len));
    }
    let mut payload = vec![0u8; rec_len.min(16)];
    read_exact_with_timeout(&mut stream, &mut payload)
        .map_err(|e| format!("CONNECT 返回 200，但读取 TLS ServerHello 失败: {}", e))?;
    if payload[0] != 0x02 {
        return Err(format!(
            "CONNECT 返回 200，但上游未返回 ServerHello (handshake type=0x{:02x})",
            payload[0]
        ));
    }
    Ok(())
}

pub fn check_proxy_tls_default(host: &str, port: u16) -> Result<(), String> {
    let addr: SocketAddr = OUR_ADDR.parse().unwrap();
    check_proxy_tls(&addr, host, port)
}

pub fn proxy_connect_ok(host: &str, port: u16) -> bool {
    check_proxy_tls_default(host, port).is_ok()
}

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
    upstream_ok: Option<bool>,
    fail_streak: u32,
    last_refresh: Instant,
    last_health: Instant,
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
            upstream_ok: None,
            fail_streak: 0,
            last_refresh: Instant::now(),
            last_health: Instant::now(),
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
        self.upstream_ok = Some(true);
        self.fail_streak = 0;
        self.last_health = Instant::now();
        self.last_refresh = Instant::now();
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
            self.fail_streak = 0;
            self.port_ok = false;
            self.upstream_ok = None;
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

    fn auto_disable(&mut self) {
        self.set_busy(true);
        match restore_proxy_settings(self.backup.as_ref()) {
            Ok(()) => self.log(&tr(
                "已自动恢复原 Windows 系统代理设置。",
                "Original Windows system proxy settings restored automatically.",
            )),
            Err(e) => self.log_err(&format!(
                "{}{}",
                tr("自动恢复系统代理出错: ", "Auto-restore of system proxy failed: "),
                e
            )),
        }
        self.remove_forward_best_effort(self.serial.as_deref());
        self.enabled = false;
        self.backup = None;
        self.serial = None;
        self.fail_streak = 0;
        self.port_ok = false;
        self.upstream_ok = None;
        let _ = save_state(false, None);
        self.note = Some(tr(
            "已自动关闭：上游代理连续不可用，已恢复原系统代理",
            "Auto-disabled: upstream proxy stayed unavailable; original system proxy restored",
        ));
        self.set_busy(false);
        self.refresh_status();
    }

    fn watchdog(&mut self) {
        if !self.enabled {
            return;
        }
        // Respect manual changes: if the user turns off or edits the system proxy
        // outside this app, stop managing it instead of fighting the user.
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
                self.fail_streak = 0;
                self.port_ok = false;
                self.upstream_ok = None;
                let _ = save_state(false, None);
                return;
            }
        }

        let port_ok = tcp_port_ok();
        if !port_ok && self.last_rebuild.elapsed() >= Duration::from_secs(2) {
            self.last_rebuild = Instant::now();
            self.log(&tr(
                "检测到本地端口 127.0.0.1:8080 不可连接，尝试自动重建 ADB 转发…",
                "Local port 127.0.0.1:8080 is unreachable; trying to rebuild ADB forward…",
            ));
            if let Some(serial) = self.detect_serial() {
                let Some(adb) = self.adb_path() else { return; };
                match ensure_forward(adb, &serial) {
                    Ok(()) => self.log(&format!(
                        "{}{}",
                        tr("已自动重建 ADB 转发（", "ADB forward rebuilt ("),
                        format!("{}）。", serial)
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

        if self.last_health.elapsed() >= Duration::from_secs(3) {
            self.last_health = Instant::now();
            match check_proxy_tls_default(HEALTH_HOST, HEALTH_PORT) {
                Ok(()) => {
                    self.port_ok = true;
                    if self.fail_streak > 0 {
                        self.log(&tr(
                            "代理链路 TLS 健康检查已恢复正常。",
                            "Proxy TLS health check recovered.",
                        ));
                    }
                    self.fail_streak = 0;
                    self.upstream_ok = Some(true);
                }
                Err(err) => {
                    self.port_ok = port_ok;
                    self.fail_streak += 1;
                    self.log_err(&format!(
                        "{}{}/2{}: {}:{} - {}",
                        tr("健康检查失败 (", "Health check failed ("),
                        self.fail_streak,
                        ")",
                        HEALTH_HOST,
                        HEALTH_PORT,
                        err
                    ));
                    if self.fail_streak == 1 {
                        if let Some(serial) = self.detect_serial() {
                            let Some(adb) = self.adb_path() else { return; };
                            match ensure_forward(adb, &serial) {
                                Ok(()) => self.log(&tr(
                                    "已尝试刷新 ADB 转发，等待下一次健康检查…",
                                    "Tried to refresh ADB forward; waiting for the next health check…",
                                )),
                                Err(e) => self.log_err(&format!(
                                    "{}{}",
                                    tr("刷新 ADB 转发失败: ", "Failed to refresh ADB forward: "),
                                    e
                                )),
                            }
                        }
                        self.upstream_ok = Some(false);
                    } else {
                        self.log(&tr(
                            "上游代理连续不可用，自动关闭代理并恢复原系统代理，避免电脑断网。",
                            "Upstream proxy stayed unavailable; auto-disabled the proxy and restored the original system proxy to avoid losing connectivity.",
                        ));
                        self.auto_disable();
                    }
                }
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
            if let Some(s) = first_serial {
                self.serial = Some(s);
            }
        }

        let forwards_res = match self.adb_path() {
            Some(adb) => list_forwards(adb),
            None => Err(adb_err.clone()),
        };
        let (forward_text, _forwarding_to_our_port) = match forwards_res {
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

        let port_ok = tcp_port_ok();
        self.port_ok = port_ok;
        if !self.enabled {
            if self.last_health.elapsed() >= Duration::from_secs(3) || self.upstream_ok.is_none() {
                self.upstream_ok = if port_ok {
                    Some(proxy_connect_ok(HEALTH_HOST, HEALTH_PORT))
                } else {
                    None
                };
                self.last_health = Instant::now();
            }
        }

        let upstream_text = if !port_ok {
            tr(
                "不可用（本地端口未监听）",
                "Unavailable (local port not listening)",
            )
        } else {
            match self.upstream_ok {
                Some(true) => format!("{}（{}:{}）", tr("可用", "Available"), HEALTH_HOST, HEALTH_PORT),
                Some(false) => format!(
                    "{}（{}:{} TLS {}）",
                    tr("不可用", "Unavailable"),
                    HEALTH_HOST,
                    HEALTH_PORT,
                    tr("校验失败", "check failed")
                ),
                None => tr("检测中", "Checking"),
            }
        };

        let sys_text = system_proxy_summary();
        let (status_main, status_kind) = if self.enabled {
            if port_ok && self.upstream_ok == Some(true) {
                (
                    format!(
                        "{}（{}）",
                        tr("● 已开启 · 代理链路正常", "● Enabled · proxy link healthy"),
                        OUR_ADDR
                    ),
                    1u8,
                )
            } else if !port_ok {
                (
                    tr(
                        "● 已开启 · 本地转发异常，正在自动重建…",
                        "● Enabled · local forward issue, rebuilding automatically…",
                    ),
                    2u8,
                )
            } else {
                (
                    tr(
                        "● 已开启 · 上游检测异常，正在自动恢复…",
                        "● Enabled · upstream check failed, recovering automatically…",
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
            format!(
                "ADB: {}    Forward: {}    Local port 127.0.0.1:8080: {}\nUpstream TLS: {}    System proxy: {}",
                device_text,
                forward_text,
                if port_ok { "reachable" } else { "unreachable" },
                upstream_text,
                sys_text
            )
        } else {
            format!(
                "ADB：{}    转发：{}    本地端口 127.0.0.1:8080：{}\n上游 TLS：{}    系统代理：{}",
                device_text,
                forward_text,
                if port_ok { "可连接" } else { "不可连接" },
                upstream_text,
                sys_text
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
        if self.last_refresh.elapsed() >= Duration::from_secs(2) {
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
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    fn spawn_mock_proxy(response: Vec<u8>, extra_after_connect: Option<Vec<u8>>) -> (SocketAddr, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut req = Vec::new();
            let mut buf = [0u8; 512];
            stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            loop {
                match stream.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        req.extend_from_slice(&buf[..n]);
                        if req.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            let _ = stream.write_all(&response);
            let _ = stream.flush();
            if let Some(extra) = extra_after_connect {
                if !extra.is_empty() {
                    let mut hello = [0u8; 2048];
                    let _ = stream.read(&mut hello);
                    let _ = stream.write_all(&extra);
                    let _ = stream.flush();
                }
            }
        });
        (addr, handle)
    }

    #[test]
    fn rejects_connect_200_then_close() {
        let (addr, handle) = spawn_mock_proxy(
            b"HTTP/1.1 200 Connection established\r\n\r\n".to_vec(),
            None,
        );
        let err = check_proxy_tls(&addr, "mail.google.com", 443).unwrap_err();
        assert!(err.contains("TLS"), "unexpected error: {}", err);
        handle.join().unwrap();
    }

    #[test]
    fn rejects_connect_502() {
        let (addr, handle) = spawn_mock_proxy(
            b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n".to_vec(),
            None,
        );
        let err = check_proxy_tls(&addr, "mail.google.com", 443).unwrap_err();
        assert!(err.contains("502"), "unexpected error: {}", err);
        handle.join().unwrap();
    }

    #[test]
    fn accepts_real_looking_server_hello() {
        // TLS record header (handshake, TLS 1.2) + ServerHello message header.
        let hello_record = vec![
            0x16, 0x03, 0x03, 0x00, 0x04, 0x02, 0x00, 0x00, 0x00,
        ];
        let (addr, handle) = spawn_mock_proxy(
            b"HTTP/1.1 200 Connection established\r\nProxy-Agent: test\r\n\r\n".to_vec(),
            Some(hello_record),
        );
        check_proxy_tls(&addr, "mail.google.com", 443).unwrap();
        handle.join().unwrap();
    }

    #[test]
    fn client_hello_contains_sni() {
        let hello = build_tls_client_hello("mail.google.com");
        assert_eq!(hello[0], 0x16);
        assert!(hello.windows("mail.google.com".len()).any(|w| w == b"mail.google.com"));
    }

    #[test]
    fn backup_creates_expected_files() {
        let root = std::env::temp_dir().join(format!("pps-backup-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let info = create_network_backup_in(&root).unwrap();
        assert!(info.dir.join("internet-settings-values.txt").is_file());
        assert!(info.dir.join("network-config.txt").is_file());
        assert!(info.dir.join("restore.ps1").is_file());
        assert!(info.dir.join("restore.cmd").is_file());
        assert!(info.dir.join("README.txt").is_file());
        let ps1 = fs::read_to_string(info.dir.join("restore.ps1")).unwrap();
        assert!(!ps1.contains("__PROXY_"));
        assert!(ps1.contains("InternetSetOption"));
        let net = fs::read_to_string(info.dir.join("network-config.txt")).unwrap();
        assert!(net.contains("ipconfig /all"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn bundled_adb_assets_present() {
        assert!(BUNDLED_ADB_EXE.len() > 8_000_000);
        assert!(BUNDLED_ADB_WIN_API.len() > 50_000);
        assert!(BUNDLED_ADB_WIN_USB.len() > 50_000);
    }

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
    fn backup_prune_keeps_newest_and_deletes_oldest() {
        let root = std::env::temp_dir().join(format!("pps-prune-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        for name in [
            "backup-20260101-010101",
            "backup-20260102-010101",
            "backup-20260103-010101",
            "backup-20260104-010101",
        ] {
            fs::create_dir_all(root.join(name)).unwrap();
        }
        fs::create_dir_all(root.join("not-a-backup")).unwrap();
        fs::write(root.join("keep-me.txt"), b"x").unwrap();
        let report = prune_backups_in(&root, 2);
        assert_eq!(
            report.removed,
            vec!["backup-20260101-010101", "backup-20260102-010101"]
        );
        assert!(root.join("backup-20260103-010101").is_dir());
        assert!(root.join("backup-20260104-010101").is_dir());
        assert!(root.join("not-a-backup").is_dir());
        assert!(root.join("keep-me.txt").is_file());
        let _ = fs::remove_dir_all(&root);
    }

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