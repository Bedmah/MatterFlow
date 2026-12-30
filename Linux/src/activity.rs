//! Only the timestamp of the last session input is read. No input hooks.
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

#[derive(Default, Clone)]
pub struct Settings(Arc<AtomicU64>);
impl Settings {
    pub fn update(&self, c: &Value) {
        let t = &c["UserStatusAwayTimeout"];
        let secs = t
            .as_u64()
            .or_else(|| t.as_str()?.parse().ok())
            .filter(|v| *v > 0)
            .unwrap_or(300);
        let off = c["EnableUserStatuses"] == "false" || c["EnableUserStatuses"] == false;
        self.0
            .store(if off { 1 } else { secs.saturating_mul(1000) }, Relaxed);
    }
}
static INPUT: AtomicU64 = AtomicU64::new(0);
fn now() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    1 + START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis() as u64
}
pub fn record_input() {
    INPUT.store(now(), Relaxed)
}
fn recent_input() -> Option<(u64, u64)> {
    let input = INPUT.load(Relaxed);
    (input != 0).then(|| (now(), input))
}

#[derive(Default)]
pub(crate) struct Activity {
    credited: Option<u64>,
    last_sent: u64,
    idle: bool,
    away_check: bool,
}
impl Activity {
    pub(crate) fn sample(&mut self, cfg: &Settings) -> Option<bool> {
        let timeout = match cfg.0.load(Relaxed) {
            0 => 300000,
            1 => return None,
            n => n,
        };
        let Some((now, input)) = recent_input() else {
            self.idle = true;
            return None;
        };
        self.observe(now, input, timeout)
    }
    fn observe(&mut self, now: u64, input: u64, timeout: u64) -> Option<bool> {
        let interval = (timeout / 3).clamp(2000, 60000);
        let elapsed = now.saturating_sub(self.last_sent);
        let idle = now.saturating_sub(input);
        // Never count a foreground window, a socket ping or the same input twice.
        if idle >= timeout && !self.away_check && elapsed >= timeout {
            self.away_check = true;
            self.idle = true;
            return Some(false); // The server checks its own threshold and manual flag.
        }
        if idle > interval {
            self.idle = true;
            return None;
        }
        if self.credited.is_some_and(|last| last >= input) {
            return None;
        }
        if self.credited.is_none() || self.idle || elapsed >= interval {
            self.credited = Some(input);
            self.idle = false;
            self.last_sent = now;
            self.away_check = false;
            return Some(true);
        }
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_input_only_and_server_timeout() {
        let mut a = Activity::default();
        for (now, input, want) in [
            (100000, 100000, Some(true)),
            (102000, 101999, None),
            (110000, 109999, Some(true)),
            (122000, 109999, None),
            (140001, 109999, Some(false)),
            (150001, 109999, None),
            (150002, 150002, Some(true)),
        ] {
            assert_eq!(a.observe(now, input, 30000), want)
        }
        assert_eq!(Activity::default().observe(200000, 1, 300000), None);
    }
}
