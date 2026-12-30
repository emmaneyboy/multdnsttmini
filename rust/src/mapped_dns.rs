use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::atomic::Ordering;

use crate::config::Config;
use crate::engine::EngineInner;
use crate::now_ms;

pub const DEFAULT_MAPPED_DNS_NETWORK: &str = "100.64.0.0/10";
pub const DEFAULT_MAPPED_DNS_ADDRESS: &str = "198.18.0.2";
pub const MAX_MAPPED_DNS_RECORDS: usize = 4096;
pub const ERR_MAPPED_DNS_METADATA_UNAVAILABLE: &str = "mapped-DNS hostname metadata unavailable";

pub trait MappedDnsResolver: Send + Sync {
    fn lookup_mapped_dns(&self, ip: &str) -> String;
}

#[derive(Clone, Debug)]
pub struct MappedDnsRecord {
    pub host: String,
    pub expires_ms: i64,
    pub created_ms: i64,
}

#[derive(Default)]
pub struct MappedDnsState {
    pub records: HashMap<String, MappedDnsRecord>,
    pub last_err: String,
}

fn valid_ipv4(text: &str) -> Option<std::net::Ipv4Addr> {
    match text.trim().parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => Some(v4),
        _ => None,
    }
}

fn pool_network(cfg: &Config) -> Option<ipnet::Ipv4Net> {
    let s = if cfg.mapped_dns_network.is_empty() { DEFAULT_MAPPED_DNS_NETWORK } else { &cfg.mapped_dns_network };
    s.parse::<ipnet::Ipv4Net>().ok()
}

fn mapped_address(cfg: &Config) -> String {
    if cfg.mapped_dns_address.is_empty() { DEFAULT_MAPPED_DNS_ADDRESS.into() } else { cfg.mapped_dns_address.clone() }
}

pub fn mapped_dns_pool_contains(cfg: &Config, ip: IpAddr) -> bool {
    if !cfg.mapped_dns { return false; }
    let IpAddr::V4(v4) = ip else { return false };
    pool_network(cfg).map(|n| n.contains(&v4)).unwrap_or(false)
}

fn valid_hostname(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.parse::<IpAddr>().is_err()
        && !host.chars().any(|c| matches!(c, ' ' | '\t' | '\r' | '\n' | '/' | '\\' | ':'))
}

impl Config {
    pub fn mapped_dns_network(&self) -> String {
        if self.mapped_dns_network.is_empty() { DEFAULT_MAPPED_DNS_NETWORK.into() } else { self.mapped_dns_network.clone() }
    }
    pub fn mapped_dns_address(&self) -> String {
        if self.mapped_dns_address.is_empty() { DEFAULT_MAPPED_DNS_ADDRESS.into() } else { self.mapped_dns_address.clone() }
    }
    pub fn stale_mapped_dns_target(&self, host: &str) -> (String, bool) {
        if !self.mapped_dns { return (String::new(), false); }
        let Ok(ip) = host.parse::<IpAddr>() else { return (String::new(), false) };
        if let Ok(addr) = mapped_address(self).parse::<IpAddr>() {
            if ip == addr { return ("TCP to the mapped-DNS server address".into(), true); }
        }
        if let Ok(net) = self.mapped_dns_network().parse::<ipnet::IpNet>() {
            if net.contains(&ip) { return ("address from the mapped-DNS pool that is no longer mapped".into(), true); }
        }
        (String::new(), false)
    }
}

impl EngineInner {
    pub fn register_mapped_dns_mapping(&self, ip_text: &str, host: &str, ttl_seconds: i64) -> bool {
        let cfg = self.config();
        let Some(ip) = valid_ipv4(ip_text) else { return false };
        let host = host.trim().to_ascii_lowercase();
        let host = host.trim_end_matches('.');
        if !cfg.mapped_dns || !mapped_dns_pool_contains(&cfg, IpAddr::V4(ip))
            || !valid_hostname(host) || ttl_seconds <= 0
        {
            return false;
        }
        let ttl = ttl_seconds.min(3600);
        let now = now_ms();
        let key = ip.to_string();
        let mut state = self.mapped_dns.lock().unwrap();
        state.records.retain(|_, r| now < r.expires_ms);
        if !state.records.contains_key(&key) && state.records.len() >= MAX_MAPPED_DNS_RECORDS {
            if let Some(oldest) = state.records.iter().min_by_key(|(_, r)| r.created_ms).map(|(k, _)| k.clone()) {
                state.records.remove(&oldest);
            }
        }
        state.records.insert(key, MappedDnsRecord { host: host.to_string(), expires_ms: now + ttl * 1000, created_ms: now });
        true
    }

    pub fn mapped_dns_host(&self, ip: IpAddr) -> Option<String> {
        let IpAddr::V4(v4) = ip else { return None };
        let cfg = self.config();
        if !mapped_dns_pool_contains(&cfg, IpAddr::V4(v4)) { return None; }
        let key = v4.to_string();
        let now = now_ms();
        let cached = {
            let mut state = self.mapped_dns.lock().unwrap();
            match state.records.get(&key) {
                Some(r) if now < r.expires_ms => Some(r.host.clone()),
                Some(_) => { state.records.remove(&key); None }
                None => None,
            }
        };
        if let Some(host) = cached {
            self.mapped_dns.lock().unwrap().last_err.clear();
            return Some(host);
        }
        let resolver = self.mapped_dns_resolver.lock().unwrap().clone();
        let resolver = resolver?;
        let raw = resolver.lookup_mapped_dns(&key);
        let host = raw.trim().to_ascii_lowercase();
        let host = host.trim_end_matches('.');
        if !valid_hostname(host) { return None; }
        self.mapped_dns.lock().unwrap().last_err.clear();
        Some(host.to_string())
    }

    pub fn resolve_mapped_dns_tcp_host(&self, cfg: &Config, host: &str) -> Result<String, String> {
        let Ok(ip) = host.parse::<IpAddr>() else { return Ok(host.to_string()) };
        if !mapped_dns_pool_contains(cfg, ip) { return Ok(host.to_string()); }
        match self.mapped_dns_host(ip) {
            Some(h) => Ok(h),
            None => { self.note_mapped_dns_miss(ip); Err(format!("{ERR_MAPPED_DNS_METADATA_UNAVAILABLE} for {ip}")) }
        }
    }

    pub fn note_mapped_dns_miss(&self, ip: IpAddr) {
        self.mapped_dns_misses.fetch_add(1, Ordering::Relaxed);
        self.mapped_dns.lock().unwrap().last_err = format!(
            "mapped-DNS destination {ip} has no hostname metadata; update the hev mapping bridge or disable mapped DNS and reconnect"
        );
    }

    pub fn mapped_dns_diagnostics(&self) -> (i64, String) {
        (self.mapped_dns_misses.load(Ordering::Relaxed), self.mapped_dns.lock().unwrap().last_err.clone())
    }

    pub fn reset_mapped_dns_diagnostics(&self) {
        self.mapped_dns_misses.store(0, Ordering::Relaxed);
        self.mapped_dns.lock().unwrap().last_err.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use crate::engine::EngineInner;

    struct Map(HashMap<String, String>);
    impl MappedDnsResolver for Map {
        fn lookup_mapped_dns(&self, ip: &str) -> String { self.0.get(ip).cloned().unwrap_or_default() }
    }

    fn engine() -> Arc<EngineInner> {
        let raw = r#"{"mappedDns":true,"clones":[]}"#;
        EngineInner::new(crate::config::parse_config(raw).unwrap())
    }

    #[test]
    fn mapped_pool_only_contains_when_enabled() {
        let mut cfg = Config::default();
        cfg.apply_defaults();
        let ip: IpAddr = "100.64.1.2".parse().unwrap();
        assert!(!mapped_dns_pool_contains(&cfg, ip));
        cfg.mapped_dns = true;
        assert!(mapped_dns_pool_contains(&cfg, ip));
        assert!(!mapped_dns_pool_contains(&cfg, "8.8.8.8".parse().unwrap()));
    }

    #[test]
    fn mapped_lookup_uses_native_hostname_mapping() {
        let e = engine();
        let mut m = HashMap::new();
        m.insert("100.64.1.2".into(), "Example.COM.".into());
        *e.mapped_dns_resolver.lock().unwrap() = Some(Arc::new(Map(m)));
        let ip: IpAddr = "100.64.1.2".parse().unwrap();
        assert_eq!(e.mapped_dns_host(ip).as_deref(), Some("example.com"));
        assert!(e.mapped_dns_host("100.64.1.3".parse().unwrap()).is_none());
        let cfg = e.config();
        assert_eq!(e.resolve_mapped_dns_tcp_host(&cfg, "100.64.1.2").unwrap(), "example.com");
        assert!(e.resolve_mapped_dns_tcp_host(&cfg, "100.64.1.3").is_err());
        assert!(e.mapped_dns_diagnostics().0 >= 1);
    }

    #[test]
    fn explicit_mapping_and_stale_targets() {
        let e = engine();
        assert!(e.register_mapped_dns_mapping("100.64.1.2", "Host.Example.", 60));
        assert!(!e.register_mapped_dns_mapping("8.8.8.8", "x.example", 60));
        assert_eq!(e.mapped_dns_host("100.64.1.2".parse().unwrap()).as_deref(), Some("host.example"));
        let cfg = e.config();
        assert!(cfg.stale_mapped_dns_target("198.18.0.2").1);
        assert!(cfg.stale_mapped_dns_target("100.64.9.9").1);
        assert!(!cfg.stale_mapped_dns_target("8.8.8.8").1);
    }

}
