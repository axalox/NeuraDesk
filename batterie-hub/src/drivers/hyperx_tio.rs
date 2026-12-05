//! HyperX wireless headsets paired to a shared "three in one" (Instant Pair) receiver, 03F0:01BF
//! or 01C5, such as the one built into another HyperX device: Cloud III S Wireless and Cloud
//! Flight 2.
//!
//! Protocol as implemented by HyperBatteryMonitor (MIT, github.com/davidsantanaalves/
//! HyperBatteryMonitor, Devices/UniversalAdditionalWirelessDevice.cs) and described by opengear
//! (docs/protocols/hyperx_ngenuity.md); requests go out on the FF90 collection. The reporter of issue
//! #1036 measured on a Cloud III S that the table comes back on FF90 and the level on FFA0; both are
//! listened to for either:
//!
//!   request  70 02              reply  71 02 .. | three records of 8 bytes from byte 3: +1 state
//!                                      (1 connected), +2 vid LE, +4 the headset's own pid LE
//!   request  50 02|slot<<6      reply  51 02|slot<<6 PP CC   (PP percent, CC 1 charging)
//!
//! The headset is asked only after the receiver's table names it; slot 0 is the receiver itself.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;
use crate::util::{Deadline, hex4};

const VID: u16 = 0x03F0;
const RECEIVERS: [u16; 2] = [0x01BF, 0x01C5];
const WAIT_MS: u64 = 800;

fn model(pid: u16) -> Option<&'static str> {
    match pid {
        0x05BE => Some("HyperX Cloud III S Wireless"),
        0x0BC1 => Some("HyperX Cloud Flight 2"),
        _ => None,
    }
}

/// The first connected headset of the receiver's table: its slot (1..3) and own product id.
pub fn headset(r: &[u8]) -> Option<(u8, u16)> {
    if r.len() < 27 || r[0] != 0x71 || r[1] != 0x02 {
        return None;
    }
    (0..3).find_map(|i| {
        let record = &r[3 + 8 * i..];
        let (vid, pid) = (u16::from_le_bytes([record[2], record[3]]), u16::from_le_bytes([record[4], record[5]]));
        (record[1] == 1 && vid == VID && model(pid).is_some()).then_some((i as u8 + 1, pid))
    })
}

/// Level and charging from the reply for `slot`.
pub fn battery(r: &[u8], slot: u8) -> Option<(i32, bool)> {
    (r.len() >= 4 && r[0] == 0x51 && r[1] == (0x02 | slot << 6) && r[2] <= 100).then(|| (i32::from(r[2]), r[3] == 1))
}

fn ask<T>(out: &HidDev, input: &HidDev, request: [u8; 2], parse: impl Fn(&[u8]) -> Option<T>) -> Option<T> {
    input.flush();
    out.flush();
    if !out.write(&request) {
        return None;
    }
    let end = Deadline::in_ms(WAIT_MS);
    while !end.passed() {
        if let Some(found) = [input, out].into_iter().find_map(|d| d.read(20).and_then(|r| parse(&r))) {
            return Some(found);
        }
    }
    None
}

pub fn poll(ctx: &mut PollContext) {
    for pid in RECEIVERS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let requests = ctx.find(VID, pid, |c| c.page() == 0xFF90 && c.out_len() >= 2);
        let replies = ctx.find(VID, pid, |c| c.page() == 0xFFA0 && c.in_len() >= 27);
        let (Some(out), Some(input)) = (requests.first(), replies.first()) else { continue };
        // The reading handle first, so no reply is missed.
        let (Some(input), Some(out)) = (HidDev::open_read_only(input), HidDev::open(out)) else { continue };
        let Some((slot, child)) = ask(&out, &input, [0x70, 0x02], headset) else { continue };
        let Some((percent, charging)) = ask(&out, &input, [0x50, 0x02 | slot << 6], |r| battery(r, slot)) else { continue };
        let s = DeviceStatus {
            key: format!("hyperx:tio:{}", hex4(child)),
            name: model(child).unwrap_or("HyperX headset").into(),
            kind: DeviceKind::Headset,
            via: "2.4 GHz receiver".into(),
            percent,
            charging,
            hw: Some((VID, pid)),
            grace_sec: 60,
            ..Default::default()
        };
        ctx.add(s, VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_names_the_headset_and_its_slot() {
        let mut r = vec![0u8; 64];
        r[..2].copy_from_slice(&[0x71, 0x02]);
        // Slot 1: another device; slot 2: a Cloud III S, connected.
        r[3..9].copy_from_slice(&[0, 1, 0xF0, 0x03, 0xBF, 0x04]);
        r[11..17].copy_from_slice(&[0, 1, 0xF0, 0x03, 0xBE, 0x05]);
        assert_eq!(headset(&r), Some((2, 0x05BE)));
        r[12] = 0;
        assert_eq!(headset(&r), None);
        assert_eq!(headset(&r[..20]), None);
    }

    #[test]
    fn only_the_asked_slot_answers() {
        assert_eq!(battery(&[0x51, 0x82, 64, 1], 2), Some((64, true)));
        assert_eq!(battery(&[0x51, 0x82, 64, 0], 1), None);
        assert_eq!(battery(&[0x51, 0x82, 0xFF, 0], 2), None);
        assert_eq!(battery(&[0x50, 0x82, 64, 0], 2), None);
    }
}
