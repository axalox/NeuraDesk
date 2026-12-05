//! MCHOSE wireless mice (K7 / K7 Ultra, L7, M7, A7 families) on their 2.4 GHz receiver or USB cable
//! (VID 5253; several models share a receiver PID, so the name comes from the product string).
//!
//! Protocol as documented by mchose-linux (github.com/alexfrih/mchose-linux, PROTOCOL.md, recovered
//! from MCHOSE's M HUB driver) and the original C++ BatteryHub (GPL-3.0, src/drivers/mchose.cpp,
//! verified on an L7 Ultra 5253:1020); implemented here from those facts. On the vendor collection
//! (usage page FF01, usage 0001, 65-byte feature report 12) every payload byte is inverted (^ FF),
//! padding included:
//!
//!   request  set feature  12 F9 FF FF ...         (command 06 = status)
//!   reply    get feature  12 F9 <payload ^ FF>
//!            payload: vid u16 LE (5253), model u16, firmware u32, flags u8 (09 receiver,
//!            00 cable), level u8 (0..100), charging u8
//!
//! While the mouse sleeps the receiver echoes the command with an all-zero payload: the mouse is
//! then reported asleep (the app keeps its last level) and asked again after ASLEEP_QUERY_EVERY.
//! The request has to be sent again for every read attempt.
//!
//! Some receivers answer on the family's short report 11 instead of 12 (same bytes): HaloBattery (MIT,
//! github.com/HeyOkay/HaloBattery, providers/mchose.py, M7 Ultra on 5253:1020) and MouseDock (MIT,
//! github.com/late-autumn-gif/mousedock, docs/A7-ULTRA-M2-V5-HE.md, A7 Ultra on 5253:1020) read it
//! there, so 11 is asked when 12 gives nothing (L7 Ultra+, issue #192).
//!
//! The same protocol runs on MCHOSE's Realtek ODM receivers with VID 3837 (original C++ BatteryHub,
//! mchose.cpp: A5 V2 Ultra 3837:100C verified there, K7 Ultra 3837:1001, A7 V2 Ultra+ 3837:100B,
//! 100A, 1012). Only those product ids are asked: other 3837 products (G3 V2, keyboards, headsets)
//! speak other protocols. Their vid field is 41E4 (100C) or 3837 (1001).
//!
//! The A5 V2 Ultra's cable 41E4:1101 and its other 4K receiver 41E4:1102 take the same exchange
//! (BrimDeck, Apache-2.0, after MCHOSE-Tray-Indicator, MIT, measured on the cable; vigil-watt, MIT;
//! requested in issue #1038).
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{self, HidColl, HidDev};
use crate::util::{hex4, sleep_ms};

const VID: u16 = 0x5253;
const VID_REALTEK: u16 = 0x3837;
const REALTEK_PIDS: [u16; 5] = [0x100C, 0x100B, 0x100A, 0x1001, 0x1012];
const REALTEK_FIELDS: [u16; 2] = [0x41E4, VID_REALTEK];
/// The A5 V2 Ultra under MCHOSE's other vendor id: its cable and its second receiver.
const A5_V2_ULTRA: [(u16, u16); 2] = [(0x41E4, 0x1101), (0x41E4, 0x1102)];
/// A 5253 receiver may name either of MCHOSE's vendor ids (myfinder-device-battery,
/// engine/providers/mchose.py, MCHOSE_VIDS).
const MCHOSE_FIELDS: [u16; 2] = [VID, VID_REALTEK];
/// MCHOSE A5 Ultra on Realtek's own vendor id, asked only when the product string names it (M HUB's
/// V2 read 11 06; battery-hub, src/main/hid/drivers/mchose-mouse.js, and myfinder's capture).
const A5_ULTRA: (u16, u16) = (0x0BDA, 0x4762);
/// "g3 mouse 8k" is the G3 Ultra Dual 8K, read with the same frame by its owner (#985).
const A5_ULTRA_NAMES: [&str; 3] = ["a5 ultra", "mchose a5 ultra", "g3 mouse 8k"];
const A5_ULTRA_FIELDS: [u16; 2] = [0x0001, 0x0BDA];
/// The AX5 Pro Max's receiver on the same shared id, by its product string (#918).
const AX5_NAME: &str = "ax5 promax";
/// Feature reports, in the order they are tried.
const REPORTS: [u8; 2] = [0x12, 0x11];
const CMD_STATUS: u8 = 0x06;
const ATTEMPTS: usize = 5;
const ASLEEP_QUERY_EVERY: Duration = Duration::from_secs(60);

#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    /// level, charging, on the cable
    Reading(i32, bool, bool),
    Asleep,
}

pub fn request(report: u8, len: usize) -> Vec<u8> {
    let mut r = vec![0xFF; len.max(2)];
    r[0] = report;
    r[1] = CMD_STATUS ^ 0xFF;
    r
}

/// Decodes a feature report read back (report ID included).
pub fn decode(r: &[u8]) -> Option<Status> {
    decode_fields(r, &MCHOSE_FIELDS)
}

/// The A5 Ultra's reply: short report only, vid field 0001 or 0BDA, then its own pid; level 0 is
/// the receiver answering without its mouse.
pub fn decode_a5_ultra(r: &[u8]) -> Option<Status> {
    if r.first() != Some(&0x11) {
        return None;
    }
    let status = decode_fields(r, &A5_ULTRA_FIELDS)?;
    if status == Status::Asleep {
        return Some(status);
    }
    if u16::from_le_bytes([r[4] ^ 0xFF, r[5] ^ 0xFF]) != A5_ULTRA.1 {
        return None;
    }
    Some(if matches!(status, Status::Reading(0, ..)) { Status::Asleep } else { status })
}

/// The AX5 Pro Max's reply, taken as M HUB takes it on this id (battery-hub, mchose-mouse.js:
/// report 11, the echoed command, level and charge state). Its id fields are not known, so they are
/// not checked; level 0 is the receiver without its mouse. Not confirmed on hardware.
pub fn decode_ax5(r: &[u8]) -> Option<Status> {
    if r.len() < 13 || r[0] != 0x11 || r[1] != CMD_STATUS ^ 0xFF {
        return None;
    }
    let [flags, level, charge] = [r[10] ^ 0xFF, r[11] ^ 0xFF, r[12] ^ 0xFF];
    match level {
        0 => Some(Status::Asleep),
        1..=100 => Some(Status::Reading(level.into(), charge != 0, flags == 0 && charge != 0)),
        _ => None,
    }
}

/// Like decode, accepting any of `fields` as the payload's vid field.
pub fn decode_fields(r: &[u8], fields: &[u16]) -> Option<Status> {
    if r.len() < 13 || !REPORTS.contains(&r[0]) || r[1] != CMD_STATUS ^ 0xFF {
        return None;
    }
    let p: Vec<u8> = r[2..13].iter().map(|b| b ^ 0xFF).collect();
    if p.iter().all(|&b| b == 0) {
        return Some(Status::Asleep);
    }
    if !fields.contains(&u16::from_le_bytes([p[0], p[1]])) || p[9] > 100 {
        return None;
    }
    let charging = p[10] != 0;
    Some(Status::Reading(p[9] as i32, charging, p[8] == 0 && charging))
}

fn query(c: &HidColl, fields: &[u16]) -> Option<Status> {
    let d = HidDev::open_feature_only(c)?;
    let len = c.feat_len() as usize;
    if (c.vid, c.pid) == A5_ULTRA {
        let parse = if product(c) == AX5_NAME { decode_ax5 } else { decode_a5_ultra };
        return query_report(&d, 0x11, len, parse);
    }
    REPORTS.iter().find_map(|&report| query_report(&d, report, len, |r| decode_fields(r, fields)))
}

fn query_report(d: &HidDev, report: u8, len: usize, parse: impl Fn(&[u8]) -> Option<Status>) -> Option<Status> {
    let req = request(report, len);
    let mut best = None;
    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            sleep_ms(100);
        }
        if !d.set_feature(&req) {
            break;
        }
        sleep_ms(120);
        match d.get_feature(report).and_then(|r| parse(&r)) {
            Some(s @ Status::Reading(..)) => return Some(s),
            Some(Status::Asleep) => best = Some(Status::Asleep),
            None => {}
        }
    }
    best
}

static NEXT_TRY: Mutex<Option<HashMap<(u16, u16), Instant>>> = Mutex::new(None);

/// The product string as the shared id's names are written here.
fn product(c: &HidColl) -> String {
    hid::product_string(c).trim().to_lowercase()
}

fn known_on_shared_id(product: &str) -> bool {
    A5_ULTRA_NAMES.contains(&product) || product == AX5_NAME
}

pub fn poll(ctx: &mut PollContext) {
    let mut products: Vec<(u16, u16)> = ctx.products(VID);
    products.extend(REALTEK_PIDS.iter().map(|&p| (VID_REALTEK, p)).filter(|&(v, p)| !ctx.is_claimed(v, p)));
    products.extend((!ctx.is_claimed(A5_ULTRA.0, A5_ULTRA.1)).then_some(A5_ULTRA));
    products.extend(A5_V2_ULTRA.into_iter().filter(|&(v, p)| !ctx.is_claimed(v, p)));
    for (vid, pid) in products {
        let fields: &[u16] = if vid == VID_REALTEK || A5_V2_ULTRA.contains(&(vid, pid)) { &REALTEK_FIELDS } else { &MCHOSE_FIELDS };
        let colls = ctx.find(vid, pid, |c| c.page() == 0xFF01 && c.usage() == 0x0001 && c.feat_len() >= 65);
        if colls.is_empty() || (vid, pid) == A5_ULTRA && !known_on_shared_id(&product(&colls[0])) {
            continue;
        }
        let due = {
            let mut g = NEXT_TRY.lock().unwrap_or_else(|e| e.into_inner());
            g.get_or_insert_with(HashMap::new).get(&(vid, pid)).is_none_or(|t| Instant::now() >= *t)
        };
        if !due {
            continue; // asleep: the app keeps showing the last level
        }
        let Some((c, status)) = colls.iter().find_map(|c| query(c, fields).map(|s| (c, s))) else { continue };
        {
            let mut g = NEXT_TRY.lock().unwrap_or_else(|e| e.into_inner());
            let m = g.get_or_insert_with(HashMap::new);
            if status == Status::Asleep {
                m.insert((vid, pid), Instant::now() + ASLEEP_QUERY_EVERY);
            } else {
                m.remove(&(vid, pid));
            }
        }
        let Status::Reading(level, charging, cable) = status else { continue };
        let name = hid::product_string(c);
        let name = name.trim();
        let s = DeviceStatus {
            key: if vid == VID { format!("mchose:{}", hex4(pid)) } else { format!("mchose:{}:{}", hex4(vid), hex4(pid)) },
            name: if name.is_empty() { "MCHOSE mouse".into() } else { name.to_string() },
            kind: DeviceKind::Mouse,
            via: if cable { "USB cable" } else { "2.4 GHz receiver" }.into(),
            percent: level,
            charging,
            hw: Some((vid, pid)),
            grace_sec: 1800,
            ..Default::default()
        };
        ctx.add(s, vid, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(payload: &[u8]) -> Vec<u8> {
        let mut r = vec![REPORTS[0], 0xF9];
        r.extend(payload.iter().map(|b| b ^ 0xFF));
        r.resize(65, 0xFF);
        r
    }

    #[test]
    fn request_frame() {
        let r = request(0x12, 65);
        assert_eq!(r.len(), 65);
        assert_eq!(&r[..3], &[0x12, 0xF9, 0xFF]);
        assert!(r[2..].iter().all(|&b| b == 0xFF));
    }

    #[test]
    fn readings() {
        // vid 5253, model, firmware, flags 09 (receiver), level 72, not charging.
        let rx = [0x53, 0x52, 0x20, 0x10, 0x01, 0x02, 0x03, 0x04, 0x09, 72, 0];
        assert_eq!(decode(&reply(&rx)), Some(Status::Reading(72, false, false)));
        // On the cable: flags 00, charging.
        let cable = [0x53, 0x52, 0x20, 0x10, 0x01, 0x02, 0x03, 0x04, 0x00, 95, 1];
        assert_eq!(decode(&reply(&cable)), Some(Status::Reading(95, true, true)));
    }

    #[test]
    fn short_report() {
        assert_eq!(&request(0x11, 65)[..3], &[0x11, 0xF9, 0xFF]);
        let mut r = reply(&[0x53, 0x52, 0x11, 0x00, 0x01, 0x02, 0x03, 0x04, 0x09, 64, 0]);
        r[0] = 0x11;
        assert_eq!(decode(&r), Some(Status::Reading(64, false, false)));
    }

    #[test]
    fn asleep_and_invalid() {
        assert_eq!(decode(&reply(&[0; 11])), Some(Status::Asleep));
        // Wrong vid field, level out of range, the request read back, another report.
        assert_eq!(decode(&reply(&[0x34, 0x12, 0, 0, 0, 0, 0, 0, 0x09, 50, 0])), None);
        assert_eq!(decode(&reply(&[0x53, 0x52, 0, 0, 0, 0, 0, 0, 0x09, 150, 0])), None);
        assert_eq!(decode(&[0x13, 0xF9, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]), None);
        assert_eq!(decode(&[0x12, 0xF9]), None);
    }

    #[test]
    fn realtek_receivers() {
        // 3837 receivers: vid field 3837 (K7 Ultra 1001) or 41E4 (A5 V2 Ultra 100C).
        let k7 = [0x37, 0x38, 0x01, 0x10, 0, 0, 0, 0, 0x09, 58, 0];
        assert_eq!(decode_fields(&reply(&k7), &REALTEK_FIELDS), Some(Status::Reading(58, false, false)));
        let a5 = [0xE4, 0x41, 0x0C, 0x10, 0, 0, 0, 0, 0x00, 80, 1];
        assert_eq!(decode_fields(&reply(&a5), &REALTEK_FIELDS), Some(Status::Reading(80, true, true)));
        assert_eq!(decode_fields(&reply(&[0; 11]), &REALTEK_FIELDS), Some(Status::Asleep));
        // A 5253 payload is not taken from a 3837 receiver; a 5253 receiver may name 3837.
        assert_eq!(decode_fields(&reply(&[0x53, 0x52, 0, 0, 0, 0, 0, 0, 0x09, 50, 0]), &REALTEK_FIELDS), None);
        assert_eq!(decode(&reply(&k7)), Some(Status::Reading(58, false, false)));
    }

    #[test]
    fn a5_ultra() {
        let short = |payload: &[u8]| {
            let mut r = reply(payload);
            r[0] = 0x11;
            r
        };
        let good = [0x01, 0x00, 0x62, 0x47, 0, 0, 0, 0, 0x09, 44, 0];
        assert_eq!(decode_a5_ultra(&short(&good)), Some(Status::Reading(44, false, false)));
        assert_eq!(decode_a5_ultra(&reply(&good)), None); // the long report is not its own
        assert_eq!(decode_a5_ultra(&short(&[0x01, 0x00, 0x00, 0x10, 0, 0, 0, 0, 0x09, 44, 0])), None); // another pid
        assert_eq!(decode_a5_ultra(&short(&[0x01, 0x00, 0x62, 0x47, 0, 0, 0, 0, 0x09, 0, 0])), Some(Status::Asleep));
        // The AX5 Pro Max: same frame, id fields not checked.
        assert_eq!(decode_ax5(&short(&[0x01, 0x00, 0x00, 0x10, 0, 0, 0, 0, 0x09, 44, 1])), Some(Status::Reading(44, true, false)));
        assert_eq!(decode_ax5(&short(&[0; 11])), Some(Status::Asleep));
        assert_eq!(decode_ax5(&short(&[0, 0, 0, 0, 0, 0, 0, 0, 0x09, 101, 0])), None);
        assert_eq!(decode_ax5(&reply(&good)), None);
        assert!(known_on_shared_id("ax5 promax") && known_on_shared_id("a5 ultra") && known_on_shared_id("g3 mouse 8k") && !known_on_shared_id("other"));
    }
}
