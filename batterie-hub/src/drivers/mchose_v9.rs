//! MCHOSE V9 Pro headset on its 2.4 GHz receiver or USB cable (291D:385D, a C-Media chip; both
//! connections enumerate with this one id). A different protocol from the MCHOSE mice (mchose.rs).
//!
//! Protocol as documented by HaloBattery (MIT, github.com/HeyOkay/HaloBattery,
//! providers/mchose_v9.py, level confirmed on a V9 Pro under Windows), which took the exchange from
//! MCHOSE_v9_PRO_Controller (github.com/JoaoKSS/MCHOSE_v9_PRO_Controller, mchose_qt.py,
//! HIDService.query_status); implemented here from those facts. Output report 55, 64 bytes:
//!
//!   request  55 65 01 00 ...
//!   reply    55 65 LL SS ...     LL = level in percent, SS = status
//!
//! Status 00 was measured on the cable (charging), 02 on battery (HaloBattery), 03 is charging and 04
//! full (the original C++ BatteryHub 1.1.3), 1A is a headset that is off (MyFinder,
//! engine/providers/mchose_headset.py), as is the reply 55 0A; anything else is shown as not
//! charging. Only this id and only its 64/64-byte vendor collections are written to, FF90 first.
//! A query without a reply is sent once more (unless the read before had none either); still none,
//! and the last level stays for a while. MyFinder
//! also reports that M HUB reads no battery with receiver firmware below 0008.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{self, HidColl, HidDev};
use crate::util::Deadline;
use std::sync::atomic::{AtomicBool, Ordering};

const VID: u16 = 0x291D;
const PID: u16 = 0x385D;
const REPORT: u8 = 0x55;
const CMD_BATTERY: u8 = 0x65;
const LEN: usize = 64;
const REPLY_MS: u64 = 1000;
/// The collection M HUB's reads use; the receiver's other 64-byte one is tried after it.
const BATTERY_PAGE: u16 = 0xFF90;
/// Status byte of a headset that is switched off.
const STATUS_OFF: u8 = 0x1A;
/// `55 0A`: the same, as its own reply.
const HEADSET_OFF: u8 = 0x0A;

pub fn request() -> [u8; LEN] {
    let mut r = [0u8; LEN];
    r[..3].copy_from_slice(&[REPORT, CMD_BATTERY, 0x01]);
    r
}

#[derive(Debug, PartialEq)]
pub enum Reply {
    /// level, charging, full
    Level(i32, bool, bool),
    Off,
}

/// A reply (report id included).
pub fn parse(r: &[u8]) -> Option<Reply> {
    match *r {
        [REPORT, HEADSET_OFF, ..] | [REPORT, CMD_BATTERY, _, STATUS_OFF, ..] => Some(Reply::Off),
        [REPORT, CMD_BATTERY, level @ 0..=100, status, ..] => {
            Some(Reply::Level(i32::from(level), matches!(status, 0x00 | 0x03), status == 0x04))
        }
        _ => None,
    }
}

/// Whether the last read got a reply: only then is a second query worth another second of waiting.
static ANSWERED: AtomicBool = AtomicBool::new(true);

fn read(c: &HidColl, tries: u32) -> Option<Reply> {
    let d = HidDev::open(c)?;
    // The dongle sometimes lets a query go unanswered: asked once more.
    (0..tries).find_map(|_| {
        d.flush();
        if !d.write(&request()) {
            return None;
        }
        let end = Deadline::in_ms(REPLY_MS);
        while !end.passed() {
            if let Some(v) = d.read(end.left_ms()).and_then(|r| parse(&r)) {
                return Some(v);
            }
        }
        None
    })
}

pub fn poll(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let mut colls = ctx.find(VID, PID, |c| c.page() >= 0xFF00 && c.out_len() as usize == LEN && c.in_len() as usize == LEN);
    colls.sort_by_key(|c| c.page() != BATTERY_PAGE);
    let Some(first) = colls.first() else { return };
    let product = hid::product_string(first);
    let product = product.trim();
    let base = DeviceStatus {
        key: format!("mchosev9:{}", crate::util::hex4(PID)),
        name: if product.is_empty() { "MCHOSE V9 Pro".into() } else { product.to_string() },
        kind: DeviceKind::Headset,
        via: "2.4 GHz receiver".into(),
        hw: Some((VID, PID)),
        grace_sec: 600,
        ..Default::default()
    };
    let tries = if ANSWERED.load(Ordering::Relaxed) { 2 } else { 1 };
    let reply = colls.iter().find_map(|c| read(c, tries));
    ANSWERED.store(reply.is_some(), Ordering::Relaxed);
    match reply {
        Some(Reply::Level(percent, charging, full)) => ctx.add(DeviceStatus { percent, charging, full, ..base }, VID, PID),
        Some(Reply::Off) => ctx.add(DeviceStatus { connected: false, ..base }, VID, PID),
        // No answer at all: the app keeps the last level, dimmed, for the grace time.
        None => ctx.claim(VID, PID),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_frame() {
        let r = request();
        assert_eq!(r[..3], [0x55, 0x65, 0x01]);
        assert!(r[3..].iter().all(|&b| b == 0));
    }

    #[test]
    fn replies() {
        assert_eq!(parse(&[0x55, 0x65, 60, 0x00, 0x00]), Some(Reply::Level(60, true, false))); // on the cable
        assert_eq!(parse(&[0x55, 0x65, 20, 0x02, 0x00]), Some(Reply::Level(20, false, false))); // on battery
        assert_eq!(parse(&[0x55, 0x65, 20, 0x03, 0x00]), Some(Reply::Level(20, true, false)));
        assert_eq!(parse(&[0x55, 0x65, 100, 0x04, 0x00]), Some(Reply::Level(100, false, true)));
        assert_eq!(parse(&[0x55, 0x65, 20, 0x1A, 0x00]), Some(Reply::Off)); // switched off
        assert_eq!(parse(&[0x55, 0x0A, 0x00, 0x00]), Some(Reply::Off));
        assert_eq!(parse(&[0x55, 0x11, 3, 0x00]), None); // EQ-mode reply
        assert_eq!(parse(&[0x55, 0x65, 120, 0x02]), None);
        assert_eq!(parse(&[0x56, 0x65, 50, 0x02]), None);
        assert_eq!(parse(&[0x55, 0x65, 50]), None);
    }
}
