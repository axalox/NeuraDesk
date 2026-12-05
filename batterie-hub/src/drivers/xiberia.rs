//! XIBERIA headsets on their 36F9 receivers: T10 (36F9:F001), K06S (F002), T7 (F008), K03S (F016).
//!
//! As documented by the original C++ BatteryHub 1.1.3 (GPL-3.0, src/drivers/headset_chips.cpp), which
//! cites Voltide, BrimDeck, myfinder-device-battery (the K06S answers on FF90:0001) and CMAKE_K03.
//! Output report 55 on a vendor collection FF90, FF82 or FF00 (usage 1, 64 bytes each way):
//!
//!   T7, K06S   request 55 65 00        reply 55 65 00 LL           LL = level 1..100
//!   T10, K03S  request 55 10 01        reply 55 10 01 .. LK .. LL  LK = 1 on 2.4 GHz, LL & 7F = level
//!
//! Only these reads are sent, and a receiver is listed only once it answers. No charging state. Not
//! confirmed on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};

const VID: u16 = 0x36F9;
const MODELS: [(u16, &str); 4] = [(0xF001, "XIBERIA T10"), (0xF002, "XIBERIA K06S"), (0xF008, "XIBERIA T7"), (0xF016, "XIBERIA K03S")];
const LEN: u16 = 64;
const REPLY_MS: u64 = 500;

/// The level in a reply to `55 65 00` (report id included); 0 is the request read back.
pub fn parse_actions(r: &[u8]) -> Option<i32> {
    (r.len() >= 4 && r[..3] == [0x55, 0x65, 0x00] && (1..=100).contains(&r[3])).then(|| i32::from(r[3]))
}

/// The level in a reply to `55 10 01`, when the headset is on its 2.4 GHz link.
pub fn parse_status(r: &[u8]) -> Option<i32> {
    let ok = r.len() >= 8 && r[..3] == [0x55, 0x10, 0x01] && r[4] == 0x01 && r[7] & 0x7F <= 100;
    ok.then(|| i32::from(r[7] & 0x7F))
}

/// The K03S on 36F9:C001 (myfinder-device-battery, engine/families/builtin/xiberia_k03s_c001.json,
/// verified by its owner): request `55 65 01`, reply `55 65 LL ST`, ST = 02 on battery, 04 full.
/// Other states (off, on power) carry no level.
const K03S_C001: u16 = 0xC001;

pub fn parse_c001(r: &[u8]) -> Option<(i32, bool)> {
    if r.len() < 4 || r[..2] != [0x55, 0x65] {
        return None;
    }
    match (r[2], r[3]) {
        (level @ 1..=100, 0x02) => Some((level.into(), false)),
        (100, 0x04) => Some((100, true)),
        _ => None,
    }
}

fn poll_c001(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, K03S_C001) {
        return;
    }
    let colls = ctx.find(VID, K03S_C001, |c| c.page() == 0xFF90 && c.usage() == 0x0001 && c.in_len() >= LEN && c.out_len() >= LEN);
    let Some((percent, full)) = colls.iter().find_map(|c| HidDev::open(c)?.ask(&[0x55, 0x65, 0x01], 800, parse_c001)) else { return };
    let s = DeviceStatus {
        key: "xiberia:c001".into(),
        name: "XIBERIA K03S".into(),
        kind: DeviceKind::Headset,
        via: "2.4 GHz receiver".into(),
        hw: Some((VID, K03S_C001)),
        grace_sec: 600,
        percent,
        full,
        ..Default::default()
    };
    ctx.add(s, VID, K03S_C001);
}

fn read(c: &HidColl) -> Option<i32> {
    let d = HidDev::open(c)?;
    d.ask(&[0x55, 0x65, 0x00], REPLY_MS, parse_actions).or_else(|| d.ask(&[0x55, 0x10, 0x01], REPLY_MS, parse_status))
}

pub fn poll(ctx: &mut PollContext) {
    poll_c001(ctx);
    for (pid, name) in MODELS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| {
            matches!(c.page(), 0xFF90 | 0xFF82 | 0xFF00) && c.usage() == 0x0001 && c.in_len() == LEN && c.out_len() == LEN
        });
        let Some(percent) = colls.iter().find_map(read) else { continue };
        let s = DeviceStatus {
            key: format!("xiberia:{pid:04x}"),
            name: name.into(),
            kind: DeviceKind::Headset,
            via: "2.4 GHz receiver".into(),
            hw: Some((VID, pid)),
            grace_sec: 600,
            percent,
            ..Default::default()
        };
        ctx.add(s, VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn k03s_c001() {
        assert_eq!(parse_c001(&[0x55, 0x65, 79, 0x02]), Some((79, false)));
        assert_eq!(parse_c001(&[0x55, 0x65, 100, 0x04]), Some((100, true)));
        assert_eq!(parse_c001(&[0x55, 0x65, 79, 0x1A]), None); // off
        assert_eq!(parse_c001(&[0x55, 0x65, 0x01, 0x00]), None); // the request read back
    }

    #[test]
    fn replies() {
        assert_eq!(parse_actions(&[0x55, 0x65, 0x00, 73]), Some(73));
        assert_eq!(parse_actions(&[0x55, 0x65, 0x00, 0x00]), None); // the request read back
        assert_eq!(parse_actions(&[0x55, 0x65, 0x01, 73]), None);
        let linked = [0x55, 0x10, 0x01, 0, 0x01, 0, 0, 0x80 | 64];
        assert_eq!(parse_status(&linked), Some(64));
        let mut wired = linked;
        wired[4] = 2;
        assert_eq!(parse_status(&wired), None);
    }
}
