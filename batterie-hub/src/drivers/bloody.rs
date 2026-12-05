//! A4Tech Bloody wireless mice (vendor 1956).
//!
//! As battery-hub reads them (MIT, github.com/battery-hub/battery-hub, src/main/hid/drivers/bloody.js,
//! after mouse_tray, checked on an SG5 Pro there); implemented here from those facts. Two 8-byte
//! feature reports go to vendor collection FF02:0001 and the answer arrives as input report 6 on
//! FF01:0001 of the same device:
//!
//!   request  80 00 00 00 00 00 00 7F, then 80 FF 00 00 00 00 00 80
//!   reply    06 56 PP CB          PP = level 1..100, FF = no radio link; CB = 1 on the cable
//!
//! Only these two are sent. Not tried on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{self, HidColl, HidDev};
use crate::util::{Deadline, hex4};

const VID: u16 = 0x1956;
const REQUESTS: [[u8; 9]; 2] = [[0, 0x80, 0, 0, 0, 0, 0, 0, 0x7F], [0, 0x80, 0xFF, 0, 0, 0, 0, 0, 0x80]];
const REPLY_MS: u64 = 2100;
const AGAIN_MS: u64 = 700;

/// Some(Some((level, charging))) for a level, Some(None) for "no radio link", None otherwise.
pub fn parse(r: &[u8]) -> Option<Option<(i32, bool)>> {
    if r.len() < 4 || r[..2] != [0x06, 0x56] {
        return None;
    }
    match r[2] {
        0xFF => Some(None),
        level @ 1..=100 => Some(Some((level.into(), r[3] == 1 && level < 100))),
        _ => None,
    }
}

fn read(command: &HidColl, status: &HidColl) -> Option<Option<(i32, bool)>> {
    // The input side first: Windows keeps reports only for an open handle.
    let input = HidDev::open_read_only(status)?;
    let output = HidDev::open_feature_only(command)?;
    input.flush();
    for _ in 0..3 {
        if !REQUESTS.iter().all(|r| output.set_feature(r)) {
            return None;
        }
        let end = Deadline::in_ms(AGAIN_MS.min(REPLY_MS));
        while !end.passed() {
            if let Some(v) = input.read(end.left_ms()).and_then(|r| parse(&r)) {
                return Some(v);
            }
        }
    }
    None
}

pub fn poll(ctx: &mut PollContext) {
    for (vid, pid) in ctx.products(VID) {
        if ctx.is_claimed(vid, pid) {
            continue;
        }
        let commands = ctx.find(vid, pid, |c| c.page() == 0xFF02 && c.usage() == 0x0001 && c.feat_len() == 9);
        let statuses = ctx.find(vid, pid, |c| c.page() == 0xFF01 && c.usage() == 0x0001 && c.in_len() >= 4);
        let (Some(command), Some(status)) = (commands.first(), statuses.first()) else { continue };
        let Some(reading) = read(command, status) else { continue };
        let name = hid::product_string(command);
        let name = name.trim();
        let base = DeviceStatus {
            key: format!("bloody:{}", hex4(pid)),
            name: if name.is_empty() { "A4Tech Bloody mouse".into() } else { name.to_string() },
            kind: DeviceKind::Mouse,
            via: "2.4 GHz receiver".into(),
            hw: Some((vid, pid)),
            grace_sec: 1800,
            ..Default::default()
        };
        let s = match reading {
            Some((percent, charging)) => DeviceStatus { percent, charging, ..base },
            None => DeviceStatus { connected: false, ..base },
        };
        ctx.add(s, vid, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies() {
        assert_eq!(parse(&[0x06, 0x56, 63, 0]), Some(Some((63, false))));
        assert_eq!(parse(&[0x06, 0x56, 63, 1]), Some(Some((63, true))));
        assert_eq!(parse(&[0x06, 0x56, 100, 1]), Some(Some((100, false))));
        assert_eq!(parse(&[0x06, 0x56, 0xFF, 0]), Some(None));
        assert_eq!(parse(&[0x06, 0x56, 0, 0]), None);
        assert_eq!(parse(&[0x06, 0x55, 63, 0]), None);
    }
}
