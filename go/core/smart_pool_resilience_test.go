package core

import (
	"testing"
	"time"

	dnsttclient "github.com/emmaneyboy/multdnstt/core/dnsttclient"
)

func TestSmartPoolIsolatedErrorsDoNotBenchResolver(t *testing.T) {
	r1 := smartTestResolver("a", "192.0.2.1:53")
	r2 := smartTestResolver("b", "192.0.2.2:53")
	e, _ := smartTestEnv(t, SmartStrategyAuto, 1, r1, r2)
	key := resolverKey(r1)
	e.resolvers.smartReport(key, 0, dnsttclient.QueryRateLimited)
	e.resolvers.smartReport(key, 0, dnsttclient.QueryTimeout)
	if !e.resolvers.stats[key].smart.backoffUntil.IsZero() {
		t.Fatal("isolated errors must not start a backoff")
	}
}

func TestSmartPoolBurstDoesNotEscalateBackoff(t *testing.T) {
	r1 := smartTestResolver("a", "192.0.2.1:53")
	r2 := smartTestResolver("b", "192.0.2.2:53")
	e, _ := smartTestEnv(t, SmartStrategyAuto, 1, r1, r2)
	key := resolverKey(r1)
	for i := 0; i < 20; i++ {
		e.resolvers.smartReport(key, 0, dnsttclient.QueryRateLimited)
	}
	st := e.resolvers.stats[key]
	if st.smart.backoffStep != 1 {
		t.Fatalf("backoffStep = %d, want 1", st.smart.backoffStep)
	}
	if d := time.Until(st.smart.backoffUntil); d <= 0 || d > 15*time.Second {
		t.Fatalf("backoff = %s, want one base cooldown", d)
	}
	if snap := e.resolvers.smartSnapshot(); snap.Backend == "backing_off" {
		t.Fatal("pool with a usable resolver must not report backing_off")
	}
}
