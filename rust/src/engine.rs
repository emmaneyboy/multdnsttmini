use std::collections::HashMap;
use std::sync::atomic::AtomicI64;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::balancer::BalancerSnapshot;
use crate::clone::{Clone, HealthState};
use crate::config::{fingerprint_clone, join_host_port, parse_config, Config};
use crate::logs::{must_json, LogRing};
use crate::mapped_dns::{MappedDnsResolver, MappedDnsState};
use crate::resolvers::ResolverPool;
use crate::stats::{CloneSnapshot, ReconcileReport, ShareSnapshot, Snapshot};
use crate::live::LiveSession;
use crate::udpgw::{UdpgwManager, UDPGW_FLAG_KEEPALIVE};
use crate::{now_ms, VERSION};

pub trait SocketProtector: Send + Sync {
    fn protect(&self, fd: i32) -> bool;
}

pub struct EngineState {
    pub cfg: Config,
    pub running: bool,
    pub clones: HashMap<String, Arc<Clone>>,
    pub order: Vec<String>,
    pub started_at_ms: i64,
    pub socks_addr: String,
    pub socks_bound: bool,
    pub share_active: bool,
    pub share_address: String,
    pub share_last_error: String,
}

pub struct EngineInner {
    pub state: Mutex<EngineState>,
    pub logs: LogRing,
    pub resolvers: ResolverPool,
    pub wrr_mu: Mutex<()>,
    pub last_decision: Mutex<BalancerSnapshot>,
    protector: Mutex<Option<Arc<dyn SocketProtector>>>,
    pub mapped_dns: Mutex<MappedDnsState>,
    pub mapped_dns_resolver: Mutex<Option<Arc<dyn MappedDnsResolver>>>,
    pub mapped_dns_misses: AtomicI64,
    pub udpgw: Mutex<Option<Arc<UdpgwManager>>>,
    pub live: tokio::sync::Mutex<HashMap<String, Arc<LiveSession>>>,
    pub runtime: Mutex<Option<tokio::runtime::Runtime>>,
    pub shutdown_tx: Mutex<Option<tokio::sync::watch::Sender<bool>>>,
    pub socks_udp: tokio::sync::Mutex<Option<Arc<tokio::net::UdpSocket>>>,
}

impl EngineInner {
    pub fn new(cfg: Config) -> Arc<Self> {
        let logs = LogRing::new(900, &cfg.log_level);
        let resolvers = ResolverPool::new();
        resolvers.sync_config(&cfg);
        let e = Arc::new(Self {
            state: Mutex::new(EngineState {
                cfg, running: false, clones: HashMap::new(), order: Vec::new(), started_at_ms: 0,
                socks_addr: String::new(), socks_bound: false, share_active: false,
                share_address: String::new(), share_last_error: String::new(),
            }),
            logs, resolvers, wrr_mu: Mutex::new(()), last_decision: Mutex::new(BalancerSnapshot::default()),
            protector: Mutex::new(None), mapped_dns: Mutex::new(MappedDnsState::default()),
            mapped_dns_resolver: Mutex::new(None), mapped_dns_misses: AtomicI64::new(0),
            udpgw: Mutex::new(None),
            live: tokio::sync::Mutex::new(HashMap::new()),
            runtime: Mutex::new(None),
            shutdown_tx: Mutex::new(None),
            socks_udp: tokio::sync::Mutex::new(None),
        });
        e.resolvers.set_engine(&e);
        let n = { let g = e.state.lock().unwrap(); g.cfg.clones.len() };
        let strategy = { let g = e.state.lock().unwrap(); g.cfg.strategy.clone() };
        e.logs.info("engine", format!("engine initialised with {n} clone(s), strategy={strategy}"));
        e
    }

    pub fn new_for_test(cfg: Config) -> Arc<Self> { Self::new(cfg) }

    pub fn config(&self) -> Config { self.state.lock().unwrap().cfg.clone() }

    pub fn set_protector(&self, p: Option<Arc<dyn SocketProtector>>) {
        let mut g = self.protector.lock().unwrap();
        *g = p;
    }

    pub fn protect_fd(&self, fd: i32) -> bool {
        let p = self.protector.lock().unwrap().clone();
        p.map(|p| p.protect(fd)).unwrap_or(false)
    }

    pub fn set_mapped_dns_resolver(&self, r: Option<Arc<dyn MappedDnsResolver>>) {
        *self.mapped_dns_resolver.lock().unwrap() = r;
    }

    pub fn clone_slice_from(state: &EngineState) -> Vec<Arc<Clone>> {
        state.order.iter().filter_map(|id| state.clones.get(id).cloned()).collect()
    }

    pub fn clone_list(&self) -> Vec<Arc<Clone>> {
        let g = self.state.lock().unwrap();
        EngineInner::clone_slice_from(&g)
    }

    pub fn clone_by_id(&self, id: &str) -> Option<Arc<Clone>> {
        self.state.lock().unwrap().clones.get(id).cloned()
    }

    pub fn udpgw_clone_down(&self, id: &str) {
        let m = self.udpgw.lock().unwrap().clone();
        if let Some(m) = m { m.on_clone_down(id); }
    }

    pub fn udpgw_clone_degraded(&self, id: &str) {
        let m = self.udpgw.lock().unwrap().clone();
        if let Some(m) = m { m.on_clone_degraded(id); }
    }

    pub fn on_resolver_probed(&self, res: &crate::config::ResolverConfig, ok: bool) {
        let key = crate::config::resolver_key(res);
        for c in self.clone_list() {
            if !c.cfg.resolvers.iter().any(|r| crate::config::resolver_key(r) == key) { continue; }
            let (has_session, state) = {
                let g = c.usable() || c.degraded_usable();
                (g, c.state_now())
            };
            if has_session {
                if !ok && matches!(state, HealthState::Healthy | HealthState::Degraded) {
                    c.log_event("debug", "resolver_probe_failed_tunnel_operational", &format!("resolver={} state={} action=none", res.name, state.as_str()));
                }
                continue;
            }
            let healthy = c.usable() || c.degraded_usable();
            if ok && !healthy && state != HealthState::Disabled && state != HealthState::Stopped && !c.is_stopped()
                && self.resolvers.allow_nudge(&c.cfg.id, 45000)
            {
                if c.request_reconnect("resolver_recovered", false) {
                    // Supervisor notification is handled by the clone transport loop.
                }
            }
        }
    }

    pub fn udpgw_send(&self, _dst: &std::net::SocketAddr, _payload: &[u8], _client: &std::net::SocketAddr, _reply_alias: Option<std::net::IpAddr>) -> Result<(), String> {
        let m = self.udpgw.lock().unwrap().clone();
        let Some(m) = m else { return Err("udp gateway is disabled".into()) };
        if !self.config().udpgw_enabled { return Err("udp gateway is disabled in settings".into()); }
        let _ = (UDPGW_FLAG_KEEPALIVE, &m);
        Err("udp gateway transport is not connected".into())
    }
}

#[derive(Clone)]
pub struct Engine {
    pub inner: Arc<EngineInner>,
}

impl Engine {
    pub fn new(config_json: &str) -> Result<Self, String> {
        let cfg = parse_config(config_json)?;
        Ok(Self { inner: EngineInner::new(cfg) })
    }

    pub fn from_config(cfg: Config) -> Self { Self { inner: EngineInner::new(cfg) } }
    pub fn from_inner(inner: Arc<EngineInner>) -> Self { Self { inner } }
    pub fn version() -> String { VERSION.to_string() }

    pub fn set_protector(&self, p: Option<Arc<dyn SocketProtector>>) { self.inner.set_protector(p); }
    pub fn set_mapped_dns_resolver(&self, r: Option<Arc<dyn MappedDnsResolver>>) { self.inner.set_mapped_dns_resolver(r); }

    pub fn is_running(&self) -> bool { self.inner.state.lock().unwrap().running }

    pub fn start(&self) -> Result<(), String> {
        let cfg = {
            let mut g = self.inner.state.lock().unwrap();
            if g.running { return Ok(()); }
            if g.cfg.clones.is_empty() {
                return Err("no clones configured: add a profile and spawn at least one clone".into());
            }
            g.clones.clear();
            g.order.clear();
            let cfg = g.cfg.clone();
            for cc in &cfg.clones {
                let c = Arc::new(Clone::new(Some(Arc::clone(&self.inner)), cc.clone()));
                g.clones.insert(cc.id.clone(), c);
                g.order.push(cc.id.clone());
            }
            cfg
        };
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().map_err(|e| format!("runtime: {e}"))?;
        let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
        let bind_result = rt.block_on(crate::listeners::start(&self.inner, &cfg, shutdown_rx.clone()));
        let (socks_addr, share_addr, share_active) = match bind_result {
            Ok(v) => v,
            Err(e) => {
                rt.shutdown_timeout(Duration::from_millis(200));
                let mut g = self.inner.state.lock().unwrap();
                g.clones.clear(); g.order.clear();
                self.inner.logs.error("engine", &format!("cannot bind local listeners: {e}"));
                return Err(e);
            }
        };
        {
            let mut g = self.inner.state.lock().unwrap();
            g.started_at_ms = now_ms();
            g.socks_addr = socks_addr.clone();
            g.socks_bound = true;
            g.share_active = share_active;
            g.share_address = share_addr;
            g.share_last_error.clear();
            g.running = true;
        }
        self.inner.logs.set_level(&cfg.log_level);
        let old_shutdown = { self.inner.shutdown_tx.lock().unwrap().replace(shutdown_tx) };
        drop(old_shutdown);
        {
            let _guard = rt.enter();
            crate::live::start_clones_with_shutdown(&self.inner, shutdown_rx);
        }
        *self.inner.runtime.lock().unwrap() = Some(rt);
        let m = UdpgwManager::new(&self.inner);
        *self.inner.udpgw.lock().unwrap() = Some(m);
        self.inner.logs.info("engine", &format!("engine started: socks5://{socks_addr}, {} clone(s)", cfg.clones.len()));
        Ok(())
    }

    pub fn stop(&self) -> Result<(), String> {
        let clones = {
            let mut g = self.inner.state.lock().unwrap();
            if !g.running { return Ok(()); }
            let clones: Vec<Arc<Clone>> = g.clones.values().cloned().collect();
            g.running = false;
            g.clones.clear();
            g.order.clear();
            g.socks_bound = false;
            g.share_active = false;
            clones
        };
        if let Some(tx) = self.inner.shutdown_tx.lock().unwrap().take() { let _ = tx.send(true); }
        if let Some(rt) = self.inner.runtime.lock().unwrap().take() {
            rt.shutdown_timeout(Duration::from_secs(2));
        }
        self.inner.live.blocking_lock().clear();
        let m = self.inner.udpgw.lock().unwrap().take();
        if let Some(m) = m { m.close(); }
        for c in clones {
            c.close_live_session();
            c.set_state(HealthState::Stopped, "");
        }
        self.inner.logs.info("engine", "engine stopped");
        Ok(())
    }

    pub fn close(&self) -> Result<(), String> { self.stop() }

    pub fn update_config(&self, config_json: &str) -> Result<String, String> {
        let cfg = parse_config(config_json)?;
        let (old_cfg, ctx_running) = {
            let g = self.inner.state.lock().unwrap();
            (g.cfg.clone(), g.running)
        };
        if !ctx_running {
            let mut g = self.inner.state.lock().unwrap();
            g.cfg = cfg.clone();
            drop(g);
            self.inner.resolvers.sync_config(&cfg);
            self.inner.logs.set_level(&cfg.log_level);
            self.inner.logs.info("engine", format!("configuration stored ({} clones); engine idle", cfg.clones.len()));
            return Ok(must_json(&ReconcileReport { running: false, message: "configuration stored".into(), ..Default::default() }));
        }
        let transport_changed = old_cfg.transport_fingerprint() != cfg.transport_fingerprint();
        if transport_changed { self.inner.logs.info("engine", "transport tuning changed; recycling all clones"); }
        let socks_port_changed = old_cfg.socks_host != cfg.socks_host || old_cfg.socks_port != cfg.socks_port || old_cfg.hev_socks_port != cfg.hev_socks_port;
        let share_changed = old_cfg.share.enabled != cfg.share.enabled
            || (cfg.share.enabled && old_cfg.share_fingerprint() != cfg.share_fingerprint());
        if share_changed && !socks_port_changed {
            self.inner.logs.info("engine", "hotshare settings changed; rebinding SOCKS5 listener");
        }
        let mut report = ReconcileReport { running: true, ..Default::default() };
        let mut to_stop: Vec<Arc<Clone>> = Vec::new();
        let mut to_start: Vec<Arc<Clone>> = Vec::new();
        {
            let mut g = self.inner.state.lock().unwrap();
            let old = std::mem::take(&mut g.clones);
            let mut new_map: HashMap<String, Arc<Clone>> = HashMap::new();
            for cc in &cfg.clones {
                if let Some(existing) = old.get(&cc.id) {
                    if !transport_changed && existing.fingerprint == fingerprint_clone(cc) {
                        new_map.insert(cc.id.clone(), Arc::clone(existing));
                        report.kept += 1;
                        continue;
                    }
                    to_stop.push(Arc::clone(existing));
                    let fresh = Arc::new(Clone::new(Some(Arc::clone(&self.inner)), cc.clone()));
                    new_map.insert(cc.id.clone(), Arc::clone(&fresh));
                    to_start.push(fresh);
                    report.restarted += 1;
                    continue;
                }
                let fresh = Arc::new(Clone::new(Some(Arc::clone(&self.inner)), cc.clone()));
                new_map.insert(cc.id.clone(), Arc::clone(&fresh));
                to_start.push(fresh);
                report.started += 1;
            }
            for (id, existing) in old {
                if !new_map.contains_key(&id) {
                    to_stop.push(existing);
                    report.removed += 1;
                }
            }
            g.cfg = cfg.clone();
            g.clones = new_map;
            g.order = cfg.clones.iter().map(|c| c.id.clone()).collect();
            g.socks_addr = join_host_port(&cfg.socks_host, cfg.socks_port);
        }
        self.inner.resolvers.sync_config(&cfg);
        self.inner.logs.set_level(&cfg.log_level);
        for c in &to_stop {
            self.inner.logs.info("engine", format!("reconcile: stopping clone {}", c.cfg.name));
            c.stop();
        }
        if let Some(tx) = self.inner.shutdown_tx.lock().unwrap().as_ref() {
            let mut rx = tx.subscribe();
            let _ = &mut rx;
            for c in &to_start {
                c.set_state(HealthState::Connecting, "");
            }
            if let Some(rt) = self.inner.runtime.lock().unwrap().as_ref() {
                let _guard = rt.enter();
                crate::live::spawn_clone_list(&self.inner, &to_start, rx);
            }
        }
        if socks_port_changed {
            self.inner.logs.warn("engine", "SOCKS address/port change applies on the next connection; active sessions keep the old listener");
        } else if share_changed {
            report.socks_rebound = false;
        }
        if old_cfg.udpgw_enabled != cfg.udpgw_enabled || old_cfg.udpgw_port != cfg.udpgw_port || old_cfg.udpgw_remote != cfg.udpgw_remote {
            let old = self.inner.udpgw.lock().unwrap().take();
            if let Some(m) = old { m.close(); }
            *self.inner.udpgw.lock().unwrap() = Some(UdpgwManager::new(&self.inner));
            self.inner.logs.info("engine", "udpgw bridge reconfigured");
        }
        report.message = format!("applied: {} kept, {} restarted, {} started, {} removed",
            report.kept, report.restarted, report.started, report.removed);
        self.inner.logs.info("engine", format!("reconcile: {}", report.message));
        Ok(must_json(&report))
    }

    pub fn notify_network_change(&self) {
        if !self.inner.config().auto_reconnect {
            self.inner.logs.info("engine", "network_change_ignored reason=auto_reconnect_disabled");
            return;
        }
        let clones = self.inner.clone_list();
        let nudged = clones.iter().filter(|c| c.reconnect_on_network_change()).count();
        self.inner.logs.info("engine", format!("event=network_change nudged={nudged} clones={} auto_reconnect=true", clones.len()));
    }

    pub fn reconnect_all(&self) {
        if !self.is_running() { return; }
        let clones = self.inner.clone_list();
        let n = clones.iter().filter(|c| c.request_reconnect_force("manual_reconnect")).count();
        self.inner.logs.info("engine", format!("event=manual_reconnect_requested clones={n}"));
    }

    pub fn reset_stats(&self) {
        let now = Instant::now();
        for c in self.inner.clone_list() { c.reset_stats(now); }
        let m = self.inner.udpgw.lock().unwrap().clone();
        if let Some(m) = m { m.reset_stats(); }
        self.inner.reset_mapped_dns_diagnostics();
        self.inner.logs.info("engine", "traffic counters reset");
    }

    pub fn drain_logs(&self) -> String { must_json(&self.inner.logs.drain()) }
    pub fn logs(&self) -> Vec<crate::logs::LogEntry> { self.inner.logs.drain() }

    pub fn recover_clone(&self, id: &str) -> bool {
        let (c, running) = {
            let g = self.inner.state.lock().unwrap();
            (g.clones.get(id).cloned(), g.running)
        };
        let Some(c) = c else { return false };
        if !running || !c.cfg.enabled { return false; }
        c.recover_now();
        true
    }

    pub fn register_mapped_dns_mapping(&self, ip_text: &str, host: &str, ttl_seconds: i64) -> bool {
        self.inner.register_mapped_dns_mapping(ip_text, host, ttl_seconds)
    }

    pub fn snapshot(&self) -> String { must_json(&self.snapshot_value()) }

    pub fn snapshot_value(&self) -> Snapshot {
        let (running, started_at_ms, cfg, clones, socks_addr, socks_bound, share_active, share_address, share_last_error) = {
            let g = self.inner.state.lock().unwrap();
            (g.running, g.started_at_ms, g.cfg.clone(), EngineInner::clone_slice_from(&g), g.socks_addr.clone(),
             g.socks_bound, g.share_active, g.share_address.clone(), g.share_last_error.clone())
        };
        let mut snap = Snapshot {
            running, version: VERSION.to_string(), strategy: cfg.strategy.clone(),
            socks_addr: if socks_addr.is_empty() { join_host_port(&cfg.socks_host, cfg.socks_port) } else { socks_addr },
            started_at_ms: if running { started_at_ms } else { 0 },
            clones: Vec::with_capacity(clones.len()),
            share: ShareSnapshot {
                enabled: cfg.share.enabled,
                active: share_active && socks_bound,
                bind: cfg.share.bind.clone(),
                address: share_address,
                port: cfg.share.socks_port,
                http_enabled: cfg.share.http_enabled,
                auth_mode: cfg.share.auth.mode.clone(),
                last_error: share_last_error,
            },
            ..Default::default()
        };
        let (misses, last_err) = self.inner.mapped_dns_diagnostics();
        snap.mapped_dns_metadata_misses = misses;
        snap.mapped_dns_last_error = last_err;
        snap.resolvers = self.inner.resolvers.snapshot();
        snap.smart_pool = self.inner.resolvers.smart_snapshot();
        let now = Instant::now();
        let udpgw = self.inner.udpgw.lock().unwrap().clone();
        for c in &clones {
            let mut cs: CloneSnapshot = c.snapshot(now);
            let (q, usage) = self.inner.resolvers.clone_contribution(&c.cfg);
            cs.pool_queries = q;
            cs.pool_capacity_usage = usage;
            if let Some(m) = &udpgw {
                let (h, le, at) = m.clone_health_snapshot(&c.cfg.id);
                cs.udpgw_health = h; cs.udpgw_last_error = le; cs.udpgw_verified_at_ms = at;
            } else {
                cs.udpgw_health = "unknown".into();
            }
            snap.total += 1;
            if cs.enabled { snap.active += 1; }
            if cs.state == "healthy" { snap.healthy += 1; }
            snap.total_tx_bytes += cs.tx_bytes;
            snap.total_rx_bytes += cs.rx_bytes;
            snap.tx_bps += cs.tx_bps;
            snap.rx_bps += cs.rx_bps;
            snap.active_conns += cs.active_conns;
            snap.total_conns += cs.total_conns;
            snap.clones.push(cs);
        }
        if let Some(m) = &udpgw {
            snap.udpgw = m.snapshot();
            if cfg.udpgw_enabled { snap.udpgw.enabled = true; snap.udpgw.health = "listening".into(); snap.udpgw.local_addr = format!("127.0.0.1:{}", cfg.udpgw_port); }
        } else {
            snap.udpgw.enabled = cfg.udpgw_enabled;
            snap.udpgw.health = if cfg.udpgw_enabled { "unavailable".into() } else { "disabled".into() };
            snap.udpgw.local_addr = format!("127.0.0.1:{}", cfg.udpgw_port);
        }
        snap.balancer = self.inner.balancer_snapshot(&cfg);
        snap
    }

    pub fn ping(&self, request_json: &str) -> String { crate::ping::ping(self, request_json) }
}

pub fn engine_version() -> &'static str { VERSION }

