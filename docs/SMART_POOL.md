# Smart Resolver Pool

This document describes the optional Smart Resolver Pool added to MultDnstt
Mini. It distributes individual DNS queries across healthy resolvers, learns
soft per-resolver rate capacity, backs off from throttled or dead resolvers,
and recovers them through background probes. The existing multi-clone client
architecture remains the primary path: Smart Pool is an opt-in transport and
policy layer, not a replacement for clone lifecycle, SSH, SOCKS, UDPGW or
Hotshare.

## Goals and non-goals

- Spread queries from one tunnel across several resolvers so several
  rate-limited resolvers can add up to more throughput than a single one.
- Adapt automatically to REFUSED/SERVFAIL/HTTP 429-style pressure, silent
  drops and timeouts, and restore capacity when a resolver recovers.
- Keep `VpnService.protect()` on every resolver socket and stay compatible with
  split tunnelling and mapped DNS.
- Use the existing fingerprint/reconcile path so healthy clones keep running
  when only live policy changes.
- Keep UDP as the only implemented resolver transport; DoT/DoH are reserved
  target types for a later phase.

## Architecture

| Component | Role |
| --- | --- |
| `Config.SmartPool` / `Config.Resolvers` | Global policy plus the enabled resolver list used by shared-pool mode |
| `resolverPool` (`go/core/resolvers.go`) | Remains the single source of truth for per-resolver health, lifecycle, probing and smart state |
| `smartResolverState` (`go/core/smart_pool.go`) | Per-resolver capacity, score, recent pressure, in-flight count, credit, backoff/recovery state |
| `smartQueryPolicy` | Adapts one clone/tunnel session to `resolverPool.smartPlan` / `smartReport` |
| `poolPacketConn` (`go/core/dnsttclient/pool.go`) | One protected UDP socket per resolver; plans each outgoing DNS query, rewrites query IDs for exact correlation, suppresses duplicates and reports outcomes |
| Kotlin settings/DTO/UI | Persists policy, maps it into engine JSON, and renders pool telemetry |

### Query path

1. `clone.connect()` asks `resolverPool.smartTransportFor(c)` for the resolver
   targets and `QueryPolicy`. When Smart Pool is disabled, unavailable or has
   no candidates, it returns `nil` and `dnsttclient.Dial` uses the original
   single protected UDP socket path unchanged.
2. `newPoolPacketConn` resolves every target and opens one UDP socket per
   target with the existing `chainSocketControl` hook, which calls
   `VpnService.protect` before optional buffer tuning. Sockets are reused for
   the lifetime of the tunnel.
3. `poolPacketConn.WriteTo` asks the policy for one or more targets, rewrites
   the DNS ID to a unique value that is neither pending nor recently retired
   (upstream `DNSPacketConn` ignores response IDs), writes the query to each
   selected socket and records the pending targets.
4. Each socket has a read loop. Responses must have the QR bit set and must
   come from a target selected for that query. The first valid response wins:
   the winner reports `QuerySuccess` (or `QueryRateLimited` for RCODE 2/5),
   sibling copies report `QueryShadowed` to release their quota without
   penalty, and only the winning response is forwarded to `DNSPacketConn`.
   Responses carry the first target's address as the logical source so KCP's
   source-address check accepts replies from any pool member.
5. A sweep loop expires pending queries after the query timeout and reports
   `QueryTimeout` for every target. Late REFUSED/SERVFAIL replies for a retired
   ID still report `QueryRateLimitSignal`, which applies pressure/backoff
   without double-releasing in-flight quota. Closing a tunnel releases all
   remaining pending reservations as `QueryShadowed` so shared scores do not
   stay inflated after reconnect.

### Scoring and capacity learning

Each resolver keeps:

- EWMA success rate (`ewmaSuccess`) and EWMA RTT (`ewmaRTTMs`).
- Decaying recent timeout and rate-limit pressure (`timeoutsRecent`,
  `rateLimitRecent`, 15 s half-life).
- Learned capacity (`capacityQPS`, initial 10 QPS, clamped 0.5–500), a peak
  value for recovery, a token bucket for soft quota enforcement, and a
  one-second recent dispatch rate (`recentQPS`).
- In-flight query count, totals for queries/successes/failures/rate limits/
  timeouts, consecutive recovery successes and backoff state.

Scoring combines success rate, recent timeout/rate-limit pressure, RTT and
utilisation into a 0–100 `PoolScore`:

- Success rate below 1.0 costs up to 45 points; each recent timeout costs up
  to 8 (capped at 3) and each recent rate-limit signal up to 12 (capped at 2).
- RTT above 50 ms costs up to 20 points; over-capacity load costs up to 10.
- Active backoff costs 60 points; recovering costs 15.

Capacity learning is additive-increase / multiplicative-decrease:

- A rate-limited reply halves capacity (minimum 0.5 QPS), zeroes tokens and
  enters exponential backoff.
- A timeout reduces capacity by 10%; repeated timeouts (at least 3 and
  `ewmaSuccess < 0.6`) enter backoff.
- Write errors reduce success and enter backoff after repeated failures.
- When a resolver is healthy, recently near its learned capacity and not under
  pressure, capacity increases by `12% + 0.25 QPS` at most once per second; an
  under-used resolver that previously backed off slowly regains up to the
  initial capacity.

Health states exposed in telemetry are `unknown`, `healthy`, `degraded`,
`recovering` and `backoff`.

### Strategies and duplication

- `auto` (default): capacity-aware smooth weighted selection with soft token
  quota. Resolvers whose bucket is overdrawn are skipped until every candidate
  is overdrawn, in which case the least-overdrawn resolver is chosen so the
  tunnel never stalls.
- `round_robin`: smooth equal round-robin across the eligible active subset.
- `lowest_latency`: prefers low EWMA RTT, penalising in-flight load, timeouts,
  rate-limit pressure and degraded/recovering/backoff state.
- `weighted`: weighted selection by learned capacity and health without the
  token quota.
- `maxConcurrent` (1–32, default 8) caps the active scored subset per tunnel,
  ranking by state then RTT, while always keeping the clone's preferred
  resolver when possible.
- `queryDuplication` (1–3, default 1) picks the primary target with the chosen
  strategy and up to two additional distinct healthy targets scored by
  `smartNextDistinctLocked`. First valid response wins; siblings are
  `QueryShadowed`. Duplication increases upstream query rate and battery use,
  so default is off (`1`).

### Backoff, probing and recovery

- Backoff delay starts at `recoveryCooldownSec` (5–600 s, default 15) and
  doubles per consecutive entry, capped at 120 s. Rate limits enter backoff
  immediately; timeouts/write errors need repeated pressure.
- Backed-off resolvers are excluded from query selection unless every
  candidate is in backoff (then the least-bad resolver still serves).
- The background probe loop uses `probeIntervalSec` (5–300 s, default 20) and
  accelerates to 5 s while any resolver is degraded/backing off. Smart
  backoff/degraded/recovering states rank first in `probeDue`.
- A successful probe or query while in backoff refreshes RTT/success but does
  not count toward recovery until the cooldown deadline passes. After the
  deadline, `recoverySuccesses` (1–10, default 2) successful probes/queries
  restore the share and lift capacity toward its pre-backoff peak.
- Failed probes increment pressure; two failed probes outside an active
  cooldown re-enter backoff.

## Phased rollout

### Phase 1 — per-clone mini-pool (default)

- Enabled by toggling Smart Pool in Settings; default mode is `per_clone`.
- Candidates are the clone's own resolver list (`CloneConfig.Resolvers`).
  `Resolvers[0]` is the preferred resolver and receives a weight/latency bias
  but no longer carries all queries alone when healthy siblings exist.
- Shared scores from `resolverPool` are still used across clones, so a
  resolver that is rate-limited for one clone is backed off for all of them.
- This phase needs no app-level shared resolver list; behaviour is identical
  to legacy transport whenever the toggle is off.

### Phase 2 — shared pool

- Mode `shared` draws candidates from the top-level enabled resolver list
  (`Config.Resolvers`), which `EngineConfigFactory` populates from enabled,
  supported app resolvers. If that list is empty the pool falls back to all
  configured clone resolvers.
- Adding or removing a shared resolver while the pool is enabled and in
  `shared` mode changes `transportFingerprint`, so tunnels rebuild with the
  matching protected sockets. Per-clone resolver edits remain covered by
  `fingerprintClone`.
- Diagnostics (`uniqueResolvers`) includes shared global resolvers in shared
  mode; top-level resolvers are not added to pool stats or probed when Smart
  Pool is off or in per-clone mode.

### Future transports

`ResolverTarget.Type` and `ResolverConfig.Type` already carry the transport
type. Today only `udp` is accepted by validation and `poolPacketConn`.
Extending DoT/DoH means adding a typed socket/conn abstraction behind
`poolPacketConn`'s target writer while keeping `QueryPolicy`, scoring and
telemetry unchanged.

## Configuration and fingerprinting

Defaults (all fields optional in persisted settings and engine JSON):

| Field | Default | Range / values |
| --- | --- | --- |
| `enabled` | `false` | bool |
| `mode` | `per_clone` | `per_clone`, `shared` |
| `strategy` | `auto` | `auto`, `round_robin`, `lowest_latency`, `weighted` |
| `maxConcurrent` | `8` | 1–32 |
| `queryDuplication` | `1` | 1–3 |
| `probeIntervalSec` | `20` | 5–300 |
| `recoveryCooldownSec` | `15` | 5–600 |
| `recoverySuccesses` | `2` | 1–10 |

Normalization accepts legacy aliases (`global`/`pool` for shared, `rr`,
`latency`/`rtt`, `capacity`, etc.) and clamps out-of-range values in both Go
and Kotlin. Explicit non-UDP top-level resolvers are rejected by Go
validation just like clone resolvers.

Transport fingerprint fields added:

- `SmartPoolEnabled`: toggling the pool rebuilds tunnels to switch between
  legacy and pooled transports.
- `SmartPoolMode`: effective only while enabled; switching per-clone ↔ shared
  changes the socket candidate set.
- `SmartPoolResolvers`: shared resolver keys only while enabled in shared
  mode.

Strategy, maxConcurrent, duplication, probe interval, recovery cooldown and
recovery successes are live policy: changing them updates `resolverPool`
through `syncConfig` without restarting healthy clones.

## Migration and compatibility

- Persisted `AppSettings` gains `smartPool` with defaults that keep the feature
  disabled; older stored JSON decodes with defaults via kotlinx.serialization.
- Existing engine JSON without `smartPool` or top-level `resolvers` parses
  with defaults and no shared resolvers. Existing clone configs and
  fingerprints are unaffected while Smart Pool is disabled.
- When disabled, `smartTransportFor` returns nil and `engineSnapshot` reports
  `smartPool.enabled=false`, `backend="disabled"`; legacy resolver selection,
  socket protection, diagnostics and health checks are unchanged.
- All existing `resolverPool` health scoring, cooldowns and probe scheduling
  remain; smart state is additive and only alters selection when enabled.

## Telemetry and UI

Engine snapshot JSON gains:

- Top-level `smartPool`: `enabled`, `mode`, `strategy`, `backend`
  (`disabled`, `idle`, `balancing`, `backing_off`), policy values, counts
  (`total`, `active`, `healthy`, `degraded`, `backoff`), totals (`queries`,
  `duplicated`, `rateLimited`, `timeouts`), `lastDecision` and
  `lastDecisionMs`. Decision strings are throttled to avoid per-query string
  churn.
- Per-resolver fields on existing `resolvers`: `global`, `poolState`,
  `poolScore`, `capacityQps`, `recentQps`, `poolQueries`, `poolSuccesses`,
  `poolFailures`, `rateLimited`, `poolTimeouts`, `backoffUntilMs`,
  `cooldownReason`.

Kotlin mirrors these in `SmartPoolSnapshot` / `ResolverSnapshot`; UI additions:

- **Settings → Smart Resolver Pool**: enable switch, mode/strategy chips,
  numeric fields for max concurrent, duplication, probe interval, recovery
  cooldown and recovery successes, explanatory text, Apply/Discard, all
  clamped before persistence.
- **Dashboard**: conditional pool card when enabled (or pending engine start)
  with backend chip, active/total pool size, healthy/degraded/backoff counts,
  queries/duplicated, rate-limited/timeouts, policy summary and last decision.
- **Diagnostics**: Smart Pool summary card plus per-resolver pool state chip,
  score, capacity, recent QPS, query/rate-limit/timeout counts and backoff
  reason.
- **Resolvers**: per-resolver smart telemetry line when the pool is enabled;
  global markers shown in Diagnostics.

State chips/colors cover `balancing`, `backoff`, `recovering`, `backing_off`
and `idle`.

## Performance and battery considerations

- Disabled Smart Pool adds zero sockets, probes and query overhead; disabled
  top-level resolvers are excluded from pool stats and diagnostics probes.
- Enabled pools open one UDP socket per candidate (capped at 64 in the
  transport) and reuse it for the tunnel lifetime; no per-query socket or
  goroutine creation occurs. The query path is a mutex-protected map lookup
  and bucket update.
- Default duplication is 1; higher duplication multiplies upstream query
  traffic and should be used deliberately on metered/battery-constrained
  devices. The UI states this.
- Background probes share the existing probe loop with configurable cadence
  and only accelerate to 5 s while a resolver is unhealthy.
- Retired DNS IDs are remembered for 2 s in a bounded map and lazily pruned;
  pending reservations are released on timeout, write error, sibling success
  and tunnel close to keep accounting bounded across reconnects.
- 16-bit DNS ID rewriting prevents collisions under large in-flight windows
  while remaining transparent because the upstream `DNSPacketConn` ignores
  response IDs.

## Validation status

Local builds/tests are intentionally not run in this workspace; compilation
and final artifact validation happen in GitHub Actions
(`.github/workflows/build-debug.yml`, `.github/workflows/release.yml`).
Unit tests were added under `go/core/smart_pool_test.go` (config
normalization/fingerprinting, strategies, duplication, eligibility,
backoff/capacity/recovery, probes, shared mode, snapshot JSON) and
`go/core/dnsttclient/pool_test.go` (protected socket creation, duplicate
first-response-wins handling, rate-limit classification, timeout sweep,
close-time reservation release, skipped target release).
