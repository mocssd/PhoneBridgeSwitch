use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};
use std::os::windows::process::CommandExt;

use crate::settings::{current_settings, tr};
use super::logging::{backups_root, now_full, now_stamp, short, CREATE_NO_WINDOW};
use super::proxy::{read_proxy_state, ProxyBackup};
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
