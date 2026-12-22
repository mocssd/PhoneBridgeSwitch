use std::cmp::Ordering;
use std::ptr;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};

pub const DEFAULT_UPDATE_URL: &str =
    "https://raw.githubusercontent.com/mocssd/PhoneBridgeSwitch/main/update.json";
pub const REPO_URL: &str = "https://github.com/mocssd/PhoneBridgeSwitch";
pub const RELEASES_URL: &str = "https://github.com/mocssd/PhoneBridgeSwitch/releases";
const MAX_MANIFEST_BYTES: usize = 512 * 1024;
const ALLOWED_DOWNLOAD_PATH_PREFIX: &str = "/mocssd/phonebridgeswitch/";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateCheck {
    pub current: String,
    pub latest: String,
    pub newer: bool,
    pub url: String,
    pub notes: String,
    pub sha256: String,
}

// ---------------------------------------------------------------------------
// Version comparison
// ---------------------------------------------------------------------------

pub fn parse_version(s: &str) -> Option<Vec<u64>> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    if s.is_empty() {
        return None;
    }
    let core = s.split(['-', '+']).next().unwrap_or(s);
    let mut parts = Vec::new();
    for p in core.split('.') {
        if p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        parts.push(p.parse::<u64>().ok()?);
    }
    Some(parts)
}

/// `Some(true)` when `latest` is a newer dotted numeric version than `current`.
pub fn version_is_newer(latest: &str, current: &str) -> Option<bool> {
    let a = parse_version(latest)?;
    let b = parse_version(current)?;
    let n = a.len().max(b.len());
    for i in 0..n {
        let av = *a.get(i).unwrap_or(&0);
        let bv = *b.get(i).unwrap_or(&0);
        match av.cmp(&bv) {
            Ordering::Equal => continue,
            other => return Some(other == Ordering::Greater),
        }
    }
    Some(false)
}

// ---------------------------------------------------------------------------
// Manifest parsing (small JSON / key=value reader, no external crates)
// ---------------------------------------------------------------------------

fn parse_hex4(s: &str) -> Option<u32> {
    if s.len() != 4 || !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(s, 16).ok()
}

fn unescape_json(raw: &str) -> Result<String, String> {
    let mut out = String::new();
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c != '\\' {
            out.push(c);
            i += 1;
            continue;
        }
        i += 1;
        if i >= chars.len() {
            return Err("更新清单 JSON 转义不完整".to_string());
        }
        match chars[i] {
            '"' => out.push('"'),
            '\\' => out.push('\\'),
            '/' => out.push('/'),
            'b' => out.push('\u{0008}'),
            'f' => out.push('\u{000c}'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'u' => {
                if i + 4 >= chars.len() {
                    return Err("更新清单 JSON Unicode 转义不完整".to_string());
                }
                let hex: String = chars[i + 1..i + 5].iter().collect();
                let code = parse_hex4(&hex).ok_or_else(|| "更新清单 JSON Unicode 转义无效".to_string())?;
                i += 4;
                if (0xD800..=0xDBFF).contains(&code) {
                    // Surrogate pair: \uD83D\uDE00
                    if i + 6 < chars.len() && chars[i + 1] == '\\' && chars[i + 2] == 'u' {
                        let hex2: String = chars[i + 3..i + 7].iter().collect();
                        if let Some(low) = parse_hex4(&hex2) {
                            if (0xDC00..=0xDFFF).contains(&low) {
                                let cp = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                if let Some(ch) = char::from_u32(cp) {
                                    out.push(ch);
                                    // i currently points at the last hex digit of
                                    // the high surrogate; skip past the low one.
                                    i += 6;
                                    continue;
                                }
                            }
                        }
                    }
                    out.push('\u{FFFD}');
                } else if let Some(ch) = char::from_u32(code) {
                    out.push(ch);
                } else {
                    out.push('\u{FFFD}');
                }
            }
            other => {
                // Unknown escape: keep the escaped character conservatively.
                out.push(other);
            }
        }
        i += 1;
    }
    Ok(out)
}

fn json_string_field(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\"", key);
    let bytes = text.as_bytes();
    let mut from = 0usize;
    while let Some(rel) = text[from..].find(&needle) {
        let mut i = from + rel + needle.len();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b':' {
            from += rel + needle.len();
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'"' {
            return None;
        }
        let start = i + 1;
        let mut j = start;
        let mut escaped = false;
        while j < bytes.len() {
            let b = bytes[j];
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                let raw = &text[start..j];
                return unescape_json(raw).ok();
            }
            j += 1;
        }
        return None;
    }
    None
}

fn first_field(get: &dyn Fn(&str) -> Option<String>, keys: &[&str]) -> String {
    for k in keys {
        if let Some(v) = get(k) {
            let v = v.trim().to_string();
            if !v.is_empty() {
                return v;
            }
        }
    }
    String::new()
}

fn parse_manifest_fields(text: &str) -> (String, String, String, String) {
    let body = text.trim_start_matches('\u{feff}').trim();
    if body.starts_with('{') {
        let get = |k: &str| json_string_field(body, k);
        (
            first_field(&get, &["version", "tag_name"]),
            first_field(&get, &["download_url", "html_url", "url"]),
            first_field(&get, &["notes", "body"]),
            first_field(&get, &["sha256"]),
        )
    } else {
        let mut kv = std::collections::HashMap::<String, String>::new();
        for line in body.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            kv.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
        let get = |k: &str| kv.get(k).cloned();
        (
            first_field(&get, &["version"]),
            first_field(&get, &["download_url", "url"]),
            first_field(&get, &["notes"]),
            first_field(&get, &["sha256"]),
        )
    }
}

pub fn is_allowed_download_url(url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() || url.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return false;
    }
    let Ok(parsed) = parse_http_url(url) else {
        return false;
    };
    if !parsed.https || parsed.port != 443 || !parsed.host.eq_ignore_ascii_case("github.com") {
        return false;
    }
    if parsed.path.contains(['#', '\\']) {
        return false;
    }
    let path_no_query = parsed.path.split('?').next().unwrap_or(&parsed.path);
    let lower = path_no_query.to_ascii_lowercase();
    if lower.contains('%') {
        return false;
    }
    if path_no_query
        .split('/')
        .any(|segment| segment == "." || segment == "..")
    {
        return false;
    }
    lower.starts_with(ALLOWED_DOWNLOAD_PATH_PREFIX)
}

/// Links the update notice is allowed to open in the default browser.
/// Besides release asset URLs, the project repository and release pages are
/// accepted; anything outside the project's GitHub namespace is rejected.
pub fn is_allowed_update_link(url: &str) -> bool {
    let url = url.trim();
    url.trim_end_matches('/').eq_ignore_ascii_case(REPO_URL) || is_allowed_download_url(url)
}

fn parse_manifest(current: &str, text: &str) -> Result<UpdateCheck, String> {
    let (latest, url, notes, sha256) = parse_manifest_fields(text);
    if latest.is_empty() {
        return Err("更新清单缺少 version 字段（或 GitHub 的 tag_name）".to_string());
    }
    if parse_version(&latest).is_none() {
        return Err(format!("更新清单中的版本号无效: {}", latest));
    }
    if !url.is_empty() && !is_allowed_download_url(&url) {
        return Err("更新清单中的下载地址不在项目仓库允许范围内".to_string());
    }
    let newer = version_is_newer(&latest, current)
        .ok_or_else(|| format!("当前版本号无效: {}", current))?;
    Ok(UpdateCheck {
        current: current.to_string(),
        latest,
        newer,
        url,
        notes,
        sha256,
    })
}

// ---------------------------------------------------------------------------
// Minimal WinHTTP GET (HTTP/HTTPS, optional system proxy, direct fallback)
// ---------------------------------------------------------------------------

type HInternet = *mut winapi::ctypes::c_void;

const WINHTTP_ACCESS_TYPE_NO_PROXY: u32 = 1;
const WINHTTP_ACCESS_TYPE_NAMED_PROXY: u32 = 3;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

#[link(name = "winhttp")]
extern "system" {
    fn WinHttpOpen(
        psz_agent_w: *const u16,
        dw_access_type: u32,
        psz_proxy_w: *const u16,
        psz_proxy_bypass_w: *const u16,
        dw_flags: u32,
    ) -> HInternet;
    fn WinHttpConnect(
        h_session: HInternet,
        pswz_server_name: *const u16,
        n_server_port: u16,
        dw_reserved: u32,
    ) -> HInternet;
    fn WinHttpOpenRequest(
        h_connect: HInternet,
        pwsz_verb: *const u16,
        pwsz_object_name: *const u16,
        pwsz_version: *const u16,
        pwsz_referrer: *const u16,
        ppwsz_accept_types: *const *const u16,
        dw_flags: u32,
    ) -> HInternet;
    fn WinHttpSetTimeouts(
        h_internet: HInternet,
        n_resolve_timeout: i32,
        n_connect_timeout: i32,
        n_send_timeout: i32,
        n_receive_timeout: i32,
    ) -> i32;
    fn WinHttpSendRequest(
        h_request: HInternet,
        lpsz_headers: *const u16,
        dw_headers_length: u32,
        lp_optional: *mut winapi::ctypes::c_void,
        dw_optional_length: u32,
        dw_total_length: u32,
        dw_context: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(h_request: HInternet, lp_reserved: *mut winapi::ctypes::c_void) -> i32;
    fn WinHttpQueryHeaders(
        h_request: HInternet,
        dw_info_level: u32,
        pwsz_name: *const u16,
        lp_buffer: *mut winapi::ctypes::c_void,
        lpdw_buffer_length: *mut u32,
        lpdw_index: *mut u32,
    ) -> i32;
    fn WinHttpQueryDataAvailable(h_request: HInternet, lpdw_number_of_bytes_available: *mut u32) -> i32;
    fn WinHttpReadData(
        h_request: HInternet,
        lp_buffer: *mut winapi::ctypes::c_void,
        dw_number_of_bytes_to_read: u32,
        lpdw_number_of_bytes_read: *mut u32,
    ) -> i32;
    fn WinHttpCloseHandle(h_internet: HInternet) -> i32;
}

struct HttpHandle(HInternet);

impl HttpHandle {
    fn new(h: HInternet, what: &str) -> Result<Self, String> {
        if h.is_null() {
            Err(last_os_error(what))
        } else {
            Ok(Self(h))
        }
    }
}

impl Drop for HttpHandle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn last_os_error(what: &str) -> String {
    let e = std::io::Error::last_os_error();
    match e.raw_os_error() {
        Some(code) => format!("{}（系统错误码 {}）", what, code),
        None => format!("{}（{}）", what, e),
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct ParsedUrl {
    https: bool,
    host: String,
    port: u16,
    path: String,
}

fn parse_http_url(url: &str) -> Result<ParsedUrl, String> {
    let url = url.trim();
    let lower = url.to_ascii_lowercase();
    let (https, rest) = if lower.starts_with("https://") {
        (true, &url[8..])
    } else if lower.starts_with("http://") {
        (false, &url[7..])
    } else {
        return Err("更新清单地址必须以 http:// 或 https:// 开头".to_string());
    };
    if rest.is_empty() {
        return Err("更新清单地址缺少主机名".to_string());
    }
    let split = rest.find(['/', '?']).unwrap_or(rest.len());
    let authority = &rest[..split];
    let tail = &rest[split..];
    if authority.contains('@') {
        return Err("更新清单地址不支持内嵌用户名/密码".to_string());
    }
    let (host, port) = if authority.starts_with('[') {
        let Some(end) = authority.find(']') else {
            return Err("更新清单地址的 IPv6 主机格式无效".to_string());
        };
        let host = authority[1..end].to_string();
        let after = &authority[end + 1..];
        let port = if after.is_empty() {
            if https { 443 } else { 80 }
        } else if let Some(p) = after.strip_prefix(':') {
            p.parse::<u16>().map_err(|_| "更新清单地址端口无效".to_string())?
        } else {
            return Err("更新清单地址主机格式无效".to_string());
        };
        (host, port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        if h.is_empty() || h.contains(':') {
            return Err("更新清单地址主机格式无效".to_string());
        }
        let port = p.parse::<u16>().map_err(|_| "更新清单地址端口无效".to_string())?;
        (h.to_string(), port)
    } else {
        (authority.to_string(), if https { 443 } else { 80 })
    };
    if host.is_empty() {
        return Err("更新清单地址缺少主机名".to_string());
    }
    let path = if tail.is_empty() {
        "/".to_string()
    } else if tail.starts_with('?') {
        format!("/{}", tail)
    } else {
        tail.to_string()
    };
    Ok(ParsedUrl {
        https,
        host,
        port,
        path,
    })
}

fn normalize_proxy_endpoint(raw: &str) -> Option<String> {
    let mut value = raw.trim();
    if value.is_empty() {
        return None;
    }
    let lower = value.to_ascii_lowercase();
    if lower.starts_with("socks") {
        return None;
    }
    if let Some(rest) = lower.strip_prefix("http://") {
        value = &value[value.len() - rest.len()..];
    } else if let Some(rest) = lower.strip_prefix("https://") {
        value = &value[value.len() - rest.len()..];
    }
    let value = value.trim_end_matches('/');
    if value.is_empty() {
        return None;
    }
    if value.starts_with('[') {
        let end = value.find(']')?;
        if end + 1 < value.len() && value.as_bytes()[end + 1] != b':' {
            return None;
        }
        return Some(value.to_string());
    }
    if !value.contains(':') {
        return Some(format!("{}:80", value));
    }
    let (host, port) = value.rsplit_once(':')?;
    if host.is_empty() || port.parse::<u16>().is_ok() {
        Some(value.to_string())
    } else {
        None
    }
}

/// Read the current user's WinINET proxy so explicit update checks can also use
/// the local phone proxy when it is enabled. Falls back to a direct connection
/// if that proxy fails.
fn system_http_proxy() -> Option<String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Internet Settings",
            KEY_READ,
        )
        .ok()?;
    let enabled: u32 = key.get_value("ProxyEnable").unwrap_or(0);
    if enabled == 0 {
        return None;
    }
    let raw: String = key.get_value("ProxyServer").unwrap_or_default();
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let chosen = if raw.contains('=') {
        let mut http = None;
        let mut https = None;
        for part in raw.split(';') {
            if let Some((scheme, val)) = part.split_once('=') {
                match scheme.trim().to_ascii_lowercase().as_str() {
                    "https" => https = Some(val.trim()),
                    "http" => http = Some(val.trim()),
                    _ => {}
                }
            }
        }
        https.or(http)?
    } else {
        raw
    };
    normalize_proxy_endpoint(chosen)
}

fn http_get_once(parsed: &ParsedUrl, proxy: Option<&str>) -> Result<String, String> {
    let agent = wide(concat!("PhoneBridgeSwitch/", env!("CARGO_PKG_VERSION")));
    let proxy_w = proxy.map(|p| wide(&format!("http={p};https={p}")));
    let bypass_w = proxy.map(|_| wide("<local>"));
    let session = unsafe {
        let h = if let (Some(pw), Some(bw)) = (proxy_w.as_ref(), bypass_w.as_ref()) {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_NAMED_PROXY,
                pw.as_ptr(),
                bw.as_ptr(),
                0,
            )
        } else {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                ptr::null(),
                ptr::null(),
                0,
            )
        };
        HttpHandle::new(h, "无法初始化 WinHTTP")?
    };
    unsafe {
        WinHttpSetTimeouts(session.0, 5000, 6000, 8000, 8000);
    }
    let host_w = wide(&parsed.host);
    let connect = unsafe {
        let h = WinHttpConnect(session.0, host_w.as_ptr(), parsed.port, 0);
        HttpHandle::new(h, "无法连接更新服务器")?
    };
    let verb_w = wide("GET");
    let path_w = wide(&parsed.path);
    let flags = if parsed.https { WINHTTP_FLAG_SECURE } else { 0 };
    let request = unsafe {
        let h = WinHttpOpenRequest(
            connect.0,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            flags,
        );
        HttpHandle::new(h, "无法创建 HTTP 请求")?
    };
    let ok = unsafe {
        WinHttpSendRequest(
            request.0,
            ptr::null(),
            0,
            ptr::null_mut(),
            0,
            0,
            0,
        )
    };
    if ok == 0 {
        return Err(last_os_error("发送 HTTP 请求失败"));
    }
    let ok = unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) };
    if ok == 0 {
        return Err(last_os_error("读取 HTTP 响应失败"));
    }
    let mut status: u32 = 0;
    let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            &mut status as *mut u32 as *mut winapi::ctypes::c_void,
            &mut status_len,
            ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(last_os_error("读取 HTTP 状态码失败"));
    }
    if !(200..300).contains(&status) {
        return Err(format!("更新服务器返回 HTTP {}", status));
    }
    let mut out: Vec<u8> = Vec::new();
    loop {
        let mut available: u32 = 0;
        let ok = unsafe { WinHttpQueryDataAvailable(request.0, &mut available) };
        if ok == 0 {
            return Err(last_os_error("读取 HTTP 响应失败"));
        }
        if available == 0 {
            break;
        }
        if out.len().saturating_add(available as usize) > MAX_MANIFEST_BYTES {
            return Err("更新清单过大（超过 512 KB）".to_string());
        }
        let want = available.min(16 * 1024) as usize;
        let mut buf = vec![0u8; want];
        let mut read: u32 = 0;
        let ok = unsafe {
            WinHttpReadData(
                request.0,
                buf.as_mut_ptr() as *mut winapi::ctypes::c_void,
                buf.len() as u32,
                &mut read,
            )
        };
        if ok == 0 {
            return Err(last_os_error("读取 HTTP 响应内容失败"));
        }
        if read == 0 {
            break;
        }
        out.extend_from_slice(&buf[..read as usize]);
    }
    Ok(String::from_utf8_lossy(&out).to_string())
}

fn http_get(url: &str) -> Result<String, String> {
    let parsed = parse_http_url(url)?;
    let proxy = system_http_proxy();
    let mut errors: Vec<String> = Vec::new();
    if let Some(p) = proxy.as_deref() {
        match http_get_once(&parsed, Some(p)) {
            Ok(body) => return Ok(body),
            Err(e) => errors.push(format!("经系统代理 {}: {}", p, e)),
        }
    }
    match http_get_once(&parsed, None) {
        Ok(body) => Ok(body),
        Err(e) => {
            errors.push(format!("直连: {}", e));
            Err(errors.join("；"))
        }
    }
}

fn fetch_and_parse(current_version: &str, source: &str) -> Result<UpdateCheck, String> {
    let source = source.trim();
    if source.is_empty() {
        return Err("更新清单地址为空".to_string());
    }
    let body = http_get(source)?;
    parse_manifest(current_version, &body)
}

/// Check the project-owned update manifest. The manifest source is fixed in
/// this binary; users cannot supply an arbitrary URL or local file path.
pub fn check_for_update(current_version: &str) -> Result<UpdateCheck, String> {
    fetch_and_parse(current_version, DEFAULT_UPDATE_URL)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;

    const REPO_ASSET: &str =
        "https://github.com/mocssd/PhoneBridgeSwitch/releases/download/V1.4.0/PhoneBridgeSwitch.exe";

    #[test]
    fn version_compare_handles_v_prefix_and_lengths() {
        assert_eq!(version_is_newer("v1.10.0", "1.9.9"), Some(true));
        assert_eq!(version_is_newer("1.2", "1.2.0"), Some(false));
        assert_eq!(version_is_newer("1.2.1", "1.2.0"), Some(true));
        assert_eq!(version_is_newer("1.1.0", "1.2.0"), Some(false));
        assert_eq!(version_is_newer("not-a-version", "1.2.0"), None);
    }

    #[test]
    fn update_source_is_fixed_to_project_repository() {
        assert_eq!(
            DEFAULT_UPDATE_URL,
            "https://raw.githubusercontent.com/mocssd/PhoneBridgeSwitch/main/update.json"
        );
        assert!(DEFAULT_UPDATE_URL.starts_with("https://"));
    }

    #[test]
    fn download_url_must_be_project_repository_https() {
        assert!(is_allowed_download_url(REPO_ASSET));
        assert!(is_allowed_download_url(
            "https://github.com/mocssd/PhoneBridgeSwitch/raw/main/PhoneBridgeSwitch.exe"
        ));
        assert!(!is_allowed_download_url(
            "http://github.com/mocssd/PhoneBridgeSwitch/releases/download/V1.4.0/PhoneBridgeSwitch.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/other/PhoneBridgeSwitch/releases/download/V1.4.0/PhoneBridgeSwitch.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/mocssd/PhoneBridgeSwitch.evil/releases/download/V1.4.0/PhoneBridgeSwitch.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://evil.example/mocssd/PhoneBridgeSwitch/PhoneBridgeSwitch.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://user@github.com/mocssd/PhoneBridgeSwitch/releases/download/V1.4.0/PhoneBridgeSwitch.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com:444/mocssd/PhoneBridgeSwitch/releases/download/V1.4.0/PhoneBridgeSwitch.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/mocssd/PhoneBridgeSwitch/a%2f..%2f..%2fother/repo/PhoneBridgeSwitch.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/mocssd/PhoneBridgeSwitch/%252e%252e/other/repo/PhoneBridgeSwitch.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/mocssd/PhoneBridgeSwitch/a\nb/PhoneBridgeSwitch.exe"
        ));
    }

    #[test]
    fn update_notice_links_are_limited_to_project_github_pages() {
        assert_eq!(REPO_URL, "https://github.com/mocssd/PhoneBridgeSwitch");
        assert!(is_allowed_update_link(REPO_URL));
        assert!(is_allowed_update_link("https://github.com/mocssd/PhoneBridgeSwitch/"));
        assert!(is_allowed_update_link(RELEASES_URL));
        assert!(is_allowed_update_link(REPO_ASSET));
        assert!(!is_allowed_update_link("https://github.com/mocssd/PhoneBridgeSwitch.evil"));
        assert!(!is_allowed_update_link("https://example.com/mocssd/PhoneBridgeSwitch"));
        assert!(!is_allowed_update_link("javascript:alert(1)"));
        assert!(!is_allowed_update_link(""));
    }

    #[test]
    fn parses_json_manifest_with_github_aliases() {
        let body = format!(
            r#"{{
                "tag_name": "v2.0.0",
                "html_url": "{}",
                "body": "Line1\nLine2 \"quoted\"",
                "sha256": "abc123"
            }}"#,
            REPO_ASSET
        );
        let info = parse_manifest("1.2.0", &body).unwrap();
        assert_eq!(info.latest, "v2.0.0");
        assert!(info.newer);
        assert_eq!(info.url, REPO_ASSET);
        assert_eq!(info.notes, "Line1\nLine2 \"quoted\"");
        assert_eq!(info.sha256, "abc123");
    }

    #[test]
    fn parses_key_value_manifest_and_marks_older() {
        let body = format!(
            "# local manifest\nversion=1.0.0\nurl={}\nnotes=Old build\n",
            REPO_ASSET
        );
        let info = parse_manifest("1.2.0", &body).unwrap();
        assert_eq!(info.latest, "1.0.0");
        assert!(!info.newer);
        assert_eq!(info.url, REPO_ASSET);
        assert_eq!(info.notes, "Old build");
    }

    #[test]
    fn rejects_missing_version_and_external_download_url() {
        assert!(parse_manifest("1.2.0", r#"{"url":"https://example.com"}"#).is_err());
        assert!(parse_manifest("1.2.0", "notes=only notes").is_err());
        let body = r#"{"version":"2.0.0","url":"https://evil.example/app.exe"}"#;
        assert!(parse_manifest("1.2.0", body).is_err());
    }

    #[test]
    fn http_manifest_fetch_works() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let body = format!(
            r#"{{"version":"3.0.0","url":"{}","notes":"New version"}}"#,
            REPO_ASSET
        );
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        });
        let url = format!("http://127.0.0.1:{}/update.json", addr.port());
        let info = fetch_and_parse("1.2.0", &url).unwrap();
        assert!(info.newer);
        assert_eq!(info.latest, "3.0.0");
        assert_eq!(info.notes, "New version");
        handle.join().unwrap();
    }

    #[test]
    fn repo_update_manifest_matches_current_version_and_asset() {
        let body = include_str!("../update.json");
        let info = parse_manifest(env!("CARGO_PKG_VERSION"), body).unwrap();
        assert_eq!(info.latest, env!("CARGO_PKG_VERSION"));
        assert!(!info.newer);
        assert!(is_allowed_download_url(&info.url));
        assert_eq!(info.sha256.len(), 64);
        assert!(info.sha256.chars().all(|c| c.is_ascii_hexdigit()));
    }
}