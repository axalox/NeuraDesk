//! BEITONG KP20 (20BC:5128) and KP40D (20BC:515C) controllers on their 2.4 GHz receivers.
//!
//! As the original C++ BatteryHub reads them (GPL-3.0, src/drivers/beitong.cpp, from BEITONG iControl
//! and USB traffic of a KP20 receiver; the KP40D was not tested there). Vendor collection 00FF:0003,
//! report 02; every byte after the report id is scrambled with a fixed nibble cipher. Only the "base
//! info" request is sent:
//!
//!   request (plain)  02 15
//!   reply   (plain)  02 15 LL .. CH          LL = level %, CH = 1 charging (KP40D: low nibble)
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;
use crate::util::hex4;

const VID: u16 = 0x20BC;
const MODELS: [(u16, &str); 2] = [(0x5128, "BEITONG KP20"), (KP40D, "BEITONG KP40D")];
const KP40D: u16 = 0x515C;
const REPORT: u8 = 0x02;
const BASE_INFO: u8 = 0x15;
const NIBBLE: [u8; 16] = [0x0, 0xA, 0x6, 0xF, 0x1, 0xC, 0x2, 0x9, 0xE, 0x3, 0x7, 0xD, 0x4, 0xB, 0x5, 0x8];

pub fn encode(x: u8) -> u8 {
    NIBBLE[usize::from(x >> 4)] << 4 | ((x & 0x0F) ^ 0x08)
}

pub fn decode(x: u8) -> u8 {
    let high = NIBBLE.iter().position(|&n| n == x >> 4).unwrap_or(0) as u8;
    high << 4 | ((x & 0x0F) ^ 0x08)
}

/// `(level, charging)` from a scrambled reply (report id included).
pub fn parse(r: &[u8], pid: u16) -> Option<(i32, bool)> {
    if r.len() < 5 || r[0] != REPORT || decode(r[1]) != BASE_INFO || decode(r[2]) > 100 {
        return None;
    }
    let state = decode(r[4]);
    let state = if pid == KP40D { state & 0x0F } else { state };
    // Our request read back is padded with plain zeros, which decode as 08.
    if r[2..5] == [0, 0, 0] {
        return None;
    }
    Some((i32::from(decode(r[2])), state == 1))
}

pub fn poll(ctx: &mut PollContext) {
    for (pid, name) in MODELS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0x00FF && c.usage() == 0x0003 && c.out_len() >= 3 && c.in_len() >= 5);
        let found = colls.iter().find_map(|c| HidDev::open(c)?.ask(&[REPORT, encode(BASE_INFO)], 800, |r| parse(r, pid)));
        let Some((percent, charging)) = found else { continue };
        let s = DeviceStatus {
            key: format!("beitong:{}", hex4(pid)),
            name: name.into(),
            kind: DeviceKind::Gamepad,
            via: "2.4 GHz receiver".into(),
            hw: Some((VID, pid)),
            grace_sec: 600,
            percent,
            charging,
            ..Default::default()
        };
        ctx.add(s, VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cipher() {
        assert_eq!(encode(BASE_INFO), 0xAD); // the original's note: 02 15 goes out as 02 AD
        for x in 0..=255u8 {
            assert_eq!(decode(encode(x)), x);
        }
    }

    #[test]
    fn replies() {
        let r = [REPORT, encode(BASE_INFO), encode(80), encode(0), encode(1)];
        assert_eq!(parse(&r, 0x5128), Some((80, true)));
        let r = [REPORT, encode(BASE_INFO), encode(55), encode(0), encode(0x21)];
        assert_eq!(parse(&r, KP40D), Some((55, true)));
        assert_eq!(parse(&r, 0x5128), Some((55, false)));
        assert_eq!(parse(&[REPORT, encode(BASE_INFO), 0, 0, 0], 0x5128), None);
    }
}
