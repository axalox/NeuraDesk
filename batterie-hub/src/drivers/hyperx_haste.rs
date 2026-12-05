//! HyperX Pulsefire Haste Wireless on its 2.4 GHz dongle 03F0:028E (#517, #567, #777).
//!
//! Protocol as documented by OpenMouse mouse-protocol (AGPL-3.0,
//! github.com/OpenMouse-Project/mouse-protocol, src/hyperx/index.ts and src/drivers/hyperx/hid.ts);
//! implemented here from those facts. Vendor collection FF00:0001, 64-byte unnumbered reports:
//!
//!   request  51 00 ...
//!   reply    51 .. .. .. LL ST     LL = level 1..100 (0 or FF = not known),
//!                                  ST = 0 on battery, 1 charging, 2 full
//!
//! Only this read is sent. Not tried on hardware by BatteryHub.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::Deadline;

const VID: u16 = 0x03F0;
const PID: u16 = 0x028E;
/// The same mouse on its cable, as the original C++ BatteryHub reads it.
const CABLE: u16 = 0x048E;
/// Pulsefire Dart dongle (Kingston).
const DART: (u16, u16) = (0x0951, 0x16E1);

/// A Dart heartbeat reply (report id 0 stripped): `51 00 00 03 LL CH`. Some(None) = another reply
/// layout, which carries no level.
pub fn dart_parse(r: &[u8]) -> Option<Option<(i32, bool)>> {
    if r.len() < 6 || r[0] != 0x51 {
        return None;
    }
    Some((r[1..4] == [0x00, 0x00, 0x03] && r[4] <= 100).then(|| (r[4] as i32, r[5] == 1)))
}

/// Pulsefire Dart: the heartbeat query of the original C++ BatteryHub (GPL-3.0,
/// src/drivers/hyperx.cpp, read there on a 16E1 dongle; from
/// github.com/santeri3700/hyperx_pulsefire_dart_reverse_engineering, CC0). Not tried here.
fn poll_dart(ctx: &mut PollContext) {
    let (vid, pid) = DART;
    if ctx.is_claimed(vid, pid) {
        return;
    }
    let colls = ctx.find(vid, pid, |c| c.page() == 0xFF00 && c.out_len() >= 2 && c.in_len() >= 6);
    let Some(found) = colls.iter().find_map(|c| HidDev::open(c)?.ask(&[0x00, 0x51], 1000, dart_parse)) else { return };
    let base = DeviceStatus {
        key: "hyperx:dart".into(),
        name: "HyperX Pulsefire Dart".into(),
        kind: DeviceKind::Mouse,
        via: "2.4 GHz receiver".into(),
        hw: Some(DART),
        grace_sec: 1800,
        ..Default::default()
    };
    let s = match found {
        Some((percent, charging)) => DeviceStatus { percent, charging, ..base },
        None => DeviceStatus { asleep: true, ..base },
    };
    ctx.add(s, vid, pid);
}
const CMD_BATTERY: u8 = 0x51;
const REPLY_MS: u64 = 500;

/// A reply (report id 0 already stripped): Some(None) = answered without a level.
fn parse(r: &[u8]) -> Option<Option<(i32, bool, bool)>> {
    if r.len() < 6 || r[0] != CMD_BATTERY || r[1..].iter().all(|&b| b == 0) {
        return None; // another report, or our own request read back
    }
    Some((1..=100).contains(&r[4]).then(|| (r[4] as i32, matches!(r[5], 1 | 2), r[5] == 2)))
}

fn read(c: &HidColl) -> Option<Option<(i32, bool, bool)>> {
    let d = HidDev::open(c)?;
    d.flush();
    if !d.write(&[0x00, CMD_BATTERY]) {
        return None;
    }
    let end = Deadline::in_ms(REPLY_MS);
    while !end.passed() {
        if let Some(v) = d.read(end.left_ms()).and_then(|r| parse(&r)) {
            return Some(v);
        }
    }
    None
}

pub fn poll(ctx: &mut PollContext) {
    poll_dart(ctx);
    for pid in [CABLE, PID] {
        poll_haste(ctx, pid);
    }
}

fn poll_haste(ctx: &mut PollContext, pid: u16) {
    if ctx.is_claimed(VID, pid) {
        return;
    }
    // Cable and receiver are one mouse: the cable's answer, read first, stands.
    if ctx.out.iter().any(|o| o.key == "hyperx:haste:028e") {
        ctx.claim(VID, pid);
        return;
    }
    let colls = ctx.find(VID, pid, |c| c.page() == 0xFF00 && c.usage() == 0x0001 && c.in_len() == 65 && c.out_len() == 65);
    if colls.is_empty() {
        return;
    }
    let base = DeviceStatus {
        key: "hyperx:haste:028e".into(),
        name: "HyperX Pulsefire Haste Wireless".into(),
        kind: DeviceKind::Mouse,
        via: if pid == CABLE { "USB cable" } else { "2.4 GHz receiver" }.into(),
        hw: Some((VID, pid)),
        grace_sec: 1800,
        ..Default::default()
    };
    let s = match colls.iter().find_map(read) {
        Some(Some((percent, charging, full))) => DeviceStatus { percent, charging, full, ..base },
        // A silent cable says nothing about the mouse on its receiver.
        _ if pid == CABLE => return,
        _ => DeviceStatus { connected: false, ..base },
    };
    ctx.add(s, VID, pid);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(level: u8, state: u8) -> [u8; 64] {
        let mut r = [0u8; 64];
        r[..6].copy_from_slice(&[CMD_BATTERY, 0, 0, 0, level, state]);
        r
    }

    #[test]
    fn dart_replies() {
        assert_eq!(dart_parse(&[0x51, 0, 0, 3, 69, 0]), Some(Some((69, false))));
        assert_eq!(dart_parse(&[0x51, 0, 2, 0xEC, 5, 0]), Some(None)); // no level in this layout
        assert_eq!(dart_parse(&[0x52, 0, 0, 3, 69, 0]), None);
    }

    #[test]
    fn replies() {
        assert_eq!(parse(&reply(80, 0)), Some(Some((80, false, false))));
        assert_eq!(parse(&reply(50, 1)), Some(Some((50, true, false))));
        assert_eq!(parse(&reply(100, 2)), Some(Some((100, true, true))));
        assert_eq!(parse(&reply(0xFF, 1)), Some(None));
        assert_eq!(parse(&reply(0, 0)), None); // the request read back
        let mut other = reply(80, 0);
        other[0] = 0x50;
        assert_eq!(parse(&other), None);
    }
}
