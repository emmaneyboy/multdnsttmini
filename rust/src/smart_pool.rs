use crate::config::{clamp_float, SmartPoolConfig, SMART_INITIAL_CAPACITY_QPS, SMART_MAX_CAPACITY_QPS, SMART_MIN_CAPACITY_QPS};
use crate::resolvers::ResolverStats;

pub const SMART_INITIAL_CAPACITY: f64 = SMART_INITIAL_CAPACITY_QPS;
pub const SMART_MIN_CAPACITY: f64 = SMART_MIN_CAPACITY_QPS;
pub const SMART_MAX_CAPACITY: f64 = SMART_MAX_CAPACITY_QPS;
pub const SMART_CAPACITY_BURST_SEC: f64 = 2.0;
pub const SMART_PRESSURE_HALF_LIFE_MS: f64 = 15000.0;
pub const SMART_OUTCOME_ALPHA: f64 = 0.15;
pub const SMART_RTT_ALPHA: f64 = 0.2;
pub const SMART_MAX_BACKOFF_MS: i64 = 30000;
pub const SMART_PRESSURE_THRESHOLD: f64 = 3.0;
pub const SMART_FAILING_SUCCESS: f64 = 0.6;
pub const SMART_PREFERRED_BIAS: f64 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryOutcome {
    Success,
    Timeout,
    RateLimited,
    Error,
    Shadowed,
    RateLimitSignal,
}

#[derive(Clone, Debug, Default)]
pub struct SmartResolverState {
    pub initialized: bool,
    pub capacity_qps: f64,
    pub peak_capacity_qps: f64,
    pub recent_qps: f64,
    pub tokens: f64,
    pub last_refill_ms: i64,
    pub bucket_second: i64,
    pub bucket_count: i64,
    pub last_cap_adjust_ms: i64,
    pub last_cap_cut_ms: i64,
    pub ewma_success: f64,
    pub ewma_rtt_ms: f64,
    pub has_rtt: bool,
    pub timeouts_recent: f64,
    pub rate_limit_recent: f64,
    pub last_decay_ms: i64,
    pub queries: i64,
    pub smart_success: i64,
    pub smart_failures: i64,
    pub rate_limit_total: i64,
    pub timeout_total: i64,
    pub probe_failures: i64,
    pub inflight: i64,
    pub last_selected_ms: i64,
    pub last_rate_limit_ms: i64,
    pub backoff_until_ms: i64,
    pub backoff_step: i64,
    pub recovery_successes: i64,
    pub cooldown_reason: String,
    pub last_log_ms: i64,
    pub credit: f64,
}

pub fn decay_factor_ms(elapsed_ms: i64, half_life_ms: f64) -> f64 {
    if elapsed_ms <= 0 || half_life_ms <= 0.0 {
        1.0
    } else {
        0.5_f64.powf(elapsed_ms as f64 / half_life_ms)
    }
}

pub fn recovery_successes(cfg: &SmartPoolConfig) -> i64 {
    if cfg.recovery_successes <= 0 { 2 } else { cfg.recovery_successes }
}

pub fn recovery_cooldown_ms(cfg: &SmartPoolConfig) -> i64 {
    if cfg.recovery_cooldown_sec <= 0 { 15000 } else { cfg.recovery_cooldown_sec * 1000 }
}

pub fn probe_interval_ms(cfg: &SmartPoolConfig) -> i64 {
    if cfg.probe_interval_sec <= 0 { 20000 } else { cfg.probe_interval_sec * 1000 }
}

pub fn degraded_probe_interval_ms(cfg: &SmartPoolConfig) -> i64 {
    if cfg.degraded_probe_interval_sec <= 0 { 5000 } else { cfg.degraded_probe_interval_sec * 1000 }
}

pub fn initial_capacity(cfg: &SmartPoolConfig) -> f64 {
    if cfg.initial_capacity_qps <= 0.0 { SMART_INITIAL_CAPACITY } else { cfg.initial_capacity_qps }
}

pub fn min_capacity(cfg: &SmartPoolConfig) -> f64 {
    if cfg.min_capacity_qps <= 0.0 { SMART_MIN_CAPACITY } else { cfg.min_capacity_qps }
}

pub fn max_capacity(cfg: &SmartPoolConfig) -> f64 {
    let v = if cfg.max_capacity_qps <= 0.0 { SMART_MAX_CAPACITY } else { cfg.max_capacity_qps };
    v.max(min_capacity(cfg))
}

pub fn ensure_smart(sm: &mut SmartResolverState, cfg: &SmartPoolConfig, now_ms: i64) {
    if sm.initialized {
        return;
    }
    sm.initialized = true;
    let initial = initial_capacity(cfg);
    sm.capacity_qps = initial;
    sm.peak_capacity_qps = initial;
    sm.ewma_success = 1.0;
    sm.tokens = initial * SMART_CAPACITY_BURST_SEC;
    sm.last_refill_ms = now_ms;
    sm.last_decay_ms = now_ms;
    sm.bucket_second = now_ms / 1000;
}

pub fn decay_smart(sm: &mut SmartResolverState, now_ms: i64) {
    if sm.last_decay_ms == 0 {
        sm.last_decay_ms = now_ms;
        return;
    }
    let dt = now_ms - sm.last_decay_ms;
    if dt > 0 {
        let factor = decay_factor_ms(dt, SMART_PRESSURE_HALF_LIFE_MS);
        sm.timeouts_recent *= factor;
        sm.rate_limit_recent *= factor;
        if sm.timeouts_recent < 0.001 { sm.timeouts_recent = 0.0; }
        if sm.rate_limit_recent < 0.001 { sm.rate_limit_recent = 0.0; }
        sm.last_decay_ms = now_ms;
    }
}

pub fn smart_tick(sm: &mut SmartResolverState, cfg: &SmartPoolConfig, now_ms: i64) {
    ensure_smart(sm, cfg, now_ms);
    let min_cap = min_capacity(cfg);
    let max_cap = max_capacity(cfg);
    if sm.capacity_qps < min_cap { sm.capacity_qps = min_cap; }
    if sm.capacity_qps > max_cap { sm.capacity_qps = max_cap; }
    if sm.peak_capacity_qps < sm.capacity_qps { sm.peak_capacity_qps = sm.capacity_qps; }
    decay_smart(sm, now_ms);

    if sm.last_refill_ms != 0 {
        let dt = (now_ms - sm.last_refill_ms) as f64 / 1000.0;
        if dt > 0.0 {
            sm.tokens += sm.capacity_qps * dt;
            let burst = (sm.capacity_qps * SMART_CAPACITY_BURST_SEC).max(4.0);
            if sm.tokens > burst { sm.tokens = burst; }
        }
    }
    sm.last_refill_ms = now_ms;

    let sec = now_ms / 1000;
    if sm.bucket_second == 0 {
        sm.bucket_second = sec;
        sm.bucket_count = 0;
    }
    if sec > sm.bucket_second {
        let mut elapsed = (sec - sm.bucket_second) as f64;
        if elapsed > 5.0 { elapsed = 5.0; }
        let observed = sm.bucket_count as f64 / elapsed;
        if sm.bucket_count > 0 || sm.recent_qps > 0.0 {
            sm.recent_qps = sm.recent_qps * 0.5 + observed * 0.5;
            if sm.recent_qps < 0.01 { sm.recent_qps = 0.0; }
        }
        sm.bucket_count = 0;
        sm.bucket_second = sec;
    }

    if sm.last_cap_adjust_ms != 0 && now_ms - sm.last_cap_adjust_ms < 1000 {
        return;
    }
    sm.last_cap_adjust_ms = now_ms;
    let in_backoff = sm.backoff_until_ms != 0 && now_ms < sm.backoff_until_ms;
    if in_backoff || sm.rate_limit_recent >= 0.2 || sm.timeouts_recent >= 0.5 {
        return;
    }
    if sm.ewma_success < 0.9 {
        return;
    }
    if sm.recent_qps > sm.capacity_qps * 0.8 && sm.recent_qps > 0.0 {
        sm.capacity_qps = max_capacity(cfg).min(sm.capacity_qps * 1.12 + 0.25);
        if sm.capacity_qps > sm.peak_capacity_qps {
            sm.peak_capacity_qps = sm.capacity_qps;
        }
    } else if sm.capacity_qps < initial_capacity(cfg) && sm.ewma_success >= 0.97 && sm.smart_success >= 3 {
        sm.capacity_qps = initial_capacity(cfg).min(sm.capacity_qps + 0.5);
    }
}

pub fn smart_state(st: &ResolverStats, now_ms: i64) -> &'static str {
    let sm = &st.smart;
    if !sm.initialized { return "unknown"; }
    if sm.backoff_until_ms != 0 && now_ms < sm.backoff_until_ms { return "backoff"; }
    if sm.backoff_step > 0 || sm.recovery_successes > 0 || !sm.cooldown_reason.is_empty() { return "recovering"; }
    if sm.queries == 0 && sm.probe_failures == 0 && !sm.has_rtt && st.successes + st.failures == 0 && st.probes == 0 {
        return "unknown";
    }
    if sm.ewma_success < 0.78 || sm.timeouts_recent >= 0.75 || sm.rate_limit_recent >= 0.4
        || st.consecutive_failures >= 2 || st.soft_failures >= 2
    {
        return "degraded";
    }
    "healthy"
}

pub fn smart_score(st: &ResolverStats, now_ms: i64) -> f64 {
    let sm = &st.smart;
    if !sm.initialized { return 70.0; }
    let mut score = 100.0;
    score -= (1.0 - clamp_float(sm.ewma_success, 0.0, 1.0)) * 45.0;
    if sm.timeouts_recent > 0.0 { score -= sm.timeouts_recent.min(3.0) * 8.0; }
    if sm.rate_limit_recent > 0.0 { score -= sm.rate_limit_recent.min(2.0) * 12.0; }
    let mut rtt = sm.ewma_rtt_ms;
    if !sm.has_rtt { rtt = 150.0; }
    if rtt > 50.0 { score -= ((rtt - 50.0) / 20.0).min(20.0); }
    if sm.capacity_qps > 0.0 && sm.recent_qps > sm.capacity_qps * 0.9 {
        let util = (sm.recent_qps + sm.inflight as f64) / sm.capacity_qps;
        if util > 0.9 { score -= ((util - 0.9) * 20.0).min(10.0); }
    }
    if sm.backoff_until_ms != 0 && now_ms < sm.backoff_until_ms {
        score -= 60.0;
    } else if sm.backoff_step > 0 || sm.recovery_successes > 0 {
        score -= 15.0;
    }
    clamp_float(score, 0.0, 100.0)
}

pub fn smart_health_factor(st: &ResolverStats, now_ms: i64) -> f64 {
    let state_factor = match smart_state(st, now_ms) {
        "healthy" => 1.0,
        "recovering" => 0.55,
        "degraded" => 0.35,
        "unknown" => 0.7,
        _ => 0.1,
    };
    let success = clamp_float(st.smart.ewma_success, 0.1, 1.0);
    state_factor * success * success
}

pub fn smart_latency_factor(st: &ResolverStats) -> f64 {
    let mut rtt = st.smart.ewma_rtt_ms;
    if !st.smart.has_rtt { rtt = 150.0; }
    clamp_float(120.0 / (rtt + 40.0), 0.35, 1.25)
}

pub fn smart_enter_backoff(st: &mut ResolverStats, now_ms: i64, reason: &str, base_ms: i64, cfg: &SmartPoolConfig) {
    let sm = &mut st.smart;
    if now_ms < sm.backoff_until_ms { return; }
    let base = if base_ms <= 0 { 15000 } else { base_ms };
    sm.backoff_step += 1;
    let mut step = sm.backoff_step;
    if step > 5 { step = 5; }
    let d = (base * (1_i64 << (step - 1) as u32)).min(SMART_MAX_BACKOFF_MS);
    sm.backoff_until_ms = now_ms + d;
    sm.recovery_successes = 0;
    sm.cooldown_reason = reason.to_string();
    sm.tokens = sm.tokens.min(0.0);
    let _ = cfg;
}

pub fn smart_cut_capacity(sm: &mut SmartResolverState, cfg: &SmartPoolConfig, now_ms: i64, factor: f64) {
    if sm.last_cap_cut_ms != 0 && now_ms - sm.last_cap_cut_ms < 1000 { return; }
    sm.last_cap_cut_ms = now_ms;
    sm.capacity_qps = min_capacity(cfg).max(sm.capacity_qps * factor);
}

pub fn smart_rate_limit(st: &mut ResolverStats, now_ms: i64, cfg: &SmartPoolConfig) -> bool {
    let sm = &mut st.smart;
    sm.rate_limit_recent = (sm.rate_limit_recent + 1.0).min(4.0);
    sm.rate_limit_total += 1;
    sm.last_rate_limit_ms = now_ms;
    sm.ewma_success *= 0.85;
    sm.tokens -= 1.0;
    smart_cut_capacity(sm, cfg, now_ms, 0.7);
    if sm.rate_limit_recent >= SMART_PRESSURE_THRESHOLD - 0.5 && sm.ewma_success < SMART_FAILING_SUCCESS {
        smart_enter_backoff(st, now_ms, "rate_limited", recovery_cooldown_ms(cfg), cfg);
        return true;
    }
    false
}

pub fn smart_recover(st: &mut ResolverStats, now_ms: i64, cfg: &SmartPoolConfig) {
    let sm = &mut st.smart;
    let initial_cap = initial_capacity(cfg);
    let min_cap = min_capacity(cfg);
    let mut restored = sm.peak_capacity_qps.min((initial_cap * 0.5).max(sm.capacity_qps * 1.5));
    restored = restored.max(min_cap);
    sm.capacity_qps = sm.capacity_qps.max(restored);
    sm.backoff_until_ms = 0;
    sm.backoff_step = 0;
    sm.recovery_successes = 0;
    sm.cooldown_reason.clear();
    sm.probe_failures = 0;
    sm.tokens = sm.tokens.max(sm.capacity_qps.min(4.0));
    sm.rate_limit_recent = 0.0;
    sm.timeouts_recent = 0.0;
    sm.ewma_success = sm.ewma_success.max(0.9);
    let _ = now_ms;
}

pub fn smart_apply_outcome(st: &mut ResolverStats, now_ms: i64, rtt_ms: i64, outcome: QueryOutcome, cfg: &SmartPoolConfig) -> (bool, bool, bool) {
    smart_tick(&mut st.smart, cfg, now_ms);
    // returns (rate_limited, timeout, error) flags for pool counters
    if outcome == QueryOutcome::Shadowed {
        if st.smart.inflight > 0 { st.smart.inflight -= 1; }
        return (false, false, false);
    }
    if outcome == QueryOutcome::RateLimitSignal {
        let limited = smart_rate_limit(st, now_ms, cfg);
        return (limited, false, false);
    }
    if st.smart.inflight > 0 { st.smart.inflight -= 1; }
    let mut rate_limited = false;
    let mut timed_out = false;
    let mut errored = false;
    match outcome {
        QueryOutcome::Success => {
            let sm = &mut st.smart;
            sm.smart_success += 1;
            if rtt_ms > 0 {
                let ms = clamp_float(rtt_ms as f64, 1.0, 60000.0);
                if !sm.has_rtt { sm.ewma_rtt_ms = ms; sm.has_rtt = true; }
                else { sm.ewma_rtt_ms = sm.ewma_rtt_ms * (1.0 - SMART_RTT_ALPHA) + ms * SMART_RTT_ALPHA; }
            }
            sm.ewma_success = sm.ewma_success * (1.0 - SMART_OUTCOME_ALPHA) + SMART_OUTCOME_ALPHA;
            sm.timeouts_recent *= 0.85;
            sm.probe_failures = 0;
            if sm.backoff_step > 0 || sm.backoff_until_ms != 0 || !sm.cooldown_reason.is_empty() {
                if now_ms >= sm.backoff_until_ms {
                    sm.recovery_successes += 1;
                    if sm.recovery_successes >= recovery_successes(cfg) {
                        smart_recover(st, now_ms, cfg);
                    }
                }
            }
        }
        QueryOutcome::RateLimited => {
            st.smart.smart_failures += 1;
            rate_limited = smart_rate_limit(st, now_ms, cfg);
        }
        QueryOutcome::Timeout => {
            timed_out = true;
            {
                let sm = &mut st.smart;
                sm.smart_failures += 1;
                sm.timeout_total += 1;
                sm.timeouts_recent += 1.0;
                sm.ewma_success *= 0.9;
                let _ = sm;
            }
            let sm = &mut st.smart;
            smart_cut_capacity(sm, cfg, now_ms, 0.9);
            sm.tokens -= 0.5;
            if sm.timeouts_recent >= SMART_PRESSURE_THRESHOLD && sm.ewma_success < SMART_FAILING_SUCCESS {
                let base = (recovery_cooldown_ms(cfg) / 2).max(2000);
                smart_enter_backoff(st, now_ms, "silent_drops", base, cfg);
            }
        }
        QueryOutcome::Error => {
            errored = true;
            let sm = &mut st.smart;
            sm.smart_failures += 1;
            sm.timeouts_recent += 0.5;
            sm.ewma_success *= 0.9;
            sm.tokens = sm.tokens.min(0.0) - 1.0;
            if sm.smart_failures >= 3 && sm.ewma_success < 0.5 {
                let base = (recovery_cooldown_ms(cfg) / 2).max(2000);
                smart_enter_backoff(st, now_ms, "write_error", base, cfg);
            }
        }
        QueryOutcome::Shadowed | QueryOutcome::RateLimitSignal => {}
    }
    (rate_limited, timed_out, errored)
}

pub fn smart_apply_probe(st: &mut ResolverStats, ok: bool, rtt_ms: i64, now_ms: i64, cfg: &SmartPoolConfig) {
    smart_tick(&mut st.smart, cfg, now_ms);
    let sm = &mut st.smart;
    if ok {
        sm.probe_failures = 0;
        if rtt_ms > 0 {
            let ms = clamp_float(rtt_ms as f64, 1.0, 60000.0);
            if !sm.has_rtt { sm.ewma_rtt_ms = ms; sm.has_rtt = true; }
            else { sm.ewma_rtt_ms = sm.ewma_rtt_ms * 0.8 + ms * 0.2; }
        }
        sm.ewma_success = sm.ewma_success * 0.85 + 0.15;
        if sm.backoff_step > 0 || sm.backoff_until_ms != 0 || !sm.cooldown_reason.is_empty() {
            if now_ms >= sm.backoff_until_ms {
                sm.recovery_successes += 1;
                if sm.recovery_successes >= recovery_successes(cfg) {
                    smart_recover(st, now_ms, cfg);
                }
            }
        }
        return;
    }
    sm.probe_failures += 1;
    sm.ewma_success *= 0.9;
    sm.timeouts_recent += 0.25;
    if sm.backoff_until_ms != 0 && now_ms < sm.backoff_until_ms { return; }
    if sm.probe_failures >= 2 {
        let base = (recovery_cooldown_ms(cfg) / 2).max(2000);
        smart_enter_backoff(st, now_ms, "probe_failed", base, cfg);
    }
}

pub fn smart_state_rank(state: &str) -> i64 {
    match state { "healthy" => 4, "recovering" => 3, "unknown" => 2, "degraded" => 1, _ => 0 }
}

pub fn smart_weight(st: &ResolverStats, preferred_key: &str, now_ms: i64, cfg: &SmartPoolConfig, include_latency: bool) -> f64 {
    let mut cap = st.smart.capacity_qps.max(min_capacity(cfg));
    cap = cap.max(0.0);
    let mut w = cap * smart_health_factor(st, now_ms);
    if include_latency { w *= smart_latency_factor(st); }
    if !preferred_key.is_empty() && crate::config::resolver_key(&st.cfg) == preferred_key { w *= SMART_PREFERRED_BIAS; }
    if w < 0.001 { w = 0.001; }
    w
}
