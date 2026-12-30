//! Live SOCKS5, HTTP proxy and udpgw listeners.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::watch;

use crate::config::{normalize_share_auth_mode, Config};
use crate::engine::EngineInner;
use crate::live::{tcp_connect, AsyncStream};
use crate::socks::{
    build_socks_udp_datagram, check_http_proxy_auth, constant_time_eq, parse_socks_udp_datagram,
    SocksAuth, SOCKS_ATYP_DOMAIN, SOCKS_ATYP_IPV4, SOCKS_ATYP_IPV6, SOCKS_AUTH_NONE,
    SOCKS_AUTH_USERPASS, SOCKS_CMD_CONNECT, SOCKS_CMD_UDP_ASSOCIATE, SOCKS_REP_CMD_NOT_SUPPORTED,
    SOCKS_REP_CONN_REFUSED, SOCKS_REP_GENERAL_FAILURE, SOCKS_REP_HOST_UNREACHABLE,
    SOCKS_REP_SUCCESS, SOCKS5_VERSION,
};
use crate::udpgw::{decode_udpgw_frame, encode_udpgw_frame};

pub async fn start(
    engine: &Arc<EngineInner>,
    cfg: &Config,
    shutdown: watch::Receiver<bool>,
) -> Result<(String, String, bool), String> {
    let share = cfg.share.enabled;
    let (pub_host, pub_port) = if share {
        let host = if cfg.share.bind.trim().is_empty() { "0.0.0.0".to_string() } else { cfg.share.bind.clone() };
        let port = if cfg.share.socks_port > 0 { cfg.share.socks_port } else { cfg.socks_port };
        (host, port)
    } else {
        let host = if cfg.socks_host.trim().is_empty() { "127.0.0.1".to_string() } else { cfg.socks_host.clone() };
        (host, cfg.socks_port.max(1))
    };
    let pub_listener = TcpListener::bind((pub_host.as_str(), pub_port as u16)).await
        .map_err(|e| format!("listen {pub_host}:{pub_port} (public SOCKS): {e}"))?;
    let pub_addr = pub_listener.local_addr().map(|a| a.to_string()).unwrap_or_else(|_| format!("{pub_host}:{pub_port}"));
    let mut hev_port = cfg.hev_socks_port;
    if hev_port <= 0 || hev_port > 65535 { hev_port = if cfg.socks_port >= 65535 { cfg.socks_port - 1 } else { cfg.socks_port + 1 }; }
    if hev_port == pub_port as i64 { hev_port = if hev_port < 65535 { hev_port + 1 } else { hev_port - 1 }; }
    let hev_listener = TcpListener::bind(("127.0.0.1", hev_port as u16)).await
        .map_err(|e| format!("listen 127.0.0.1:{hev_port} (hev SOCKS): {e}"))?;
    let udp_host: IpAddr = if share { IpAddr::V4(Ipv4Addr::UNSPECIFIED) } else { IpAddr::V4(Ipv4Addr::LOCALHOST) };
    let udp_sock = UdpSocket::bind(SocketAddr::new(udp_host, 0)).await.map_err(|e| format!("bind UDP relay: {e}"))?;
    let udp = Arc::new(udp_sock);
    *engine.socks_udp.lock().await = Some(Arc::clone(&udp));
    let auth = if share {
        SocksAuth { mode: normalize_share_auth_mode(&cfg.share.auth.mode), username: cfg.share.auth.username.clone(), password: cfg.share.auth.password.clone() }
    } else {
        SocksAuth { mode: "none".into(), username: String::new(), password: String::new() }
    };
    let allow_http = share && cfg.share.http_enabled;

    let e = Arc::clone(engine);
    let auth2 = auth.clone();
    let mut sd = shutdown.clone();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = sd.changed() => break,
                r = pub_listener.accept() => {
                    let Ok((stream, peer)) = r else { continue };
                    let e = Arc::clone(&e); let auth = auth2.clone();
                    tokio::spawn(async move { let _ = handle_client(e, stream, auth, allow_http, peer).await; });
                }
            }
        }
    });
    let e = Arc::clone(engine);
    let mut sd = shutdown.clone();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = sd.changed() => break,
                r = hev_listener.accept() => {
                    let Ok((stream, peer)) = r else { continue };
                    let e = Arc::clone(&e);
                    tokio::spawn(async move { let _ = handle_client(e, stream, SocksAuth { mode: "none".into(), username: String::new(), password: String::new() }, false, peer).await; });
                }
            }
        }
    });

    let e = Arc::clone(engine);
    let udp2 = Arc::clone(&udp);
    let mut sd = shutdown.clone();
    tokio::spawn(async move {
        let mut buf = vec![0u8; 65535];
        loop {
            tokio::select! {
                _ = sd.changed() => break,
                r = udp2.recv_from(&mut buf) => {
                    let Ok((n, client)) = r else { continue };
                    let e = Arc::clone(&e); let udp = Arc::clone(&udp2);
                    let packet = buf[..n].to_vec();
                    tokio::spawn(async move { handle_udp_packet(&e, &udp, &packet, client).await; });
                }
            }
        }
    });

    if cfg.udpgw_enabled {
        let port = if cfg.udpgw_port > 0 { cfg.udpgw_port as u16 } else { 7300 };
        match TcpListener::bind(("127.0.0.1", port)).await {
            Ok(ln) => {
                let e = Arc::clone(engine);
                let mut sd = shutdown.clone();
                tokio::spawn(async move {
                    loop {
                        tokio::select! {
                            _ = sd.changed() => break,
                            r = ln.accept() => {
                                let Ok((stream, _)) = r else { continue };
                                let e = Arc::clone(&e);
                                tokio::spawn(async move { let _ = udpgw_bridge(e, stream).await; });
                            }
                        }
                    }
                });
                engine.logs.info("udpgw", &format!("udpgw bridge listening on 127.0.0.1:{port} -> {}", cfg.udpgw_remote));
            }
            Err(err) => engine.logs.warn("udpgw", &format!("local udpgw bridge unavailable: {err}")),
        }
    }

    let share_addr = if share { pub_addr.clone() } else { String::new() };
    Ok((pub_addr, share_addr, share))
}

async fn read_u8<S: AsyncRead + Unpin>(s: &mut S) -> Result<u8, String> {
    let mut b = [0u8; 1];
    s.read_exact(&mut b).await.map_err(|e| e.to_string())?;
    Ok(b[0])
}

async fn read_n<S: AsyncRead + Unpin>(s: &mut S, n: usize) -> Result<Vec<u8>, String> {
    let mut b = vec![0u8; n];
    s.read_exact(&mut b).await.map_err(|e| e.to_string())?;
    Ok(b)
}

async fn read_socks_request_async<S: AsyncRead + Unpin>(s: &mut S) -> Result<(u8, String, u16), String> {
    let hdr = read_n(s, 4).await?;
    if hdr[0] != SOCKS5_VERSION { return Err("bad request version".into()); }
    let host = match hdr[3] {
        SOCKS_ATYP_IPV4 => { let b = read_n(s, 4).await?; IpAddr::V4(Ipv4Addr::new(b[0], b[1], b[2], b[3])).to_string() }
        SOCKS_ATYP_IPV6 => { let b = read_n(s, 16).await?; let mut a = [0u8; 16]; a.copy_from_slice(&b); IpAddr::from(a).to_string() }
        SOCKS_ATYP_DOMAIN => { let l = read_u8(s).await? as usize; String::from_utf8_lossy(&read_n(s, l).await?).to_string() }
        _ => return Err("unsupported address type".into()),
    };
    let p = read_n(s, 2).await?;
    Ok((hdr[1], host, u16::from_be_bytes([p[0], p[1]])))
}

async fn write_socks_reply_async<S: AsyncWrite + Unpin>(s: &mut S, rep: u8, ip: Option<IpAddr>, port: u16) -> Result<(), String> {
    let mut buf = Vec::with_capacity(22);
    buf.extend_from_slice(&[SOCKS5_VERSION, rep, 0x00]);
    match ip {
        Some(IpAddr::V4(v4)) => { buf.push(SOCKS_ATYP_IPV4); buf.extend_from_slice(&v4.octets()); }
        Some(IpAddr::V6(v6)) => { buf.push(SOCKS_ATYP_IPV6); buf.extend_from_slice(&v6.octets()); }
        None => buf.extend_from_slice(&[SOCKS_ATYP_IPV4, 0, 0, 0, 0]),
    }
    buf.extend_from_slice(&port.to_be_bytes());
    s.write_all(&buf).await.map_err(|e| e.to_string())
}

async fn handle_client(engine: Arc<EngineInner>, mut stream: TcpStream, auth: SocksAuth, allow_http: bool, peer: SocketAddr) -> Result<(), String> {
    let _ = stream.set_nodelay(engine.config().tcp_no_delay);
    let mut first = [0u8; 1];
    let n = tokio::time::timeout(crate::socks::SOCKS_HANDSHAKE_TIMEOUT, stream.peek(&mut first)).await.map_err(|_| "handshake timeout".to_string())?.map_err(|e| e.to_string())?;
    if n == 0 { return Ok(()); }
    if allow_http && first[0] != SOCKS5_VERSION {
        return handle_http(engine, stream, auth).await;
    }
    let head = match tokio::time::timeout(crate::socks::SOCKS_HANDSHAKE_TIMEOUT, read_n(&mut stream, 2)).await.map_err(|_| "handshake timeout".to_string())? {
        Ok(v) => v, Err(e) => return Err(e),
    };
    if head[0] != SOCKS5_VERSION { return Err("unsupported socks version".into()); }
    let methods = read_n(&mut stream, head[1] as usize).await?;
    if normalize_share_auth_mode(&auth.mode) == "userpass" {
        if !methods.contains(&SOCKS_AUTH_USERPASS) {
            let _ = stream.write_all(&[SOCKS5_VERSION, 0xff]).await;
            return Err("client did not offer username/password auth".into());
        }
        stream.write_all(&[SOCKS5_VERSION, SOCKS_AUTH_USERPASS]).await.map_err(|e| e.to_string())?;
        let h = read_n(&mut stream, 2).await?;
        if h[0] != 1 { return Err("bad auth version".into()); }
        let user = read_n(&mut stream, h[1] as usize).await?;
        let plen = read_u8(&mut stream).await? as usize;
        let pass = read_n(&mut stream, plen).await?;
        if !constant_time_eq(&user, auth.username.as_bytes()) || !constant_time_eq(&pass, auth.password.as_bytes()) {
            let _ = stream.write_all(&[1, 1]).await;
            return Err("socks username/password rejected".into());
        }
        stream.write_all(&[1, 0]).await.map_err(|e| e.to_string())?;
    } else {
        if !methods.contains(&SOCKS_AUTH_NONE) {
            let _ = stream.write_all(&[SOCKS5_VERSION, 0xff]).await;
            return Err("client did not offer no-auth".into());
        }
        stream.write_all(&[SOCKS5_VERSION, SOCKS_AUTH_NONE]).await.map_err(|e| e.to_string())?;
    }
    let (cmd, host, port) = read_socks_request_async(&mut stream).await?;
    match cmd {
        SOCKS_CMD_CONNECT => handle_connect(engine, stream, host, port, peer).await,
        SOCKS_CMD_UDP_ASSOCIATE => {
            let local_ip = stream.local_addr().map(|a| a.ip()).unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
            let local_ip = if local_ip.is_unspecified() { IpAddr::V4(Ipv4Addr::LOCALHOST) } else { local_ip };
            let udp = engine.socks_udp.lock().await.clone();
            let Some(udp) = udp else { let _ = write_socks_reply_async(&mut stream, SOCKS_REP_GENERAL_FAILURE, None, 0).await; return Ok(()); };
            let udp_port = udp.local_addr().map(|a| a.port()).unwrap_or(0);
            write_socks_reply_async(&mut stream, SOCKS_REP_SUCCESS, Some(local_ip), udp_port).await?;
            let mut buf = [0u8; 64];
            loop { if stream.read(&mut buf).await.unwrap_or(0) == 0 { break; } }
            Ok(())
        }
        _ => { let _ = write_socks_reply_async(&mut stream, SOCKS_REP_CMD_NOT_SUPPORTED, None, 0).await; Err("unsupported socks command".into()) }
    }
}

async fn handle_connect(engine: Arc<EngineInner>, mut client: TcpStream, host: String, port: u16, _peer: SocketAddr) -> Result<(), String> {
    let cfg = engine.config();
    let routed = match engine.resolve_mapped_dns_tcp_host(&cfg, &host) {
        Ok(h) => h,
        Err(e) => { let _ = write_socks_reply_async(&mut client, SOCKS_REP_CONN_REFUSED, None, 0).await; return Err(e); }
    };
    let (_, stale) = cfg.stale_mapped_dns_target(&routed);
    if stale { let _ = write_socks_reply_async(&mut client, SOCKS_REP_CONN_REFUSED, None, 0).await; return Ok(()); }
    let target = join_host_port(&routed, port);
    let timeout = if cfg.connect_timeout_sec > 0 { Duration::from_secs(cfg.connect_timeout_sec as u64) } else { crate::socks::SOCKS_CONNECT_TIMEOUT };
    let upstream = match tcp_connect(&engine, &target, timeout).await {
        Ok(s) => s,
        Err(e) => { let _ = write_socks_reply_async(&mut client, SOCKS_REP_HOST_UNREACHABLE, None, 0).await; engine.logs.warn("socks", &format!("connect {target} failed: {e}")); return Ok(()); }
    };
    write_socks_reply_async(&mut client, SOCKS_REP_SUCCESS, None, 0).await?;
    pipe_streams(Box::new(client), upstream).await;
    Ok(())
}

fn join_host_port(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') { format!("[{host}]:{port}") } else { format!("{host}:{port}") }
}

async fn pipe_streams(a: Box<dyn AsyncStream>, b: Box<dyn AsyncStream>) {
    let (mut ar, mut aw) = tokio::io::split(a);
    let (mut br, mut bw) = tokio::io::split(b);
    let t1 = async move { let _ = tokio::io::copy(&mut ar, &mut bw).await; let _ = bw.shutdown().await; };
    let t2 = async move { let _ = tokio::io::copy(&mut br, &mut aw).await; let _ = aw.shutdown().await; };
    tokio::pin!(t1, t2);
    tokio::select! {
        _ = &mut t1 => { let _ = tokio::time::timeout(crate::socks::PIPE_HALF_CLOSE_GRACE, &mut t2).await; }
        _ = &mut t2 => { let _ = tokio::time::timeout(crate::socks::PIPE_HALF_CLOSE_GRACE, &mut t1).await; }
    }
}

async fn handle_http(engine: Arc<EngineInner>, mut client: TcpStream, auth: SocksAuth) -> Result<(), String> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end;
    loop {
        let n = tokio::time::timeout(crate::socks::SOCKS_HANDSHAKE_TIMEOUT, client.read(&mut tmp)).await.map_err(|_| "http read timeout".to_string())?.map_err(|e| e.to_string())?;
        if n == 0 { return Ok(()); }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") { header_end = i + 4; break; }
        if buf.len() > 64 * 1024 { return Err("http header too large".into()); }
    }
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 3 { let _ = client.write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").await; return Ok(()); }
    let method = parts[0];
    let uri = parts[1];
    let mut proxy_auth = String::new();
    let mut extra_headers: Vec<(String, String)> = Vec::new();
    for line in lines {
        if line.is_empty() { continue; }
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim(); let v = v.trim();
            if k.eq_ignore_ascii_case("Proxy-Authorization") { proxy_auth = v.to_string(); }
            else if !k.eq_ignore_ascii_case("Proxy-Connection") { extra_headers.push((k.to_string(), v.to_string())); }
        }
    }
    if normalize_share_auth_mode(&auth.mode) == "userpass" && !check_http_proxy_auth(&proxy_auth, &auth) {
        let _ = client.write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"multdnstt\"\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").await;
        return Ok(());
    }
    let cfg = engine.config();
    let timeout = if cfg.connect_timeout_sec > 0 { Duration::from_secs(cfg.connect_timeout_sec as u64) } else { Duration::from_secs(20) };
    if method.eq_ignore_ascii_case("CONNECT") {
        let target = ensure_port(uri.trim(), "443");
        let (host, port) = crate::transport::parse_target_addr(&target)?;
        let routed = match engine.resolve_mapped_dns_tcp_host(&cfg, &host) { Ok(h) => h, Err(_) => { let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").await; return Ok(()); } };
        let target = join_host_port(&routed, port);
        let upstream = match tcp_connect(&engine, &target, timeout).await {
            Ok(s) => s,
            Err(_) => { let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").await; return Ok(()); }
        };
        client.write_all(b"HTTP/1.1 200 Connection Established\r\nProxy-Agent: multdnstt\r\n\r\n").await.map_err(|e| e.to_string())?;
        pipe_streams(Box::new(client), upstream).await;
        return Ok(());
    }
    let (scheme, rest) = match uri.split_once("://") { Some(v) => v, None => { let _ = client.write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").await; return Ok(()); } };
    let (authority, path) = match rest.split_once('/') { Some((a, p)) => (a, format!("/{p}")), None => (rest, "/".to_string()) };
    let default_port = if scheme.eq_ignore_ascii_case("https") { "443" } else { "80" };
    let target = ensure_port(authority, default_port);
    let (host, port) = crate::transport::parse_target_addr(&target)?;
    let routed = match engine.resolve_mapped_dns_tcp_host(&cfg, &host) { Ok(h) => h, Err(_) => { let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").await; return Ok(()); } };
    let upstream_addr = join_host_port(&routed, port);
    let mut upstream = match tcp_connect(&engine, &upstream_addr, timeout).await {
        Ok(s) => s,
        Err(_) => { let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").await; return Ok(()); }
    };
    let mut out = format!("{method} {path} {}\r\n", parts[2]);
    let mut has_connection = false;
    for (k, v) in &extra_headers {
        if k.eq_ignore_ascii_case("Connection") { has_connection = true; }
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    if !has_connection { out.push_str("Connection: close\r\n"); }
    out.push_str("\r\n");
    upstream.write_all(out.as_bytes()).await.map_err(|e| e.to_string())?;
    if buf.len() > header_end { upstream.write_all(&buf[header_end..]).await.map_err(|e| e.to_string())?; }
    pipe_streams(Box::new(client), upstream).await;
    Ok(())
}

fn ensure_port(host: &str, default_port: &str) -> String {
    let h = host.trim();
    if h.starts_with('[') {
        if h.contains("]:") { return h.to_string(); }
        return format!("{h}:{default_port}");
    }
    if h.matches(':').count() == 1 { return h.to_string(); }
    format!("{h}:{default_port}")
}

async fn handle_udp_packet(engine: &Arc<EngineInner>, udp: &Arc<UdpSocket>, packet: &[u8], client: SocketAddr) {
    let parsed = match parse_socks_udp_datagram(packet) { Ok(p) => p, Err(e) => { engine.logs.debug("socks", &format!("bad udp datagram: {e}")); return; } };
    let cfg = engine.config();
    let (parsed, reply_alias) = match engine.resolve_mapped_udp_destination(&cfg, parsed) { Ok(v) => v, Err(e) => { engine.logs.warn("socks", &format!("udp destination rejected: {e}")); return; } };
    let dst = if let Some(ip) = parsed.ip {
        SocketAddr::new(ip, parsed.port)
    } else {
        match tokio::time::timeout(Duration::from_secs(6), tokio::net::lookup_host((parsed.host.as_str(), parsed.port))).await {
            Ok(Ok(mut it)) => match it.next() { Some(a) => a, None => return },
            _ => return,
        }
    };
    match udpgw_roundtrip(engine, dst, &parsed.payload).await {
        Ok((src, payload)) => {
            let src = reply_alias.map(|ip| SocketAddr::new(ip, src.port())).unwrap_or(src);
            let out = build_socks_udp_datagram(&src, &payload);
            let _ = udp.send_to(&out, client).await;
        }
        Err(e) => engine.logs.debug("socks", &format!("udp {dst} failed: {e}")),
    }
}

async fn udpgw_roundtrip(engine: &Arc<EngineInner>, dst: SocketAddr, payload: &[u8]) -> Result<(SocketAddr, Vec<u8>), String> {
    let cfg = engine.config();
    if !cfg.udpgw_enabled { return Err("udp gateway is disabled in settings".into()); }
    let clone = engine.pick_clone(&Default::default()).ok_or_else(|| "no healthy clone available".to_string())?;
    let sess = engine.live.lock().await.get(&clone.cfg.id).cloned().ok_or_else(|| "no transport session".to_string())?;
    let (host, port) = crate::transport::parse_target_addr(&cfg.udpgw_remote)?;
    let mut stream = sess.open_direct(&host, port, Duration::from_secs(10)).await?;
    let frame = encode_udpgw_frame(Some(dst), payload, 1, 0)?;
    stream.write_all(&frame).await.map_err(|e| e.to_string())?;
    stream.flush().await.map_err(|e| e.to_string())?;
    let mut len_buf = [0u8; 2];
    tokio::time::timeout(Duration::from_secs(10), stream.read_exact(&mut len_buf)).await.map_err(|_| "udpgw reply timeout".to_string())?.map_err(|e| e.to_string())?;
    let len = u16::from_le_bytes(len_buf) as usize;
    let mut body = vec![0u8; len];
    tokio::time::timeout(Duration::from_secs(10), stream.read_exact(&mut body)).await.map_err(|_| "udpgw reply timeout".to_string())?.map_err(|e| e.to_string())?;
    let mut frame = Vec::with_capacity(2 + len);
    frame.extend_from_slice(&len_buf);
    frame.extend_from_slice(&body);
    let reply = decode_udpgw_frame(&frame)?;
    let src = reply.src.ok_or_else(|| "udpgw reply has no source address".to_string())?;
    clone.touch_traffic();
    clone.rx_bytes.fetch_add(reply.payload.len() as i64, std::sync::atomic::Ordering::Relaxed);
    Ok((src, reply.payload))
}

async fn udpgw_bridge(engine: Arc<EngineInner>, client: TcpStream) -> Result<(), String> {
    let cfg = engine.config();
    if cfg.udpgw_remote.trim().is_empty() { return Err("udpgw remote is not set".into()); }
    let timeout = if cfg.connect_timeout_sec > 0 { Duration::from_secs(cfg.connect_timeout_sec as u64) } else { Duration::from_secs(30) };
    let remote = tcp_connect(&engine, cfg.udpgw_remote.trim(), timeout).await?;
    pipe_streams(Box::new(client), remote).await;
    Ok(())
}
