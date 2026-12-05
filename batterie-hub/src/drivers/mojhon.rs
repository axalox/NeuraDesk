//! MOJHON (BIGBIGWON) gamepads on their 2.4 GHz receiver or cable (E2B7:122C, e.g. Storm 2 /
//! "GALE2").
//!
//! Protocol from VigilWatt (MIT, github.com/evren-oct/vigil-watt, docs/hardware/brands/mojhon.md,
//! from USB captures of the maker's app, checked on the pad against its readings); implemented
//! here from those facts. Vendor collection FFAB, 64-byte frames (65 with report id 0):
//!
//!   request  A5 04 04 SS             read register 04; SS = sum of the bytes before it
//!   reply    A5 NN 04 LL CC .. SS    NN = frame length, LL = level %, CC = 01 charging
//!
//! Only this register is read. No reply means the pad is off (the receiver stays enumerated).
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;

const VID: u16 = 0xE2B7;
const PID: u16 = 0x122C;
const REPLY_MS: u64 = 800;

pub const REQUEST: [u8; 5] = [0x00, 0xA5, 0x04, 0x04, 0xAD];

/// Some((level, charging)) from the answer to the battery read (report id stripped).
pub fn parse(r: &[u8]) -> Option<(i32, bool)> {
    let len = *r.get(1)? as usize;
    if r[0] != 0xA5 || len < 5 || len > r.len() || r[2] != 0x04 || r[3] > 100 {
        return None;
    }
    let sum = r[..len - 1].iter().fold(0u8, |a, &b| a.wrapping_add(b));
    (sum == r[len - 1]).then(|| (r[3] as i32, len > 5 && r[4] == 0x01))
}

pub fn poll(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let colls = ctx.find(VID, PID, |c| c.page() == 0xFFAB && c.in_len() == 65 && c.out_len() == 65);
    let Some(d) = colls.first().and_then(HidDev::open) else { return };
    let base = DeviceStatus {
        key: "mojhon:122c".into(),
        name: "MOJHON gamepad".into(),
        kind: DeviceKind::Gamepad,
        via: "2.4 GHz receiver".into(),
        hw: Some((VID, PID)),
        grace_sec: 300,
        ..Default::default()
    };
    let s = match d.ask(&REQUEST, REPLY_MS, parse) {
        Some((percent, charging)) => DeviceStatus { percent, charging, ..base },
        None => DeviceStatus { connected: false, ..base },
    };
    ctx.add(s, VID, PID);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(level: u8, charge: u8) -> Vec<u8> {
        let mut r = vec![0xA5, 0x06, 0x04, level, charge, 0];
        r[5] = r[..5].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        r.resize(64, 0);
        r
    }

    #[test]
    fn frames() {
        assert_eq!(REQUEST[4], REQUEST[1..4].iter().fold(0u8, |a, &b| a.wrapping_add(b)));
        assert_eq!(parse(&reply(0x61, 0)), Some((97, false)));
        assert_eq!(parse(&reply(100, 1)), Some((100, true)));
        assert_eq!(parse(&reply(101, 0)), None);
        let mut bad = reply(50, 0);
        bad[5] ^= 1; // checksum
        assert_eq!(parse(&bad), None);
        assert_eq!(parse(&REQUEST[1..]), None); // the request read back is too short
        assert_eq!(parse(&[0xA5]), None);
    }
}
