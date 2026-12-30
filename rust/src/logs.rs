use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::Mutex;

use crate::config::normalize_level;
use crate::now_ms;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LogEntry {
    pub t: i64,
    pub level: String,
    pub scope: String,
    pub msg: String,
}

struct LogInner {
    buf: VecDeque<LogEntry>,
    max: usize,
    min: i64,
    level: String,
}

pub struct LogRing {
    inner: Mutex<LogInner>,
}

fn level_value(level: &str) -> i64 {
    match level {
        "debug" => 0,
        "info" => 1,
        "warn" => 2,
        "error" => 3,
        _ => 1,
    }
}

impl LogRing {
    pub fn new(max: usize, level: &str) -> Self {
        let max = if max == 0 { 800 } else { max };
        let level = normalize_level(level);
        Self {
            inner: Mutex::new(LogInner {
                buf: VecDeque::with_capacity(max),
                max,
                min: level_value(&level),
                level,
            }),
        }
    }

    pub fn set_level(&self, level: &str) {
        let level = normalize_level(level);
        if let Ok(mut g) = self.inner.lock() {
            g.min = level_value(&level);
            g.level = level;
        }
    }

    pub fn add(&self, level: &str, scope: &str, msg: &str) {
        let level = normalize_level(level);
        let value = level_value(&level);
        let Ok(mut g) = self.inner.lock() else { return };
        if value < g.min {
            return;
        }
        if g.buf.len() == g.max {
            g.buf.pop_front();
        }
        g.buf.push_back(LogEntry {
            t: now_ms(),
            level,
            scope: scope.to_string(),
            msg: msg.to_string(),
        });
    }

    pub fn debug(&self, scope: &str, msg: impl Into<String>) { self.add("debug", scope, &msg.into()); }
    pub fn info(&self, scope: &str, msg: impl Into<String>) { self.add("info", scope, &msg.into()); }
    pub fn warn(&self, scope: &str, msg: impl Into<String>) { self.add("warn", scope, &msg.into()); }
    pub fn error(&self, scope: &str, msg: impl Into<String>) { self.add("error", scope, &msg.into()); }

    pub fn drain(&self) -> Vec<LogEntry> {
        let Ok(mut g) = self.inner.lock() else { return Vec::new() };
        g.buf.drain(..).collect()
    }

    pub fn lines(&self, limit: usize, min_level: &str) -> Vec<LogEntry> {
        let Ok(g) = self.inner.lock() else { return Vec::new() };
        let min = level_value(&normalize_level(min_level));
        let mut out: Vec<LogEntry> = g.buf.iter().filter(|e| level_value(&e.level) >= min).cloned().collect();
        if limit > 0 && out.len() > limit {
            out = out.split_off(out.len() - limit);
        }
        out
    }
}

pub fn must_json<T: Serialize>(v: &T) -> String {
    match serde_json::to_string(v) {
        Ok(s) => s,
        Err(e) => format!("{{\"error\":{}}}", serde_json::to_string(&e.to_string()).unwrap_or_else(|_| "\"json error\"".into())),
    }
}

pub fn scope_for(name: &str) -> String {
    let name = name.trim();
    if name.is_empty() { "engine".into() } else { format!("clone:{name}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_is_bounded_and_drains() {
        let l = LogRing::new(2, "debug");
        l.info("a", "1");
        l.info("a", "2");
        l.info("a", "3");
        let d = l.drain();
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].msg, "2");
        assert!(l.drain().is_empty());
    }

    #[test]
    fn level_filters_output() {
        let l = LogRing::new(10, "info");
        l.debug("a", "hidden");
        l.warn("a", "shown");
        assert_eq!(l.drain().len(), 1);
    }
}
