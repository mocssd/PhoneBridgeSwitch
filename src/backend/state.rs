use std::fs;
use std::path::PathBuf;

use super::logging::app_data_dir;
use super::proxy::ProxyBackup;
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

