package core

import (
	"context"
	"errors"
	"strings"
	"testing"
	"time"

	dnsttclient "github.com/emmaneyboy/multdnstt/core/dnsttclient"
)

func smartTestResolver(id, address string) ResolverConfig {
	return ResolverConfig{ID: id, Name: id, Type: "udp", Address: address}
}

func smartTestEnv(t *testing.T, strategy string, dup int, resolvers ...ResolverConfig) (*Engine, *clone) {
	t.Helper()
	return newHealthTestEnv(t, func(cfg *Config) {
		cfg.SmartPool.Enabled = true
		cfg.SmartPool.Mode = SmartModePerClone
		cfg.SmartPool.Strategy = strategy
		cfg.SmartPool.QueryDuplication = dup
		cfg.Clones[0].Resolvers = resolvers
	})
}

func smartPlanKeys(t *testing.T, p *resolverPool, req smartPlanRequest) []string {
	t.Helper()
	got := p.smartPlan(req)
	keys := make([]string, 0, len(got))
	for _, r := range got {
		keys = append(keys, resolverKey(r))
	}
	return keys
}

func TestSmartPoolConfigDefaultsNormalizationAndFingerprint(t *testing.T) {
	cfg, err := parseConfig(`{"clones":[]}`)
	if err != nil {
		t.Fatalf("parseConfig defaults: %v", err)
	}
	sp := cfg.SmartPool
	if !sp.Enabled ||
		sp.Mode != SmartModePerClone ||
		sp.Strategy != SmartStrategyAuto ||
		sp.MaxConcurrent != 12 ||
		sp.QueryDuplication != 1 ||
		sp.InitialCapacityQPS != 12 ||
		sp.MinCapacityQPS != 2 ||
		sp.MaxCapacityQPS != 600 ||
		sp.ProbeIntervalSec != 20 ||
		sp.DegradedProbeIntervalSec != 5 ||
		sp.RecoveryCooldownSec != 15 ||
		sp.RecoverySuccesses != 2 {
		t.Fatalf("unexpected smart pool defaults: %+v", sp)
	}

	norm, err := parseConfig(`{"smartPool":{"enabled":false,"mode":"global","strategy":"rr","maxConcurrent":999,"queryDuplication":9,"initialCapacityQps":9999,"minCapacityQps":1,"maxCapacityQps":100,"probeIntervalSec":1,"degradedProbeIntervalSec":1,"recoveryCooldownSec":1,"recoverySuccesses":99},"clones":[]}`)
	if err != nil {
		t.Fatalf("parseConfig smart pool: %v", err)
	}
	sp = norm.SmartPool
	if !sp.Enabled ||
		sp.Mode != SmartModeShared ||
		sp.Strategy != SmartStrategyRoundRobin ||
		sp.MaxConcurrent != 32 ||
		sp.QueryDuplication != 3 ||
		sp.InitialCapacityQPS != 100 ||
		sp.MinCapacityQPS != 1 ||
		sp.MaxCapacityQPS != 100 ||
		sp.ProbeIntervalSec != 5 ||
		sp.DegradedProbeIntervalSec != 5 ||
		sp.RecoveryCooldownSec != 5 ||
		sp.RecoverySuccesses != 10 {
		t.Fatalf("smart pool not normalized/clamped or forced enabled: %+v", sp)
	}

	aliases := map[string]string{
		"":               SmartStrategyAuto,
		"smart":          SmartStrategyAuto,
		"latency":        SmartStrategyLowestLatency,
		"lowest-latency": SmartStrategyLowestLatency,
		"capacity":       SmartStrategyWeighted,
		"roundrobin":     SmartStrategyRoundRobin,
		"unknown":        SmartStrategyAuto,
	}
	for in, want := range aliases {
		if got := normalizeSmartPoolStrategy(in); got != want {
			t.Errorf("normalizeSmartPoolStrategy(%q) = %q, want %q", in, got, want)
		}
	}
	if normalizeSmartPoolMode("per-clone") != SmartModePerClone ||
		normalizeSmartPoolMode("pool") != SmartModeShared ||
		normalizeSmartPoolMode("unknown") != SmartModePerClone {
		t.Fatal("unexpected smart pool mode normalization")
	}

	for _, typ := range []string{"dot", "doh"} {
		raw := `{"resolvers":[{"id":"g1","name":"g1","type":"` + typ + `","address":"1.1.1.1"}],"clones":[]}`
		if _, err := parseConfig(raw); err == nil {
			t.Errorf("parseConfig accepted top-level resolver type %q", typ)
		}
	}

	base := defaultConfig()
	base.Clones = []CloneConfig{{
		ID:        "clone-1",
		Name:      "clone-1",
		Enabled:   true,
		Resolvers: []ResolverConfig{smartTestResolver("r1", "1.1.1.1:53")},
	}}
	base.Resolvers = []ResolverConfig{smartTestResolver("g1", "9.9.9.9:53")}

	// Policy fields are live and must not restart healthy clones.
	live := base
	live.SmartPool.Enabled = false // ignored: Smart Pool Only forces enabled
	live.SmartPool.Strategy = SmartStrategyWeighted
	live.SmartPool.MaxConcurrent = 3
	live.SmartPool.QueryDuplication = 2
	live.SmartPool.InitialCapacityQPS = 25
	live.SmartPool.MinCapacityQPS = 3
	live.SmartPool.MaxCapacityQPS = 250
	live.SmartPool.ProbeIntervalSec = 7
	live.SmartPool.DegradedProbeIntervalSec = 3
	live.SmartPool.RecoveryCooldownSec = 30
	live.SmartPool.RecoverySuccesses = 4
	if base.transportFingerprint() != live.transportFingerprint() {
		t.Fatal("live smart-pool policy must not alter transport fingerprint")
	}

	shared := base
	shared.SmartPool.Mode = SmartModeShared
	if shared.transportFingerprint() == base.transportFingerprint() {
		t.Fatal("changing smart-pool mode must alter transport fingerprint")
	}

	sharedMore := shared
	sharedMore.Resolvers = append(append([]ResolverConfig(nil), shared.Resolvers...), smartTestResolver("g2", "8.8.8.8:53"))
	if sharedMore.transportFingerprint() == shared.transportFingerprint() {
		t.Fatal("shared resolver list change must alter transport fingerprint in shared mode")
	}
	perMore := base
	perMore.Resolvers = sharedMore.Resolvers
	if perMore.transportFingerprint() != base.transportFingerprint() {
		t.Fatal("shared resolver list change must not affect per-clone fingerprint")
	}

	changedClone := base.Clones[0]
	changedClone.Resolvers = []ResolverConfig{smartTestResolver("r1", "1.0.0.1:53")}
	if fingerprintClone(base.Clones[0]) == fingerprintClone(changedClone) {
		t.Fatal("clone resolver change must alter the clone fingerprint")
	}
}

func TestSmartPoolStrategies(t *testing.T) {
	t.Run("round robin spreads evenly", func(t *testing.T) {
		r1 := smartTestResolver("r1", "192.0.2.1:53")
		r2 := smartTestResolver("r2", "192.0.2.2:53")
		r3 := smartTestResolver("r3", "192.0.2.3:53")
		resolvers := []ResolverConfig{r1, r2, r3}
		e, c := smartTestEnv(t, SmartStrategyRoundRobin, 1, resolvers...)
		req := smartPlanRequest{CloneID: c.cfg.ID, Assigned: resolvers}
		counts := map[string]int{}
		for i := 0; i < 9; i++ {
			keys := smartPlanKeys(t, e.resolvers, req)
			if len(keys) != 1 {
				t.Fatalf("plan returned %d targets, want 1", len(keys))
			}
			counts[keys[0]]++
			e.resolvers.smartReport(keys[0], 20*time.Millisecond, dnsttclient.QuerySuccess)
		}
		for _, r := range resolvers {
			if counts[resolverKey(r)] != 3 {
				t.Fatalf("round robin counts = %v, want 3 each", counts)
			}
		}
	})

	t.Run("lowest latency prefers fast resolver", func(t *testing.T) {
		slow := smartTestResolver("slow", "192.0.2.1:53")
		fast := smartTestResolver("fast", "192.0.2.2:53")
		resolvers := []ResolverConfig{slow, fast}
		e, c := smartTestEnv(t, SmartStrategyLowestLatency, 1, resolvers...)
		e.resolvers.smartReport(resolverKey(slow), 220*time.Millisecond, dnsttclient.QuerySuccess)
		e.resolvers.smartReport(resolverKey(fast), 25*time.Millisecond, dnsttclient.QuerySuccess)
		keys := smartPlanKeys(t, e.resolvers, smartPlanRequest{CloneID: c.cfg.ID, Assigned: resolvers})
		if len(keys) != 1 || keys[0] != resolverKey(fast) {
			t.Fatalf("lowest latency picked %v, want %s", keys, resolverKey(fast))
		}
	})

	t.Run("weighted follows learned capacity", func(t *testing.T) {
		big := smartTestResolver("big", "192.0.2.1:53")
		small := smartTestResolver("small", "192.0.2.2:53")
		resolvers := []ResolverConfig{big, small}
		e, c := smartTestEnv(t, SmartStrategyWeighted, 1, resolvers...)
		now := time.Now()
		e.resolvers.mu.Lock()
		for _, r := range resolvers {
			st := e.resolvers.stats[resolverKey(r)]
			if st == nil {
				e.resolvers.mu.Unlock()
				t.Fatalf("missing stats for %s", r.ID)
			}
			e.resolvers.ensureSmartLocked(st, now)
		}
		e.resolvers.stats[resolverKey(big)].smart.capacityQPS = 30
		e.resolvers.stats[resolverKey(small)].smart.capacityQPS = 3
		e.resolvers.mu.Unlock()

		req := smartPlanRequest{CloneID: c.cfg.ID, Assigned: resolvers}
		counts := map[string]int{}
		for i := 0; i < 22; i++ {
			keys := smartPlanKeys(t, e.resolvers, req)
			if len(keys) != 1 {
				t.Fatalf("plan returned %d targets, want 1", len(keys))
			}
			counts[keys[0]]++
			e.resolvers.smartReport(keys[0], 20*time.Millisecond, dnsttclient.QuerySuccess)
		}
		if counts[resolverKey(big)] <= counts[resolverKey(small)]*2 {
			t.Fatalf("weighted counts = %v, want big clearly preferred", counts)
		}
		if counts[resolverKey(small)] == 0 {
			t.Fatalf("weighted counts = %v, small resolver received nothing", counts)
		}
	})
}

func TestSmartPoolDuplicationAndEligibility(t *testing.T) {
	r1 := smartTestResolver("r1", "192.0.2.1:53")
	r2 := smartTestResolver("r2", "192.0.2.2:53")
	r3 := smartTestResolver("r3", "192.0.2.3:53")
	resolvers := []ResolverConfig{r1, r2, r3}
	e, c := smartTestEnv(t, SmartStrategyAuto, 2, resolvers...)
	req := smartPlanRequest{CloneID: c.cfg.ID, Assigned: resolvers}

	keys := smartPlanKeys(t, e.resolvers, req)
	if len(keys) != 2 || keys[0] == keys[1] {
		t.Fatalf("duplication 2 planned %v, want two distinct targets", keys)
	}
	// Release reservations so in-flight counts return to zero.
	for i, key := range keys {
		outcome := dnsttclient.QueryShadowed
		if i == 0 {
			outcome = dnsttclient.QuerySuccess
		}
		e.resolvers.smartReport(key, 10*time.Millisecond, outcome)
	}

	e.resolvers.mu.Lock()
	e.resolvers.stats[resolverKey(r2)].smart.backoffUntil = time.Now().Add(time.Minute)
	e.resolvers.mu.Unlock()

	keys = smartPlanKeys(t, e.resolvers, req)
	if len(keys) != 2 {
		t.Fatalf("duplication 2 with one resolver in backoff planned %d targets, want 2", len(keys))
	}
	for _, key := range keys {
		if key == resolverKey(r2) {
			t.Fatalf("backed-off resolver was selected: %v", keys)
		}
	}

	e.resolvers.mu.Lock()
	for _, r := range resolvers {
		e.resolvers.stats[resolverKey(r)].smart.backoffUntil = time.Now().Add(time.Minute)
	}
	e.resolvers.mu.Unlock()
	keys = smartPlanKeys(t, e.resolvers, req)
	if len(keys) == 0 {
		t.Fatal("all-backoff pool must still return a fallback target")
	}

	snap := e.resolvers.smartSnapshot()
	if !snap.Enabled || snap.Backoff == 0 || snap.Backend != "backing_off" {
		t.Fatalf("unexpected snapshot with backoff: %+v", snap)
	}
}

func TestSmartPoolBackoffCapacityAndRecovery(t *testing.T) {
	r := smartTestResolver("r1", "192.0.2.1:53")
	e, c := smartTestEnv(t, SmartStrategyAuto, 1, r)
	key := resolverKey(r)
	req := smartPlanRequest{CloneID: c.cfg.ID, Assigned: []ResolverConfig{r}}
	if keys := smartPlanKeys(t, e.resolvers, req); len(keys) != 1 || keys[0] != key {
		t.Fatalf("initial plan = %v, want %s", keys, key)
	}
	e.resolvers.smartReport(key, 25*time.Millisecond, dnsttclient.QuerySuccess)

	e.resolvers.mu.Lock()
	initialCap := e.resolvers.stats[key].smart.capacityQPS
	e.resolvers.mu.Unlock()
	// Sustained pressure, not a single reply, benches a resolver.
	for i := 0; i < 4; i++ {
		e.resolvers.smartReport(key, 0, dnsttclient.QueryRateLimited)
	}

	snap := e.resolvers.smartSnapshot()
	if snap.Backoff != 1 || snap.Backend != "backing_off" || snap.RateLimited != 4 {
		t.Fatalf("unexpected snapshot after rate limit: %+v", snap)
	}
	e.resolvers.mu.Lock()
	st := e.resolvers.stats[key]
	if st.smart.capacityQPS >= initialCap {
		e.resolvers.mu.Unlock()
		t.Fatalf("capacity = %.2f after rate limit, want < initial %.2f", st.smart.capacityQPS, initialCap)
	}
	reducedCap := st.smart.capacityQPS
	if !st.smart.backoffUntil.After(time.Now()) {
		e.resolvers.mu.Unlock()
		t.Fatal("rate limit did not set a future backoff deadline")
	}
	state := e.resolvers.smartStateLocked(st, time.Now())
	e.resolvers.mu.Unlock()
	if state != "backoff" {
		t.Fatalf("state after rate limit = %q, want backoff", state)
	}

	// A success during the active cooldown must not restore the share.
	e.resolvers.smartReport(key, 20*time.Millisecond, dnsttclient.QuerySuccess)
	e.resolvers.mu.Lock()
	state = e.resolvers.smartStateLocked(e.resolvers.stats[key], time.Now())
	e.resolvers.mu.Unlock()
	if state != "backoff" {
		t.Fatalf("state during active backoff = %q, want backoff", state)
	}

	// Once the cooldown elapses the resolver becomes eligible and needs the
	// configured number of successes to recover its capacity.
	e.resolvers.mu.Lock()
	e.resolvers.stats[key].smart.backoffUntil = time.Now().Add(-time.Second)
	e.resolvers.mu.Unlock()
	e.resolvers.smartReport(key, 20*time.Millisecond, dnsttclient.QuerySuccess)
	e.resolvers.mu.Lock()
	state = e.resolvers.smartStateLocked(e.resolvers.stats[key], time.Now())
	e.resolvers.mu.Unlock()
	if state != "recovering" {
		t.Fatalf("state after cooldown = %q, want recovering", state)
	}
	e.resolvers.smartReport(key, 20*time.Millisecond, dnsttclient.QuerySuccess)
	e.resolvers.mu.Lock()
	st = e.resolvers.stats[key]
	state = e.resolvers.smartStateLocked(st, time.Now())
	restored := st.smart.capacityQPS
	backoffStep := st.smart.backoffStep
	e.resolvers.mu.Unlock()
	if state != "healthy" || backoffStep != 0 {
		t.Fatalf("state after recovery = %q step=%d, want healthy/0", state, backoffStep)
	}
	if restored <= reducedCap || restored > initialCap {
		t.Fatalf("restored capacity = %.2f, want between %.2f and %.2f", restored, reducedCap, initialCap)
	}
}

func TestSmartPoolTimeoutsAndProbeRecovery(t *testing.T) {
	r := smartTestResolver("r1", "192.0.2.1:53")
	e, _ := smartTestEnv(t, SmartStrategyAuto, 1, r)
	key := resolverKey(r)

	for i := 0; i < 6; i++ {
		e.resolvers.smartReport(key, 0, dnsttclient.QueryTimeout)
	}
	e.resolvers.mu.Lock()
	st := e.resolvers.stats[key]
	state := e.resolvers.smartStateLocked(st, time.Now())
	e.resolvers.mu.Unlock()
	if state != "backoff" {
		t.Fatalf("state after repeated timeouts = %q, want backoff", state)
	}
	if snap := e.resolvers.smartSnapshot(); snap.Timeouts != 6 {
		t.Fatalf("snapshot timeouts = %d, want 6", snap.Timeouts)
	}

	// Probe failures also quarantine; probes during the active window do not
	// count toward recovery, probes after it do.
	e.resolvers.mu.Lock()
	e.resolvers.stats[key].smart.backoffUntil = time.Time{}
	e.resolvers.stats[key].smart.backoffStep = 0
	e.resolvers.stats[key].smart.cooldownReason = ""
	e.resolvers.stats[key].smart.recoverySuccesses = 0
	e.resolvers.mu.Unlock()

	e.resolvers.recordProbe(key, 0, errors.New("probe timeout"), true)
	e.resolvers.recordProbe(key, 0, errors.New("probe timeout"), true)
	e.resolvers.mu.Lock()
	st = e.resolvers.stats[key]
	state = e.resolvers.smartStateLocked(st, time.Now())
	reason := st.smart.cooldownReason
	e.resolvers.mu.Unlock()
	if state != "backoff" || reason != "probe_failed" {
		t.Fatalf("after failed probes state=%q reason=%q, want backoff/probe_failed", state, reason)
	}

	e.resolvers.recordProbe(key, 30*time.Millisecond, nil, false)
	e.resolvers.recordProbe(key, 30*time.Millisecond, nil, false)
	e.resolvers.mu.Lock()
	st = e.resolvers.stats[key]
	state = e.resolvers.smartStateLocked(st, time.Now())
	e.resolvers.mu.Unlock()
	if state != "backoff" {
		t.Fatalf("probes during active cooldown recovered too early: state=%q", state)
	}

	e.resolvers.mu.Lock()
	e.resolvers.stats[key].smart.backoffUntil = time.Now().Add(-time.Second)
	e.resolvers.mu.Unlock()
	e.resolvers.recordProbe(key, 30*time.Millisecond, nil, false)
	e.resolvers.recordProbe(key, 30*time.Millisecond, nil, false)
	e.resolvers.mu.Lock()
	st = e.resolvers.stats[key]
	state = e.resolvers.smartStateLocked(st, time.Now())
	backoffStep := st.smart.backoffStep
	reason = st.smart.cooldownReason
	e.resolvers.mu.Unlock()
	if state == "backoff" || state == "recovering" || backoffStep != 0 || reason != "" {
		t.Fatalf("after recovery probes state=%q step=%d reason=%q, want recovered", state, backoffStep, reason)
	}
}

func TestSmartPoolTransportAndSharedModeSnapshot(t *testing.T) {
	cloneResolver := smartTestResolver("clone-r", "192.0.2.1:53")
	globalA := smartTestResolver("global-a", "192.0.2.10:53")
	globalB := smartTestResolver("global-b", "192.0.2.11:53")

	t.Run("pool is always enabled and has no legacy transport", func(t *testing.T) {
		e, c := newHealthTestEnv(t, func(cfg *Config) {
			cfg.SmartPool.Enabled = false // legacy JSON asking to disable must be overridden
			cfg.Clones[0].Resolvers = []ResolverConfig{cloneResolver}
			cfg.Resolvers = []ResolverConfig{globalA, globalB}
		})
		targets, policy := e.resolvers.smartTransportFor(c)
		if policy == nil || len(targets) != 1 || targets[0].Key != resolverKey(cloneResolver) {
			t.Fatalf("smart pool was not forced on: targets=%v policy=%v", targets, policy)
		}
		snaps := e.resolvers.snapshot()
		if len(snaps) != 1 || snaps[0].Global {
			t.Fatalf("per-clone snapshot = %+v, want only the clone resolver", snaps)
		}
		snap := e.resolvers.smartSnapshot()
		if !snap.Enabled || snap.Backend != "idle" || snap.SharedSource != "clone_assigned" {
			t.Fatalf("always-on smart snapshot = %+v", snap)
		}
	})

	t.Run("per-clone uses assigned resolvers", func(t *testing.T) {
		e, c := smartTestEnv(t, SmartStrategyAuto, 1, cloneResolver)
		targets, policy := e.resolvers.smartTransportFor(c)
		if policy == nil || len(targets) != 1 || targets[0].Key != resolverKey(cloneResolver) {
			t.Fatalf("per-clone transport targets=%+v policy=%v", targets, policy)
		}
		planned := policy.PlanQuery(nil, 0)
		if len(planned) != 1 || planned[0].Address != cloneResolver.Address {
			t.Fatalf("policy planned %+v, want clone resolver", planned)
		}
		policy.ReportQuery(planned[0], 15*time.Millisecond, dnsttclient.QuerySuccess)
	})

	t.Run("shared mode plans and opens global resolvers", func(t *testing.T) {
		e, c := newHealthTestEnv(t, func(cfg *Config) {
			cfg.SmartPool.Mode = SmartModeShared
			cfg.Clones[0].Resolvers = []ResolverConfig{cloneResolver}
			cfg.Resolvers = []ResolverConfig{globalA, globalB}
		})
		targets, policy := e.resolvers.smartTransportFor(c)
		if policy == nil || len(targets) != 2 {
			t.Fatalf("shared transport targets=%+v policy=%v, want 2 global targets", targets, policy)
		}
		for _, target := range targets {
			if target.Key != resolverKey(globalA) && target.Key != resolverKey(globalB) {
				t.Fatalf("shared transport opened non-global target %+v", target)
			}
		}
		planned := policy.PlanQuery(nil, 0)
		if len(planned) != 1 {
			t.Fatalf("shared policy planned %d targets, want 1", len(planned))
		}
		if planned[0].Key != resolverKey(globalA) && planned[0].Key != resolverKey(globalB) {
			t.Fatalf("shared policy picked non-global resolver %+v", planned[0])
		}

		snaps := e.resolvers.snapshot()
		globals := 0
		for _, snap := range snaps {
			if snap.Global {
				globals++
			}
			if snap.PoolState == "" {
				t.Fatalf("resolver snapshot missing smart pool state: %+v", snap)
			}
		}
		if len(snaps) != 3 || globals != 2 {
			t.Fatalf("shared snapshot resolvers=%d globals=%d, want 3/2", len(snaps), globals)
		}
		raw := e.Snapshot()
		smart := e.resolvers.smartSnapshot()
		if smart.SharedSource != "global" || smart.Inflight != 1 || smart.Eligible != 2 {
			t.Fatalf("shared pool telemetry = %+v, want global source, one in-flight, and two eligible", smart)
		}
		for _, want := range []string{
			`"smartPool"`,
			`"mode":"shared"`,
			`"sharedSource":"global"`,
			`"inflight":1`,
			`"poolMaxConcurrent"`,
			`"poolState"`,
			`"capacityQps"`,
			`"inflight"`,
			`"bestResolver"`,
			`"worstResolver"`,
			`"backoffUntilMs"`,
			`"poolQueries"`,
		} {
			if !strings.Contains(raw, want) {
				t.Errorf("Snapshot JSON missing %s", want)
			}
		}
	})

	t.Run("shared mode reports clone fallback source", func(t *testing.T) {
		e, _ := newHealthTestEnv(t, func(cfg *Config) {
			cfg.SmartPool.Mode = SmartModeShared
			cfg.Clones[0].Resolvers = []ResolverConfig{cloneResolver}
			cfg.Resolvers = nil
		})
		snap := e.resolvers.smartSnapshot()
		if snap.SharedSource != "clone_fallback" || snap.SharedCandidates != 1 {
			t.Fatalf("fallback shared pool telemetry = %+v, want clone_fallback/1", snap)
		}
	})
}

func TestSmartPoolPerResolverInFlightCap(t *testing.T) {
	r1 := smartTestResolver("r1", "192.0.2.1:53")
	r2 := smartTestResolver("r2", "192.0.2.2:53")
	e, c := newHealthTestEnv(t, func(cfg *Config) {
		cfg.SmartPool.Mode = SmartModePerClone
		cfg.SmartPool.Strategy = SmartStrategyRoundRobin
		cfg.SmartPool.MaxConcurrent = 1
		cfg.Clones[0].Resolvers = []ResolverConfig{r1, r2}
	})
	req := smartPlanRequest{CloneID: c.cfg.ID, Assigned: []ResolverConfig{r1, r2}}
	first := smartPlanKeys(t, e.resolvers, req)
	if len(first) != 1 {
		t.Fatalf("first plan = %v, want one target", first)
	}
	// The first resolver is now at its 1-query in-flight cap, so the next query
	// must use the other resolver while it is still saturated.
	second := smartPlanKeys(t, e.resolvers, req)
	if len(second) != 1 || second[0] == first[0] {
		t.Fatalf("second plan = %v (first=%v), want the unsaturated resolver", second, first)
	}
}

func TestSmartPoolSharedModeSharesCapacityAcrossClones(t *testing.T) {
	resolver := smartTestResolver("shared", "192.0.2.1:53")
	backup := smartTestResolver("backup", "192.0.2.2:53")
	e, c := newHealthTestEnv(t, func(cfg *Config) {
		cfg.SmartPool.Mode = SmartModeShared
		cfg.SmartPool.MaxConcurrent = 1
		cfg.Resolvers = []ResolverConfig{resolver, backup}
		cfg.Clones[0].Resolvers = []ResolverConfig{resolver}
		second := cfg.Clones[0]
		second.ID = "clone-2"
		second.Name = "clone-2"
		cfg.Clones = append(cfg.Clones, second)
	})
	firstReq := smartPlanRequest{CloneID: c.cfg.ID}
	first := e.resolvers.smartPlanContext(context.Background(), firstReq)
	if len(first) != 1 {
		t.Fatalf("first clone plan = %v, want one resolver", first)
	}

	secondReq := smartPlanRequest{CloneID: "clone-2"}
	second := e.resolvers.smartPlanContext(context.Background(), secondReq)
	if len(second) != 1 {
		t.Fatalf("second clone plan = %v, want its fair share", second)
	}

	waitCtx, cancel := context.WithTimeout(context.Background(), time.Second)
	defer cancel()
	firstCloneResult := make(chan []ResolverConfig, 1)
	go func() {
		firstCloneResult <- e.resolvers.smartPlanContext(waitCtx, firstReq)
	}()

	e.resolvers.smartReportForClone(resolverKey(second[0]), "clone-2", 10*time.Millisecond, dnsttclient.QuerySuccess)
	e.resolvers.smartReportForClone(resolverKey(first[0]), c.cfg.ID, 10*time.Millisecond, dnsttclient.QuerySuccess)

	select {
	case planned := <-firstCloneResult:
		if len(planned) != 1 {
			t.Fatalf("first clone plan after capacity release = %v, want one resolver", planned)
		}
		e.resolvers.smartReportForClone(resolverKey(planned[0]), c.cfg.ID, 10*time.Millisecond, dnsttclient.QuerySuccess)
	case <-waitCtx.Done():
		t.Fatal("first clone did not resume after capacity was released")
	}
}

func TestSmartPoolAllBackoffSelectsLeastBad(t *testing.T) {
	r1 := smartTestResolver("bad", "192.0.2.1:53")
	r2 := smartTestResolver("better", "192.0.2.2:53")
	e, c := newHealthTestEnv(t, func(cfg *Config) {
		cfg.SmartPool.Mode = SmartModePerClone
		cfg.SmartPool.Strategy = SmartStrategyRoundRobin
		cfg.Clones[0].Resolvers = []ResolverConfig{r1, r2}
	})
	now := time.Now()
	e.resolvers.mu.Lock()
	for _, r := range []ResolverConfig{r1, r2} {
		st := e.resolvers.stats[resolverKey(r)]
		e.resolvers.ensureSmartLocked(st, now)
		st.smart.backoffUntil = now.Add(time.Minute)
		st.smart.backoffStep = 1
	}
	e.resolvers.stats[resolverKey(r1)].smart.ewmaSuccess = 0.15
	e.resolvers.stats[resolverKey(r2)].smart.ewmaSuccess = 0.95
	e.resolvers.mu.Unlock()
	req := smartPlanRequest{CloneID: c.cfg.ID, Assigned: []ResolverConfig{r1, r2}}
	keys := smartPlanKeys(t, e.resolvers, req)
	if len(keys) != 1 || keys[0] != resolverKey(r2) {
		t.Fatalf("all-backoff plan = %v, want least-bad %s", keys, resolverKey(r2))
	}
}

func TestSmartPoolCloneContributionAndBestWorstSnapshot(t *testing.T) {
	r1 := smartTestResolver("r1", "192.0.2.1:53")
	r2 := smartTestResolver("r2", "192.0.2.2:53")
	e, c := newHealthTestEnv(t, func(cfg *Config) {
		cfg.SmartPool.Mode = SmartModePerClone
		cfg.Clones[0].Resolvers = []ResolverConfig{r1, r2}
	})
	req := smartPlanRequest{CloneID: c.cfg.ID, Assigned: []ResolverConfig{r1, r2}}
	keys := smartPlanKeys(t, e.resolvers, req)
	for _, key := range keys {
		e.resolvers.smartReport(key, 15*time.Millisecond, dnsttclient.QuerySuccess)
	}
	queries, usage := e.resolvers.cloneContribution(c.cfg)
	if queries != 1 {
		t.Fatalf("clone pool queries = %d, want 1", queries)
	}
	if usage < 0 || usage > 1 {
		t.Fatalf("clone capacity usage = %f, want 0..1", usage)
	}
	snap := e.resolvers.smartSnapshot()
	if snap.Total != 2 || snap.BestResolver == "" || snap.WorstResolver == "" {
		t.Fatalf("pool snapshot best/worst missing: %+v", snap)
	}
	if snap.BestScore < snap.WorstScore {
		t.Fatalf("best score %.2f < worst score %.2f", snap.BestScore, snap.WorstScore)
	}
}
