//! Razer BlackShark V2 HyperSpeed on its dongle (1532:0565). As the original C++ BatteryHub reads it
//! (GPL-3.0, src/drivers/razer_headset.cpp, from razer-blackshark-v2-hyperspeed-webhid, MIT). Vendor
//! collection FF14 (FF00 as a fallback), 64-byte report 02; only GET 21 (level) and 2A (charging):
//!
//!   request  02 00 SQ 00 00 00 04 00 00 80 CC .. [62] XOR of bytes 0..61      SQ = 60..7F
//!   reply    02 .. SQ ........ [10] CC [12] length [13] value [62] XOR of bytes 1..61
//!
//! Not confirmed on hardware here.
use std::sync::atomic::{AtomicU8, Ordering};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};

const VID: u16 = 0x1532;
const PID: u16 = 0x0565;
const BATTERY: u8 = 0x21;
const CHARGING: u8 = 0x2A;
const REPLY_MS: u64 = 650;

static SEQUENCE: AtomicU8 = AtomicU8::new(0);

fn xor(b: &[u8]) -> u8 {
    b.iter().fold(0, |a, &x| a ^ x)
}

pub fn request(cmd: u8, seq: u8) -> [u8; 64] {
    let mut r = [0u8; 64];
    r[0] = 0x02;
    r[2] = seq;
    r[6] = 0x04;
    r[9] = 0x80;
    r[10] = cmd;
    r[62] = xor(&r[..62]);
    r
}

/// The value in the reply to (`cmd`, `seq`), report id included.
pub fn parse(r: &[u8], cmd: u8, seq: u8) -> Option<u8> {
    // Our request read back has no length at [12].
    (r.len() >= 64 && r[0] == 0x02 && r[2] == seq && r[10] == cmd && r[12] >= 1 && xor(&r[1..62]) == r[62]).then(|| r[13])
}

fn read(c: &HidColl) -> Option<(i32, bool)> {
    let d = HidDev::open(c)?;
    let ask = |cmd: u8| {
        let seq = 0x60 | (SEQUENCE.fetch_add(1, Ordering::Relaxed) & 0x1F);
        d.ask(&request(cmd, seq), REPLY_MS, |r| parse(r, cmd, seq))
    };
    let level = ask(BATTERY).filter(|&l| l <= 100)?;
    let charging = ask(CHARGING).is_some_and(|v| v > 0);
    Some((i32::from(level), charging))
}

pub fn poll(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let mut colls = ctx.find(VID, PID, |c| matches!(c.page(), 0xFF14 | 0xFF00) && c.usage() == 0x0001 && c.out_len() >= 64 && c.in_len() >= 64);
    colls.sort_by_key(|c| c.page() != 0xFF14); // the control collection first
    let Some((percent, charging)) = colls.iter().find_map(read) else { return };
    let s = DeviceStatus {
        key: "blackshark:0565".into(),
        name: "Razer BlackShark V2 HyperSpeed".into(),
        kind: DeviceKind::Headset,
        via: "2.4 GHz receiver".into(),
        hw: Some((VID, PID)),
        grace_sec: 600,
        percent,
        charging,
        ..Default::default()
    };
    ctx.add(s, VID, PID);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        let q = request(BATTERY, 0x61);
        assert_eq!(q[62], 0x02 ^ 0x61 ^ 0x04 ^ 0x80 ^ 0x21);
        let mut r = q;
        r[12] = 1;
        r[13] = 72;
        r[62] = xor(&r[1..62]);
        assert_eq!(parse(&r, BATTERY, 0x61), Some(72));
        assert_eq!(parse(&r, BATTERY, 0x62), None);
        assert_eq!(parse(&q, BATTERY, 0x61), None); // the request read back
    }
}
