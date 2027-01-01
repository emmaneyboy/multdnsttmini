package dnsttclient

import (
	"context"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"net"
	"strings"
	"sync"
	"sync/atomic"
	"syscall"
	"time"
)

// ResolverTarget identifies one resolver that can carry DNS queries for a
// tunnel. A single tunnel keeps one UDP socket per target and asks the
// QueryPolicy which targets should receive each query.
type ResolverTarget struct {
	Key     string
	Type    string
	Address string
	CloneID string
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

// AdaptiveHedgePolicy selects a backup only after the primary has had time to
// respond. Policies opt in when they can safely reserve a distinct target.
type AdaptiveHedgePolicy interface {
	HedgeAfter(primary ResolverTarget) time.Duration
	PlanHedge(query []byte, used []ResolverTarget) []ResolverTarget
}

type ContextQueryPolicy interface {
	PlanQueryContext(context.Context, []byte, int) []ResolverTarget
}

const (
	defaultQueryTimeout = 2500 * time.Millisecond
	MaxPoolTargets      = 64
	// poolRecentTTL suppresses the second copy of a duplicated query and late
	// replies for an ID that has just been retired. New queries never reuse an
	// ID in this window.
	poolRecentTTL = 2 * time.Second
)

type poolTarget struct {
	target ResolverTarget
	addr   *net.UDPAddr
	conn   net.PacketConn
}

type receivedDNS struct {
	data []byte
	key  string
}

type pendingDNS struct {
	id        uint16
	sentAt    time.Time
	targets   []ResolverTarget
	attempted []ResolverTarget
	query     []byte
	hedgeAt   time.Time
	hedge      AdaptiveHedgePolicy
	hedgeBusy  bool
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
// across several protected UDP resolver sockets. Every socket is opened with
// the caller's protect control hook.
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
	// late marks retired IDs that timed out and have not been answered, so a
	// slow reply is still delivered once.
	late map[uint16]bool
}

func newPoolPacketConn(ctx context.Context, opts Options, control func(network, address string, c syscall.RawConn) error) (*poolPacketConn, *net.UDPAddr, error) {
	if opts.QueryPolicy == nil {
		return nil, nil, errors.New("multi-resolver transport requires a query policy")
	}
	if len(opts.Resolvers) == 0 {
		return nil, nil, errors.New("no resolvers for multi-resolver transport")
	}
	// ctx bounds only the dial: the caller cancels it once the tunnel is up.
	// The pool lives until Close.
	poolCtx, cancel := context.WithCancel(context.WithoutCancel(ctx))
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
		late:         make(map[uint16]bool),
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
	for _, target := range opts.Resolvers {
		if len(pc.targets) >= MaxPoolTargets {
			break
		}
		if !strings.EqualFold(strings.TrimSpace(target.Type), "udp") {
			if target.Type == "" {
				target.Type = "udp"
			} else {
				skip(target.Address, fmt.Errorf("unsupported resolver type %q in pool", target.Type))
				continue
			}
		}
		key := target.Key
		if key == "" {
			key = target.Type + "|" + target.Address
			target.Key = key
		}
		if _, exists := pc.targets[key]; exists {
			continue
		}
		lookupCtx, lookupCancel := context.WithTimeout(ctx, 3*time.Second)
		addr, err := resolveUDPAddr(lookupCtx, opts.Resolver, target.Address)
		lookupCancel()
		if err != nil {
			skip(target.Address, err)
			continue
		}
		var lc net.ListenConfig
		lc.Control = control
		conn, err := lc.ListenPacket(poolCtx, "udp", ":0")
		if err != nil {
			skip(target.Address, fmt.Errorf("open udp resolver socket: %w", err))
			continue
		}
		tuneUDPBuffers(conn, opts)
		pc.targets[key] = &poolTarget{target: target, addr: addr, conn: conn}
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
	var selected ResolverTarget
	selectedReserved := false
	if pd != nil {
		member := false
		for _, t := range pd.targets {
			if t.Key == from.Key {
				member = true
				selected = t
				break
			}
		}
		if !member {
			// A response from a socket that was not selected for this query
			// cannot complete it. Ignoring it avoids cross-target mixups.
			p.mu.Unlock()
			return
		}
		selectedReserved = pd.isReserved(from.Key)
		if pd.hedge == nil || (rcode != 2 && rcode != 5) {
			delete(p.pending, id)
			p.recent[id] = now.Add(poolRecentTTL)
		} else {
			pd.targets = removeTarget(pd.targets, from.Key)
			pd.reserved = removeTarget(pd.reserved, from.Key)
			pd.hedgeAt = now
		}
	}
	seenRecent, late := false, false
	if pd == nil {
		if until, ok := p.recent[id]; ok {
			if now.Before(until) {
				seenRecent = true
				if p.late[id] && rcode != 2 && rcode != 5 {
					late = true
					delete(p.late, id)
				}
			} else {
				delete(p.recent, id)
				delete(p.late, id)
			}
		}
	}
	p.mu.Unlock()

	if pd != nil {
		rtt := now.Sub(pd.sentAt)
		if rcode == 2 || rcode == 5 { // SERVFAIL or REFUSED => rate-limit signal
			if selectedReserved {
				p.policy.ReportQuery(selected, rtt, QueryRateLimited)
			}
			if pd.hedge == nil {
				p.releaseShadowed(pd, from)
				return
			}
			return
		}
		if selectedReserved {
			p.policy.ReportQuery(selected, rtt, QuerySuccess)
		}
		p.releaseShadowed(pd, from)
		// A valid response continues below and is forwarded to DNSPacketConn.
	} else if seenRecent && !late {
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

func removeTarget(targets []ResolverTarget, key string) []ResolverTarget {
	filtered := targets[:0]
	for _, target := range targets {
		if target.Key != key {
			filtered = append(filtered, target)
		}
	}
	return filtered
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
			var hedges []*pendingDNS
			p.mu.Lock()
			for id, pd := range p.pending {
				if now.Sub(pd.sentAt) >= p.queryTimeout {
					delete(p.pending, id)
					p.recent[id] = now.Add(poolRecentTTL)
					p.late[id] = true
					expired = append(expired, pd.reserved)
					continue
				}
				if pd.hedge != nil && !pd.hedgeAt.IsZero() && !now.Before(pd.hedgeAt) && !pd.hedgeBusy {
					pd.hedgeBusy = true
					hedges = append(hedges, pd)
				}
			}
			for id, until := range p.recent {
				if !now.Before(until) {
					delete(p.recent, id)
					delete(p.late, id)
				}
			}
			p.mu.Unlock()
			for _, targets := range expired {
				for _, t := range targets {
					p.policy.ReportQuery(t, 0, QueryTimeout)
				}
			}
			for _, pd := range hedges {
				go p.launchHedge(pd)
			}
		}
	}
}

func (p *poolPacketConn) launchHedge(pd *pendingDNS) {
	p.mu.Lock()
	current := p.pending[pd.id] == pd
	used := append([]ResolverTarget(nil), pd.attempted...)
	query := append([]byte(nil), pd.query...)
	p.mu.Unlock()
	if !current {
		return
	}

	planned := pd.hedge.PlanHedge(query, used)
	if len(planned) == 0 {
		p.mu.Lock()
		if p.pending[pd.id] == pd {
			pd.hedgeAt = time.Time{}
			pd.hedgeBusy = false
		}
		p.mu.Unlock()
		return
	}

	target := planned[0]
	p.mu.Lock()
	if p.pending[pd.id] != pd {
		p.mu.Unlock()
		p.policy.ReportQuery(target, 0, QueryShadowed)
		return
	}
	var pt *poolTarget
	for _, existing := range pd.attempted {
		if existing.Key == target.Key {
			p.mu.Unlock()
			p.policy.ReportQuery(target, 0, QueryShadowed)
			return
		}
	}
	pt = p.targets[target.Key]
	if pt == nil {
		pd.hedgeAt = time.Time{}
		pd.hedgeBusy = false
		p.mu.Unlock()
		p.policy.ReportQuery(target, 0, QueryShadowed)
		return
	}
	pd.targets = append(pd.targets, target)
	pd.reserved = append(pd.reserved, target)
	pd.attempted = append(pd.attempted, target)
	delay := pd.hedge.HedgeAfter(pd.attempted[0])
	if delay <= 0 {
		delay = 250 * time.Millisecond
	}
	pd.hedgeAt = time.Now().Add(delay)
	pd.hedgeBusy = false
	_, err := pt.conn.WriteTo(query, pt.addr)
	p.mu.Unlock()
	if err != nil {
		p.removePendingTarget(pd.id, pd, target, err)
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
		delete(p.late, id)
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
	delete(p.late, start)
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
	attempt := int(p.attempt.Add(1) - 1)
	var planned []ResolverTarget
	if policy, ok := p.policy.(ContextQueryPolicy); ok {
		planned = policy.PlanQueryContext(p.ctx, query, attempt)
	} else {
		planned = p.policy.PlanQuery(query, attempt)
	}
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
		reserved = append(reserved, t)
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
		query:    append([]byte(nil), wire...),
	}
	for i := range targets {
		pd.targets = append(pd.targets, reserved[i])
	}
	for _, t := range reserved {
		pd.attempted = append(pd.attempted, t)
	}
	if len(reserved) == 1 {
		if hedge, ok := p.policy.(AdaptiveHedgePolicy); ok {
			if delay := hedge.HedgeAfter(reserved[0]); delay > 0 {
				pd.hedge = hedge
				pd.hedgeAt = now.Add(delay)
			}
		}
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
	id := pd.id
	// Rewrite under the lock: a hedge may read pd.query as soon as it is free.
	if len(rewritten) >= 2 {
		binary.BigEndian.PutUint16(rewritten[:2], id)
		copy(pd.query, rewritten)
	}
	p.mu.Unlock()
	for _, t := range replaced {
		// A displaced (theoretically impossible) pending query loses its
		// reservation; report it so capacity accounting cannot leak.
		p.policy.ReportQuery(t, 0, QueryTimeout)
	}

	written := 0
	var lastErr error
	for i, t := range targets {
		if _, err := t.conn.WriteTo(wire, t.addr); err != nil {
			lastErr = err
			p.removePendingTarget(id, pd, reserved[i], err)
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
		if len(cur.targets) == 0 && cur.hedge == nil {
			delete(p.pending, id)
		} else if cur.hedge != nil {
			cur.hedgeAt = time.Now()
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
