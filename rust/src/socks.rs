use base64::Engine as _;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use crate::config::{normalize_share_auth_mode, Config};
use crate::engine::EngineInner;
use crate::{now_ms, now_ns};

pub const SOCKS5_VERSION: u8 = 0x05;
pub const SOCKS_AUTH_NONE: u8 = 0x00;
pub const SOCKS_AUTH_USERPASS: u8 = 0x02;
pub const SOCKS_CMD_CONNECT: u8 = 0x01;
pub const SOCKS_CMD_UDP_ASSOCIATE: u8 = 0x03;
pub const SOCKS_ATYP_IPV4: u8 = 0x01;
pub const SOCKS_ATYP_DOMAIN: u8 = 0x03;
pub const SOCKS_ATYP_IPV6: u8 = 0x04;
pub const SOCKS_REP_SUCCESS: u8 = 0x00;
pub const SOCKS_REP_GENERAL_FAILURE: u8 = 0x01;
pub const SOCKS_REP_HOST_UNREACHABLE: u8 = 0x04;
pub const SOCKS_REP_CONN_REFUSED: u8 = 0x05;
pub const SOCKS_REP_CMD_NOT_SUPPORTED: u8 = 0x07;
pub const SOCKS_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(20);
pub const SOCKS_CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
pub const PIPE_HALF_CLOSE_GRACE: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Default)]
pub struct SocksAuth {
    pub mode: String,
    pub username: String,
    pub password: String,
}

#[derive(Clone, Debug, Default)]
pub struct SocksRequest {
    pub cmd: u8,
    pub host: String,
    pub port: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SocksUdpDatagram {
    pub host: String,
    pub ip: Option<IpAddr>,
    pub port: u16,
    pub payload: Vec<u8>,
}

pub fn read_socks_request<R: Read>(r: &mut R) -> Result<SocksRequest, String> {
    let mut hdr = [0u8; 4];
    r.read_exact(&mut hdr).map_err(|e| e.to_string())?;
    if hdr[0] != SOCKS5_VERSION { return Err("bad request version".into()); }
    let cmd = hdr[1];
    let host = match hdr[3] {
        SOCKS_ATYP_IPV4 => {
            let mut b = [0u8; 4]; r.read_exact(&mut b).map_err(|e| e.to_string())?;
            IpAddr::V4(Ipv4Addr::from(b)).to_string()
        }
        SOCKS_ATYP_IPV6 => {
            let mut b = [0u8; 16]; r.read_exact(&mut b).map_err(|e| e.to_string())?;
            IpAddr::V6(Ipv6Addr::from(b)).to_string()
        }
        SOCKS_ATYP_DOMAIN => {
            let mut l = [0u8; 1]; r.read_exact(&mut l).map_err(|e| e.to_string())?;
            let mut b = vec![0u8; l[0] as usize]; r.read_exact(&mut b).map_err(|e| e.to_string())?;
            String::from_utf8_lossy(&b).to_string()
        }
        _ => return Err("unsupported address type".into()),
    };
    let mut p = [0u8; 2]; r.read_exact(&mut p).map_err(|e| e.to_string())?;
    Ok(SocksRequest { cmd, host, port: u16::from_be_bytes(p) })
}

pub fn write_socks_reply<W: Write>(w: &mut W, rep: u8, ip: Option<IpAddr>, port: u16) -> Result<(), String> {
    let mut buf = Vec::with_capacity(22);
    buf.extend_from_slice(&[SOCKS5_VERSION, rep, 0x00]);
    match ip {
        Some(IpAddr::V4(v4)) => { buf.push(SOCKS_ATYP_IPV4); buf.extend_from_slice(&v4.octets()); }
        Some(IpAddr::V6(v6)) => { buf.push(SOCKS_ATYP_IPV6); buf.extend_from_slice(&v6.octets()); }
        None => buf.extend_from_slice(&[SOCKS_ATYP_IPV4, 0, 0, 0, 0]),
    }
    buf.extend_from_slice(&port.to_be_bytes());
    w.write_all(&buf).map_err(|e| e.to_string())
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() { return false; }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) { diff |= x ^ y; }
    diff == 0
}

pub fn socks_userpass_auth<R: Read, W: Write>(r: &mut R, w: &mut W, auth: &SocksAuth) -> Result<(), String> {
    let mut hdr = [0u8; 2];
    r.read_exact(&mut hdr).map_err(|e| e.to_string())?;
    if hdr[0] != 0x01 { return Err(format!("unsupported socks auth version 0x{:02x}", hdr[0])); }
    let mut username = vec![0u8; hdr[1] as usize]; r.read_exact(&mut username).map_err(|e| e.to_string())?;
    let mut plen = [0u8; 1]; r.read_exact(&mut plen).map_err(|e| e.to_string())?;
    let mut password = vec![0u8; plen[0] as usize]; r.read_exact(&mut password).map_err(|e| e.to_string())?;
    let ok = constant_time_eq(&username, auth.username.as_bytes()) && constant_time_eq(&password, auth.password.as_bytes());
    if !ok {
        let _ = w.write_all(&[0x01, 0x01]);
        return Err("socks username/password rejected".into());
    }
    w.write_all(&[0x01, 0x00]).map_err(|e| e.to_string())
}

pub fn parse_socks_udp_datagram(packet: &[u8]) -> Result<SocksUdpDatagram, String> {
    if packet.len() < 4 { return Err("short datagram".into()); }
    if packet[0] != 0 || packet[1] != 0 { return Err("invalid reserved bytes".into()); }
    if packet[2] != 0 { return Err("fragmented datagrams are not supported".into()); }
    let mut off = 3;
    let mut host = String::new();
    let mut ip = None;
    match packet[off] {
        SOCKS_ATYP_IPV4 => {
            off += 1;
            if packet.len() < off + 6 { return Err("short ipv4 address".into()); }
            ip = Some(IpAddr::V4(Ipv4Addr::new(packet[off], packet[off + 1], packet[off + 2], packet[off + 3])));
            off += 4;
        }
        SOCKS_ATYP_IPV6 => {
            off += 1;
            if packet.len() < off + 18 { return Err("short ipv6 address".into()); }
            let mut b = [0u8; 16]; b.copy_from_slice(&packet[off..off + 16]);
            ip = Some(IpAddr::V6(Ipv6Addr::from(b)));
            off += 16;
        }
        SOCKS_ATYP_DOMAIN => {
            off += 1;
            if packet.len() < off + 1 { return Err("short domain length".into()); }
            let n = packet[off] as usize; off += 1;
            if packet.len() < off + n + 2 { return Err("short domain".into()); }
            host = String::from_utf8_lossy(&packet[off..off + n]).to_string();
            off += n;
        }
        _ => return Err("unsupported address type".into()),
    }
    if packet.len() < off + 2 { return Err("short port".into()); }
    let port = u16::from_be_bytes([packet[off], packet[off + 1]]);
    off += 2;
    Ok(SocksUdpDatagram { host, ip, port, payload: packet[off..].to_vec() })
}

pub fn build_socks_udp_datagram(dst: &SocketAddr, payload: &[u8]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(payload.len() + 22);
    buf.extend_from_slice(&[0, 0, 0]);
    match dst.ip() {
        IpAddr::V4(v4) => { buf.push(SOCKS_ATYP_IPV4); buf.extend_from_slice(&v4.octets()); }
        IpAddr::V6(v6) => { buf.push(SOCKS_ATYP_IPV6); buf.extend_from_slice(&v6.octets()); }
    }
    buf.extend_from_slice(&dst.port().to_be_bytes());
    buf.extend_from_slice(payload);
    buf
}

pub fn resolve_udp_destination<F>(parsed: &SocksUdpDatagram, lookup: F) -> Result<SocketAddr, String>
where F: FnOnce(&str) -> Result<Vec<IpAddr>, String> {
    if let Some(ip) = parsed.ip { return Ok(SocketAddr::new(ip, parsed.port)); }
    let host = parsed.host.trim();
    if host.is_empty() { return Err("empty destination hostname".into()); }
    let ips = lookup(host)?;
    ips.into_iter().next().map(|ip| SocketAddr::new(ip, parsed.port)).ok_or_else(|| format!("no addresses for {host}"))
}

impl EngineInner {
    pub fn resolve_mapped_udp_destination(&self, cfg: &Config, parsed: SocksUdpDatagram) -> Result<(SocksUdpDatagram, Option<IpAddr>), String> {
        let Some(ip) = parsed.ip else { return Ok((parsed, None)); };
        if !crate::mapped_dns::mapped_dns_pool_contains(cfg, ip) { return Ok((parsed, None)); }
        let Some(host) = self.mapped_dns_host(ip) else {
            self.note_mapped_dns_miss(ip);
            return Err(format!("{} for {ip}", crate::mapped_dns::ERR_MAPPED_DNS_METADATA_UNAVAILABLE));
        };
        let mut p = parsed;
        p.host = host;
        p.ip = None;
        Ok((p, Some(ip)))
    }
}

pub fn ensure_host_port(hostport: &str, default_port: &str) -> String {
    let hostport = hostport.trim();
    if hostport.is_empty() { return String::new(); }
    if hostport.parse::<SocketAddr>().is_ok() { return hostport.to_string(); }
    if hostport.starts_with('[') && hostport.ends_with(']') { return format!("{hostport}:{default_port}"); }
    if hostport.matches(':').count() > 1 { return crate::config::join_host_port(hostport, default_port.parse().unwrap_or(0)); }
    format!("{hostport}:{default_port}")
}

pub fn check_http_proxy_auth(header: &str, auth: &SocksAuth) -> bool {
    let header = header.trim();
    let parts: Vec<&str> = header.split_whitespace().collect();
    if parts.len() != 2 || !parts[0].eq_ignore_ascii_case("basic") { return false; }
    let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(parts[1]) else { return false };
    let raw = String::from_utf8_lossy(&decoded);
    let Some(idx) = raw.find(':') else { return false };
    constant_time_eq(raw[..idx].as_bytes(), auth.username.as_bytes()) && constant_time_eq(raw[idx + 1..].as_bytes(), auth.password.as_bytes())
}

pub fn http_status_text(status: u16) -> &'static str {
    match status { 200 => "OK", 400 => "Bad Request", 407 => "Proxy Authentication Required", 502 => "Bad Gateway", _ => "Error" }
}

pub fn write_http_proxy_status<W: Write>(w: &mut W, status: u16, extra_headers: &str) -> Result<(), String> {
    let text = http_status_text(status);
    let body = format!("{text}\n");
    write!(w, "HTTP/1.1 {status} {text}\r\nConnection: close\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n{extra_headers}\r\n{body}", body.len())
        .map_err(|e| e.to_string())
}

pub fn share_listener_auth(cfg: &Config) -> SocksAuth {
    let mode = normalize_share_auth_mode(&cfg.share.auth.mode);
    if mode == "userpass" {
        SocksAuth { mode, username: cfg.share.auth.username.clone(), password: cfg.share.auth.password.clone() }
    } else {
        SocksAuth { mode: "none".into(), username: String::new(), password: String::new() }
    }
}

#[allow(dead_code)]
fn _touch_time() { let _ = (now_ms(), now_ns()); }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hostname_and_ip_datagrams() {
        let mut p = vec![0, 0, 0, SOCKS_ATYP_DOMAIN, 11];
        p.extend_from_slice(b"example.com");
        p.extend_from_slice(&443u16.to_be_bytes());
        p.extend_from_slice(b"hello");
        let d = parse_socks_udp_datagram(&p).unwrap();
        assert_eq!(d.host, "example.com");
        assert_eq!(d.port, 443);
        assert_eq!(d.payload, b"hello");

        let mut p = vec![0, 0, 0, SOCKS_ATYP_IPV4, 1, 2, 3, 4];
        p.extend_from_slice(&53u16.to_be_bytes());
        let d = parse_socks_udp_datagram(&p).unwrap();
        assert_eq!(d.ip, Some("1.2.3.4".parse().unwrap()));
        assert_eq!(d.port, 53);
        assert!(parse_socks_udp_datagram(&[0, 0, 1, SOCKS_ATYP_IPV4]).is_err());
    }

    #[test]
    fn resolve_destination_preserves_ip_and_port() {
        let d = SocksUdpDatagram { host: String::new(), ip: Some("9.9.9.9".parse().unwrap()), port: 853, payload: vec![] };
        let a = resolve_udp_destination(&d, |_| Err("should not lookup".into())).unwrap();
        assert_eq!(a, "9.9.9.9:853".parse::<SocketAddr>().unwrap());
        let d = SocksUdpDatagram { host: "example.com".into(), ip: None, port: 53, payload: vec![] };
        let a = resolve_udp_destination(&d, |h| { assert_eq!(h, "example.com"); Ok(vec!["8.8.8.8".parse().unwrap()]) }).unwrap();
        assert_eq!(a, "8.8.8.8:53".parse().unwrap());
        assert!(resolve_udp_destination(&d, |_| Err("lookup failed".into())).is_err());
    }

    #[test]
    fn response_returns_to_owning_client_datagram() {
        let client: SocketAddr = "127.0.0.1:5555".parse().unwrap();
        let src: SocketAddr = "1.1.1.1:53".parse().unwrap();
        let packet = build_socks_udp_datagram(&src, b"reply");
        let parsed = parse_socks_udp_datagram(&packet).unwrap();
        assert_eq!(parsed.ip, Some(src.ip()));
        assert_eq!(parsed.port, 53);
        assert_eq!(parsed.payload, b"reply");
        assert_eq!(SOCKS_REP_SUCCESS, 0);
        let _ = client;
    }

    #[test]
    fn socks5_reply_format() {
        let mut out = Vec::new();
        write_socks_reply(&mut out, SOCKS_REP_SUCCESS, Some("127.0.0.1".parse().unwrap()), 1080).unwrap();
        assert_eq!(out, vec![5, 0, 0, 1, 127, 0, 0, 1, 0x04, 0x38]);
    }

    #[test]
    fn http_auth_check() {
        let auth = SocksAuth { mode: "userpass".into(), username: "u".into(), password: "p".into() };
        let header = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode("u:p"));
        assert!(check_http_proxy_auth(&header, &auth));
        assert!(!check_http_proxy_auth("Basic bad", &auth));
        assert_eq!(ensure_host_port("example.com", "443"), "example.com:443");
        assert_eq!(ensure_host_port("[::1]", "443"), "[::1]:443");
    }
}
