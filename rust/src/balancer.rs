use rand::Rng;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use crate::clone::Clone;
use crate::config::{normalize_balancer_profile, Config, BALANCER_STABLE, BALANCER_UNSTABLE, *};
use crate::engine::EngineInner;
use crate::now_ms;

pub const MIN_HEALTHY_POOL: usize = 2;
pub const RAMP_DURATION_SECS: f64 = 30.0;
pub const DEGRADED_SHARE: f64 = 0.4;
pub const DEGRADED_LATENCY_PENALTY: i64 = 1000;
pub const LATENCY_STALE_AFTER_SECS: f64 = 120.0;
pub const LATENCY_DECAY_OVER_SECS: f64 = 300.0;
pub const UNMEASURED_LATENCY: i64 = 500;
pub const FAILOVER_TIER_SATURATION: i64 = 48;
pub const MAX_SKIP_REASONS: usize = 12;

pub const CAPACITY_HALF_LIFE_MS: f64 = 300_000.0;
pub const CAPACITY_BONUS_MAX: f64 = 1500.0;
pub const CAPACITY_HALF_SAT: f64 = 64.0 * 1024.0;
pub const UTILIZATION_PENALTY_MAX: f64 = 600.0;
pub const MIN_CAPACITY_FOR_UTIL: f64 = 8.0 * 1024.0;

pub fn capacity_adjustment(peak: f64, current: f64) -> f64 {
    if peak <= 0.0 { return 0.0; }
    let mut adj = -CAPACITY_BONUS_MAX * peak / (peak + CAPACITY_HALF_SAT);
    if peak >= MIN_CAPACITY_FOR_UTIL {
        let mut util = current / peak;
        if util < 0.0 { util = 0.0; }
        if util > 1.0 { util = 1.0; }
        adj += UTILIZATION_PENALTY_MAX * util * util;
    }
    adj
}

#[derive(Clone, Copy, Debug)]
pub struct BalancerTuning {
    pub load_penalty: f64,
    pub failure_penalty: f64,
    pub degraded_penalty: f64,
    pub ramp_penalty: f64,
    pub fail_half_life_ms: f64,
    pub capacity_aware: bool,
}

pub fn tuning_for(profile: &str) -> BalancerTuning {
    match normalize_balancer_profile(profile).as_str() {
        BALANCER_STABLE => BalancerTuning { load_penalty: 150.0, failure_penalty: 900.0, degraded_penalty: 800.0, ramp_penalty: 250.0, fail_half_life_ms: 30000.0, capacity_aware: false },
        BALANCER_UNSTABLE => BalancerTuning { load_penalty: 200.0, failure_penalty: 3000.0, degraded_penalty: 2500.0, ramp_penalty: 700.0, fail_half_life_ms: 120000.0, capacity_aware: false },
        _ => BalancerTuning { load_penalty: 180.0, failure_penalty: 1800.0, degraded_penalty: 1500.0, ramp_penalty: 400.0, fail_half_life_ms: 60000.0, capacity_aware: false },
    }
}

pub fn decay_factor_ms(elapsed_ms: i64, half_life_ms: f64) -> f64 {
    if elapsed_ms <= 0 || half_life_ms <= 0.0 { 1.0 } else { 0.5_f64.powf(elapsed_ms as f64 / half_life_ms) }
}

pub fn effective_latency(latency_ms: i64, sampled_at: Option<Instant>, now: Instant) -> f64 {
    if latency_ms <= 0 { return UNMEASURED_LATENCY as f64; }
    let Some(sampled_at) = sampled_at else { return latency_ms as f64 };
    let age = now.saturating_duration_since(sampled_at).as_secs_f64();
    if age <= LATENCY_STALE_AFTER_SECS { return latency_ms as f64; }
    let mut frac = (age - LATENCY_STALE_AFTER_SECS) / LATENCY_DECAY_OVER_SECS;
    if frac > 1.0 { frac = 1.0; }
    latency_ms as f64 + (UNMEASURED_LATENCY as f64 - latency_ms as f64) * frac
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eligibility {
    Healthy,
    Degraded,
    Ineligible,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct BalancerSkip {
    pub name: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct BalancerSnapshot {
    pub strategy: String,
    pub profile: String,
    pub healthy: i64,
    pub degraded: i64,
    pub candidates: i64,
    pub picked: String,
    pub reason: String,
    pub picked_at_ms: i64,
    pub skipped: Vec<BalancerSkip>,
}

pub struct BalancerPools {
    pub healthy: Vec<Arc<Clone>>,
    pub degraded: Vec<Arc<Clone>>,
    pub candidates: Vec<Arc<Clone>>,
    pub skipped: Vec<BalancerSkip>,
}

pub fn classify_clones(clones: &[Arc<Clone>], exclude: &HashSet<String>) -> BalancerPools {
    let mut p = BalancerPools { healthy: Vec::new(), degraded: Vec::new(), candidates: Vec::new(), skipped: Vec::new() };
    for c in clones {
        match c.eligibility(exclude) {
            (Eligibility::Healthy, _) => p.healthy.push(Arc::clone(c)),
            (Eligibility::Degraded, _) => p.degraded.push(Arc::clone(c)),
            (Eligibility::Ineligible, why) => {
                if p.skipped.len() < MAX_SKIP_REASONS {
                    p.skipped.push(BalancerSkip { name: c.cfg().name.clone(), reason: why });
                }
            }
        }
    }
    if p.healthy.is_empty() {
        p.candidates = p.degraded.clone();
    } else if p.healthy.len() < MIN_HEALTHY_POOL && !p.degraded.is_empty() {
        p.candidates.extend(p.healthy.iter().cloned());
        p.candidates.extend(p.degraded.iter().cloned());
    } else {
        p.candidates = p.healthy.clone();
    }
    p
}

impl EngineInner {
    pub fn pick_clone(&self, exclude: &HashSet<String>) -> Option<Arc<Clone>> {
        let clones = self.clone_list();
        self.pick_clone_from(&clones, exclude)
    }

    pub fn pick_clone_from(&self, clones: &[Arc<Clone>], exclude: &HashSet<String>) -> Option<Arc<Clone>> {
        let (strategy, profile, capacity_aware) = {
            let s = self.state.lock().unwrap();
            (s.cfg.strategy.clone(), s.cfg.balancer_profile.clone(), s.cfg.capacity_aware_balancing)
        };
        if clones.is_empty() { return None; }
        let pools = classify_clones(clones, exclude);
        if pools.candidates.is_empty() {
            self.note_decision(&strategy, &profile, &pools, None, "no usable clone");
            return None;
        }
        let mut tuning = tuning_for(&profile);
        tuning.capacity_aware = capacity_aware;
        let (picked, reason) = self.choose(&strategy, tuning, &pools.candidates);
        self.note_decision(&strategy, &profile, &pools, picked.as_ref(), &reason);
        picked
    }

    pub fn choose(&self, strategy: &str, tuning: BalancerTuning, candidates: &[Arc<Clone>]) -> (Option<Arc<Clone>>, String) {
        let now = Instant::now();
        if candidates.is_empty() { return (None, "no usable clone".into()); }
        match strategy {
            STRATEGY_LEAST_CONN => {
                let mut best = &candidates[0];
                for c in &candidates[1..] {
                    if c.active_load() < best.active_load() { best = c; }
                }
                (Some(Arc::clone(best)), format!("fewest in-flight connections ({})", best.active_load()))
            }
            STRATEGY_WEIGHTED_LEAST_CONN => {
                let mut best: Option<&Arc<Clone>> = None;
                let mut best_ratio = 0.0;
                for c in candidates {
                    let w = c.cfg().weight.max(1) as f64;
                    let ratio = (c.active_load() + 1) as f64 / (w * c.share_factor(now));
                    let better = match best {
                        None => true,
                        Some(b) => ratio < best_ratio || (ratio == best_ratio && c.latency_score() < b.latency_score()),
                    };
                    if better { best = Some(c); best_ratio = ratio; }
                }
                let best = best.unwrap();
                (Some(Arc::clone(best)), format!("lowest load per weight ({best_ratio:.1})"))
            }
            STRATEGY_LATENCY => {
                let mut best = &candidates[0];
                let mut best_score = best.latency_score();
                for c in &candidates[1..] {
                    let score = c.latency_score();
                    if score < best_score { best = c; best_score = score; }
                }
                (Some(Arc::clone(best)), format!("lowest recent RTT score ({best_score} ms)"))
            }
            STRATEGY_FAILOVER => pick_failover(candidates),
            STRATEGY_ADAPTIVE => {
                let mut best = &candidates[0];
                let mut best_score = best.adaptive_score_with(tuning);
                for c in &candidates[1..] {
                    let score = c.adaptive_score_with(tuning);
                    if score < best_score { best = c; best_score = score; }
                }
                (Some(Arc::clone(best)), format!("best adaptive score ({})", best_score / 10))
            }
            STRATEGY_P2C => {
                if candidates.len() == 1 { return (Some(Arc::clone(&candidates[0])), "only candidate".into()); }
                let mut rng = rand::thread_rng();
                let i = rng.gen_range(0..candidates.len());
                let mut j = rng.gen_range(0..candidates.len() - 1);
                if j >= i { j += 1; }
                let (a, b) = (&candidates[i], &candidates[j]);
                let sa = a.adaptive_score_with(tuning);
                let sb = b.adaptive_score_with(tuning);
                if sb < sa {
                    (Some(Arc::clone(b)), format!("won power-of-two sample (score {} vs {})", sb / 10, sa / 10))
                } else {
                    (Some(Arc::clone(a)), format!("won power-of-two sample (score {} vs {})", sa / 10, sb / 10))
                }
            }
            _ => self.pick_smooth_wrr(candidates, now),
        }
    }

    pub fn pick_smooth_wrr(&self, candidates: &[Arc<Clone>], now: Instant) -> (Option<Arc<Clone>>, String) {
        let _guard = self.wrr_mu.lock().unwrap();
        let mut total = 0i64;
        let mut best: Option<&Arc<Clone>> = None;
        let mut best_credit = i64::MIN;
        for c in candidates {
            let w = c.effective_weight(now);
            let credit = c.wrr_credit_add(w);
            total += w;
            if best.is_none() || credit > best_credit {
                best = Some(c);
                best_credit = credit;
            }
        }
        let best = best.unwrap();
        best.wrr_credit_add(-total);
        (Some(Arc::clone(best)), format!("smooth weighted round-robin (weight {})", best.cfg().weight))
    }

    pub fn note_decision(&self, strategy: &str, profile: &str, pools: &BalancerPools, picked: Option<&Arc<Clone>>, reason: &str) {
        let d = BalancerSnapshot {
            strategy: strategy.to_string(),
            profile: normalize_balancer_profile(profile),
            healthy: pools.healthy.len() as i64,
            degraded: pools.degraded.len() as i64,
            candidates: pools.candidates.len() as i64,
            picked: picked.map(|c| c.cfg().name.clone()).unwrap_or_default(),
            reason: reason.to_string(),
            picked_at_ms: now_ms(),
            skipped: pools.skipped.clone(),
        };
        *self.last_decision.lock().unwrap() = d;
    }

    pub fn balancer_snapshot(&self, cfg: &Config) -> BalancerSnapshot {
        let mut d = self.last_decision.lock().unwrap().clone();
        d.strategy = cfg.strategy.clone();
        d.profile = normalize_balancer_profile(&cfg.balancer_profile);
        d
    }
}

pub fn pick_failover(candidates: &[Arc<Clone>]) -> (Option<Arc<Clone>>, String) {
    if candidates.is_empty() { return (None, "no usable clone".into()); }
    let mut sorted = candidates.to_vec();
    sorted.sort_by_key(|c| c.cfg().priority);
    let mut start = 0;
    while start < sorted.len() {
        let tier = sorted[start].cfg().priority;
        let mut end = start;
        while end < sorted.len() && sorted[end].cfg().priority == tier { end += 1; }
        let mut best: Option<&Arc<Clone>> = None;
        let mut best_score = 0i64;
        for c in &sorted[start..end] {
            if c.active_load() >= FAILOVER_TIER_SATURATION { continue; }
            let score = c.latency_score();
            if best.is_none() || score < best_score { best = Some(c); best_score = score; }
        }
        if let Some(b) = best {
            return (Some(Arc::clone(b)), format!("priority tier {tier} (score {best_score})"));
        }
        start = end;
    }
    let mut best = &sorted[0];
    for c in &sorted[1..] {
        if c.active_load() < best.active_load() { best = c; }
    }
    (Some(Arc::clone(best)), "all tiers saturated; least loaded clone".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clone::HealthState;
    use crate::config::BALANCER_BALANCED;

    fn clone_with(id: &str, weight: i64, priority: i64) -> Arc<Clone> {
        let mut c = crate::config::CloneConfig { id: id.into(), name: id.into(), enabled: true, weight, priority, ..Default::default() };
        c.apply_defaults();
        let cl = Arc::new(Clone::new_for_test(None, c));
        cl.force_state_for_test(HealthState::Healthy, true);
        cl
    }

    #[test]
    fn capacity_scoring_prefers_fast_and_penalises_saturation() {
        assert!(capacity_adjustment(150.0 * 1024.0, 0.0) < capacity_adjustment(30.0 * 1024.0, 0.0));
        assert!(capacity_adjustment(100.0 * 1024.0, 100.0 * 1024.0) > capacity_adjustment(100.0 * 1024.0, 0.0));
        let a = capacity_adjustment(1e12, 0.0);
        assert!(a >= -CAPACITY_BONUS_MAX && a <= 0.0);
    }

    #[test]
    fn smooth_wrr_follows_weights_without_cap() {
        let e = EngineInner::new_for_test(Config::default());
        let a = clone_with("a", 1, 10);
        let b = clone_with("b", 3, 10);
        let c = clone_with("c", 0, 10);
        let candidates = vec![a.clone(), b.clone()];
        let mut counts = std::collections::HashMap::new();
        for _ in 0..40 {
            let (p, _) = e.pick_smooth_wrr(&candidates, Instant::now());
            *counts.entry(p.unwrap().cfg().id.clone()).or_insert(0) += 1;
        }
        assert_eq!(counts.get("a"), Some(&10));
        assert_eq!(counts.get("b"), Some(&30));
        let big = clone_with("big", 5000, 10);
        let (p, _) = e.pick_smooth_wrr(&[big.clone(), c], Instant::now());
        assert!(p.is_some());
        let mut big_wins = 0;
        for _ in 0..10 {
            let (p, _) = e.pick_smooth_wrr(&[big.clone(), clone_with("x", 1, 10)], Instant::now());
            if p.unwrap().cfg().id == "big" { big_wins += 1; }
        }
        assert_eq!(big_wins, 10);
    }

    #[test]
    fn classify_admits_degraded_when_healthy_pool_is_small() {
        let h = clone_with("h", 1, 10);
        let d = Arc::new(Clone::new_for_test(None, {
            let mut c = crate::config::CloneConfig { id: "d".into(), name: "d".into(), enabled: true, ..Default::default() }; c.apply_defaults(); c
        }));
        d.force_state_for_test(HealthState::Degraded, true);
        let p = classify_clones(&[h.clone()], &HashSet::new());
        assert_eq!(p.candidates.len(), 1);
        let p = classify_clones(&[h, d], &HashSet::new());
        assert_eq!(p.candidates.len(), 2);
    }

    #[test]
    fn classify_honours_exclude() {
        let a = clone_with("a", 1, 10);
        let b = clone_with("b", 1, 10);
        let mut ex = HashSet::new();
        ex.insert("a".into());
        let p = classify_clones(&[a, b], &ex);
        assert_eq!(p.candidates.len(), 1);
        assert_eq!(p.candidates[0].cfg().id, "b");
        assert_eq!(p.skipped.len(), 1);
    }

    #[test]
    fn weighted_least_conn_prefers_heavier_clone() {
        let e = EngineInner::new_for_test(Config::default());
        let a = clone_with("a", 1, 10);
        let b = clone_with("b", 4, 10);
        let tuning = tuning_for(BALANCER_BALANCED);
        let (p, _) = e.choose(STRATEGY_WEIGHTED_LEAST_CONN, tuning, &[a, b]);
        assert_eq!(p.unwrap().cfg().id, "b");
    }

    #[test]
    fn failover_falls_through_saturated_tier_and_p2c_is_deterministic_enough() {
        let a = clone_with("a", 1, 1);
        let b = clone_with("b", 1, 2);
        a.set_active_for_test(FAILOVER_TIER_SATURATION);
        let (p, _) = pick_failover(&[a.clone(), b.clone()]);
        assert_eq!(p.unwrap().cfg().id, "b");
        let e = EngineInner::new_for_test(Config::default());
        let tuning = tuning_for(BALANCER_BALANCED);
        let (p, _) = e.choose(STRATEGY_P2C, tuning, &[a, b]);
        assert!(p.is_some());
    }

    #[test]
    fn adaptive_profiles_weigh_failures_differently() {
        let stable = tuning_for(BALANCER_STABLE);
        let unstable = tuning_for(BALANCER_UNSTABLE);
        assert!(unstable.failure_penalty > stable.failure_penalty);
        assert!(unstable.fail_half_life_ms > stable.fail_half_life_ms);
    }

    #[test]
    fn failure_pressure_decays_and_stale_latency_drifts() {
        assert!((decay_factor_ms(60000, 60000.0) - 0.5).abs() < 1e-9);
        let now = Instant::now();
        let old = now - std::time::Duration::from_secs(500);
        let l = effective_latency(20, Some(old), now);
        assert!(l > 450.0 && l <= 500.0);
        let fresh = effective_latency(20, Some(now), now);
        assert_eq!(fresh, 20.0);
    }

    #[test]
    fn opening_channels_and_recovered_ramp() {
        let c = clone_with("a", 1, 10);
        c.set_active_for_test(1);
        c.set_opening_for_test(2);
        assert_eq!(c.active_load(), 3);
        c.set_active_for_test(0);
        c.set_opening_for_test(3);
        assert_eq!(c.active_load(), 3);
        let now = Instant::now();
        assert!((c.ramp_factor(now) - 1.0).abs() < 1e-9);
        c.set_recovered_at_for_test(Some(now - std::time::Duration::from_secs(15)));
        let f = c.share_factor(now);
        assert!(f > 0.6 && f < 0.7);
    }

    #[test]
    fn normalize_new_strategies_and_profiles() {
        assert_eq!(normalize_strategy("wlc"), STRATEGY_WEIGHTED_LEAST_CONN);
        assert_eq!(normalize_strategy("p2c"), STRATEGY_P2C);
        assert_eq!(normalize_balancer_profile("stable_network"), BALANCER_STABLE);
        assert_eq!(normalize_balancer_profile("nope"), BALANCER_BALANCED);
    }
}
