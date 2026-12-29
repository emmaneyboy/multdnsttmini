package dnsttclient

import (
	"testing"
	"time"
)

func TestPoolPacketConnSkipsUnusableResolver(t *testing.T) {
	good := ResolverTarget{Key: "good", Type: "udp", Address: "127.0.0.1:53"}
	bad := ResolverTarget{Key: "bad", Type: "udp", Address: "missing-port"}
	pc, _ := newTestPool(t, &testPolicy{}, time.Second, bad, good)
	if len(pc.order) != 1 || pc.order[0] != "good" {
		t.Fatalf("opened targets = %v, want only good", pc.order)
	}
}
