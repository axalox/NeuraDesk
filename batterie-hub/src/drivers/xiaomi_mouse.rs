//! Xiaomi Gaming Mouse 2 on its 2.4 GHz receiver (2717:5111) or USB cable (2717:5110), interface 3,
//! FFEF, 64-byte feature report 05. Protocol taken from Xiaomi's own driver and tried on the mouse by ziui1008 (issue
//! #1080); implemented here from those facts:
//!
//!   set feature  05 01 16 00 ...                 01 = the paired mouse, 16 = battery
//!   get feature  05 S1 16 03 CH LL ..            S 0 = answered, 1 = still asking the mouse
//!                                                CH 1/3 on battery, 2 charging, 4 full; LL level
//!
//! Only this read is sent, the same on both (tried on both by ziui1008). Not tried on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::sleep_ms;

const VID: u16 = 0x2717;
const RECEIVER: u16 = 0x5111;
const CABLE: u16 = 0x5110;
const REPORT: u8 = 0x05;
const LEN: usize = 64;

/// Some(Some((level, charging))) for the answer, Some(None) while the receiver is still asking.
fn parse(r: &[u8]) -> Option<Option<(i32, bool)>> {
    if r.len() < 6 || r[0] != REPORT || r[1] & 0x0F != 1 || r[2] != 0x16 {
        return None;
    }
    match r[1] >> 4 {
        0 if r[3] >= 2 && (1..=4).contains(&r[4]) && r[5] <= 100 => Some(Some((i32::from(r[5]), matches!(r[4], 2 | 4)))),
        1 => Some(None),
        _ => None,
    }
}

fn read(c: &HidColl) -> Option<(i32, bool)> {
    let d = HidDev::open_feature_only(c)?;
    let mut request = [0u8; LEN];
    request[..3].copy_from_slice(&[REPORT, 0x01, 0x16]);
    if !d.set_feature(&request) {
        return None;
    }
    for _ in 0..5 {
        sleep_ms(50);
        match parse(&d.get_feature(REPORT)?)? {
            Some(reading) => return Some(reading),
            None => continue,
        }
    }
    None
}

pub fn poll(ctx: &mut PollContext) {
    // The cable first: with the mouse on it the receiver says the mouse is away.
    for (pid, via) in [(CABLE, "USB cable"), (RECEIVER, "2.4 GHz receiver")] {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0xFFEF && usize::from(c.feat_len()) == LEN);
        let Some((percent, charging)) = colls.iter().find_map(read) else { continue };
        let s = DeviceStatus {
            key: "xiaomi:5111".into(),
            name: "Xiaomi Gaming Mouse 2".into(),
            kind: DeviceKind::Mouse,
            via: via.into(),
            hw: Some((VID, pid)),
            grace_sec: 300,
            percent,
            charging,
            ..Default::default()
        };
        ctx.add(s, VID, pid);
        // One mouse, one entry.
        ctx.claim(VID, RECEIVER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_replies() {
        // The owner's frames: busy, then 59 % on battery; status 3 for the receiver itself.
        assert_eq!(parse(&[0x05, 0x11, 0x16, 0x01, 0, 0]), Some(None));
        assert_eq!(parse(&[0x05, 0x01, 0x16, 0x03, 0x01, 0x3B, 0x19]), Some(Some((59, false))));
        assert_eq!(parse(&[0x05, 0x30, 0x16, 0, 0, 0]), None);
    }
}
