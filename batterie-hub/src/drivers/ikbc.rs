//! iKBC W200 / W210 wireless keyboards on their Holtek 2.4 GHz receiver (1A81:1202); measured on
//! a W210. The receiver's interface 1 carries an FF02:0002 collection with only an 8-byte feature
//! report (interface 0 is the keyboard, the other interface 1 collections are mouse, consumer,
//! battery strength 0001:0080, FF01 and F1F2). Asking report id 6 of the FF02 collection answers:
//!
//!   GetFeature 06  ->  00 00 00 00 00 00 00 LL      LL = the keyboard's level 0..100
//!
//! Nothing is sent to the receiver. The level keeps its last value with the keyboard switched off
//! (the receiver answers from its own copy), like the SinoWealth stock receiver. That copy updates
//! only when the receiver itself is powered up: after a keyboard power cycle nothing is pushed on
//! any host-visible collection (0001:0080 / FF01 / F1F2 inputs stay silent), and a receiver replug
//! refreshes the level (70% -> 98% after a battery change here, without the replug 70% kept
//! showing) — the same stuck-dongle behaviour as the Audeze Maxwell, for which no query is known
//! either. The USB id is Holtek's stock "wireless dongle" firmware and is shared by other
//! devices, so only the exact collection shape is used.

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};

const VID: u16 = 0x1A81;
const PID: u16 = 0x1202;
const REPORT: u8 = 0x06;

/// The level, or None when the report is not a battery answer. Readings a little above 100 happen
/// with batteries just inserted (the keyboard measures them without load while it is idle), and
/// are shown as 100; above 127 (the 7-bit level domain) the report is taken as garbage.
pub fn parse(r: &[u8]) -> Option<u8> {
    (r.len() == 8 && (1..=127).contains(&r[7])).then(|| r[7].min(100))
}

fn read(c: &HidColl) -> Option<i32> {
    // Zero-access open: the receiver's keyboard and mouse collections are held by Windows.
    let d = HidDev::open_feature_only(c)?;
    parse(&d.get_feature(REPORT)?).map(i32::from)
}

pub fn poll(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let colls = ctx.find(VID, PID, |c| c.iface == 1 && c.page() == 0xFF02 && c.usage() == 0x0002 && c.feat_len() == 8 && c.in_len() == 0 && c.out_len() == 0);
    let Some(level) = colls.iter().find_map(read) else { return };
    ctx.add(DeviceStatus {
        key: "ikbc:1202".into(),
        name: "iKBC wireless keyboard".into(),
        kind: DeviceKind::Keyboard,
        via: "2.4 GHz receiver".into(),
        hw: Some((VID, PID)),
        grace_sec: 1800,
        percent: level,
        ..Default::default()
    }, VID, PID);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_replies() {
        assert_eq!(parse(&[0, 0, 0, 0, 0, 0, 0, 70]), Some(70));
        assert_eq!(parse(&[0, 0, 0, 0, 0, 0, 0, 100]), Some(100));
        assert_eq!(parse(&[0, 0, 0, 0, 0, 0, 0, 102]), Some(100)); // over the ceiling: shown full
        assert_eq!(parse(&[0, 0, 0, 0, 0, 0, 0, 127]), Some(100));
        assert_eq!(parse(&[0, 0, 0, 0, 0, 0, 0, 0]), None); // no level
        assert_eq!(parse(&[0, 0, 0, 0, 0, 0, 0, 128]), None); // garbage
        assert_eq!(parse(&[0, 0, 0, 0, 0, 0, 0, 70, 0]), None); // a longer report
    }
}
