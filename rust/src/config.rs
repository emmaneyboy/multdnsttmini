use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::net::IpAddr;
use std::time::Duration;

pub const STRATEGY_ROUND_ROBIN: &str = "round_robin";
pub const STRATEGY_LEAST_CONN: &str = "least_conn";
pub const STRATEGY_LATENCY: &str = "latency";
pub const STRATEGY_FAILOVER: &str = "failover";
pub const STRATEGY_ADAPTIVE: &str = "adaptive";
pub const STRATEGY_WEIGHTED_LEAST_CONN: &str = "weighted_least_conn";
pub const STRATEGY_P2C: &str = "p2c";

pub const SMART_MODE_PER_CLONE: &str = "per_clone";
pub const SMART_MODE_SHARED: &str = "shared";

pub const SMART_STRATEGY_AUTO: &str = "auto";
pub const SMART_STRATEGY_ROUND_ROBIN: &str = "round_robin";
pub const SMART_STRATEGY_LOWEST_LATENCY: &str = "lowest_latency";
pub const SMART_STRATEGY_WEIGHTED: &str = "weighted";

pub const BALANCER_BALANCED: &str = "balanced";
pub const BALANCER_STABLE: &str = "stable";
pub const BALANCER_UNSTABLE: &str = "unstable";

pub const DEFAULT_HEALTH_CHECK_TIMEOUT_SEC: i64 = 15;
pub const DEFAULT_HEALTH_CHECK_FAILURES_BEFORE_RECONNECT: i64 = 5;
pub const DEFAULT_HEALTH_CHECK_SUCCESSES_TO_RECOVER: i64 = 2;
pub const DEFAULT_RECONNECT_COOLDOWN_SEC: i64 = 30;
pub const DEFAULT_MAIN_CONNECTION_TIMEOUT_SEC: i64 = 60;
pub const MIN_HEALTH_CHECK_TIMEOUT_SEC: i64 = 3;
pub const MAX_HEALTH_CHECK_TIMEOUT_SEC: i64 = 120;
pub const MIN_HEALTH_CHECK_FAILURES_BEFORE_RECONNECT: i64 = 2;
pub const MAX_HEALTH_CHECK_FAILURES_BEFORE_RECONNECT: i64 = 20;
pub const MIN_HEALTH_CHECK_SUCCESSES_TO_RECOVER: i64 = 1;
pub const MAX_HEALTH_CHECK_SUCCESSES_TO_RECOVER: i64 = 10;
pub const MIN_RECONNECT_COOLDOWN_SEC: i64 = 5;
pub const MAX_RECONNECT_COOLDOWN_SEC: i64 = 600;
pub const MIN_MAIN_CONNECTION_TIMEOUT_SEC: i64 = 10;
pub const MAX_MAIN_CONNECTION_TIMEOUT_SEC: i64 = 600;

pub const SMART_INITIAL_CAPACITY_QPS: f64 = 10.0;
pub const SMART_MIN_CAPACITY_QPS: f64 = 2.0;
pub const SMART_MAX_CAPACITY_QPS: f64 = 500.0;

pub const LEGACY_RESOLVER_SELECTION_ENABLED: bool = false;
pub const QUARANTINE_AFTER: i64 = 5;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct SmartPoolConfig {
    pub enabled: bool,
    pub mode: String,
    pub strategy: String,
    pub max_concurrent: i64,
    pub query_duplication: i64,
    pub initial_capacity_qps: f64,
    pub min_capacity_qps: f64,
    pub max_capacity_qps: f64,
    pub probe_interval_sec: i64,
    pub degraded_probe_interval_sec: i64,
    pub recovery_cooldown_sec: i64,
    pub recovery_successes: i64,
}

impl Default for SmartPoolConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            mode: SMART_MODE_PER_CLONE.into(),
            strategy: SMART_STRATEGY_AUTO.into(),
            max_concurrent: 8,
            query_duplication: 1,
            initial_capacity_qps: SMART_INITIAL_CAPACITY_QPS,
            min_capacity_qps: SMART_MIN_CAPACITY_QPS,
            max_capacity_qps: SMART_MAX_CAPACITY_QPS,
            probe_interval_sec: 20,
            degraded_probe_interval_sec: 5,
            recovery_cooldown_sec: 15,
            recovery_successes: 2,
        }
    }
}

impl SmartPoolConfig {
    pub fn normalize(&mut self) {
        self.enabled = true;
        self.mode = normalize_smart_pool_mode(&self.mode);
        self.strategy = normalize_smart_pool_strategy(&self.strategy);
        self.max_concurrent = clamp_int(if self.max_concurrent <= 0 { 8 } else { self.max_concurrent }, 1, 32);
        self.query_duplication = clamp_int(if self.query_duplication <= 0 { 1 } else { self.query_duplication }, 1, 3);
        if self.initial_capacity_qps <= 0.0 {
            self.initial_capacity_qps = SMART_INITIAL_CAPACITY_QPS;
        }
        if self.min_capacity_qps <= 0.0 {
            self.min_capacity_qps = SMART_MIN_CAPACITY_QPS;
        }
        if self.max_capacity_qps <= 0.0 {
            self.max_capacity_qps = SMART_MAX_CAPACITY_QPS;
        }
        self.min_capacity_qps = clamp_float(self.min_capacity_qps, 0.1, 100000.0);
        if self.max_capacity_qps < self.min_capacity_qps {
            self.max_capacity_qps = self.min_capacity_qps;
        }
        self.max_capacity_qps = clamp_float(self.max_capacity_qps, self.min_capacity_qps, 100000.0);
        self.initial_capacity_qps = clamp_float(self.initial_capacity_qps, self.min_capacity_qps, self.max_capacity_qps);
        self.probe_interval_sec = clamp_int(if self.probe_interval_sec <= 0 { 20 } else { self.probe_interval_sec }, 5, 300);
        self.degraded_probe_interval_sec = clamp_int(
            if self.degraded_probe_interval_sec <= 0 { 5 } else { self.degraded_probe_interval_sec },
            5,
            300,
        );
        self.recovery_cooldown_sec = clamp_int(if self.recovery_cooldown_sec <= 0 { 15 } else { self.recovery_cooldown_sec }, 5, 600);
        self.recovery_successes = clamp_int(if self.recovery_successes <= 0 { 2 } else { self.recovery_successes }, 1, 10);
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct ResolverConfig {
    pub id: String,
    pub name: String,
    pub address: String,
    #[serde(rename = "type")]
    pub resolver_type: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct ShareAuthConfig {
    pub mode: String,
    pub username: String,
    pub password: String,
}

impl Default for ShareAuthConfig {
    fn default() -> Self {
        Self { mode: "none".into(), username: String::new(), password: String::new() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct ShareConfig {
    pub enabled: bool,
    pub bind: String,
    pub socks_port: i64,
    pub http_enabled: bool,
    pub auth: ShareAuthConfig,
}

impl Default for ShareConfig {
    fn default() -> Self {
        Self { enabled: false, bind: String::new(), socks_port: 0, http_enabled: true, auth: ShareAuthConfig::default() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct CloneConfig {
    pub id: String,
    pub name: String,
    pub profile_id: String,
    pub enabled: bool,
    pub priority: i64,
    pub weight: i64,
    pub domain: String,
    pub public_key: String,
    pub ssh_host: String,
    pub ssh_port: i64,
    pub ssh_user: String,
    pub ssh_password: String,
    pub ssh_private_key: String,
    pub resolvers: Vec<ResolverConfig>,
    pub keep_alive_target: String,
}

impl Default for CloneConfig {
    fn default() -> Self {
        Self {
            id: String::new(), name: String::new(), profile_id: String::new(), enabled: false,
            priority: 0, weight: 0, domain: String::new(), public_key: String::new(),
            ssh_host: String::new(), ssh_port: 0, ssh_user: String::new(), ssh_password: String::new(),
            ssh_private_key: String::new(), resolvers: Vec::new(), keep_alive_target: String::new(),
        }
    }
}

impl CloneConfig {
    pub fn apply_defaults(&mut self) {
        self.id = self.id.trim().to_string();
        self.name = self.name.trim().to_string();
        if self.name.is_empty() {
            self.name = self.id.clone();
        }
        if self.ssh_port <= 0 || self.ssh_port > 65535 {
            self.ssh_port = 22;
        }
        if self.ssh_user.is_empty() {
            self.ssh_user = "root".into();
        }
        if self.priority == 0 {
            self.priority = 10;
        }
        if self.weight <= 0 {
            self.weight = 1;
        }
        self.domain = self.domain.trim().trim_end_matches('.').to_string();
        let pk = self.public_key.trim();
        let pk = pk.strip_prefix("0x").unwrap_or(pk);
        self.public_key = pk.trim().to_ascii_lowercase();
        self.ssh_host = self.ssh_host.trim().to_string();
        self.ssh_private_key = self.ssh_private_key.replace("\r\n", "\n");

        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for r in std::mem::take(&mut self.resolvers) {
            let r = normalize_resolver(r);
            if r.address.is_empty() || !seen.insert(r.address.clone()) {
                continue;
            }
            out.push(r);
        }
        self.resolvers = out;
    }

    pub fn effective_keep_alive(&self, fallback: &str) -> String {
        let mut t = self.keep_alive_target.trim().to_string();
        if t.is_empty() {
            t = fallback.to_string();
        }
        if !t.contains(':') {
            t.push_str(":443");
        }
        t
    }

    pub fn effective_ssh_addr(&self) -> String {
        let host = if self.ssh_host.is_empty() { "127.0.0.1" } else { self.ssh_host.as_str() };
        join_host_port(host, self.ssh_port)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub strategy: String,
    pub balancer_profile: String,
    pub capacity_aware_balancing: bool,
    pub socks_host: String,
    pub socks_port: i64,
    pub hev_socks_port: i64,
    pub share: ShareConfig,
    pub udpgw_enabled: bool,
    pub udpgw_port: i64,
    pub udpgw_remote: String,
    pub sticky_udp: bool,
    pub mapped_dns: bool,
    pub mapped_dns_network: String,
    pub mapped_dns_address: String,
    pub keep_alive_seconds: i64,
    pub keep_alive_target: String,
    pub max_conns: i64,
    pub connect_timeout_sec: i64,
    pub auto_reconnect: bool,
    pub log_level: String,
    pub health_check_timeout_sec: i64,
    pub health_check_failures_before_reconnect: i64,
    pub health_check_successes_to_recover: i64,
    pub reconnect_cooldown_sec: i64,
    pub preserve_degraded_tunnel: bool,
    pub main_connection_timeout_sec: i64,
    pub send_buffer_kb: i64,
    pub recv_buffer_kb: i64,
    pub cipher: String,
    pub compression: bool,
    pub tcp_no_delay: bool,
    pub max_reconnect: i64,
    pub kcp_no_delay: bool,
    pub dns_poll_interval_ms: i64,
    pub dns_max_poll_interval_ms: i64,
    pub smart_pool: SmartPoolConfig,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub resolvers: Vec<ResolverConfig>,
    pub clones: Vec<CloneConfig>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            strategy: STRATEGY_ADAPTIVE.into(),
            balancer_profile: BALANCER_BALANCED.into(),
            capacity_aware_balancing: false,
            socks_host: String::new(),
            socks_port: 0,
            hev_socks_port: 0,
            share: ShareConfig { http_enabled: true, ..ShareConfig::default() },
            udpgw_enabled: false,
            udpgw_port: 0,
            udpgw_remote: String::new(),
            sticky_udp: false,
            mapped_dns: false,
            mapped_dns_network: String::new(),
            mapped_dns_address: String::new(),
            keep_alive_seconds: 0,
            keep_alive_target: String::new(),
            max_conns: 0,
            connect_timeout_sec: 20,
            auto_reconnect: false,
            log_level: String::new(),
            health_check_timeout_sec: DEFAULT_HEALTH_CHECK_TIMEOUT_SEC,
            health_check_failures_before_reconnect: DEFAULT_HEALTH_CHECK_FAILURES_BEFORE_RECONNECT,
            health_check_successes_to_recover: DEFAULT_HEALTH_CHECK_SUCCESSES_TO_RECOVER,
            reconnect_cooldown_sec: DEFAULT_RECONNECT_COOLDOWN_SEC,
            preserve_degraded_tunnel: true,
            main_connection_timeout_sec: DEFAULT_MAIN_CONNECTION_TIMEOUT_SEC,
            send_buffer_kb: 1024,
            recv_buffer_kb: 4096,
            cipher: "auto".into(),
            compression: false,
            tcp_no_delay: true,
            max_reconnect: QUARANTINE_AFTER,
            kcp_no_delay: false,
            dns_poll_interval_ms: 500,
            dns_max_poll_interval_ms: 10000,
            smart_pool: SmartPoolConfig::default(),
            resolvers: Vec::new(),
            clones: Vec::new(),
        }
    }
}

impl Config {
    pub fn apply_defaults(&mut self) {
        if self.socks_host.is_empty() {
            self.socks_host = "127.0.0.1".into();
        }
        if self.socks_port <= 0 || self.socks_port > 65535 {
            self.socks_port = 10808;
        }
        self.share.bind = self.share.bind.trim().to_string();
        if self.share.bind.is_empty() {
            self.share.bind = "0.0.0.0".into();
        }
        if self.share.socks_port <= 0 || self.share.socks_port > 65535 {
            self.share.socks_port = self.socks_port;
        }
        self.share.auth.mode = normalize_share_auth_mode(&self.share.auth.mode);
        self.share.auth.username = self.share.auth.username.trim().to_string();
        if self.share.auth.mode == "none" {
            self.share.auth.username.clear();
            self.share.auth.password.clear();
        }
        if self.hev_socks_port <= 0 || self.hev_socks_port > 65535 {
            self.hev_socks_port = self.socks_port + 1;
            if self.hev_socks_port > 65535 {
                self.hev_socks_port = self.socks_port - 1;
            }
        }
        if self.hev_socks_port <= 0 {
            self.hev_socks_port = 1;
        }
        let public_port = if self.share.enabled { self.share.socks_port } else { self.socks_port };
        if self.hev_socks_port == public_port {
            self.hev_socks_port += 1;
            if self.hev_socks_port > 65535 {
                self.hev_socks_port = self.socks_port - 1;
                if self.hev_socks_port <= 0 {
                    self.hev_socks_port = 1;
                }
            }
        }
        if self.udpgw_port <= 0 || self.udpgw_port > 65535 {
            self.udpgw_port = 7300;
        }
        if self.udpgw_remote.is_empty() {
            self.udpgw_remote = "127.0.0.1:7300".into();
        }
        if self.keep_alive_seconds < 10 {
            self.keep_alive_seconds = 10;
        }
        if self.keep_alive_target.is_empty() || !self.keep_alive_target.contains(':') {
            self.keep_alive_target = "1.1.1.1:443".into();
        }
        if self.max_conns <= 0 {
            self.max_conns = 512;
        }
        if self.connect_timeout_sec <= 0 {
            self.connect_timeout_sec = 20;
        }
        self.connect_timeout_sec = clamp_int(self.connect_timeout_sec, 5, 300);

        if self.health_check_timeout_sec <= 0 {
            self.health_check_timeout_sec = DEFAULT_HEALTH_CHECK_TIMEOUT_SEC;
        }
        self.health_check_timeout_sec = clamp_int(self.health_check_timeout_sec, MIN_HEALTH_CHECK_TIMEOUT_SEC, MAX_HEALTH_CHECK_TIMEOUT_SEC);
        if self.health_check_failures_before_reconnect <= 0 {
            self.health_check_failures_before_reconnect = DEFAULT_HEALTH_CHECK_FAILURES_BEFORE_RECONNECT;
        }
        self.health_check_failures_before_reconnect = clamp_int(
            self.health_check_failures_before_reconnect,
            MIN_HEALTH_CHECK_FAILURES_BEFORE_RECONNECT,
            MAX_HEALTH_CHECK_FAILURES_BEFORE_RECONNECT,
        );
        if self.health_check_successes_to_recover <= 0 {
            self.health_check_successes_to_recover = DEFAULT_HEALTH_CHECK_SUCCESSES_TO_RECOVER;
        }
        self.health_check_successes_to_recover = clamp_int(
            self.health_check_successes_to_recover,
            MIN_HEALTH_CHECK_SUCCESSES_TO_RECOVER,
            MAX_HEALTH_CHECK_SUCCESSES_TO_RECOVER,
        );
        if self.reconnect_cooldown_sec <= 0 {
            self.reconnect_cooldown_sec = DEFAULT_RECONNECT_COOLDOWN_SEC;
        }
        self.reconnect_cooldown_sec = clamp_int(self.reconnect_cooldown_sec, MIN_RECONNECT_COOLDOWN_SEC, MAX_RECONNECT_COOLDOWN_SEC);
        if self.main_connection_timeout_sec <= 0 {
            self.main_connection_timeout_sec = DEFAULT_MAIN_CONNECTION_TIMEOUT_SEC;
        }
        self.main_connection_timeout_sec = clamp_int(
            self.main_connection_timeout_sec,
            MIN_MAIN_CONNECTION_TIMEOUT_SEC,
            MAX_MAIN_CONNECTION_TIMEOUT_SEC,
        );

        if self.send_buffer_kb <= 0 {
            self.send_buffer_kb = 1024;
        }
        if self.recv_buffer_kb <= 0 {
            self.recv_buffer_kb = 4096;
        }
        self.send_buffer_kb = clamp_int(self.send_buffer_kb, 32, 8192);
        self.recv_buffer_kb = clamp_int(self.recv_buffer_kb, 32, 8192);
        self.cipher = normalize_ssh_cipher(&self.cipher);
        if self.max_reconnect < 0 {
            self.max_reconnect = 0;
        }
        if self.max_reconnect > 1000 {
            self.max_reconnect = 1000;
        }
        self.dns_poll_interval_ms = clamp_int(
            if self.dns_poll_interval_ms <= 0 { 500 } else { self.dns_poll_interval_ms }, 100, 5000);
        if self.dns_max_poll_interval_ms <= 0 {
            self.dns_max_poll_interval_ms = 10000;
        }
        if self.dns_max_poll_interval_ms < self.dns_poll_interval_ms {
            self.dns_max_poll_interval_ms = self.dns_poll_interval_ms;
        }
        self.dns_max_poll_interval_ms = clamp_int(self.dns_max_poll_interval_ms, self.dns_poll_interval_ms, 60000);

        self.strategy = normalize_strategy(&self.strategy);
        self.balancer_profile = normalize_balancer_profile(&self.balancer_profile);
        self.log_level = normalize_level(&self.log_level);
        self.smart_pool.normalize();
        self.resolvers = normalize_resolver_list(std::mem::take(&mut self.resolvers));
        for c in &mut self.clones {
            c.apply_defaults();
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        let mut seen = std::collections::HashSet::new();
        for (i, clone) in self.clones.iter().enumerate() {
            if clone.id.is_empty() {
                return Err(format!("clone #{} has an empty id", i + 1));
            }
            if !seen.insert(clone.id.clone()) {
                return Err(format!("duplicate clone id {:?}", clone.id));
            }
            for resolver in &clone.resolvers {
                if resolver.resolver_type != "udp" {
                    return Err(format!(
                        "clone {:?} has unsupported resolver type {:?}; only udp is supported",
                        clone.id, resolver.resolver_type
                    ));
                }
            }
        }
        for resolver in &self.resolvers {
            if resolver.resolver_type != "udp" {
                return Err(format!(
                    "resolver {:?} has unsupported resolver type {:?}; only udp is supported",
                    resolver.address, resolver.resolver_type
                ));
            }
        }
        let socks = join_host_port(&self.socks_host, self.socks_port);
        if socks.contains(' ') || socks.contains('/') {
            return Err("invalid socks address".into());
        }
        if self.share.enabled {
            if self.share.bind.parse::<IpAddr>().is_err() {
                return Err(format!("invalid share bind address {:?}", self.share.bind));
            }
            if self.share.auth.mode != "none" {
                if self.share.auth.username.is_empty() || self.share.auth.password.is_empty() {
                    return Err("share authentication requires both username and password".into());
                }
                if self.share.auth.username.len() > 255 || self.share.auth.password.len() > 255 {
                    return Err("share username and password must be 255 bytes or shorter".into());
                }
            }
        }
        Ok(())
    }

    pub fn effective_smart_pool_mode(&self) -> String {
        self.smart_pool.mode.clone()
    }

    pub fn effective_smart_pool_resolvers(&self) -> String {
        if self.smart_pool.mode != SMART_MODE_SHARED {
            return String::new();
        }
        self.resolvers.iter().map(resolver_key).collect::<Vec<_>>().join(",")
    }

    pub fn send_buffer_bytes(&self) -> i64 { self.send_buffer_kb * 1024 }
    pub fn recv_buffer_bytes(&self) -> i64 { self.recv_buffer_kb * 1024 }
    pub fn health_check_timeout(&self) -> Duration {
        let sec = if self.health_check_timeout_sec <= 0 { DEFAULT_HEALTH_CHECK_TIMEOUT_SEC } else { self.health_check_timeout_sec };
        Duration::from_secs(clamp_int(sec, MIN_HEALTH_CHECK_TIMEOUT_SEC, MAX_HEALTH_CHECK_TIMEOUT_SEC) as u64)
    }
    pub fn health_failures_before_reconnect(&self) -> i64 {
        let n = if self.health_check_failures_before_reconnect <= 0 {
            DEFAULT_HEALTH_CHECK_FAILURES_BEFORE_RECONNECT
        } else {
            self.health_check_failures_before_reconnect
        };
        clamp_int(n, MIN_HEALTH_CHECK_FAILURES_BEFORE_RECONNECT, MAX_HEALTH_CHECK_FAILURES_BEFORE_RECONNECT)
    }
    pub fn health_successes_to_recover(&self) -> i64 {
        let n = if self.health_check_successes_to_recover <= 0 {
            DEFAULT_HEALTH_CHECK_SUCCESSES_TO_RECOVER
        } else {
            self.health_check_successes_to_recover
        };
        clamp_int(n, MIN_HEALTH_CHECK_SUCCESSES_TO_RECOVER, MAX_HEALTH_CHECK_SUCCESSES_TO_RECOVER)
    }
    pub fn reconnect_cooldown(&self) -> Duration {
        let sec = if self.reconnect_cooldown_sec <= 0 { DEFAULT_RECONNECT_COOLDOWN_SEC } else { self.reconnect_cooldown_sec };
        Duration::from_secs(clamp_int(sec, MIN_RECONNECT_COOLDOWN_SEC, MAX_RECONNECT_COOLDOWN_SEC) as u64)
    }
    pub fn main_connection_timeout(&self) -> Duration {
        let sec = if self.main_connection_timeout_sec <= 0 { DEFAULT_MAIN_CONNECTION_TIMEOUT_SEC } else { self.main_connection_timeout_sec };
        Duration::from_secs(clamp_int(sec, MIN_MAIN_CONNECTION_TIMEOUT_SEC, MAX_MAIN_CONNECTION_TIMEOUT_SEC) as u64)
    }

    pub fn transport_fingerprint(&self) -> String {
        #[derive(Serialize)]
        struct Payload<'a> {
            #[serde(rename = "SendBufferKB")]
            send_buffer_kb: i64,
            #[serde(rename = "RecvBufferKB")]
            recv_buffer_kb: i64,
            #[serde(rename = "Cipher")]
            cipher: &'a str,
            #[serde(rename = "TCPNoDelay")]
            tcp_no_delay: bool,
            #[serde(rename = "ConnectTimeoutSec")]
            connect_timeout_sec: i64,
            #[serde(rename = "KCPNoDelay")]
            kcp_no_delay: bool,
            #[serde(rename = "DNSPollIntervalMs")]
            dns_poll_interval_ms: i64,
            #[serde(rename = "DNSMaxPollIntervalMs")]
            dns_max_poll_interval_ms: i64,
            #[serde(rename = "SmartPoolEnabled")]
            smart_pool_enabled: bool,
            #[serde(rename = "SmartPoolMode")]
            smart_pool_mode: String,
            #[serde(rename = "SmartPoolResolvers")]
            smart_pool_resolvers: String,
        }
        let p = Payload {
            send_buffer_kb: self.send_buffer_kb, recv_buffer_kb: self.recv_buffer_kb,
            cipher: &self.cipher, tcp_no_delay: self.tcp_no_delay,
            connect_timeout_sec: self.connect_timeout_sec, kcp_no_delay: self.kcp_no_delay,
            dns_poll_interval_ms: self.dns_poll_interval_ms, dns_max_poll_interval_ms: self.dns_max_poll_interval_ms,
            smart_pool_enabled: true, smart_pool_mode: self.effective_smart_pool_mode(),
            smart_pool_resolvers: self.effective_smart_pool_resolvers(),
        };
        sha256_json(&p)
    }

    pub fn share_fingerprint(&self) -> String {
        #[derive(Serialize)]
        struct Payload<'a> {
            #[serde(rename = "Enabled")] enabled: bool,
            #[serde(rename = "Bind")] bind: &'a str,
            #[serde(rename = "SocksPort")] socks_port: i64,
            #[serde(rename = "HevSocksPort")] hev_socks_port: i64,
            #[serde(rename = "HTTPEnabled")] http_enabled: bool,
            #[serde(rename = "AuthMode")] auth_mode: &'a str,
            #[serde(rename = "Username")] username: &'a str,
            #[serde(rename = "Password")] password: &'a str,
        }
        let p = Payload {
            enabled: self.share.enabled, bind: &self.share.bind, socks_port: self.share.socks_port,
            hev_socks_port: self.hev_socks_port, http_enabled: self.share.http_enabled,
            auth_mode: &self.share.auth.mode, username: &self.share.auth.username, password: &self.share.auth.password,
        };
        sha256_json(&p)
    }
}

pub fn parse_config(raw: &str) -> Result<Config, String> {
    if raw.trim().is_empty() {
        return Err("empty configuration".into());
    }
    let mut cfg: Config = serde_json::from_str(raw).map_err(|e| format!("invalid configuration json: {e}"))?;
    cfg.apply_defaults();
    cfg.validate()?;
    Ok(cfg)
}

pub fn fingerprint_clone(c: &CloneConfig) -> String {
    sha256_json(c)
}

fn sha256_json<T: Serialize>(v: &T) -> String {
    let data = serde_json::to_vec(v).unwrap_or_default();
    let mut h = Sha256::new();
    h.update(data);
    hex::encode(h.finalize())
}

pub fn normalize_smart_pool_mode(mode: &str) -> String {
    match mode.trim().to_ascii_lowercase().as_str() {
        "shared" | "global" | "pool" => SMART_MODE_SHARED.into(),
        "per_clone" | "per-clone" | "perclone" | "mini" | "per_clone_mini_pool" | "" => SMART_MODE_PER_CLONE.into(),
        _ => SMART_MODE_PER_CLONE.into(),
    }
}

pub fn normalize_smart_pool_strategy(strategy: &str) -> String {
    match strategy.trim().to_ascii_lowercase().as_str() {
        "round_robin" | "roundrobin" | "rr" => SMART_STRATEGY_ROUND_ROBIN.into(),
        "lowest_latency" | "lowest-latency" | "latency" | "rtt" => SMART_STRATEGY_LOWEST_LATENCY.into(),
        "weighted" | "capacity" | "capacity_weighted" => SMART_STRATEGY_WEIGHTED.into(),
        "auto" | "smart" | "adaptive" | "" => SMART_STRATEGY_AUTO.into(),
        _ => SMART_STRATEGY_AUTO.into(),
    }
}

pub fn normalize_share_auth_mode(mode: &str) -> String {
    match mode.trim().to_ascii_lowercase().as_str() {
        "userpass" | "user_pass" | "password" | "basic" | "auth" | "on" | "true" => "userpass".into(),
        "" | "none" | "off" | "false" | "noauth" => "none".into(),
        _ => "none".into(),
    }
}

pub fn normalize_strategy(s: &str) -> String {
    match s.trim().to_ascii_lowercase().as_str() {
        STRATEGY_LEAST_CONN | "least_connections" | "least" => STRATEGY_LEAST_CONN.into(),
        STRATEGY_LATENCY | "rtt" | "latency_weighted" => STRATEGY_LATENCY.into(),
        STRATEGY_FAILOVER | "priority" => STRATEGY_FAILOVER.into(),
        STRATEGY_ADAPTIVE | "smart" | "auto" => STRATEGY_ADAPTIVE.into(),
        STRATEGY_WEIGHTED_LEAST_CONN | "wlc" | "weighted_least_connections" => STRATEGY_WEIGHTED_LEAST_CONN.into(),
        STRATEGY_P2C | "power_of_two" | "p2c_adaptive" => STRATEGY_P2C.into(),
        _ => STRATEGY_ROUND_ROBIN.into(),
    }
}

pub fn normalize_balancer_profile(s: &str) -> String {
    match s {
        BALANCER_STABLE | "stable_network" => BALANCER_STABLE.into(),
        BALANCER_UNSTABLE | "unstable_network" => BALANCER_UNSTABLE.into(),
        _ => BALANCER_BALANCED.into(),
    }
}

pub fn normalize_ssh_cipher(s: &str) -> String {
    match s.trim().to_ascii_lowercase().as_str() {
        "chacha20-poly1305" | "chacha20poly1305" | "chacha20-poly1305@openssh.com" => "chacha20-poly1305".into(),
        "aes128-gcm" | "aes-128-gcm" | "aes128-gcm@openssh.com" => "aes128-gcm".into(),
        "aes256-gcm" | "aes-256-gcm" | "aes256-gcm@openssh.com" => "aes256-gcm".into(),
        "aes128-ctr" | "aes-128-ctr" => "aes128-ctr".into(),
        "aes192-ctr" | "aes-192-ctr" => "aes192-ctr".into(),
        "aes256-ctr" | "aes-256-ctr" => "aes256-ctr".into(),
        _ => "auto".into(),
    }
}

pub fn normalize_level(level: &str) -> String {
    match level.trim().to_ascii_lowercase().as_str() {
        "debug" => "debug".into(),
        "warn" | "warning" => "warn".into(),
        "error" => "error".into(),
        _ => "info".into(),
    }
}

pub fn normalize_resolver_list(list: Vec<ResolverConfig>) -> Vec<ResolverConfig> {
    if list.is_empty() {
        return Vec::new();
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(list.len());
    for r in list {
        let r = normalize_resolver(r);
        if r.address.is_empty() {
            continue;
        }
        if seen.insert(resolver_key(&r)) {
            out.push(r);
        }
    }
    out
}

pub fn normalize_resolver(mut r: ResolverConfig) -> ResolverConfig {
    r.resolver_type = r.resolver_type.trim().to_ascii_lowercase();
    if r.resolver_type.is_empty() {
        r.resolver_type = "udp".into();
    }
    r.address = r.address.trim().to_string();
    if r.name.is_empty() {
        r.name = r.address.clone();
    }
    if r.resolver_type == "udp" && !r.address.contains(':') {
        r.address = join_host_port(&r.address, 53);
    }
    r
}

pub fn resolver_key(r: &ResolverConfig) -> String {
    format!("{}|{}", r.resolver_type.trim().to_ascii_lowercase(), r.address.trim())
}

pub fn join_host_port(host: &str, port: i64) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

pub fn clamp_int(value: i64, min: i64, max: i64) -> i64 {
    value.max(min).min(max)
}

pub fn clamp_float(value: f64, min: f64, max: f64) -> f64 {
    value.max(min).min(max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_applies_transport_defaults() {
        let cfg = parse_config(r#"{"clones":[{"id":"c1","enabled":true,"resolvers":[{"address":"1.1.1.1"}]}]}"#).unwrap();
        assert_eq!(cfg.strategy, STRATEGY_ADAPTIVE);
        assert_eq!(cfg.socks_port, 10808);
        assert_eq!(cfg.hev_socks_port, 10809);
        assert_eq!(cfg.send_buffer_kb, 1024);
        assert_eq!(cfg.recv_buffer_kb, 4096);
        assert_eq!(cfg.dns_poll_interval_ms, 500);
        assert_eq!(cfg.dns_max_poll_interval_ms, 10000);
        assert!(cfg.tcp_no_delay);
        assert_eq!(cfg.max_reconnect, 5);
        assert!(cfg.smart_pool.enabled);
        assert_eq!(cfg.clones[0].resolvers[0].address, "1.1.1.1:53");
        assert_eq!(cfg.clones[0].name, "c1");
        assert_eq!(cfg.clones[0].weight, 1);
    }

    #[test]
    fn explicit_unlimited_reconnect_stays_zero() {
        let cfg = parse_config(r#"{"maxReconnect":0}"#).unwrap();
        assert_eq!(cfg.max_reconnect, 0);
    }

    #[test]
    fn rejects_non_udp_resolvers() {
        let err = parse_config(r#"{"clones":[{"id":"c1","resolvers":[{"address":"dns.example","type":"tcp"}]}]}"#).unwrap_err();
        assert!(err.contains("only udp is supported"));
    }

    #[test]
    fn strategy_and_cipher_normalization() {
        assert_eq!(normalize_strategy("auto"), STRATEGY_ADAPTIVE);
        assert_eq!(normalize_strategy("p2c"), STRATEGY_P2C);
        assert_eq!(normalize_strategy("unknown"), STRATEGY_ROUND_ROBIN);
        assert_eq!(normalize_ssh_cipher("aes128-gcm@openssh.com"), "aes128-gcm");
        assert_eq!(normalize_ssh_cipher("nope"), "auto");
    }

    #[test]
    fn transport_fingerprint_tracks_buffers() {
        let mut a = Config::default();
        a.apply_defaults();
        let mut b = a.clone();
        b.send_buffer_kb = 2048;
        assert_ne!(a.transport_fingerprint(), b.transport_fingerprint());
        let mut c = a.clone();
        c.smart_pool.strategy = SMART_STRATEGY_WEIGHTED.into();
        assert_eq!(a.transport_fingerprint(), c.transport_fingerprint());
        c.smart_pool.mode = SMART_MODE_SHARED.into();
        assert_ne!(a.transport_fingerprint(), c.transport_fingerprint());
    }

    #[test]
    fn share_defaults_and_auth_validation() {
        let mut a = Config::default();
        a.apply_defaults();
        assert_eq!(a.share.bind, "0.0.0.0");
        assert_eq!(a.share.socks_port, 10808);
        assert_eq!(a.share.auth.mode, "none");
        let mut b = a.clone();
        b.share.enabled = true;
        b.share.bind = "192.168.1.2".into();
        b.share.auth.mode = "userpass".into();
        assert!(b.validate().is_err());
        b.share.auth.username = "u".into();
        b.share.auth.password = "p".into();
        assert!(b.validate().is_ok());
        assert_ne!(a.share_fingerprint(), b.share_fingerprint());
    }

    #[test]
    fn smart_pool_defaults_normalization_and_fingerprint() {
        let mut cfg = parse_config(r#"{"smartPool":{"enabled":false,"maxConcurrent":99,"queryDuplication":0,"minCapacityQps":50,"maxCapacityQps":10,"initialCapacityQps":500,"probeIntervalSec":1,"degradedProbeIntervalSec":500,"recoveryCooldownSec":1,"recoverySuccesses":99}}"#).unwrap();
        let sp = &cfg.smart_pool;
        assert!(sp.enabled);
        assert_eq!(sp.max_concurrent, 32);
        assert_eq!(sp.query_duplication, 1);
        assert_eq!(sp.min_capacity_qps, 50.0);
        assert_eq!(sp.max_capacity_qps, 50.0);
        assert_eq!(sp.initial_capacity_qps, 50.0);
        assert_eq!(sp.probe_interval_sec, 5);
        assert_eq!(sp.degraded_probe_interval_sec, 300);
        assert_eq!(sp.recovery_cooldown_sec, 5);
        assert_eq!(sp.recovery_successes, 10);
        cfg.smart_pool.max_capacity_qps = 100.0;
        cfg.smart_pool.strategy = "rtt".into();
        cfg.apply_defaults();
        assert_eq!(cfg.smart_pool.strategy, SMART_STRATEGY_LOWEST_LATENCY);
    }
}
