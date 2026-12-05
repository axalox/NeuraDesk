//! NuPhy keyboards that answer NuPhyIO's battery read: the WH80 on its USB cable (19F5:A011, checked
//! on one for the original C++ BatteryHub), and, listed only once they answer, its 2.4 GHz dongle
//! (19F5:8F01, not confirmed) and the Kick75 IO dongle (19F5:2620).
//!
//! NuPhyIO's getBatteryState on the collection 0001:0000 (65-byte reports without an id), as read by
//! the original C++ BatteryHub (GPL-3.0, src/drivers/nuphy.cpp):
//!
//!   request  55 05 00 21 01 20 00 00 ..
//!   reply    AA 05 00 SS 01 20 00 00 VV ..     SS = sum of bytes 4..63 (mod 256),
//!                                              VV bit 7 charging, bits 0..6 level % (10 % steps)
//!
//! Only this read is sent. Not tried on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};

const VID: u16 = 0x19F5;
const REQUEST: [u8; 9] = [0x00, 0x55, 0x05, 0x00, 0x21, 0x01, 0x20, 0x00, 0x00];

/// (product, name, how it is connected); the cable first, so it wins over the dongle.
const MODELS: [(u16, &str, &str); 3] = [
    (0xA011, "NuPhy WH80", "USB cable"),
    (0x8F01, "NuPhy WH80", "2.4 GHz receiver"),
    (0x2620, "NuPhy Kick75 IO", "2.4 GHz receiver"),
];

/// (level %, charging) from a battery reply.
fn battery(r: &[u8]) -> Option<(i32, bool)> {
    if r.len() != 64 || r[..3] != [0xAA, 0x05, 0x00] || r[4..8] != [0x01, 0x20, 0x00, 0x00] {
        return None;
    }
    let sum = r[4..].iter().fold(0u8, |a, &b| a.wrapping_add(b));
    let level = r[8] & 0x7F;
    (sum == r[3] && level <= 100).then_some((i32::from(level), r[8] & 0x80 != 0))
}

fn matching(c: &HidColl) -> bool {
    c.page() == 0x0001 && c.usage() == 0x0000 && c.in_len() == 65 && c.out_len() == 65 && c.feat_len() == 0
}

pub fn poll(ctx: &mut PollContext) {
    let mut shown: Vec<&str> = Vec::new();
    for (pid, name, via) in MODELS {
        if shown.contains(&name) || ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, matching);
        let Some((percent, charging)) = colls.iter().filter_map(HidDev::open).find_map(|d| d.ask(&REQUEST, 400, battery)) else {
            continue;
        };
        shown.push(name);
        let status = DeviceStatus {
            key: format!("nuphy:{name}"),
            name: name.into(),
            kind: DeviceKind::Keyboard,
            via: via.into(),
            percent,
            charging,
            hw: Some((VID, pid)),
            ..Default::default()
        };
        ctx.add(status, VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(value: u8) -> Vec<u8> {
        let mut r = vec![0u8; 64];
        r[..9].copy_from_slice(&[0xAA, 0x05, 0x00, 0x00, 0x01, 0x20, 0x00, 0x00, value]);
        r[3] = r[4..].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        r
    }

    #[test]
    fn battery_replies() {
        assert_eq!(battery(&reply(80)), Some((80, false)));
        assert_eq!(battery(&reply(0x80 | 50)), Some((50, true)));
        assert_eq!(battery(&reply(101)), None);
        let mut bad = reply(80);
        bad[3] ^= 1;
        assert_eq!(battery(&bad), None);
        let mut other = reply(80);
        other[1] = 0x06;
        assert_eq!(battery(&other), None);
    }
}
