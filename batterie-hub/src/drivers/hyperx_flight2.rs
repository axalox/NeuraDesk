//! HyperX Cloud Flight 2 on its 2.4 GHz dongle (03F0:0AC1). The dongle takes no request: the
//! headset pushes its state on the vendor collection FF90:FF00 (64-byte reports):
//!
//!   FB 13 00 LL        level %, one report for every step (byte 4 is a charge stage, not a flag)
//!   FB 09 01 / 00      the cable put in / pulled out (the only charging state)
//!   FB 0A 00 / 01      the headset off / on
//!   51 02 LL           level as it connects
//!   45 02 ..           heartbeat, some 70 a second, ignored
//!
//! Protocol measured on one by vigil-watt (github.com/evren-oct/vigil-watt,
//! docs/hardware/brands/hyperx-cf2.md, as listed in BrimDeck). Windows drops reports that arrive
//! while nothing reads, so a small thread keeps the collection open read-only and records them;
//! nothing is ever sent. Until the first level the headset shows as "?". Not tried on hardware here.
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};

const VID: u16 = 0x03F0;
const PID: u16 = 0x0AC1;
const READ_MS: u32 = 2000;
/// Reads failing at once, in a row (the dongle was unplugged), before the thread gives up.
const MAX_FAILS: u32 = 10;
/// The thread ends when no read of the devices has seen the dongle for this long.
const STALE: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct State {
    level: Option<i32>,
    measured_at: Option<u64>,
    charging: bool,
    off: bool,
}

struct Slot {
    state: State,
    /// The collection the listener holds, and which listener that is.
    path: Option<String>,
    generation: u32,
    seen: Option<Instant>,
}

static SLOT: Mutex<Slot> = Mutex::new(Slot { state: State { level: None, measured_at: None, charging: false, off: false }, path: None, generation: 0, seen: None });

fn slot() -> MutexGuard<'static, Slot> {
    SLOT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes one pushed report into `state`, `at` being now.
fn remember(state: &mut State, r: &[u8], at: u64) {
    let level = match *r {
        [0xFB, 0x13, _, level, ..] | [0x51, 0x02, level, ..] if level <= 100 => level,
        [0xFB, 0x09, on @ 0..=1, ..] => {
            state.charging = on == 1;
            return;
        }
        [0xFB, 0x0A, on @ 0..=1, ..] => {
            state.off = on == 0;
            return;
        }
        _ => return,
    };
    (state.level, state.measured_at, state.off) = (Some(i32::from(level)), Some(at), false);
}

fn wanted(generation: u32) -> bool {
    let g = slot();
    g.generation == generation && g.path.is_some() && g.seen.is_some_and(|t| t.elapsed() < STALE)
}

fn listen(generation: u32, c: HidColl) {
    if let Some(d) = HidDev::open_read_only(&c) {
        let mut fails = 0;
        // Heartbeats keep the reads coming, so "still wanted" is checked once a second.
        let mut checked = Instant::now();
        while fails < MAX_FAILS {
            if checked.elapsed() >= Duration::from_secs(1) {
                if !wanted(generation) {
                    break;
                }
                checked = Instant::now();
            }
            let started = Instant::now();
            match d.read(READ_MS) {
                Some(r) => {
                    fails = 0;
                    if r.first() != Some(&0x45) {
                        remember(&mut slot().state, &r, crate::history::now_secs());
                    }
                }
                // A timeout takes the whole READ_MS; a read that fails at once means a dead handle.
                None if started.elapsed() < Duration::from_millis(u64::from(READ_MS) / 2) => {
                    fails += 1;
                    std::thread::sleep(Duration::from_millis(500));
                }
                None => fails = 0,
            }
        }
    }
    let mut g = slot();
    if g.generation == generation {
        g.path = None;
    }
}

pub fn poll(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID) || crate::device::is_ignored(VID, PID) {
        slot().path = None;
        return;
    }
    let Some(c) = ctx.find(VID, PID, |c| c.page() == 0xFF90 && c.in_len() >= 64).into_iter().next() else {
        let mut g = slot();
        (g.path, g.state) = (None, State::default());
        return;
    };
    let (state, start) = {
        let mut g = slot();
        g.seen = Some(Instant::now());
        let start = (g.path.as_deref() != Some(c.path.as_str())).then(|| {
            g.generation = g.generation.wrapping_add(1);
            g.path = Some(c.path.clone());
            g.generation
        });
        (g.state, start)
    };
    if let Some(generation) = start {
        let c = c.clone();
        if std::thread::Builder::new().name("hyperx flight2 listener".into()).stack_size(64 * 1024).spawn(move || listen(generation, c)).is_err() {
            slot().path = None;
        }
    }
    let status = DeviceStatus {
        key: "hyperx:cloud-flight-2".into(),
        name: "HyperX Cloud Flight 2".into(),
        kind: DeviceKind::Headset,
        via: "2.4 GHz receiver".into(),
        vid: VID,
        hw: Some((VID, PID)),
        // A level comes only when it changes.
        grace_sec: 3600,
        connected: !state.off,
        percent: state.level.unwrap_or(-1),
        measured_at: state.measured_at,
        charging: state.charging,
        ..Default::default()
    };
    ctx.add(status, VID, PID);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pushed_reports() {
        let mut s = State::default();
        remember(&mut s, &[0xFB, 0x13, 0x00, 0x28, 0x5F], 10); // 40 % on battery, as recorded
        assert_eq!(s, State { level: Some(40), measured_at: Some(10), ..Default::default() });
        remember(&mut s, &[0xFB, 0x09, 0x01, 0x00], 11);
        remember(&mut s, &[0xFB, 0x13, 0x00, 0x5E, 0x00], 12); // 94 % while charging
        assert_eq!(s, State { level: Some(94), measured_at: Some(12), charging: true, off: false });
        remember(&mut s, &[0xFB, 0x09, 0x00, 0x00], 13);
        remember(&mut s, &[0xFB, 0x0A, 0x00, 0x00], 14);
        assert!(!s.charging && s.off);
        remember(&mut s, &[0x51, 0x02, 0x2C, 0x00, 0x1A, 0x00], 15); // 44 % as it connects
        assert_eq!((s.level, s.off), (Some(44), false));
        let before = s;
        remember(&mut s, &[0x45, 0x02, 0x00, 0x00], 16);
        remember(&mut s, &[0xFB, 0x13, 0x00, 0xC8], 17);
        remember(&mut s, &[0xFB], 18);
        assert_eq!(s, before);
    }
}
