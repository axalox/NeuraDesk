//! BigBigWon Armor X Pro on its 2.4 GHz dongle, which poses as a wired Xbox pad (045E:0B12), so
//! XInput only says "Full". The controller keeps a Bluetooth LE side for the phone app with the
//! standard Battery Level, readable without pairing: it is found by its name "ARMOR-X...", read, and
//! let go again. It sends no charging flag, so charging is guessed from a rising level.
//!
//! As the original C++ BatteryHub reads it (GPL-3.0, src/drivers/armorx.cpp). Not tried on hardware
//! here.
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use windows::Devices::Bluetooth::BluetoothAddressType;

use super::bt_link::{Reading, cached, le_battery, le_scan, status};
use crate::device::{DeviceKind, PollContext};

pub const DONGLE: (u16, u16) = (0x045E, 0x0B12);
/// The last address the controller was heard on (0 = never).
static ADDRESS: AtomicU64 = AtomicU64::new(0);
static TREND: Mutex<Trend> = Mutex::new(Trend { raw: VecDeque::new(), smooth: VecDeque::new() });

/// Median of the last five readings; charging when it rose by 2 % over the last four of those.
struct Trend {
    raw: VecDeque<i32>,
    smooth: VecDeque<i32>,
}

impl Trend {
    fn add(&mut self, percent: i32) -> (i32, bool) {
        self.raw.push_back(percent);
        if self.raw.len() > 5 {
            self.raw.pop_front();
        }
        let mut sorted: Vec<i32> = self.raw.iter().copied().collect();
        sorted.sort_unstable();
        let n = sorted.len();
        let level = if n % 2 == 1 { sorted[n / 2] } else { (sorted[n / 2 - 1] + sorted[n / 2] + 1) / 2 };
        self.smooth.push_back(level);
        if self.smooth.len() > 4 {
            self.smooth.pop_front();
        }
        let rose = self.smooth.len() == 4 && level - self.smooth[0] >= 2;
        (level, level < 99 && rose)
    }
}

fn read() -> Option<Reading> {
    let heard = le_scan(3000, true, |a| {
        a.Advertisement().and_then(|ad| ad.LocalName()).is_ok_and(|n| n.to_string().to_uppercase().starts_with("ARMOR-X"))
    });
    if let Some(&a) = heard.first() {
        ADDRESS.store(a, Ordering::Relaxed);
    }
    let address = Some(ADDRESS.load(Ordering::Relaxed)).filter(|&a| a != 0)?;
    // The address type is not known: random first, then public.
    let raw = [BluetoothAddressType::Random, BluetoothAddressType::Public].into_iter().find_map(|t| le_battery(address, t, false))?;
    let (level, charging) = TREND.lock().ok()?.add(raw);
    Some(Reading::level(level, charging))
}

fn dongle_present() -> bool {
    super::sdi::present_ids("USB").iter().any(|id| id.to_ascii_uppercase().contains("VID_045E&PID_0B12"))
}

pub fn poll(ctx: &mut PollContext) {
    if !dongle_present() {
        return; // no Bluetooth scan for everyone else
    }
    // Not waited for: a real Xbox Series pad has the same id. Its Bluetooth is weak, so a reading is
    // kept for half an hour.
    let reading = cached("armorx", 60, 1800, false, read);
    if ADDRESS.load(Ordering::Relaxed) == 0 {
        return;
    }
    ctx.claim(DONGLE.0, DONGLE.1);
    if let Some(r) = reading {
        // One row even when the controller's address changes.
        ctx.out.push(status("armorx", "Armor X Pro".into(), DeviceKind::Gamepad, r));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charging_needs_a_sustained_rise() {
        let mut t = Trend { raw: VecDeque::new(), smooth: VecDeque::new() };
        assert_eq!(t.add(50), (50, false));
        assert_eq!(t.add(80), (65, false));
        assert_eq!(t.add(50), (50, false)); // one bounce is smoothed away
        let mut t = Trend { raw: VecDeque::new(), smooth: VecDeque::new() };
        let rising: Vec<(i32, bool)> = [40, 42, 44, 46, 48, 50].into_iter().map(|p| t.add(p)).collect();
        assert_eq!(rising.last(), Some(&(46, true)));
    }
}
