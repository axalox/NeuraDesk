//! MCHOSE X9 headset on its 2.4 GHz dongle (3837:6045), the V9 Turbo+ (3837:600A) and the
//! V9 Turbo (3837:600D), which answer the same read: `55 65 64 02` (100 %), matching M HUB, on
//! its owner's hardware in HaloBattery (MIT, github.com/HeyOkay/HaloBattery) issue #193 / pull
//! request #215. The V9 Turbo (3837:600D) was additionally checked on hardware: it reported 60 %,
//! the same level M HUB showed for the headset.
//!
//! Protocol as documented by HeadsetControl (GPL-3.0, github.com/Sapd/HeadsetControl,
//! lib/devices/mchose_x9.hpp: from a USB capture of M HUB, checked against its percentage); implemented
//! here from those facts. Vendor collection FF90:0001, report 55, 64 bytes each way:
//!
//!   request  55 65 01 00 ...
//!   reply    55 65 LL SS ...     LL = level in percent; SS = 02 on battery, 03 charging, 04 full
//!
//! The charging and full states are those of the same exchange on the ATK N9 V2 (atk_n9v2.rs); an X9
//! sent `55 65 64 03` in the recording in issue #147. Other values (1A = headset off) are refused.
//! Only this read is sent.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;

const VID: u16 = 0x3837;
const MODELS: [(u16, &str, &str); 3] = [
    (0x6045, "mchose:x9", "MCHOSE X9"),
    (0x600A, "mchose:v9turbo", "MCHOSE V9 Turbo+"),
    (0x600D, "mchose:v9turbo600d", "MCHOSE V9 Turbo"),
];
const REQUEST: [u8; 3] = [0x55, 0x65, 0x01];
const ON_BATTERY: u8 = 0x02;
const CHARGING: u8 = 0x03;
const FULL: u8 = 0x04;
const REPLY_MS: u64 = 1500;

/// (level, charging, full) from a reply (report id included).
pub fn parse(r: &[u8]) -> Option<(i32, bool, bool)> {
    let ok = r.len() >= 4 && r[..2] == REQUEST[..2] && matches!(r[3], ON_BATTERY | CHARGING | FULL) && r[2] <= 100;
    ok.then(|| (r[2] as i32, r[3] == CHARGING, r[3] == FULL))
}

pub fn poll(ctx: &mut PollContext) {
    for (pid, key, name) in MODELS {
        poll_model(ctx, pid, key, name);
    }
}

fn poll_model(ctx: &mut PollContext, pid: u16, key: &str, name: &str) {
    if ctx.is_claimed(VID, pid) {
        return;
    }
    let colls = ctx.find(VID, pid, |c| c.page() == 0xFF90 && c.usage() == 0x0001 && c.in_len() == 64 && c.out_len() == 64);
    if colls.is_empty() {
        return;
    }
    let base = DeviceStatus {
        key: key.into(),
        name: name.into(),
        kind: DeviceKind::Headset,
        via: "2.4 GHz dongle".into(),
        hw: Some((VID, pid)),
        grace_sec: 600,
        ..Default::default()
    };
    let s = match colls.iter().find_map(|c| HidDev::open(c)?.ask(&REQUEST, REPLY_MS, parse)) {
        Some((percent, charging, full)) => DeviceStatus { percent, charging, full, ..base },
        None => DeviceStatus { connected: false, ..base },
    };
    ctx.add(s, VID, pid);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies() {
        assert_eq!(parse(&[0x55, 0x65, 76, 0x02, 0]), Some((76, false, false)));
        assert_eq!(parse(&[0x55, 0x65, 100, 0x03, 0]), Some((100, true, false))); // issue #147
        assert_eq!(parse(&[0x55, 0x65, 100, 0x04, 0]), Some((100, false, true)));
        assert_eq!(parse(&[0x55, 0x65, 0, 0x1A, 0]), None); // off
        assert_eq!(parse(&[0x55, 0x65, 1, 0x00, 0]), None); // the request, or another field
        assert_eq!(parse(&[0x55, 0x65, 101, 0x02, 0]), None);
        assert_eq!(parse(&[0x55, 0x66, 76, 0x02, 0]), None);
    }
}
