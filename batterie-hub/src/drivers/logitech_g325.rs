//! Logitech G325 LIGHTSPEED headset (046D:0B21) over its 2.4 GHz receiver.
//!
//! It does not answer HID++. Its battery is read over Logitech's `50 23` report on FFA0:0001
//! (interface 3, 64-byte reports):
//!
//!   request  50 23 0B 00 03 1A 00 03 00 07 0A 00 ..
//!   replies  50 23 03 ..                                 an acknowledgement, skipped
//!            50 23 0B 00 03 10 00 06 00 07 0A RR PP SS   PP level %, SS 00 on battery, 02 charging
//!
//! Protocol from @Platerios in Sapd/HeadsetControl #581 (compared there with G HUB), as read by
//! HaloBattery (MIT, providers/logitech_g325.py; confirmed on a G325 there, #232). Not tried on
//! hardware here. No reply: the headset is off or asleep.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::Deadline;

const VID: u16 = 0x046D;
const PID: u16 = 0x0B21;
const REQUEST: [u8; 11] = [0x50, 0x23, 0x0B, 0x00, 0x03, 0x1A, 0x00, 0x03, 0x00, 0x07, 0x0A];
const TIMEOUT_MS: u64 = 1000;

/// (level %, charging) from a battery reply. A level of 0 is not a reading.
fn battery(r: &[u8]) -> Option<(i32, bool)> {
    // Everything of the request except byte 5 (1A becomes 10) and byte 7 (the reply's length).
    let ours = r.len() > 13 && r[..5] == REQUEST[..5] && r[5] == 0x10 && r[8..11] == REQUEST[8..];
    (ours && (1..=100).contains(&r[12])).then(|| (r[12] as i32, r[13] == 0x02))
}

fn matching(c: &HidColl) -> bool {
    c.page() == 0xFFA0 && c.usage() == 1 && c.out_len() as usize >= REQUEST.len() && c.in_len() > 13
}

fn query(d: &HidDev) -> Option<(i32, bool)> {
    d.flush();
    if !d.write(&REQUEST) {
        return None;
    }
    let end = Deadline::in_ms(TIMEOUT_MS);
    while !end.passed() {
        if let Some(found) = d.read(end.left_ms()).and_then(|r| battery(&r)) {
            return Some(found);
        }
    }
    None
}

pub fn poll(ctx: &mut PollContext) {
    let colls = ctx.find(VID, PID, matching);
    if colls.is_empty() || ctx.is_claimed(VID, PID) {
        return;
    }
    let found = colls.iter().filter_map(HidDev::open).find_map(|d| query(&d));
    let base = DeviceStatus {
        key: "logi-g325".into(),
        name: "Logitech G325 LIGHTSPEED".into(),
        kind: DeviceKind::Headset,
        via: "2.4 GHz receiver".into(),
        grace_sec: 60,
        vid: VID,
        hw: Some((VID, PID)),
        ..Default::default()
    };
    let status = match found {
        Some((percent, charging)) => DeviceStatus { percent, charging, ..base },
        None => DeviceStatus { connected: false, ..base },
    };
    ctx.add(status, VID, PID);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reply from HeadsetControl #581, zero-padded as read.
    fn reply(bytes: &[u8]) -> Vec<u8> {
        let mut r = bytes.to_vec();
        r.resize(64, 0);
        r
    }

    #[test]
    fn captured_replies() {
        let head = [0x50, 0x23, 0x0B, 0x00, 0x03, 0x10, 0x00, 0x06, 0x00, 0x07, 0x0A];
        let with = |tail: [u8; 3]| reply(&[&head[..], &tail].concat());
        assert_eq!(battery(&with([0x5A, 0x5A, 0x00])), Some((90, false)));
        assert_eq!(battery(&with([0x59, 0x5A, 0x02])), Some((90, true)));
        assert_eq!(battery(&with([0x64, 0x64, 0x02])), Some((100, true)));
        assert_eq!(battery(&with([0x00, 0x00, 0x00])), None);
        assert_eq!(battery(&with([0x65, 0x65, 0x00])), None);
        // The acknowledgement and the request echoed back are not readings.
        assert_eq!(battery(&reply(&[0x50, 0x23, 0x03, 0x00, 0x03, 0x1A])), None);
        assert_eq!(battery(&reply(&REQUEST)), None);
    }
}
