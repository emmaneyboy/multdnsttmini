use serde::{Deserialize, Serialize};

use crate::balancer::BalancerSnapshot;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CloneSnapshot {
    pub id: String,
    pub name: String,
    pub profile_id: String,
    pub domain: String,
    pub state: String,
    pub enabled: bool,
    pub priority: i64,
    pub weight: i64,
    pub resolver: String,
    pub latency_ms: i64,
    pub tx_bytes: i64,
    pub rx_bytes: i64,
    pub tx_bps: f64,
    pub rx_bps: f64,
    pub active_conns: i64,
    pub total_conns: i64,
    pub failures: i64,
    pub failure_streak: i64,
    pub soft_failures: i64,
    pub score: i64,
    pub resolver_state: String,
    pub resolver_score: i64,
    pub udpgw_health: String,
    pub udpgw_last_error: String,
    pub udpgw_verified_at_ms: i64,
    pub last_error: String,
    pub uptime_ms: i64,
    pub pool_queries: i64,
    pub pool_capacity_usage: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ResolverSnapshot {
    pub id: String,
    pub name: String,
    pub address: String,
    #[serde(rename = "type")]
    pub resolver_type: String,
    pub state: String,
    pub rtt_ms: i64,
    pub score: i64,
    pub success_rate: f64,
    pub successes: i64,
    pub failures: i64,
    pub timeouts: i64,
    pub soft_failures: i64,
    pub consecutive_failures: i64,
    pub probes: i64,
    pub active_clones: i64,
    pub preferred_clones: i64,
    pub last_error: String,
    pub last_probe_ms: i64,
    pub global: bool,
    pub pool_state: String,
    pub pool_score: f64,
    pub pool_success_rate: f64,
    pub capacity_qps: f64,
    pub recent_qps: f64,
    pub inflight: i64,
    pub pool_queries: i64,
    pub pool_successes: i64,
    pub pool_failures: i64,
    pub rate_limited: i64,
    pub pool_timeouts: i64,
    pub backoff_until_ms: i64,
    pub cooldown_reason: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SmartPoolSnapshot {
    pub enabled: bool,
    pub mode: String,
    pub strategy: String,
    pub backend: String,
    pub max_concurrent: i64,
    pub query_duplication: i64,
    pub probe_interval_sec: i64,
    pub degraded_probe_interval_sec: i64,
    pub recovery_cooldown_sec: i64,
    pub total: i64,
    pub active: i64,
    pub healthy: i64,
    pub degraded: i64,
    pub backoff: i64,
    pub queries: i64,
    pub duplicated: i64,
    pub rate_limited: i64,
    pub timeouts: i64,
    pub last_decision: String,
    pub last_decision_ms: i64,
    pub best_resolver: String,
    pub worst_resolver: String,
    pub best_score: f64,
    pub worst_score: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UdpgwCloneSnapshot {
    pub id: String,
    pub name: String,
    pub health: String,
    pub last_error: String,
    pub verified_at_ms: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UdpgwSnapshot {
    pub enabled: bool,
    pub health: String,
    pub pinned_healthy: bool,
    pub pinned_clone_id: String,
    pub pinned_clone_name: String,
    pub datagrams: i64,
    pub failovers: i64,
    pub active_sessions: i64,
    pub local_addr: String,
    pub last_error: String,
    pub verified_clones: i64,
    pub candidate_clones: i64,
    pub clones: Vec<UdpgwCloneSnapshot>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ShareSnapshot {
    pub enabled: bool,
    pub active: bool,
    pub bind: String,
    pub address: String,
    pub port: i64,
    pub http_enabled: bool,
    pub auth_mode: String,
    pub last_error: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Snapshot {
    pub running: bool,
    pub version: String,
    pub started_at_ms: i64,
    pub strategy: String,
    pub socks_addr: String,
    pub healthy: i64,
    pub active: i64,
    pub total: i64,
    pub total_tx_bytes: i64,
    pub total_rx_bytes: i64,
    pub tx_bps: f64,
    pub rx_bps: f64,
    pub active_conns: i64,
    pub total_conns: i64,
    pub mapped_dns_metadata_misses: i64,
    pub mapped_dns_last_error: String,
    pub udpgw: UdpgwSnapshot,
    pub share: ShareSnapshot,
    pub resolvers: Vec<ResolverSnapshot>,
    pub clones: Vec<CloneSnapshot>,
    pub balancer: BalancerSnapshot,
    pub smart_pool: SmartPoolSnapshot,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ReconcileReport {
    pub running: bool,
    pub started: i64,
    pub restarted: i64,
    pub kept: i64,
    pub removed: i64,
    pub socks_rebound: bool,
    pub message: String,
}
