use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::logging::short;
use crate::settings::clamp_port;

pub const HEALTH_HOST: &str = "mail.google.com";
pub const HEALTH_PORT: u16 = 443;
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

pub fn check_proxy_tls_default(host: &str, port: u16, local_port: u16) -> Result<(), String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], clamp_port(local_port)));
    check_proxy_tls(&addr, host, port)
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
}
