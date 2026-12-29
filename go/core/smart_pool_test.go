package core

import (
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
	if sp.Enabled ||
		sp.Mode != SmartModePerClone ||
		sp.Strategy != SmartStrategyAuto ||
		sp.MaxConcurrent != 8 ||
		sp.QueryDuplication != 1 ||
		sp.ProbeIntervalSec != 20 ||
		sp.RecoveryCooldownSec != 15 ||
		sp.RecoverySuccesses != 2 {
		t.Fatalf("unexpected smart pool defaults: %+v", sp)
	}

	norm, err := parseConfig(`{"smartPool":{"enabled":true,"mode":"global","strategy":"rr","maxConcurrent":999,"queryDuplication":9,"probeIntervalSec":1,"recoveryCooldownSec":1,"recoverySuccesses":99},"clones":[]}`)
	if err != nil {
		t.Fatalf("parseConfig smart pool: %v", err)
	}
	sp = norm.SmartPool
	if !sp.Enabled ||
		sp.Mode != SmartModeShared ||
		sp.Strategy != SmartStrategyRoundRobin ||
		sp.MaxConcurrent != 32 ||
		sp.QueryDuplication != 3 ||
		sp.ProbeIntervalSec != 5 ||
		sp.RecoveryCooldownSec != 5 ||
		sp.RecoverySuccesses != 10 {
		t.Fatalf("smart pool not normalized/clamped: %+v", sp)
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

	// Policy fields and the mode of a disabled pool are live: no restart.
	liveDisabled := base
	liveDisabled.SmartPool.Mode = SmartModeShared
	liveDisabled.SmartPool.Strategy = SmartStrategyWeighted
	liveDisabled.SmartPool.MaxConcurrent = 3
	liveDisabled.SmartPool.QueryDuplication = 2
	liveDisabled.SmartPool.ProbeIntervalSec = 7
	liveDisabled.SmartPool.RecoveryCooldownSec = 30
	liveDisabled.SmartPool.RecoverySuccesses = 4
	if base.transportFingerprint() != liveDisabled.transportFingerprint() {
		t.Fatal("disabled smart-pool policy must not alter transport fingerprint")
	}

	enabled := base
	enabled.SmartPool.Enabled = true
	if base.transportFingerprint() == enabled.transportFingerprint() {
		t.Fatal("enabling smart pool must alter transport fingerprint")
	}

	liveEnabled := enabled
	liveEnabled.SmartPool.Strategy = SmartStrategyWeighted
	liveEnabled.SmartPool.MaxConcurrent = 3
	liveEnabled.SmartPool.QueryDuplication = 2
	liveEnabled.SmartPool.ProbeIntervalSec = 7
	liveEnabled.SmartPool.RecoveryCooldownSec = 30
	liveEnabled.SmartPool.RecoverySuccesses = 4
	if enabled.transportFingerprint() != liveEnabled.transportFingerprint() {
		t.Fatal("live smart-pool policy must not alter transport fingerprint")
	}

	shared := enabled
	shared.SmartPool.Mode = SmartModeShared
	if shared.transportFingerprint() == enabled.transportFingerprint() {
		t.Fatal("changing smart-pool mode while enabled must alter transport fingerprint")
	}

	sharedMore := shared
	sharedMore.Resolvers = append(append([]ResolverConfig(nil), shared.Resolvers...), smartTestResolver("g2", "8.8.8.8:53"))
	if sharedMore.transportFingerprint() == shared.transportFingerprint() {
		t.Fatal("shared resolver list change must alter transport fingerprint in shared mode")
	}
	perMore := enabled
	perMore.Resolvers = sharedMore.Resolvers
	if perMore.transportFingerprint() != enabled.transportFingerprint() {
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

	t.Run("disabled returns no smart transport and ignores globals", func(t *testing.T) {
		e, c := newHealthTestEnv(t, func(cfg *Config) {
			cfg.Clones[0].Resolvers = []ResolverConfig{cloneResolver}
			cfg.Resolvers = []ResolverConfig{globalA, globalB}
		})
		targets, policy := e.resolvers.smartTransportFor(c)
		if targets != nil || policy != nil {
			t.Fatalf("disabled smart pool returned transport targets=%v policy=%v", targets, policy)
		}
		snaps := e.resolvers.snapshot()
		if len(snaps) != 1 || snaps[0].Global {
			t.Fatalf("disabled smart pool snapshot = %+v, want only the clone resolver", snaps)
		}
		snap := e.resolvers.smartSnapshot()
		if snap.Enabled || snap.Backend != "disabled" {
			t.Fatalf("disabled smart snapshot = %+v", snap)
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
			cfg.SmartPool.Enabled = true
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
		for _, want := range []string{
			`"smartPool"`,
			`"mode":"shared"`,
			`"poolState"`,
			`"capacityQps"`,
			`"backoffUntilMs"`,
		} {
			if !strings.Contains(raw, want) {
				t.Errorf("Snapshot JSON missing %s", want)
			}
		}
	})
}
