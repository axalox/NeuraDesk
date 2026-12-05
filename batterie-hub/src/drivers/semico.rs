//! Semico tri-mode keyboards (VID 1A2C): the 2.4 GHz dongle 8FFF and the cables A034 (Attack Shark
//! X98) and A036 (AJAZZ AK820 Max Plus), #750, #854.
//!
//! Protocol as documented by the original C++ BatteryHub (GPL-3.0, src/drivers/semico.cpp, tested
//! there on an X98 over its dongle), from openajazz (github.com/shrey715/openajazz) and Kraber
//! (github.com/AkashPanja/Kraber); implemented here from those facts. Interface 0, vendor
//! collection FF02:0002 (65-byte reports, report id 0):
//!
//!   request  AA 55 CC 33 0E 00 ...           read-only status query
//!   reply    AA 55 CC 33 0E PP ST            PP = level %, ST = 0 keyboard offline, 1..3 online
//!
//! The state byte is 1 both on battery and while charging, so no charging is shown. Not confirmed on
//! hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{self, HidDev};

const VID: u16 = 0x1A2C;
const DONGLE: u16 = 0x8FFF;
/// The dongle first: while the keyboard is on 2.4 GHz, a plugged-in cable does not answer.
const PIDS: [u16; 3] = [DONGLE, 0xA034, 0xA036];
const LEN: usize = 65;
const REPLY_MS: u64 = 600;
const KEY: &str = "semico:1a2c";

pub fn request() -> [u8; LEN] {
    let mut r = [0u8; LEN];
    r[1..6].copy_from_slice(&[0xAA, 0x55, 0xCC, 0x33, 0x0E]);
    r
}

/// A status reply (report id already stripped): Some(Some(level)), or Some(None) = offline.
pub fn parse(r: &[u8]) -> Option<Option<i32>> {
    if r.len() < 7 || r[..5] != [0xAA, 0x55, 0xCC, 0x33, 0x0E] {
        return None;
    }
    match r[6] {
        0 => Some(None),
        1..=3 if r[5] <= 100 => Some(Some(r[5] as i32)),
        _ => None,
    }
}

fn model(pid: u16) -> Option<&'static str> {
    match pid {
        0xA034 => Some("Attack Shark X98"),
        0xA036 => Some("AJAZZ AK820 Max Plus"),
        _ => None,
    }
}

pub fn poll(ctx: &mut PollContext) {
    // The cable's model name also names the keyboard behind the dongle.
    let cable_name = ctx.colls.iter().filter(|c| c.vid == VID).find_map(|c| model(c.pid));
    let mut offline = None;
    for pid in PIDS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.iface == 0 && c.page() == 0xFF02 && c.usage() == 0x0002 && c.in_len() as usize == LEN && c.out_len() as usize == LEN);
        let Some((c, reading)) = colls.iter().find_map(|c| HidDev::open(c)?.ask(&request(), REPLY_MS, parse).map(|v| (c, v))) else { continue };
        let name = model(pid).or(cable_name).map(str::to_string).unwrap_or_else(|| {
            let product = hid::product_string(c);
            if product.is_empty() || product == "2.4 Wireless Device" || product == "USB Gaming Keyboard" { "Wireless keyboard".into() } else { product }
        });
        let base = DeviceStatus {
            key: KEY.into(),
            name,
            kind: DeviceKind::Keyboard,
            via: if pid == DONGLE { "2.4 GHz receiver" } else { "USB cable" }.into(),
            hw: Some((VID, pid)),
            grace_sec: 1800,
            ..Default::default()
        };
        match reading {
            Some(percent) => {
                ctx.add(DeviceStatus { percent, ..base }, VID, pid);
                for other in PIDS {
                    ctx.claim(VID, other);
                }
                return;
            }
            None => {
                ctx.claim(VID, pid);
                offline.get_or_insert(DeviceStatus { connected: false, vid: VID, ..base });
            }
        }
    }
    ctx.out.extend(offline);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_shape() {
        let r = request();
        assert_eq!(r[..6], [0x00, 0xAA, 0x55, 0xCC, 0x33, 0x0E]);
        assert!(r[6..].iter().all(|b| *b == 0));
    }

    #[test]
    fn replies() {
        assert_eq!(parse(&[0xAA, 0x55, 0xCC, 0x33, 0x0E, 96, 1]), Some(Some(96)));
        assert_eq!(parse(&[0xAA, 0x55, 0xCC, 0x33, 0x0E, 0, 0]), Some(None));
        assert_eq!(parse(&[0xAA, 0x55, 0xCC, 0x33, 0x0E, 101, 1]), None);
        assert_eq!(parse(&[0xAA, 0x55, 0xCC, 0x33, 0x0E, 50, 4]), None);
        assert_eq!(parse(&[0xAA, 0x55, 0xCC, 0x33, 0x0F, 50, 1]), None);
        assert_eq!(parse(&request()[1..]), Some(None)); // an echo carries state 0, never a level
    }
}
