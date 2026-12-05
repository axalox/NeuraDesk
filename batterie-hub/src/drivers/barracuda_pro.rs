//! Razer Barracuda Pro (1532:053A) and Barracuda 2.4 (1532:053C) on their 2.4 GHz receivers. The
//! same frames for 053C were captured from Synapse and checked on one by
//! github.com/TarikTopalovic/razer-barracuda-2.4-linux; implemented here from those facts.
//!
//! As the original C++ BatteryHub reads it (GPL-3.0, src/drivers/barracuda_pro.cpp, from HaloBattery,
//! MIT, providers/barracuda.py, tested there on a Barracuda Pro). Vendor collection FF00, 64-byte
//! reports, report id 01:
//!
//!   remote   01 80 07 50 41 0E 08 02 E1 01|00     on for one query and off again; not stored
//!   query    01 80 08 50 41 08 08 03 CC           CC = 21 battery percent, 2A charging
//!   reply    01 80 LL 50 49 08 .. [13] CC [14] 01|02 [15] length [16] value
//!
//! Only remote mode and these two reads are sent. Not confirmed on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};

const VID: u16 = 0x1532;
const MODELS: [(u16, &str); 2] = [(0x053A, "Razer Barracuda Pro"), (0x053C, "Razer Barracuda 2.4")];
const BATTERY: u8 = 0x21;
const CHARGING: u8 = 0x2A;
const REPLY_MS: u64 = 600;
const ATTEMPTS: usize = 4;

pub fn query_frame(cmd: u8) -> [u8; 64] {
    let mut r = [0u8; 64];
    r[..9].copy_from_slice(&[0x01, 0x80, 0x08, 0x50, 0x41, 0x08, 0x08, 0x03, cmd]);
    r
}

pub fn remote_frame(on: bool) -> [u8; 64] {
    let mut r = [0u8; 64];
    r[..10].copy_from_slice(&[0x01, 0x80, 0x07, 0x50, 0x41, 0x0E, 0x08, 0x02, 0xE1, u8::from(on)]);
    r
}

/// The value in the reply to `cmd` (report id included).
pub fn parse(r: &[u8], cmd: u8) -> Option<u8> {
    (r.len() >= 17 && r[13] == cmd && matches!(r[14], 1 | 2) && (1..=32).contains(&r[15])).then(|| r[16])
}

/// Some(Some(level, charging)), Some(None) = receiver there, headset silent.
fn read(c: &HidColl) -> Option<Option<(i32, bool)>> {
    let d = HidDev::open(c)?;
    if !d.write(&remote_frame(true)) {
        return None;
    }
    crate::util::sleep_ms(50);
    let ask = |cmd: u8| (0..ATTEMPTS).find_map(|_| d.ask(&query_frame(cmd), REPLY_MS, |r| parse(r, cmd)));
    let level = ask(BATTERY).filter(|&l| l <= 100);
    let charging = level.is_some() && ask(CHARGING).is_some_and(|v| v != 0);
    d.write(&remote_frame(false));
    Some(level.map(|l| (i32::from(l), charging)))
}

pub fn poll(ctx: &mut PollContext) {
    for (pid, name) in MODELS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0xFF00 && c.out_len() >= 64);
        let Some(found) = colls.first().and_then(read) else { continue };
        let base = DeviceStatus {
            key: format!("barracuda:{pid:04x}"),
            name: name.into(),
            kind: DeviceKind::Headset,
            via: "2.4 GHz receiver".into(),
            hw: Some((VID, pid)),
            grace_sec: 600,
            ..Default::default()
        };
        let s = match found {
            Some((percent, charging)) => DeviceStatus { percent, charging, ..base },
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
        assert_eq!(query_frame(BATTERY)[..10], [0x01, 0x80, 0x08, 0x50, 0x41, 0x08, 0x08, 0x03, 0x21, 0]);
        assert_eq!(remote_frame(true)[8..10], [0xE1, 1]);
        let mut r = [0u8; 64];
        r[13..17].copy_from_slice(&[BATTERY, 1, 1, 73]);
        assert_eq!(parse(&r, BATTERY), Some(73));
        assert_eq!(parse(&r, CHARGING), None);
        r[15] = 0;
        assert_eq!(parse(&r, BATTERY), None);
        assert_eq!(parse(&query_frame(BATTERY), BATTERY), None); // the request read back
    }
}
