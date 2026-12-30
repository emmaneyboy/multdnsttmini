use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReconnectResultKind {
    Denied,
    Accepted,
    Coalesced,
    BlockedByCooldown,
}

#[derive(Clone, Debug)]
pub struct ReconnectResult {
    pub kind: ReconnectResultKind,
    pub reason: String,
    pub retry_after: Duration,
}

struct GateInner {
    in_flight: bool,
    accepted_reason: String,
    accepted_evidence: bool,
    last_reconnect_at: Option<Instant>,
    closed: bool,
    requests: i64,
    accepted: i64,
    coalesced: i64,
    blocked_cooldown: i64,
}

pub struct ReconnectGate {
    inner: Mutex<GateInner>,
    clock: Option<fn() -> Instant>,
}

impl Default for ReconnectGate {
    fn default() -> Self { Self::new() }
}

impl ReconnectGate {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(GateInner {
                in_flight: false, accepted_reason: String::new(), accepted_evidence: false,
                last_reconnect_at: None, closed: false, requests: 0, accepted: 0, coalesced: 0, blocked_cooldown: 0,
            }),
            clock: None,
        }
    }

    pub fn with_clock(clock: fn() -> Instant) -> Self {
        let g = Self::new();
        Self { clock: Some(clock), inner: g.inner }
    }

    fn clock_now(&self) -> Instant {
        match self.clock { Some(f) => f(), None => Instant::now() }
    }

    pub fn request(&self, cooldown: Duration, reason: &str, evidence: bool) -> ReconnectResult {
        let mut g = self.inner.lock().unwrap();
        g.requests += 1;
        if g.closed {
            return ReconnectResult { kind: ReconnectResultKind::Denied, reason: String::new(), retry_after: Duration::ZERO };
        }
        if g.in_flight {
            g.coalesced += 1;
            return ReconnectResult { kind: ReconnectResultKind::Coalesced, reason: g.accepted_reason.clone(), retry_after: Duration::ZERO };
        }
        let now = self.clock_now();
        if !evidence && cooldown > Duration::ZERO {
            if let Some(last) = g.last_reconnect_at {
                let elapsed = now.saturating_duration_since(last);
                if elapsed < cooldown {
                    g.blocked_cooldown += 1;
                    return ReconnectResult {
                        kind: ReconnectResultKind::BlockedByCooldown,
                        reason: reason.to_string(),
                        retry_after: cooldown - elapsed,
                    };
                }
            }
        }
        g.in_flight = true;
        g.accepted_reason = reason.to_string();
        g.accepted_evidence = evidence;
        g.accepted += 1;
        ReconnectResult { kind: ReconnectResultKind::Accepted, reason: reason.to_string(), retry_after: Duration::ZERO }
    }

    pub fn mark_session_installed(&self) {
        let mut g = self.inner.lock().unwrap();
        g.in_flight = false;
        g.accepted_reason.clear();
        g.accepted_evidence = false;
        g.last_reconnect_at = Some(self.clock_now());
    }

    pub fn finish_cycle(&self, installed: bool) {
        let mut g = self.inner.lock().unwrap();
        g.in_flight = false;
        g.accepted_reason.clear();
        g.accepted_evidence = false;
        if installed {
            g.last_reconnect_at = Some(self.clock_now());
        }
    }

    pub fn close(&self) {
        let mut g = self.inner.lock().unwrap();
        g.closed = true;
        g.in_flight = false;
        g.accepted_reason.clear();
        g.accepted_evidence = false;
    }

    pub fn clear_cooldown(&self) {
        self.inner.lock().unwrap().last_reconnect_at = None;
    }

    pub fn current_reason(&self) -> String { self.inner.lock().unwrap().accepted_reason.clone() }

    pub fn pending_accepted(&self) -> Option<String> {
        let g = self.inner.lock().unwrap();
        if g.in_flight && !g.accepted_reason.is_empty() { Some(g.accepted_reason.clone()) } else { None }
    }

    pub fn stats(&self) -> (i64, i64, i64, i64, bool) {
        let g = self.inner.lock().unwrap();
        (g.requests, g.accepted, g.coalesced, g.blocked_cooldown, g.in_flight)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesces_and_respects_cooldown() {
        let g = ReconnectGate::new();
        assert_eq!(g.request(Duration::from_secs(30), "a", false).kind, ReconnectResultKind::Accepted);
        assert_eq!(g.request(Duration::from_secs(30), "b", false).kind, ReconnectResultKind::Coalesced);
        g.mark_session_installed();
        assert_eq!(g.request(Duration::from_secs(30), "probe", false).kind, ReconnectResultKind::BlockedByCooldown);
        assert_eq!(g.request(Duration::from_secs(30), "network", true).kind, ReconnectResultKind::Accepted);
        g.finish_cycle(false);
        g.close();
        assert_eq!(g.request(Duration::from_secs(30), "x", true).kind, ReconnectResultKind::Denied);
    }
}
