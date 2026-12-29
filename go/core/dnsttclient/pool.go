package dnsttclient

import (
	"context"
	"crypto/tls"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"strings"
	"sync"
	"sync/atomic"
	"syscall"
	"time"

	utls "github.com/refraction-networking/utls"
	"www.bamsoftware.com/git/dnstt.git/turbotunnel"
)

// ResolverTarget identifies one resolver that can carry DNS queries for a
// tunnel. A single tunnel keeps one long-lived packet connection per target
// (protected UDP socket, DoT TLS stream or DoH HTTP transport) and asks the
// QueryPolicy which targets should receive each query.
type ResolverTarget struct {
	Key     string
	Type    string
	Address string
}

// QueryOutcome is the per-query feedback reported to the policy.
type QueryOutcome int

const (
	QuerySuccess QueryOutcome = iota
	QueryTimeout
	QueryRateLimited
	QueryError
	// QueryShadowed releases a duplicated target whose sibling answered first.
	QueryShadowed
	// QueryRateLimitSignal reports a late REFUSED/SERVFAIL for a query that
	// already timed out. It signals pressure but must not release in-flight
	// quota a second time.
	QueryRateLimitSignal
)

// QueryPolicy decides where each DNS query goes and receives per-query
// outcomes. Implementations must be safe for concurrent use.
type QueryPolicy interface {
	PlanQuery(query []byte, attempt int) []ResolverTarget
	ReportQuery(target ResolverTarget, rtt time.Duration, outcome QueryOutcome)
}

const (
	defaultQueryTimeout = 2500 * time.Millisecond
	maxPoolTargets      = 64
	// poolRecentTTL suppresses the second copy of a duplicated query and late
	// replies for an ID that has just been retired. New queries never reuse an
	// ID in this window.
	poolRecentTTL = 2 * time.Second
)

type poolTarget struct {
	target ResolverTarget
	addr   net.Addr
	conn   net.PacketConn
}

type receivedDNS struct {
	data []byte
	key  string
}

type pendingDNS struct {
	id      uint16
	sentAt  time.Time
	targets []ResolverTarget
	// reserved is the subset of targets the policy reserved capacity for.
	// Unreserved safety-net targets are no longer emitted in Smart Pool Only
	// builds; keeping the flag lets accounting ignore any reportable target
	// without underflowing in-flight counters.
	reserved []ResolverTarget
}

func (pd *pendingDNS) isReserved(key string) bool {
	for _, t := range pd.reserved {
		if t.Key == key {
			return true
		}
	}
	return false
}

// poolPacketConn presents one logical DNS resolver connection to DNSPacketConn
// while actually spreading (and optionally duplicating) individual queries
// across several protected UDP, DoT or DoH resolver transports. Every socket
// is opened with the caller's protect control hook.
type poolPacketConn struct {
	policy       QueryPolicy
	queryTimeout time.Duration
	logf         LogFunc
	logicalAddr  net.Addr

	targets map[string]*poolTarget
	order   []string

	recvCh chan receivedDNS
	closed chan struct{}
	ctx    context.Context
	cancel context.CancelFunc

	closeOnce sync.Once
	wg        sync.WaitGroup

	attempt atomic.Uint64

	mu        sync.Mutex
	idCounter uint16
	pending   map[uint16]*pendingDNS
	recent    map[uint16]time.Time
}

func newPoolPacketConn(ctx context.Context, opts Options, control func(network, address string, c syscall.RawConn) error) (*poolPacketConn, net.Addr, error) {
	if opts.QueryPolicy == nil {
		return nil, nil, errors.New("multi-resolver transport requires a query policy")
	}
	if len(opts.Resolvers) == 0 {
		return nil, nil, errors.New("no resolvers for multi-resolver transport")
	}
	fingerprint, fpErr := resolveUTLS(opts.UTLS)
	if fpErr != nil {
		return nil, nil, fmt.Errorf("utls: %w", fpErr)
	}
	poolCtx, cancel := context.WithCancel(ctx)
	timeout := opts.QueryTimeout
	if timeout <= 0 {
		timeout = defaultQueryTimeout
	}
	pc := &poolPacketConn{
		policy:       opts.QueryPolicy,
		queryTimeout: timeout,
		logf:         opts.Logf,
		targets:      make(map[string]*poolTarget),
		recvCh:       make(chan receivedDNS, 256),
		closed:       make(chan struct{}),
		ctx:          poolCtx,
		cancel:       cancel,
		idCounter:    uint16(time.Now().UnixNano()),
		pending:      make(map[uint16]*pendingDNS),
		recent:       make(map[uint16]time.Time),
	}
	cleanup := func() {
		cancel()
		for _, t := range pc.targets {
			_ = t.conn.Close()
		}
	}
	// One unusable resolver must not stop the tunnel: skip it and keep the
	// rest. Dialling fails only when no resolver at all can be opened.
	var skipErr error
	skip := func(address string, err error) {
		skipErr = err
		emit(opts.Logf, "warn", "resolver pool skipping %s: %v", address, err)
	}
	dialer := &net.Dialer{Control: control}
	if opts.Resolver != nil {
		dialer.Resolver = opts.Resolver
	}
	for _, target := range opts.Resolvers {
		if len(pc.targets) >= maxPoolTargets {
			break
		}
		target.Type = strings.ToLower(strings.TrimSpace(target.Type))
		if target.Type == "" {
			target.Type = "udp"
		}
		switch target.Type {
		case "udp", "dot", "doh":
		default:
			skip(target.Address, fmt.Errorf("unsupported resolver type %q in pool", target.Type))
			continue
		}
		key := target.Key
		if key == "" {
			key = target.Type + "|" + target.Address
			target.Key = key
		}
		if _, exists := pc.targets[key]; exists {
			continue
		}
		pt, err := openPoolTarget(poolCtx, opts, target, control, dialer, fingerprint)
		if err != nil {
			skip(target.Address, err)
			continue
		}
		pc.targets[key] = pt
		pc.order = append(pc.order, key)
	}
	if len(pc.targets) == 0 {
		cleanup()
		if skipErr != nil {
			return nil, nil, fmt.Errorf("no valid resolvers for multi-resolver transport: %w", skipErr)
		}
		return nil, nil, errors.New("no valid resolvers for multi-resolver transport")
	}
	first := pc.targets[pc.order[0]]
	pc.logicalAddr = first.addr

	for _, key := range pc.order {
		t := pc.targets[key]
		pc.wg.Add(1)
		go pc.readLoop(t)
	}
	pc.wg.Add(1)
	go pc.sweepLoop()
	return pc, first.addr, nil
}

// openPoolTarget builds one long-lived protected resolver transport for the
// target's protocol: UDP socket, DoT TLS stream or DoH HTTP transport.
func openPoolTarget(ctx context.Context, opts Options, target ResolverTarget, control func(network, address string, c syscall.RawConn) error, dialer *net.Dialer, fingerprint *utls.ClientHelloID) (*poolTarget, error) {
	switch target.Type {
	case "udp":
		lookupCtx, lookupCancel := context.WithTimeout(ctx, 3*time.Second)
		addr, err := resolveUDPAddr(lookupCtx, opts.Resolver, target.Address)
		lookupCancel()
		if err != nil {
			return nil, err
		}
		var lc net.ListenConfig
		lc.Control = control
		conn, err := lc.ListenPacket(ctx, "udp", ":0")
		if err != nil {
			return nil, fmt.Errorf("open udp resolver socket: %w", err)
		}
		tuneUDPBuffers(conn, opts)
		return &poolTarget{target: target, addr: addr, conn: conn}, nil

	case "dot":
		addr := target.Address
		if _, _, err := net.SplitHostPort(addr); err != nil {
			addr = net.JoinHostPort(strings.Trim(addr, "[]"), "853")
		}
		dialTLS := func(ctx context.Context, network, addr string) (net.Conn, error) {
			if fingerprint == nil {
				d := &tls.Dialer{NetDialer: dialer}
				return d.DialContext(ctx, network, addr)
			}
			return utlsDialContext(ctx, network, addr, nil, fingerprint, dialer)
		}
		conn, err := NewTLSPacketConn(ctx, addr, dialTLS, opts.Logf)
		if err != nil {
			return nil, fmt.Errorf("dot %s: %w", addr, err)
		}
		return &poolTarget{target: target, addr: turbotunnel.DummyAddr{}, conn: conn}, nil

	case "doh":
		var rt http.RoundTripper
		if fingerprint == nil {
			tr := http.DefaultTransport.(*http.Transport).Clone()
			tr.Proxy = nil // match dnstt-client: no environment proxy
			tr.DialContext = dialer.DialContext
			rt = tr
		} else {
			rt = NewUTLSRoundTripper(nil, fingerprint, dialer)
		}
		conn, err := NewHTTPPacketConn(ctx, rt, target.Address, 32, opts.Logf)
		if err != nil {
			return nil, fmt.Errorf("doh %s: %w", target.Address, err)
		}
		return &poolTarget{target: target, addr: turbotunnel.DummyAddr{}, conn: conn}, nil
	}
	return nil, fmt.Errorf("unsupported resolver type %q in pool", target.Type)
}

func (p *poolPacketConn) readLoop(t *poolTarget) {
	defer p.wg.Done()
	buf := make([]byte, 4096)
	for {
		n, _, err := t.conn.ReadFrom(buf)
		if err != nil {
			select {
			case <-p.closed:
				return
			case <-p.ctx.Done():
				return
			default:
			}
			if errors.Is(err, net.ErrClosed) || errors.Is(err, io.EOF) {
				return
			}
			emit(p.logf, "debug", "resolver pool read %s: %v", t.target.Address, err)
			time.Sleep(50 * time.Millisecond)
			continue
		}
		if n <= 0 {
			continue
		}
		pkt := make([]byte, n)
		copy(pkt, buf[:n])
		p.handleResponse(t.target, pkt)
	}
}

func (p *poolPacketConn) handleResponse(from ResolverTarget, data []byte) {
	if len(data) < 12 || data[2]&0x80 == 0 {
		// Not a DNS response (QR must be set).
		return
	}
	id := binary.BigEndian.Uint16(data[:2])
	rcode := data[3] & 0x0f
	now := time.Now()

	p.mu.Lock()
	pd := p.pending[id]
	if pd != nil {
		member := false
		for _, t := range pd.targets {
			if t.Key == from.Key {
				member = true
				break
			}
		}
		if !member {
			// A response from a socket that was not selected for this query
			// cannot complete it. Ignoring it avoids cross-target mixups.
			p.mu.Unlock()
			return
		}
		delete(p.pending, id)
		p.recent[id] = now.Add(poolRecentTTL)
	}
	seenRecent := false
	if pd == nil {
		if until, ok := p.recent[id]; ok {
			if now.Before(until) {
				seenRecent = true
			} else {
				delete(p.recent, id)
			}
		}
	}
	p.mu.Unlock()

	if pd != nil {
		rtt := now.Sub(pd.sentAt)
		if rcode == 2 || rcode == 5 { // SERVFAIL or REFUSED => rate-limit signal
			if pd.isReserved(from.Key) {
				p.policy.ReportQuery(from, rtt, QueryRateLimited)
			}
			p.releaseShadowed(pd, from)
			return
		}
		if pd.isReserved(from.Key) {
			p.policy.ReportQuery(from, rtt, QuerySuccess)
		}
		p.releaseShadowed(pd, from)
		// A valid response continues below and is forwarded to DNSPacketConn.
	} else if seenRecent {
		// Retired ID: normally a second copy from a duplicated query. A
		// REFUSED/SERVFAIL still proves the resolver is throttling, even
		// though its in-flight quota was already released.
		if rcode == 2 || rcode == 5 {
			p.policy.ReportQuery(from, 0, QueryRateLimitSignal)
		}
		return
	} else if rcode == 2 || rcode == 5 {
		// Late rate-limited response for a query whose ID was never tracked.
		p.policy.ReportQuery(from, 0, QueryRateLimitSignal)
		return
	}

	select {
	case p.recvCh <- receivedDNS{data: data, key: from.Key}:
	case <-p.closed:
	default:
		// Receiver is saturated; KCP retransmits this query.
	}
}

func (p *poolPacketConn) releaseShadowed(pd *pendingDNS, winner ResolverTarget) {
	for _, t := range pd.reserved {
		if t.Key != winner.Key {
			p.policy.ReportQuery(t, 0, QueryShadowed)
		}
	}
}

func (p *poolPacketConn) sweepLoop() {
	defer p.wg.Done()
	ticker := time.NewTicker(100 * time.Millisecond)
	defer ticker.Stop()
	for {
		select {
		case <-p.closed:
			return
		case <-p.ctx.Done():
			return
		case now := <-ticker.C:
			var expired [][]ResolverTarget
			p.mu.Lock()
			for id, pd := range p.pending {
				if now.Sub(pd.sentAt) >= p.queryTimeout {
					delete(p.pending, id)
					p.recent[id] = now.Add(poolRecentTTL)
					expired = append(expired, pd.reserved)
				}
			}
			for id, until := range p.recent {
				if !now.Before(until) {
					delete(p.recent, id)
				}
			}
			p.mu.Unlock()
			for _, targets := range expired {
				for _, t := range targets {
					p.policy.ReportQuery(t, 0, QueryTimeout)
				}
			}
		}
	}
}

// allocateIDLocked chooses a fresh 16-bit DNS ID that is neither pending nor
// recently retired. DNSPacketConn generates random IDs and ignores response
// IDs, but with many queries in flight 16-bit collisions are frequent enough
// to corrupt correlation. Rewriting to a unique ID per outgoing packet keeps
// outcome accounting (and duplicate suppression) exact. It returns any pending
// targets displaced in the theoretical case that all IDs are occupied.
func (p *poolPacketConn) allocateIDLocked(now time.Time, pd *pendingDNS) []ResolverTarget {
	for id, until := range p.recent {
		if !now.Before(until) {
			delete(p.recent, id)
		}
	}
	start := p.idCounter + 1
	for i := 0; i < 65536; i++ {
		id := start + uint16(i)
		if _, busy := p.pending[id]; busy {
			continue
		}
		if _, recent := p.recent[id]; recent {
			continue
		}
		p.idCounter = id
		pd.id = id
		p.pending[id] = pd
		return nil
	}
	// All IDs are busy or recent; reuse the next slot and release the older
	// reservation so capacity accounting cannot leak.
	p.idCounter = start
	pd.id = start
	var replaced []ResolverTarget
	if old := p.pending[start]; old != nil {
		replaced = append(replaced, old.reserved...)
	}
	delete(p.recent, start)
	p.pending[start] = pd
	return replaced
}

// WriteTo sends one encoded DNS query. The addr argument is the logical tunnel
// resolver address; the policy decides which real resolver sockets receive it.
func (p *poolPacketConn) WriteTo(query []byte, _ net.Addr) (int, error) {
	select {
	case <-p.closed:
		return 0, net.ErrClosed
	default:
	}
	planned := p.policy.PlanQuery(query, int(p.attempt.Add(1)-1))
	targets := make([]*poolTarget, 0, len(planned))
	reserved := make([]ResolverTarget, 0, len(planned))
	skipped := make([]ResolverTarget, 0)
	seen := make(map[string]bool, len(planned))
	for _, t := range planned {
		key := t.Key
		if key == "" {
			key = t.Type + "|" + t.Address
		}
		if seen[key] {
			continue
		}
		seen[key] = true
		pt := p.targets[key]
		if pt == nil {
			skipped = append(skipped, t)
			continue
		}
		targets = append(targets, pt)
		reserved = append(reserved, pt.target)
	}
	for _, t := range skipped {
		// The policy reserved capacity for a target this tunnel did not open
		// (for example after a live resolver edit). Release it immediately.
		p.policy.ReportQuery(t, 0, QueryShadowed)
	}
	if len(targets) == 0 {
		// Smart Pool Only: never fall back to a sequential/single resolver.
		// The caller receives an error and the tunnel retries through the
		// pool policy on the next query.
		return 0, errors.New("smart resolver pool returned no usable target")
	}

	wire := query
	var rewritten []byte
	if len(query) >= 2 {
		rewritten = make([]byte, len(query))
		copy(rewritten, query)
		wire = rewritten
	}
	now := time.Now()
	pd := &pendingDNS{
		sentAt:   now,
		targets:  make([]ResolverTarget, 0, len(targets)),
		reserved: append([]ResolverTarget(nil), reserved...),
	}
	for _, t := range targets {
		pd.targets = append(pd.targets, t.target)
	}
	p.mu.Lock()
	select {
	case <-p.closed:
		p.mu.Unlock()
		for _, t := range reserved {
			p.policy.ReportQuery(t, 0, QueryShadowed)
		}
		return 0, net.ErrClosed
	default:
	}
	replaced := p.allocateIDLocked(now, pd)
	p.mu.Unlock()
	id := pd.id
	if len(rewritten) >= 2 {
		binary.BigEndian.PutUint16(rewritten[:2], id)
	}
	for _, t := range replaced {
		// A displaced (theoretically impossible) pending query loses its
		// reservation; report it so capacity accounting cannot leak.
		p.policy.ReportQuery(t, 0, QueryTimeout)
	}

	written := 0
	var lastErr error
	for _, t := range targets {
		if _, err := t.conn.WriteTo(wire, t.addr); err != nil {
			lastErr = err
			p.removePendingTarget(id, pd, t.target, err)
			continue
		}
		written++
	}
	if written == 0 {
		p.mu.Lock()
		if cur := p.pending[id]; cur == pd {
			delete(p.pending, id)
		}
		p.mu.Unlock()
		if lastErr == nil {
			lastErr = errors.New("resolver pool write failed")
		}
		return 0, lastErr
	}
	return len(query), nil
}

func (p *poolPacketConn) removePendingTarget(id uint16, pd *pendingDNS, target ResolverTarget, err error) {
	removedReserved := false
	p.mu.Lock()
	if cur := p.pending[id]; cur == pd {
		filterTarget := func(list []ResolverTarget) ([]ResolverTarget, bool) {
			filtered := list[:0]
			matched := false
			for _, t := range list {
				if t.Key == target.Key && !matched {
					matched = true
					continue
				}
				filtered = append(filtered, t)
			}
			return filtered, matched
		}
		var matched bool
		cur.targets, matched = filterTarget(cur.targets)
		if matched {
			var reservedMatched bool
			cur.reserved, reservedMatched = filterTarget(cur.reserved)
			removedReserved = reservedMatched
		}
		if len(cur.targets) == 0 {
			delete(p.pending, id)
		}
	}
	p.mu.Unlock()
	if removedReserved {
		p.policy.ReportQuery(target, 0, QueryError)
	}
	emit(p.logf, "debug", "resolver pool write %s: %v", target.Address, err)
}

// ReadFrom returns responses with the single logical resolver address so KCP's
// source-address check accepts replies that came from any pool member.
func (p *poolPacketConn) ReadFrom(b []byte) (int, net.Addr, error) {
	select {
	case <-p.closed:
		return 0, nil, net.ErrClosed
	case pkt := <-p.recvCh:
		n := copy(b, pkt.data)
		return n, p.logicalAddr, nil
	}
}

func (p *poolPacketConn) Close() error {
	p.closeOnce.Do(func() {
		close(p.closed)
		p.cancel()
		for _, t := range p.targets {
			_ = t.conn.Close()
		}
		// Release in-flight capacity reservations held by this session so
		// the shared smart-pool scores do not stay inflated after reconnect.
		var released []ResolverTarget
		p.mu.Lock()
		for id, pd := range p.pending {
			released = append(released, pd.reserved...)
			delete(p.pending, id)
		}
		p.mu.Unlock()
		for _, t := range released {
			p.policy.ReportQuery(t, 0, QueryShadowed)
		}
		done := make(chan struct{})
		go func() {
			p.wg.Wait()
			close(done)
		}()
		select {
		case <-done:
		case <-time.After(2 * time.Second):
		}
	})
	return nil
}

func (p *poolPacketConn) LocalAddr() net.Addr {
	if first := p.targets[p.order[0]]; first != nil {
		return first.conn.LocalAddr()
	}
	return p.logicalAddr
}

// Deadlines are no-ops: DNSPacketConn and KCP do not depend on socket
// deadlines for the pool transport.
func (p *poolPacketConn) SetDeadline(time.Time) error      { return nil }
func (p *poolPacketConn) SetReadDeadline(time.Time) error  { return nil }
func (p *poolPacketConn) SetWriteDeadline(time.Time) error { return nil }
