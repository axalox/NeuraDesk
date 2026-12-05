//! Royal Kludge MG6 Pro mouse (VID 2E3C): dongles 00A6 / 00E6 (FF00:0001), cables 00A5 / 00E5
//! (FFF2:0001). As the original C++ BatteryHub reads it (GPL-3.0, src/drivers/royal_kludge.cpp,
//! from RK's web driver); one 64-byte "get battery" read on output report 0:
//!
//!   request  00 | 01 01 02 01 00 ...
//!   reply    01 01 02 AA VL VH PL PH .. .. UU    AA bit 4 = the mouse answered, V = millivolts,
//!                                                 P = level %, UU = USB plugged in
//!
//! Not confirmed on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;

const VID: u16 = 0x2E3C;
/// Cables first: a mouse on its cable and dongle is listed once.
const MODELS: [(u16, bool); 4] = [(0x00A5, true), (0x00E5, true), (0x00A6, false), (0x00E6, false)];

#[derive(Debug, PartialEq)]
pub enum Reply {
    /// Level, millivolts (0 = none), plugged in.
    Battery(i32, i32, bool),
    /// The receiver answered for a mouse that did not.
    Asleep,
}

pub fn parse(r: &[u8]) -> Option<Reply> {
    if r.len() < 11 || r[0] & 0x1F != 0x01 || r[1] & 0x0F != 0x01 || r[2] != 0x02 {
        return None;
    }
    if r[3] & 0x10 == 0 {
        return Some(Reply::Asleep);
    }
    let percent = i32::from(u16::from_le_bytes([r[6], r[7]]));
    let mv = i32::from(u16::from_le_bytes([r[4], r[5]]));
    Some(if percent > 100 { Reply::Asleep } else { Reply::Battery(percent, if (3000..=4500).contains(&mv) { mv } else { 0 }, r[10] != 0) })
}

pub fn poll(ctx: &mut PollContext) {
    for (pid, cable) in MODELS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        if ctx.out.iter().any(|o| o.key == "rk:mg6pro") {
            ctx.claim(VID, pid);
            continue;
        }
        let page = if cable { 0xFFF2 } else { 0xFF00 };
        let colls = ctx.find(VID, pid, |c| c.page() == page && c.usage() == 0x0001 && c.out_len() == 65 && c.in_len() == 65);
        let found = colls.iter().find_map(|c| {
            let d = HidDev::open(c)?;
            (0..3).find_map(|_| d.ask(&[0x00, 0x01, 0x01, 0x02, 0x01], 600, parse))
        });
        let Some(reply) = found else { continue };
        let base = DeviceStatus {
            key: "rk:mg6pro".into(),
            name: "RK MG6 Pro".into(),
            kind: DeviceKind::Mouse,
            via: if cable { "USB cable" } else { "2.4 GHz receiver" }.into(),
            hw: Some((VID, pid)),
            grace_sec: 1800,
            ..Default::default()
        };
        let s = match reply {
            Reply::Battery(percent, millivolts, plugged) => DeviceStatus { percent, millivolts, charging: plugged || cable, ..base },
            Reply::Asleep if cable => continue,
            Reply::Asleep => DeviceStatus { asleep: true, ..base },
        };
        ctx.add(s, VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies() {
        assert_eq!(parse(&[0x01, 0x01, 0x02, 0x11, 0xA0, 0x0F, 80, 0, 0, 0, 1]), Some(Reply::Battery(80, 4000, true)));
        assert_eq!(parse(&[0x01, 0x01, 0x02, 0x01, 0, 0, 0, 0, 0, 0, 0]), Some(Reply::Asleep));
        assert_eq!(parse(&[0x01, 0x02, 0x02, 0x11, 0, 0, 80, 0, 0, 0, 0]), None);
    }
}
