use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::backend::app_data_dir;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Zh = 0,
    En = 1,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeMode {
    Light = 0,
    Dark = 1,
}

static LANG: AtomicU8 = AtomicU8::new(0);
static THEME_MODE: AtomicU8 = AtomicU8::new(0);

pub const LOG_KEEP_DEFAULT: u32 = 3;
pub const LOG_KEEP_MIN: u32 = 1;
pub const LOG_KEEP_MAX: u32 = 50;
pub const BACKUP_KEEP_DEFAULT: u32 = 5;
pub const BACKUP_KEEP_MIN: u32 = 1;
pub const BACKUP_KEEP_MAX: u32 = 100;
pub const DEFAULT_PORT: u16 = 8080;
pub const PORT_MIN: u16 = 1024;
pub const PORT_MAX: u16 = 65535;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSettings {
    pub language: Lang,
    pub theme: ThemeMode,
    pub username: String,
    pub password_salt: String,
    pub password_hash: String,
    pub legal_accepted: bool,
    /// Total number of log files to keep, including the active log.
    pub log_keep: u32,
    /// Number of backup-* folders to keep under backups\.
    pub backup_keep: u32,
    /// Preferred ADB device serial; empty means auto-select the first online device.
    pub adb_serial: String,
    /// Local 127.0.0.1 port that ADB forwards to this PC.
    pub local_port: u16,
    /// HTTP proxy port reported by Every Proxy on the phone.
    pub remote_port: u16,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: Lang::Zh,
            theme: ThemeMode::Light,
            username: "admin".to_string(),
            password_salt: String::new(),
            password_hash: String::new(),
            legal_accepted: false,
            log_keep: LOG_KEEP_DEFAULT,
            backup_keep: BACKUP_KEEP_DEFAULT,
            adb_serial: String::new(),
            local_port: DEFAULT_PORT,
            remote_port: DEFAULT_PORT,
        }
    }
}

pub fn clamp_log_keep(v: u32) -> u32 {
    v.clamp(LOG_KEEP_MIN, LOG_KEEP_MAX)
}

pub fn clamp_backup_keep(v: u32) -> u32 {
    v.clamp(BACKUP_KEEP_MIN, BACKUP_KEEP_MAX)
}

/// Ports outside the unprivileged range fall back to the default 8080.
pub fn clamp_port(v: u16) -> u16 {
    if (PORT_MIN..=PORT_MAX).contains(&v) {
        v
    } else {
        DEFAULT_PORT
    }
}

/// Parse a user-entered port, returning None unless it is an integer in 1024–65535.
pub fn parse_port_text(text: &str) -> Option<u16> {
    let v = text.trim().parse::<u16>().ok()?;
    if (PORT_MIN..=PORT_MAX).contains(&v) {
        Some(v)
    } else {
        None
    }
}

/// ADB serials are command-line arguments; keep them short and whitespace-free.
pub fn normalize_adb_serial(text: &str) -> String {
    let s = text.trim();
    if s.is_empty()
        || s.len() > 128
        || s.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        String::new()
    } else {
        s.to_string()
    }
}

pub fn local_proxy_addr() -> String {
    format!("127.0.0.1:{}", current_settings().local_port)
}

pub fn local_proxy_url() -> String {
    format!("http://{}", local_proxy_addr())
}

static SETTINGS: OnceLock<Mutex<AppSettings>> = OnceLock::new();

fn settings_cell() -> &'static Mutex<AppSettings> {
    SETTINGS.get_or_init(|| Mutex::new(AppSettings::default()))
}

pub fn current_lang() -> Lang {
    if LANG.load(Ordering::Relaxed) == 1 {
        Lang::En
    } else {
        Lang::Zh
    }
}

pub fn is_en() -> bool {
    current_lang() == Lang::En
}

pub fn set_lang(lang: Lang) {
    LANG.store(lang as u8, Ordering::Relaxed);
}

pub fn theme_mode() -> ThemeMode {
    if THEME_MODE.load(Ordering::Relaxed) == 1 {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    }
}

pub fn set_theme_mode(mode: ThemeMode) {
    THEME_MODE.store(mode as u8, Ordering::Relaxed);
}

/// Translate a Chinese / English pair according to the active UI language.
pub fn tr(zh: &str, en: &str) -> String {
    if is_en() {
        en.to_string()
    } else {
        zh.to_string()
    }
}

/// Static string variant of `tr`.
pub fn trs(zh: &'static str, en: &'static str) -> &'static str {
    if is_en() {
        en
    } else {
        zh
    }
}

pub fn settings_path() -> PathBuf {
    app_data_dir().join("settings.ini")
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if s.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let chars: Vec<char> = s.chars().collect();
    for pair in chars.chunks(2) {
        let hi = pair[0].to_digit(16)?;
        let lo = pair[1].to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
    }
    Some(out)
}

fn encode_text(s: &str) -> String {
    hex_encode(s.as_bytes())
}

fn decode_text(s: &str) -> Option<String> {
    let bytes = hex_decode(s)?;
    String::from_utf8(bytes).ok()
}

fn parse_settings_text(text: &str) -> AppSettings {
    let mut out = AppSettings::default();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let k = k.trim();
        let v = v.trim();
        match k {
            "language" => {
                out.language = if v.eq_ignore_ascii_case("en") {
                    Lang::En
                } else {
                    Lang::Zh
                };
            }
            "theme" => {
                out.theme = if v.eq_ignore_ascii_case("dark") {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                };
            }
            "username_hex" => {
                if let Some(s) = decode_text(v) {
                    out.username = s;
                }
            }
            "password_salt" => out.password_salt = v.to_string(),
            "password_hash" => out.password_hash = v.to_string(),
            "legal_accepted" => out.legal_accepted = v == "1" || v.eq_ignore_ascii_case("true"),
            "log_keep" => {
                if let Ok(n) = v.parse::<u32>() {
                    out.log_keep = clamp_log_keep(n);
                }
            }
            "backup_keep" => {
                if let Ok(n) = v.parse::<u32>() {
                    out.backup_keep = clamp_backup_keep(n);
                }
            }
            "adb_serial_hex" => {
                out.adb_serial = decode_text(v)
                    .map(|s| normalize_adb_serial(&s))
                    .unwrap_or_default();
            }
            "local_port" => {
                out.local_port = v
                    .parse::<u16>()
                    .map(clamp_port)
                    .unwrap_or(DEFAULT_PORT);
            }
            "remote_port" => {
                out.remote_port = v
                    .parse::<u16>()
                    .map(clamp_port)
                    .unwrap_or(DEFAULT_PORT);
            }
            // Unknown keys (including legacy update_url_hex) are intentionally ignored.
            _ => {}
        }
    }
    if out.username.trim().is_empty() {
        out.username = "admin".to_string();
    }
    out
}

pub fn load_settings_file() -> AppSettings {
    fs::read_to_string(settings_path())
        .map(|text| parse_settings_text(&text))
        .unwrap_or_default()
}

fn render_settings_text(s: &AppSettings) -> String {
    let mut body = String::new();
    body.push_str("# PhoneBridgeSwitch local settings (never uploaded)\n");
    body.push_str("version=1\n");
    body.push_str(&format!(
        "language={}\n",
        if s.language == Lang::En { "en" } else { "zh" }
    ));
    body.push_str(&format!(
        "theme={}\n",
        if s.theme == ThemeMode::Dark {
            "dark"
        } else {
            "light"
        }
    ));
    body.push_str(&format!("username_hex={}\n", encode_text(&s.username)));
    body.push_str(&format!("password_salt={}\n", s.password_salt));
    body.push_str(&format!("password_hash={}\n", s.password_hash));
    body.push_str(&format!("log_keep={}\n", clamp_log_keep(s.log_keep)));
    body.push_str(&format!("backup_keep={}\n", clamp_backup_keep(s.backup_keep)));
    body.push_str(&format!(
        "legal_accepted={}\n",
        if s.legal_accepted { 1 } else { 0 }
    ));
    body.push_str(&format!(
        "adb_serial_hex={}\n",
        encode_text(&normalize_adb_serial(&s.adb_serial))
    ));
    body.push_str(&format!("local_port={}\n", clamp_port(s.local_port)));
    body.push_str(&format!("remote_port={}\n", clamp_port(s.remote_port)));
    body
}

pub fn save_settings_file(s: &AppSettings) -> Result<(), String> {
    let dir = app_data_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("创建配置目录失败: {}", e))?;
    let body = render_settings_text(s);
    let path = settings_path();
    let tmp = dir.join("settings.ini.tmp");
    fs::write(&tmp, body.as_bytes()).map_err(|e| format!("写入临时配置失败: {}", e))?;
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&tmp, &path).map_err(|e| format!("保存配置文件失败: {}", e))
}

/// Load persisted settings into the process-wide state (called once at startup).
pub fn init_settings() {
    let s = load_settings_file();
    set_lang(s.language);
    set_theme_mode(s.theme);
    if let Ok(mut guard) = settings_cell().lock() {
        *guard = s;
    }
}

pub fn current_settings() -> AppSettings {
    settings_cell()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

/// Persist and apply settings to the process-wide language/theme state.
pub fn apply_settings(s: &AppSettings) -> Result<(), String> {
    save_settings_file(s)?;
    set_lang(s.language);
    set_theme_mode(s.theme);
    if let Ok(mut guard) = settings_cell().lock() {
        *guard = s.clone();
    }
    Ok(())
}

pub fn has_password(s: &AppSettings) -> bool {
    !s.password_hash.is_empty() && !s.password_salt.is_empty()
}

fn hash_password(salt_hex: &str, plain: &str) -> String {
    let salt = hex_decode(salt_hex).unwrap_or_default();
    let mut data = salt;
    data.extend_from_slice(plain.as_bytes());
    hex_encode(&sha256(&data))
}

fn random_salt() -> [u8; 16] {
    let mut state = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9e3779b97f4a7c15)
        ^ ((std::process::id() as u64) << 17)
        ^ (&LANG as *const _ as u64);
    if state == 0 {
        state = 0x9e3779b97f4a7c15;
    }
    let mut out = [0u8; 16];
    for chunk in out.chunks_mut(8) {
        // xorshift64*
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        let val = state.wrapping_mul(0x2545F4914F6CDD1D);
        let bytes = val.to_le_bytes();
        chunk.copy_from_slice(&bytes[..chunk.len()]);
    }
    out
}

pub fn set_password(s: &mut AppSettings, plain: &str) {
    let salt = random_salt();
    let salt_hex = hex_encode(&salt);
    let hash = hash_password(&salt_hex, plain);
    s.password_salt = salt_hex;
    s.password_hash = hash;
}

pub fn clear_password(s: &mut AppSettings) {
    s.password_salt.clear();
    s.password_hash.clear();
}

pub fn verify_login(s: &AppSettings, username: &str, plain: &str) -> bool {
    if !has_password(s) {
        return true;
    }
    if username.trim() != s.username.trim() {
        return false;
    }
    let candidate = hash_password(&s.password_salt, plain);
    let a = candidate.as_bytes();
    let b = s.password_hash.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

// ---------------------------------------------------------------------------
// Minimal SHA-256 (no external crate needed)
// ---------------------------------------------------------------------------

const K256: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K256[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(
            hex_encode(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex_encode(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn password_roundtrip() {
        let mut s = AppSettings::default();
        assert!(!has_password(&s));
        set_password(&mut s, "p@ssw0rd");
        assert!(has_password(&s));
        assert!(verify_login(&s, "admin", "p@ssw0rd"));
        assert!(!verify_login(&s, "admin", "wrong"));
        assert!(!verify_login(&s, "other", "p@ssw0rd"));
        clear_password(&mut s);
        assert!(!has_password(&s));
    }

    #[test]
    fn limits_default_and_clamp() {
        let s = AppSettings::default();
        assert_eq!(s.log_keep, 3);
        assert_eq!(s.backup_keep, 5);
        assert_eq!(s.adb_serial, "");
        assert_eq!(s.local_port, DEFAULT_PORT);
        assert_eq!(s.remote_port, DEFAULT_PORT);
        assert_eq!(clamp_log_keep(0), LOG_KEEP_MIN);
        assert_eq!(clamp_log_keep(999), LOG_KEEP_MAX);
        assert_eq!(clamp_backup_keep(0), BACKUP_KEEP_MIN);
        assert_eq!(clamp_backup_keep(999), BACKUP_KEEP_MAX);
        assert_eq!(clamp_port(0), DEFAULT_PORT);
        assert_eq!(clamp_port(1023), DEFAULT_PORT);
        assert_eq!(clamp_port(PORT_MIN), PORT_MIN);
        assert_eq!(clamp_port(PORT_MAX), PORT_MAX);
        assert_eq!(parse_port_text(" 18080 "), Some(18080));
        assert_eq!(parse_port_text("1023"), None);
        assert_eq!(parse_port_text("65536"), None);
        assert_eq!(parse_port_text("abc"), None);
    }

    #[test]
    fn device_and_ports_roundtrip_and_legacy_defaults() {
        let text = "\
adb_serial_hex=524b313233343536
local_port=18080
remote_port=8888
";
        let parsed = parse_settings_text(text);
        assert_eq!(parsed.adb_serial, "RK123456");
        assert_eq!(parsed.local_port, 18080);
        assert_eq!(parsed.remote_port, 8888);
        let rendered = render_settings_text(&parsed);
        assert!(rendered.contains("adb_serial_hex=524b313233343536"));
        assert!(rendered.contains("local_port=18080"));
        assert!(rendered.contains("remote_port=8888"));

        let reparsed = parse_settings_text(&rendered);
        assert_eq!(reparsed.adb_serial, parsed.adb_serial);
        assert_eq!(reparsed.local_port, 18080);
        assert_eq!(reparsed.remote_port, 8888);

        let clamped = parse_settings_text("local_port=80\nremote_port=70000\n");
        assert_eq!(clamped.local_port, DEFAULT_PORT);
        assert_eq!(clamped.remote_port, DEFAULT_PORT);

        let legacy = parse_settings_text("language=zh\nlog_keep=4\n");
        assert_eq!(legacy.adb_serial, "");
        assert_eq!(legacy.local_port, DEFAULT_PORT);
        assert_eq!(legacy.remote_port, DEFAULT_PORT);
    }

    #[test]
    fn legal_acceptance_defaults_false_and_persists() {
        let default = AppSettings::default();
        assert!(!default.legal_accepted);
        assert!(render_settings_text(&default).contains("legal_accepted=0"));

        let accepted = parse_settings_text("legal_accepted=1\n");
        assert!(accepted.legal_accepted);
        assert!(render_settings_text(&accepted).contains("legal_accepted=1"));

        let rejected = parse_settings_text("legal_accepted=0\n");
        assert!(!rejected.legal_accepted);
    }

    #[test]
    fn legacy_update_url_is_ignored_and_not_persisted() {
        let legacy = "\
language=en
theme=dark
username_hex=74657374
log_keep=7
backup_keep=9
update_url_hex=68747470733a2f2f6576696c2e6578616d706c652f7570646174652e6a736f6e
legal_accepted=1
";
        let parsed = parse_settings_text(legacy);
        assert_eq!(parsed.language, Lang::En);
        assert_eq!(parsed.theme, ThemeMode::Dark);
        assert_eq!(parsed.username, "test");
        assert_eq!(parsed.log_keep, 7);
        assert_eq!(parsed.backup_keep, 9);
        let rendered = render_settings_text(&parsed);
        assert!(!rendered.contains("update_url"));
        assert!(rendered.contains("language=en"));
        assert!(rendered.contains("log_keep=7"));
    }
}