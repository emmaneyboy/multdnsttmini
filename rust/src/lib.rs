pub mod balancer;
pub mod clone;
pub mod config;
pub mod engine;
pub mod jni;
pub mod live;
pub mod listeners;
pub mod logs;
pub mod mapped_dns;
pub mod ping;
pub mod reconnect;
pub mod resolvers;
pub mod smart_pool;
pub mod smux;
pub mod socks;
pub mod stats;
pub mod transport;
pub mod udpgw;

pub const VERSION: &str = "1.0.0-rust";

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn now_ns() -> i64 {
    chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
}
