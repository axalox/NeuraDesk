//! ATK Zero (cable 373B:1154, 8K receivers 124F / 1155) and the ATK "8K Nano Dongle" 373B:1178. The
//! NK dongle 1216 is in atk.rs; this driver runs before the CompX one takes vendor 373B.
//!
//! As the original C++ BatteryHub reads them (GPL-3.0, src/drivers/atk_bitmouse.cpp, from
//! mouse_tray, github.com/Fan4Metal/mouse_tray, and ATK HUB). Not confirmed on hardware here.
//!
//! Zero, FF05:0001, 64-byte report 08:
//!   request  08 7D 72 02 00 TT CC 01 ...    TT = 00 on the cable, 01 on a receiver
//!   reply    08 72 00 .. .. CC 01 VV        status 00 = fresh; CC 07 = level, 08 = charging (02)
//!
//! 8K Nano, FF10:0001: feature report 00 `82` asked, answered as an input report
//!   82 .. .. .. .. .. .. .. BB LL           BB bit 7 charging, bits 0..6 level; LL = 0 no mouse
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::Deadline;

const VID: u16 = 0x373B;
/// The cable first: while charging it has the fresh reading.
const ZERO: [u16; 3] = [0x1154, 0x124F, 0x1155];
const ZERO_CABLE: u16 = 0x1154;
/// The 8K Nano dongle and the 1K / 8K dongles ATK's web driver reads the same way (battery-hub,
/// atk-holtek.js; 10F0 / 10F1 not tried on hardware).
const NANOS: [u16; 3] = [0x1178, 0x10F0, 0x10F1];
const LEVEL: u8 = 0x07;
const CABLE_STATE: u8 = 0x08;

pub fn zero_request(cmd: u8, cable: bool) -> [u8; 64] {
    let mut r = [0u8; 64];
    r[..8].copy_from_slice(&[0x08, 0x7D, 0x72, 0x02, 0x00, u8::from(!cable), cmd, 0x01]);
    r
}

/// The value of a fresh reply to `cmd` (report id included).
pub fn zero_parse(r: &[u8], cmd: u8) -> Option<u8> {
    (r.len() >= 8 && r[..3] == [0x08, 0x72, 0x00] && r[5] == cmd && r[6] == 0x01).then(|| r[7])
}

/// Some(Some((level, charging))) or Some(None) = no mouse linked.
pub fn nano_parse(r: &[u8]) -> Option<Option<(i32, bool)>> {
    if r.len() < 10 || r[0] != 0x82 {
        return None;
    }
    let level = i32::from(r[8] & 0x7F);
    Some((r[9] != 0 && (1..=100).contains(&level)).then_some((level, r[8] & 0x80 != 0)))
}

fn poll_zero(ctx: &mut PollContext) {
    for pid in ZERO {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0xFF05 && c.usage() == 0x0001 && c.out_len() == 64 && c.in_len() == 64);
        if colls.is_empty() {
            continue;
        }
        ctx.claim(VID, pid); // keep CompX frames off this collection, also while asleep
        let key = "atkzero:1154";
        if ctx.out.iter().any(|o| o.key == key) {
            continue;
        }
        let cable = pid == ZERO_CABLE;
        let found = colls.iter().find_map(|c| {
            let d = HidDev::open(c)?;
            let level = d.ask(&zero_request(LEVEL, cable), 500, |r| zero_parse(r, LEVEL)).filter(|&l| l <= 100)?;
            let charging = cable && d.ask(&zero_request(CABLE_STATE, cable), 500, |r| zero_parse(r, CABLE_STATE)) == Some(0x02);
            Some((i32::from(level), charging))
        });
        let Some((percent, charging)) = found else { continue };
        ctx.push(DeviceStatus {
            key: key.into(),
            name: "ATK Zero".into(),
            kind: DeviceKind::Mouse,
            via: if cable { "USB cable" } else { "2.4 GHz receiver" }.into(),
            vid: VID,
            hw: Some((VID, pid)),
            grace_sec: 1800,
            percent,
            charging,
            ..Default::default()
        });
    }
}

fn nano_read(c: &HidColl) -> Option<Option<(i32, bool)>> {
    let d = HidDev::open(c)?;
    d.flush();
    if !d.set_feature(&[0x00, 0x82]) {
        return None;
    }
    let end = Deadline::in_ms(700);
    while !end.passed() {
        if let Some(v) = nano_parse(&d.read(end.left_ms())?) {
            return Some(v);
        }
    }
    None
}

fn poll_nano(ctx: &mut PollContext) {
    for pid in NANOS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0xFF10 && c.usage() == 0x0001 && c.feat_len() >= 9 && c.in_len() >= 11);
        let Some(found) = colls.iter().find_map(nano_read) else { continue };
        // The dongle speaks this protocol: nothing else asks it.
        ctx.claim(VID, pid);
        let Some((percent, charging)) = found else { continue };
        ctx.push(DeviceStatus {
            key: format!("atknano8k:{pid:04x}"),
            name: if pid == 0x1178 { "ATK 8K Nano mouse" } else { "ATK mouse" }.into(),
            kind: DeviceKind::Mouse,
            via: "2.4 GHz receiver".into(),
            vid: VID,
            hw: Some((VID, pid)),
            grace_sec: 1800,
            percent,
            charging,
            ..Default::default()
        });
    }
}

pub fn poll(ctx: &mut PollContext) {
    poll_zero(ctx);
    poll_nano(ctx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero() {
        assert_eq!(zero_request(LEVEL, true)[..8], [0x08, 0x7D, 0x72, 0x02, 0x00, 0x00, 0x07, 0x01]);
        assert_eq!(zero_request(LEVEL, false)[5], 0x01);
        assert_eq!(zero_parse(&[0x08, 0x72, 0x00, 0, 0, 0x07, 0x01, 64], LEVEL), Some(64));
        assert_eq!(zero_parse(&[0x08, 0x72, 0xFF, 0, 0, 0x07, 0x01, 64], LEVEL), None); // error
        assert_eq!(zero_parse(&zero_request(LEVEL, false), LEVEL), None); // the request read back
    }

    #[test]
    fn nano() {
        assert_eq!(nano_parse(&[0x82, 0, 0, 0, 0, 0, 0, 0, 0x80 | 55, 1]), Some(Some((55, true))));
        assert_eq!(nano_parse(&[0x82, 0, 0, 0, 0, 0, 0, 0, 55, 0]), Some(None));
        assert_eq!(nano_parse(&[0x12, 0, 0, 0, 0, 0, 0, 0, 55, 1]), None);
    }
}
