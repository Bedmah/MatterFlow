//! Only the timestamp of the last session input is read. No input hooks.
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};

static BLOCKED: AtomicU8 = AtomicU8::new(0);
static BARRIER: AtomicU64 = AtomicU64::new(0);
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
#[cfg(windows)]
pub fn block(mask: u8, flag: bool) {
    use windows_sys::Win32::System::SystemInformation::GetTickCount64;
    BARRIER.store(unsafe { GetTickCount64() }, Relaxed);
    if flag {
        BLOCKED.fetch_or(mask, Relaxed);
    } else {
        BLOCKED.fetch_and(!mask, Relaxed);
    }
}
#[cfg(windows)]
fn recent_input() -> Option<(u64, u64)> {
    use std::sync::Mutex;
    use windows_sys::Win32::{
        System::SystemInformation::GetTickCount64,
        UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    };
    static LAST: Mutex<Option<(u64, u64)>> = Mutex::new(None);
    if BLOCKED.load(Relaxed) != 0 {
        return None;
    }
    let mut cached = LAST.lock().ok()?;
    let now = unsafe { GetTickCount64() };
    let barrier = BARRIER.load(Relaxed);
    if let Some((at, input)) = *cached
        && now.saturating_sub(at) < 900
        && input > barrier
    {
        return Some((now, input));
    }
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return None;
    }
    let t = unsafe { GetTickCount64() };
    let at = t.checked_sub((t as u32).wrapping_sub(info.dwTime) as u64)?;
    if at <= barrier || BLOCKED.load(Relaxed) != 0 {
        return None;
    }
    *cached = Some((t, at));
    *cached
}
#[cfg(target_os = "macos")]
fn recent_input() -> Option<(u64, u64)> {
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event: u32) -> f64;
    }
    if BLOCKED.load(Relaxed) != 0 {
        return None;
    }
    let idle = unsafe { CGEventSourceSecondsSinceLastEventType(0, u32::MAX) };
    if !idle.is_finite() || idle < 0. {
        return None;
    }
    let now = jiff::Timestamp::now().as_millisecond() as u64;
    let input = now.checked_sub((idle * 1000.) as u64)?;
    (input > BARRIER.load(Relaxed)).then_some((now, input))
}
#[cfg(target_os = "macos")]
pub fn block(mask: u8, flag: bool) {
    if flag {
        BLOCKED.fetch_or(mask, Relaxed);
    } else if BLOCKED.fetch_and(!mask, Relaxed) & mask != 0 {
        BARRIER.store(jiff::Timestamp::now().as_millisecond() as u64, Relaxed);
    }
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
