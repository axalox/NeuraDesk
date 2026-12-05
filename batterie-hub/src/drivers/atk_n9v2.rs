//! ATK N9 V2 headsets on their 2.4 GHz dongles (373B:1262 Ultimate, 12D4 PRO, 12D6 Ultra).
//!
//! Protocol from BrimDeck (github.com/MoFeng2223/BrimDeck, Brands/AtkHeadsets.cs, after Voltide's
//! MIT provider, checked there on an Ultimate dongle; the PRO and Ultra use it in ATK HUB);
//! implemented here from those facts. Only the FF90:0001 collection (64-byte reports):
//!
//!   request  55 65 01 00 ...
//!   reply    55 65 LL SS      SS = 02 on battery, 03 charging, 04 full, 1A headset gone
//!            55 0A ...        headset off
//!
//! Only this query is written. Not confirmed on hardware here.
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;

const VID: u16 = 0x373B;
const LEN: usize = 64;
const REPLY_MS: u64 = 1000;
/// A "listed only once it answers" dongle that never has is asked again only this much later.
const ASK_AGAIN: Duration = Duration::from_secs(30 * 60);
/// Those dongles by pid: None once answered, else when it last stayed silent.
static HEARD: Mutex<Option<HashMap<u16, Option<Instant>>>> = Mutex::new(None);

/// Whether to leave a dongle alone for now: it never answered and was asked a short while ago.
fn resting(heard: Option<&Option<Instant>>, now: Instant) -> bool {
    heard.copied().flatten().is_some_and(|t| now.duration_since(t) < ASK_AGAIN)
}

/// (vid, pid, key, name, listed only once it answers)
const HEADSETS: [(u16, u16, &str, &str, bool); 5] = [
    (VID, 0x1262, "atkn9:1262", "ATK N9 V2 Ultimate", false),
    (VID, 0x12D4, "atkn9:12d4", "ATK N9 V2 PRO", false),
    (VID, 0x12D6, "atkn9:12d6", "ATK N9 V2 Ultra", false),
    // Experimental in the original C++ BatteryHub 1.1.3 (hub_5565_headsets.cpp): the same vendor
    // collection, but other dongles of this chip take the read and never reply.
    (0x10D6, 0x0016, "vxe:v1", "VXE V1", true),
    (0x10D6, 0xB011, "havit:h2039bg", "Havit H2039BG", true),
];

#[derive(Debug, PartialEq)]
pub enum Reply {
    /// level, charging, full
    Battery(i32, bool, bool),
    Off,
}

/// A reply (report id included).
pub fn parse(r: &[u8]) -> Option<Reply> {
    match *r {
        [0x55, 0x0A, ..] | [0x55, 0x65, _, 0x1A, ..] => Some(Reply::Off),
        [0x55, 0x65, _, 0x04, ..] => Some(Reply::Battery(100, false, true)),
        [0x55, 0x65, level @ 1..=100, state @ (0x02 | 0x03), ..] => Some(Reply::Battery(level as i32, state == 0x03, false)),
        _ => None,
    }
}

pub fn poll(ctx: &mut PollContext) {
    for (vid, pid, key, name, needs_reply) in HEADSETS {
        if ctx.is_claimed(vid, pid) {
            continue;
        }
        let colls = ctx.find(vid, pid, |c| c.page() == 0xFF90 && c.usage() == 0x0001 && c.in_len() as usize == LEN && c.out_len() as usize == LEN);
        let Some(first) = colls.first() else { continue };
        if needs_reply && resting(HEARD.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().get(&pid), Instant::now()) {
            continue;
        }
        let Some(d) = HidDev::open(first) else { continue };
        let base = DeviceStatus {
            key: key.into(),
            name: name.into(),
            kind: DeviceKind::Headset,
            via: "2.4 GHz receiver".into(),
            hw: Some((vid, pid)),
            ..Default::default()
        };
        let reply = d.ask(&[0x55, 0x65, 0x01], REPLY_MS, parse);
        if needs_reply {
            let mut guard = HEARD.lock().unwrap_or_else(|e| e.into_inner());
            let heard = guard.get_or_insert_default();
            if reply.is_some() {
                heard.insert(pid, None);
            } else {
                if heard.get(&pid) != Some(&None) {
                    heard.insert(pid, Some(Instant::now()));
                }
                continue;
            }
        }
        let s = match reply {
            Some(Reply::Battery(percent, charging, full)) => DeviceStatus { percent, charging, full, ..base },
            Some(Reply::Off) | None => DeviceStatus { connected: false, ..base },
        };
        ctx.add(s, vid, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_dongles_rest() {
        let t = Instant::now();
        assert!(!resting(None, t)); // never asked
        assert!(!resting(Some(&None), t)); // has answered
        assert!(resting(Some(&Some(t)), t + Duration::from_secs(60)));
        assert!(!resting(Some(&Some(t)), t + ASK_AGAIN));
    }

    #[test]
    fn replies() {
        // Captured on the Ultimate dongle at 100 %.
        assert_eq!(parse(&[0x55, 0x65, 0x64, 0x02, 0x02, 0x00, 0x00, 0x04]), Some(Reply::Battery(100, false, false)));
        assert_eq!(parse(&[0x55, 0x65, 40, 0x03]), Some(Reply::Battery(40, true, false)));
        assert_eq!(parse(&[0x55, 0x65, 0, 0x04]), Some(Reply::Battery(100, false, true)));
        assert_eq!(parse(&[0x55, 0x65, 40, 0x1A]), Some(Reply::Off));
        assert_eq!(parse(&[0x55, 0x0A, 0, 0]), Some(Reply::Off));
        assert_eq!(parse(&[0x55, 0x65, 0x01, 0x00]), None); // the query read back
        assert_eq!(parse(&[0x55, 0x65, 101, 0x02]), None);
        assert_eq!(parse(&[0x55, 0x65, 50]), None);
    }
}
