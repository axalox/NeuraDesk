//! Press Play ICARUS V2 Nearlink mouse (7768:6434), as the original C++ BatteryHub reads it
//! (GPL-3.0, src/drivers/pressplay_icarus.cpp). FFB2:0001, 64-byte report 06, sent as a HID output
//! report:
//!
//!   request  06 05 00 ...
//!   reply    06 05 26 .. [13] level %
//!
//! The AJAZZ AJ159NL P of the same file is left out: it is only read after replaying the vendor app's
//! setup commands. Not confirmed on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;

const VID: u16 = 0x7768;
const PID: u16 = 0x6434;
const REQUEST: [u8; 2] = [0x06, 0x05];

pub fn parse(r: &[u8]) -> Option<i32> {
    (r.len() > 13 && r[..3] == [0x06, 0x05, 0x26] && r[13] <= 100).then(|| i32::from(r[13]))
}

pub fn poll(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let colls = ctx.find(VID, PID, |c| c.page() == 0xFFB2 && c.usage() == 0x0001 && c.in_len() == 64 && c.out_len() == 64);
    let found = colls.iter().find_map(|c| HidDev::open(c)?.set_output_and_read(&REQUEST, 500).and_then(|r| parse(&r)));
    let Some(percent) = found else { return };
    let s = DeviceStatus {
        key: "pressplay:icarus-v2".into(),
        name: "Press Play ICARUS V2".into(),
        kind: DeviceKind::Mouse,
        via: "2.4 GHz receiver".into(),
        hw: Some((VID, PID)),
        grace_sec: 1800,
        percent,
        ..Default::default()
    };
    ctx.add(s, VID, PID);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies() {
        let mut r = [0u8; 64];
        r[..3].copy_from_slice(&[0x06, 0x05, 0x26]);
        r[13] = 58;
        assert_eq!(parse(&r), Some(58));
        r[2] = 0;
        assert_eq!(parse(&r), None);
        assert_eq!(parse(&REQUEST), None);
    }
}
