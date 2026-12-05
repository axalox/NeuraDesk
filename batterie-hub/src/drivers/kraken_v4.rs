//! Razer Kraken V4 on its 2.4 GHz receiver (1532:056C) or USB-C cable (1532:056B).
//!
//! As HaloBattery reads it (MIT, providers/kraken_v4.py, level confirmed by a reporter there; frame
//! from OpenRGB merge request 3042, charging value from Sebax95/Razer-Kraken-V4-Pro-Battery-
//! Detector-Linux). FF14:0001, 64-byte output / input report 02:
//!
//!   request  [0]=02 [2]=60|seq [6]=04 [9]=80 receiver, 00 cable [10]=command [62]=xor of 0..61
//!   reply    (after the report id) [1]&1F=seq [7]=80 [8]=domain [9]=command [10]=01 [11]=count
//!            [12]=value [61]=xor of 0..60, with or without the report id
//!
//! Command 21 gives the level, 2A whether it is charging. Only these two reads are sent. Not tried
//! on hardware here.
use std::sync::atomic::{AtomicU8, Ordering};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::sleep_ms;

const VID: u16 = 0x1532;
/// (product, address its frames carry, how it is connected); the cable first.
const PRODUCTS: [(u16, u8, &str); 2] = [(0x056B, 0x00, "USB cable"), (0x056C, 0x80, "2.4 GHz receiver")];
const REPORT: u8 = 0x02;
const BATTERY: u8 = 0x21;
const CHARGING: u8 = 0x2A;
const REPLY_MS: u64 = 600;

static SEQUENCE: AtomicU8 = AtomicU8::new(0);

fn request(seq: u8, domain: u8, command: u8) -> [u8; 64] {
    let mut r = [0u8; 64];
    r[0] = REPORT;
    r[2] = 0x60 | (seq & 0x1F);
    r[6] = 0x04;
    r[9] = domain;
    r[10] = command;
    r[62] = r[..62].iter().fold(0, |a, &b| a ^ b);
    r
}

/// The value in the reply to `command` sent with `seq`; `r` is the report with its id.
fn value(r: &[u8], seq: u8, domain: u8, command: u8) -> Option<u8> {
    let p = r.strip_prefix(&[REPORT])?;
    if p.len() < 62 || p[1] & 0x1F != seq & 0x1F || p[7] != 0x80 || !(p[8] == domain || (domain == 0 && p[8] == 0x80)) {
        return None;
    }
    let sum = p[..61].iter().fold(0, |a, &b| a ^ b);
    (p[9] == command && p[10] == 0x01 && (1..=48).contains(&p[11]) && (p[61] == sum || p[61] == sum ^ REPORT)).then(|| p[12])
}

fn ask(d: &HidDev, domain: u8, command: u8) -> Option<u8> {
    let seq = SEQUENCE.fetch_add(1, Ordering::Relaxed) & 0x1F;
    d.ask(&request(seq, domain, command), REPLY_MS, |r| value(r, seq, domain, command))
}

fn read(c: &HidColl, domain: u8) -> Option<(i32, bool)> {
    let d = HidDev::open(c)?;
    let level = ask(&d, domain, BATTERY).filter(|&l| l <= 100)?;
    // The dock drops commands sent back to back.
    sleep_ms(20);
    Some((i32::from(level), ask(&d, domain, CHARGING) == Some(1)))
}

pub fn poll(ctx: &mut PollContext) {
    for (pid, domain, via) in PRODUCTS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0xFF14 && c.usage() == 0x0001 && c.out_len() == 64 && c.in_len() == 64);
        if colls.is_empty() {
            continue;
        }
        ctx.claim(VID, pid);
        if ctx.out.iter().any(|o| o.key == "razer:kraken-v4") {
            continue;
        }
        let Some((percent, charging)) = colls.iter().find_map(|c| read(c, domain)) else { continue };
        let status = DeviceStatus {
            key: "razer:kraken-v4".into(),
            name: "Razer Kraken V4".into(),
            kind: DeviceKind::Headset,
            via: via.into(),
            percent,
            charging,
            vid: VID,
            hw: Some((VID, pid)),
            grace_sec: 180,
            ..Default::default()
        };
        ctx.push(status);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reply of the layout above: level `v` to command `command`.
    fn reply(seq: u8, domain: u8, command: u8, v: u8) -> Vec<u8> {
        let mut p = vec![0u8; 63];
        p[1] = 0x60 | seq;
        p[7] = 0x80;
        p[8] = domain;
        p[9] = command;
        p[10] = 0x01;
        p[11] = 1;
        p[12] = v;
        p[61] = p[..61].iter().fold(0, |a, &b| a ^ b);
        [&[REPORT][..], &p].concat()
    }

    #[test]
    fn frames() {
        let q = request(3, 0x80, BATTERY);
        assert_eq!((q[0], q[2], q[6], q[9], q[10]), (0x02, 0x63, 4, 0x80, 0x21));
        assert_eq!(q[..63].iter().fold(0, |a, &b| a ^ b), 0);
        assert_eq!(value(&reply(3, 0x80, BATTERY, 77), 3, 0x80, BATTERY), Some(77));
        assert_eq!(value(&reply(3, 0x80, CHARGING, 1), 3, 0x80, CHARGING), Some(1));
        // Another request's reply, and our own request read back.
        assert_eq!(value(&reply(4, 0x80, BATTERY, 77), 3, 0x80, BATTERY), None);
        assert_eq!(value(&reply(3, 0x80, CHARGING, 1), 3, 0x80, BATTERY), None);
        assert_eq!(value(&q, 3, 0x80, BATTERY), None);
        let mut bad = reply(3, 0x80, BATTERY, 77);
        bad[62] ^= 0x10;
        assert_eq!(value(&bad, 3, 0x80, BATTERY), None);
    }
}
