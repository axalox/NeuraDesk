//! MCHOSE first-generation A5 Pro / A5 Pro Max (VID 2023): 1K receivers F013 / F018, 4K receiver
//! F015, cables F017 / F019. They predate M HUB and differ from the other MCHOSE families.
//!
//! Protocol as documented by the original C++ BatteryHub (GPL-3.0, src/drivers/mchose_a5.cpp), from
//! mchose-a5-pro-max-web-driver (github.com/z750sasr, MIT), HaloBattery (github.com/HeyOkay, MIT,
//! providers/mchose.py, confirmed there on an F013 receiver) and mchose-macos (github.com/Klegus,
//! MIT); implemented here from those facts. Vendor collection FFFF, 65-byte feature report 0, only
//! the battery read is sent:
//!
//!   request  00 00 00 02 02 00 83 00 ...
//!   reply    00 A1 .. .. .. 00 83 CC LL       CC = charging, LL = level % (FF = none)
//!
//! A receiver whose mouse is asleep does not answer. Not confirmed on hardware here.
use std::collections::BTreeSet;
use std::sync::Mutex;

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::{hex4, sleep_ms};

const VID: u16 = 0x2023;
/// (product, name, cable)
const MODELS: [(u16, &str, bool); 5] = [
    (0xF017, "MCHOSE A5 Pro", true),
    (0xF019, "MCHOSE A5 Pro Max", true),
    (0xF013, "MCHOSE A5 Pro / Pro Max", false),
    (0xF015, "MCHOSE A5 Pro / Pro Max", false),
    (0xF018, "MCHOSE A5 Pro Max", false),
];
const QUERY: [u8; 7] = [0x00, 0x00, 0x00, 0x02, 0x02, 0x00, 0x83];

/// Receivers that have answered: only those are shown as asleep while silent.
static ANSWERED: Mutex<BTreeSet<u16>> = Mutex::new(BTreeSet::new());

/// `(level, charging)` from a feature reply, with or without the leading report id.
pub fn parse(r: &[u8]) -> Option<(i32, bool)> {
    if r.len() < 9 {
        return None;
    }
    let at = if r[1] == 0xA1 { 1 } else if r[0] == 0xA1 { 0 } else { return None };
    if r[at + 4] != 0x00 || r[at + 5] != 0x83 || r[at + 7] == 0xFF {
        return None;
    }
    Some((i32::from(r[at + 7].min(100)), r[at + 6] != 0))
}

/// Some(Some(..)) = level read, Some(None) = the receiver took the query but the mouse is silent.
fn query(c: &HidColl) -> Option<Option<(i32, bool)>> {
    let d = HidDev::open_feature_only(c)?;
    if !d.set_feature(&QUERY) {
        return None;
    }
    sleep_ms(34);
    for attempt in 0..8 {
        if attempt == 3 {
            if !d.set_feature(&QUERY) {
                return None;
            }
            sleep_ms(34);
        }
        if let Some(v) = d.get_feature(0).and_then(|r| parse(&r)) {
            return Some(Some(v));
        }
        sleep_ms(30);
    }
    Some(None)
}

pub fn poll(ctx: &mut PollContext) {
    for (pid, name, cable) in MODELS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let mut colls = ctx.find(VID, pid, |c| c.page() == 0xFFFF && c.feat_len() >= 65);
        colls.sort_by_key(|c| c.iface != 2); // interface 2 is where the references talk to it
        let mut found = None;
        for c in &colls {
            match query(c) {
                Some(Some(v)) => {
                    found = Some(Some(v));
                    break;
                }
                Some(None) => found = Some(None),
                None => {}
            }
        }
        let Some(reading) = found else { continue };
        let base = DeviceStatus {
            key: format!("mchose-a5:{}", hex4(pid)),
            name: name.into(),
            kind: DeviceKind::Mouse,
            via: if cable { "USB cable" } else { "2.4 GHz receiver" }.into(),
            hw: Some((VID, pid)),
            grace_sec: 1800,
            ..Default::default()
        };
        let mut answered = ANSWERED.lock().unwrap_or_else(|e| e.into_inner());
        let s = match reading {
            Some((percent, charging)) => {
                answered.insert(pid);
                DeviceStatus { percent, charging, ..base }
            }
            None if !cable && answered.contains(&pid) => DeviceStatus { asleep: true, ..base },
            None => continue,
        };
        ctx.add(s, VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies() {
        assert_eq!(parse(&[0, 0xA1, 0, 0, 0, 0, 0x83, 1, 64]), Some((64, true)));
        assert_eq!(parse(&[0xA1, 0, 0, 0, 0, 0x83, 0, 120, 0]), Some((100, false)));
        assert_eq!(parse(&[0, 0xA1, 0, 0, 0, 0, 0x83, 0, 0xFF]), None);
        assert_eq!(parse(&[0, 0xA3, 0, 0, 0, 0, 0x83, 0, 50]), None); // unsupported
        assert_eq!(parse(&QUERY), None);
    }
}
