use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use crate::config::{
    clamp_float, resolver_key, Config, ResolverConfig, SmartPoolConfig, SMART_MODE_PER_CLONE, SMART_MODE_SHARED,
    SMART_STRATEGY_AUTO, SMART_STRATEGY_LOWEST_LATENCY, SMART_STRATEGY_ROUND_ROBIN, SMART_STRATEGY_WEIGHTED,
};
use crate::engine::EngineInner;
use crate::smart_pool::*;
use crate::stats::{ResolverSnapshot, SmartPoolSnapshot};

#[derive(Clone, Debug, Default)]
pub struct ResolverStats {
    pub cfg: ResolverConfig,
    pub rtt_ms: f64,
    pub has_rtt: bool,
    pub successes: i64,
    pub failures: i64,
    pub timeouts: i64,
    pub soft_failures: i64,
    pub consecutive_failures: i64,
    pub probes: i64,
    pub last_error: String,
    pub last_probe_ms: i64,
    pub last_success_ms: i64,
    pub last_failure_ms: i64,
    pub cooldown_until_ms: i64,
    pub active: i64,
    pub preferred: i64,
    pub global: bool,
    pub smart: SmartResolverState,
}

#[derive(Clone, Debug)]
pub struct SmartPlanRequest {
    pub clone_id: String,
    pub assigned: Vec<ResolverConfig>,
}

struct PoolInner {
    stats: HashMap<String, ResolverStats>,
    order: Vec<String>,
    last_nudge: HashMap<String, i64>,
    smart_cfg: SmartPoolConfig,
    smart_queries: i64,
    smart_duplicated: i64,
    smart_rate_limited: i64,
    smart_timeouts: i64,
    smart_clone_queries: HashMap<String, i64>,
    smart_last_decision: String,
    smart_last_decision_at_ms: i64,
}

pub struct ResolverPool {
    inner: Mutex<PoolInner>,
    eng: Mutex<Option<Weak<EngineInner>>>,
}

impl Default for ResolverPool {
    fn default() -> Self { Self::new() }
}

impl ResolverPool {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(PoolInner {
                stats: HashMap::new(),
                order: Vec::new(),
                last_nudge: HashMap::new(),
                smart_cfg: SmartPoolConfig::default(),
                smart_queries: 0,
                smart_duplicated: 0,
                smart_rate_limited: 0,
                smart_timeouts: 0,
                smart_clone_queries: HashMap::new(),
                smart_last_decision: String::new(),
                smart_last_decision_at_ms: 0,
            }),
            eng: Mutex::new(None),
        }
    }

    pub fn set_engine(&self, e: &Arc<EngineInner>) {
        if let Ok(mut g) = self.eng.lock() { *g = Some(Arc::downgrade(e)); }
    }

    pub fn log(&self, level: &str, scope: &str, msg: &str) {
        if let Ok(g) = self.eng.lock() {
            if let Some(e) = g.as_ref().and_then(|w| w.upgrade()) {
                e.logs.add(level, scope, msg);
            }
        }
    }

    pub fn sync_config(&self, cfg: &Config) {
        let mut g = self.inner.lock().unwrap();
        let mut smart = cfg.smart_pool.clone();
        smart.normalize();
        g.smart_cfg = smart;
        for old in g.stats.values_mut() {
            old.global = false;
            old.preferred = 0;
        }
        let old_stats = std::mem::take(&mut g.stats);
        let mut next: HashMap<String, ResolverStats> = HashMap::new();
        let mut order: Vec<String> = Vec::new();
        let upsert = |r: ResolverConfig, global: bool, next: &mut HashMap<String, ResolverStats>, order: &mut Vec<String>| {
            let key = resolver_key(&r);
            if let Some(st) = next.get_mut(&key) {
                if global { st.global = true; }
                return;
            }
            let mut st = old_stats.get(&key).cloned().unwrap_or_default();
            st.cfg = r;
            st.global = global;
            next.insert(key.clone(), st);
            order.push(key);
        };
        for clone in &cfg.clones {
            for (i, r) in clone.resolvers.iter().enumerate() {
                upsert(r.clone(), false, &mut next, &mut order);
                if i == 0 && clone.enabled {
                    let key = resolver_key(r);
                    if let Some(st) = next.get_mut(&key) { st.preferred += 1; }
                }
            }
        }
        if g.smart_cfg.mode == SMART_MODE_SHARED {
            for r in &cfg.resolvers {
                upsert(r.clone(), true, &mut next, &mut order);
            }
        }
        g.stats = next;
        g.order = order;
    }

    pub fn set_active(&self, key: &str, delta: i64) {
        let mut g = self.inner.lock().unwrap();
        if let Some(st) = g.stats.get_mut(key) {
            st.active = (st.active + delta).max(0);
        }
    }

    pub fn record_success(&self, key: &str, rtt_ms: i64) {
        let ms = if rtt_ms > 0 { clamp_float(rtt_ms as f64, 1.0, 60000.0) } else { 0.0 };
        let now = crate::now_ms();
        let mut g = self.inner.lock().unwrap();
        let Some(st) = g.stats.get_mut(key) else { return };
        if rtt_ms > 0 {
            if !st.has_rtt { st.rtt_ms = ms; st.has_rtt = true; }
            else { st.rtt_ms = st.rtt_ms * 0.7 + ms * 0.3; }
        }
        st.successes += 1;
        st.consecutive_failures = 0;
        st.soft_failures = 0;
        st.last_error.clear();
        st.last_success_ms = now;
        st.cooldown_until_ms = 0;
    }

    pub fn record_failure(&self, key: &str, err: &str, timeout: bool) {
        if err.is_empty() { return; }
        let now = crate::now_ms();
        let mut g = self.inner.lock().unwrap();
        let Some(st) = g.stats.get_mut(key) else { return };
        st.failures += 1;
        if timeout { st.timeouts += 1; }
        st.consecutive_failures += 1;
        st.last_error = err.to_string();
        st.last_failure_ms = now;
        if st.consecutive_failures >= 2 {
            let mut cd = if timeout { 20000 } else { 15000 };
            let extra = (st.consecutive_failures - 2) * 10000;
            if extra > 0 { cd += extra; }
            st.cooldown_until_ms = now + cd.min(90000);
        }
    }

    pub fn record_soft_failure(&self, key: &str, err: &str) {
        if err.is_empty() { return; }
        let now = crate::now_ms();
        let mut g = self.inner.lock().unwrap();
        let Some(st) = g.stats.get_mut(key) else { return };
        st.soft_failures += 1;
        st.last_error = err.to_string();
        st.last_failure_ms = now;
        if st.soft_failures >= 3 { st.cooldown_until_ms = now + 12000; }
    }

    pub fn record_probe(&self, key: &str, rtt_ms: i64, err: Option<&str>, timeout: bool) {
        let now = crate::now_ms();
        let cfg = {
            let mut g = self.inner.lock().unwrap();
            if let Some(st) = g.stats.get_mut(key) { st.last_probe_ms = now; st.probes += 1; }
            g.smart_cfg.clone()
        };
        if let Some(e) = err {
            self.record_failure(key, e, timeout);
            let mut g = self.inner.lock().unwrap();
            if let Some(st) = g.stats.get_mut(key) { smart_apply_probe(st, false, 0, now, &cfg); }
        } else {
            self.record_success(key, rtt_ms);
            let mut g = self.inner.lock().unwrap();
            if let Some(st) = g.stats.get_mut(key) { smart_apply_probe(st, true, rtt_ms, now, &cfg); }
        }
    }

    pub fn smart_report(&self, key: &str, rtt_ms: i64, outcome: QueryOutcome) {
        if key.trim().is_empty() { return; }
        let now = crate::now_ms();
        let mut g = self.inner.lock().unwrap();
        let cfg = g.smart_cfg.clone();
        let Some(st) = g.stats.get_mut(key) else { return };
        let _ = smart_apply_outcome(st, now, rtt_ms, outcome, &cfg);
        if matches!(outcome, QueryOutcome::RateLimited | QueryOutcome::RateLimitSignal) { g.smart_rate_limited += 1; }
        if outcome == QueryOutcome::Timeout { g.smart_timeouts += 1; }
    }

    fn score_locked(st: &ResolverStats, now_ms: i64) -> f64 {
        let mut score = if st.has_rtt { st.rtt_ms } else { 350.0 };
        let samples = st.successes + st.failures;
        if samples > 0 { score += (st.failures as f64 / samples as f64) * 900.0; }
        score += st.consecutive_failures as f64 * 1000.0;
        score += st.timeouts.min(8) as f64 * 120.0;
        score += st.soft_failures as f64 * 250.0;
        if st.cooldown_until_ms != 0 && now_ms < st.cooldown_until_ms {
            let remaining = (st.cooldown_until_ms - now_ms) as f64 / 1000.0;
            score += 4000.0 + remaining * 80.0;
        }
        score
    }

    fn state_locked(st: &ResolverStats, now_ms: i64) -> &'static str {
        let samples = st.successes + st.failures;
        if samples == 0 && st.probes == 0 && !st.has_rtt { return "unknown"; }
        if st.consecutive_failures >= 3 || (st.failures >= 3 && st.successes == 0) { return "unavailable"; }
        if (st.cooldown_until_ms != 0 && now_ms < st.cooldown_until_ms)
            || st.consecutive_failures >= 2
            || st.soft_failures >= 2
            || (samples >= 4 && st.failures as f64 / samples as f64 > 0.35 && st.successes < 3)
        {
            return "degraded";
        }
        "healthy"
    }

    pub fn has_degraded(&self) -> bool {
        let now = crate::now_ms();
        let mut g = self.inner.lock().unwrap();
        let cfg = g.smart_cfg.clone();
        for st in g.stats.values_mut() {
            smart_tick(&mut st.smart, &cfg, now);
            if st.consecutive_failures > 0 || st.soft_failures > 0 || (st.cooldown_until_ms != 0 && now < st.cooldown_until_ms) {
                return true;
            }
            if matches!(smart_state(st, now), "degraded" | "recovering" | "backoff") { return true; }
        }
        false
    }

    pub fn allow_nudge(&self, clone_id: &str, window_ms: i64) -> bool {
        if clone_id.is_empty() { return false; }
        let now = crate::now_ms();
        let mut g = self.inner.lock().unwrap();
        if let Some(last) = g.last_nudge.get(clone_id) {
            if now - *last < window_ms { return false; }
        }
        g.last_nudge.insert(clone_id.to_string(), now);
        true
    }

    fn snapshot_locked(g: &mut PoolInner, key: &str, now: i64) -> ResolverSnapshot {
        let Some(st) = g.stats.get(key).cloned() else {
            return ResolverSnapshot { state: "unknown".into(), ..Default::default() };
        };
        let smart_cfg = g.smart_cfg.clone();
        let mut st = st;
        smart_tick(&mut st.smart, &smart_cfg, now);
        let state_str = Self::state_locked(&st, now).to_string();
        let pool_state = smart_state(&st, now).to_string();
        let samples = st.successes + st.failures;
        let success_rate = if samples > 0 { st.successes as f64 / samples as f64 } else { 0.0 };
        let pool_samples = st.smart.smart_success + st.smart.smart_failures;
        let pool_success_rate = if pool_samples > 0 { st.smart.smart_success as f64 / pool_samples as f64 } else { 0.0 };
        if let Some(orig) = g.stats.get_mut(key) {
            orig.smart = st.smart.clone();
        }
        ResolverSnapshot {
            id: st.cfg.id.clone(), name: st.cfg.name.clone(), address: st.cfg.address.clone(),
            resolver_type: st.cfg.resolver_type.clone(), state: state_str,
            rtt_ms: if st.has_rtt { (st.rtt_ms + 0.5) as i64 } else { 0 },
            score: (Self::score_locked(&st, now) + 0.5) as i64,
            success_rate, successes: st.successes, failures: st.failures, timeouts: st.timeouts,
            soft_failures: st.soft_failures, consecutive_failures: st.consecutive_failures, probes: st.probes,
            active_clones: st.active, preferred_clones: st.preferred, last_error: st.last_error.clone(),
            last_probe_ms: st.last_probe_ms,
            global: st.global, pool_state, pool_score: smart_score(&st, now), pool_success_rate,
            capacity_qps: st.smart.capacity_qps, recent_qps: st.smart.recent_qps, inflight: st.smart.inflight,
            pool_queries: st.smart.queries, pool_successes: st.smart.smart_success, pool_failures: st.smart.smart_failures,
            rate_limited: st.smart.rate_limit_total, pool_timeouts: st.smart.timeout_total,
            backoff_until_ms: st.smart.backoff_until_ms, cooldown_reason: st.smart.cooldown_reason.clone(),
        }
    }

    pub fn snapshot(&self) -> Vec<ResolverSnapshot> {
        let now = crate::now_ms();
        let mut g = self.inner.lock().unwrap();
        let order = g.order.clone();
        let mut out = Vec::with_capacity(order.len());
        for key in order {
            if g.stats.contains_key(&key) {
                out.push(Self::snapshot_locked(&mut g, &key, now));
            }
        }
        out
    }

    pub fn snapshot_for(&self, r: &ResolverConfig) -> ResolverSnapshot {
        let now = crate::now_ms();
        let key = resolver_key(r);
        let mut g = self.inner.lock().unwrap();
        if !g.stats.contains_key(&key) {
            return ResolverSnapshot {
                id: r.id.clone(), name: r.name.clone(), address: r.address.clone(),
                resolver_type: r.resolver_type.clone(), state: "unknown".into(), ..Default::default()
            };
        }
        Self::snapshot_locked(&mut g, &key, now)
    }

    pub fn health(&self, r: &ResolverConfig) -> (String, i64) {
        if r.address.trim().is_empty() { return (String::new(), 0); }
        let s = self.snapshot_for(r);
        (s.state, s.score)
    }

    pub fn clone_contribution(&self, c: &crate::config::CloneConfig) -> (i64, f64) {
        let now = crate::now_ms();
        let mut g = self.inner.lock().unwrap();
        let queries = *g.smart_clone_queries.get(&c.id).unwrap_or(&0);
        let cfg = g.smart_cfg.clone();
        let keys = self.smart_candidate_keys_locked(&g, SmartPlanRequest { clone_id: c.id.clone(), assigned: c.resolvers.clone() });
        let min_cap = min_capacity(&cfg);
        let mut total_cap = 0.0;
        let mut total_load = 0.0;
        for key in keys {
            if let Some(st) = g.stats.get_mut(&key) {
                smart_tick(&mut st.smart, &cfg, now);
                total_cap += st.smart.capacity_qps.max(min_cap);
                total_load += st.smart.recent_qps + st.smart.inflight as f64;
            }
        }
        if total_cap <= 0.0 { (queries, 0.0) } else { (queries, clamp_float(total_load / total_cap, 0.0, 1.0)) }
    }

    pub fn probe_interval(&self) -> Duration {
        Duration::from_millis(probe_interval_ms(&self.inner.lock().unwrap().smart_cfg) as u64)
    }

    pub fn degraded_probe_interval(&self) -> Duration {
        Duration::from_millis(degraded_probe_interval_ms(&self.inner.lock().unwrap().smart_cfg) as u64)
    }

    pub fn smart_candidates_for(&self, c: &crate::config::CloneConfig) -> Vec<ResolverConfig> {
        let g = self.inner.lock().unwrap();
        if g.smart_cfg.mode == SMART_MODE_SHARED {
            let out: Vec<ResolverConfig> = g.order.iter().filter_map(|k| g.stats.get(k)).filter(|s| s.global).map(|s| s.cfg.clone()).collect();
            if !out.is_empty() { return out; }
            return g.order.iter().filter_map(|k| g.stats.get(k)).map(|s| s.cfg.clone()).collect();
        }
        c.resolvers.clone()
    }

    pub fn smart_transport_for(&self, c: &crate::config::CloneConfig) -> (Vec<ResolverConfig>, Option<SmartPlanRequest>) {
        let candidates = self.smart_candidates_for(c);
        if candidates.is_empty() {
            return (Vec::new(), None);
        }
        let req = SmartPlanRequest { clone_id: c.id.clone(), assigned: c.resolvers.clone() };
        (candidates, Some(req))
    }

    fn smart_candidate_keys_locked(&self, g: &PoolInner, req: SmartPlanRequest) -> Vec<String> {
        if g.smart_cfg.mode == SMART_MODE_SHARED {
            let mut out: Vec<String> = g.order.iter().filter(|k| g.stats.get(*k).map(|s| s.global).unwrap_or(false)).cloned().collect();
            if out.is_empty() { out = g.order.clone(); }
            return out;
        }
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for r in req.assigned {
            let key = resolver_key(&r);
            if seen.insert(key.clone()) && g.stats.contains_key(&key) {
                out.push(key);
            }
        }
        out
    }

    fn smart_eligible_keys(&self, g: &PoolInner, keys: &[String], now: i64) -> Vec<String> {
        let out: Vec<String> = keys.iter().filter(|k| {
            let state = smart_state(&g.stats[*k], now);
            state != "backoff" && state != "recovering"
        }).cloned().collect();
        if out.is_empty() { keys.to_vec() } else { out }
    }

    fn smart_all_backoff(g: &PoolInner, keys: &[String], now: i64) -> bool {
        !keys.is_empty() && keys.iter().all(|k| matches!(smart_state(&g.stats[k], now), "backoff" | "recovering"))
    }

    fn smart_rank_keys(&self, g: &PoolInner, keys: &[String], max_concurrent: i64, now: i64) -> Vec<String> {
        let maxc = if max_concurrent <= 0 { 8 } else { max_concurrent };
        let mut available: Vec<String> = keys.iter().filter(|k| g.stats[*k].smart.inflight < maxc).cloned().collect();
        if available.is_empty() { available = keys.to_vec(); }
        available.sort_by(|a, b| {
            let sa = &g.stats[a];
            let sb = &g.stats[b];
            let ra = smart_state_rank(smart_state(sa, now));
            let rb = smart_state_rank(smart_state(sb, now));
            if ra != rb { return rb.cmp(&ra); }
            let rtta = if sa.smart.has_rtt { sa.smart.ewma_rtt_ms } else { 150.0 };
            let rttb = if sb.smart.has_rtt { sb.smart.ewma_rtt_ms } else { 150.0 };
            rtta.partial_cmp(&rttb).unwrap_or(std::cmp::Ordering::Equal)
        });
        available
    }

    fn smart_least_bad(g: &PoolInner, keys: &[String], now: i64) -> Option<String> {
        let mut best: Option<(String, f64, i64)> = None;
        for k in keys {
            let st = &g.stats[k];
            let score = smart_score(st, now);
            let until = st.smart.backoff_until_ms;
            let better = match &best {
                None => true,
                Some((_, bs, bu)) => score > *bs || (score == *bs && until < *bu),
            };
            if better { best = Some((k.clone(), score, until)); }
        }
        best.map(|b| b.0)
    }

    fn smart_pick_first(&self, g: &mut PoolInner, keys: &[String], strategy: &str, preferred: &str, now: i64) -> Option<String> {
        if keys.is_empty() { return None; }
        let cfg = g.smart_cfg.clone();
        match strategy {
            SMART_STRATEGY_ROUND_ROBIN => {
                let total = keys.len() as f64;
                let mut best: Option<String> = None;
                let mut best_credit = f64::NEG_INFINITY;
                for k in keys {
                    let st = g.stats.get_mut(k).unwrap();
                    st.smart.credit += 1.0;
                    if st.smart.credit > best_credit { best_credit = st.smart.credit; best = Some(k.clone()); }
                }
                if let Some(b) = &best { g.stats.get_mut(b).unwrap().smart.credit -= total; }
                best
            }
            SMART_STRATEGY_LOWEST_LATENCY => {
                let mut best: Option<String> = None;
                let mut best_score = f64::INFINITY;
                for k in keys {
                    let st = &g.stats[k];
                    let sm = &st.smart;
                    let rtt = if sm.has_rtt { sm.ewma_rtt_ms } else { 250.0 };
                    let mut score = rtt + sm.inflight as f64 * 25.0 + sm.timeouts_recent * 80.0 + sm.rate_limit_recent * 150.0;
                    score += match smart_state(st, now) { "degraded" => 150.0, "recovering" => 80.0, "backoff" => 5000.0, _ => 0.0 };
                    if !preferred.is_empty() && resolver_key(&st.cfg) == preferred { score *= 0.9; }
                    if score < best_score { best_score = score; best = Some(k.clone()); }
                }
                best
            }
            SMART_STRATEGY_WEIGHTED => {
                let mut total = 0.0;
                let mut best: Option<String> = None;
                let mut best_credit = f64::NEG_INFINITY;
                for k in keys {
                    let w = smart_weight(&g.stats[k], preferred, now, &cfg, false);
                    let st = g.stats.get_mut(k).unwrap();
                    st.smart.credit += w;
                    total += w;
                    if st.smart.credit > best_credit { best_credit = st.smart.credit; best = Some(k.clone()); }
                }
                if let Some(b) = &best { g.stats.get_mut(b).unwrap().smart.credit -= total; }
                best
            }
            _ => {
                let with_quota: Vec<String> = keys.iter().filter(|k| g.stats[*k].smart.tokens >= 0.0).cloned().collect();
                if with_quota.is_empty() {
                    let min_cap = min_capacity(&cfg);
                    let mut best: Option<String> = None;
                    let mut best_score = f64::NEG_INFINITY;
                    for k in keys {
                        let st = &g.stats[k];
                        let cap = st.smart.capacity_qps.max(min_cap);
                        let mut score = st.smart.tokens / cap - st.smart.inflight as f64 * 0.1;
                        if smart_state(st, now) == "healthy" { score += 0.05; }
                        if !preferred.is_empty() && resolver_key(&st.cfg) == preferred { score += 0.02; }
                        if score > best_score { best_score = score; best = Some(k.clone()); }
                    }
                    return best;
                }
                let mut total = 0.0;
                let mut best: Option<String> = None;
                let mut best_credit = f64::NEG_INFINITY;
                for k in &with_quota {
                    let w = smart_weight(&g.stats[k], preferred, now, &cfg, true);
                    let st = g.stats.get_mut(k).unwrap();
                    st.smart.credit += w;
                    total += w;
                    if st.smart.credit > best_credit { best_credit = st.smart.credit; best = Some(k.clone()); }
                }
                if let Some(b) = &best { g.stats.get_mut(b).unwrap().smart.credit -= total; }
                best
            }
        }
    }

    fn smart_next_distinct(g: &PoolInner, keys: &[String], chosen: &[String], now: i64) -> Option<String> {
        if keys.len() <= chosen.len() { return None; }
        let mut rest: Vec<String> = keys.iter().filter(|k| !chosen.contains(k)).cloned().collect();
        let preferred: Vec<String> = rest.iter().filter(|k| matches!(smart_state(&g.stats[*k], now), "healthy" | "unknown")).cloned().collect();
        if !preferred.is_empty() { rest = preferred; }
        rest.sort_by(|a, b| {
            let sa = &g.stats[a];
            let sb = &g.stats[b];
            let sca = smart_score(sa, now);
            let scb = smart_score(sb, now);
            if sca != scb { return scb.partial_cmp(&sca).unwrap_or(std::cmp::Ordering::Equal); }
            let ra = if sa.smart.has_rtt { sa.smart.ewma_rtt_ms } else { 150.0 };
            let rb = if sb.smart.has_rtt { sb.smart.ewma_rtt_ms } else { 150.0 };
            ra.partial_cmp(&rb).unwrap_or(std::cmp::Ordering::Equal)
        });
        rest.first().cloned()
    }

    pub fn smart_plan(&self, req: SmartPlanRequest) -> Vec<ResolverConfig> {
        let now = crate::now_ms();
        let mut g = self.inner.lock().unwrap();
        let cfg = g.smart_cfg.clone();
        let mut cands = self.smart_candidate_keys_locked(&g, req.clone());
        if cands.is_empty() { return Vec::new(); }
        for k in &cands {
            if let Some(st) = g.stats.get_mut(k) { smart_tick(&mut st.smart, &cfg, now); }
        }
        let preferred = if cfg.mode == SMART_MODE_PER_CLONE && !req.assigned.is_empty() {
            resolver_key(&req.assigned[0])
        } else { String::new() };
        cands = self.smart_eligible_keys(&g, &cands, now);
        let all_backoff = Self::smart_all_backoff(&g, &cands, now);
        cands = self.smart_rank_keys(&g, &cands, cfg.max_concurrent, now);
        if cands.is_empty() { return Vec::new(); }
        let strategy = if cfg.strategy.is_empty() { SMART_STRATEGY_AUTO } else { cfg.strategy.as_str() };
        let primary = if all_backoff { Self::smart_least_bad(&g, &cands, now) }
            else { self.smart_pick_first(&mut g, &cands, strategy, &preferred, now) };
        let Some(primary) = primary else { return Vec::new() };
        let mut chosen = vec![primary];
        let dup = cfg.query_duplication.clamp(1, 3);
        while (chosen.len() as i64) < dup {
            let Some(next) = Self::smart_next_distinct(&g, &cands, &chosen, now) else { break };
            chosen.push(next);
        }
        let mut out = Vec::with_capacity(chosen.len());
        for k in &chosen {
            let st = g.stats.get_mut(k).unwrap();
            st.smart.inflight += 1;
            st.smart.queries += 1;
            st.smart.tokens -= 1.0;
            st.smart.bucket_count += 1;
            st.smart.last_selected_ms = now;
            out.push(st.cfg.clone());
        }
        g.smart_queries += chosen.len() as i64;
        if !req.clone_id.is_empty() {
            *g.smart_clone_queries.entry(req.clone_id.clone()).or_insert(0) += 1;
        }
        if chosen.len() > 1 { g.smart_duplicated += 1; }
        if g.smart_last_decision.is_empty() || now - g.smart_last_decision_at_ms >= 1000 {
            let names: Vec<String> = chosen.iter().map(|k| g.stats[k].cfg.name.clone()).collect();
            g.smart_last_decision = format!("{} picked {}", strategy, names.join(" + "));
            g.smart_last_decision_at_ms = now;
        }
        out
    }

    pub fn smart_snapshot(&self) -> SmartPoolSnapshot {
        let now = crate::now_ms();
        let mut g = self.inner.lock().unwrap();
        let cfg = g.smart_cfg.clone();
        let mut snap = SmartPoolSnapshot {
            enabled: true, mode: cfg.mode.clone(), strategy: cfg.strategy.clone(),
            max_concurrent: cfg.max_concurrent, query_duplication: cfg.query_duplication,
            probe_interval_sec: cfg.probe_interval_sec, degraded_probe_interval_sec: cfg.degraded_probe_interval_sec,
            recovery_cooldown_sec: cfg.recovery_cooldown_sec,
            queries: g.smart_queries, duplicated: g.smart_duplicated, rate_limited: g.smart_rate_limited,
            timeouts: g.smart_timeouts, last_decision: g.smart_last_decision.clone(),
            last_decision_ms: g.smart_last_decision_at_ms, ..Default::default()
        };
        let keys: Vec<String> = if cfg.mode == SMART_MODE_SHARED {
            let globals: Vec<String> = g.order.iter().filter(|k| g.stats.get(*k).map(|s| s.global).unwrap_or(false)).cloned().collect();
            if globals.is_empty() { g.order.clone() } else { globals }
        } else { g.order.clone() };
        snap.total = keys.len() as i64;
        let mut best: Option<(String, f64)> = None;
        let mut worst: Option<(String, f64)> = None;
        for k in &keys {
            let (state, score, name, addr) = {
                let st = g.stats.get_mut(k).unwrap();
                smart_tick(&mut st.smart, &cfg, now);
                (smart_state(st, now).to_string(), smart_score(st, now), st.cfg.name.clone(), st.cfg.address.clone())
            };
            match state.as_str() {
                "healthy" => { snap.healthy += 1; snap.active += 1; }
                "degraded" | "recovering" => { snap.degraded += 1; snap.active += 1; }
                "backoff" => { snap.backoff += 1; }
                "unknown" => { snap.active += 1; }
                _ => {}
            }
            let label = if name.is_empty() { addr } else { name };
            if best.as_ref().map(|b| score > b.1).unwrap_or(true) { best = Some((label.clone(), score)); }
            if worst.as_ref().map(|w| score < w.1).unwrap_or(true) { worst = Some((label, score)); }
        }
        if let Some((n, s)) = best { snap.best_resolver = n; snap.best_score = s; }
        if let Some((n, s)) = worst { snap.worst_resolver = n; snap.worst_score = s; }
        snap.backend = if snap.backoff > 0 && snap.active == 0 { "backing_off" }
            else if snap.queries == 0 { "idle" } else { "balancing" }.to_string();
        snap
    }

    /// Probe resolvers that are due. Returns the probes to run outside the lock.
    pub fn take_probe_jobs(&self, limit: usize) -> Vec<ResolverConfig> {
        let now = crate::now_ms();
        let mut g = self.inner.lock().unwrap();
        let mut min_gap = probe_interval_ms(&g.smart_cfg);
        let smart_cfg = g.smart_cfg.clone();
        let mut any_degraded = false;
        for st in g.stats.values() {
            if st.consecutive_failures > 0 || st.soft_failures > 0 || (st.cooldown_until_ms != 0 && now < st.cooldown_until_ms) {
                any_degraded = true;
            }
            if matches!(smart_state(st, now), "degraded" | "recovering" | "backoff") { any_degraded = true; }
        }
        if any_degraded { min_gap = degraded_probe_interval_ms(&smart_cfg); }
        min_gap = (min_gap * 3 / 4).max(1000);
        let mut cands: Vec<(String, i64, i64)> = Vec::new();
        for key in &g.order {
            let Some(st) = g.stats.get(key) else { continue };
            if st.last_probe_ms != 0 && now - st.last_probe_ms < min_gap { continue; }
            let state = Self::state_locked(st, now);
            let mut rank = match state { "unavailable" => 3, "degraded" => 2, _ => if st.preferred == 0 { 1 } else { 0 } };
            match smart_state(st, now) {
                "backoff" => rank = 4,
                "degraded" | "recovering" => if rank < 3 { rank = 3; },
                _ => {}
            }
            cands.push((key.clone(), rank, st.last_probe_ms));
        }
        cands.sort_by(|a, b| {
            if a.1 != b.1 { return b.1.cmp(&a.1); }
            a.2.cmp(&b.2)
        });
        let mut jobs = Vec::new();
        for (key, _, _) in cands.into_iter().take(limit) {
            if let Some(st) = g.stats.get_mut(&key) {
                st.last_probe_ms = now; // reserve before releasing the lock
                jobs.push(st.cfg.clone());
            }
        }
        jobs
    }

    pub fn all_resolver_configs(&self) -> Vec<ResolverConfig> {
        let g = self.inner.lock().unwrap();
        g.order.iter().filter_map(|k| g.stats.get(k)).map(|s| s.cfg.clone()).collect()
    }

    pub fn probe_failed_or_recovered(&self, res: &ResolverConfig, ok: bool) {
        if let Ok(g) = self.eng.lock() {
            if let Some(e) = g.as_ref().and_then(|w| w.upgrade()) {
                e.on_resolver_probed(res, ok);
            }
        }
    }

    pub fn start_probe_loop(pool: &Arc<Self>, stop: Arc<std::sync::atomic::AtomicBool>) {
        let pool = Arc::clone(pool);
        std::thread::spawn(move || {
            let first = std::time::Instant::now() + Duration::from_secs(2);
            loop {
                let now = std::time::Instant::now();
                let wait = if now < first { first - now } else { if pool.has_degraded() { pool.degraded_probe_interval() } else { pool.probe_interval() } };
                let mut slept = 0u64;
                while slept < wait.as_millis() as u64 {
                    if stop.load(std::sync::atomic::Ordering::Relaxed) { return; }
                    std::thread::sleep(Duration::from_millis(100));
                    slept += 100;
                }
                if stop.load(std::sync::atomic::Ordering::Relaxed) { return; }
                let jobs = pool.take_probe_jobs(4);
                let mut handles = Vec::new();
                for r in jobs {
                    let p = Arc::clone(&pool);
                    handles.push(std::thread::spawn(move || {
                        let start = std::time::Instant::now();
                        match crate::ping::resolver_probe(&r, 4000) {
                            Ok(()) => { let ms = start.elapsed().as_millis() as i64; p.record_probe(&resolver_key(&r), ms, None, false); p.probe_failed_or_recovered(&r, true); }
                            Err(e) => { let timeout = crate::ping::is_timeout_text(&e); p.record_probe(&resolver_key(&r), 0, Some(&e), timeout); p.probe_failed_or_recovered(&r, false); }
                        }
                    }));
                }
                for h in handles { let _ = h.join(); }
            }
        });
    }
}

impl ResolverPool {
    // Exposed for unit tests and diagnostics that need a stable subset.
    pub fn resolver_keys(&self) -> Vec<String> {
        self.inner.lock().unwrap().order.clone()
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{CloneConfig, ResolverConfig, SMART_STRATEGY_AUTO, SMART_STRATEGY_LOWEST_LATENCY, SMART_STRATEGY_ROUND_ROBIN, SMART_STRATEGY_WEIGHTED};

    fn rc(id: &str, address: &str) -> ResolverConfig {
        ResolverConfig { id: id.into(), name: id.into(), resolver_type: "udp".into(), address: address.into() }
    }

    fn pool_with(strategy: &str, dup: i64, max_concurrent: i64, resolvers: Vec<ResolverConfig>) -> (ResolverPool, CloneConfig) {
        let clone = CloneConfig { id: "c1".into(), name: "c1".into(), enabled: true, resolvers: resolvers.clone(), ..Default::default() };
        let mut cfg = Config::default();
        cfg.smart_pool.strategy = strategy.into();
        cfg.smart_pool.query_duplication = dup;
        cfg.smart_pool.max_concurrent = max_concurrent;
        cfg.clones = vec![clone.clone()];
        cfg.apply_defaults();
        let p = ResolverPool::new();
        p.sync_config(&cfg);
        (p, clone)
    }

    fn keys(plan: Vec<ResolverConfig>) -> Vec<String> { plan.iter().map(resolver_key).collect() }

    #[test]
    fn round_robin_spreads_evenly() {
        let rs = vec![rc("r1", "192.0.2.1:53"), rc("r2", "192.0.2.2:53"), rc("r3", "192.0.2.3:53")];
        let (p, c) = pool_with(SMART_STRATEGY_ROUND_ROBIN, 1, 8, rs.clone());
        let mut counts = HashMap::new();
        for _ in 0..9 {
            let k = keys(p.smart_plan(SmartPlanRequest { clone_id: c.id.clone(), assigned: rs.clone() }));
            assert_eq!(k.len(), 1);
            *counts.entry(k[0].clone()).or_insert(0) += 1;
            p.smart_report(&k[0], 20, QueryOutcome::Success);
        }
        for r in rs { assert_eq!(counts.get(&resolver_key(&r)), Some(&3)); }
    }

    #[test]
    fn lowest_latency_prefers_fast_resolver() {
        let slow = rc("slow", "192.0.2.1:53");
        let fast = rc("fast", "192.0.2.2:53");
        let rs = vec![slow.clone(), fast.clone()];
        let (p, c) = pool_with(SMART_STRATEGY_LOWEST_LATENCY, 1, 8, rs.clone());
        p.smart_report(&resolver_key(&slow), 220, QueryOutcome::Success);
        p.smart_report(&resolver_key(&fast), 25, QueryOutcome::Success);
        let k = keys(p.smart_plan(SmartPlanRequest { clone_id: c.id.clone(), assigned: rs }));
        assert_eq!(k, vec![resolver_key(&fast)]);
    }

    #[test]
    fn weighted_follows_learned_capacity() {
        let big = rc("big", "192.0.2.1:53");
        let small = rc("small", "192.0.2.2:53");
        let rs = vec![big.clone(), small.clone()];
        let (p, c) = pool_with(SMART_STRATEGY_WEIGHTED, 1, 8, rs.clone());
        p.smart_report(&resolver_key(&big), 20, QueryOutcome::Success);
        p.smart_report(&resolver_key(&small), 20, QueryOutcome::Success);
        {
            let mut g = p.inner.lock().unwrap();
            let kb = resolver_key(&big);
            let ks = resolver_key(&small);
            g.stats.get_mut(&kb).unwrap().smart.capacity_qps = 30.0;
            g.stats.get_mut(&ks).unwrap().smart.capacity_qps = 3.0;
        }
        let mut counts = HashMap::new();
        for _ in 0..22 {
            let k = keys(p.smart_plan(SmartPlanRequest { clone_id: c.id.clone(), assigned: rs.clone() }));
            assert_eq!(k.len(), 1);
            *counts.entry(k[0].clone()).or_insert(0) += 1;
            p.smart_report(&k[0], 20, QueryOutcome::Success);
        }
        let b = *counts.get(&resolver_key(&big)).unwrap_or(&0);
        let s = *counts.get(&resolver_key(&small)).unwrap_or(&0);
        assert!(b > s * 2, "big={b} small={s}");
        assert!(s > 0, "small got nothing");
    }

    #[test]
    fn duplication_and_backoff_eligibility() {
        let r1 = rc("r1", "192.0.2.1:53");
        let r2 = rc("r2", "192.0.2.2:53");
        let r3 = rc("r3", "192.0.2.3:53");
        let rs = vec![r1.clone(), r2.clone(), r3.clone()];
        let (p, c) = pool_with(SMART_STRATEGY_AUTO, 2, 8, rs.clone());
        let req = SmartPlanRequest { clone_id: c.id.clone(), assigned: rs.clone() };
        let k = keys(p.smart_plan(req.clone()));
        assert_eq!(k.len(), 2);
        assert_ne!(k[0], k[1]);
        p.smart_report(&k[0], 10, QueryOutcome::Success);
        p.smart_report(&k[1], 10, QueryOutcome::Shadowed);
        for _ in 0..4 { p.smart_report(&resolver_key(&r2), 0, QueryOutcome::RateLimited); }
        let k = keys(p.smart_plan(req));
        assert_eq!(k.len(), 2);
        assert!(!k.contains(&resolver_key(&r2)));
        let snap = p.smart_snapshot();
        assert!(snap.enabled);
        assert!(snap.backoff >= 1 || snap.degraded >= 1);
    }

    #[test]
    fn timeouts_enter_backoff_and_snapshot_counts() {
        let r = rc("r1", "192.0.2.1:53");
        let (p, _) = pool_with(SMART_STRATEGY_AUTO, 1, 8, vec![r.clone()]);
        let key = resolver_key(&r);
        p.smart_report(&key, 25, QueryOutcome::Success);
        for _ in 0..6 { p.smart_report(&key, 0, QueryOutcome::Timeout); }
        let snap = p.smart_snapshot();
        assert_eq!(snap.timeouts, 6);
        assert!(snap.backoff >= 1);
        assert_eq!(snap.backend, "backing_off");
        let rs = p.snapshot();
        assert!(rs[0].capacity_qps > 0.0);
        assert_eq!(rs[0].pool_state, "backoff");
    }

    #[test]
    fn per_resolver_inflight_cap_uses_other_resolver() {
        let r1 = rc("r1", "192.0.2.1:53");
        let r2 = rc("r2", "192.0.2.2:53");
        let rs = vec![r1, r2];
        let (p, c) = pool_with(SMART_STRATEGY_ROUND_ROBIN, 1, 1, rs.clone());
        let req = SmartPlanRequest { clone_id: c.id.clone(), assigned: rs };
        let first = keys(p.smart_plan(req.clone()));
        let second = keys(p.smart_plan(req));
        assert_eq!(first.len(), 1);
        assert_eq!(second.len(), 1);
        assert_ne!(first[0], second[0]);
    }

    #[test]
    fn clone_contribution_and_best_worst_snapshot() {
        let r1 = rc("r1", "192.0.2.1:53");
        let r2 = rc("r2", "192.0.2.2:53");
        let rs = vec![r1, r2];
        let (p, c) = pool_with(SMART_STRATEGY_AUTO, 1, 8, rs.clone());
        let k = keys(p.smart_plan(SmartPlanRequest { clone_id: c.id.clone(), assigned: rs }));
        for key in k { p.smart_report(&key, 15, QueryOutcome::Success); }
        let (q, usage) = p.clone_contribution(&c);
        assert_eq!(q, 1);
        assert!((0.0..=1.0).contains(&usage));
        let snap = p.smart_snapshot();
        assert_eq!(snap.total, 2);
        assert!(!snap.best_resolver.is_empty());
        assert!(!snap.worst_resolver.is_empty());
        assert!(snap.best_score >= snap.worst_score);
    }

    #[test]
    fn shared_mode_uses_global_resolvers() {
        let cr = rc("clone-r", "192.0.2.1:53");
        let ga = rc("global-a", "192.0.2.10:53");
        let gb = rc("global-b", "192.0.2.11:53");
        let clone = CloneConfig { id: "c1".into(), name: "c1".into(), enabled: true, resolvers: vec![cr.clone()], ..Default::default() };
        let mut cfg = Config::default();
        cfg.smart_pool.mode = SMART_MODE_SHARED.into();
        cfg.clones = vec![clone.clone()];
        cfg.resolvers = vec![ga.clone(), gb.clone()];
        cfg.apply_defaults();
        let p = ResolverPool::new();
        p.sync_config(&cfg);
        let (targets, req) = p.smart_transport_for(&clone);
        assert!(req.is_some());
        assert_eq!(targets.len(), 2);
        assert!(targets.iter().all(|t| t.id == "global-a" || t.id == "global-b"));
        let planned = p.smart_plan(req.unwrap());
        assert_eq!(planned.len(), 1);
        let snaps = p.snapshot();
        assert_eq!(snaps.len(), 3);
        assert_eq!(snaps.iter().filter(|s| s.global).count(), 2);
    }
}
