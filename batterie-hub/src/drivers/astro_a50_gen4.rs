//! ASTRO A50 (Gen 4) headset on its base station (VID 9886, PID 002C, base switched to PC mode).
//!
//! Protocol as documented by HeadsetControl (GPL-3.0, github.com/Sapd/HeadsetControl,
//! lib/devices/logitech_astro_a50_gen4.hpp, hardware-verified; command codes from eh-fifty, MIT);
//! implemented here from those facts. Vendor collection FF32:0074, report 02, 64-byte frames, one
//! reply per request:
//!
//!   request  02 CC 00 ...                CC = 54 headset status, 7C battery
//!   reply    02 SS LL PP ...             SS = 02 ok with payload, 00 accepted, 01 error
//!   54       PP bit 1 = live link to the headset (bit 0 = docked)
//!   7C       PP bits 0-6 = level in percent, bit 7 = charging
//!
//! Only these two reads are sent. Without a link the base keeps answering the last level, so the
//! headset is shown off then.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::Deadline;

const VID: u16 = 0x9886;
const PID: u16 = 0x002C;
const LEN: usize = 64;
const REPORT: u8 = 0x02;
const CMD_STATUS: u8 = 0x54;
const CMD_BATTERY: u8 = 0x7C;
const REPLY_MS: u64 = 1000;

pub fn request(cmd: u8) -> [u8; LEN] {
    let mut r = [0u8; LEN];
    r[0] = REPORT;
    r[1] = cmd;
    r
}

/// The other base stations that speak the same reads (A50 Gen 4 Xbox, A50 Gen 3, A20), as the
/// original C++ BatteryHub lists them (GPL-3.0, src/drivers/astro.cpp, after eh-fifty, AstroBar and
/// OpenAstroCC); not tried on hardware here. A Gen 3 base refuses 7C; its battery is in
/// `72 01 01`, as the fourth 4-byte group of the reply.
const OTHERS: [(u16, &str); 13] = [
    (0x002D, "ASTRO A50"),
    (0x002A, "ASTRO A50"),
    (0x0015, "ASTRO A50 Gen 3"),
    (0x0014, "ASTRO A50 Gen 3"),
    (0x0018, "ASTRO A50 Gen 3"),
    (0x001D, "ASTRO A50 Gen 3"),
    (0x0026, "ASTRO A50 Gen 3"),
    (0x0037, "ASTRO A20"),
    (0x0038, "ASTRO A20"),
    (0x0039, "ASTRO A20"),
    (0x0043, "ASTRO A20"),
    (0x0044, "ASTRO A20"),
    (0x0045, "ASTRO A20"),
];
const CMD_UI: u8 = 0x72;

/// The battery byte in the reply to `72 01 01` (A50 Gen 3).
pub fn gen3_battery(r: &[u8]) -> Option<u8> {
    (r.len() >= 19 && r[..2] == [REPORT, 0x02] && r[2] & 0x3F >= 16 && r[15] == 0x02 && r[16] == 0x04 && r[17] & 0x7F <= 100).then(|| r[17])
}

fn ask_gen3(d: &HidDev) -> Option<u8> {
    let mut request = request(CMD_UI);
    request[2..4].copy_from_slice(&[0x01, 0x01]);
    d.ask(&request, REPLY_MS, gen3_battery)
}

/// First payload byte of an "ok" reply.
pub fn payload(r: &[u8]) -> Option<u8> {
    (r.len() >= 4 && r[0] == REPORT && r[1] == 0x02).then(|| r[3])
}

/// (level, charging) from the battery byte.
pub fn battery(raw: u8) -> Option<(i32, bool)> {
    let level = (raw & 0x7F) as i32;
    (level <= 100).then_some((level, raw & 0x80 != 0))
}

fn ask(d: &HidDev, cmd: u8) -> Option<u8> {
    d.flush();
    if !d.write(&request(cmd)) {
        return None;
    }
    let end = Deadline::in_ms(REPLY_MS);
    while !end.passed() {
        if let Some(r) = d.read(end.left_ms()) {
            // One reply per request: the first frame of report 02 is the answer.
            if r.first() == Some(&REPORT) {
                return payload(&r);
            }
        }
    }
    None
}

/// Some(None) = base answers, headset not linked.
fn read(c: &HidColl) -> Option<Option<(i32, bool)>> {
    let d = HidDev::open(c)?;
    let status = ask(&d, CMD_STATUS)?;
    if status & 0x02 == 0 {
        return Some(None);
    }
    Some(ask(&d, CMD_BATTERY).or_else(|| ask_gen3(&d)).and_then(battery))
}

pub fn poll(ctx: &mut PollContext) {
    poll_base(ctx, PID, "astro:a50gen4".into(), "ASTRO A50");
    for (pid, name) in OTHERS {
        poll_base(ctx, pid, format!("astro:{pid:04x}"), name);
    }
}

fn poll_base(ctx: &mut PollContext, pid: u16, key: String, name: &str) {
    if ctx.is_claimed(VID, pid) {
        return;
    }
    let colls = ctx.find(VID, pid, |c| matches!(c.page(), 0xFF31 | 0xFF32) && c.usage() == 0x0074 && c.out_len() as usize == LEN && c.in_len() as usize == LEN);
    let Some(first) = colls.first() else { return };
    let base = DeviceStatus {
        key,
        name: name.into(),
        kind: DeviceKind::Headset,
        via: "USB base station".into(),
        hw: Some((VID, pid)),
        grace_sec: 300,
        ..Default::default()
    };
    let s = match read(first) {
        Some(Some((level, charging))) => DeviceStatus { percent: level, charging, ..base },
        Some(None) => DeviceStatus { connected: false, ..base },
        None => return,
    };
    ctx.add(s, VID, pid);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        assert_eq!(request(CMD_BATTERY)[..3], [0x02, 0x7C, 0x00]);
        assert!(request(CMD_STATUS)[2..].iter().all(|&b| b == 0));
    }

    #[test]
    fn gen3() {
        let mut r = [0u8; 64];
        r[..3].copy_from_slice(&[0x02, 0x02, 16]);
        r[15..18].copy_from_slice(&[0x02, 0x04, 0x80 | 60]);
        assert_eq!(gen3_battery(&r).and_then(battery), Some((60, true)));
        r[16] = 0x03; // another field
        assert_eq!(gen3_battery(&r), None);
    }

    #[test]
    fn replies() {
        let mut r = vec![0u8; 64];
        r[..4].copy_from_slice(&[0x02, 0x02, 0x01, 0xD5]);
        assert_eq!(payload(&r).and_then(battery), Some((85, true)));
        r[3] = 0x37;
        assert_eq!(payload(&r).and_then(battery), Some((55, false)));
        r[1] = 0x01; // error
        assert_eq!(payload(&r), None);
    }
}
