package dnsttclient

import (
	"context"
	"strings"
	"testing"
	"time"
)

func TestPoolPacketConnNeverFallsBackWhenPolicyReturnsNoTarget(t *testing.T) {
	addr := startDNSServer(t, 0, true)
	target := testUDPTarget(addr)
	policy := newTestPolicy(nil) // PlanQuery returns nil for every query
	pc, _ := newTestPool(t, policy, time.Second, target)
	if _, err := pc.WriteTo(makeTestQuery(), nil); err == nil {
		t.Fatal("WriteTo succeeded without a pool target; legacy fallback must not exist")
	}
	select {
	case rec := <-policy.ch:
		t.Fatalf("unexpected outcome without a planned target: %+v", rec)
	case <-time.After(100 * time.Millisecond):
	}
}

func TestDialRejectsLegacySingleResolverPath(t *testing.T) {
	_, err := Dial(context.Background(), Options{
		Domain:       "t.example.com",
		PublicKey:    strings.Repeat("00", 32),
		ResolverType: "udp",
		ResolverAddr: "127.0.0.1:53",
	})
	if err == nil || !strings.Contains(err.Error(), "legacy single-resolver") {
		t.Fatalf("Dial without pool = %v, want legacy-disabled error", err)
	}
}

func TestPoolPacketConnSkipsUnusableResolver(t *testing.T) {
	good := ResolverTarget{Key: "good", Type: "udp", Address: "127.0.0.1:53"}
	bad := ResolverTarget{Key: "bad", Type: "udp", Address: "missing-port"}
	pc, _ := newTestPool(t, &testPolicy{}, time.Second, bad, good)
	if len(pc.order) != 1 || pc.order[0] != "good" {
		t.Fatalf("opened targets = %v, want only good", pc.order)
	}
}
