//! CROCIRIS (XIBERIA) X7 mice on their 8K receiver (36F9:AA20). As the original C++ BatteryHub reads
//! them (GPL-3.0, src/drivers/crociris.cpp, from the vendor's WebHID driver, confirmed there on
//! hardware). FF0A:0001, unnumbered 64-byte reports:
//!
//!   request  AA 12 00 00                      read the device status
//!   reply    55 12 LN 00 CH LL FU ..          CH 1 = charging, LL = level %, FU 1 = full
//!
//! A sleeping mouse reads as 0 %, which is not shown.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{self, HidDev};

const VID: u16 = 0x36F9;
const PID: u16 = 0xAA20;

/// `(level, charging, full)` from a status reply (report id 0 stripped).
pub fn parse(r: &[u8]) -> Option<(i32, bool, bool)> {
    if r.len() < 6 || r[..2] != [0x55, 0x12] || r[2] < 2 || r.len() < 4 + r[2] as usize || r[4] > 1 || !(1..=100).contains(&r[5]) {
        return None;
    }
    Some((i32::from(r[5]), r[4] == 1, r[2] > 2 && r.get(6) == Some(&1)))
}

pub fn poll(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let colls = ctx.find(VID, PID, |c| c.page() == 0xFF0A && c.usage() == 0x0001 && c.in_len() >= 6 && c.out_len() >= 5);
    let Some(first) = colls.first() else { return };
    let found = colls.iter().find_map(|c| HidDev::open(c)?.ask(&[0x00, 0xAA, 0x12, 0x00, 0x00], 1000, parse));
    let product = hid::product_string(first);
    let base = DeviceStatus {
        key: "crociris:x7".into(),
        name: if product.is_empty() { "CROCIRIS X7".into() } else { product },
        kind: DeviceKind::Mouse,
        via: "2.4 GHz receiver".into(),
        hw: Some((VID, PID)),
        grace_sec: 1800,
        ..Default::default()
    };
    let s = match found {
        Some((percent, charging, full)) => DeviceStatus { percent, charging, full, ..base },
        None => DeviceStatus { asleep: true, ..base },
    };
    ctx.add(s, VID, PID);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies() {
        assert_eq!(parse(&[0x55, 0x12, 4, 0, 0, 97, 0, 1]), Some((97, false, false)));
        assert_eq!(parse(&[0x55, 0x12, 4, 0, 1, 100, 1, 1]), Some((100, true, true)));
        assert_eq!(parse(&[0x55, 0x12, 4, 0, 0, 0, 0, 1]), None); // asleep
        assert_eq!(parse(&[0xAA, 0x12, 4, 0, 0, 97, 0, 1]), None);
    }
}
