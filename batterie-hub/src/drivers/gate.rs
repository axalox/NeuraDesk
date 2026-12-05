//! Receivers that must not be asked often. A Razer Barracuda X was reported going mute, and a HyperX
//! Cloud Stinger 2 Wireless dropping its link, until the receiver was replugged, while the original C++
//! BatteryHub asked them on every read (its 1.1.3 fix: razer_barracuda_gate.h, hyperx_stinger2_gate.h).
//! As there: at most one query a minute, a receiver that appears while the app runs is left alone
//! first, and failed queries back off from 2 to 5 minutes (30 there; shorter here, so a headset
//! switched on again shows soon). In between the last answer is shown.
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::device::DeviceStatus;

const GAP: Duration = Duration::from_secs(60);
const SETTLE: Duration = Duration::from_secs(15);
const BACKOFF_SECS: u64 = 120;
const MAX_BACKOFF_SECS: u64 = 300;
/// Not seen for this long, the receiver was unplugged (or reads are this far apart): it starts over.
const GONE: Duration = Duration::from_secs(150);
/// A receiver first seen this long after the app's first query was plugged in while it ran.
const STARTUP: Duration = Duration::from_secs(30);

struct Slot {
    seen: Instant,
    next: Instant,
    failures: u32,
    good: Option<DeviceStatus>,
    shown: Option<DeviceStatus>,
}

#[derive(Default)]
struct Gates {
    started: Option<Instant>,
    slots: HashMap<String, Slot>,
}

impl Gates {
    /// Some(status) to show now without asking; None when the receiver may be asked.
    fn hold(&mut self, id: &str, now: Instant) -> Option<Option<DeviceStatus>> {
        let started = *self.started.get_or_insert(now);
        let settle = if now.duration_since(started) > STARTUP { SETTLE } else { Duration::ZERO };
        let fresh = |wait| Slot { seen: now, next: now + wait, failures: 0, good: None, shown: None };
        let slot = self.slots.entry(id.to_string()).or_insert_with(|| fresh(settle));
        // Asked at once: with a long refresh interval every read comes this late, so a second wait
        // would never end.
        if now.duration_since(slot.seen) > GONE {
            *slot = fresh(Duration::ZERO);
        }
        slot.seen = now;
        (now < slot.next).then(|| slot.shown.clone())
    }

    /// Records an answer (None: no answer) and returns what to show. After a single failure the last
    /// good reading is shown asleep; after a second one, `off`.
    fn done(&mut self, id: &str, now: Instant, answer: Option<DeviceStatus>, off: DeviceStatus) -> Option<DeviceStatus> {
        let slot = self.slots.get_mut(id)?;
        let shown = match answer {
            Some(mut s) => {
                slot.failures = 0;
                slot.next = now + GAP;
                s.stamp_measurement(); // a repeat must not count as a new reading
                slot.good = (s.connected && s.percent >= 0).then(|| s.clone());
                s
            }
            None => {
                slot.failures += 1;
                let wait = (BACKOFF_SECS << (slot.failures - 1).min(4)).min(MAX_BACKOFF_SECS);
                slot.next = now + Duration::from_secs(wait);
                match &slot.good {
                    Some(good) if slot.failures == 1 => DeviceStatus { asleep: true, ..good.clone() },
                    _ => off,
                }
            }
        };
        slot.shown = Some(shown.clone());
        Some(shown)
    }
}

/// The status of the receiver `id` (its HID path): `read` is called only when it may be asked again.
/// None while a newly plugged receiver settles. `off` is shown when it stays unanswered.
pub fn gated(id: &str, off: DeviceStatus, read: impl FnOnce() -> Option<DeviceStatus>) -> Option<DeviceStatus> {
    static GATES: OnceLock<Mutex<Gates>> = OnceLock::new();
    let gates = GATES.get_or_init(Default::default);
    let lock = || gates.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(shown) = lock().hold(id, Instant::now()) {
        return shown;
    }
    let answer = read(); // not under the lock: a query takes seconds
    lock().done(id, Instant::now(), answer, off)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_query_a_minute_and_back_off() {
        let mut g = Gates::default();
        let t = Instant::now();
        let at = |s: u64| t + Duration::from_secs(s);
        let off = || DeviceStatus { connected: false, ..Default::default() };
        let good = || DeviceStatus { connected: true, percent: 80, ..Default::default() };
        assert!(g.hold("a", at(0)).is_none()); // at start-up: asked at once
        g.done("a", at(0), Some(good()), off());
        assert_eq!(g.hold("a", at(10)).flatten().map(|s| s.percent), Some(80));
        assert!(g.hold("a", at(60)).is_none());
        // One failure keeps the level, dimmed, for two minutes; the next one shows it off.
        let s = g.done("a", at(60), None, off()).unwrap();
        assert!(s.asleep && s.percent == 80);
        assert!(g.hold("a", at(170)).is_some());
        assert!(g.hold("a", at(181)).is_none());
        assert!(!g.done("a", at(181), None, off()).unwrap().connected);
        for s in (200..420).step_by(100) {
            assert!(g.hold("a", at(s)).is_some()); // 4 minutes now
        }
        assert!(g.hold("a", at(422)).is_none());
        // The third failure waits 5 minutes, not 8: the longest pause.
        g.done("a", at(422), None, off());
        for s in (500..=700).step_by(100) {
            assert!(g.hold("a", at(s)).is_some());
        }
        assert!(g.hold("a", at(723)).is_none());
        // Plugged in while the app runs: it settles first. Not seen for a while: it starts over.
        assert_eq!(g.hold("b", at(500)).map(|s| s.is_none()), Some(true));
        assert!(g.hold("b", at(516)).is_none());
        assert!(g.hold("a", at(900)).is_none());
    }
}
