//! Live dnstt transport: smart-pool DNS packets, KCP, Noise and smux.

use std::collections::HashMap;
use std::io::Write;
use std::net::{SocketAddr, UdpSocket as StdUdpSocket};
use std::pin::Pin;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Weak};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use data_encoding::BASE32_NOPAD;
use kcp::Kcp;
use rand::RngCore;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::sync::mpsc;

use crate::config::{resolver_key, CloneConfig};
use crate::engine::EngineInner;
use crate::smart_pool::QueryOutcome;
use crate::resolvers::SmartPlanRequest;

const NUM_PADDING: usize = 3;
const NUM_PADDING_FOR_POLL: usize = 8;
const QUERY_TIMEOUT: Duration = Duration::from_millis(2500);

pub struct DnsPool {
    pool: Weak<EngineInner>,
    request: SmartPlanRequest,
    targets: HashMap<String, Arc<tokio::net::UdpSocket>>,
    client_id: [u8; 8],
    domain: String,
    id: AtomicU16,
    pending: Arc<tokio::sync::Mutex<HashMap<u16, Pending>>>,
    incoming_tx: mpsc::UnboundedSender<Vec<u8>>,
    handles: std::sync::Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

impl Drop for DnsPool {
    fn drop(&mut self) {
        if let Ok(mut h) = self.handles.lock() {
            for j in h.drain(..) { j.abort(); }
        }
    }
}

struct Pending {
    keys: Vec<String>,
    sent: Instant,
}

impl DnsPool {
    pub async fn connect(
        engine: &Arc<EngineInner>,
        clone_cfg: &CloneConfig,
    ) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<Vec<u8>>), String> {
        let domain = clone_cfg.domain.trim().trim_end_matches('.').to_ascii_lowercase();
        parse_domain(&domain).map_err(|e| format!("invalid tunnel domain: {e}"))?;
        let (targets_cfg, request) = engine.resolvers.smart_transport_for(clone_cfg);
        let Some(request) = request else { return Err("no resolvers in the Smart Resolver Pool for this clone".into()) };
        if targets_cfg.is_empty() { return Err("no resolvers in the Smart Resolver Pool for this clone".into()); }
        let mut client_id = [0u8; 8];
        rand::thread_rng().fill_bytes(&mut client_id);
        let mut targets = HashMap::new();
        let mut last_err = String::new();
        for t in &targets_cfg {
            if !t.resolver_type.eq_ignore_ascii_case("udp") { last_err = format!("unsupported resolver type {}", t.resolver_type); continue; }
            let addr = resolve_addr(&t.address).await?;
            let std_sock = StdUdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
            std_sock.set_nonblocking(true).map_err(|e| e.to_string())?;
            protect_socket(engine, &std_sock);
            let sock = tokio::net::UdpSocket::from_std(std_sock).map_err(|e| e.to_string())?;
            sock.connect(addr).await.map_err(|e| format!("resolver {}: {e}", t.address))?;
            targets.insert(resolver_key(t), Arc::new(sock));
        }
        if targets.is_empty() { return Err(if last_err.is_empty() { "no valid resolvers".into() } else { last_err }); }
        let (incoming_tx, incoming_rx) = mpsc::unbounded_channel();
        let pending = Arc::new(tokio::sync::Mutex::new(HashMap::new()));
        let dns = Arc::new(Self {
            pool: Arc::downgrade(engine), request, targets, client_id, domain,
            id: AtomicU16::new(rand::thread_rng().next_u32() as u16), pending, incoming_tx, handles: std::sync::Mutex::new(Vec::new()),
        });
        for (key, sock) in &dns.targets {
            let key = key.clone();
            let sock = Arc::clone(sock);
            let weak = Arc::downgrade(&dns);
            let j = tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                loop {
                    let Ok(n) = sock.recv(&mut buf).await else { break };
                    let Some(dns2) = weak.upgrade() else { break };
                    dns2.handle_response(&key, &buf[..n]).await;
                }
            });
            dns.handles.lock().unwrap().push(j);
        }
        let weak = Arc::downgrade(&dns);
        let j = tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(200));
            loop {
                tick.tick().await;
                let Some(dns3) = weak.upgrade() else { break };
                let expired = {
                    let mut p = dns3.pending.lock().await;
                    let now = Instant::now();
                    let ids: Vec<u16> = p.iter().filter(|(_, v)| now.duration_since(v.sent) >= QUERY_TIMEOUT).map(|(k, _)| *k).collect();
                    ids.into_iter().filter_map(|id| p.remove(&id)).collect::<Vec<_>>()
                };
                for item in expired {
                    if let Some(e) = dns3.pool.upgrade() {
                        for k in item.keys { e.resolvers.smart_report(&k, 0, QueryOutcome::Timeout); }
                    }
                }
            }
        });
        dns.handles.lock().unwrap().push(j);
        Ok((dns, incoming_rx))
    }

    async fn handle_response(&self, from_key: &str, data: &[u8]) {
        if data.len() < 12 || data[2] & 0x80 == 0 { return; }
        let id = u16::from_be_bytes([data[0], data[1]]);
        let rcode = data[3] & 0x0f;
        let item = self.pending.lock().await.remove(&id);
        let Some(item) = item else { return };
        if rcode == 2 || rcode == 5 {
            if let Some(e) = self.pool.upgrade() {
                if item.keys.iter().any(|k| k == from_key) {
                    e.resolvers.smart_report(from_key, 0, QueryOutcome::RateLimited);
                }
                for k in &item.keys { if k != from_key { e.resolvers.smart_report(k, 0, QueryOutcome::Shadowed); } }
            }
            return;
        }
        let Some(payload) = response_payload(data, &self.domain) else { return };
        if let Some(e) = self.pool.upgrade() {
            for k in &item.keys {
                if k == from_key {
                    let rtt = item.sent.elapsed().as_millis().min(i64::MAX as u128) as i64;
                    e.resolvers.smart_report(k, rtt, QueryOutcome::Success);
                } else {
                    e.resolvers.smart_report(k, 0, QueryOutcome::Shadowed);
                }
            }
        }
        let mut pos = 0usize;
        while pos + 2 <= payload.len() {
            let n = u16::from_be_bytes([payload[pos], payload[pos + 1]]) as usize;
            pos += 2;
            if pos + n > payload.len() { break; }
            let _ = self.incoming_tx.send(payload[pos..pos + n].to_vec());
            pos += n;
        }
    }

    pub fn spawn_sender(self: &Arc<Self>, mut out_rx: mpsc::UnboundedReceiver<Vec<u8>>) {
        let dns = Arc::clone(self);
        tokio::spawn(async move {
            let mut delay = Duration::from_millis(500);
            let timer = tokio::time::sleep(delay);
            tokio::pin!(timer);
            loop {
                tokio::select! {
                    payload = out_rx.recv() => {
                        let Some(payload) = payload else { break };
                        let _ = dns.send_payload(&payload).await;
                        delay = Duration::from_millis(500);
                        timer.as_mut().reset(tokio::time::Instant::now() + delay);
                    }
                    _ = &mut timer => {
                        // Idle poll: an empty query pulls queued downstream KCP data.
                        let _ = dns.send_payload(&[]).await;
                        delay = (delay * 2).min(Duration::from_secs(10));
                        timer.as_mut().reset(tokio::time::Instant::now() + delay);
                    }
                }
            }
        });
    }

    async fn send_payload(&self, payload: &[u8]) -> Result<(), String> {
        if payload.len() >= 224 { return Err("dns packet too long".into()); }
        let Some(engine) = self.pool.upgrade() else { return Err("engine closed".into()); };
        let planned = engine.resolvers.smart_plan(self.request.clone());
        let mut targets: Vec<(String, Arc<tokio::net::UdpSocket>)> = Vec::new();
        for t in planned {
            let key = resolver_key(&t);
            if let Some(s) = self.targets.get(&key) {
                if !targets.iter().any(|(k, _)| *k == key) { targets.push((key, Arc::clone(s))); }
            } else {
                let _ = engine.resolvers.smart_report(&key, 0, QueryOutcome::Shadowed);
            }
        }
        if targets.is_empty() { return Err("smart resolver pool returned no usable target".into()); }
        let mut query = build_query(&self.client_id, &self.domain, payload);
        let id = self.id.fetch_add(1, Ordering::Relaxed);
        query[0] = (id >> 8) as u8;
        query[1] = id as u8;
        let keys: Vec<String> = targets.iter().map(|(k, _)| k.clone()).collect();
        self.pending.lock().await.insert(id, Pending { keys, sent: Instant::now() });
        let mut sent = 0;
        for (key, sock) in &targets {
            if let Err(e) = sock.send(&query).await {
                let _ = engine.resolvers.smart_report(key, 0, QueryOutcome::Error);
                eprintln!("resolver write {key}: {e}");
            } else { sent += 1; }
        }
        if sent == 0 { self.pending.lock().await.remove(&id); return Err("resolver pool write failed".into()); }
        Ok(())
    }
}

fn protect_socket(engine: &Arc<EngineInner>, sock: &StdUdpSocket) {
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        let _ = engine.protect_fd(sock.as_raw_fd());
    }
    #[cfg(not(unix))]
    { let _ = (engine, sock); }
}

async fn resolve_addr(raw: &str) -> Result<SocketAddr, String> {
    if let Ok(a) = raw.parse::<SocketAddr>() { return Ok(a); }
    let mut it = tokio::net::lookup_host(raw).await.map_err(|e| format!("resolve resolver {raw}: {e}"))?;
    it.next().ok_or_else(|| format!("resolver host {raw} has no addresses"))
}

fn parse_domain(domain: &str) -> Result<Vec<String>, String> {
    if domain.is_empty() || domain.len() > 253 { return Err("bad domain".into()); }
    let mut out = Vec::new();
    for label in domain.split('.') {
        if label.is_empty() || label.len() > 63 { return Err("bad domain label".into()); }
        out.push(label.to_string());
    }
    Ok(out)
}

fn build_query(client_id: &[u8; 8], domain: &str, payload: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(256);
    raw.extend_from_slice(client_id);
    let pad = if payload.is_empty() { NUM_PADDING_FOR_POLL } else { NUM_PADDING };
    raw.push(224 + pad as u8);
    let mut random = vec![0u8; pad];
    rand::thread_rng().fill_bytes(&mut random);
    raw.extend_from_slice(&random);
    if !payload.is_empty() {
        raw.push(payload.len() as u8);
        raw.extend_from_slice(payload);
    }
    let encoded = BASE32_NOPAD.encode(&raw).to_ascii_lowercase();
    let labels = parse_domain(domain).expect("validated domain");
    let mut name = Vec::new();
    for chunk in encoded.as_bytes().chunks(63) {
        name.push(chunk.len() as u8);
        name.extend_from_slice(chunk);
    }
    for label in labels {
        name.push(label.len() as u8);
        name.extend_from_slice(label.as_bytes());
    }
    name.push(0);
    let id = rand::thread_rng().next_u32() as u16;
    let mut q = Vec::with_capacity(name.len() + 40);
    q.extend_from_slice(&id.to_be_bytes());
    q.extend_from_slice(&[0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01]);
    q.extend_from_slice(&name);
    q.extend_from_slice(&[0x00, 0x10, 0x00, 0x01]);
    q.extend_from_slice(&[0x00, 0x00, 0x29, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    q
}

fn read_name(data: &[u8], mut pos: usize) -> Result<(String, usize), ()> {
    let mut out = String::new();
    let mut jumped = false;
    let mut end = pos;
    let mut guard = 0;
    loop {
        guard += 1;
        if guard > 128 || pos >= data.len() { return Err(()); }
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
        let len = len as usize;
        if pos + len > data.len() { return Err(()); }
        if !out.is_empty() { out.push('.'); }
        out.push_str(&String::from_utf8_lossy(&data[pos..pos + len]).to_ascii_lowercase());
        pos += len;
    }
    Ok((out, end))
}

fn response_payload(data: &[u8], domain: &str) -> Option<Vec<u8>> {
    if data.len() < 12 || data[2] & 0x80 == 0 || data[3] & 0x0f != 0 { return None; }
    let qd = u16::from_be_bytes([data[4], data[5]]) as usize;
    let an = u16::from_be_bytes([data[6], data[7]]) as usize;
    let mut pos = 12usize;
    for _ in 0..qd {
        let (name, next) = read_name(data, pos).ok()?;
        if name != domain && !name.ends_with(&format!(".{domain}")) { return None; }
        pos = next + 4;
        if pos > data.len() { return None; }
    }
    for _ in 0..an {
        let (_, next) = read_name(data, pos).ok()?;
        pos = next;
        if pos + 10 > data.len() { return None; }
        let rtype = u16::from_be_bytes([data[pos], data[pos + 1]]);
        let rdlen = u16::from_be_bytes([data[pos + 8], data[pos + 9]]) as usize;
        pos += 10;
        if pos + rdlen > data.len() { return None; }
        if rtype == 16 {
            let mut out = Vec::new();
            let mut p = pos;
            while p < pos + rdlen {
                let l = data[p] as usize;
                p += 1;
                if p + l > pos + rdlen { return None; }
                out.extend_from_slice(&data[p..p + l]);
                p += l;
            }
            return Some(out);
        }
        pos += rdlen;
    }
    None
}

// ---------- KCP stream ----------

struct SenderOutput(mpsc::UnboundedSender<Vec<u8>>);
impl Write for SenderOutput {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.send(buf.to_vec()).map_err(|_| std::io::Error::new(std::io::ErrorKind::BrokenPipe, "kcp closed"))?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}

pub struct KcpStream {
    tx: mpsc::UnboundedSender<Vec<u8>>,
    rx: mpsc::UnboundedReceiver<Vec<u8>>,
    buf: Vec<u8>,
    pos: usize,
}

fn kcp_window(bytes: usize) -> u16 {
    let mut w = if bytes > 0 { bytes / 8192 } else { 64 };
    if w < 64 { w = 64; }
    if w > 512 { w = 512; }
    w as u16
}

impl KcpStream {
    pub fn new(
        dns_in: mpsc::UnboundedReceiver<Vec<u8>>,
        dns_out_tx: mpsc::UnboundedSender<Vec<u8>>,
        mtu: usize,
        no_delay: bool,
        send_bytes: usize,
        recv_bytes: usize,
    ) -> Self {
        let (app_tx, mut app_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (out_tx, rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (out_kcp_tx, mut out_kcp_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let mut dns_in = dns_in;
        tokio::spawn(async move {
            let mut kcp: Kcp<SenderOutput> = Kcp::new_stream(0, SenderOutput(out_kcp_tx));
            let _ = kcp.set_mtu(mtu);
            if no_delay { kcp.set_nodelay(true, 10, 2, true); } else { kcp.set_nodelay(false, 0, 0, true); }
            kcp.set_wndsize(kcp_window(send_bytes), kcp_window(recv_bytes));
            let start = Instant::now();
            let mut tick = tokio::time::interval(Duration::from_millis(10));
            loop {
                tokio::select! {
                    data = app_rx.recv() => {
                        let Some(data) = data else { break };
                        let _ = kcp.send(&data);
                    }
                    pkt = dns_in.recv() => {
                        let Some(pkt) = pkt else { break };
                        let _ = kcp.input(&pkt);
                    }
                    _ = tick.tick() => {}
                }
                let now = (start.elapsed().as_millis() as u32).wrapping_add(1);
                let _ = kcp.update(now);
                let _ = kcp.flush();
                while let Ok(peek) = kcp.peeksize() {
                    if peek == 0 { break; }
                    let mut buf = vec![0u8; peek];
                    match kcp.recv(&mut buf) {
                        Ok(n) => { let _ = out_tx.send(buf[..n].to_vec()); }
                        Err(_) => break,
                    }
                }
                while let Ok(pkt) = out_kcp_rx.try_recv() {
                    let _ = dns_out_tx.send(pkt);
                }
            }
        });
        Self { tx: app_tx, rx, buf: Vec::new(), pos: 0 }
    }
}

impl AsyncRead for KcpStream {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        if self.pos >= self.buf.len() {
            match self.rx.poll_recv(cx) {
                Poll::Ready(Some(v)) => { self.buf = v; self.pos = 0; }
                Poll::Ready(None) => return Poll::Ready(Ok(())),
                Poll::Pending => return Poll::Pending,
            }
        }
        let n = (self.buf.len() - self.pos).min(buf.remaining());
        buf.put_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for KcpStream {
    fn poll_write(self: Pin<&mut Self>, _cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        self.tx.send(buf.to_vec()).map_err(|_| std::io::Error::new(std::io::ErrorKind::BrokenPipe, "kcp closed"))?;
        Poll::Ready(Ok(buf.len()))
    }
    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> { Poll::Ready(Ok(())) }
    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> { Poll::Ready(Ok(())) }
}

// ---------- Noise stream ----------

pub struct AssertSync<T>(pub T);
unsafe impl<T: Send> Sync for AssertSync<T> {}

impl<T: AsyncRead + Unpin> AsyncRead for AssertSync<T> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.0).poll_read(cx, buf)
    }
}
impl<T: AsyncWrite + Unpin> AsyncWrite for AssertSync<T> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}

pub type NoiseIo = AssertSync<tokio::io::Join<tokio::io::DuplexStream, tokio::io::DuplexStream>>;

pub async fn noise_client<S>(mut inner: S, public_key_hex: &str) -> Result<NoiseIo, String>
where S: AsyncRead + AsyncWrite + Unpin + Send + 'static
{
    let key_hex = public_key_hex.trim().trim_start_matches("0x").trim_start_matches("0X");
    let key_vec = hex::decode(key_hex).map_err(|e| format!("invalid public key: {e}"))?;
    if key_vec.len() != 32 { return Err("invalid public key length".into()); }
    let params = "Noise_NK_25519_ChaChaPoly_BLAKE2s".parse().map_err(|e| format!("noise params: {e}"))?;
    let builder = snow::Builder::new(params).prologue(b"dnstt 2020-04-13");
    let mut hs = builder.remote_public_key(&key_vec).build_initiator().map_err(|e| format!("noise handshake init: {e}"))?;
    let mut msg = vec![0u8; 65535];
    let n = hs.write_message(&[], &mut msg).map_err(|e| format!("noise write handshake: {e}"))?;
    inner.write_all(&(n as u16).to_be_bytes()).await.map_err(|e| e.to_string())?;
    inner.write_all(&msg[..n]).await.map_err(|e| e.to_string())?;
    inner.flush().await.map_err(|e| e.to_string())?;
    let mut len_buf = [0u8; 2];
    inner.read_exact(&mut len_buf).await.map_err(|e| format!("noise handshake read: {e}"))?;
    let len = u16::from_be_bytes(len_buf) as usize;
    let mut reply = vec![0u8; len];
    inner.read_exact(&mut reply).await.map_err(|e| format!("noise handshake body: {e}"))?;
    let mut payload = vec![0u8; 65535];
    let pn = hs.read_message(&reply, &mut payload).map_err(|e| format!("noise handshake verify: {e}"))?;
    if pn != 0 { return Err("unexpected server payload".into()); }
    let transport = hs.into_transport_mode().map_err(|e| format!("noise transport: {e}"))?;
    let cipher = Arc::new(tokio::sync::Mutex::new(transport));

    let (plain_read, mut decrypt_pipe) = tokio::io::duplex(256 * 1024);
    let (mut encrypt_pipe, plain_write) = tokio::io::duplex(256 * 1024);
    let (mut reader, mut writer) = tokio::io::split(inner);
    let c1 = Arc::clone(&cipher);
    tokio::spawn(async move {
        loop {
            let mut l = [0u8; 2];
            if reader.read_exact(&mut l).await.is_err() { break; }
            let n = u16::from_be_bytes(l) as usize;
            let mut ct = vec![0u8; n];
            if reader.read_exact(&mut ct).await.is_err() { break; }
            let mut pt = vec![0u8; n];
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
            let p = &buf[..n];
            let mut ct = vec![0u8; p.len() + 16];
            let m = { let mut c = c2.lock().await; c.write_message(p, &mut ct).ok() };
            let Some(m) = m else { break };
            if writer.write_all(&(m as u16).to_be_bytes()).await.is_err() { break; }
            if writer.write_all(&ct[..m]).await.is_err() { break; }
        }
    });
    Ok(AssertSync(tokio::io::join(plain_read, plain_write)))
}

pub fn dns_mtu(domain: &str) -> usize {
    let labels = parse_domain(domain).unwrap_or_default();
    let mut cap = 255usize - 1;
    for l in &labels { cap = cap.saturating_sub(l.len() + 1); }
    cap = cap * 63 / 64;
    cap = cap * 5 / 8;
    cap.saturating_sub(8 + 1 + NUM_PADDING + 1)
}

pub fn parse_target_addr(raw: &str) -> Result<(String, u16), String> {
    let raw = raw.trim();
    if raw.is_empty() { return Err("empty target".into()); }
    if let Some((h, p)) = raw.rsplit_once(':') {
        let port = p.parse::<u16>().map_err(|_| format!("bad target port: {raw}"))?;
        return Ok((h.trim_matches(|c| c == '[' || c == ']').to_string(), port));
    }
    Err(format!("bad target address: {raw}"))
}
