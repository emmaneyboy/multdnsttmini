package core

import (
	"context"
	"fmt"
	"math"
	"sort"
	"strings"
	"time"

	dnsttclient "github.com/emmaneyboy/multdnstt/core/dnsttclient"
)

// Capacity learning and scoring constants for the smart resolver pool.
const (
	smartInitialCapacityQPS = 12.0
	smartMinCapacityQPS     = 2.0
	smartMaxCapacityQPS     = 600.0
	smartCapacityBurstSec   = 2.0
	smartPressureHalfLife   = 15 * time.Second
	smartOutcomeAlpha       = 0.15
	smartRTTAlpha           = 0.2
	smartMaxBackoff         = 30 * time.Second
	// One lost packet or SERVFAIL is normal on a DNS tunnel. A resolver is
	// only benched after this much recent pressure AND a poor success rate.
	smartPressureThreshold = 3.0
	smartFailingSuccess    = 0.6
	smartPreferredBias      = 1.5
)

type smartResolverState struct {
	initialized bool

	// Learned capacity and recent dispatch rate.
	capacityQPS     float64
	peakCapacityQPS float64
	recentQPS       float64
	tokens          float64
	lastRefill      time.Time
	bucketSecond    int64
	bucketCount     int
	lastCapAdjust   time.Time
	lastCapCut      time.Time

	// Quality estimators.
	ewmaSuccess     float64
	ewmaRTTMs       float64
	hasRTT          bool
	timeoutsRecent  float64
	rateLimitRecent float64
	lastDecay       time.Time

	// Totals and liveness.
	queries           int64
	smartSuccess      int64
	smartFailures     int64
	rateLimitTotal    int64
	timeoutTotal      int64
	probeFailures     int
	inflight          int
	lastSelected      time.Time
	lastRateLimit     time.Time
	backoffUntil      time.Time
	backoffStep       int
	recoverySuccesses int
	cooldownReason    string
	lastLog           time.Time

	// Smooth weighted round-robin credit.
	credit float64
}

type smartPlanRequest struct {
	CloneID  string
	Assigned []ResolverConfig
	Excluded map[string]bool
	MaxTargets int
	IsHedge bool
	// Opened limits planning to the resolvers the tunnel has sockets for.
	Opened map[string]bool
}

// smartQueryPolicy adapts one tunnel (and its clone scope) to the shared smart
// resolver pool. It is created when a smart-pool session is dialled.
type smartQueryPolicy struct {
	engine   *Engine
	ctx      context.Context
	cloneID  string
	assigned []ResolverConfig
	opened   map[string]bool
}

func (q *smartQueryPolicy) PlanQuery(query []byte, attempt int) []dnsttclient.ResolverTarget {
	if q == nil {
		return nil
	}
	return q.PlanQueryContext(q.ctx, query, attempt)
}

func (q *smartQueryPolicy) PlanQueryContext(ctx context.Context, query []byte, attempt int) []dnsttclient.ResolverTarget {
	if q == nil || q.engine == nil || q.engine.resolvers == nil {
		return nil
	}
	if ctx == nil {
		ctx = q.ctx
	}
	picked := q.engine.resolvers.smartPlanContext(ctx, smartPlanRequest{
		CloneID: q.cloneID, Assigned: q.assigned, MaxTargets: 1, Opened: q.opened,
	})
	if len(picked) == 0 {
		return nil
	}
	out := make([]dnsttclient.ResolverTarget, 0, len(picked))
	for _, r := range picked {
		out = append(out, dnsttclient.ResolverTarget{
			Key: resolverKey(r), Type: r.Type, Address: r.Address, CloneID: q.cloneID,
		})
	}
	return out
}

func (q *smartQueryPolicy) HedgeAfter(primary dnsttclient.ResolverTarget) time.Duration {
	if q == nil || q.engine == nil || q.engine.resolvers == nil {
		return 0
	}
	return q.engine.resolvers.smartHedgeDelay(primary.Key)
}

func (q *smartQueryPolicy) PlanHedge(query []byte, used []dnsttclient.ResolverTarget) []dnsttclient.ResolverTarget {
	if q == nil || q.engine == nil || q.engine.resolvers == nil {
		return nil
	}
	excluded := make(map[string]bool, len(used))
	for _, target := range used {
		excluded[target.Key] = true
	}
	picked := q.engine.resolvers.smartPlanContext(q.ctx, smartPlanRequest{
		CloneID: q.cloneID, Assigned: q.assigned, Excluded: excluded, MaxTargets: 1, IsHedge: true, Opened: q.opened,
	})
	out := make([]dnsttclient.ResolverTarget, 0, len(picked))
	for _, r := range picked {
		out = append(out, dnsttclient.ResolverTarget{
			Key: resolverKey(r), Type: r.Type, Address: r.Address, CloneID: q.cloneID,
		})
	}
	return out
}

func (q *smartQueryPolicy) ReportQuery(target dnsttclient.ResolverTarget, rtt time.Duration, outcome dnsttclient.QueryOutcome) {
	if q == nil || q.engine == nil || q.engine.resolvers == nil {
		return
	}
	q.engine.resolvers.smartReportForClone(target.Key, target.CloneID, rtt, outcome)
}

func (p *resolverPool) smartHedgeDelay(primaryKey string) time.Duration {
	p.mu.Lock()
	defer p.mu.Unlock()
	if p.smartCfg.QueryDuplication <= 1 {
		return 0
	}
	delay := 250 * time.Millisecond
	if st := p.stats[primaryKey]; st != nil && st.smart.hasRTT {
		delay = time.Duration(st.smart.ewmaRTTMs * 1.5 * float64(time.Millisecond))
	}
	if delay < 150*time.Millisecond {
		return 150 * time.Millisecond
	}
	if delay > 800*time.Millisecond {
		return 800 * time.Millisecond
	}
	return delay
}

func (p *resolverPool) smartEnabledLocked() bool {
	// Smart Pool Only: the pool is the only resolver path in this build.
	return true
}

// effectiveMaxConcurrentLocked returns the per-resolver in-flight cap.
// In shared mode it scales lightly with the number of healthy clones.
func (p *resolverPool) effectiveMaxConcurrentLocked() int {
	base := p.smartCfg.MaxConcurrent
	if base <= 0 {
		base = 12
	}
	if p.smartCfg.Mode != SmartModeShared {
		return base
	}

	healthy := 0
	if p.eng != nil {
		// Prefer a real helper if it exists. Otherwise use a safe fallback.
		if counter, ok := interface{}(p.eng).(interface{ healthyCloneCount() int }); ok {
			healthy = counter.healthyCloneCount()
		} else {
			healthy = 4 // conservative fallback
		}
	}
	if healthy < 2 {
		return base
	}
	scaled := base + healthy/2
	if scaled > 24 {
		scaled = 24
	}
	return scaled
}

func (p *resolverPool) recoverySuccessesLocked() int {
	n := p.smartCfg.RecoverySuccesses
	if n <= 0 {
		n = 2
	}
	if p.smartCfg.Mode == SmartModeShared && n > 1 {
		n--
	}
	return n
}

func (p *resolverPool) recoveryCooldownLocked() time.Duration {
	sec := p.smartCfg.RecoveryCooldownSec
	if sec <= 0 {
		sec = 15
	}
	if p.smartCfg.Mode == SmartModeShared {
		sec = int(float64(sec) * 0.75)
		if sec < 8 {
			sec = 8
		}
	}
	return time.Duration(sec) * time.Second
}

func (p *resolverPool) probeIntervalLocked() time.Duration {
	sec := p.smartCfg.ProbeIntervalSec
	if sec <= 0 {
		sec = 20
	}
	return time.Duration(sec) * time.Second
}

func (p *resolverPool) degradedProbeIntervalLocked() time.Duration {
	sec := p.smartCfg.DegradedProbeIntervalSec
	if sec <= 0 {
		sec = 5
	}
	return time.Duration(sec) * time.Second
}

func (p *resolverPool) initialCapacityLocked() float64 {
	v := p.smartCfg.InitialCapacityQPS
	if v <= 0 {
		v = smartInitialCapacityQPS
	}
	return v
}

func (p *resolverPool) minCapacityLocked() float64 {
	v := p.smartCfg.MinCapacityQPS
	if v <= 0 {
		v = smartMinCapacityQPS
	}
	return v
}

func (p *resolverPool) maxCapacityLocked() float64 {
	v := p.smartCfg.MaxCapacityQPS
	if v <= 0 {
		v = smartMaxCapacityQPS
	}
	if v < p.minCapacityLocked() {
		v = p.minCapacityLocked()
	}
	return v
}

func (p *resolverPool) ensureSmartLocked(st *resolverStats, now time.Time) {
	if st == nil {
		return
	}
	sm := &st.smart
	if sm.initialized {
		return
	}
	sm.initialized = true
	initialCap := p.initialCapacityLocked()
	sm.capacityQPS = initialCap
	sm.peakCapacityQPS = initialCap
	sm.ewmaSuccess = 1.0
	sm.tokens = initialCap * smartCapacityBurstSec
	sm.lastRefill = now
	sm.lastDecay = now
	sm.bucketSecond = now.Unix()
}

func (p *resolverPool) decaySmartLocked(st *resolverStats, now time.Time) {
	sm := &st.smart
	if sm.lastDecay.IsZero() {
		sm.lastDecay = now
		return
	}
	if dt := now.Sub(sm.lastDecay); dt > 0 {
		factor := decayFactor(dt, smartPressureHalfLife)
		sm.timeoutsRecent *= factor
		sm.rateLimitRecent *= factor
		if sm.timeoutsRecent < 0.001 {
			sm.timeoutsRecent = 0
		}
		if sm.rateLimitRecent < 0.001 {
			sm.rateLimitRecent = 0
		}
		sm.lastDecay = now
	}
}

// smartTickLocked refreshes refill tokens, rotates the recent-rate bucket and
// applies additive-increase capacity learning at most once per second.
func (p *resolverPool) smartTickLocked(st *resolverStats, now time.Time) {
	p.ensureSmartLocked(st, now)
	sm := &st.smart
	// Keep learned capacity inside the current live capacity bounds after a
	// settings change or normalization.
	minCap := p.minCapacityLocked()
	maxCap := p.maxCapacityLocked()
	if sm.capacityQPS < minCap {
		sm.capacityQPS = minCap
	}
	if sm.capacityQPS > maxCap {
		sm.capacityQPS = maxCap
	}
	if sm.peakCapacityQPS < sm.capacityQPS {
		sm.peakCapacityQPS = sm.capacityQPS
	}
	p.decaySmartLocked(st, now)

	if !sm.lastRefill.IsZero() {
		dt := now.Sub(sm.lastRefill).Seconds()
		if dt > 0 {
			sm.tokens += sm.capacityQPS * dt
			burst := math.Max(4, sm.capacityQPS*smartCapacityBurstSec)
			if sm.tokens > burst {
				sm.tokens = burst
			}
		}
	}
	sm.lastRefill = now

	sec := now.Unix()
	if sm.bucketSecond == 0 {
		sm.bucketSecond = sec
		sm.bucketCount = 0
	}
	if sec > sm.bucketSecond {
		elapsed := float64(sec - sm.bucketSecond)
		if elapsed > 5 {
			elapsed = 5
		}
		observed := float64(sm.bucketCount) / elapsed
		if sm.bucketCount > 0 || sm.recentQPS > 0 {
			sm.recentQPS = sm.recentQPS*0.5 + observed*0.5
			if sm.recentQPS < 0.01 {
				sm.recentQPS = 0
			}
		}
		sm.bucketCount = 0
		sm.bucketSecond = sec
	}

	if !sm.lastCapAdjust.IsZero() && now.Sub(sm.lastCapAdjust) < time.Second {
		return
	}
	sm.lastCapAdjust = now
	inBackoff := !sm.backoffUntil.IsZero() && now.Before(sm.backoffUntil)
	if inBackoff || sm.rateLimitRecent >= 0.2 || sm.timeoutsRecent >= 0.5 {
		return
	}
	if sm.ewmaSuccess < 0.9 {
		return
	}
	if sm.recentQPS > sm.capacityQPS*0.8 && sm.recentQPS > 0 {
		// Additive increase: probe a little above the observed sustainable rate.
		sm.capacityQPS = math.Min(p.maxCapacityLocked(), sm.capacityQPS*1.12+0.25)
		if sm.capacityQPS > sm.peakCapacityQPS {
			sm.peakCapacityQPS = sm.capacityQPS
		}
	} else if sm.capacityQPS < p.initialCapacityLocked() && sm.ewmaSuccess >= 0.97 && sm.smartSuccess >= 3 {
		sm.capacityQPS = math.Min(p.initialCapacityLocked(), sm.capacityQPS+0.5)
	}
}

func (p *resolverPool) smartStateLocked(st *resolverStats, now time.Time) string {
	if st == nil {
		return "unknown"
	}
	sm := &st.smart
	if !sm.initialized {
		return "unknown"
	}
	if !sm.backoffUntil.IsZero() && now.Before(sm.backoffUntil) {
		return "backoff"
	}
	if sm.backoffStep > 0 || sm.recoverySuccesses > 0 || sm.cooldownReason != "" {
		return "recovering"
	}
	if sm.queries == 0 && sm.probeFailures == 0 && !sm.hasRTT && st.successes+st.failures == 0 && st.probes == 0 {
		return "unknown"
	}
	if sm.ewmaSuccess < 0.78 || sm.timeoutsRecent >= 0.75 || sm.rateLimitRecent >= 0.4 ||
		st.consecutiveFailures >= 2 || st.softFailures >= 2 {
		return "degraded"
	}
	return "healthy"
}

func (p *resolverPool) smartScoreLocked(st *resolverStats, now time.Time) float64 {
	sm := &st.smart
	score := 100.0
	if !sm.initialized {
		return 70.0
	}
	score -= (1 - clampFloat(sm.ewmaSuccess, 0, 1)) * 45
	if sm.timeoutsRecent > 0 {
		score -= math.Min(sm.timeoutsRecent, 3) * 8
	}
	if sm.rateLimitRecent > 0 {
		score -= math.Min(sm.rateLimitRecent, 2) * 12
	}
	rtt := sm.ewmaRTTMs
	if !sm.hasRTT {
		rtt = 150
	}
	if rtt > 50 {
		score -= math.Min((rtt-50)/20, 20)
	}
	if sm.capacityQPS > 0 && sm.recentQPS > sm.capacityQPS*0.9 {
		util := (sm.recentQPS + float64(sm.inflight)) / sm.capacityQPS
		if util > 0.9 {
			score -= math.Min((util-0.9)*20, 10)
		}
	}
	if !sm.backoffUntil.IsZero() && now.Before(sm.backoffUntil) {
		score -= 60
	} else if sm.backoffStep > 0 || sm.recoverySuccesses > 0 {
		score -= 15
	}
	return clampFloat(score, 0, 100)
}

func clampFloat(v, min, max float64) float64 {
	if v < min {
		return min
	}
	if v > max {
		return max
	}
	return v
}

func (p *resolverPool) smartHealthFactorLocked(st *resolverStats, now time.Time) float64 {
	stateFactor := 1.0
	switch p.smartStateLocked(st, now) {
	case "healthy":
		stateFactor = 1.0
	case "recovering":
		stateFactor = 0.55
	case "degraded":
		stateFactor = 0.35
	case "unknown":
		stateFactor = 0.7
	default:
		stateFactor = 0.1
	}
	success := clampFloat(st.smart.ewmaSuccess, 0.1, 1)
	return stateFactor * success * success
}

func (p *resolverPool) smartLatencyFactorLocked(st *resolverStats) float64 {
	rtt := st.smart.ewmaRTTMs
	if !st.smart.hasRTT {
		rtt = 150
	}
	return clampFloat(120.0/(rtt+40.0), 0.35, 1.25)
}

func (p *resolverPool) smartEnterBackoffLocked(st *resolverStats, now time.Time, reason string, base time.Duration) {
	sm := &st.smart
	// Queries already in flight keep failing after a backoff starts. They
	// are the same incident and must not double the delay again.
	if now.Before(sm.backoffUntil) {
		return
	}
	if base <= 0 {
		base = 15 * time.Second
	}
	sm.backoffStep++
	step := sm.backoffStep
	if step > 5 {
		step = 5
	}
	d := base * time.Duration(1<<uint(step-1))
	if d > smartMaxBackoff {
		d = smartMaxBackoff
	}
	sm.backoffUntil = now.Add(d)
	sm.recoverySuccesses = 0
	sm.cooldownReason = reason
	sm.tokens = math.Min(sm.tokens, 0)
	if p.eng != nil && p.eng.logs != nil && now.Sub(sm.lastLog) >= 2*time.Second {
		sm.lastLog = now
		p.eng.logs.warnf("smart-pool", "resolver %s backing off for %s (%s) capacity=%.1fqps", st.cfg.Name, d.Round(time.Second), reason, sm.capacityQPS)
	}
}

// smartCutCapacityLocked applies a multiplicative decrease at most once per
// second, so a burst of failures from one window is counted as one event.
func (p *resolverPool) smartCutCapacityLocked(sm *smartResolverState, now time.Time, factor float64) {
	if !sm.lastCapCut.IsZero() && now.Sub(sm.lastCapCut) < time.Second {
		return
	}
	sm.lastCapCut = now
	sm.capacityQPS = math.Max(p.minCapacityLocked(), sm.capacityQPS*factor)
}

func (p *resolverPool) smartRateLimitLocked(st *resolverStats, now time.Time) {
	sm := &st.smart
	sm.rateLimitRecent = math.Min(4, sm.rateLimitRecent+1)
	sm.rateLimitTotal++
	sm.lastRateLimit = now
	sm.ewmaSuccess *= 0.85
	sm.tokens -= 1
	p.smartRateLimited++
	factor := 0.7
	if p.smartCfg.Mode == SmartModeShared {
		factor = 0.8
	}
	p.smartCutCapacityLocked(sm, now, factor)
	// Slightly under the threshold to allow for decay between replies.
	if sm.rateLimitRecent >= smartPressureThreshold-0.5 && sm.ewmaSuccess < smartFailingSuccess {
		p.smartEnterBackoffLocked(st, now, "rate_limited", p.recoveryCooldownLocked())
	}
}

func (p *resolverPool) smartRecoverLocked(st *resolverStats, now time.Time) {
	sm := &st.smart
	initialCap := p.initialCapacityLocked()
	minCap := p.minCapacityLocked()
	restored := math.Min(sm.peakCapacityQPS, math.Max(initialCap*0.5, sm.capacityQPS*1.5))
	restored = math.Max(restored, minCap)
	sm.capacityQPS = math.Max(sm.capacityQPS, restored)
	sm.backoffUntil = time.Time{}
	sm.backoffStep = 0
	sm.recoverySuccesses = 0
	sm.cooldownReason = ""
	sm.probeFailures = 0
	sm.tokens = math.Max(sm.tokens, math.Min(4, sm.capacityQPS))
	// A recovered resolver starts with a clean slate, otherwise old errors
	// keep it "degraded" and starved of the traffic that would clear them.
	sm.rateLimitRecent = 0
	sm.timeoutsRecent = 0
	sm.ewmaSuccess = math.Max(sm.ewmaSuccess, 0.9)
	if p.eng != nil && p.eng.logs != nil {
		p.eng.logs.infof("smart-pool", "resolver %s recovered; capacity restored to %.1f qps", st.cfg.Name, sm.capacityQPS)
	}
}

func (p *resolverPool) smartApplyOutcomeLocked(st *resolverStats, now time.Time, rtt time.Duration, outcome dnsttclient.QueryOutcome) {
	p.smartTickLocked(st, now)
	sm := &st.smart
	if outcome == dnsttclient.QueryShadowed {
		if sm.inflight > 0 {
			sm.inflight--
		}
		return
	}
	if outcome == dnsttclient.QueryRateLimitSignal {
		p.smartRateLimitLocked(st, now)
		return
	}
	if sm.inflight > 0 {
		sm.inflight--
	}
	switch outcome {
	case dnsttclient.QuerySuccess:
		sm.smartSuccess++
		if rtt > 0 {
			ms := clampFloat(float64(rtt.Microseconds())/1000.0, 1, 60000)
			if !sm.hasRTT {
				sm.ewmaRTTMs = ms
				sm.hasRTT = true
			} else {
				sm.ewmaRTTMs = sm.ewmaRTTMs*(1-smartRTTAlpha) + ms*smartRTTAlpha
			}
		}
		sm.ewmaSuccess = sm.ewmaSuccess*(1-smartOutcomeAlpha) + smartOutcomeAlpha
		sm.timeoutsRecent *= 0.85
		sm.probeFailures = 0
		if sm.backoffStep > 0 || !sm.backoffUntil.IsZero() || sm.cooldownReason != "" {
			// The base cooldown must elapse before successes count toward
			// full recovery; replies during an active backoff window still
			// refresh RTT/success estimates but do not restore the share.
			if !now.Before(sm.backoffUntil) {
				sm.recoverySuccesses++
				if sm.recoverySuccesses >= p.recoverySuccessesLocked() {
					p.smartRecoverLocked(st, now)
				}
			}
		}
	case dnsttclient.QueryRateLimited:
		sm.smartFailures++
		p.smartRateLimitLocked(st, now)
	case dnsttclient.QueryTimeout:
		sm.smartFailures++
		sm.timeoutTotal++
		sm.timeoutsRecent += 1
		sm.ewmaSuccess *= 0.9
		p.smartCutCapacityLocked(sm, now, 0.9)
		sm.tokens -= 0.5
		p.smartTimeouts++
		if sm.timeoutsRecent >= smartPressureThreshold && sm.ewmaSuccess < smartFailingSuccess {
			base := p.recoveryCooldownLocked() / 2
			if base < 2*time.Second {
				base = 2 * time.Second
			}
			p.smartEnterBackoffLocked(st, now, "silent_drops", base)
		}
	case dnsttclient.QueryError:
		sm.smartFailures++
		sm.timeoutsRecent += 0.5
		sm.ewmaSuccess *= 0.9
		sm.tokens = math.Min(sm.tokens, 0) - 1
		if sm.smartFailures >= 3 && sm.ewmaSuccess < 0.5 {
			base := p.recoveryCooldownLocked() / 2
			if base < 2*time.Second {
				base = 2 * time.Second
			}
			p.smartEnterBackoffLocked(st, now, "write_error", base)
		}
	}
}

func (p *resolverPool) smartReport(key string, rtt time.Duration, outcome dnsttclient.QueryOutcome) {
	p.smartReportForClone(key, "", rtt, outcome)
}

func (p *resolverPool) smartReportForClone(key, cloneID string, rtt time.Duration, outcome dnsttclient.QueryOutcome) {
	if p == nil || strings.TrimSpace(key) == "" {
		return
	}
	now := time.Now()
	p.mu.Lock()
	defer p.mu.Unlock()
	if cloneID != "" && outcome != dnsttclient.QueryRateLimitSignal {
		if p.smartCloneInflight[cloneID] > 0 {
			p.smartCloneInflight[cloneID]--
			if p.smartCloneInflight[cloneID] == 0 {
				delete(p.smartCloneInflight, cloneID)
			}
			p.notifySmartWaitersLocked()
		}
	}
	st := p.stats[key]
	if st == nil {
		return
	}
	p.smartApplyOutcomeLocked(st, now, rtt, outcome)
}

func (p *resolverPool) notifySmartWaitersLocked() {
	if p.smartChanged != nil {
		close(p.smartChanged)
	}
	p.smartChanged = make(chan struct{})
}

func (p *resolverPool) smartApplyProbe(key string, ok bool, rtt time.Duration) {
	if p == nil || strings.TrimSpace(key) == "" {
		return
	}
	now := time.Now()
	p.mu.Lock()
	defer p.mu.Unlock()
	st := p.stats[key]
	if st == nil {
		return
	}
	p.smartTickLocked(st, now)
	sm := &st.smart
	if ok {
		sm.probeFailures = 0
		if rtt > 0 {
			ms := clampFloat(float64(rtt.Microseconds())/1000.0, 1, 60000)
			if !sm.hasRTT {
				sm.ewmaRTTMs = ms
				sm.hasRTT = true
			} else {
				sm.ewmaRTTMs = sm.ewmaRTTMs*0.8 + ms*0.2
			}
		}
		sm.ewmaSuccess = sm.ewmaSuccess*0.85 + 0.15
		if sm.backoffStep > 0 || !sm.backoffUntil.IsZero() || sm.cooldownReason != "" {
			if !now.Before(sm.backoffUntil) {
				sm.recoverySuccesses++
				if sm.recoverySuccesses >= p.recoverySuccessesLocked() {
					p.smartRecoverLocked(st, now)
				}
			}
		}
		return
	}
	sm.probeFailures++
	sm.ewmaSuccess *= 0.9
	sm.timeoutsRecent += 0.25
	if !sm.backoffUntil.IsZero() && now.Before(sm.backoffUntil) {
		return
	}
	if sm.probeFailures >= 2 {
		base := p.recoveryCooldownLocked() / 2
		if base < 2*time.Second {
			base = 2 * time.Second
		}
		p.smartEnterBackoffLocked(st, now, "probe_failed", base)
	}
}

// smartTransportFor builds the multi-resolver transport inputs for a clone.
// Smart Pool Only: every tunnel is built with pool targets and a QueryPolicy;
// nil is returned only when the clone has no pool candidates at all and the
// caller must fail the dial instead of opening a legacy single-resolver socket.
func (p *resolverPool) smartTransportFor(c *clone) ([]dnsttclient.ResolverTarget, dnsttclient.QueryPolicy) {
	if p == nil || c == nil {
		return nil, nil
	}
	candidates := p.smartCandidatesFor(c)
	if len(candidates) == 0 {
		return nil, nil
	}
	if len(candidates) > dnsttclient.MaxPoolTargets {
		candidates = candidates[:dnsttclient.MaxPoolTargets]
	}
	opened := make(map[string]bool, len(candidates))
	targets := make([]dnsttclient.ResolverTarget, 0, len(candidates))
	for _, r := range candidates {
		opened[resolverKey(r)] = true
		targets = append(targets, dnsttclient.ResolverTarget{
			Key:     resolverKey(r),
			Type:    r.Type,
			Address: r.Address,
		})
	}
	policy := &smartQueryPolicy{
		engine:   p.eng,
		ctx:      c.ctx,
		cloneID:  c.cfg.ID,
		assigned: append([]ResolverConfig(nil), c.cfg.Resolvers...),
		opened:   opened,
	}
	return targets, policy
}

// smartCandidatesFor returns every resolver a tunnel in the current mode may
// use, so its pool transport can pre-open protected sockets for them.
func (p *resolverPool) smartCandidatesFor(c *clone) []ResolverConfig {
	if p == nil || c == nil {
		return nil
	}
	p.mu.Lock()
	defer p.mu.Unlock()
	if p.smartCfg.Mode == SmartModeShared {
		out := p.globalResolversLocked()
		if len(out) > 0 {
			return out
		}
		return p.allResolverConfigsLocked()
	}
	return append([]ResolverConfig(nil), c.cfg.Resolvers...)
}

func (p *resolverPool) globalResolversLocked() []ResolverConfig {
	out := make([]ResolverConfig, 0, len(p.order))
	for _, key := range p.order {
		st := p.stats[key]
		if st != nil && st.global {
			out = append(out, st.cfg)
		}
	}
	return out
}

func (p *resolverPool) allResolverConfigsLocked() []ResolverConfig {
	out := make([]ResolverConfig, 0, len(p.order))
	for _, key := range p.order {
		if st := p.stats[key]; st != nil {
			out = append(out, st.cfg)
		}
	}
	return out
}

func (p *resolverPool) smartCandidateStatsLocked(req smartPlanRequest) []*resolverStats {
	all := p.smartModeStatsLocked(req)
	if req.Opened == nil {
		return all
	}
	out := all[:0]
	for _, st := range all {
		if req.Opened[resolverKey(st.cfg)] {
			out = append(out, st)
		}
	}
	return out
}

func (p *resolverPool) smartModeStatsLocked(req smartPlanRequest) []*resolverStats {
	if p.smartCfg.Mode == SmartModeShared {
		out := make([]*resolverStats, 0, len(p.order))
		for _, key := range p.order {
			if st := p.stats[key]; st != nil && st.global {
				out = append(out, st)
			}
		}
		if len(out) > 0 {
			return out
		}
		for _, key := range p.order {
			if st := p.stats[key]; st != nil {
				out = append(out, st)
			}
		}
		return out
	}
	seen := make(map[string]bool, len(req.Assigned))
	out := make([]*resolverStats, 0, len(req.Assigned))
	for _, r := range req.Assigned {
		key := resolverKey(r)
		if seen[key] {
			continue
		}
		seen[key] = true
		if st := p.stats[key]; st != nil {
			out = append(out, st)
		}
	}
	return out
}

// smartRankCandidatesLocked enforces the per-resolver in-flight cap
// (maxConcurrent queries per resolver). Saturated resolvers are skipped while
// any candidate still has room; if every resolver is saturated, all candidates
// remain available so the strategy can pick the least-loaded/least-bad one and
// the tunnel never stalls. The profile's preferred resolver is only a soft
// scoring bias elsewhere — it is never force-injected into the candidate set.
func (p *resolverPool) smartRankCandidatesLocked(cands []*resolverStats, maxConcurrent int, now time.Time) []*resolverStats {
	if maxConcurrent <= 0 {
		maxConcurrent = 8
	}
	available := make([]*resolverStats, 0, len(cands))
	for _, st := range cands {
		if st.smart.inflight < maxConcurrent {
			available = append(available, st)
		}
	}
	if len(available) == 0 {
		return append([]*resolverStats(nil), cands...)
	}
	sort.SliceStable(available, func(i, j int) bool {
		si := p.smartStateLocked(available[i], now)
		sj := p.smartStateLocked(available[j], now)
		pi := smartStateRank(si)
		pj := smartStateRank(sj)
		if pi != pj {
			return pi > pj
		}
		ri := available[i].smart.ewmaRTTMs
		if !available[i].smart.hasRTT {
			ri = 150
		}
		rj := available[j].smart.ewmaRTTMs
		if !available[j].smart.hasRTT {
			rj = 150
		}
		return ri < rj
	})
	return available
}

func smartStateRank(state string) int {
	switch state {
	case "healthy":
		return 4
	case "recovering":
		return 3
	case "unknown":
		return 2
	case "degraded":
		return 1
	default:
		return 0
	}
}

func (p *resolverPool) smartEligibleLocked(cands []*resolverStats, now time.Time) []*resolverStats {
	out := make([]*resolverStats, 0, len(cands))
	for _, st := range cands {
		state := p.smartStateLocked(st, now)
		// Backed-off and not-yet-fully-recovered resolvers are excluded from
		// normal selection; background recovery probes restore them.
		if state != "backoff" && state != "recovering" {
			out = append(out, st)
		}
	}
	if len(out) > 0 {
		return out
	}
	// Everything is cooling down/recovering: still serve from the least-bad
	// resolver rather than black-holing the tunnel.
	return append([]*resolverStats(nil), cands...)
}

func (p *resolverPool) smartWeightLocked(st *resolverStats, preferredKey string, now time.Time, includeLatency bool) float64 {
	sm := &st.smart
	cap := sm.capacityQPS
	if minCap := p.minCapacityLocked(); cap < minCap {
		cap = minCap
	}
	w := cap * p.smartHealthFactorLocked(st, now)
	if includeLatency {
		w *= p.smartLatencyFactorLocked(st)
	}
	if preferredKey != "" && resolverKey(st.cfg) == preferredKey {
		w *= smartPreferredBias
	}
	if w < 0.001 {
		w = 0.001
	}
	return w
}

func (p *resolverPool) smartPickFirstLocked(cands []*resolverStats, strategy, preferredKey string, now time.Time) *resolverStats {
	if len(cands) == 0 {
		return nil
	}
	switch strategy {
	case SmartStrategyRoundRobin:
		total := float64(len(cands))
		var best *resolverStats
		bestCredit := math.Inf(-1)
		for _, st := range cands {
			st.smart.credit += 1.0
			if st.smart.credit > bestCredit {
				bestCredit = st.smart.credit
				best = st
			}
		}
		if best != nil {
			best.smart.credit -= total
		}
		return best
	case SmartStrategyLowestLatency:
		var best *resolverStats
		bestScore := math.Inf(1)
		for _, st := range cands {
			sm := &st.smart
			rtt := sm.ewmaRTTMs
			if !sm.hasRTT {
				rtt = 250
			}
			score := rtt + float64(sm.inflight)*25 + sm.timeoutsRecent*80 + sm.rateLimitRecent*150
			switch p.smartStateLocked(st, now) {
			case "degraded":
				score += 150
			case "recovering":
				score += 80
			case "backoff":
				score += 5000
			}
			if preferredKey != "" && resolverKey(st.cfg) == preferredKey {
				score *= 0.9
			}
			if score < bestScore {
				bestScore = score
				best = st
			}
		}
		return best
	case SmartStrategyWeighted:
		total := 0.0
		var best *resolverStats
		bestCredit := math.Inf(-1)
		for _, st := range cands {
			w := p.smartWeightLocked(st, preferredKey, now, false)
			st.smart.credit += w
			total += w
			if st.smart.credit > bestCredit {
				bestCredit = st.smart.credit
				best = st
			}
		}
		if best != nil {
			best.smart.credit -= total
		}
		return best
	default: // auto: capacity-aware with soft quota enforcement
		withQuota := make([]*resolverStats, 0, len(cands))
		for _, st := range cands {
			if st.smart.tokens >= 0 {
				withQuota = append(withQuota, st)
			}
		}
		poolSet := withQuota
		if len(poolSet) == 0 {
			// Everyone is over their learned soft capacity: pick the resolver
			// that is least overdrawn relative to its capacity.
			var best *resolverStats
			bestScore := math.Inf(-1)
			for _, st := range cands {
				cap := math.Max(st.smart.capacityQPS, p.minCapacityLocked())
				score := st.smart.tokens/cap - float64(st.smart.inflight)*0.1
				if p.smartStateLocked(st, now) == "healthy" {
					score += 0.05
				}
				if preferredKey != "" && resolverKey(st.cfg) == preferredKey {
					score += 0.02
				}
				if score > bestScore {
					bestScore = score
					best = st
				}
			}
			return best
		}
		total := 0.0
		var best *resolverStats
		bestCredit := math.Inf(-1)
		for _, st := range poolSet {
			w := p.smartWeightLocked(st, preferredKey, now, true)
			st.smart.credit += w
			total += w
			if st.smart.credit > bestCredit {
				bestCredit = st.smart.credit
				best = st
			}
		}
		if best != nil {
			best.smart.credit -= total
		}
		return best
	}
}

// smartNextDistinctLocked picks the highest-scoring candidate that is not
// already selected for this query. Duplicate targets use score rather than the
// primary strategy so the copy goes to a genuinely healthy backup resolver.
func (p *resolverPool) smartNextDistinctLocked(cands []*resolverStats, chosen []*resolverStats, now time.Time) *resolverStats {
	if len(cands) <= len(chosen) {
		return nil
	}
	isChosen := make(map[*resolverStats]bool, len(chosen))
	for _, st := range chosen {
		isChosen[st] = true
	}
	rest := make([]*resolverStats, 0, len(cands)-len(chosen))
	preferred := make([]*resolverStats, 0, len(cands)-len(chosen))
	for _, st := range cands {
		if isChosen[st] {
			continue
		}
		rest = append(rest, st)
		switch p.smartStateLocked(st, now) {
		case "healthy", "unknown":
			preferred = append(preferred, st)
		}
	}
	if len(preferred) > 0 {
		rest = preferred
	}
	sort.SliceStable(rest, func(i, j int) bool {
		si := p.smartScoreLocked(rest[i], now)
		sj := p.smartScoreLocked(rest[j], now)
		if si != sj {
			return si > sj
		}
		ri := rest[i].smart.ewmaRTTMs
		if !rest[i].smart.hasRTT {
			ri = 150
		}
		rj := rest[j].smart.ewmaRTTMs
		if !rest[j].smart.hasRTT {
			rj = 150
		}
		return ri < rj
	})
	return rest[0]
}

func (p *resolverPool) smartAllBackoffLocked(cands []*resolverStats, now time.Time) bool {
	if len(cands) == 0 {
		return false
	}
	for _, st := range cands {
		state := p.smartStateLocked(st, now)
		if state != "backoff" && state != "recovering" {
			return false
		}
	}
	return true
}

// smartLeastBadLocked chooses the highest-scoring backed-off resolver when the
// whole pool is cooling down, so the tunnel keeps working without stalling.
func (p *resolverPool) smartLeastBadLocked(cands []*resolverStats, now time.Time) *resolverStats {
	var best *resolverStats
	bestScore := math.Inf(-1)
	var bestUntil time.Time
	for _, st := range cands {
		score := p.smartScoreLocked(st, now)
		if best == nil || score > bestScore || (score == bestScore && st.smart.backoffUntil.Before(bestUntil)) {
			best = st
			bestScore = score
			bestUntil = st.smart.backoffUntil
		}
	}
	return best
}

// smartPlan chooses resolver(s) for one DNS query. Shared-mode callers wait
// for weighted in-flight shares, while borrowing capacity not used by peers.
func (p *resolverPool) smartPlan(req smartPlanRequest) []ResolverConfig {
	return p.smartPlanContext(context.Background(), req)
}

func (p *resolverPool) smartPlanContext(ctx context.Context, req smartPlanRequest) []ResolverConfig {
	if p == nil {
		return nil
	}
	if ctx == nil {
		ctx = context.Background()
	}
	p.mu.Lock()
	if p.smartCfg.Mode != SmartModeShared || req.CloneID == "" {
		out := p.smartPlanLocked(req)
		p.mu.Unlock()
		return out
	}
	if p.smartCloneWaiters == nil {
		p.smartCloneWaiters = make(map[string]int)
	}
	p.smartCloneWaiters[req.CloneID]++
	p.notifySmartWaitersLocked()
	defer func() {
		p.mu.Lock()
		p.smartCloneWaiters[req.CloneID]--
		if p.smartCloneWaiters[req.CloneID] <= 0 {
			delete(p.smartCloneWaiters, req.CloneID)
		}
		p.notifySmartWaitersLocked()
		p.mu.Unlock()
	}()
	for {
		if ctx.Err() != nil {
			p.mu.Unlock()
			return nil
		}
		share, capacity := p.smartCloneShareLocked(req.CloneID, req)
		if capacity == 0 {
			out := p.smartPlanLocked(req)
			p.mu.Unlock()
			return out
		}
		inflight := p.smartCloneInflight[req.CloneID]
		poolInflight := p.smartCloneInflightTotalLocked()
		if inflight < share && poolInflight < capacity {
			available := share - inflight
			if poolAvailable := capacity - poolInflight; available > poolAvailable {
				available = poolAvailable
			}
			if req.MaxTargets <= 0 || req.MaxTargets > available {
				req.MaxTargets = available
			}
			out := p.smartPlanLocked(req)
			p.mu.Unlock()
			return out
		}
		changed := p.smartChanged
		p.mu.Unlock()
		select {
		case <-ctx.Done():
			return nil
		case <-changed:
		}
		p.mu.Lock()
	}
}

func (p *resolverPool) smartCloneInflightTotalLocked() int {
	total := 0
	for _, inflight := range p.smartCloneInflight {
		total += inflight
	}
	return total
}

func (p *resolverPool) smartCloneShareLocked(cloneID string, req smartPlanRequest) (share, capacity int) {
	poolReq := req
	poolReq.Excluded = nil
	candidateCount := len(p.smartCandidateStatsLocked(poolReq))
	if candidateCount == 0 {
		return 0, 0
	}
	capacity = candidateCount * p.effectiveMaxConcurrentLocked()
	if capacity < 1 {
		capacity = 1
	}
	activeWeight := 0
	for id := range p.smartCloneInflight {
		if p.smartCloneInflight[id] > 0 || p.smartCloneWaiters[id] > 0 {
			activeWeight += p.smartCloneWeightLocked(id)
		}
	}
	for id, waiters := range p.smartCloneWaiters {
		if waiters > 0 {
			if _, tracked := p.smartCloneInflight[id]; tracked {
				continue
			}
			activeWeight += p.smartCloneWeightLocked(id)
		}
	}
	if activeWeight == 0 {
		activeWeight = p.smartCloneWeightLocked(cloneID)
	}
	share = int(math.Ceil(float64(capacity) * float64(p.smartCloneWeightLocked(cloneID)) / float64(activeWeight)))
	if share < 1 {
		share = 1
	}
	return share, capacity
}

func (p *resolverPool) smartCloneWeightLocked(cloneID string) int {
	if weight := p.smartCloneWeights[cloneID]; weight > 0 {
		return weight
	}
	return 1
}

func (p *resolverPool) smartPlanLocked(req smartPlanRequest) []ResolverConfig {
	now := time.Now()
	cands := p.smartCandidateStatsLocked(req)
	if len(req.Excluded) > 0 {
		filtered := cands[:0]
		for _, st := range cands {
			if !req.Excluded[resolverKey(st.cfg)] {
				filtered = append(filtered, st)
			}
		}
		cands = filtered
	}
	if len(cands) == 0 {
		return nil
	}
	for _, st := range cands {
		p.smartTickLocked(st, now)
	}
	preferredKey := ""
	if p.smartCfg.Mode == SmartModePerClone && len(req.Assigned) > 0 {
		// Profile preference is a soft scoring bias only, never sticky.
		preferredKey = resolverKey(req.Assigned[0])
	}
	// Drop benched resolvers first so healthy spares can take their slots.
	cands = p.smartEligibleLocked(cands, now)
	allBackoff := p.smartAllBackoffLocked(cands, now)
	cands = p.smartRankCandidatesLocked(cands, p.effectiveMaxConcurrentLocked(), now)
	if len(cands) == 0 {
		return nil
	}
	strategy := p.smartCfg.Strategy
	if strategy == "" {
		strategy = SmartStrategyAuto
	}

	targetLimit := req.MaxTargets
	if targetLimit <= 0 {
		targetLimit = 3
	}
	chosen := make([]*resolverStats, 0, targetLimit)
	var primary *resolverStats
	if allBackoff {
		primary = p.smartLeastBadLocked(cands, now)
	} else {
		primary = p.smartPickFirstLocked(cands, strategy, preferredKey, now)
	}
	if primary == nil {
		return nil
	}
	chosen = append(chosen, primary)
	dup := p.smartCfg.QueryDuplication
	if dup < 1 {
		dup = 1
	}
	if dup > 3 {
		dup = 3
	}
	if req.MaxTargets > 0 && dup > req.MaxTargets {
		dup = req.MaxTargets
	}
	for len(chosen) < dup {
		next := p.smartNextDistinctLocked(cands, chosen, now)
		if next == nil {
			break
		}
		chosen = append(chosen, next)
	}

	out := make([]ResolverConfig, 0, len(chosen))
	for _, st := range chosen {
		sm := &st.smart
		sm.inflight++
		sm.queries++
		sm.tokens -= 1
		sm.bucketCount++
		sm.lastSelected = now
		p.smartQueries++
		if req.CloneID != "" {
			if p.smartCloneInflight == nil {
				p.smartCloneInflight = make(map[string]int)
			}
			p.smartCloneInflight[req.CloneID]++
		}
		out = append(out, st.cfg)
	}
	if req.CloneID != "" {
		if p.smartCloneQueries == nil {
			p.smartCloneQueries = map[string]int64{}
		}
		p.smartCloneQueries[req.CloneID]++
	}
	if req.IsHedge || len(chosen) > 1 {
		p.smartDuplicated++
	}
	// Formatting the decision string is only needed for telemetry and logs;
	// throttle it so the per-query hot path does not allocate on every query.
	if p.smartLastDecision == "" || now.Sub(p.smartLastDecisionAt) >= time.Second {
		names := make([]string, 0, len(chosen))
		for _, st := range chosen {
			names = append(names, st.cfg.Name)
		}
		p.smartLastDecision = fmt.Sprintf("%s picked %s", strategy, strings.Join(names, " + "))
		p.smartLastDecisionAt = now
		if p.eng != nil && p.eng.logs != nil && now.Sub(p.smartLastLog) >= 5*time.Second {
			p.smartLastLog = now
			p.eng.logs.debugf("smart-pool", "mode=%s %s", p.smartCfg.Mode, p.smartLastDecision)
		}
	}
	return out
}

func (p *resolverPool) smartSnapshot() SmartPoolSnapshot {
	if p == nil {
		return SmartPoolSnapshot{Enabled: true, Mode: SmartModePerClone, Strategy: SmartStrategyAuto, Backend: "idle"}
	}
	now := time.Now()
	p.mu.Lock()
	defer p.mu.Unlock()
	cfg := p.smartCfg
	snap := SmartPoolSnapshot{
		Enabled:             true,
		Mode:                cfg.Mode,
		Strategy:            cfg.Strategy,
		MaxConcurrent:       cfg.MaxConcurrent,
		QueryDuplication:    cfg.QueryDuplication,
		ProbeIntervalSec:    cfg.ProbeIntervalSec,
		DegradedProbeSec:    cfg.DegradedProbeIntervalSec,
		RecoveryCooldownSec: cfg.RecoveryCooldownSec,
		Queries:             p.smartQueries,
		Duplicated:          p.smartDuplicated,
		RateLimited:         p.smartRateLimited,
		Timeouts:            p.smartTimeouts,
		LastDecision:        p.smartLastDecision,
		SharedSource:        p.sharedSource,
	}
	if !p.smartLastDecisionAt.IsZero() {
		snap.LastDecisionMs = p.smartLastDecisionAt.UnixMilli()
	}
	candidates := make([]*resolverStats, 0, len(p.order))
	if cfg.Mode == SmartModeShared {
		for _, key := range p.order {
			if st := p.stats[key]; st != nil && st.global {
				candidates = append(candidates, st)
			}
		}
		if len(candidates) == 0 {
			for _, key := range p.order {
				if st := p.stats[key]; st != nil {
					candidates = append(candidates, st)
				}
			}
		}
	} else {
		for _, key := range p.order {
			if st := p.stats[key]; st != nil {
				candidates = append(candidates, st)
			}
		}
	}
	snap.SharedCandidates = 0
	snap.Eligible = 0

	if p.smartCfg.Mode == SmartModeShared {
		for _, st := range candidates {
			if st != nil && st.global {
				snap.SharedCandidates++
			}
		}
	}

	snap.Total = len(candidates)
	snap.PoolMaxConcurrent = len(candidates) * p.effectiveMaxConcurrentLocked()
	var best, worst *resolverStats
	bestScore := math.Inf(-1)
	worstScore := math.Inf(1)
	for _, st := range candidates {
		p.smartTickLocked(st, now)
		snap.Inflight += st.smart.inflight
		state := p.smartStateLocked(st, now)
		switch state {
		case "healthy":
			snap.Healthy++
			snap.Active++
		case "degraded", "recovering":
			snap.Degraded++
			snap.Active++
		case "backoff":
			snap.Backoff++
		case "unknown":
			snap.Active++
		}
		score := p.smartScoreLocked(st, now)
		if best == nil || score > bestScore {
			best, bestScore = st, score
		}
		if worst == nil || score < worstScore {
			worst, worstScore = st, score
		}
	}
	eligible := p.smartEligibleLocked(candidates, now)
	eligible = p.smartRankCandidatesLocked(eligible, p.effectiveMaxConcurrentLocked(), now)
	snap.Eligible = len(eligible)
	if best != nil {
		snap.BestResolver = best.cfg.Name
		if snap.BestResolver == "" {
			snap.BestResolver = best.cfg.Address
		}
		snap.BestScore = bestScore
	}
	if worst != nil {
		snap.WorstResolver = worst.cfg.Name
		if snap.WorstResolver == "" {
			snap.WorstResolver = worst.cfg.Address
		}
		snap.WorstScore = worstScore
	}
	switch {
	case snap.Backoff > 0 && snap.Active == 0:
		snap.Backend = "backing_off"
	case snap.Queries == 0:
		snap.Backend = "idle"
	default:
		snap.Backend = "balancing"
	}
	return snap
}
