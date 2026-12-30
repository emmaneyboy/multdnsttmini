//! Live clone sessions: dnstt + SSH and the clone supervisor.

use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::sync::watch;

use crate::clone::{Clone, HealthState};
use crate::engine::EngineInner;
use crate::transport::{dns_mtu, noise_client, parse_target_addr, DnsPool, KcpStream};

pub trait AsyncStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> AsyncStream for T {}

pub struct Counting<S> {
    inner: S,
    clone: Weak<Clone>,
    active: bool,
}

impl<S> Counting<S> {
    fn new(inner: S, clone: &Arc<Clone>) -> Self {
        clone.active_conns.fetch_add(1, Ordering::Relaxed);
        clone.total_conns.fetch_add(1, Ordering::Relaxed);
        clone.touch_traffic();
        Self { inner, clone: Arc::downgrade(clone), active: true }
    }
    fn done(&mut self) {
        if self.active {
            self.active = false;
            if let Some(c) = self.clone.upgrade() { c.active_conns.fetch_sub(1, Ordering::Relaxed); }
        }
    }
}

impl<S> Drop for Counting<S> {
    fn drop(&mut self) { self.done(); }
}

impl<S: AsyncRead + Unpin> AsyncRead for Counting<S> {
    fn poll_read(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>, buf: &mut tokio::io::ReadBuf<'_>) -> std::task::Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let r = std::pin::Pin::new(&mut self.inner).poll_read(cx, buf);
        let n = buf.filled().len().saturating_sub(before);
        if n > 0 {
            if let Some(c) = self.clone.upgrade() {
                c.rx_bytes.fetch_add(n as i64, Ordering::Relaxed);
                c.touch_traffic();
            }
        }
        r
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Counting<S> {
    fn poll_write(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>, buf: &[u8]) -> std::task::Poll<std::io::Result<usize>> {
        let r = std::pin::Pin::new(&mut self.inner).poll_write(cx, buf);
        if let std::task::Poll::Ready(Ok(n)) = &r {
            if *n > 0 {
                if let Some(c) = self.clone.upgrade() {
                    c.tx_bytes.fetch_add(*n as i64, Ordering::Relaxed);
                    c.touch_traffic();
                }
            }
        }
        r
    }
    fn poll_flush(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[derive(Clone)]
struct ClientHandler;
impl russh::client::Handler for ClientHandler {
    type Error = russh::Error;
    async fn check_server_key(&mut self, _key: &russh::keys::PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

pub struct LiveSession {
    pub clone: Arc<Clone>,
    ssh: russh::client::Handle<ClientHandler>,
    smux: crate::smux::Session,
}

impl LiveSession {
    pub async fn open_direct(&self, host: &str, port: u16, timeout: Duration) -> Result<Box<dyn AsyncStream>, String> {
        let fut = self.ssh.channel_open_direct_tcpip(host.to_string(), port as u32, "127.0.0.1", 0);
        let channel = tokio::time::timeout(timeout, fut).await.map_err(|_| "direct-tcpip dial timeout".to_string())?.map_err(|e| format!("direct-tcpip: {e}"))?;
        let stream = channel.into_stream();
        Ok(Box::new(Counting::new(stream, &self.clone)))
    }

    pub fn is_closed(&self) -> bool { self.ssh.is_closed() || self.smux.is_closed() }

    pub async fn close(&self) {
        self.ssh.disconnect(russh::Disconnect::ByApplication, "", "en").await.ok();
        self.smux.close();
        self.clone.close_live_session();
    }
}

pub async fn connect(engine: &Arc<EngineInner>, clone: &Arc<Clone>) -> Result<LiveSession, String> {
    let cfg = engine.config();
    let ccfg = &clone.cfg;
    if ccfg.domain.trim().is_empty() { return Err("profile has no dnstt domain".into()); }
    if ccfg.public_key.trim().is_empty() { return Err("profile has no dnstt public key".into()); }
    let mtu = dns_mtu(&ccfg.domain);
    if mtu < 80 { return Err(format!("domain {} leaves only {mtu} bytes for tunnel payload", ccfg.domain)); }
    let (dns, dns_in) = DnsPool::connect(engine, ccfg).await?;
    let (kcp_dns_tx, kcp_dns_rx) = tokio::sync::mpsc::unbounded_channel();
    dns.spawn_sender(kcp_dns_rx);
    let kcp = KcpStream::new(dns_in, kcp_dns_tx, mtu, cfg.kcp_no_delay, cfg.send_buffer_bytes() as usize, cfg.recv_buffer_bytes() as usize);
    let noise = noise_client(kcp, &ccfg.public_key).await.map_err(|e| format!("noise handshake: {e}"))?;
    let (smux, stream) = crate::smux::client(noise, cfg.recv_buffer_bytes() as usize)
        .await
        .map_err(|e| format!("open dnstt stream: {e}"))?;
    // The default banner ("SSH-2.0-russh_x.y") identifies this app in server logs.
    let mut ssh_cfg = russh::client::Config::default();
    ssh_cfg.client_id = russh::SshId::Standard("SSH-2.0-OpenSSH_9.6".into());
    let ssh_cfg = Arc::new(ssh_cfg);
    let mut ssh = russh::client::connect_stream(ssh_cfg, stream, ClientHandler).await.map_err(|e| format!("ssh handshake: {e}"))?;
    let user = ccfg.ssh_user.trim().to_string();
    let mut authed = false;
    if !ccfg.ssh_private_key.trim().is_empty() {
        // Accepts OpenSSH and PEM (PKCS#1 / PKCS#8) keys.
        match russh::keys::decode_secret_key(ccfg.ssh_private_key.trim(), None) {
            Ok(key) => {
                // RSA keys must be signed with SHA-2: OpenSSH 8.8+ rejects ssh-rsa (SHA-1).
                // The hash is ignored for other key types.
                let hash = ssh.best_supported_rsa_hash().await.ok().flatten().unwrap_or(Some(russh::keys::HashAlg::Sha256));
                let key = russh::keys::PrivateKeyWithHashAlg::new(Arc::new(key), hash);
                match ssh.authenticate_publickey(user.clone(), key).await {
                    Ok(russh::client::AuthResult::Success) => authed = true,
                    Ok(_) => {}
                    Err(e) => clone.logf("warn", &format!("ssh private key auth failed: {e}")),
                }
            }
            Err(e) => clone.logf("warn", &format!("ssh private key could not be parsed: {e}")),
        }
    }
    if !authed {
        let pass = ccfg.ssh_password.clone();
        match ssh.authenticate_password(user, pass).await {
            Ok(russh::client::AuthResult::Success) => authed = true,
            Ok(_) => return Err("ssh authentication rejected".into()),
            Err(e) => return Err(format!("ssh authentication: {e}")),
        }
    }
    if !authed { return Err("ssh authentication failed".into()); }
    Ok(LiveSession { clone: Arc::clone(clone), ssh, smux })
}

pub async fn tcp_connect(engine: &Arc<EngineInner>, target: &str, timeout: Duration) -> Result<Box<dyn AsyncStream>, String> {
    let (host, port) = parse_target_addr(target)?;
    let mut tried = HashSet::new();
    let mut last_err = String::new();
    for _ in 0..3 {
        let Some(clone) = engine.pick_clone(&tried) else { break };
        tried.insert(clone.cfg.id.clone());
        let sess = { engine.live.lock().await.get(&clone.cfg.id).cloned() };
        let Some(sess) = sess else { last_err = "no transport session".into(); continue };
        clone.opening.fetch_add(1, Ordering::Relaxed);
        let r = sess.open_direct(&host, port, timeout).await;
        clone.opening.fetch_sub(1, Ordering::Relaxed);
        match r {
            Ok(s) => {
                clone.note_success();
                engine.logs.debug("socks", &format!("connected {target} via clone {}", clone.cfg.name));
                return Ok(s);
            }
            Err(e) => {
                if !crate::clone::is_non_transport_dial_error(&e) { clone.note_failure(&e); }
                last_err = e;
            }
        }
    }
    Err(if last_err.is_empty() { "no healthy clone available".into() } else { last_err })
}

async fn probe_once(engine: &Arc<EngineInner>, clone: &Arc<Clone>) -> Result<u64, String> {
    let target = clone.cfg.effective_keep_alive(&engine.config().keep_alive_target);
    let (host, port) = parse_target_addr(&target)?;
    let sess = { engine.live.lock().await.get(&clone.cfg.id).cloned() };
    let Some(sess) = sess else { return Err("clone transport not connected".into()) };
    let start = std::time::Instant::now();
    let mut stream = sess.open_direct(&host, port, clone.health_check_timeout()).await?;
    let _ = stream.shutdown().await;
    Ok(start.elapsed().as_millis() as u64)
}

async fn sleep_or_stop(secs: u64, shutdown: &mut watch::Receiver<bool>) -> bool {
    if *shutdown.borrow() { return false; }
    tokio::select! {
        _ = tokio::time::sleep(Duration::from_secs(secs)) => true,
        _ = shutdown.changed() => false,
    }
}

pub fn start_clones_with_shutdown(engine: &Arc<EngineInner>, shutdown: watch::Receiver<bool>) {
    spawn_clone_list(engine, &engine.clone_list(), shutdown);
}

pub fn spawn_clone_list(engine: &Arc<EngineInner>, clones: &[Arc<Clone>], shutdown: watch::Receiver<bool>) {
    for clone in clones {
        let e = Arc::clone(engine);
        let rx = shutdown.clone();
        tokio::spawn(supervise(e, Arc::clone(clone), rx));
    }
}

async fn supervise(engine: Arc<EngineInner>, clone: Arc<Clone>, mut shutdown: watch::Receiver<bool>) {
    if !clone.cfg.enabled {
        clone.set_state(HealthState::Disabled, "");
        return;
    }
    clone.log_event("info", "supervisor_started", "phase=connect");
    let mut backoff = 1u64;
    let max_reconnect = engine.config().max_reconnect;
    let mut _failures = 0i64;
    loop {
        if *shutdown.borrow() { break; }
        clone.set_state(HealthState::Connecting, "");
        clone.log_event("info", "connect_attempt", "phase=connect");
        let timeout = clone.connect_timeout();
        let result = tokio::select! {
            r = tokio::time::timeout(timeout, connect(&engine, &clone)) => r,
            _ = shutdown.changed() => break,
        };
        let sess = Arc::new(match result {
            Ok(Ok(s)) => s,
            Ok(Err(err)) => {
                _failures = clone.fail(&err);
                let event = crate::clone::classify_connect_error(Some(&err));
                clone.log_event("warn", event, &format!("classification={event} attempt_failures={_failures} detail=\"{}\"", clone.safe_err_text(&err)));
                if max_reconnect > 0 && _failures >= max_reconnect {
                    clone.set_state(HealthState::Quarantined, &clone.safe_err_text(&err));
                    clone.log_event("warn", "clone_quarantined", "duration_s=30 failed_attempts=30");
                    clone.reset_failures();
                    if !sleep_or_stop(30, &mut shutdown).await { break; }
                    backoff = 1;
                } else {
                    clone.set_state(HealthState::Reconnecting, &clone.safe_err_text(&err));
                    if !sleep_or_stop(backoff, &mut shutdown).await { break; }
                    backoff = (backoff * 2).min(30);
                }
                continue;
            }
            Err(_) => {
                let err = "connection timed out";
                _failures = clone.fail(err);
                clone.log_event("warn", "connect_timeout", &format!("attempt_failures={_failures} detail=\"{err}\""));
                clone.set_state(HealthState::Reconnecting, err);
                if !sleep_or_stop(backoff, &mut shutdown).await { break; }
                backoff = (backoff * 2).min(30);
                continue;
            }
        });
        _failures = 0;
        backoff = 1;
        let live = Arc::clone(&sess);
        {
            let mut map = engine.live.lock().await;
            map.insert(clone.cfg.id.clone(), Arc::clone(&live));
        }
        clone.install_live_session();
        clone.mark_open();
        clone.reconnect.mark_session_installed();
        clone.set_state(HealthState::Healthy, "");
        clone.log_event("info", "session_connected", "resolver=smart-pool");

        let probe_interval = clone.health_check_interval();
        loop {
            if *shutdown.borrow() { break; }
            if live.is_closed() {
                clone.log_event("warn", "session_terminated", "detail=\"ssh transport session terminated\"");
                break;
            }
            if let Some(reason) = clone.reconnect.pending_accepted() {
                clone.log_event("warn", "reconnect_requested", &format!("reason=\"{reason}\" evidence=true"));
                break;
            }
            let mut waited = 0u64;
            let mut requested = false;
            while waited < probe_interval.as_secs().max(1) {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(250)) => { waited += 1; if waited % 4 == 0 && clone.reconnect.pending_accepted().is_some() { requested = true; break; } }
                    _ = shutdown.changed() => { requested = true; break; }
                }
                if live.is_closed() || clone.reconnect.pending_accepted().is_some() { requested = true; break; }
                if waited * 250 >= probe_interval.as_millis() as u64 { break; }
            }
            if *shutdown.borrow() { break; }
            if clone.reconnect.pending_accepted().is_some() {
                clone.log_event("warn", "reconnecting", &format!("reason=\"{}\"", clone.reconnect.pending_accepted().unwrap_or_default()));
                break;
            }
            if live.is_closed() { break; }
            let _ = requested;
            match probe_once(&engine, &clone).await {
                Ok(rtt) => {
                    clone.set_latency(rtt as i64);
                    clone.note_success();
                    let out = clone.evaluate_health_check(None);
                    if out.recovered { clone.log_event("info", "clone_recovered", "reason=successful_health_checks"); }
                    clone.log_event("info", "health_check_ok", &format!("rtt_ms={rtt}"));
                }
                Err(err) => {
                    let out = clone.evaluate_health_check(Some(&err));
                    if out.request_reconnect {
                        clone.log_event("warn", "reconnecting", &format!("reason=\"{}\"", out.reason));
                        break;
                    }
                }
            }
        }
        {
            let mut map = engine.live.lock().await;
            map.remove(&clone.cfg.id);
        }
        let live = match Arc::try_unwrap(sess) { Ok(s) => s, Err(_) => continue };
        live.close().await;
        clone.close_live_session();
        clone.reconnect.finish_cycle(false);
        if *shutdown.borrow() { break; }
        clone.set_state(HealthState::Reconnecting, "session closed");
        if !sleep_or_stop(1, &mut shutdown).await { break; }
    }
    clone.set_state(HealthState::Stopped, "");
}
