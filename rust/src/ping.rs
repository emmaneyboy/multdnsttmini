use rand::Rng;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

use crate::config::{resolver_key, Config, ResolverConfig, SMART_MODE_SHARED};
use crate::engine::Engine;
use crate::logs::must_json;
use crate::now_ms;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PingRequest {
    pub clone_id: String,
    pub target: String,
    pub timeout_ms: i64,
    pub include_resolvers: bool,
    pub resolvers_only: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PingTarget {
    pub ok: bool,
    pub rtt_ms: i64,
    pub error: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PingClone {
    pub id: String,
    pub name: String,
    pub state: String,
    pub ok: bool,
    pub rtt_ms: i64,
    pub error: String,
    pub target: String,
    pub uptime_ms: i64,
    pub resolver: String,
    pub failure_streak: i64,
    pub soft_failures: i64,
    pub score: i64,
    pub last_error: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PingResolver {
    pub id: String,
    pub name: String,
    pub address: String,
    #[serde(rename = "type")]
    pub resolver_type: String,
    pub ok: bool,
    pub rtt_ms: i64,
    pub error: String,
    pub state: String,
    pub score: i64,
    pub success_rate: f64,
    pub successes: i64,
    pub failures: i64,
    pub timeouts: i64,
    pub soft_failures: i64,
    pub consecutive_failures: i64,
    pub last_probe_ms: i64,
    pub last_error: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PingReport {
    pub target: String,
    pub overall: PingTarget,
    pub clones: Vec<PingClone>,
    pub resolvers: Vec<PingResolver>,
    pub started_at: i64,
    pub duration_ms: i64,
    pub message: String,
}

pub fn ping(e: &Engine, request_json: &str) -> String {
    let started = Instant::now();
    let mut req: PingRequest = if request_json.trim().is_empty() {
        PingRequest::default()
    } else {
        match serde_json::from_str(request_json) {
            Ok(r) => r,
            Err(err) => return must_json(&PingReport {
                started_at: now_ms(), message: format!("invalid ping request: {err}"), ..Default::default()
            }),
        }
    };
    if req.timeout_ms <= 0 { req.timeout_ms = 6000; }
    if req.timeout_ms > 30000 { req.timeout_ms = 30000; }
    let cfg = e.inner.config();
    if req.target.trim().is_empty() { req.target = cfg.keep_alive_target.clone(); }
    if !req.target.contains(':') { req.target.push_str(":443"); }
    let timeout_ms = req.timeout_ms;
    let mut report = PingReport { target: req.target.clone(), started_at: now_ms(), ..Default::default() };

    if !req.resolvers_only {
        let clones = e.inner.clone_list();
        let clones: Vec<_> = if req.clone_id.is_empty() { clones } else { clones.into_iter().filter(|c| c.cfg.id == req.clone_id).collect() };
        let handles: Vec<_> = clones.into_iter().map(|c| {
            let target = req.target.clone();
            std::thread::spawn(move || ping_clone(&c, &target, timeout_ms))
        }).collect();
        for h in handles { if let Ok(r) = h.join() { report.clones.push(r); } }
    }

    if let Some(best) = report.clones.iter().filter(|c| c.ok).min_by_key(|c| c.rtt_ms) {
        report.overall = PingTarget { ok: true, rtt_ms: best.rtt_ms, error: String::new() };
        report.message = format!("reachable through {}", best.name);
    }

    if req.include_resolvers || req.resolvers_only {
        let resolvers = unique_resolvers(&cfg);
        let handles: Vec<_> = resolvers.into_iter().map(|r| {
            let inner = e.inner.clone();
            std::thread::spawn(move || ping_resolver(&inner, &r, timeout_ms))
        }).collect();
        for h in handles { if let Ok(r) = h.join() { report.resolvers.push(r); } }
    }

    if !report.overall.ok && !report.resolvers.is_empty() {
        let ok: Vec<_> = report.resolvers.iter().filter(|r| r.ok).collect();
        if let Some(min) = ok.iter().min_by_key(|r| r.rtt_ms) {
            report.overall = PingTarget { ok: true, rtt_ms: min.rtt_ms, error: String::new() };
            report.message = if req.resolvers_only {
                format!("re-probed {} resolver(s); fastest {} ms", report.resolvers.len(), min.rtt_ms)
            } else {
                "resolvers are reachable, but no clone completed the tunnel probe".into()
            };
        }
    }
    if !report.overall.ok {
        report.overall = PingTarget { ok: false, rtt_ms: 0, error: "all probes failed".into() };
        if report.message.is_empty() { report.message = "no clone or resolver responded".into(); }
    }
    report.duration_ms = started.elapsed().as_millis() as i64;
    e.inner.logs.info("ping", format!("diagnostics finished in {}ms: {}", report.duration_ms, report.message));
    must_json(&report)
}

fn ping_clone(c: &std::sync::Arc<crate::clone::Clone>, target: &str, _timeout_ms: i64) -> PingClone {
    let now = Instant::now();
    let snap = c.snapshot(now);
    let mut out = PingClone {
        id: c.cfg.id.clone(), name: c.cfg.name.clone(), state: snap.state.clone(), target: target.to_string(),
        uptime_ms: snap.uptime_ms, resolver: snap.resolver.clone(), failure_streak: snap.failure_streak,
        soft_failures: snap.soft_failures, score: c.adaptive_score() / 10, last_error: c.last_error(), ..Default::default()
    };
    if !c.usable() && !c.degraded_usable() {
        out.error = "clone transport not connected".into();
        return out;
    }
    out.error = "direct-tcpip transport is not available in this Rust port".into();
    out
}

pub fn unique_resolvers(cfg: &Config) -> Vec<ResolverConfig> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for c in &cfg.clones {
        for r in &c.resolvers {
            let key = resolver_key(r);
            if seen.insert(key) { out.push(r.clone()); }
        }
    }
    if cfg.smart_pool.mode == SMART_MODE_SHARED {
        for r in &cfg.resolvers {
            let key = resolver_key(r);
            if seen.insert(key) { out.push(r.clone()); }
        }
    }
    out
}

fn ping_resolver(e: &crate::engine::EngineInner, r: &ResolverConfig, timeout_ms: i64) -> PingResolver {
    let mut out = PingResolver {
        id: r.id.clone(), name: r.name.clone(), address: r.address.clone(), resolver_type: r.resolver_type.clone(), ..Default::default()
    };
    let started = Instant::now();
    match resolver_probe(r, timeout_ms) {
        Ok(()) => { out.ok = true; out.rtt_ms = started.elapsed().as_millis() as i64; }
        Err(err) => { out.error = err; }
    }
    let snap = e.resolvers.snapshot_for(r);
    out.state = snap.state; out.score = snap.score; out.success_rate = snap.success_rate;
    out.successes = snap.successes; out.failures = snap.failures; out.timeouts = snap.timeouts;
    out.soft_failures = snap.soft_failures; out.consecutive_failures = snap.consecutive_failures;
    out.last_probe_ms = snap.last_probe_ms; out.last_error = snap.last_error;
    out
}

pub fn resolver_probe(r: &ResolverConfig, timeout_ms: i64) -> Result<(), String> {
    if !r.resolver_type.trim().eq_ignore_ascii_case("udp") {
        return Err(format!("unsupported resolver type {:?}; only udp is supported", r.resolver_type));
    }
    dns_exchange(&r.address, timeout_ms)
}

fn dns_exchange(address: &str, timeout_ms: i64) -> Result<(), String> {
    let mut addrs: Vec<SocketAddr> = address.to_socket_addrs().map_err(|e| format!("resolver address {address:?}: {e}"))?.collect();
    if addrs.is_empty() { return Err(format!("resolver host has no addresses for {address}")); }
    let v4 = addrs.iter().find(|a| matches!(a.ip(), IpAddr::V4(_))).copied();
    let dst = v4.unwrap_or(addrs.remove(0));
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    let timeout = Duration::from_millis(timeout_ms.max(1) as u64);
    sock.set_read_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    sock.set_write_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    sock.connect(dst).map_err(|e| e.to_string())?;
    sock.send(&build_dns_probe_query()).map_err(|e| e.to_string())?;
    let mut buf = [0u8; 1024];
    sock.recv(&mut buf).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn is_timeout_text(err: &str) -> bool {
    let t = err.to_ascii_lowercase();
    t.contains("timeout") || t.contains("timed out") || t.contains("deadline exceeded") || t.contains("would block")
}

pub fn build_dns_probe_query() -> Vec<u8> {
    let id: u16 = rand::thread_rng().gen();
    let mut buf = Vec::with_capacity(32);
    buf.extend_from_slice(&id.to_be_bytes());
    buf.extend_from_slice(&[0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    for label in "example.com".split('.') {
        buf.push(label.len() as u8);
        buf.extend_from_slice(label.as_bytes());
    }
    buf.extend_from_slice(&[0x00, 0x00, 0x01, 0x00, 0x01]);
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_query_is_minimal_a_query() {
        let q = build_dns_probe_query();
        assert_eq!(&q[2..4], &[1, 0]);
        assert_eq!(&q[4..6], &[0, 1]);
        assert!(q.ends_with(&[0, 0, 1, 0, 1]));
        assert!(q.len() >= 29);
    }

    #[test]
    fn invalid_ping_json_returns_report() {
        let e = Engine::new(r#"{"clones":[]}"#).unwrap();
        let r: PingReport = serde_json::from_str(&e.ping("{bad")).unwrap();
        assert!(r.message.starts_with("invalid ping request"));
        assert_eq!(r.started_at > 0, true);
    }
}
