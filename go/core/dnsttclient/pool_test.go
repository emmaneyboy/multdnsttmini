package dnsttclient

import (
	"context"
	"encoding/binary"
	"net"
	"sync"
	"sync/atomic"
	"syscall"
	"testing"
	"time"
)

type testOutcome struct {
	key     string
	outcome QueryOutcome
}

type testPolicy struct {
	planFn func(attempt int) []ResolverTarget

	mu       sync.Mutex
	plans    int
	outcomes []testOutcome
	ch       chan testOutcome
}

type adaptiveTestPolicy struct {
	*testPolicy
	backup ResolverTarget
	delay  time.Duration
}

func (p *adaptiveTestPolicy) HedgeAfter(ResolverTarget) time.Duration {
	return p.delay
}

func (p *adaptiveTestPolicy) PlanHedge(_ []byte, used []ResolverTarget) []ResolverTarget {
	for _, target := range used {
		if target.Key == p.backup.Key {
			return nil
		}
	}
	return []ResolverTarget{p.backup}
}

func newTestPolicy(planFn func(attempt int) []ResolverTarget) *testPolicy {
	return &testPolicy{planFn: planFn, ch: make(chan testOutcome, 64)}
}

func (p *testPolicy) PlanQuery(_ []byte, attempt int) []ResolverTarget {
	p.mu.Lock()
	p.plans++
	p.mu.Unlock()
	if p.planFn == nil {
		return nil
	}
	return p.planFn(attempt)
}

func (p *testPolicy) ReportQuery(target ResolverTarget, _ time.Duration, outcome QueryOutcome) {
	rec := testOutcome{key: target.Key, outcome: outcome}
	p.mu.Lock()
	p.outcomes = append(p.outcomes, rec)
	p.mu.Unlock()
	select {
	case p.ch <- rec:
	default:
	}
}

func testUDPTarget(address string) ResolverTarget {
	return ResolverTarget{Key: "udp|" + address, Type: "udp", Address: address}
}

func newTestPool(t *testing.T, policy QueryPolicy, timeout time.Duration, targets ...ResolverTarget) (*poolPacketConn, *atomic.Int32) {
	t.Helper()
	var controlCalls atomic.Int32
	opts := Options{
		QueryPolicy:  policy,
		QueryTimeout: timeout,
		Resolvers:    targets,
		Control: func(network, address string, c syscall.RawConn) error {
			controlCalls.Add(1)
			return nil
		},
	}
	pc, _, err := newPoolPacketConn(context.Background(), opts, chainSocketControl(opts.Control, opts))
	if err != nil {
		t.Fatalf("newPoolPacketConn: %v", err)
	}
	t.Cleanup(func() { _ = pc.Close() })
	return pc, &controlCalls
}

func makeTestQuery() []byte {
	query := make([]byte, 12)
	binary.BigEndian.PutUint16(query[:2], 0x1234)
	query[2] = 0x01 // RD
	query[5] = 0x01 // QDCOUNT
	return query
}

// startDNSServer runs a minimal UDP DNS responder on loopback. It echoes the
// query ID and sets QR, with the requested RCODE. When respond is false it
// silently drops queries to simulate a blackhole resolver.
func startDNSServer(t *testing.T, rcode byte, respond bool) string {
	t.Helper()
	conn, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("listen udp: %v", err)
	}
	done := make(chan struct{})
	go func() {
		defer close(done)
		buf := make([]byte, 2048)
		for {
			n, addr, err := conn.ReadFrom(buf)
			if err != nil {
				return
			}
			if !respond || n < 12 {
				continue
			}
			resp := make([]byte, n)
			copy(resp, buf[:n])
			resp[2] = 0x81 // QR=1, RD=1
			resp[3] = rcode & 0x0f
			_, _ = conn.WriteTo(resp, addr)
		}
	}()
	t.Cleanup(func() {
		_ = conn.Close()
		<-done
	})
	return conn.LocalAddr().String()
}

func collectOutcomes(t *testing.T, ch <-chan testOutcome, n int) []testOutcome {
	t.Helper()
	out := make([]testOutcome, 0, n)
	deadline := time.After(4 * time.Second)
	for len(out) < n {
		select {
		case rec := <-ch:
			out = append(out, rec)
		case <-deadline:
			t.Fatalf("timed out after %d/%d outcomes: %+v", len(out), n, out)
		}
	}
	return out
}

func waitOutcome(t *testing.T, ch <-chan testOutcome, want QueryOutcome) testOutcome {
	t.Helper()
	deadline := time.After(4 * time.Second)
	for {
		select {
		case rec := <-ch:
			if rec.outcome == want {
				return rec
			}
		case <-deadline:
			t.Fatalf("timed out waiting for outcome %v", want)
		}
	}
}

func TestPoolPacketConnDuplicatesAndProtectsEachSocket(t *testing.T) {
	addrA := startDNSServer(t, 0, true)
	addrB := startDNSServer(t, 0, true)
	targetA := testUDPTarget(addrA)
	targetB := testUDPTarget(addrB)

	policy := newTestPolicy(func(int) []ResolverTarget {
		return []ResolverTarget{targetA, targetB}
	})
	pc, controlCalls := newTestPool(t, policy, time.Second, targetA, targetB)
	if got := controlCalls.Load(); got != 2 {
		t.Fatalf("socket protection callback called %d times, want 2 (one per resolver socket)", got)
	}

	if _, err := pc.WriteTo(makeTestQuery(), nil); err != nil {
		t.Fatalf("WriteTo: %v", err)
	}
	outcomes := collectOutcomes(t, policy.ch, 2)
	var successes, shadowed int
	for _, rec := range outcomes {
		switch rec.outcome {
		case QuerySuccess:
			successes++
		case QueryShadowed:
			shadowed++
		}
	}
	if successes != 1 || shadowed != 1 {
		t.Fatalf("duplicate outcomes = %+v, want one success and one shadowed", outcomes)
	}

	buf := make([]byte, 512)
	n, addr, err := pc.ReadFrom(buf)
	if err != nil {
		t.Fatalf("ReadFrom: %v", err)
	}
	if n < 12 || buf[2]&0x80 == 0 {
		t.Fatalf("unexpected response packet: len=%d flags=0x%x", n, buf[2])
	}
	if addr == nil || addr.String() != addrA {
		t.Fatalf("logical response address = %v, want %s", addr, addrA)
	}

	// The second copy's duplicated response must be suppressed.
	select {
	case extra := <-policy.ch:
		t.Fatalf("unexpected extra outcome after duplicate suppression: %+v", extra)
	case <-time.After(150 * time.Millisecond):
	}
}

func TestPoolPacketConnRateLimitDoesNotForwardFailure(t *testing.T) {
	addr := startDNSServer(t, 2, true) // SERVFAIL
	target := testUDPTarget(addr)
	policy := newTestPolicy(func(int) []ResolverTarget {
		return []ResolverTarget{target}
	})
	pc, _ := newTestPool(t, policy, time.Second, target)
	if _, err := pc.WriteTo(makeTestQuery(), nil); err != nil {
		t.Fatalf("WriteTo: %v", err)
	}
	rec := waitOutcome(t, policy.ch, QueryRateLimited)
	if rec.key != target.Key {
		t.Fatalf("rate-limited target = %q, want %q", rec.key, target.Key)
	}
	select {
	case pkt := <-pc.recvCh:
		t.Fatalf("SERVFAIL response must not be forwarded to the DNS transport: %+v", pkt)
	case <-time.After(120 * time.Millisecond):
	}
}

func TestPoolPacketConnTimeoutReportsAndReleases(t *testing.T) {
	t.Run("timeout reports QueryTimeout", func(t *testing.T) {
		addr := startDNSServer(t, 0, false)
		target := testUDPTarget(addr)
		policy := newTestPolicy(func(int) []ResolverTarget {
			return []ResolverTarget{target}
		})
		pc, _ := newTestPool(t, policy, 60*time.Millisecond, target)
		if _, err := pc.WriteTo(makeTestQuery(), nil); err != nil {
			t.Fatalf("WriteTo: %v", err)
		}
		rec := waitOutcome(t, policy.ch, QueryTimeout)
		if rec.key != target.Key {
			t.Fatalf("timeout target = %q, want %q", rec.key, target.Key)
		}
	})

	t.Run("close releases pending as shadowed", func(t *testing.T) {
		addr := startDNSServer(t, 0, false)
		target := testUDPTarget(addr)
		policy := newTestPolicy(func(int) []ResolverTarget {
			return []ResolverTarget{target}
		})
		pc, _ := newTestPool(t, policy, 10*time.Second, target)
		if _, err := pc.WriteTo(makeTestQuery(), nil); err != nil {
			t.Fatalf("WriteTo: %v", err)
		}
		if err := pc.Close(); err != nil {
			t.Fatalf("Close: %v", err)
		}
		rec := waitOutcome(t, policy.ch, QueryShadowed)
		if rec.key != target.Key {
			t.Fatalf("released target = %q, want %q", rec.key, target.Key)
		}
		if _, err := pc.WriteTo(makeTestQuery(), nil); err == nil {
			t.Fatal("WriteTo after Close succeeded, want closed error")
		}
	})
}

func TestPoolPacketConnHedgesOnlyAfterPrimaryIsSlow(t *testing.T) {
	primary := testUDPTarget(startDNSServer(t, 0, false))
	backup := testUDPTarget(startDNSServer(t, 0, true))
	base := newTestPolicy(func(int) []ResolverTarget {
		return []ResolverTarget{primary}
	})
	policy := &adaptiveTestPolicy{
		testPolicy: base,
		backup:     backup,
		delay:      150 * time.Millisecond,
	}
	pc, _ := newTestPool(t, policy, time.Second, primary, backup)
	started := time.Now()
	if _, err := pc.WriteTo(makeTestQuery(), nil); err != nil {
		t.Fatalf("WriteTo: %v", err)
	}
	select {
	case pkt := <-pc.recvCh:
		if len(pkt.data) < 12 || pkt.data[2]&0x80 == 0 {
			t.Fatalf("unexpected backup response: %+v", pkt)
		}
		if time.Since(started) < policy.delay {
			t.Fatalf("backup responded before hedge delay: %s", time.Since(started))
		}
	case <-time.After(time.Second):
		t.Fatal("timed out waiting for adaptive backup response")
	}

	outcomes := collectOutcomes(t, policy.ch, 2)
	var primaryShadowed, backupSuccess bool
	for _, outcome := range outcomes {
		primaryShadowed = primaryShadowed ||
			(outcome.key == primary.Key && outcome.outcome == QueryShadowed)
		backupSuccess = backupSuccess ||
			(outcome.key == backup.Key && outcome.outcome == QuerySuccess)
	}
	if !primaryShadowed || !backupSuccess {
		t.Fatalf("adaptive hedge outcomes = %+v, want primary shadowed and backup successful", outcomes)
	}
}

func TestPoolPacketConnHedgesImmediatelyAfterRateLimit(t *testing.T) {
	primary := testUDPTarget(startDNSServer(t, 2, true))
	backup := testUDPTarget(startDNSServer(t, 0, true))
	base := newTestPolicy(func(int) []ResolverTarget {
		return []ResolverTarget{primary}
	})
	policy := &adaptiveTestPolicy{
		testPolicy: base,
		backup:     backup,
		delay:      2 * time.Second,
	}
	pc, _ := newTestPool(t, policy, time.Second, primary, backup)
	if _, err := pc.WriteTo(makeTestQuery(), nil); err != nil {
		t.Fatalf("WriteTo: %v", err)
	}
	select {
	case pkt := <-pc.recvCh:
		if len(pkt.data) < 12 || pkt.data[2]&0x80 == 0 {
			t.Fatalf("unexpected backup response: %+v", pkt)
		}
	case <-time.After(time.Second):
		t.Fatal("rate-limited primary did not trigger an immediate backup")
	}

	outcomes := collectOutcomes(t, policy.ch, 2)
	var primaryLimited, backupSuccess bool
	for _, outcome := range outcomes {
		primaryLimited = primaryLimited ||
			(outcome.key == primary.Key && outcome.outcome == QueryRateLimited)
		backupSuccess = backupSuccess ||
			(outcome.key == backup.Key && outcome.outcome == QuerySuccess)
	}
	if !primaryLimited || !backupSuccess {
		t.Fatalf("rate-limit hedge outcomes = %+v, want primary limited and backup successful", outcomes)
	}
}

func TestPoolPacketConnReleasesSkippedTarget(t *testing.T) {
	addr := startDNSServer(t, 0, true)
	realTarget := testUDPTarget(addr)
	missing := ResolverTarget{Key: "udp|203.0.113.9:53", Type: "udp", Address: "203.0.113.9:53"}
	policy := newTestPolicy(func(int) []ResolverTarget {
		return []ResolverTarget{missing, realTarget}
	})
	pc, _ := newTestPool(t, policy, time.Second, realTarget)
	if _, err := pc.WriteTo(makeTestQuery(), nil); err != nil {
		t.Fatalf("WriteTo: %v", err)
	}
	outcomes := collectOutcomes(t, policy.ch, 2)
	var skipped, succeeded bool
	for _, rec := range outcomes {
		if rec.key == missing.Key && rec.outcome == QueryShadowed {
			skipped = true
		}
		if rec.key == realTarget.Key && rec.outcome == QuerySuccess {
			succeeded = true
		}
	}
	if !skipped || !succeeded {
		t.Fatalf("outcomes = %+v, want shadowed skipped target and success for opened target", outcomes)
	}
}
