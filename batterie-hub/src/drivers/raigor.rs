//! Fantech Raigor III and other mice on the reused 1EA7:0066 / 0064 dongle.
//!
//! Protocol from t20-battery (github.com/tuttizpro218/t20-battery, docs/PROTOCOL.md), as implemented
//! and verified live on a Raigor III dongle 1EA7:0066 by TaskbarVitals (GPL-3.0,
//! github.com/symNistaken/TaskbarVitals, src/drivers/raigor.cpp); implemented here from those facts.
//! Vendor collection FFB5:0001, report B5, 8-byte input and output reports:
//!
//!   request  B5 05 00 00 00 00 00 00   the dongle streams its 256-byte status page as 64 frames
//!            B5 05 AA 04 d0 d1 d2 d3   AA = 00, 04 .. FC; chunk 94 holds [id] [state] [level %]
//!   push     B5 67 id id id id ST LL   on wake, re-link and as heartbeat; LL = level %
//!
//! The page holds the last radio report, so a sleeping mouse keeps its last value. No charging flag.
//! Only this read is sent.
//!
//! On a Raigor III that byte is not a level (issue #904, page dumps from empty to full): it is 40
//! while the mouse is linked and 00 while it is off, which the earlier verification showed as "64 %".
//! So 40 means "there, level unknown" and 00 "off"; other values are kept as a level.
//! shortcut: a mouse on this dongle that does report levels shows "?" at exactly 64 %.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::{Deadline, hex4};

const VID: u16 = 0x1EA7;
/// 32C2:0064: another "2.4G Mouse" dongle with the same collection (the original C++ BatteryHub 1.1.3,
/// from a request; not tried on hardware).
const DONGLES: [(u16, u16); 3] = [(VID, 0x0066), (VID, 0x0064), (0x32C2, 0x0064)];
const REPORT: u8 = 0xB5;
const REQUEST: [u8; 8] = [REPORT, 0x05, 0, 0, 0, 0, 0, 0];
const WAIT_MS: u64 = 1200;
const LINKED: u8 = 0x40;

/// The status byte of one input report, if it carries it.
fn status(r: &[u8]) -> Option<u8> {
    if r.len() != 8 || r[0] != REPORT {
        return None;
    }
    if r[1] == 0x05 && r[2] == 0x94 && r[3] == 0x04 && r[6] <= 100 {
        return Some(r[6]);
    }
    (r[1] == 0x67 && r[7] <= 100).then_some(r[7])
}

/// `(percent, connected)` from one input report; percent -1 = not known.
pub fn decode(r: &[u8]) -> Option<(i32, bool)> {
    status(r).map(|b| match b {
        0 => (-1, false),
        LINKED => (-1, true),
        level => (level as i32, true),
    })
}

fn read(c: &HidColl) -> Option<(i32, bool)> {
    let d = HidDev::open(c)?;
    d.flush();
    if !d.write(&REQUEST) {
        return None;
    }
    let end = Deadline::in_ms(WAIT_MS);
    while !end.passed() {
        if let Some(found) = d.read(end.left_ms().min(200)).and_then(|r| decode(&r)) {
            return Some(found);
        }
    }
    None
}

pub fn poll(ctx: &mut PollContext) {
    for (vid, pid) in DONGLES {
        if ctx.is_claimed(vid, pid) {
            continue;
        }
        let colls = ctx.find(vid, pid, |c| c.page() == 0xFFB5 && c.usage() == 0x0001 && c.in_len() == 8 && c.out_len() == 8);
        let Some((percent, connected)) = colls.iter().find_map(read) else { continue };
        ctx.add(
            DeviceStatus {
                key: format!("raigor:{}:{}", hex4(vid), hex4(pid)),
                name: "Fantech Raigor".into(),
                kind: DeviceKind::Mouse,
                via: "2.4 GHz receiver".into(),
                hw: Some((vid, pid)),
                grace_sec: 1800,
                percent,
                connected,
                ..Default::default()
            },
            vid,
            pid,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies() {
        // The documented chunk 94: 35 09 40 38. 40 is the link flag, not 64 % (#904).
        assert_eq!(decode(&[0xB5, 0x05, 0x94, 0x04, 0x35, 0x09, 0x40, 0x38]), Some((-1, true)));
        assert_eq!(decode(&[0xB5, 0x05, 0x90, 0x04, 0x35, 0x09, 0x40, 0x38]), None);
        assert_eq!(decode(&[0xB5, 0x67, 1, 2, 3, 4, 0, 0]), Some((-1, false)));
        assert_eq!(decode(&[0xB5, 0x67, 1, 2, 3, 4, 0, 55]), Some((55, true)));
        assert_eq!(decode(&[0xB5, 0x67, 1, 2, 3, 4, 0, 0xFF]), None);
        assert_eq!(decode(&[0xB4, 0x05, 0x94, 0x04, 0, 0, 50, 0]), None);
    }
}
