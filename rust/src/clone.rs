use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use crate::balancer::{
    capacity_adjustment, decay_factor_ms, effective_latency, tuning_for, BalancerTuning, Eligibility, CAPACITY_HALF_LIFE_MS,
    DEGRADED_LATENCY_PENALTY, DEGRADED_SHARE, RAMP_DURATION_SECS, UNMEASURED_LATENCY,
};
use crate::config::{fingerprint_clone, CloneConfig, Config};
use crate::engine::EngineInner;
use crate::logs::scope_for;
use crate::reconnect::{ReconnectGate, ReconnectResultKind};
use crate::stats::CloneSnapshot;
use crate::{now_ms, now_ns};

pub const QUARANTINE_AFTER: i64 = 5;
pub const QUARANTINE_DURATION: Duration = Duration::from_secs(30);
pub const MIN_PROBE_INTERVAL: Duration = Duration::from_secs(10);
pub const DIAL_TIMEOUT: Duration = Duration::from_secs(20);
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
pub const DEGRADE_AFTER: i64 = 2;
pub const RECYCLE_AFTER: i64 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HealthState {
    Disabled,
    Connecting,
    Healthy,
    Degraded,
    Disconnected,
    Reconnecting,
    Quarantined,
    Stopped,
}

impl HealthState {
    pub fn as_str(self) -> &'static str {
        match self {
            HealthState::Disabled => "disabled",
            HealthState::Connecting => "connecting",
            HealthState::Healthy => "healthy",
            HealthState::Degraded => "degraded",
            HealthState::Disconnected => "disconnected",
            HealthState::Reconnecting => "reconnecting",
            HealthState::Quarantined => "quarantined",
            HealthState::Stopped => "stopped",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "disabled" => Self::Disabled, "connecting" => Self::Connecting, "healthy" => Self::Healthy,
            "degraded" => Self::Degraded, "disconnected" => Self::Disconnected,
            "quarantined" => Self::Quarantined, "stopped" => Self::Stopped, _ => Self::Reconnecting,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct HealthOutcome {
    pub state: Option<HealthState>,
    pub failures: i64,
    pub successes: i64,
    pub failure_threshold_reached: bool,
    pub request_reconnect: bool,
    pub reconnect_suppressed: bool,
    pub recovered: bool,
    pub degraded: bool,
    pub timed_out: bool,
    pub reason: String,
}

struct CloneInner {
    state: HealthState,
    last_err: String,
    resolver: String,
    latency_ms: i64,
    latency_at: Option<Instant>,
    failures: i64,
    soft_failures: i64,
    started_at_ms: i64,
    health_failures: i64,
    health_successes: i64,
    last_health_check_at_ms: i64,
    last_health_check_err: String,
    session_failed: bool,
    session_failure_reason: String,
    recovered_at: Option<Instant>,
    fail_pressure: f64,
    fail_pressure_at: Option<Instant>,
    pressure_decay_at: Option<Instant>,
    has_session: bool,
    session_resolver: String,
}

struct RateState {
    tx_bps: f64,
    rx_bps: f64,
    last_tx: i64,
    last_rx: i64,
    last_sample: Option<Instant>,
    peak_bps: f64,
    peak_at: Option<Instant>,
}

pub struct Clone {
    pub cfg: CloneConfig,
    pub fingerprint: String,
    engine: Option<Weak<EngineInner>>,
    inner: Mutex<CloneInner>,
    pub tx_bytes: AtomicI64,
    pub rx_bytes: AtomicI64,
    pub active_conns: AtomicI64,
    pub opening: AtomicI64,
    pub total_conns: AtomicI64,
    pub last_success_ns: AtomicI64,
    rate: Mutex<RateState>,
    wrr_credit: AtomicI64,
    pub reconnect: ReconnectGate,
    pub stopped: AtomicBool,
    pub probe_interval_override_ms: i64,
    pub health_timeout_override_ms: i64,
}

impl Clone {
    pub fn new(engine: Option<Arc<EngineInner>>, cfg: CloneConfig) -> Self {
        let state = if cfg.enabled { HealthState::Reconnecting } else { HealthState::Disabled };
        Self {
            fingerprint: fingerprint_clone(&cfg),
            cfg,
            engine: engine.as_ref().map(Arc::downgrade),
            inner: Mutex::new(CloneInner {
                state, last_err: String::new(), resolver: String::new(), latency_ms: 0, latency_at: None,
                failures: 0, soft_failures: 0, started_at_ms: 0, health_failures: 0, health_successes: 0,
                last_health_check_at_ms: 0, last_health_check_err: String::new(), session_failed: false,
                session_failure_reason: String::new(), recovered_at: None, fail_pressure: 0.0,
                fail_pressure_at: None, pressure_decay_at: None, has_session: false, session_resolver: String::new(),
            }),
            tx_bytes: AtomicI64::new(0), rx_bytes: AtomicI64::new(0), active_conns: AtomicI64::new(0),
            opening: AtomicI64::new(0), total_conns: AtomicI64::new(0), last_success_ns: AtomicI64::new(0),
            rate: Mutex::new(RateState { tx_bps: 0.0, rx_bps: 0.0, last_tx: 0, last_rx: 0, last_sample: None, peak_bps: 0.0, peak_at: None }),
            wrr_credit: AtomicI64::new(0), reconnect: ReconnectGate::new(), stopped: AtomicBool::new(false),
            probe_interval_override_ms: 0, health_timeout_override_ms: 0,
        }
    }

    pub fn new_for_test(engine: Option<Arc<EngineInner>>, cfg: CloneConfig) -> Self {
        Self::new(engine, cfg)
    }

    fn engine(&self) -> Option<Arc<EngineInner>> { self.engine.as_ref().and_then(|w| w.upgrade()) }

    pub fn cfg(&self) -> &CloneConfig { &self.cfg }

    fn stability_config(&self) -> Config {
        self.engine().map(|e| e.config()).unwrap_or_default()
    }

    pub fn connect_timeout(&self) -> Duration {
        let sec = self.engine().map(|e| e.config().connect_timeout_sec).unwrap_or(0);
        if sec <= 0 { DIAL_TIMEOUT } else { Duration::from_secs(sec as u64) }
    }
    pub fn health_check_timeout(&self) -> Duration {
        if self.health_timeout_override_ms > 0 { return Duration::from_millis(self.health_timeout_override_ms as u64); }
        self.stability_config().health_check_timeout()
    }
    pub fn health_failures_before_reconnect(&self) -> i64 { self.stability_config().health_failures_before_reconnect() }
    pub fn health_successes_to_recover(&self) -> i64 { self.stability_config().health_successes_to_recover() }
    pub fn reconnect_cooldown(&self) -> Duration { self.stability_config().reconnect_cooldown() }
    pub fn preserve_degraded_tunnel(&self) -> bool { self.engine().map(|e| e.config().preserve_degraded_tunnel).unwrap_or(true) }
    pub fn main_connection_timeout(&self) -> Duration { self.stability_config().main_connection_timeout() }
    pub fn health_check_interval(&self) -> Duration {
        if self.probe_interval_override_ms > 0 { return Duration::from_millis(self.probe_interval_override_ms as u64); }
        let secs = self.stability_config().keep_alive_seconds.max(1);
        Duration::from_secs(secs as u64).max(MIN_PROBE_INTERVAL)
    }

    pub fn tuning(&self) -> BalancerTuning {
        if let Some(e) = self.engine() {
            let cfg = e.config();
            let mut t = tuning_for(&cfg.balancer_profile);
            t.capacity_aware = cfg.capacity_aware_balancing;
            t
        } else { tuning_for("balanced") }
    }

    pub fn state_now(&self) -> HealthState { self.inner.lock().unwrap().state }
    pub fn last_error(&self) -> String { self.inner.lock().unwrap().last_err.clone() }
    pub fn latency(&self) -> i64 { self.inner.lock().unwrap().latency_ms }

    pub fn logf(&self, level: &str, msg: &str) {
        if let Some(e) = self.engine() {
            e.logs.add(level, &scope_for(&self.cfg.name), &self.redact_secrets(msg));
        }
    }

    pub fn log_event(&self, level: &str, event: &str, detail: &str) {
        let Some(e) = self.engine() else { return };
        let detail = self.redact_secrets(detail.trim());
        let resolver = self.current_resolver_key();
        let mut resolver_name = resolver.clone();
        for r in &self.cfg.resolvers {
            if crate::config::resolver_key(r) == resolver {
                if !r.name.trim().is_empty() { resolver_name = r.name.trim().to_string(); }
                break;
            }
        }
        let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.9fZ");
        let mut msg = format!("tunnel_id={} event={} time={now}", self.cfg.id, event);
        if !resolver_name.is_empty() { msg.push_str(&format!(" resolver={resolver_name}")); }
        if !detail.is_empty() { msg.push_str(&format!(" {detail}")); }
        e.logs.add(level, &scope_for(&self.cfg.name), &msg);
    }

    pub fn redact_secrets(&self, text: &str) -> String {
        if text.is_empty() { return String::new(); }
        let mut secrets: Vec<String> = vec![self.cfg.ssh_password.clone(), self.cfg.ssh_private_key.clone()];
        for line in self.cfg.ssh_private_key.split('\n') {
            let l = line.trim();
            if l.len() >= 8 { secrets.push(l.to_string()); }
        }
        let mut out = text.to_string();
        for s in secrets {
            if s.len() >= 3 { out = out.replace(&s, "[redacted]"); }
        }
        out
    }

    pub fn safe_err_text(&self, err: &str) -> String { self.redact_secrets(err) }

    pub fn set_state(&self, state: HealthState, err_text: &str) {
        let mut g = self.inner.lock().unwrap();
        let prev = g.state;
        g.state = state;
        if state == HealthState::Healthy && prev != HealthState::Healthy { g.recovered_at = Some(Instant::now()); }
        if !err_text.is_empty() { g.last_err = err_text.to_string(); }
        if state == HealthState::Healthy { g.failures = 0; g.soft_failures = 0; }
        drop(g);
        if matches!(state, HealthState::Degraded | HealthState::Disconnected | HealthState::Reconnecting | HealthState::Quarantined | HealthState::Stopped) {
            if let Some(e) = self.engine() { e.udpgw_clone_degraded(&self.cfg.id); }
        }
    }

    // ---- health state machine ----
    fn note_health_check_timestamp(&self, err: Option<&str>) {
        let mut g = self.inner.lock().unwrap();
        g.last_health_check_at_ms = now_ms();
        g.last_health_check_err = err.map(|e| self.safe_err_text(e)).unwrap_or_default();
    }

    fn record_health_success(&self) -> (bool, Option<HealthState>, i64, i64) {
        let threshold = self.health_successes_to_recover().max(1);
        let (state, successes) = {
            let mut g = self.inner.lock().unwrap();
            g.health_failures = 0;
            g.health_successes = (g.health_successes + 1).min(threshold);
            (g.state, g.health_successes)
        };
        let mut recovered = false;
        if state == HealthState::Degraded && successes >= threshold {
            recovered = true;
            self.set_state(HealthState::Healthy, "");
            let mut g = self.inner.lock().unwrap();
            g.health_failures = 0;
            g.health_successes = 0;
        }
        (recovered, Some(self.state_now()), 0, successes)
    }

    pub fn record_traffic_liveness(&self) {
        let threshold = self.health_successes_to_recover().max(1);
        let recovered = {
            let mut g = self.inner.lock().unwrap();
            g.health_failures = 0;
            let mut recovered = false;
            if g.state == HealthState::Degraded {
                g.health_successes += 1;
                if g.health_successes >= threshold { g.health_successes = 0; recovered = true; }
            } else { g.health_successes = 0; }
            recovered
        };
        if recovered {
            self.set_state(HealthState::Healthy, "");
            self.log_event("info", "clone_recovered", "reason=successful_real_traffic");
        }
    }

    pub fn evaluate_health_check(&self, err: Option<&str>) -> HealthOutcome {
        let mut out = HealthOutcome { state: Some(self.state_now()), ..Default::default() };
        if self.is_stopped() { return out; }
        self.note_health_check_timestamp(err);
        if err.is_none() || is_target_channel_error(err.unwrap()) {
            let (recovered, state, failures, successes) = self.record_health_success();
            if let Some(e) = err {
                let (event, class) = classify_probe_failure(Some(e));
                self.log_event("debug", "health_check_transport_reachable",
                    &format!("classification={class} event={event} phase=health_check action=transport_operational detail=\"{}\"", self.safe_err_text(e)));
            }
            if recovered { self.log_event("info", "clone_recovered", &format!("reason=successful_health_checks failures={failures}")); }
            return HealthOutcome { state, failures, successes, recovered, ..Default::default() };
        }
        let err = err.unwrap();
        let interval = self.health_check_interval();
        let window = (interval * 2).min(Duration::from_secs(30));
        if self.recent_success(window) {
            let (recovered, state, failures, successes) = self.record_health_success();
            self.log_event("debug", "recent_proxied_traffic_detected",
                &format!("window_ms={} classification=recent_proxied_traffic", window.as_millis()));
            self.log_event("info", "probe_ignored_due_to_working_traffic",
                &format!("classification=keep_alive_timeout_ignored failures={failures} detail=\"{}\"", self.safe_err_text(err)));
            if recovered { self.log_event("info", "clone_recovered", &format!("reason=recent_real_traffic failures={failures}")); }
            return HealthOutcome { state, failures, successes, recovered, ..Default::default() };
        }
        let fail_threshold = self.health_failures_before_reconnect();
        let preserve = self.preserve_degraded_tunnel();
        let timed_out = is_health_check_timeout(err);
        let (failures, mut state) = {
            let mut g = self.inner.lock().unwrap();
            g.health_failures += 1;
            g.health_successes = 0;
            g.last_err = self.safe_err_text(err);
            (g.health_failures, g.state)
        };
        let (event, class) = classify_probe_failure(Some(err));
        self.log_event("warn", &event,
            &format!("classification={class} consecutive_failures={failures}/{fail_threshold} timeout={timed_out} detail=\"{}\"", self.safe_err_text(err)));
        out = HealthOutcome {
            state: Some(state), failures, timed_out: timed_out,
            reason: format!("health check failures reached {failures}/{fail_threshold} ({class}): {}", self.safe_err_text(err)),
            ..Default::default()
        };
        let degrade_at = DEGRADE_AFTER.min(fail_threshold);
        if failures >= degrade_at && state == HealthState::Healthy {
            self.set_state(HealthState::Degraded, &self.safe_err_text(err));
            state = HealthState::Degraded;
            out.state = Some(state);
            out.degraded = true;
            self.log_event("warn", "clone_degraded",
                &format!("classification={class} consecutive_failures={failures}/{fail_threshold} state={} detail=\"{}\"", state.as_str(), self.safe_err_text(err)));
        }
        if failures >= fail_threshold {
            out.failure_threshold_reached = true;
            if preserve {
                out.reconnect_suppressed = true;
                self.log_event("warn", "reconnect_suppressed_operational",
                    &format!("classification={class} consecutive_failures={failures}/{fail_threshold} state={} reason=preserve_degraded_tunnel", self.state_now().as_str()));
            } else {
                out.request_reconnect = true;
            }
        }
        out.state = Some(self.state_now());
        out
    }

    pub fn health_stats(&self) -> (i64, i64, i64, String) {
        let g = self.inner.lock().unwrap();
        (g.health_failures, g.health_successes, g.last_health_check_at_ms, g.last_health_check_err.clone())
    }

    // ---- balancer bookkeeping ----
    fn add_pressure_locked(g: &mut CloneInner, weight: f64, now: Instant, half_life_ms: f64) {
        if let Some(at) = g.fail_pressure_at {
            g.fail_pressure *= decay_factor_ms(now.saturating_duration_since(at).as_millis() as i64, half_life_ms);
        }
        g.fail_pressure = (g.fail_pressure + weight).min(6.0);
        g.fail_pressure_at = Some(now);
    }

    fn decay_pressure_on_success_locked(g: &mut CloneInner, now: Instant) {
        if g.fail_pressure <= 0.0 { return; }
        if let Some(at) = g.pressure_decay_at {
            if now.saturating_duration_since(at) < Duration::from_secs(1) { return; }
        }
        g.fail_pressure *= 0.7;
        g.pressure_decay_at = Some(now);
        if g.fail_pressure < 0.01 { g.fail_pressure = 0.0; }
    }

    pub fn failure_pressure_at(&self, now: Instant, half_life_ms: f64) -> f64 {
        let g = self.inner.lock().unwrap();
        if g.fail_pressure <= 0.0 { return 0.0; }
        let Some(at) = g.fail_pressure_at else { return 0.0 };
        g.fail_pressure * decay_factor_ms(now.saturating_duration_since(at).as_millis() as i64, half_life_ms)
    }

    pub fn ramp_factor(&self, now: Instant) -> f64 {
        let rec = self.inner.lock().unwrap().recovered_at;
        let Some(rec) = rec else { return 1.0 };
        let age = now.saturating_duration_since(rec).as_secs_f64();
        if age >= RAMP_DURATION_SECS { return 1.0; }
        0.25 + 0.75 * age / RAMP_DURATION_SECS
    }

    pub fn share_factor(&self, now: Instant) -> f64 {
        let mut f = self.ramp_factor(now);
        if self.inner.lock().unwrap().state == HealthState::Degraded { f *= DEGRADED_SHARE; }
        f
    }

    pub fn effective_weight(&self, now: Instant) -> i64 {
        let w = self.cfg.weight.max(1);
        (w as f64 * 100.0 * self.share_factor(now)).round().max(1.0) as i64
    }

    pub fn wrr_credit_add(&self, delta: i64) -> i64 { self.wrr_credit.fetch_add(delta, Ordering::SeqCst) + delta }

    pub fn eligibility(&self, exclude: &std::collections::HashSet<String>) -> (Eligibility, String) {
        if exclude.contains(&self.cfg.id) { return (Eligibility::Ineligible, "already tried for this connection".into()); }
        let g = self.inner.lock().unwrap();
        if !self.cfg.enabled { return (Eligibility::Ineligible, "disabled".into()); }
        match g.state {
            HealthState::Healthy => if !g.has_session { (Eligibility::Ineligible, "no transport session".into()) } else { (Eligibility::Healthy, String::new()) },
            HealthState::Degraded => if !g.has_session { (Eligibility::Ineligible, "no transport session".into()) } else { (Eligibility::Degraded, String::new()) },
            s => (Eligibility::Ineligible, s.as_str().into()),
        }
    }

    pub fn adaptive_score(&self) -> i64 { self.adaptive_score_with(self.tuning()) }

    pub fn adaptive_score_with(&self, t: BalancerTuning) -> i64 {
        let now = Instant::now();
        let (latency, latency_at, state, recovered, priority, weight) = {
            let g = self.inner.lock().unwrap();
            (g.latency_ms, g.latency_at, g.state, g.recovered_at, self.cfg.priority, self.cfg.weight)
        };
        let weight = weight.max(1);
        let mut score = effective_latency(latency, latency_at, now);
        score += self.active_load() as f64 * t.load_penalty;
        score += self.failure_pressure_at(now, t.fail_half_life_ms) * t.failure_penalty;
        score += priority as f64 * 40.0;
        if state == HealthState::Degraded { score += t.degraded_penalty; }
        if let Some(rec) = recovered {
            let age = now.saturating_duration_since(rec).as_secs_f64();
            if age < RAMP_DURATION_SECS { score += (1.0 - age / RAMP_DURATION_SECS) * t.ramp_penalty; }
        }
        if t.capacity_aware {
            let (peak, current) = self.capacity_bps(now);
            score += capacity_adjustment(peak, current);
        } else {
            let tp = self.throughput_bps();
            if tp > 0.0 { score -= (tp / 1024.0 * 40.0).min(1200.0); }
        }
        if self.recent_success(Duration::from_secs(30)) { score -= 150.0; }
        if score < 10.0 { score = 10.0; }
        (score * 10.0 / weight as f64) as i64
    }

    pub fn latency_score(&self) -> i64 {
        let now = Instant::now();
        let (l, at, degraded) = {
            let g = self.inner.lock().unwrap();
            (g.latency_ms, g.latency_at, g.state == HealthState::Degraded)
        };
        let mut score = if l <= 0 {
            UNMEASURED_LATENCY + self.active_load() * 25
        } else {
            effective_latency(l, at, now) as i64 + self.active_load() * 10
        };
        if degraded { score += DEGRADED_LATENCY_PENALTY; }
        score
    }

    pub fn active_load(&self) -> i64 { self.active_conns.load(Ordering::Relaxed) + self.opening.load(Ordering::Relaxed) }
    pub fn priority(&self) -> i64 { self.cfg.priority }
    pub fn weight(&self) -> i64 { self.cfg.weight }

    pub fn usable(&self) -> bool {
        let g = self.inner.lock().unwrap();
        self.cfg.enabled && g.state == HealthState::Healthy && g.has_session
    }
    pub fn degraded_usable(&self) -> bool {
        let g = self.inner.lock().unwrap();
        self.cfg.enabled && g.state == HealthState::Degraded && g.has_session
    }

    pub fn recent_success(&self, window: Duration) -> bool {
        let last = self.last_success_ns.load(Ordering::Relaxed);
        if last <= 0 { return false; }
        let now = now_ns();
        now >= last && (now - last) as u64 <= window.as_nanos() as u64
    }
    pub fn touch_traffic(&self) { self.last_success_ns.store(now_ns(), Ordering::Relaxed); }
    pub fn mark_traffic(&self) {
        self.touch_traffic();
        self.note_success();
        self.record_traffic_liveness();
    }

    pub fn fail(&self, err: &str) -> i64 {
        let hl = self.tuning().fail_half_life_ms;
        let mut g = self.inner.lock().unwrap();
        Self::add_pressure_locked(&mut g, 1.0, Instant::now(), hl);
        g.failures += 1;
        g.last_err = err.to_string();
        g.failures
    }

    pub fn note_failure(&self, err: &str) {
        if err.is_empty() { return; }
        let hl = self.tuning().fail_half_life_ms;
        let n = {
            let mut g = self.inner.lock().unwrap();
            Self::add_pressure_locked(&mut g, 0.5, Instant::now(), hl);
            g.soft_failures += 1;
            g.last_err = err.to_string();
            g.soft_failures
        };
        if let Some(e) = self.engine() {
            let key = self.current_resolver_key();
            if !key.is_empty() { e.resolvers.record_soft_failure(&key, err); }
        }
        if n >= RECYCLE_AFTER {
            self.log_event("warn", "transport_dial_failure", &format!("soft_failures={n} detail=\"{}\"", self.safe_err_text(err)));
            self.request_reconnect("proxied_traffic_transport_failures", true);
        }
    }

    pub fn note_success(&self) {
        let mut g = self.inner.lock().unwrap();
        g.soft_failures = 0;
        Self::decay_pressure_on_success_locked(&mut g, Instant::now());
    }

    pub fn reset_failures(&self) {
        let mut g = self.inner.lock().unwrap();
        g.failures = 0;
        g.soft_failures = 0;
    }

    pub fn recover_now(&self) {
        self.reset_failures();
        {
            let mut g = self.inner.lock().unwrap();
            g.last_err.clear();
            g.health_failures = 0;
            g.health_successes = 0;
            if g.state == HealthState::Quarantined { g.state = HealthState::Reconnecting; }
        }
        self.request_reconnect("manual_recover", true);
    }

    pub fn request_reconnect(&self, reason: &str, evidence: bool) -> bool {
        if self.is_stopped() { return false; }
        let res = self.reconnect.request(self.reconnect_cooldown(), reason, evidence);
        match res.kind {
            ReconnectResultKind::Accepted => { self.log_event("warn", "reconnect_requested", &format!("reason=\"{reason}\" evidence={evidence}")); true }
            ReconnectResultKind::Coalesced => { self.log_event("info", "reconnect_coalesced", &format!("reason=\"{reason}\" active_reason=\"{}\"", res.reason)); true }
            ReconnectResultKind::BlockedByCooldown => {
                self.log_event("warn", "reconnect_blocked_cooldown",
                    &format!("reason=\"{reason}\" retry_after_ms={} cooldown_s={:.1}", res.retry_after.as_millis(), self.reconnect_cooldown().as_secs_f64()));
                false
            }
            ReconnectResultKind::Denied => false,
        }
    }

    pub fn request_reconnect_force(&self, reason: &str) -> bool {
        self.reconnect.clear_cooldown();
        self.request_reconnect(reason, true)
    }

    pub fn reconnect_on_network_change(&self) -> bool {
        let active = {
            let g = self.inner.lock().unwrap();
            g.has_session && matches!(g.state, HealthState::Healthy | HealthState::Degraded)
        };
        if !active || self.is_stopped() { return false; }
        if !self.request_reconnect("network_change", true) { return false; }
        self.log_event("info", "network_change_reconnect_queued", &format!("state={}", self.state_now().as_str()));
        true
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.reconnect.close();
        self.close_session();
        self.set_state(HealthState::Stopped, "");
    }

    pub fn is_stopped(&self) -> bool { self.stopped.load(Ordering::SeqCst) }

    fn close_session(&self) {
        let key = {
            let mut g = self.inner.lock().unwrap();
            if !g.has_session { return; }
            g.has_session = false;
            std::mem::take(&mut g.session_resolver)
        };
        if !key.is_empty() { if let Some(e) = self.engine() { e.resolvers.set_active(&key, -1); } }
        if let Some(e) = self.engine() { e.udpgw_clone_down(&self.cfg.id); }
    }

    fn current_resolver_key(&self) -> String {
        let g = self.inner.lock().unwrap();
        if g.has_session { g.session_resolver.clone() } else { String::new() }
    }

    pub fn install_live_session(&self) {
        let mut g = self.inner.lock().unwrap();
        g.has_session = true;
        g.resolver = "smart-pool".into();
        g.started_at_ms = now_ms();
        g.last_err.clear();
        g.health_failures = 0;
        g.health_successes = 0;
        g.session_failed = false;
        g.session_failure_reason.clear();
    }

    pub fn close_live_session(&self) {
        self.close_session();
    }

    pub fn mark_open(&self) {
        self.last_success_ns.store(now_ns(), Ordering::Relaxed);
    }

    pub fn set_latency(&self, ms: i64) {
        let mut g = self.inner.lock().unwrap();
        g.latency_ms = ms;
        g.latency_at = Some(Instant::now());
        g.last_err.clear();
    }

    pub fn install_session_for_test(&self) {
        let mut g = self.inner.lock().unwrap();
        g.has_session = true;
        g.resolver = "smart-pool".into();
        g.started_at_ms = now_ms();
        g.last_err.clear();
        g.health_failures = 0;
        g.health_successes = 0;
        g.session_failed = false;
        g.session_failure_reason.clear();
    }

    pub fn snapshot(&self, now: Instant) -> CloneSnapshot {
        let (state, last_err, resolver, latency, failures, soft_failures, started) = {
            let g = self.inner.lock().unwrap();
            (g.state, g.last_err.clone(), g.resolver.clone(), g.latency_ms, g.failures, g.soft_failures, g.started_at_ms)
        };
        let mut resolver_state = String::new();
        let mut resolver_score = 0;
        if !resolver.is_empty() {
            if let Some(e) = self.engine() {
                for r in &self.cfg.resolvers {
                    if r.address == resolver {
                        let (s, sc) = e.resolvers.health(r);
                        resolver_state = s; resolver_score = sc; break;
                    }
                }
            }
        }
        let failure_streak = if failures == 0 { soft_failures } else { failures };
        let score = self.adaptive_score() / 10;
        let tx = self.tx_bytes.load(Ordering::Relaxed);
        let rx = self.rx_bytes.load(Ordering::Relaxed);
        let (tx_bps, rx_bps) = self.sample_rates(now, Duration::from_millis(50));
        let uptime = if state == HealthState::Healthy && started > 0 { (now_ms() - started).max(0) } else { 0 };
        CloneSnapshot {
            id: self.cfg.id.clone(), name: self.cfg.name.clone(), profile_id: self.cfg.profile_id.clone(),
            domain: self.cfg.domain.clone(), state: state.as_str().into(), enabled: self.cfg.enabled,
            priority: self.cfg.priority, weight: self.cfg.weight, resolver, latency_ms: latency,
            tx_bytes: tx, rx_bytes: rx, tx_bps, rx_bps, active_conns: self.active_conns.load(Ordering::Relaxed),
            total_conns: self.total_conns.load(Ordering::Relaxed), failures, failure_streak, soft_failures,
            score, resolver_state, resolver_score, last_error: last_err, uptime_ms: uptime,
            udpgw_health: String::new(), udpgw_last_error: String::new(), udpgw_verified_at_ms: 0,
            pool_queries: 0, pool_capacity_usage: 0.0,
        }
    }

    pub fn sample_rates(&self, now: Instant, min_interval: Duration) -> (f64, f64) {
        let tx = self.tx_bytes.load(Ordering::Relaxed);
        let rx = self.rx_bytes.load(Ordering::Relaxed);
        let mut r = self.rate.lock().unwrap();
        match r.last_sample {
            None => { r.last_sample = Some(now); r.last_tx = tx; r.last_rx = rx; }
            Some(last) => {
                let dt = now.saturating_duration_since(last);
                if dt > min_interval {
                    let secs = dt.as_secs_f64();
                    r.tx_bps = ((tx - r.last_tx) as f64 / secs).max(0.0);
                    r.rx_bps = ((rx - r.last_rx) as f64 / secs).max(0.0);
                    r.last_tx = tx; r.last_rx = rx; r.last_sample = Some(now);
                    let cur = r.tx_bps + r.rx_bps;
                    if let Some(peak_at) = r.peak_at {
                        r.peak_bps *= decay_factor_ms(now.saturating_duration_since(peak_at).as_millis() as i64, CAPACITY_HALF_LIFE_MS);
                    }
                    if cur > r.peak_bps { r.peak_bps = cur; }
                    r.peak_at = Some(now);
                }
            }
        }
        (r.tx_bps.max(0.0), r.rx_bps.max(0.0))
    }

    pub fn throughput_bps(&self) -> f64 {
        let r = self.rate.lock().unwrap();
        r.tx_bps + r.rx_bps
    }

    pub fn capacity_bps(&self, now: Instant) -> (f64, f64) {
        let (tx, rx) = self.sample_rates(now, Duration::from_secs(1));
        let r = self.rate.lock().unwrap();
        let mut peak = r.peak_bps;
        if let Some(at) = r.peak_at {
            peak *= decay_factor_ms(now.saturating_duration_since(at).as_millis() as i64, CAPACITY_HALF_LIFE_MS);
        }
        (peak, tx + rx)
    }

    pub fn reset_stats(&self, now: Instant) {
        self.tx_bytes.store(0, Ordering::Relaxed);
        self.rx_bytes.store(0, Ordering::Relaxed);
        self.total_conns.store(0, Ordering::Relaxed);
        let mut r = self.rate.lock().unwrap();
        r.tx_bps = 0.0; r.rx_bps = 0.0; r.peak_bps = 0.0; r.peak_at = None;
        r.last_tx = 0; r.last_rx = 0; r.last_sample = Some(now);
    }

    // ---- test helpers ----
    pub fn force_state_for_test(&self, state: HealthState, has_session: bool) {
        let mut g = self.inner.lock().unwrap();
        g.state = state;
        g.has_session = has_session;
        if state == HealthState::Healthy { g.recovered_at = None; }
    }
    pub fn set_active_for_test(&self, n: i64) { self.active_conns.store(n, Ordering::SeqCst); }
    pub fn set_opening_for_test(&self, n: i64) { self.opening.store(n, Ordering::SeqCst); }
    pub fn set_recovered_at_for_test(&self, at: Option<Instant>) { self.inner.lock().unwrap().recovered_at = at; }
    pub fn set_latency_for_test(&self, ms: i64) { let mut g = self.inner.lock().unwrap(); g.latency_ms = ms; g.latency_at = Some(Instant::now()); }
    pub fn set_fail_pressure_for_test(&self, p: f64, at: Option<Instant>) { let mut g = self.inner.lock().unwrap(); g.fail_pressure = p; g.fail_pressure_at = at; }
    pub fn set_failures_for_test(&self, n: i64) { self.inner.lock().unwrap().failures = n; }
}

pub fn is_target_channel_error(err: &str) -> bool {
    let t = err.to_ascii_lowercase();
    t.contains("ssh channel rejected") || t.contains("channel open failed") || t.contains("connection failed")
}

pub fn is_non_transport_dial_error(err: &str) -> bool {
    if is_target_channel_error(err) { return true; }
    let t = err.to_ascii_lowercase();
    t.contains("context canceled") || t.contains("deadline exceeded") || t.contains("timed out")
}

pub fn is_health_check_timeout(err: &str) -> bool {
    if err.is_empty() { return false; }
    let t = err.to_ascii_lowercase();
    t.contains("deadline exceeded") || t.contains("direct-tcpip dial timeout") || t.contains("timeout") || t.contains("timed out")
}

pub fn classify_probe_failure(err: Option<&str>) -> (&'static str, &'static str) {
    let Some(err) = err else { return ("health_check_ok", "none") };
    if is_health_check_timeout(err) { return ("keep_alive_timeout", "keep_alive_timeout"); }
    if is_target_channel_error(err) { return ("ssh_channel_rejected", "ssh_channel_rejected"); }
    let t = err.to_ascii_lowercase();
    if t.contains("resolve resolver host") || t.contains("resolver address") || t.contains("lookup ") || t.contains("no such host")
        || t.contains("udp resolver") || (t.contains("dial udp") && t.contains("dns")) {
        return ("dns_transport_failure", "dns_transport_failure");
    }
    if t.contains("kcp") || t.contains("smux") || t.contains("noise") || t.contains("dnstt") {
        return ("noise_kcp_transport_failure", "noise_kcp_transport_failure");
    }
    if t.contains("use of closed network connection") || t.contains("broken pipe") || t.contains("connection reset") || t.contains("eof") {
        return ("transport_failure", "transport_failure");
    }
    if t.contains("rejected") || t.contains("channel") { return ("ssh_channel_rejected", "ssh_channel_rejected"); }
    if t.contains("not connected") { return ("session_disconnected", "session_disconnected"); }
    ("health_check_failure", "transport_failure")
}

pub fn classify_connect_error(err: Option<&str>) -> &'static str {
    let Some(err) = err else { return "connect_ok" };
    let t = err.to_ascii_lowercase();
    let timeout = is_health_check_timeout(err);
    if t.contains("resolve resolver host") || t.contains("resolver address") || t.contains("lookup ") || t.contains("no such host")
        || t.contains("no addresses for") || t.contains("udp resolver") || t.contains("dial udp") {
        return if timeout { "dns_transport_timeout" } else { "dns_transport_failure" };
    }
    if t.contains("ssh handshake") && timeout { return "ssh_handshake_timeout"; }
    if t.contains("ssh handshake") { return "ssh_handshake_failure"; }
    if (t.contains("noise handshake") || t.contains("dnstt")) && timeout { return "noise_transport_timeout"; }
    if t.contains("noise handshake") || t.contains("dnstt") { return "noise_transport_failure"; }
    if t.contains("kcp") || t.contains("smux") { return "noise_kcp_transport_failure"; }
    if timeout { return "transport_timeout"; }
    if t.contains("use of closed network connection") || t.contains("broken pipe") || t.contains("connection reset") || t.contains("eof") {
        return "noise_kcp_transport_failure";
    }
    "transport_failure"
}

pub fn ssh_cipher_preference(cipher: &str) -> Vec<String> {
    let preferred = match cipher {
        "chacha20-poly1305" => "chacha20-poly1305@openssh.com",
        "aes128-gcm" => "aes128-gcm@openssh.com",
        "aes256-gcm" => "aes256-gcm@openssh.com",
        "aes128-ctr" => "aes128-ctr",
        "aes192-ctr" => "aes192-ctr",
        "aes256-ctr" => "aes256-ctr",
        _ => return Vec::new(),
    };
    let supported = ["chacha20-poly1305@openssh.com", "aes128-gcm@openssh.com", "aes256-gcm@openssh.com", "aes128-ctr", "aes192-ctr", "aes256-ctr"];
    let mut out = vec![preferred.to_string()];
    out.extend(supported.iter().filter(|s| **s != preferred).map(|s| s.to_string()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_clone() -> Arc<Clone> {
        let mut c = CloneConfig { id: "c1".into(), name: "c1".into(), enabled: true, ..Default::default() };
        c.apply_defaults();
        Arc::new(Clone::new_for_test(None, c))
    }

    #[test]
    fn health_five_failures_requests_reconnect() {
        let c = test_clone();
        c.force_state_for_test(HealthState::Healthy, true);
        for i in 0..4 {
            let o = c.evaluate_health_check(Some("dial timeout"));
            assert!(!o.request_reconnect, "failure {}", i + 1);
            assert_eq!(o.failures, i + 1);
        }
        let o = c.evaluate_health_check(Some("dial timeout"));
        assert!(o.failure_threshold_reached);
        assert!(!o.request_reconnect);
        assert!(o.reconnect_suppressed);
        assert_eq!(o.failures, 5);
        assert_eq!(c.state_now(), HealthState::Degraded);
    }

    #[test]
    fn disconnected_policy_requests_reconnect_at_fifth_failure() {
        let cfg = Config { preserve_degraded_tunnel: false, ..Default::default() };
        let e = EngineInner::new_for_test(cfg);
        let e_keep = Arc::clone(&e);
        let mut cc = CloneConfig { id: "c1".into(), name: "c1".into(), enabled: true, ..Default::default() };
        cc.apply_defaults();
        let c = Arc::new(Clone::new_for_test(Some(e), cc));
        assert!(!e_keep.config().preserve_degraded_tunnel);
        c.force_state_for_test(HealthState::Healthy, true);
        for _ in 0..4 { assert!(!c.evaluate_health_check(Some("dial timeout")).request_reconnect); }
        let o = c.evaluate_health_check(Some("dial timeout"));
        assert!(o.failure_threshold_reached && o.request_reconnect && !o.reconnect_suppressed);
    }

    #[test]
    fn two_successes_recover_degraded() {
        let c = test_clone();
        c.force_state_for_test(HealthState::Healthy, true);
        c.evaluate_health_check(Some("timeout"));
        c.evaluate_health_check(Some("timeout"));
        assert_eq!(c.state_now(), HealthState::Degraded);
        let o = c.evaluate_health_check(None);
        assert!(!o.recovered);
        let o = c.evaluate_health_check(None);
        assert!(o.recovered);
        assert_eq!(c.state_now(), HealthState::Healthy);
    }

    #[test]
    fn successful_traffic_prevents_false_dead_decision() {
        let c = test_clone();
        c.force_state_for_test(HealthState::Healthy, true);
        c.touch_traffic();
        for _ in 0..10 {
            let o = c.evaluate_health_check(Some("keep alive timeout"));
            assert!(!o.degraded);
            assert_eq!(c.state_now(), HealthState::Healthy);
        }
    }

    #[test]
    fn stop_is_final_for_reconnect() {
        let c = test_clone();
        c.force_state_for_test(HealthState::Healthy, true);
        c.stop();
        assert_eq!(c.state_now(), HealthState::Stopped);
        assert_eq!(c.reconnect.request(Duration::from_secs(1), "x", true).kind, ReconnectResultKind::Denied);
        assert!(!c.request_reconnect("x", true));
    }

    #[test]
    fn connect_error_classification() {
        assert_eq!(classify_connect_error(Some("ssh handshake: timed out")), "ssh_handshake_timeout");
        assert_eq!(classify_connect_error(Some("dnstt timeout")), "noise_transport_timeout");
        assert_eq!(classify_connect_error(Some("noise handshake failed")), "noise_transport_failure");
        assert_eq!(classify_connect_error(Some("resolver address bad")), "dns_transport_failure");
        assert_eq!(classify_connect_error(None), "connect_ok");
    }

    #[test]
    fn non_transport_dial_error_filter() {
        assert!(is_non_transport_dial_error("context canceled"));
        assert!(is_non_transport_dial_error("ssh channel rejected"));
        assert!(!is_non_transport_dial_error("broken pipe"));
    }

    #[test]
    fn adaptive_score_prefers_lower_latency_and_weight() {
        let a = test_clone();
        let b = test_clone();
        a.force_state_for_test(HealthState::Healthy, true);
        b.force_state_for_test(HealthState::Healthy, true);
        a.set_latency_for_test(20);
        b.set_latency_for_test(200);
        assert!(a.adaptive_score() < b.adaptive_score());
        let mut cfg = b.cfg.clone();
        cfg.weight = 4;
        let heavy = Arc::new(Clone::new_for_test(None, cfg));
        heavy.force_state_for_test(HealthState::Healthy, true);
        heavy.set_latency_for_test(200);
        assert!(heavy.adaptive_score() < b.adaptive_score());
    }
}
