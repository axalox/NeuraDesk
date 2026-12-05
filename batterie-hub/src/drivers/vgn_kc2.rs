//! VGN Dragonfly Turbo mice on their 2.4 GHz receivers (VID 391D, VGN HUB's "kc2" family).
//!
//! Protocol from MyFinder (github.com/wushuai0802/myfinder-device-battery,
//! engine/providers/vgn_kc2.py, from VGN HUB's driver); implemented here from those facts. Vendor
//! collection FFC1:0001, numbered 64-byte reports:
//!
//!   request  B3 06 00 ...           device info (read only)
//!   reply    B4 06 ... [20] = LL    bits 0..6 = level %; 0 = asleep. No charging state is read.
//!
//! Not confirmed on hardware here. Only this read is sent.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;
use crate::util::hex4;

const VID: u16 = 0x391D;
const LEN: usize = 64;
const REPLY_MS: u64 = 600;

const MICE: [(u16, &str); 9] = [
    (0x1A20, "VGN Dragonfly 3 Turbo"),
    (0x1A21, "VGN Dragonfly 3 Turbo+"),
    (0x1A22, "VGN Dragonfly F1 V5 Turbo"),
    (0x1A23, "VGN Dragonfly F1 V5 Turbo+"),
    (0x1A35, "VGN Dragonfly 3 MINI Turbo"),
    (0x1A36, "VGN Dragonfly 3 MINI Turbo+"),
    (0x1A3B, "VGN Dragonfly F1 V5 Air Turbo"),
    (0x1A3C, "VGN Dragonfly F1 V5 Air Turbo+"),
    (0x1A3E, "VGN Dragonfly 3 RT+"),
];

pub fn request() -> [u8; LEN] {
    let mut r = [0u8; LEN];
    r[..2].copy_from_slice(&[0xB3, 0x06]);
    r
}

/// (level, charging bit) from a device info reply (report id included).
pub fn status(r: &[u8]) -> Option<(i32, bool)> {
    if r.len() < 21 || r[..2] != [0xB4, 0x06] {
        return None;
    }
    let level = (r[20] & 0x7F) as i32;
    (1..=100).contains(&level).then_some((level, r[20] & 0x80 != 0))
}

/// The level alone: VGN's mice give no charging state.
pub fn parse(r: &[u8]) -> Option<i32> {
    status(r).map(|(level, _)| level)
}

pub fn poll(ctx: &mut PollContext) {
    for (pid, name) in MICE {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0xFFC1 && c.usage() == 0x0001 && c.in_len() as usize == LEN && c.out_len() as usize == LEN);
        let Some(d) = colls.first().and_then(HidDev::open) else { continue };
        let base = DeviceStatus {
            key: format!("vgn:{}", hex4(pid).to_lowercase()),
            name: name.into(),
            kind: DeviceKind::Mouse,
            via: "2.4 GHz receiver".into(),
            hw: Some((VID, pid)),
            grace_sec: 1800,
            ..Default::default()
        };
        let s = match d.ask(&request(), REPLY_MS, parse) {
            Some(percent) => DeviceStatus { percent, ..base },
            None => DeviceStatus { connected: false, ..base },
        };
        ctx.add(s, VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        assert_eq!(request()[..3], [0xB3, 0x06, 0x00]);
        let mut r = [0u8; LEN];
        r[..2].copy_from_slice(&[0xB4, 0x06]);
        assert_eq!(parse(&r), None); // asleep
        r[20] = 73;
        assert_eq!(parse(&r), Some(73));
        r[20] = 0x80 | 40;
        assert_eq!(parse(&r), Some(40));
        r[20] = 101;
        assert_eq!(parse(&r), None);
        r[1] = 0x07;
        assert_eq!(parse(&r), None);
        assert_eq!(parse(&request()), None);
    }
}
