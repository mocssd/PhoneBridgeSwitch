use std::fs;
use std::path::PathBuf;

use crate::settings::{clamp_port, DEFAULT_PORT, PORT_MAX, PORT_MIN};
use super::logging::app_data_dir;
use super::proxy::ProxyBackup;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveForward {
    pub serial: String,
    pub local_port: u16,
    pub remote_port: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoadedState {
    pub enabled: bool,
    pub backup: Option<ProxyBackup>,
    pub active: Option<ActiveForward>,
    /// Port successfully written to the Windows system proxy by this app.
    /// `None` means no marker (never applied, already restored, or legacy state).
    pub applied_port: Option<u16>,
}

impl Default for LoadedState {
    fn default() -> Self {
        Self {
            enabled: false,
            backup: None,
            active: None,
            applied_port: None,
        }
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

fn render_state_text(
    enabled: bool,
    backup: Option<&ProxyBackup>,
    active: Option<&ActiveForward>,
    applied_port: Option<u16>,
) -> String {
    let mut out = String::new();
    out.push_str(&format!("enabled={}\n", if enabled { 1 } else { 0 }));
    let applied_text = applied_port
        .filter(|p| (PORT_MIN..=PORT_MAX).contains(p))
        .map(|p| p.to_string())
        .unwrap_or_else(|| "0".to_string());
    out.push_str(&format!("applied_local_port={}\n", applied_text));
    // Keep the original proxy snapshot even when `enabled=0`: a failed
    // restoration leaves the marker pending so the next launch can retry with
    // the exact pre-enable snapshot instead of only clearing to direct.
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
    // Keep the active target while a pending backup exists so a failed legacy
    // restoration can retry the exact serial/local port on the next launch.
    if enabled || backup.is_some() {
        if let Some(a) = active {
            out.push_str(&format!(
                "active_serial_hex={}\n",
                hex_encode(&a.serial)
            ));
            out.push_str(&format!("active_local_port={}\n", clamp_port(a.local_port)));
            out.push_str(&format!(
                "active_remote_port={}\n",
                clamp_port(a.remote_port)
            ));
        }
    }
    out
}

fn parse_state_text(text: &str) -> LoadedState {
    let mut enabled = false;
    let mut b = ProxyBackup::default();
    let mut any_backup = false;
    let mut active_serial: Option<String> = None;
    let mut active_local: Option<u16> = None;
    let mut active_remote: Option<u16> = None;
    let mut applied_port: Option<u16> = None;

    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim();
        match k.trim() {
            "enabled" => enabled = v == "1",
            "backup_enable" => {
                any_backup = true;
                b.proxy_enable = if v == "none" {
                    None
                } else {
                    v.parse::<u32>().ok()
                };
            }
            "backup_server" => {
                any_backup = true;
                b.proxy_server = decode_opt(v);
            }
            "backup_override" => {
                any_backup = true;
                b.proxy_override = decode_opt(v);
            }
            "backup_auto_config_url" => {
                any_backup = true;
                b.auto_config_url = decode_opt(v);
            }
            "active_serial_hex" => {
                active_serial = hex_decode(v);
            }
            "active_local_port" => {
                if let Ok(n) = v.parse::<u16>() {
                    active_local = Some(clamp_port(n));
                }
            }
            "active_remote_port" => {
                if let Ok(n) = v.parse::<u16>() {
                    active_remote = Some(clamp_port(n));
                }
            }
            "applied_local_port" => {
                applied_port = v
                    .parse::<u16>()
                    .ok()
                    .filter(|p| (PORT_MIN..=PORT_MAX).contains(p));
            }
            _ => {}
        }
    }

    let any_active = active_serial.is_some() || active_local.is_some() || active_remote.is_some();
    let active = if any_active {
        Some(ActiveForward {
            serial: active_serial.unwrap_or_default(),
            local_port: active_local.unwrap_or(DEFAULT_PORT),
            remote_port: active_remote.unwrap_or(DEFAULT_PORT),
        })
    } else {
        None
    };

    if !enabled {
        return LoadedState {
            enabled: false,
            backup: if any_backup { Some(b) } else { None },
            // Preserve the recovery target only alongside a pending snapshot;
            // stale active lines without a snapshot are ignored.
            active: if any_backup { active } else { None },
            applied_port,
        };
    }
    LoadedState {
        enabled: true,
        backup: if any_backup { Some(b) } else { None },
        active,
        applied_port,
    }
}

pub fn save_state(
    enabled: bool,
    backup: Option<&ProxyBackup>,
    active: Option<&ActiveForward>,
    applied_port: Option<u16>,
) -> Result<(), String> {
    let out = render_state_text(enabled, backup, active, applied_port);
    fs::write(state_file(), out).map_err(|e| format!("写入状态文件失败: {}", e))
}

pub fn load_state() -> LoadedState {
    let path = state_file();
    let Ok(text) = fs::read_to_string(path) else {
        return LoadedState::default();
    };
    parse_state_text(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_forward_roundtrip_and_legacy_state() {
        let backup = ProxyBackup {
            proxy_enable: Some(1),
            proxy_server: Some("127.0.0.1:7890".to_string()),
            proxy_override: Some("<local>".to_string()),
            auto_config_url: None,
        };
        let active = ActiveForward {
            serial: "192.168.1.20:5555".to_string(),
            local_port: 18080,
            remote_port: 8888,
        };
        let text = render_state_text(true, Some(&backup), Some(&active), Some(18080));
        let parsed = parse_state_text(&text);
        assert!(parsed.enabled);
        assert_eq!(parsed.backup, Some(backup));
        assert_eq!(parsed.active, Some(active));
        assert_eq!(parsed.applied_port, Some(18080));

        // Old state.cfg written before module A has no active_* keys.
        let legacy = "\
enabled=1
backup_enable=1
backup_server=hex:3132372e302e302e313a37383930
backup_override=hex:3c6c6f63616c3e
backup_auto_config_url=none
";
        let parsed = parse_state_text(legacy);
        assert!(parsed.enabled);
        assert!(parsed.backup.is_some());
        assert_eq!(parsed.active, None);
        assert_eq!(parsed.applied_port, None);

        let disabled = "\
enabled=0
active_serial_hex=524b31
active_local_port=18080
";
        let parsed = parse_state_text(disabled);
        assert!(!parsed.enabled);
        assert_eq!(parsed.backup, None);
        assert_eq!(parsed.active, None);
    }

    #[test]
    fn state_applied_local_port_roundtrip_and_legacy() {
        let rendered = render_state_text(false, None, None, Some(18080));
        assert!(rendered.contains("applied_local_port=18080"));
        let parsed = parse_state_text(&rendered);
        assert!(!parsed.enabled);
        assert_eq!(parsed.applied_port, Some(18080));

        let cleared = render_state_text(false, None, None, None);
        assert!(cleared.contains("applied_local_port=0"));
        assert_eq!(parse_state_text(&cleared).applied_port, None);

        let legacy = "enabled=1\nbackup_enable=0\n";
        assert_eq!(parse_state_text(legacy).applied_port, None);

        let invalid = "enabled=0\napplied_local_port=80\n";
        assert_eq!(parse_state_text(invalid).applied_port, None);
    }

    #[test]
    fn pending_backup_survives_disabled_state_for_restore_retry() {
        let backup = ProxyBackup {
            proxy_enable: Some(1),
            proxy_server: Some("127.0.0.1:7890".to_string()),
            proxy_override: Some("<local>".to_string()),
            auto_config_url: Some("http://127.0.0.1/pac".to_string()),
        };
        let text = render_state_text(false, Some(&backup), None, Some(18080));
        let parsed = parse_state_text(&text);
        assert!(!parsed.enabled);
        assert_eq!(parsed.backup, Some(backup));
        assert_eq!(parsed.active, None);
        assert_eq!(parsed.applied_port, Some(18080));
    }

    #[test]
    fn pending_backup_and_active_survive_disabled_legacy_retry() {
        let backup = ProxyBackup {
            proxy_enable: Some(1),
            proxy_server: Some("127.0.0.1:7890".to_string()),
            proxy_override: Some("<local>".to_string()),
            auto_config_url: None,
        };
        let active = ActiveForward {
            serial: "RK1".to_string(),
            local_port: 18081,
            remote_port: 9000,
        };
        let text = render_state_text(false, Some(&backup), Some(&active), None);
        assert!(text.contains("active_local_port=18081"));
        let parsed = parse_state_text(&text);
        assert!(!parsed.enabled);
        assert_eq!(parsed.backup, Some(backup));
        assert_eq!(parsed.active, Some(active));
        assert_eq!(parsed.applied_port, None);
    }

    #[test]
    fn state_invalid_active_ports_fall_back_to_default() {
        let text = "\
enabled=1
active_serial_hex=524b31
active_local_port=0
active_remote_port=0
";
        let parsed = parse_state_text(text);
        let active = parsed.active.expect("active forward");
        assert_eq!(active.local_port, DEFAULT_PORT);
        assert_eq!(active.remote_port, DEFAULT_PORT);
    }
}
