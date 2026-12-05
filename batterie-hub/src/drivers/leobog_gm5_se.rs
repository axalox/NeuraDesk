//! The LEOBOG GM5 SE receiver pushes report 09 roughly every three seconds. Byte 1 changed
//! from 89 to 97 after charging (https://github.com/ferloom/Wireless-Device-Battery-Monitor/issues/1042).
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};

const VID: u16 = 0x248A;
const PID: u16 = 0x5B4A;

fn battery_collection(c: &HidColl) -> bool {
    c.iface == 2 && c.page() == 0xFF05 && c.usage() == 1 && c.in_len() == 9
}

fn decode(report: &[u8]) -> Option<i32> {
    match report {
        [0x09, level @ 0..=100, _, _, _, _, _, _, _] => Some(i32::from(*level)),
        _ => None,
    }
}

fn listen(ctx: &mut PollContext, timeout_ms: u64) {
    ctx.poll_receivers(VID, PID, "leobog:gm5-se", battery_collection, |c| {
        let percent = HidDev::open_read_only(c)?.listen(timeout_ms, decode)?;
        Some(DeviceStatus {
            name: "LEOBOG GM5 SE".into(),
            kind: DeviceKind::Mouse,
            via: "2.4 GHz receiver".into(),
            hw: Some((VID, PID)),
            percent,
            ..Default::default()
        })
    });
}

pub fn poll(ctx: &mut PollContext) {
    listen(ctx, 3500);
}

pub fn poll_quick(ctx: &mut PollContext) {
    // Missing a push in this short window is normal; it does not signal sleep.
    listen(ctx, 50);
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEFORE: [u8; 9] = [0x09, 0x59, 0x10, 0x08, 0, 0x10, 0x10, 1, 0];
    const AFTER: [u8; 9] = [0x09, 0x61, 0x20, 0x08, 0, 0x18, 0x18, 1, 0];

    #[test]
    fn selects_only_the_captured_input_collection() {
        let battery = HidColl { iface: 2, usage_page: 0xFF05, usage_id: 1, input_len: 9, ..Default::default() };
        assert!(battery_collection(&battery));
        for other in [
            HidColl { iface: 1, ..battery.clone() },
            HidColl { usage_page: 0xFF00, ..battery.clone() },
            HidColl { usage_id: 2, ..battery.clone() },
            HidColl { input_len: 8, ..battery },
        ] {
            assert!(!battery_collection(&other));
        }
    }

    #[test]
    fn percentages_from_the_owners_receiver() {
        assert_eq!(decode(&BEFORE), Some(89));
        assert_eq!(decode(&AFTER), Some(97));
        let mut report = BEFORE;
        for level in [0, 100] {
            report[1] = level;
            assert_eq!(decode(&report), Some(i32::from(level)));
        }
    }

    #[test]
    fn rejects_other_reports_bad_lengths_and_invalid_levels() {
        assert_eq!(decode(&[]), None);
        assert_eq!(decode(&BEFORE[..8]), None);
        assert_eq!(decode(&[0x09; 10]), None);
        let mut report = BEFORE;
        report[0] = 0x08;
        assert_eq!(decode(&report), None);
        let mut report = AFTER;
        report[1] = 101;
        assert_eq!(decode(&report), None);
    }
}
