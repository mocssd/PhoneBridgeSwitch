use std::ffi::c_void;
use winreg::RegKey;
use winreg::enums::*;

use crate::settings::{clamp_port, tr, PORT_MAX, PORT_MIN};
use super::logging::short;

pub const BYPASS: &str = "<local>;127.0.0.1;localhost;10.*;172.16.*;172.17.*;172.18.*;172.19.*;172.20.*;172.21.*;172.22.*;172.23.*;172.24.*;172.25.*;172.26.*;172.27.*;172.28.*;172.29.*;172.30.*;172.31.*;192.168.*";
pub const INTERNET_SETTINGS_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";

pub fn proxy_addr_for_port(local_port: u16) -> String {
    format!("127.0.0.1:{}", clamp_port(local_port))
}

fn is_our_proxy_server(server: Option<&str>, local_port: u16) -> bool {
    server
        .map(str::trim)
        .map(|s| s == proxy_addr_for_port(local_port))
        .unwrap_or(false)
}

fn is_our_proxy_state(state: &ProxyBackup, local_port: u16) -> bool {
    state.proxy_enable == Some(1) && is_our_proxy_server(state.proxy_server.as_deref(), local_port)
}

/// True when the current Windows proxy still uses our address on `local_port`.
/// Used only for legacy pending-snapshot recovery, where no marker exists.
pub fn is_our_proxy_at(state: &ProxyBackup, local_port: u16) -> bool {
    is_our_proxy_state(state, clamp_port(local_port))
}

/// Only an explicitly recorded applied port may identify a system proxy as our
/// own residual. An address match alone is not proof: the user may have picked
/// the same local port for Clash/v2rayN or another proxy tool.
pub fn residual_ours_port(state: &ProxyBackup, applied_port: Option<u16>) -> Option<u16> {
    let port = applied_port?;
    if !(PORT_MIN..=PORT_MAX).contains(&port) {
        return None;
    }
    if state.proxy_enable == Some(1) && is_our_proxy_server(state.proxy_server.as_deref(), port) {
        Some(port)
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ProxyRestorePlan {
    Restore(ProxyBackup),
    ClearOurs,
    Noop,
}

pub fn plan_proxy_restore(
    backup: Option<&ProxyBackup>,
    current: &ProxyBackup,
    applied_port: Option<u16>,
) -> ProxyRestorePlan {
    match backup {
        Some(b) => ProxyRestorePlan::Restore(b.clone()),
        None => {
            if residual_ours_port(current, applied_port).is_some() {
                ProxyRestorePlan::ClearOurs
            } else {
                ProxyRestorePlan::Noop
            }
        }
    }
}

fn legacy_backup_effective(backup: &ProxyBackup, local_port: u16) -> ProxyBackup {
    let mut effective = backup.clone();
    if effective.proxy_enable == Some(1)
        && is_our_proxy_server(effective.proxy_server.as_deref(), local_port)
    {
        effective.proxy_enable = Some(0);
    }
    effective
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

pub fn set_system_proxy_ours(local_port: u16) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey_with_flags(INTERNET_SETTINGS_KEY, KEY_READ | KEY_SET_VALUE)
        .map_err(|e| format!("打开注册表写入失败: {}", e))?;
    key.set_value("ProxyEnable", &1u32)
        .map_err(|e| format!("写入 ProxyEnable 失败: {}", e))?;
    key.set_value("ProxyServer", &proxy_addr_for_port(local_port))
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

pub fn restore_proxy_settings(backup: Option<&ProxyBackup>, applied_port: Option<u16>) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey_with_flags(INTERNET_SETTINGS_KEY, KEY_READ | KEY_SET_VALUE)
        .map_err(|e| format!("打开注册表写入失败: {}", e))?;
    let current = read_proxy_state().unwrap_or_default();
    match plan_proxy_restore(backup, &current, applied_port) {
        ProxyRestorePlan::Restore(b) => {
            // Restore the original snapshot verbatim, even if it happened to
            // point at the same 127.0.0.1:<port> address we used. Write
            // ProxyEnable last so a partial failure never looks like "user
            // disabled the proxy" while our server/override are still pending.
            restore_string(&key, "ProxyServer", b.proxy_server.as_deref())?;
            restore_string(&key, "ProxyOverride", b.proxy_override.as_deref())?;
            restore_string(&key, "AutoConfigURL", b.auto_config_url.as_deref())?;
            restore_u32(&key, "ProxyEnable", b.proxy_enable)?;
        }
        ProxyRestorePlan::ClearOurs => {
            restore_string(&key, "ProxyServer", None)?;
            restore_string(&key, "ProxyOverride", None)?;
            restore_u32(&key, "ProxyEnable", Some(0))?;
        }
        ProxyRestorePlan::Noop => {}
    }
    refresh_wininet();
    Ok(())
}

/// Legacy v1.5.0-and-earlier recovery semantics for state files without an
/// `applied_local_port` marker. Kept only for one-time crash recovery of old
/// state; new states always use `restore_proxy_settings` with a marker.
pub fn restore_proxy_settings_legacy(
    backup: Option<&ProxyBackup>,
    local_port: u16,
) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey_with_flags(INTERNET_SETTINGS_KEY, KEY_READ | KEY_SET_VALUE)
        .map_err(|e| format!("打开注册表写入失败: {}", e))?;
    match backup {
        Some(b) => {
            let effective = legacy_backup_effective(b, local_port);
            restore_string(&key, "ProxyServer", effective.proxy_server.as_deref())?;
            restore_string(&key, "ProxyOverride", effective.proxy_override.as_deref())?;
            restore_string(&key, "AutoConfigURL", effective.auto_config_url.as_deref())?;
            restore_u32(&key, "ProxyEnable", effective.proxy_enable)?;
        }
        None => {
            let current = read_proxy_state().unwrap_or_default();
            if is_our_proxy_state(&current, local_port) {
                restore_string(&key, "ProxyServer", None)?;
                restore_string(&key, "ProxyOverride", None)?;
                restore_u32(&key, "ProxyEnable", Some(0))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ours_proxy_address_matches_only_configured_port() {
        assert!(is_our_proxy_server(Some("127.0.0.1:8080"), 8080));
        assert!(is_our_proxy_server(Some(" 127.0.0.1:18080 "), 18080));
        assert!(!is_our_proxy_server(Some("127.0.0.1:8081"), 8080));
        assert!(!is_our_proxy_server(Some("127.0.0.1:7890"), 8080));
        assert!(!is_our_proxy_server(None, 8080));

        let mut state = ProxyBackup {
            proxy_enable: Some(1),
            proxy_server: Some("127.0.0.1:18080".to_string()),
            ..ProxyBackup::default()
        };
        assert!(is_our_proxy_state(&state, 18080));
        assert!(!is_our_proxy_state(&state, 8080));
        state.proxy_enable = Some(0);
        assert!(!is_our_proxy_state(&state, 18080));
    }

    #[test]
    fn residual_proxy_requires_applied_marker() {
        let mut state = ProxyBackup {
            proxy_enable: Some(1),
            proxy_server: Some("127.0.0.1:7890".to_string()),
            ..ProxyBackup::default()
        };
        assert_eq!(residual_ours_port(&state, None), None);
        assert_eq!(residual_ours_port(&state, Some(18080)), None);
        assert_eq!(residual_ours_port(&state, Some(7890)), Some(7890));

        state.proxy_server = Some("127.0.0.1:18080".to_string());
        assert_eq!(residual_ours_port(&state, Some(18080)), Some(18080));
        // Changing the settings port does not hide a residual on the old port.
        assert_eq!(residual_ours_port(&state, Some(18080)), Some(18080));
        assert_eq!(residual_ours_port(&state, Some(18081)), None);

        state.proxy_enable = Some(0);
        assert_eq!(residual_ours_port(&state, Some(18080)), None);
        assert_eq!(residual_ours_port(&state, Some(0)), None);
    }

    #[test]
    fn restore_keeps_user_proxy_same_port() {
        let original = ProxyBackup {
            proxy_enable: Some(1),
            proxy_server: Some("127.0.0.1:18080".to_string()),
            proxy_override: Some("<local>".to_string()),
            auto_config_url: None,
        };
        let current = original.clone();

        // New rule: a real snapshot is written back verbatim, even on the same port.
        assert_eq!(
            plan_proxy_restore(Some(&original), &current, Some(18080)),
            ProxyRestorePlan::Restore(original.clone())
        );
        // Without a backup only an explicitly marked address is cleared.
        assert_eq!(
            plan_proxy_restore(None, &current, Some(18080)),
            ProxyRestorePlan::ClearOurs
        );
        assert_eq!(
            plan_proxy_restore(None, &current, None),
            ProxyRestorePlan::Noop
        );
        assert_eq!(
            plan_proxy_restore(None, &current, Some(18081)),
            ProxyRestorePlan::Noop
        );

        // Legacy state migration retains the old heuristic only for old files.
        assert_eq!(legacy_backup_effective(&original, 18080).proxy_enable, Some(0));
        assert_eq!(legacy_backup_effective(&original, 8080).proxy_enable, Some(1));
    }
}

