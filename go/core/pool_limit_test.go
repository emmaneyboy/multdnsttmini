package core

import (
	"context"
	"fmt"
	"testing"

	dnsttclient "github.com/emmaneyboy/multdnstt/core/dnsttclient"
)

// A tunnel opens at most MaxPoolTargets sockets, so the planner must never pick
// a resolver outside that set.
func TestSharedPlanStaysWithinOpenedSockets(t *testing.T) {
	cfg := defaultConfig()
	cfg.SmartPool.Mode = SmartModeShared
	for i := 0; i < 100; i++ {
		cfg.Resolvers = append(cfg.Resolvers, ResolverConfig{Name: fmt.Sprint(i), Type: "udp", Address: fmt.Sprintf("10.0.%d.1:53", i)})
	}
	cfg.Clones = []CloneConfig{{ID: "a", Enabled: true, Weight: 1}}
	p := newResolverPool(nil)
	p.syncConfig(cfg)
	c := &clone{ctx: context.Background(), cfg: cfg.Clones[0]}
	targets, policy := p.smartTransportFor(c)
	if len(targets) != dnsttclient.MaxPoolTargets {
		t.Fatalf("targets = %d, want %d", len(targets), dnsttclient.MaxPoolTargets)
	}
	opened := map[string]bool{}
	for _, tg := range targets {
		opened[tg.Key] = true
	}
	q := policy.(*smartQueryPolicy)
	q.engine = &Engine{resolvers: p}
	for i := 0; i < 500; i++ {
		got := q.PlanQuery(nil, i)
		if len(got) == 0 {
			t.Fatal("no target planned")
		}
		for _, tg := range got {
			if !opened[tg.Key] {
				t.Fatalf("planned unopened resolver %s", tg.Key)
			}
			q.ReportQuery(tg, 0, dnsttclient.QueryShadowed)
		}
	}
}
