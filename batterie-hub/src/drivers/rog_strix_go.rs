//! ASUS ROG Strix Go 2.4 headset over its USB-C 2.4 GHz dongle (VID 0B05, PID 18D6), and the
//! Electro Punk edition of the same headset (PID 194F).
//!
//! The read is the one ASUS Armoury Crate makes, as seen in a USB capture of it with the headset
//! on its dongle (the request about every 5.4 s, the answer read back about 45 ms later). Vendor
//! collection FF00:0001 on interface 3, feature report FF, 64 bytes:
//!
//!   SET_FEATURE  FF 08 00 FD 04 12 F1 03 52 01        status request (read only)
//!   GET_FEATURE  FF LN .. FE .. .. .. .. [8] 1 = headset connected
//!                                        [10] state: 1..4 = on power / charging
//!                                        [11..12] cell voltage, mV, little-endian
//!                                        [21..22] sleep timer
//!
//! LN is 1B in a fresh answer. While the headset does not answer (switched off, or asleep after
//! its idle timer; the two look the same), the dongle hands back its last copy with LN 01 and
//! stale values, which is not a reading. The same copy can come back while the headset is on when
//! another app asks at the same moment, so a read is tried a few times, and the headset shows
//! asleep only when every try gives the copy.
//!
//! The headset only reports its cell voltage. The level uses the steps Armoury Crate uses for this
//! headset, with other limits while charging, since the charger raises the voltage. On battery: up
//! to 3.67 V 25 %, up to 3.76 V 50 %, up to 3.93 V 75 %, above 100 %. Charging: up to 3.97 V 25 %,
//! up to 4.06 V 50 %, up to 4.11 V 75 %, above 100 %. As in Armoury Crate, the level is held: on
//! battery it only falls, while charging it only rises, so a voltage on a step does not make it
//! jump and plugging in does not make it drop. A voltage of 0 gives no level.
//!
//! Checked on a Strix Go 2.4 (18D6) side by side with Armoury Crate: the same level on battery,
//! charging, plugging in and unplugging; asleep and switched off show asleep. The hold starts over
//! when the dongle is plugged in again or BatteryHub restarts, so a level first read on the cable
//! (25 % at 3.87 V) stays after unplugging, where the battery steps read 50 %, until then. The
//! Electro Punk (194F) is the same headset in another colour, on its own product id that Armoury
//! Crate lists with it, but was not tried here. Nothing that changes a setting is sent.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use std::collections::HashMap;
use std::sync::Mutex;

const VID: u16 = 0x0B05;
/// (pid, key, name)
const MODELS: [(u16, &str, &str); 2] = [(0x18D6, "rog:strixgo24", "ROG Strix Go 2.4"), (0x194F, "rog:strixgo24ep", "ROG Strix Go 2.4 Electro Punk")];
const REPORT: u8 = 0xFF;
const REQUEST: [u8; 10] = [REPORT, 0x08, 0x00, 0xFD, 0x04, 0x12, 0xF1, 0x03, 0x52, 0x01];
/// Wait before the answer is read back (Armoury Crate waits about 45 ms; 30 ms is enough here).
const WAIT_MS: u64 = 30;
/// Step tops in mV (25 / 50 / 75 %), as Armoury Crate uses them for this headset.
const STEPS_BATTERY: [i32; 3] = [3670, 3760, 3930];
const STEPS_CHARGING: [i32; 3] = [3970, 4060, 4110];

#[derive(Debug, PartialEq, Eq)]
pub struct Status {
    pub connected: bool,
    pub charging: bool,
    pub millivolts: i32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Reply {
    Fresh(Status),
    /// The dongle's last copy: the headset did not answer.
    Stale,
}

pub fn request() -> [u8; 64] {
    let mut r = [0u8; 64];
    r[..REQUEST.len()].copy_from_slice(&REQUEST);
    r
}

/// Decodes the feature report read back (report ID included).
pub fn decode(r: &[u8]) -> Option<Reply> {
    if r.len() < 23 || r[0] != REPORT || r[3] != 0xFE {
        return None;
    }
    if r[1] < 0x12 {
        return Some(Reply::Stale);
    }
    Some(Reply::Fresh(Status { connected: r[8] == 1, charging: (1..=4).contains(&r[10]), millivolts: i32::from(u16::from_le_bytes([r[11], r[12]])) }))
}

/// Level step for one reading; None when there is no voltage.
pub fn step(millivolts: i32, charging: bool) -> Option<i32> {
    if millivolts <= 0 {
        return None;
    }
    let tops = if charging { &STEPS_CHARGING } else { &STEPS_BATTERY };
    Some(tops.iter().zip([25, 50, 75]).find(|&(&top, _)| millivolts <= top).map_or(100, |(_, p)| p))
}

/// The hold: on battery the level only falls, while charging it only rises.
pub fn hold(last: Option<i32>, now: i32, charging: bool) -> i32 {
    match last {
        Some(l) if charging => now.max(l),
        Some(l) => now.min(l),
        None => now,
    }
}

/// The held level per product, while its dongle stays plugged in.
static HELD: Mutex<Option<HashMap<u16, i32>>> = Mutex::new(None);

/// Attempts per read. The dongle keeps one answer: when Armoury Crate (or another reader) asks at
/// the same moment, ours can come back as the stale copy although the headset is on (seen here
/// while charging, with three readers), so the request is sent again (as blackshark_v3x does). Only
/// a stale copy every time means the headset is off or asleep.
const TRIES: usize = 4;

fn read(c: &HidColl) -> Option<Reply> {
    let d = HidDev::open_feature_only(c).or_else(|| HidDev::open(c))?;
    let mut stale = false;
    for _ in 0..TRIES {
        if !d.set_feature(&request()) {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(WAIT_MS));
        match d.get_feature(REPORT).as_deref().and_then(decode) {
            Some(Reply::Fresh(st)) => return Some(Reply::Fresh(st)),
            Some(Reply::Stale) => stale = true,
            None => {}
        }
    }
    stale.then_some(Reply::Stale)
}

pub fn poll(ctx: &mut PollContext) {
    for (pid, key, name) in MODELS {
        let colls = ctx.find(VID, pid, |c| c.iface == 3 && c.page() == 0xFF00 && c.usage() == 0x0001 && c.feat_len() >= 23);
        let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
        let held = held.get_or_insert_with(HashMap::new);
        if colls.is_empty() {
            held.remove(&pid);
            continue;
        }
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let base = DeviceStatus {
            key: key.into(),
            name: name.into(),
            kind: DeviceKind::Headset,
            via: "2.4 GHz dongle".into(),
            hw: Some((VID, pid)),
            grace_sec: 1800,
            ..Default::default()
        };
        let s = match colls.iter().find_map(read) {
            Some(Reply::Fresh(st)) if st.connected => {
                let percent = step(st.millivolts, st.charging).map(|p| {
                    let p = hold(held.get(&pid).copied(), p, st.charging);
                    held.insert(pid, p);
                    p
                });
                DeviceStatus { percent: percent.unwrap_or(-1), charging: st.charging, millivolts: st.millivolts, ..base }
            }
            // Dongle plugged in, headset switched off or asleep.
            Some(Reply::Fresh(_) | Reply::Stale) => DeviceStatus { asleep: true, ..base },
            None => DeviceStatus { connected: false, ..base },
        };
        ctx.add(s, VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(head: &[u8]) -> Vec<u8> {
        let mut f = vec![0u8; 64];
        f[..head.len()].copy_from_slice(head);
        f
    }

    #[test]
    fn request_frame() {
        assert_eq!(request()[..10], [0xFF, 0x08, 0x00, 0xFD, 0x04, 0x12, 0xF1, 0x03, 0x52, 0x01]);
        assert!(request()[10..].iter().all(|&b| b == 0));
    }

    #[test]
    fn decodes_a_real_answer() {
        // Read from a Strix Go 2.4 on battery: 3744 mV (Armoury Crate: 50 %), sleep timer 180.
        let r =
            frame(&[0xFF, 0x1B, 0x05, 0xFE, 0x12, 0x04, 0x1F, 0x14, 0x01, 0x03, 0x05, 0xA0, 0x0E, 0x40, 0x12, 0x01, 0x00, 0x17, 0x25, 0x05, 0x20, 0xB4, 0x00]);
        let Some(Reply::Fresh(st)) = decode(&r) else { panic!() };
        assert_eq!(st, Status { connected: true, charging: false, millivolts: 3744 });
        assert_eq!(step(st.millivolts, st.charging), Some(50));
    }

    #[test]
    fn decodes_charging() {
        // Read from the same headset on its cable: state 01, 3870 mV (Armoury Crate: 25 %).
        let r =
            frame(&[0xFF, 0x1B, 0x05, 0xFE, 0x12, 0x04, 0x1F, 0x14, 0x01, 0x0A, 0x01, 0x1E, 0x0F, 0x40, 0x12, 0x01, 0x01, 0x17, 0x25, 0x05, 0x20, 0xB4, 0x00]);
        let Some(Reply::Fresh(st)) = decode(&r) else { panic!() };
        assert_eq!(st, Status { connected: true, charging: true, millivolts: 3870 });
        assert_eq!(step(st.millivolts, st.charging), Some(25));
    }

    #[test]
    fn stale_copy_and_foreign_frames() {
        // Read from the same dongle while the headset was switched off: the last copy, LN 01.
        let r =
            frame(&[0xFF, 0x01, 0x00, 0xFE, 0x12, 0x04, 0x1F, 0x14, 0x01, 0x03, 0x05, 0x7F, 0x0E, 0x40, 0x12, 0x01, 0x01, 0x17, 0x25, 0x05, 0x20, 0xB4, 0x00]);
        assert_eq!(decode(&r), Some(Reply::Stale));
        assert_eq!(decode(&frame(&[0xFE, 0x1B, 0x05, 0xFE])), None);
        assert_eq!(decode(&frame(&[0xFF, 0x1B, 0x05, 0xFD])), None);
        assert_eq!(decode(&[0xFF, 0x1B]), None);
        let Some(Reply::Fresh(off)) = decode(&frame(&[0xFF, 0x1B, 0x05, 0xFE, 0, 0, 0, 0, 0x00, 0, 0x05])) else { panic!() };
        assert!(!off.connected);
    }

    #[test]
    fn steps() {
        assert_eq!(step(0, false), None);
        let battery = [(3600, 25), (3670, 25), (3671, 50), (3760, 50), (3761, 75), (3930, 75), (3931, 100)];
        for (mv, p) in battery {
            assert_eq!(step(mv, false), Some(p), "{mv} mV on battery");
        }
        let charging = [(3958, 25), (3970, 25), (3971, 50), (4060, 50), (4061, 75), (4110, 75), (4111, 100)];
        for (mv, p) in charging {
            assert_eq!(step(mv, true), Some(p), "{mv} mV charging");
        }
    }

    #[test]
    fn hold_only_moves_one_way() {
        assert_eq!(hold(None, 75, false), 75);
        assert_eq!(hold(Some(50), 75, false), 50); // on battery a bounce up is ignored
        assert_eq!(hold(Some(75), 50, false), 50);
        assert_eq!(hold(Some(50), 25, true), 50); // plugged in: the charging step reads lower
        assert_eq!(hold(Some(50), 75, true), 75);
        assert_eq!(hold(Some(25), 50, false), 25); // a level first read on the cable holds after unplugging
    }
}
