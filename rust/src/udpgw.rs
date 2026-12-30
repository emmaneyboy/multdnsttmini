use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use crate::engine::EngineInner;
use crate::stats::{UdpgwCloneSnapshot, UdpgwSnapshot};
use crate::{now_ms, now_ns};

pub const UDPGW_FLAG_KEEPALIVE: u8 = 1 << 0;
pub const UDPGW_FLAG_REBIND: u8 = 1 << 1;
pub const UDPGW_FLAG_DNS: u8 = 1 << 2;
pub const UDPGW_FLAG_IPV6: u8 = 1 << 3;
pub const UDPGW_ASSOCIATION_IDLE_TIMEOUT_MS: i64 = 120_000;
pub const UDPGW_RETRY_AFTER_MS: i64 = 30_000;
pub const UDPGW_PROBE_INTERVAL_MS: i64 = 20_000;
pub const UDPGW_PROBE_TIMEOUT_MS: i64 = 10_000;
pub const UDPGW_PROBE_MAX_FAILS: i64 = 2;

pub fn encode_udpgw_frame(dst: Option<SocketAddr>, payload: &[u8], con_id: u16, mut flags: u8) -> Result<Vec<u8>, String> {
    if payload.len() > 60000 { return Err("udp payload too large".into()); }
    let mut addr = Vec::with_capacity(18);
    if let Some(dst) = dst {
        match dst.ip() {
            IpAddr::V4(ip) => { addr.extend_from_slice(&ip.octets()); addr.extend_from_slice(&dst.port().to_be_bytes()); }
            IpAddr::V6(ip) => { addr.extend_from_slice(&ip.octets()); addr.extend_from_slice(&dst.port().to_be_bytes()); flags |= UDPGW_FLAG_IPV6; }
        }
    }
    let total = 3 + addr.len() + payload.len();
    if total > 65535 { return Err("udpgw frame too large".into()); }
    let mut frame = Vec::with_capacity(2 + total);
    frame.extend_from_slice(&(total as u16).to_le_bytes());
    frame.push(flags);
    frame.extend_from_slice(&con_id.to_le_bytes());
    frame.extend_from_slice(&addr);
    frame.extend_from_slice(payload);
    Ok(frame)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UdpgwReply {
    pub flags: u8,
    pub con_id: u16,
    pub src: Option<SocketAddr>,
    pub payload: Vec<u8>,
}

pub fn decode_udpgw_frame(frame: &[u8]) -> Result<UdpgwReply, String> {
    if frame.len() < 5 { return Err("short UDPGW frame".into()); }
    let n = u16::from_le_bytes([frame[0], frame[1]]) as usize;
    if n < 3 || n > 65535 { return Err(format!("invalid UDPGW frame length {n}")); }
    if frame.len() < 2 + n { return Err("truncated UDPGW frame".into()); }
    let payload = &frame[2..2 + n];
    let flags = payload[0];
    if flags & !(UDPGW_FLAG_KEEPALIVE | UDPGW_FLAG_REBIND | UDPGW_FLAG_DNS | UDPGW_FLAG_IPV6) != 0 {
        return Err(format!("invalid UDPGW flags 0x{flags:02x}"));
    }
    let con_id = u16::from_le_bytes([payload[1], payload[2]]);
    if flags & UDPGW_FLAG_KEEPALIVE != 0 {
        return Ok(UdpgwReply { flags, con_id, src: None, payload: Vec::new() });
    }
    let mut off = 3;
    let src = if flags & UDPGW_FLAG_IPV6 != 0 {
        if payload.len() < off + 18 { return Err("truncated UDPGW IPv6 reply".into()); }
        let mut oct = [0u8; 16]; oct.copy_from_slice(&payload[off..off + 16]);
        let port = u16::from_be_bytes([payload[off + 16], payload[off + 17]]);
        off += 18;
        Some(SocketAddr::new(IpAddr::V6(Ipv6Addr::from(oct)), port))
    } else {
        if payload.len() < off + 6 { return Err("truncated UDPGW IPv4 reply".into()); }
        let oct = [payload[off], payload[off + 1], payload[off + 2], payload[off + 3]];
        let port = u16::from_be_bytes([payload[off + 4], payload[off + 5]]);
        off += 6;
        Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::from(oct)), port))
    };
    if off > payload.len() { return Err("invalid UDPGW reply source address".into()); }
    let src = src.filter(|s| s.port() > 0);
    if src.is_none() { return Err("invalid UDPGW reply source address".into()); }
    Ok(UdpgwReply { flags, con_id, src, payload: payload[off..].to_vec() })
}

#[derive(Clone, Debug)]
pub struct UdpgwOwner {
    pub client: SocketAddr,
    pub reply_alias: Option<IpAddr>,
    pub expected_addr: String,
    pub last_sent_ms: i64,
    pub key: String,
    pub last_seen_ms: i64,
    pub probe: bool,
}

/// Per-clone udpgw connection ID table. A conid belongs to one SOCKS UDP
/// association and destination, so replies return only to their owner.
pub struct UdpgwConnectionTable {
    con_ids: HashMap<String, u16>,
    owners: HashMap<u16, UdpgwOwner>,
    next: u16,
}

impl UdpgwConnectionTable {
    pub fn new() -> Self {
        Self { con_ids: HashMap::new(), owners: HashMap::new(), next: (now_ns() & 0x3fff) as u16 }
    }

    pub fn con_id_for(&mut self, dst: SocketAddr, client: SocketAddr, reply_alias: Option<IpAddr>, now_ms: i64) -> Result<u16, String> {
        let mut key = format!("{}|{}", client, dst);
        if let Some(alias) = reply_alias { key.push_str(&format!("|{alias}")); }
        let stale_keys: Vec<String> = self.owners.values()
            .filter(|o| now_ms - o.last_seen_ms > UDPGW_ASSOCIATION_IDLE_TIMEOUT_MS)
            .map(|o| o.key.clone()).collect();
        self.owners.retain(|_, o| now_ms - o.last_seen_ms <= UDPGW_ASSOCIATION_IDLE_TIMEOUT_MS);
        for k in stale_keys { self.con_ids.remove(&k); }
        if let Some(id) = self.con_ids.get(&key).copied() {
            if let Some(o) = self.owners.get_mut(&id) {
                o.last_seen_ms = now_ms;
                o.expected_addr = dst.to_string();
                o.reply_alias = reply_alias;
                return Ok(id);
            }
            self.con_ids.remove(&key);
        }
        for _ in 0..65535 {
            self.next = self.next.wrapping_add(1);
            if self.next == 0 { self.next = self.next.wrapping_add(1); }
            if self.owners.contains_key(&self.next) { continue; }
            let id = self.next;
            self.con_ids.insert(key.clone(), id);
            self.owners.insert(id, UdpgwOwner {
                client, reply_alias, expected_addr: dst.to_string(), last_sent_ms: 0,
                key, last_seen_ms: now_ms, probe: false,
            });
            return Ok(id);
        }
        Err("udp gateway connection ID space exhausted".into())
    }

    pub fn owner_for(&mut self, con_id: u16, now_ms: i64) -> Option<UdpgwOwner> {
        let expired = self.owners.get(&con_id).map(|o| now_ms - o.last_seen_ms > UDPGW_ASSOCIATION_IDLE_TIMEOUT_MS).unwrap_or(true);
        if expired {
            if let Some(o) = self.owners.remove(&con_id) { self.con_ids.remove(&o.key); }
            return None;
        }
        self.owners.get(&con_id).cloned()
    }

    pub fn mark_sent(&mut self, con_id: u16, now_ms: i64) -> bool {
        match self.owners.get_mut(&con_id) {
            Some(o) => { o.last_sent_ms = now_ms; o.last_seen_ms = now_ms; true }
            None => false,
        }
    }
}

impl Default for UdpgwConnectionTable {
    fn default() -> Self { Self::new() }
}

#[derive(Clone, Debug, Default)]
pub struct UdpgwCloneHealth {
    pub state: String,
    pub last_err: String,
    pub verified_at_ms: i64,
    pub retry_after_ms: i64,
}

struct UdpgwInner {
    sessions: i64,
    clone_health: HashMap<String, UdpgwCloneHealth>,
    pinned: String,
    datagrams: i64,
    failovers: i64,
    last_err: String,
    next_probe: HashMap<String, i64>,
    probe_fails: HashMap<String, i64>,
    closed: bool,
}

pub struct UdpgwManager {
    eng: Weak<EngineInner>,
    inner: Mutex<UdpgwInner>,
    pub closed: AtomicBool,
}

impl UdpgwManager {
    pub fn new(e: &Arc<EngineInner>) -> Arc<Self> {
        Arc::new(Self {
            eng: Arc::downgrade(e),
            inner: Mutex::new(UdpgwInner {
                sessions: 0, clone_health: HashMap::new(), pinned: String::new(), datagrams: 0, failovers: 0,
                last_err: String::new(), next_probe: HashMap::new(), probe_fails: HashMap::new(), closed: false,
            }),
            closed: AtomicBool::new(false),
        })
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let mut g = self.inner.lock().unwrap();
        g.sessions = 0;
        g.pinned.clear();
        g.closed = true;
    }

    pub fn set_err(&self, err: &str) {
        if !err.is_empty() { self.inner.lock().unwrap().last_err = err.to_string(); }
    }

    pub fn mark_clone_verified(&self, id: &str) {
        let mut g = self.inner.lock().unwrap();
        let h = g.clone_health.entry(id.to_string()).or_default();
        h.state = "healthy".into();
        h.last_err.clear();
        h.retry_after_ms = 0;
        h.verified_at_ms = now_ms();
        g.last_err.clear();
    }

    pub fn mark_clone_unavailable(&self, id: &str, err: &str) {
        if err.is_empty() { return; }
        let mut g = self.inner.lock().unwrap();
        let h = g.clone_health.entry(id.to_string()).or_default();
        h.state = "degraded".into();
        h.last_err = err.to_string();
        h.retry_after_ms = now_ms() + UDPGW_RETRY_AFTER_MS;
        if g.pinned == id { g.pinned.clear(); }
        g.last_err = err.to_string();
    }

    pub fn clone_health_snapshot(&self, id: &str) -> (String, String, i64) {
        let g = self.inner.lock().unwrap();
        let h = g.clone_health.get(id).cloned().unwrap_or_default();
        (if h.state.is_empty() { "unknown".into() } else { h.state }, h.last_err, h.verified_at_ms)
    }

    pub fn on_clone_down(&self, id: &str) {
        let mut g = self.inner.lock().unwrap();
        g.clone_health.remove(id);
        g.probe_fails.remove(id);
        g.next_probe.remove(id);
        if g.pinned == id { g.pinned.clear(); }
    }

    pub fn on_clone_degraded(&self, id: &str) {
        let mut g = self.inner.lock().unwrap();
        if g.pinned == id { g.pinned.clear(); }
        g.last_err = "pinned clone degraded; re-pinning UDP immediately".into();
    }

    pub fn reset_stats(&self) {
        let mut g = self.inner.lock().unwrap();
        g.datagrams = 0;
        g.failovers = 0;
    }

    pub fn claim_probe(&self, id: &str, now_ms: i64) -> bool {
        let mut g = self.inner.lock().unwrap();
        let due = g.next_probe.get(id).copied().unwrap_or(0);
        if now_ms < due { return false; }
        g.next_probe.insert(id.to_string(), now_ms + 3_600_000);
        true
    }

    pub fn finish_probe(&self, id: &str, session_marker: i64, ok: bool) -> bool {
        let mut g = self.inner.lock().unwrap();
        let _ = session_marker;
        if ok { g.probe_fails.remove(id); return false; }
        let n = g.probe_fails.entry(id.to_string()).or_insert(0);
        *n += 1;
        if *n < UDPGW_PROBE_MAX_FAILS { return false; }
        g.probe_fails.remove(id);
        true
    }

    pub fn record_datagram(&self) {
        self.inner.lock().unwrap().datagrams += 1;
    }

    pub fn snapshot(&self) -> UdpgwSnapshot {
        let eng = self.eng.upgrade();
        let cfg = eng.as_ref().map(|e| e.config()).unwrap_or_default();
        let (sessions, pinned, datagrams, failovers, last_err) = {
            let g = self.inner.lock().unwrap();
            (g.sessions, g.pinned.clone(), g.datagrams, g.failovers, g.last_err.clone())
        };
        let mut out = UdpgwSnapshot {
            enabled: cfg.udpgw_enabled, pinned_clone_id: pinned.clone(), datagrams, failovers,
            active_sessions: sessions, local_addr: format!("127.0.0.1:{}", cfg.udpgw_port),
            last_error: last_err, ..Default::default()
        };
        let Some(eng) = eng else { return out };
        if !pinned.is_empty() {
            if let Some(c) = eng.clone_by_id(&pinned) { out.pinned_clone_name = c.cfg.name.clone(); }
        }
        let mut verified = 0;
        let mut candidates = 0;
        let mut _degraded = 0;
        let mut pinned_healthy = false;
        for c in eng.clone_list() {
            let (state, le, verified_at) = self.clone_health_snapshot(&c.cfg.id);
            let available = c.usable() || c.degraded_usable();
            if available {
                match state.as_str() {
                    "healthy" => { verified += 1; if c.cfg.id == pinned && c.usable() { pinned_healthy = true; } }
                    "unknown" | "checking" => candidates += 1,
                    "degraded" => { if !self.clone_retry_cooling_down(&c.cfg.id) { candidates += 1; } _degraded += 1; }
                    _ => {}
                }
            }
            out.clones.push(UdpgwCloneSnapshot { id: c.cfg.id.clone(), name: c.cfg.name.clone(), health: state, last_error: le, verified_at_ms: verified_at });
        }
        out.verified_clones = verified;
        out.candidate_clones = candidates;
        out.pinned_healthy = !pinned.is_empty() && pinned_healthy;
        out.health = if !cfg.udpgw_enabled { "disabled" }
            else if verified > 0 && (pinned.is_empty() || pinned_healthy) { "healthy" }
            else if candidates > 0 { "checking" } else { "unavailable" }.into();
        out
    }

    fn clone_retry_cooling_down(&self, id: &str) -> bool {
        let g = self.inner.lock().unwrap();
        g.clone_health.get(id).map(|h| now_ms() < h.retry_after_ms).unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_preserves_ipv4_and_ipv6() {
        let dst: SocketAddr = "1.2.3.4:443".parse().unwrap();
        let payload = b"quic";
        let frame = encode_udpgw_frame(Some(dst), payload, 0x1234, 0).unwrap();
        let reply = decode_udpgw_frame(&frame).unwrap();
        assert_eq!(reply.con_id, 0x1234);
        assert_eq!(reply.src, Some(dst));
        assert_eq!(reply.payload, payload);

        let dst6: SocketAddr = "[2001:db8::1]:53".parse().unwrap();
        let frame = encode_udpgw_frame(Some(dst6), b"x", 7, 0).unwrap();
        let reply = decode_udpgw_frame(&frame).unwrap();
        assert_eq!(reply.flags & UDPGW_FLAG_IPV6, UDPGW_FLAG_IPV6);
        assert_eq!(reply.src, Some(dst6));
        assert_eq!(reply.payload, b"x");
    }

    #[test]
    fn keepalive_frame() {
        let frame = encode_udpgw_frame(None, &[], 0, UDPGW_FLAG_KEEPALIVE).unwrap();
        let reply = decode_udpgw_frame(&frame).unwrap();
        assert_eq!(reply.flags & UDPGW_FLAG_KEEPALIVE, UDPGW_FLAG_KEEPALIVE);
        assert!(reply.payload.is_empty());
    }

    #[test]
    fn connection_ids_keep_associations_independent() {
        let mut t = UdpgwConnectionTable::new();
        let dst: SocketAddr = "1.1.1.1:53".parse().unwrap();
        let c1: SocketAddr = "127.0.0.1:1000".parse().unwrap();
        let c2: SocketAddr = "127.0.0.1:1001".parse().unwrap();
        let a = t.con_id_for(dst, c1, None, 1000).unwrap();
        let b = t.con_id_for(dst, c2, None, 1000).unwrap();
        assert_ne!(a, b);
        assert_eq!(t.owner_for(a, 1000).unwrap().client, c1);
        assert_eq!(t.con_id_for(dst, c1, None, 2000).unwrap(), a);
    }

    #[test]
    fn connection_id_expires_and_can_be_reused() {
        let mut t = UdpgwConnectionTable::new();
        let dst: SocketAddr = "1.1.1.1:53".parse().unwrap();
        let c1: SocketAddr = "127.0.0.1:1000".parse().unwrap();
        let a = t.con_id_for(dst, c1, None, 1000).unwrap();
        assert!(t.owner_for(a, 1000 + UDPGW_ASSOCIATION_IDLE_TIMEOUT_MS + 1).is_none());
        let b = t.con_id_for(dst, c1, None, 1000 + UDPGW_ASSOCIATION_IDLE_TIMEOUT_MS + 2).unwrap();
        assert_ne!(a, b);
    }
}
