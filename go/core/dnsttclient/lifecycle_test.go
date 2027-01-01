package dnsttclient

import (
	"context"
	"encoding/binary"
	"net"
	"sync"
	"testing"
	"time"
)

type lifecyclePolicy struct {
	target   ResolverTarget
	mu       sync.Mutex
	outcomes []QueryOutcome
}

func (p *lifecyclePolicy) PlanQuery([]byte, int) []ResolverTarget { return []ResolverTarget{p.target} }

// Like the shared-mode policy, plan nothing once the context is cancelled.
func (p *lifecyclePolicy) PlanQueryContext(ctx context.Context, q []byte, n int) []ResolverTarget {
	if ctx.Err() != nil {
		return nil
	}
	return p.PlanQuery(q, n)
}

func (p *lifecyclePolicy) ReportQuery(_ ResolverTarget, _ time.Duration, o QueryOutcome) {
	p.mu.Lock()
	p.outcomes = append(p.outcomes, o)
	p.mu.Unlock()
}

func lifecyclePool(t *testing.T, timeout time.Duration) (*poolPacketConn, *lifecyclePolicy, net.PacketConn, context.CancelFunc) {
	t.Helper()
	server, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = server.Close() })
	target := ResolverTarget{Key: "a", Type: "udp", Address: server.LocalAddr().String()}
	policy := &lifecyclePolicy{target: target}
	ctx, cancel := context.WithCancel(context.Background())
	pc, _, err := newPoolPacketConn(ctx, Options{Resolvers: []ResolverTarget{target}, QueryPolicy: policy, QueryTimeout: timeout}, nil)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = pc.Close() })
	return pc, policy, server, cancel
}

// The dial context is cancelled as soon as Dial returns; the tunnel must keep
// sending queries and expiring unanswered ones.
func TestPoolOutlivesDialContext(t *testing.T) {
	pc, policy, _, cancel := lifecyclePool(t, 200*time.Millisecond)
	cancel()
	time.Sleep(50 * time.Millisecond)
	if _, err := pc.WriteTo(make([]byte, 12), nil); err != nil {
		t.Fatalf("write after dial context cancel: %v", err)
	}
	time.Sleep(600 * time.Millisecond)
	policy.mu.Lock()
	defer policy.mu.Unlock()
	if len(policy.outcomes) != 1 || policy.outcomes[0] != QueryTimeout {
		t.Fatalf("outcomes = %v, want one timeout", policy.outcomes)
	}
}

// A slow reply that arrives after its query timed out still carries data.
func TestPoolDeliversLateReplyOnce(t *testing.T) {
	pc, _, server, _ := lifecyclePool(t, 100*time.Millisecond)
	if _, err := pc.WriteTo(make([]byte, 12), nil); err != nil {
		t.Fatal(err)
	}
	buf := make([]byte, 512)
	_ = server.SetReadDeadline(time.Now().Add(time.Second))
	n, from, err := server.ReadFrom(buf)
	if err != nil {
		t.Fatal(err)
	}
	time.Sleep(350 * time.Millisecond)
	reply := append([]byte(nil), buf[:n]...)
	reply[2] |= 0x80
	id := binary.BigEndian.Uint16(reply[:2])
	for i := 0; i < 2; i++ {
		if _, err := server.WriteTo(reply, from); err != nil {
			t.Fatal(err)
		}
	}
	select {
	case got := <-pc.recvCh:
		if binary.BigEndian.Uint16(got.data[:2]) != id {
			t.Fatal("wrong reply delivered")
		}
	case <-time.After(time.Second):
		t.Fatal("late reply was dropped")
	}
	select {
	case <-pc.recvCh:
		t.Fatal("duplicate late reply delivered")
	case <-time.After(150 * time.Millisecond):
	}
}
