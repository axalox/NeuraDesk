//! CHERRY XTRFY M50 Wireless on its 2.4 GHz dongle (046A:01D3).
//!
//! Worked out from the owner's USBPcap capture of CHERRY's software (issue #1044, 99 % shown all
//! along). Vendor collection FFA0:0002, 64-byte reports:
//!
//!   request  A0 02 00 ...
//!   reply    A1 02 04 01 18 00 02 11 <vid pid> 02 13 <6 bytes> 02 25 LL 02 26 ..    LL = level %
//!
//! Only this read is sent. One captured level; the charging state is not known. Not tried on
//! hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;

const VID: u16 = 0x046A;
const PID: u16 = 0x01D3;

fn parse(r: &[u8]) -> Option<i32> {
    (r.len() >= 23 && r[..2] == [0xA1, 0x02] && r[20..22] == [0x02, 0x25] && (1..=100).contains(&r[22])).then(|| i32::from(r[22]))
}

pub fn poll(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let colls = ctx.find(VID, PID, |c| c.page() == 0xFFA0 && c.usage() == 0x0002 && c.in_len() == 64 && c.out_len() == 64);
    let Some(percent) = colls.iter().find_map(|c| HidDev::open(c)?.ask(&[0xA0, 0x02], 500, parse)) else { return };
    let s = DeviceStatus {
        key: "cherry:m50".into(),
        name: "CHERRY XTRFY M50 Wireless".into(),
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
    fn the_owners_reply() {
        let r = [0xA1, 2, 4, 1, 0x18, 0, 2, 0x11, 0x6A, 4, 0xD2, 1, 2, 0x13, 0x57, 0x2B, 5, 0xA6, 0x82, 0xC5, 2, 0x25, 0x63, 2, 0x26, 1];
        assert_eq!(parse(&r), Some(99));
        assert_eq!(parse(&r[..22]), None);
        assert_eq!(parse(&[0x01, 0, 0, 0, 4, 0, 0]), None); // a mouse movement report
    }
}
