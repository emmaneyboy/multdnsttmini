# Smart Resolver Pool — Smart Pool Only

> **This build is Smart Pool Only.** The Smart Resolver Pool is the single
> source of truth for all DNS query distribution. There is no legacy
> single-preferred-resolver sticky mode, no sequential fallback loop, no
> quick probe-on-connect picker, and no UI or setting that can disable,
> bypass, or override the pool. Resolver candidates may be **UDP, DoT or DoH**
> and all three are scheduled by the same pool policy.

Smart Pool Only applies to **resolver** selection for the dnstt transport.
Clone selection for TCP/UDP proxying (SSH/SOCKS/udpgw) remains the separate
clone balancer described in `docs/ARCHITECTURE.md`.

## 1. Architecture — one query path

```
DNS query (KCP / dnstt DNSPacketConn)
        │
        ▼
poolPacketConn.WriteTo()
        │  policy.PlanQuery(query, attempt)
        ▼
smartQueryPolicy
        │  smartPlan({cloneId, assigned profile resolvers})
        ▼
resolverPool (single source of truth)
  ├─ per_clone mode: clone's profile resolver list
  └─ shared mode:   enabled global resolver list
        │
        ├─ eligibility: exclude backoff (all-backoff → least-bad score)
        ├─ per-resolver in-flight cap (maxConcurrent queries/resolver)
        ├─ score + strategy: auto | round_robin | lowest_latency | weighted
        ├─ capacity learning: AIMD / rate-limit aware / token bucket
        └─ duplication: 1–3 distinct targets, first valid answer wins
        │
        ▼
poolPacketConn  ── one long-lived protected transport per resolver ──▶ DNS
                   ├─ UDP: protected UDP socket
                   ├─ DoT: TLS stream (length-prefixed DNS, RFC 7858)
                   └─ DoH: HTTPS POST (application/dns-message, RFC 8484)
        ▲
        │ first valid reply wins; duplicate siblings shadowed; timeouts swept
        ▼
smartReport(target, rtt, outcome) ──▶ capacity, backoff, recovery, telemetry
        ▲
background probe loop ── health/degraded interval ──▶ appends pool probes

LEGACY PATHS (permanently disabled in this build)
  ✗ CloneConfig.resolverFor(attempt) sequential/reconnect rotation
  ✗ resolverPool.choose / quickChoose single preferred resolver
  ✗ Engine.pickResolver + QuickProbeOnConnect
  ✗ dnsttclient.Dial single UDP socket fallback
  ✗ poolPacketConn round-robin safety net when PlanQuery returns nothing
```

`clone.connect()` calls `resolverPool.smartTransportFor(c)` and requires a
non-empty target list plus a `QueryPolicy`. With no candidates the dial fails;
it never opens a legacy socket. `dnsttclient.Dial` returns a permanent error
if called without pool config (`legacyResolverSelectionEnabled = false`).

## 2. Features in this build

| Feature | Status |
| --- | --- |
| Smart Resolver Pool always on | Enabled by default and forced in Go normalization; no off switch |
| Per-clone mode (default) | Candidates = each clone's own profile resolver list |
| Shared mode | Candidates = enabled global resolver list (seeded from app resolvers) |
| Strategies | `auto`, `round_robin`, `lowest_latency`, `weighted` |
| Capacity learning | AIMD: additive increase, multiplicative decrease on rate limits/timeouts; configurable initial/min/max QPS |
| Query duplication | 1–3 distinct resolvers; first valid answer wins with sibling shadowing |
| Backoff + recovery | REFUSED/SERVFAIL/timeout/probe failure backoff; cooldown + required successes |
| Background probing | Single pool probe loop; healthy and degraded intervals are configurable |
| Long-lived protected resolver transports | One UDP/DoT/DoH transport per candidate resolver per tunnel, opened via `VpnService.protect` |
| Live telemetry | Pool state, active/total, best/worst, per-resolver score/capacity/RTT/success/in-flight/backoff |
| Legacy preferred/fallback selection | Removed / permanently disabled |
| Quick resolver probe on connect | Removed |
| Manual force-resolver / shuffle override | Removed from UI and ViewModel |
| Resolver reorder to override pool | Removed from UI and ViewModel |
| Manual resolver re-probe buttons | Removed; pool background probes are authoritative |
| Resolver transports in pool | UDP, DoT (RFC 7858), DoH (RFC 8484), including uTLS camouflage for DoT/DoH |

### Soft preference, never sticky

In `per_clone` mode `CloneConfig.Resolvers[0]` is used only as a soft scoring
bias (weight/latency multiplier and a small auto-quota tie-breaker). It is not
force-injected into the candidate subset and never receives queries outside
pool scoring. In `shared` mode no profile preference is used.

## 3. Configuration surface

Settings → **Smart Resolver Pool** is the only section for resolver behaviour.

| Field (JSON) | Default | Range / values | Restart effect |
| --- | --- | --- | --- |
| `enabled` | `true` (forced) | Always forced `true` by Go `normalize()` | Kept in wire format for old documents only |
| `mode` | `per_clone` | `per_clone`, `shared` | Recycles clones (transport fingerprint) |
| `strategy` | `auto` | `auto`, `round_robin`, `lowest_latency`, `weighted` | Live |
| `maxConcurrent` | `8` | 1–32 | Live; per-resolver in-flight query cap |
| `queryDuplication` | `1` | 1–3 | Live |
| `initialCapacityQps` | `10` | 0.1–100000 (clamped between min/max) | Live |
| `minCapacityQps` | `2` | 0.1–100000 | Live |
| `maxCapacityQps` | `500` | min–100000 | Live |
| `probeIntervalSec` | `20` | 5–300 | Live |
| `degradedProbeIntervalSec` | `5` | 5–300 | Live |
| `recoveryCooldownSec` | `15` | 5–600 | Live |
| `recoverySuccesses` | `2` | 1–10 | Live |

Other resolver-selection knobs removed from settings/config: Smart Pool enable
toggle, `quickResolverProbe` / `quickProbeOnConnect`, manual shuffle/force
resolver, resolver reorder, and per-clone static priority lists overriding pool
decisions. Old persisted JSON containing those fields still decodes because
unknown JSON fields are ignored.

Shared mode transport fingerprint includes the global resolver key list;
per-clone mode does not. Changing capacity/probe/recovery/strategy fields is
live and never recycles healthy clones.

## 4. Strategies, capacity, backoff and recovery

- **auto (default)**: capacity-aware smooth weighted selection with soft token
  quota. Overdrawn resolvers are skipped until all are overdrawn, then the
  least-overdrawn resolver is chosen so the tunnel never stalls.
- **round_robin**: smooth equal round-robin over eligible candidates.
- **lowest_latency**: lowest EWMA RTT with penalties for in-flight load,
  timeout/rate-limit pressure, degraded/recovering/backoff state.
- **weighted**: learned capacity × health (× latency in auto), no hard quota.
- **maxConcurrent** limits concurrent in-flight queries per resolver; saturated
  resolvers are skipped while others have room, and if every resolver is
  saturated all remain eligible so the least-loaded is still served.
- **Backoff**: `recoveryCooldownSec` base with exponential increase per
  consecutive entry (capped at 30 s). REFUSED/SERVFAIL and repeated
  timeouts/write errors enter backoff; backed-off resolvers are excluded from
  normal selection.
- **All-backoff fallback**: when every candidate is in backoff the pool selects
  the highest pool score / earliest-ending backoff resolver (least-bad), so
  there is never a total stall.
- **Recovery**: successful queries or background probes do not count toward
  recovery until the cooldown elapses; then `recoverySuccesses` consecutive
  successes restore capacity toward the pre-backoff peak and clear backoff.
- **Probing**: one background loop uses `probeIntervalSec` while healthy and
  `degradedProbeIntervalSec` while any resolver is degraded/recovering/backoff.
  Probe failures and successes feed the same smart pool state.
- **First valid answer wins**: duplicate targets release as `QueryShadowed`
  without penalty; late REFUSED/SERVFAIL on a retired ID still reports a
  rate-limit signal without double-releasing quota; timeout sweep reports
  `QueryTimeout` for every reserved target.

## 5. Telemetry and UI

### Dashboard (always shown)

- Pool state chip: **Balancing** | **Backing off** | **Idle** (from
  `smartPool.backend` = `balancing` | `backing_off` | `idle`).
- **Active / Total** (`active/total`).
- Healthy / degraded / backoff counts, queries, duplication, rate-limit and
  timeout totals, policy summary and last decision.
- Best and worst resolver summary with pool scores (`bestResolver`,
  `worstResolver`, `bestScore`, `worstScore`).
- Clone preview shows pool queries and capacity usage per clone.

### Clone cards

- Pool candidates from the clone's profile assignment.
- Pool contribution: queries served (`poolQueries`) and current capacity usage
  (`poolCapacityUsage`, 0–100%, based on candidate resolvers' recent QPS +
  in-flight load relative to learned capacity).
- No Shuffle resolver button and no single-preferred-resolver legacy line.

### Diagnostics

- Smart Pool card: mode, strategy, state, active/total, best/worst, queries,
  pressure, policy (duplication, per-resolver in-flight cap, healthy/degraded
  probe intervals, recovery cooldown).
- Full per-resolver table/list with pool state chip, pool score, capacity QPS,
  recent QPS, RTT, success % (pool success rate), in-flight count, backoff
  remaining timer, cooldown reason, last error, and query/success/failure/
  rate-limit/timeout counters.
- Re-probe button removed; pool background probes are the single health system.
- `ResolverSnapshot` JSON additions: `poolSuccessRate`, `inflight`.
- `SmartPoolSnapshot` JSON additions: `degradedProbeIntervalSec`,
  `bestResolver`, `worstResolver`, `bestScore`, `worstScore`.
- `CloneSnapshot` JSON additions: `poolQueries`, `poolCapacityUsage`.

### Settings

- Smart Resolver Pool card is always expanded by default, has no enable switch,
  and exposes exactly: mode, strategy, max concurrent queries per resolver,
  query duplication, initial/min/max capacity QPS, healthy/degraded probe
  intervals, recovery cooldown, recovery successes, Apply/Discard.

## 6. Exact files and functions deleted or neutralised

| File | Function / field | Change |
| --- | --- | --- |
| `go/core/config.go` | `Config.QuickProbeOnConnect` | Deleted |
| `go/core/config.go` | `CloneConfig.resolverFor` | Deleted |
| `go/core/config.go` | `SmartPoolConfig.normalize` | Forces `Enabled = true`; normalizes new capacity/probe fields |
| `go/core/config.go` | `effectiveSmartPoolMode`, `effectiveSmartPoolResolvers`, `transportFingerprint` | No enabled gate; mode/resolver set always fingerprint when relevant |
| `go/core/engine.go` | `Engine.pickResolver` | Deleted; all dials use `smartTransportFor` |
| `go/core/clone.go` | `clone.connect` resolver pick | Removed `pickResolver`/legacy record calls; requires pool targets + policy; session uses `smart-pool` label |
| `go/core/clone.go` | `clone.attempt` | Removed (sequential attempt rotation) |
| `go/core/resolvers.go` | `resolverPool.choose` | Deleted |
| `go/core/resolvers.go` | `resolverPool.quickChoose` | Deleted |
| `go/core/resolvers.go` | `resolverJitter` | Deleted |
| `go/core/resolvers.go` | legacy `smartCfg.Enabled` gates | Pool state/probes always active; `syncConfig` normalizes SmartPool config |
| `go/core/smart_pool.go` | `smartRankCandidatesLocked` | No forced preferred-resolver injection; now enforces per-resolver in-flight cap |
| `go/core/smart_pool.go` | `smartSnapshot` | Always enabled; mode-aware totals; best/worst summary; no `disabled` backend |
| `go/core/smart_pool.go` | capacity constants | Replaced by configurable initial/min/max helpers |
| `go/core/dnsttclient/client.go` | `Dial` single-socket fallback | Guarded by permanent `legacyResolverSelectionEnabled = false`; returns error |
| `go/core/dnsttclient/pool.go` | `poolPacketConn` round-robin safety net + `rr` field | Deleted; `WriteTo` errors when policy returns no usable target |
| `go/core/ping.go` | `uniqueResolvers` enabled gate | Removed; shared mode includes globals |
| `app/.../Models.kt` | `SmartPoolSettings.enabled`, `AppSettings.quickResolverProbe` | Deleted; new Smart Pool fields added |
| `app/.../EngineDtos.kt` | `EngineSmartPool`, snapshots | Enabled forced true; capacity/probe/telemetry fields added; `quickProbeOnConnect` removed |
| `app/.../EngineConfigFactory.kt` | SmartPool mapping | Always `enabled = true`; new fields clamped |
| `app/.../MainViewModel.kt` | `reshuffleCloneResolver`, `distributedResolverPicks`, `preferredResolverOrder`, `moveResolver`, `reprobeResolvers`, `resolversProbing` | Deleted |
| `app/.../SettingsScreen.kt` | Enable Smart Pool switch, Quick resolver probe switch | Deleted; Smart Pool card expanded with new fields and always-on explanation |
| `app/.../DashboardScreen.kt` | Conditional Smart Pool card | Always shown; chip/active-total/best-worst/clone contribution |
| `app/.../ClonesScreen.kt` | Shuffle resolver button, legacy resolver health line | Deleted; pool contribution shown |
| `app/.../ResolversScreen.kt` | Re-probe button, move up/down ordering | Deleted; pool telemetry always shown |
| `app/.../DiagnosticsScreen.kt` | Re-probe button, legacy resolver health card | Deleted/replaced by full pool per-resolver table |

`legacyResolverSelectionEnabled = false` in `go/core/config.go` and
`go/core/dnsttclient/client.go` are permanent constants for this build.

## 7. Compatibility

- Profile and clone JSON layout is unchanged.
- Old settings containing `smartPool.enabled=false` or
  `quickResolverProbe` decode cleanly (unknown fields ignored in Kotlin; Go
  normalization forces `Enabled=true` and ignores removed fields).
- Old engine JSON without new Smart Pool fields receives defaults
  (initial 10, min 2, max 500, healthy probe 20 s, degraded probe 5 s).
- Clone fingerprints change only when clone fields change; Smart Pool policy
  fields are live except `mode` (and shared resolver set in shared mode), which
  continue to be covered by `transportFingerprint`.
- `resolverPool.syncConfig` normalizes the Smart Pool config, so tests and
  embedded callers constructing a zero-value `Config` still get an always-on
  pool with safe defaults.

## 8. Test plan

### Automated (Go, CI)

Existing suites updated/kept:
- `go/core/smart_pool_test.go`: defaults/normalization/forced enabled, new
  capacity/probe fields, fingerprint live-vs-restart rules, strategy
  distribution, duplication/eligibility, all-backoff, capacity/recovery,
  timeouts/probe recovery, per-clone/shared transport, snapshot JSON fields,
  best/worst and clone contribution.
- New tests:
  - `TestSmartPoolPerResolverInFlightCap`: saturated resolver skipped, second
    query uses the other resolver.
  - `TestSmartPoolAllBackoffSelectsLeastBad`: all resolvers in backoff, pool
    picks the highest-scoring/least-bad resolver even under round-robin.
  - `TestSmartPoolCloneContributionAndBestWorstSnapshot`: per-clone query count
    and capacity usage; best/worst resolver populated; best score ≥ worst.
  - `TestPoolPacketConnNeverFallsBackWhenPolicyReturnsNoTarget`: `WriteTo`
    errors when `PlanQuery` returns nil; no packet/outcome.
  - `TestDialRejectsLegacySingleResolverPath`: `dnsttclient.Dial` without pool
    targets/policy returns the permanent legacy-disabled error.
  - `go/core/config_test.go`: UDP/DoT/DoH resolver types accepted and
    normalized (default ports 53/853, DoH https:// prefix), unsupported types
    rejected, `utls` default and transport fingerprint change.
- `go/core/dnsttclient/pool_test.go`: protected sockets, duplicate shadowing,
  first-answer-wins, rate-limit classification, timeout sweep, close release,
  skipped target release.
- Preserve existing `health_test.go`, `clone_test.go`, `config_test.go`,
  `balancer_test.go` suites.

### Guarantee verification checklist

| Guarantee | Test / check |
| --- | --- |
| No query leaves pool path | `clone.connect` returns error without `smartTransportFor` targets/policy; `dnsttclient.Dial` rejects non-pool calls; `poolPacketConn` errors when policy gives no target; code search finds no `pickResolver`/`choose`/`quickChoose`/`resolverFor` |
| Backoff exclusion | Unit: backed-off resolver never selected while healthy sibling exists (duplication/eligibility test) |
| Backoff recovery | Unit: successes during active cooldown do not restore; after cooldown deadline `recoverySuccesses` thresholds restore capacity/backoff state |
| All-backoff no stall | Unit: all-backoff picks least-bad resolver; `smartSnapshot` reports `backing_off` |
| Active/total + balancing state | Unit: queries increment `queries`, active/total counts candidates, backend transitions `idle` → `balancing`; under rate-limit pressure with one usable resolver backend stays `balancing`, with all backed off becomes `backing_off` |
| Rate-limit capacity cut | Unit: `QueryRateLimited` increments `rateLimited`, reduces capacity toward configured min, enters backoff after threshold; burst does not escalate beyond one cooldown |
| Duplication/shadowing | Unit: two targets, first response reports success, sibling `QueryShadowed`; second duplicate response suppressed |
| Shared mode candidates | Unit: shared pool opens/plans only global enabled resolvers; per-clone uses assigned list |
| Soft preference only | Unit: preferred resolver appears in scoring bias, not force-included after saturation/backoff |
| Clone contribution | Unit + snapshot JSON: `poolQueries`, `poolCapacityUsage` present and bounded; `poolSuccessRate`, `inflight` present |

### On-device manual test (no local build)

1. Build debug APK in CI; install; configure 2+ UDP resolvers in a profile,
   spawn 2 clones, connect.
2. Dashboard always shows Smart Resolver Pool chip, active/total, best/worst.
3. Generate load; confirm chip shows **Balancing**, active/total is `n/n`,
   per-resolver in-flight never exceeds configured max concurrent unless all
   resolvers are saturated.
4. Add a UDP resolver that returns REFUSED/SERVFAIL (or blackhole one);
   confirm its capacity drops, backoff timer appears in Diagnostics, queries
   continue via healthy resolvers, and it recovers after cooldown + required
   probe successes.
5. Blackhole/rate-limit every resolver; confirm chip shows **Backing off** and
   queries still use the least-bad resolver (no total stall); restore one and
   confirm recovery.
6. Set duplication 2; confirm roughly doubled upstream query rate and no
   duplicate forwarding/double counting of in-flight after first reply.
7. Verify Settings has no Smart Pool enable switch, no quick resolver probe,
   no shuffle/force/reorder controls; clone cards show pool queries and
   capacity usage.
8. Verify old persisted settings/profile/clone data still loads and connects.

## 9. Performance and battery notes

- One long-lived protected transport per candidate resolver per tunnel
  (UDP socket, DoT TLS stream or DoH HTTP transport; capped at 64 targets); no
  per-query socket/goroutine allocation.
- The hot path is mutex-protected map lookup, capacity bucket update and
  throttled decision logging.
- Default duplication is 1; raising it multiplies upstream query traffic.
- Single pool probe loop replaces duplicate quick-probe/health systems.
- Retired DNS IDs are bounded and lazily pruned; reservations release on
  timeout, write error, shadowing and tunnel close.

## 10. Resolver transports — UDP, DoT and DoH

All three resolver types are accepted by configuration validation and opened
as long-lived protected pool targets:

- **UDP** (`type=udp`, default `:53`): one protected UDP socket per target.
- **DoT** (`type=dot`, default `:853`): upstream `TLSPacketConn` with
  length-prefixed DNS over a reconnecting TLS stream (RFC 7858).
- **DoH** (`type=doh`, full URL, default `https://` prefix): upstream
  `HTTPPacketConn` sending `application/dns-message` POST requests (RFC 8484)
  through either standard Go TLS or the uTLS round tripper.

The `utls` setting (`default` uTLS distribution or `none` standard Go TLS) is
part of `transportFingerprint`, so changing TLS camouflage recycles clones.
Every TCP/TLS socket uses the same `VpnService.protect` control hook and
`TCP_NODELAY`/buffer tuning as the rest of the engine. DoT/DoH responses and
failures flow through the same `poolPacketConn` ID rewriting, duplication,
shadowing, timeout sweep and smart-pool backoff telemetry as UDP.

`ResolverEntry.isSupportedResolver()` accepts `udp`, `dot` and `doh`;
Cloudflare DoT/DoH presets are available alongside the UDP presets, and the
Resolver dialog exposes a UDP/DoT/DoH protocol selector. Background resolver
probes perform a protected UDP DNS exchange for UDP and a protected TLS
reachability check for DoT/DoH.
