//! PlayStation PULSE Explore earbuds on the PlayStation Link USB adapter (054C:0ECC). As the
//! original C++ BatteryHub reads them (GPL-3.0, src/drivers/playstation_link.cpp): the feature
//! reports the PlayStation Link app polls, on FF01:0020. Only read:
//!
//!   82   byte 1 = 01 while a device is connected
//!   A0   its name, ASCII from byte 1
//!   B0   status; byte 55 holds the earbud levels as nibbles 0..15 (low = left, high = right)
//!
//! Not confirmed on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};

const VID: u16 = 0x054C;
const PID: u16 = 0x0ECC;
const NAME: &[u8] = b"PULSE Explore";
const LEVELS: usize = 55;

fn percent(nibble: u8) -> i32 {
    (i32::from(nibble) * 100 + 7) / 15
}

/// `(left, right)` from the B0 report, for the earbuds the layout is known for.
pub fn levels(name: &[u8], status: &[u8]) -> Option<(i32, i32)> {
    if name.first() != Some(&0xA0) || !name[1..].starts_with(NAME) || name.get(1 + NAME.len()).is_some_and(|b| b.is_ascii_graphic()) {
        return None;
    }
    let byte = (status.first() == Some(&0xB0)).then(|| status.get(LEVELS)).flatten()?;
    Some((percent(byte & 0x0F), percent(byte >> 4)))
}

/// Some(None) = adapter there, earbuds off or in the case.
fn read(c: &HidColl) -> Option<Option<(i32, i32)>> {
    let d = HidDev::open_feature_only(c)?;
    let link = d.get_feature(0x82)?;
    if link.get(1) == Some(&0) {
        return Some(None);
    }
    levels(&d.get_feature(0xA0)?, &d.get_feature(0xB0)?).map(Some)
}

pub fn poll(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let colls = ctx.find(VID, PID, |c| c.page() == 0xFF01 && c.usage() == 0x0020 && c.feat_len() >= 64);
    let Some(found) = colls.iter().find_map(read) else { return };
    let base = DeviceStatus {
        key: "pslink:0ecc".into(),
        name: "PULSE Explore".into(),
        kind: DeviceKind::Headset,
        via: "2.4 GHz dongle".into(),
        hw: Some((VID, PID)),
        grace_sec: 180,
        ..Default::default()
    };
    let s = match found {
        Some((left, right)) => DeviceStatus { percent: left.min(right), detail: format!("L {left}%, R {right}%"), ..base },
        None => DeviceStatus { connected: false, ..base },
    };
    ctx.add(s, VID, PID);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earbud_levels() {
        let mut name = vec![0xA0];
        name.extend_from_slice(NAME);
        name.resize(64, 0);
        let mut status = vec![0u8; 64];
        status[0] = 0xB0;
        status[LEVELS] = 0xEA; // left 10, right 14
        assert_eq!(levels(&name, &status), Some((67, 93)));
        name[1] = b'X'; // another PlayStation Link device
        assert_eq!(levels(&name, &status), None);
    }
}
