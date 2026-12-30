//! End-to-end test with a local mock dnstt + SSH + TCP echo + UDPGW server.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use data_encoding::BASE32_NOPAD;
use multdnstt_core::engine::Engine;
use multdnstt_core::socks::{parse_socks_udp_datagram, build_socks_udp_datagram, SOCKS_ATYP_IPV4};
use multdnstt_core::transport::{AssertSync, KcpStream};
use snow::params::NoiseParams;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt };
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::mpsc;

const SSH_KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW\nQyNTUxOQAAACBfi7Ld0WFcGfhHxTr0vrtUTDAdkyA2kPtNR8gWSDdVtwAAAKj2vYTZ9r2E\n2QAAAAtzc2gtZWQyNTUxOQAAACBfi7Ld0WFcGfhHxTr0vrtUTDAdkyA2kPtNR8gWSDdVtw\nAAAEB7AEXWk5WL6UnO/lXzvcJCXYt7aHvrjr5xo6g/L883zV+Lst3RYVwZ+EfFOvS+u1RM\nMB2TIDaQ+01HyBZIN1W3AAAAJWZiNjFmMzRkYmVlMjI0ZWJhMDViYTUxMzllQHJoajU1cj\nM0MDQ=\n-----END OPENSSH PRIVATE KEY-----\n";

fn dnstt_params() -> NoiseParams { "Noise_NK_25519_ChaChaPoly_BLAKE2s".parse().unwrap() }

struct MockSsh;

impl russh::server::Handler for MockSsh {
    type Error = russh::Error;

    async fn auth_password(&mut self, _user: &str, _password: &str) -> Result<russh::server::Auth, Self::Error> {
        Ok(russh::server::Auth::Accept)
    }

    async fn channel_open_direct_tcpip(
        &mut self,
        channel: russh::Channel<russh::server::Msg>,
        host_to_connect: &str,
        port_to_connect: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: russh::server::ChannelOpenHandle,
        _session: &mut russh::server::Session,
    ) -> Result<(), Self::Error> {
        let host = host_to_connect.to_string();
        reply.accept().await;
        tokio::spawn(async move {
            let Ok(upstream) = TcpStream::connect((host.as_str(), port_to_connect as u16)).await else { return };
            let ch = channel.into_stream();
            let (mut ur, mut uw) = tokio::io::split(upstream);
            let (mut cr, mut cw) = tokio::io::split(ch);
            let a = async move { let _ = tokio::io::copy(&mut ur, &mut cw).await; let _ = cw.shutdown().await; };
            let b = async move { let _ = tokio::io::copy(&mut cr, &mut uw).await; let _ = uw.shutdown().await; };
            tokio::select! { _ = a => {}, _ = b => {} }
        });
        Ok(())
    }
}

async fn noise_server<S>(mut inner: S, private_key: &[u8]) -> Result<AssertSync<tokio::io::Join<tokio::io::DuplexStream, tokio::io::DuplexStream>>, String>
where S: AsyncRead + AsyncWrite + Unpin + Send + 'static
{
    let builder = snow::Builder::new(dnstt_params()).prologue(b"dnstt 2020-04-13");
    let mut hs = builder.local_private_key(private_key).build_responder().map_err(|e| e.to_string())?;
    let mut l = [0u8; 2];
    inner.read_exact(&mut l).await.map_err(|e| e.to_string())?;
    let mut first = vec![0u8; u16::from_be_bytes(l) as usize];
    inner.read_exact(&mut first).await.map_err(|e| e.to_string())?;
    let mut payload = vec![0u8; 65535];
    let pn = hs.read_message(&first, &mut payload).map_err(|e| e.to_string())?;
    if pn != 0 { return Err("unexpected client payload".into()); }
    let mut reply = vec![0u8; 65535];
    let n = hs.write_message(&[], &mut reply).map_err(|e| e.to_string())?;
    inner.write_all(&(n as u16).to_be_bytes()).await.map_err(|e| e.to_string())?;
    inner.write_all(&reply[..n]).await.map_err(|e| e.to_string())?;
    inner.flush().await.map_err(|e| e.to_string())?;
    let transport = hs.into_transport_mode().map_err(|e| e.to_string())?;
    let cipher = Arc::new(tokio::sync::Mutex::new(transport));
    let (plain_read, mut decrypt_pipe) = tokio::io::duplex(256 * 1024);
    let (mut encrypt_pipe, plain_write) = tokio::io::duplex(256 * 1024);
    let (mut reader, mut writer) = tokio::io::split(inner);
    let c1 = Arc::clone(&cipher);
    tokio::spawn(async move {
        loop {
            let mut l = [0u8; 2];
            if reader.read_exact(&mut l).await.is_err() { break; }
            let mut ct = vec![0u8; u16::from_be_bytes(l) as usize];
            if reader.read_exact(&mut ct).await.is_err() { break; }
            let mut pt = vec![0u8; ct.len()];
            let m = { let mut c = c1.lock().await; c.read_message(&ct, &mut pt).ok() };
            let Some(m) = m else { break };
            if decrypt_pipe.write_all(&pt[..m]).await.is_err() { break; }
        }
    });
    let c2 = Arc::clone(&cipher);
    tokio::spawn(async move {
        let mut buf = vec![0u8; 4096];
        loop {
            let Ok(n) = encrypt_pipe.read(&mut buf).await else { break };
            if n == 0 { break; }
            let mut ct = vec![0u8; n + 16];
            let m = { let mut c = c2.lock().await; c.write_message(&buf[..n], &mut ct).ok() };
            let Some(m) = m else { break };
            if writer.write_all(&(m as u16).to_be_bytes()).await.is_err() { break; }
            if writer.write_all(&ct[..m]).await.is_err() { break; }
        }
    });
    Ok(AssertSync(tokio::io::join(plain_read, plain_write)))
}

fn read_name(data: &[u8], mut pos: usize) -> Result<(String, usize), ()> {
    let mut out = String::new();
    let mut jumped = false;
    let mut end = pos;
    loop {
        if pos >= data.len() { return Err(()); }
        let len = data[pos];
        if len & 0xc0 == 0xc0 {
            if pos + 1 >= data.len() { return Err(()); }
            let ptr = (((len & 0x3f) as usize) << 8) | data[pos + 1] as usize;
            if !jumped { end = pos + 2; jumped = true; }
            pos = ptr;
            continue;
        }
        if len & 0xc0 != 0 { return Err(()); }
        pos += 1;
        if len == 0 { if !jumped { end = pos; } break; }
        let n = len as usize;
        if pos + n > data.len() { return Err(()); }
        if !out.is_empty() { out.push('.'); }
        out.push_str(&String::from_utf8_lossy(&data[pos..pos + n]));
        pos += n;
    }
    Ok((out, end))
}

fn parse_tunnel_query(query: &[u8], domain: &str) -> Option<(String, Option<Vec<u8>>, usize)> {
    if query.len() < 12 { return None; }
    let (name, next) = read_name(query, 12).ok()?;
    let suffix = format!(".{domain}");
    if !name.to_ascii_lowercase().ends_with(&suffix) { return None; }
    let encoded = name[..name.len() - suffix.len()].replace('.', "");
    let raw = BASE32_NOPAD.decode(encoded.to_ascii_uppercase().as_bytes()).ok()?;
    if raw.len() < 9 { return None; }
    let cid = hex::encode(&raw[..8]);
    let marker = raw[8] as usize;
    if marker < 224 { return None; }
    let mut pos = 9 + (marker - 224);
    if pos > raw.len() { return None; }
    if pos == raw.len() { return Some((cid, None, next + 4)); }
    let n = raw[pos] as usize;
    pos += 1;
    if pos + n > raw.len() { return None; }
    Some((cid, Some(raw[pos..pos + n].to_vec()), next + 4))
}

fn build_tunnel_response(query: &[u8], qend: usize, payload: &[u8]) -> Vec<u8> {
    let mut out = query[..qend].to_vec();
    out[2] = 0x81; out[3] = 0x80;
    out[6] = 0; out[7] = 1; out[8..12].copy_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&[0xc0, 0x0c, 0x00, 0x10, 0x00, 0x01, 0, 0, 0, 0]);
    let mut rdata = Vec::new();
    for chunk in payload.chunks(255) {
        rdata.push(chunk.len() as u8);
        rdata.extend_from_slice(chunk);
    }
    out.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
    out.extend_from_slice(&rdata);
    out
}

async fn mock_dnstt_server(dns: Arc<UdpSocket>, domain: String, noise_private: Vec<u8>, public_key: String, ssh_keys: Arc<russh::server::Config>) {
    let mut stack: Option<(mpsc::UnboundedSender<Vec<u8>>, mpsc::UnboundedReceiver<Vec<u8>>, String)> = None;
    let mut buf = vec![0u8; 4096];
    loop {
        let Ok((n, peer)) = dns.recv_from(&mut buf).await else { break };
        let query = buf[..n].to_vec();
        let Some((cid, payload, qend)) = parse_tunnel_query(&query, &domain) else { continue };
        if stack.is_none() {
            let (in_tx, in_rx) = mpsc::unbounded_channel::<Vec<u8>>();
            let (out_tx, out_rx) = mpsc::unbounded_channel::<Vec<u8>>();
            let kcp = KcpStream::new(in_rx, out_tx, multdnstt_core::transport::dns_mtu(&domain), true, 0, 0);
            let priv_key = noise_private.clone();
            let ssh_cfg = Arc::clone(&ssh_keys);
            tokio::spawn(async move {
                let Ok(noise) = noise_server(kcp, &priv_key).await else { return };
                let mut sc = smux::Config::default();
                sc.version = 2;
                sc.enable_keep_alive = true;
                sc.keep_alive_interval = Duration::from_secs(30);
                sc.keep_alive_timeout = Duration::from_secs(120);
                let Ok(smux) = smux::Session::server(noise, sc).await else { return };
                loop {
                    let Ok(stream) = smux.accept_stream().await else { break };
                    let cfg = Arc::clone(&ssh_cfg);
                    tokio::spawn(async move {
                        if let Ok(running) = russh::server::run_stream(cfg, stream, MockSsh).await {
                            let _ = running.await;
                        }
                    });
                }
            });
            stack = Some((in_tx, out_rx, cid.clone()));
        }
        let (in_tx, out_rx, _) = stack.as_mut().unwrap();
        if let Some(p) = payload { let _ = in_tx.send(p); }
        tokio::time::sleep(Duration::from_millis(1)).await;
        let mut outgoing = Vec::new();
        while let Ok(pkt) = out_rx.try_recv() {
            outgoing.extend_from_slice(&(pkt.len() as u16).to_be_bytes());
            outgoing.extend_from_slice(&pkt);
        }
        let _ = public_key.as_str();
        let resp = build_tunnel_response(&query, qend, &outgoing);
        let _ = dns.send_to(&resp, peer).await;
    }
}

async fn start_tcp_echo() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = listener.accept().await else { break };
            tokio::spawn(async move {
                let mut b = [0u8; 4096];
                loop {
                    let Ok(n) = s.read(&mut b).await else { break };
                    if n == 0 { break; }
                    if s.write_all(&b[..n]).await.is_err() { break; }
                }
            });
        }
    });
    addr
}

async fn start_udp_echo() -> (Arc<UdpSocket>, SocketAddr) {
    let sock = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let addr = sock.local_addr().unwrap();
    let s2 = Arc::clone(&sock);
    tokio::spawn(async move {
        let mut b = vec![0u8; 4096];
        loop {
            let Ok((n, peer)) = s2.recv_from(&mut b).await else { break };
            let _ = s2.send_to(&b[..n], peer).await;
        }
    });
    (sock, addr)
}

async fn start_udpgw_server() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let udp = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    tokio::spawn(async move {
        loop {
            let Ok((mut conn, _)) = listener.accept().await else { break };
            let udp = Arc::clone(&udp);
            tokio::spawn(async move {
                loop {
                    let mut l = [0u8; 2];
                    if conn.read_exact(&mut l).await.is_err() { break; }
                    let len = u16::from_le_bytes(l) as usize;
                    if len < 8 { break; }
                    let mut body = vec![0u8; len];
                    if conn.read_exact(&mut body).await.is_err() { break; }
                    let flags = body[0];
                    if flags & 1 != 0 { continue; }
                    let conid = u16::from_le_bytes([body[1], body[2]]);
                    let ipv6 = flags & 8 != 0;
                    let (target, off) = if ipv6 {
                        let mut a = [0u8; 16]; a.copy_from_slice(&body[3..19]);
                        let port = u16::from_be_bytes([body[19], body[20]]);
                        (SocketAddr::new(std::net::IpAddr::V6(a.into()), port), 21)
                    } else {
                        let ip = std::net::Ipv4Addr::new(body[3], body[4], body[5], body[6]);
                        let port = u16::from_be_bytes([body[7], body[8]]);
                        (SocketAddr::new(std::net::IpAddr::V4(ip), port), 9)
                    };
                    if off > body.len() { break; }
                    let payload = &body[off..];
                    let _ = udp.send_to(payload, target).await;
                    let mut reply_buf = vec![0u8; 65535];
                    let Ok(Ok((n, src))) = tokio::time::timeout(Duration::from_secs(2), udp.recv_from(&mut reply_buf)).await else { continue };
                    let mut out_body = Vec::new();
                    out_body.push(0u8);
                    out_body.extend_from_slice(&conid.to_le_bytes());
                    match src.ip() {
                        std::net::IpAddr::V4(ip) => { out_body.extend_from_slice(&ip.octets()); out_body.extend_from_slice(&src.port().to_be_bytes()); }
                        std::net::IpAddr::V6(ip) => { out_body[0] |= 8; out_body.extend_from_slice(&ip.octets()); out_body.extend_from_slice(&src.port().to_be_bytes()); }
                    }
                    out_body.extend_from_slice(&reply_buf[..n]);
                    let mut frame = Vec::new();
                    frame.extend_from_slice(&(out_body.len() as u16).to_le_bytes());
                    frame.extend_from_slice(&out_body);
                    if conn.write_all(&frame).await.is_err() { break; }
                }
            });
        }
    });
    addr
}

fn free_port() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

async fn read_socks_reply(s: &mut TcpStream) {
    let mut h = [0u8; 4];
    s.read_exact(&mut h).await.unwrap();
    let mut rest = match h[3] { 1 => vec![0u8; 6], 4 => vec![0u8; 18], _ => vec![0u8; 0] };
    s.read_exact(&mut rest).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn clone_connects_and_carries_tcp_and_udp_through_mock_dnstt_ssh() {
    let tcp_echo = start_tcp_echo().await;
    let (_, udp_echo) = start_udp_echo().await;
    let udpgw_addr = start_udpgw_server().await;

    let noise_kp = snow::Builder::new(dnstt_params()).generate_keypair().unwrap();
    let ssh_key = russh::keys::PrivateKey::from_openssh(SSH_KEY).unwrap();
    let mut ssh_cfg = russh::server::Config::default();
    ssh_cfg.keys = vec![ssh_key];
    ssh_cfg.inactivity_timeout = Some(Duration::from_secs(120));
    let ssh_cfg = Arc::new(ssh_cfg);

    let dns = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let dns_addr = dns.local_addr().unwrap();
    let domain = "t.example.com".to_string();
    let pubkey_hex = hex::encode(&noise_kp.public);
    {
        let dns = Arc::clone(&dns);
        let domain = domain.clone();
        let noise_private = noise_kp.private.clone();
        let pubkey_hex = pubkey_hex.clone();
        let ssh_cfg = Arc::clone(&ssh_cfg);
        tokio::spawn(mock_dnstt_server(dns, domain, noise_private, pubkey_hex, ssh_cfg));
    }

    let socks_port = free_port();
    let mut hev_port = socks_port.wrapping_add(1).max(1024);
    if hev_port == socks_port || hev_port == 0 { hev_port = free_port(); }
    let udpgw_port = free_port();
    let cfg = format!(r#"{{
        "socksHost":"127.0.0.1","socksPort":{socks_port},"hevSocksPort":{hev_port},
        "logLevel":"debug","connectTimeoutSec":10,"maxConns":32,
        "healthCheckTimeoutSec":5,"healthCheckFailuresBeforeReconnect":5,
        "udpgwEnabled":true,"udpgwPort":{udpgw_port},"udpgwRemote":"{udpgw_addr}",
        "smartPool":{{"mode":"per_clone","strategy":"round_robin","queryDuplication":1,"maxConcurrent":8}},
        "clones":[{{
            "id":"c1","name":"c1","enabled":true,"domain":"{domain}","publicKey":"{pubkey_hex}",
            "sshHost":"mock.ssh","sshPort":22,"sshUser":"u","sshPassword":"p",
            "resolvers":[{{"id":"r1","name":"r1","type":"udp","address":"{dns_addr}"}}]
        }}]
    }}"#);
    let engine = Arc::new(Engine::new(&cfg).expect("config"));
    {
        let engine = Arc::clone(&engine);
        block_on_thread(move || engine.start()).await.expect("engine start");
    }

    let mut healthy = false;
    for _ in 0..80 {
        let snap: serde_json::Value = serde_json::from_str(&engine.snapshot()).unwrap();
        if snap["clones"][0]["state"] == "healthy" { healthy = true; break; }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if !healthy {
        panic!("clone did not become healthy; snapshot={} logs={}", engine.snapshot(), engine.drain_logs());
    }

    // TCP CONNECT through SOCKS5.
    let mut s = TcpStream::connect(("127.0.0.1", socks_port)).await.unwrap();
    s.write_all(&[5, 1, 0]).await.unwrap();
    let mut g = [0u8; 2];
    s.read_exact(&mut g).await.unwrap();
    assert_eq!(g, [5, 0]);
    let mut req = vec![5, 1, 0, 1];
    match tcp_echo.ip() { std::net::IpAddr::V4(ip) => req.extend_from_slice(&ip.octets()), _ => unreachable!() }
    req.extend_from_slice(&tcp_echo.port().to_be_bytes());
    s.write_all(&req).await.unwrap();
    read_socks_reply(&mut s).await;
    s.write_all(b"tcp-through-dnstt").await.unwrap();
    let mut got = [0u8; 17];
    tokio::time::timeout(Duration::from_secs(10), s.read_exact(&mut got)).await.expect("tcp timeout").unwrap();
    assert_eq!(&got, b"tcp-through-dnstt");

    // UDP ASSOCIATE and one datagram through the mock udpgw server.
    let mut ctl = TcpStream::connect(("127.0.0.1", socks_port)).await.unwrap();
    ctl.write_all(&[5, 1, 0]).await.unwrap();
    let mut g = [0u8; 2];
    ctl.read_exact(&mut g).await.unwrap();
    ctl.write_all(&[5, 3, 0, 1, 0, 0, 0, 0, 0, 0]).await.unwrap();
    let mut rh = [0u8; 4];
    ctl.read_exact(&mut rh).await.unwrap();
    assert_eq!(rh[1], 0);
    let mut addr = [0u8; 6];
    ctl.read_exact(&mut addr).await.unwrap();
    let relay = SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::new(addr[0], addr[1], addr[2], addr[3])), u16::from_be_bytes([addr[4], addr[5]]));

    let client_udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let mut dgram = vec![0, 0, 0, SOCKS_ATYP_IPV4];
    match udp_echo.ip() { std::net::IpAddr::V4(ip) => dgram.extend_from_slice(&ip.octets()), _ => unreachable!() }
    dgram.extend_from_slice(&udp_echo.port().to_be_bytes());
    dgram.extend_from_slice(b"udp-through-dnstt");
    client_udp.send_to(&dgram, relay).await.unwrap();
    let mut buf = vec![0u8; 2048];
    let (n, _) = tokio::time::timeout(Duration::from_secs(10), client_udp.recv_from(&mut buf)).await.expect("udp timeout").unwrap();
    let parsed = parse_socks_udp_datagram(&buf[..n]).unwrap();
    assert_eq!(parsed.payload, b"udp-through-dnstt");
    let _ = build_socks_udp_datagram(&udp_echo, b"x");

    {
        let engine = Arc::clone(&engine);
        block_on_thread(move || engine.stop()).await.expect("engine stop");
    }
}

async fn block_on_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || { let _ = tx.send(f()); });
    rx.await.unwrap()
}
