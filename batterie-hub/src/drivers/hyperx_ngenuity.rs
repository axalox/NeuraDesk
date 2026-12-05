//! HyperX devices on NGENUITY's "universal" HID protocol, over their 2.4 GHz dongle: the
//! Pulsefire Saga Pro (VID 03F0, PID 06BF), the Pulsefire Haste 2 Wireless (03F0:0D97 / 0F98)
//! that the protocol was first confirmed on, and the Cloud Alpha 2 Wireless headset's station.
//!
//! Protocol as documented by ngenuity-linux-cli by Plamen Marinov (MIT,
//! github.com/PMarinov1994/ngenuity-linux-cli; reverse engineered from NGENUITY 3.1.0 and confirmed
//! on a Pulsefire Haste 2 Wireless, its device table lists the Saga Pro on the same protocol) and
//! HaloBattery (MIT, github.com/HeyOkay/HaloBattery, providers/hyperx_ngenuity.py, issue #304);
//! implemented here from those facts. The dongle's vendor collection (usage page FF00, usage 0001,
//! 64-byte packets, the report ID is the command byte) answers a battery query:
//!
//!   request  50 02 | 00 ... (64 bytes)
//!   reply    51 02 LL CC TT TT VV VV ...
//!            LL  battery level 0..100 %
//!            CC  0 not charging, 1 charging, 2 full (on the cable), 3 charger error, FF unknown
//!            TT  temperature, i16 little-endian (not used)
//!            VV  battery voltage in mV, u16 little-endian
//!
//! NGENUITY waits at least 10 ms between packets. No reply means the mouse is asleep or off (the
//! dongle stays enumerated). Only these reads are sent.
//!
//! Cloud Alpha 2 Wireless: base station 03F0:08BE (its other half, 0ABE, only carries audio),
//! collection FF13:FF00, as documented by HeadsetControl (GPL-3.0,
//! lib/devices/hyperx_cloud_alpha_2_wireless.hpp, checked there on Windows) and read by the
//! earlier C++ BatteryHub. The link is asked first, then the same battery query:
//!
//!   request  52 01        reply  53 01 LL       LL  0 = headset off or out of range
//!
//! NGENUITY uses the same collection, so only the reply that echoes the request counts.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::{Deadline, hex4};

const VID: u16 = 0x03F0;
const CMD_BATTERY: u8 = 0x50;
const SUB_BATTERY: u8 = 0x02;
const REPLY_BATTERY: u8 = 0x51;
const LEN: u16 = 64;
const WAIT_MS: u64 = 400; // the dongle has to reach the mouse over RF first
const ALPHA2: u16 = 0x08BE;
const CMD_LINK: u8 = 0x52;
const SUB_LINK: u8 = 0x01;
const REPLY_LINK: u8 = 0x53;
const STATION_WAIT_MS: u64 = 1000;

fn model(pid: u16) -> Option<&'static str> {
    match pid {
        // As the Saga Pro receiver enumerates on the hardware this was tested on.
        0x06BF => Some("HyperX Pulsefire Saga Pro"),
        0x0D97 | 0x0F98 => Some("HyperX Pulsefire Haste 2 Wireless"),
        // The same query, verified on it for the original C++ BatteryHub.
        0x0DA0 => Some("HyperX Pulsefire Haste 2 Mini"),
        // shortcut: the earlier C++ BatteryHub ignored the first 6 s after power-on, when this
        // mouse reports 40 %; add that wait if someone sees it.
        0x0AB5 => Some("HyperX Pulsefire Haste 2 Core Wireless"),
        _ => None,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Reading {
    pub level: i32,
    /// None when the mouse reports no usable charging state.
    pub charging: Option<bool>,
    pub mv: i32,
}

/// Decodes one `51 02` input report (report ID included).
pub fn decode(r: &[u8]) -> Option<Reading> {
    if r.len() < 8 || r[0] != REPLY_BATTERY || r[1] != SUB_BATTERY || r[2] > 100 {
        return None;
    }
    let charging = match r[3] {
        0x00 => Some(false),
        0x01 | 0x02 => Some(true),
        _ => None,
    };
    let mv = u16::from_le_bytes([r[6], r[7]]) as i32;
    Some(Reading { level: r[2] as i32, charging, mv })
}

fn request(cmd: u8, sub: u8) -> [u8; LEN as usize] {
    let mut r = [0u8; LEN as usize];
    r[0] = cmd;
    r[1] = sub;
    r
}

/// Decodes the station's `53 01` reply: whether the headset is on.
pub fn decode_link(r: &[u8]) -> Option<bool> {
    (r.len() >= 3 && r[0] == REPLY_LINK && r[1] == SUB_LINK).then(|| r[2] != 0)
}

/// The Cloud Alpha 2 station: None when it doesn't answer, Some(None) with the headset off.
fn query_station(c: &HidColl) -> Option<Option<Reading>> {
    let d = HidDev::open(c)?;
    if !d.ask(&request(CMD_LINK, SUB_LINK), STATION_WAIT_MS, decode_link)? {
        return Some(None);
    }
    d.ask(&request(CMD_BATTERY, SUB_BATTERY), STATION_WAIT_MS, decode).map(Some)
}

fn poll_station(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, ALPHA2) {
        return;
    }
    let colls = ctx.find(VID, ALPHA2, |c| c.page() == 0xFF13 && c.usage() == 0xFF00 && c.out_len() >= LEN && c.in_len() >= 8);
    let Some(found) = colls.iter().find_map(query_station) else { return };
    let base = DeviceStatus {
        key: format!("hyperx_ngenuity:{}", hex4(ALPHA2)),
        name: "HyperX Cloud Alpha 2 Wireless".into(),
        kind: DeviceKind::Headset,
        via: "2.4 GHz dongle".into(),
        hw: Some((VID, ALPHA2)),
        grace_sec: 60,
        ..Default::default()
    };
    let s = match found {
        Some(r) => DeviceStatus { percent: r.level, charging: r.charging.unwrap_or(false), millivolts: r.mv, ..base },
        None => DeviceStatus { connected: false, ..base },
    };
    ctx.add(s, VID, ALPHA2);
}

fn query(c: &HidColl) -> Option<Reading> {
    let d = HidDev::open(c)?;
    d.flush();
    if !d.write(&request(CMD_BATTERY, SUB_BATTERY)) {
        return None;
    }
    let end = Deadline::in_ms(WAIT_MS);
    while !end.passed() {
        if let Some(r) = d.read(end.left_ms()).and_then(|r| decode(&r)) {
            return Some(r);
        }
    }
    None
}

pub fn poll(ctx: &mut PollContext) {
    poll_station(ctx);
    for (vid, pid) in ctx.products(VID) {
        let Some(name) = model(pid) else { continue };
        let colls = ctx.find(vid, pid, |c| c.page() == 0xFF00 && c.usage() == 0x0001 && c.out_len() >= LEN && c.in_len() >= 8);
        if colls.is_empty() {
            continue;
        }
        let base = DeviceStatus {
            key: format!("hyperx_ngenuity:{}", hex4(pid)),
            name: name.into(),
            kind: DeviceKind::Mouse,
            via: "2.4 GHz dongle".into(),
            hw: Some((vid, pid)),
            grace_sec: 300, // the mouse sleeps when idle
            ..Default::default()
        };
        let s = match colls.iter().find_map(query) {
            Some(r) => DeviceStatus { percent: r.level, charging: r.charging.unwrap_or(false), millivolts: r.mv, ..base },
            None => DeviceStatus { connected: false, ..base },
        };
        ctx.add(s, vid, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(head: &[u8]) -> Vec<u8> {
        let mut r = vec![0u8; 64];
        r[..head.len()].copy_from_slice(head);
        r
    }

    #[test]
    fn battery_reply() {
        // 87 %, not charging, 25 °C, 4012 mV (0x0FAC).
        assert_eq!(decode(&report(&[0x51, 0x02, 0x57, 0x00, 0x19, 0x00, 0xAC, 0x0F])), Some(Reading { level: 87, charging: Some(false), mv: 4012 }));
        // Charging, and full on the cable.
        assert_eq!(decode(&report(&[0x51, 0x02, 0x32, 0x01])).map(|r| r.charging), Some(Some(true)));
        assert_eq!(decode(&report(&[0x51, 0x02, 0x64, 0x02])).map(|r| r.charging), Some(Some(true)));
        // Unknown charge state keeps the level.
        assert_eq!(decode(&report(&[0x51, 0x02, 0x40, 0xFF])).map(|r| (r.level, r.charging)), Some((64, None)));
    }

    #[test]
    fn alpha2_station() {
        assert_eq!(request(CMD_LINK, SUB_LINK)[..3], [0x52, 0x01, 0x00]);
        assert_eq!(decode_link(&report(&[0x53, 0x01, 0x01])), Some(true));
        assert_eq!(decode_link(&report(&[0x53, 0x01, 0x00])), Some(false));
        assert_eq!(decode_link(&report(&[0x51, 0x02, 0x01])), None);
        // BatteryTray's frame from HeadsetControl's captures: 91 %, charging, 4330 mV.
        assert_eq!(decode(&report(&[0x51, 0x02, 0x5B, 0x01, 0x1C, 0x00, 0xEA, 0x10])), Some(Reading { level: 91, charging: Some(true), mv: 4330 }));
    }

    #[test]
    fn not_battery() {
        // Link-state reply, a level above 100, other report IDs, too short.
        assert_eq!(decode(&report(&[0x53, 0x01, 0x01])), None);
        assert_eq!(decode(&report(&[0x51, 0x02, 0xFF])), None);
        assert_eq!(decode(&report(&[0x51, 0x01, 0x50])), None);
        assert_eq!(decode(&[0x51, 0x02, 0x50, 0x00]), None);
    }
}
