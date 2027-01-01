package core

// CloneSnapshot is the per-clone telemetry row.
type CloneSnapshot struct {
	ID          string  `json:"id"`
	Name        string  `json:"name"`
	ProfileID   string  `json:"profileId"`
	Domain      string  `json:"domain"`
	State       string  `json:"state"`
	Enabled     bool    `json:"enabled"`
	Priority    int     `json:"priority"`
	Weight      int     `json:"weight"`
	Resolver    string  `json:"resolver"`
	LatencyMs   int64   `json:"latencyMs"`
	TxBytes     int64   `json:"txBytes"`
	RxBytes     int64   `json:"rxBytes"`
	TxBps       float64 `json:"txBps"`
	RxBps       float64 `json:"rxBps"`
	ActiveConns     int64   `json:"activeConns"`
	TotalConns      int64   `json:"totalConns"`
	Failures        int     `json:"failures"`
	FailureStreak   int     `json:"failureStreak"`
	SoftFailures    int     `json:"softFailures"`
	Score           int64   `json:"score"`
	ResolverState   string  `json:"resolverState"`
	ResolverScore   int64   `json:"resolverScore"`
	UdpGwHealth     string  `json:"udpgwHealth"`
	UdpGwLastError  string  `json:"udpgwLastError"`
	UdpGwVerifiedAtMs int64 `json:"udpgwVerifiedAtMs"`
	LastError       string  `json:"lastError"`
	UptimeMs        int64   `json:"uptimeMs"`
	// Smart Pool contribution for clone cards.
	PoolQueries       int64   `json:"poolQueries"`
	PoolCapacityUsage float64 `json:"poolCapacityUsage"`
}

// ResolverSnapshot is the live per-resolver health row.
type ResolverSnapshot struct {
	ID                  string  `json:"id"`
	Name                string  `json:"name"`
	Address             string  `json:"address"`
	Type                string  `json:"type"`
	State               string  `json:"state"`
	RTTMs               int64   `json:"rttMs"`
	Score               int64   `json:"score"`
	SuccessRate         float64 `json:"successRate"`
	Successes           int64   `json:"successes"`
	Failures            int64   `json:"failures"`
	Timeouts            int64   `json:"timeouts"`
	SoftFailures        int64   `json:"softFailures"`
	ConsecutiveFailures int     `json:"consecutiveFailures"`
	Probes              int64   `json:"probes"`
	ActiveClones        int     `json:"activeClones"`
	PreferredClones     int     `json:"preferredClones"`
	LastError           string  `json:"lastError"`
	LastProbeMs         int64   `json:"lastProbeMs"`

	// Smart Resolver Pool telemetry.
	Global         bool    `json:"global"`
	PoolState      string  `json:"poolState"`
	PoolScore      float64 `json:"poolScore"`
	PoolSuccessRate float64 `json:"poolSuccessRate"`
	CapacityQPS    float64 `json:"capacityQps"`
	RecentQPS      float64 `json:"recentQps"`
	Inflight       int     `json:"inflight"`
	PoolQueries    int64   `json:"poolQueries"`
	PoolSuccesses  int64   `json:"poolSuccesses"`
	PoolFailures   int64   `json:"poolFailures"`
	RateLimited    int64   `json:"rateLimited"`
	PoolTimeouts   int64   `json:"poolTimeouts"`
	BackoffUntilMs int64   `json:"backoffUntilMs"`
	CooldownReason string  `json:"cooldownReason"`
}

// SmartPoolSnapshot summarizes the live smart resolver pool for dashboards and
// diagnostics. Backend is one of idle, balancing or backing_off.
type SmartPoolSnapshot struct {
	Enabled             bool   `json:"enabled"`
	Mode                string `json:"mode"`
	Strategy            string `json:"strategy"`
	Backend             string `json:"backend"`
	MaxConcurrent       int    `json:"maxConcurrent"`
	QueryDuplication    int    `json:"queryDuplication"`
	ProbeIntervalSec    int    `json:"probeIntervalSec"`
	DegradedProbeSec    int    `json:"degradedProbeIntervalSec"`
	RecoveryCooldownSec int    `json:"recoveryCooldownSec"`
	Total               int    `json:"total"`
	Active              int    `json:"active"`
	Healthy             int    `json:"healthy"`
	Degraded            int    `json:"degraded"`
	Backoff             int    `json:"backoff"`
	Queries             int64  `json:"queries"`
	Duplicated          int64  `json:"duplicated"`
	RateLimited         int64  `json:"rateLimited"`
	Timeouts            int64  `json:"timeouts"`
	LastDecision        string  `json:"lastDecision"`
	LastDecisionMs      int64   `json:"lastDecisionMs"`
	BestResolver        string  `json:"bestResolver"`
	WorstResolver       string  `json:"worstResolver"`
	BestScore           float64 `json:"bestScore"`
	WorstScore          float64 `json:"worstScore"`
	SharedCandidates    int     `json:"sharedCandidates"`
	Eligible            int     `json:"eligible"`
	Inflight            int     `json:"inflight"`
	PoolMaxConcurrent   int     `json:"poolMaxConcurrent"`
	SharedSource        string  `json:"sharedSource"`
}

// UdpGwSnapshot is the sticky UDP gateway status.
type UdpGwSnapshot struct {
	Enabled         bool   `json:"enabled"`
	Health          string `json:"health"`
	PinnedHealthy   bool   `json:"pinnedHealthy"`
	PinnedCloneID   string `json:"pinnedCloneId"`
	PinnedCloneName string `json:"pinnedCloneName"`
	Datagrams       int64  `json:"datagrams"`
	Failovers       int64  `json:"failovers"`
	ActiveSessions  int    `json:"activeSessions"`
	LocalAddr       string `json:"localAddr"`
	LastError       string `json:"lastError"`
	VerifiedClones  int    `json:"verifiedClones"`
	CandidateClones int    `json:"candidateClones"`
	Clones          []UdpGwCloneSnapshot `json:"clones"`
}

// UdpGwCloneSnapshot reports UDP gateway capability separately from tunnel
// health. Verification is based only on an actual matching UDP reply.
type UdpGwCloneSnapshot struct {
	ID             string `json:"id"`
	Name           string `json:"name"`
	Health         string `json:"health"`
	LastError      string `json:"lastError"`
	VerifiedAtMs   int64  `json:"verifiedAtMs"`
}

// ShareSnapshot reports the live Hotshare listener state without secrets.
type ShareSnapshot struct {
	Enabled     bool   `json:"enabled"`
	Active      bool   `json:"active"`
	Bind        string `json:"bind"`
	Address     string `json:"address"`
	Port        int    `json:"port"`
	HTTPEnabled bool   `json:"httpEnabled"`
	AuthMode    string `json:"authMode"`
	LastError   string `json:"lastError"`
}

// Snapshot is the complete telemetry document polled by Kotlin.
type Snapshot struct {
	Running      bool               `json:"running"`
	Version      string             `json:"version"`
	StartedAtMs  int64              `json:"startedAtMs"`
	Strategy     string             `json:"strategy"`
	SocksAddr    string             `json:"socksAddr"`
	Healthy      int                `json:"healthy"`
	Active       int                `json:"active"`
	Total        int                `json:"total"`
	TotalTxBytes int64              `json:"totalTxBytes"`
	TotalRxBytes int64              `json:"totalRxBytes"`
	TxBps        float64            `json:"txBps"`
	RxBps        float64            `json:"rxBps"`
	ActiveConns  int64              `json:"activeConns"`
	TotalConns   int64              `json:"totalConns"`
	MappedDnsMetadataMisses int64    `json:"mappedDnsMetadataMisses"`
	MappedDnsLastError      string  `json:"mappedDnsLastError"`
	UdpGw        UdpGwSnapshot      `json:"udpgw"`
	Share        ShareSnapshot      `json:"share"`
	Resolvers    []ResolverSnapshot `json:"resolvers"`
	Clones       []CloneSnapshot    `json:"clones"`
	Balancer     BalancerSnapshot   `json:"balancer"`
	SmartPool    SmartPoolSnapshot  `json:"smartPool"`
}
