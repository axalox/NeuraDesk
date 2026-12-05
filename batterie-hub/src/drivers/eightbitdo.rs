//! 8BitDo Ultimate 2 Wireless on its 2.4 GHz dongle in X-input mode (2DC8:310B). Windows shows an
//! Xbox pad without a level; the dongle's vendor collection is asked instead.
//!
//! The query and the byte positions are from 8bitdo-ultimate2-linux (github.com/MiguelSanzBr, MIT,
//! after 8BitDo's own app), as used by HaloBattery (MIT, providers/eightbitdo_ultimate2.py);
//! implemented here from those facts. Only the FF7A:0001 collection (64-byte reports) is opened,
//! never the XInput one:
//!
//!   request  81 04 21 01 00 00 06 00 ...
//!   reply    02 04 04 00 21 01 ... [18] = level %
//!
//! The answer has no charging flag. Only this query is written. Not confirmed on hardware here.
//!
//! Ultimate 3C+ on its receiver (2DC8:2069), vendor collection FFA0:0001: the packet 8BitDo's Ultimate
//! Software V2 sends, found and checked against the Bluetooth level by highemissions (#911). While
//! the pad is off the receiver comes back as another id (207D), so nothing is asked then.
//!
//!   request  81 85 C0 00 ...
//!   reply    02 05|04 .. .. C0 .. 2E (payload length) .. [21] = level %
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;
use crate::util::{Deadline, hex4};

const VID: u16 = 0x2DC8;
const PID: u16 = 0x310B;
const LEN: usize = 64;
const REPLY_MS: u64 = 300;
const REQUEST: [u8; 7] = [0x81, 0x04, 0x21, 0x01, 0x00, 0x00, 0x06];
const ANSWER: [u8; 6] = [0x02, 0x04, 0x04, 0x00, 0x21, 0x01];

/// The level in a reply (report id included).
pub fn parse(r: &[u8]) -> Option<i32> {
    (r.len() > 18 && r[..6] == ANSWER && (1..=100).contains(&r[18])).then(|| r[18] as i32)
}

/// Pads whose D-input / Bluetooth gamepad report carries the level: Ultimate 2 (6012), Ultimate
/// 3-mode (202F / 202E) and Ultimate 2C (301B / 301A / 310A, #686, #745). Layout from SDL
/// (src/joystick/hidapi/SDL_hidapi_8bitdo.c), as read by the original C++ BatteryHub. Only listened
/// to; in X-input mode the pad sends no such report.
const DINPUT: [(u16, &str); 6] = [
    (0x6012, "8BitDo Ultimate 2"),
    (0x202F, "8BitDo Ultimate 3-mode"),
    (0x202E, "8BitDo Ultimate 3-mode"),
    (0x301B, "8BitDo Ultimate 2C Wireless"),
    (0x301A, "8BitDo Ultimate 2C Wireless"),
    (0x310A, "8BitDo Ultimate 2C Wireless"),
];
const DINPUT_MS: u64 = 600;

/// `(level, charging)` from input report 01 / 04: byte 14, bits 0-6 level, bit 7 charging.
pub fn parse_dinput(r: &[u8], pid: u16) -> Option<(i32, bool)> {
    // The Ultimate 2's older firmware sends a short report without a level.
    let min = if pid == 0x6012 { 34 } else { 15 };
    if r.len() < min || !matches!(r[0], 0x01 | 0x04) || !(1..=100).contains(&(r[14] & 0x7F)) {
        return None;
    }
    let level = i32::from(r[14] & 0x7F);
    Some((level, r[14] & 0x80 != 0 && level < 100))
}

fn poll_dinput(ctx: &mut PollContext) {
    for (pid, name) in DINPUT {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0x01 && matches!(c.usage(), 0x04 | 0x05) && c.in_len() >= 15);
        let reading = colls.iter().find_map(|c| {
            let d = HidDev::open_read_only(c)?;
            let end = Deadline::in_ms(DINPUT_MS);
            while !end.passed() {
                if let Some(v) = parse_dinput(&d.read(end.left_ms())?, pid) {
                    return Some(v);
                }
            }
            None
        });
        let Some((percent, charging)) = reading else { continue };
        let s = DeviceStatus {
            key: format!("8bitdo:{}", hex4(pid).to_lowercase()),
            name: name.into(),
            kind: DeviceKind::Gamepad,
            via: "2.4 GHz receiver".into(),
            hw: Some((VID, pid)),
            grace_sec: 180,
            percent,
            charging,
            ..Default::default()
        };
        ctx.add(s, VID, pid);
    }
}

const ULTIMATE_3C_PLUS: u16 = 0x2069;
const REQUEST_3C: [u8; 3] = [0x81, 0x85, 0xC0];

/// The level in the Ultimate 3C+'s reply (report id included).
pub fn parse_3c(r: &[u8]) -> Option<i32> {
    (r.len() > 21 && r[0] == 0x02 && matches!(r[1], 0x04 | 0x05) && r[4] == 0xC0 && r[6] == 0x2E && (1..=100).contains(&r[21])).then(|| i32::from(r[21]))
}

fn poll_3c(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, ULTIMATE_3C_PLUS) {
        return;
    }
    let colls = ctx.find(VID, ULTIMATE_3C_PLUS, |c| c.page() == 0xFFA0 && c.usage() == 0x0001 && c.in_len() as usize == LEN && c.out_len() as usize == LEN);
    let Some(d) = colls.first().and_then(HidDev::open) else { return };
    let Some(percent) = d.ask(&REQUEST_3C, REPLY_MS, parse_3c).or_else(|| d.ask(&REQUEST_3C, REPLY_MS, parse_3c)) else { return };
    let s = DeviceStatus {
        key: "8bitdo:2069".into(),
        name: "8BitDo Ultimate 3C+".into(),
        kind: DeviceKind::Gamepad,
        via: "2.4 GHz receiver".into(),
        percent,
        hw: Some((VID, ULTIMATE_3C_PLUS)),
        grace_sec: 600,
        ..Default::default()
    };
    ctx.add(s, VID, ULTIMATE_3C_PLUS);
}

/// "Ultimate Wireless / Pro 2 wired" (Linux xpad's name): the Ultimate 2's read on its vendor
/// channel (the original C++ BatteryHub 1.1.3; not tried on hardware). Listed only when it answers.
const ULTIMATE_WIRED: u16 = 0x3106;

fn poll_3106(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, ULTIMATE_WIRED) {
        return;
    }
    let colls = ctx.find(VID, ULTIMATE_WIRED, |c| {
        matches!(c.page(), 0xFF7A | 0xFFA0) && c.usage() == 0x0001 && c.in_len() as usize >= LEN && c.out_len() as usize >= LEN
    });
    let Some((c, percent)) = colls.iter().find_map(|c| HidDev::open(c)?.ask(&REQUEST, REPLY_MS, parse).map(|p| (c, p))) else { return };
    let product = crate::hid::product_string(c);
    let name = match product.trim() {
        "" => "8BitDo controller".to_string(),
        p if p.to_lowercase().starts_with("8bitdo") => p.to_string(),
        p => format!("8BitDo {p}"),
    };
    let s = DeviceStatus {
        key: "8bitdo:3106".into(),
        name,
        kind: DeviceKind::Gamepad,
        via: "USB cable".into(),
        percent,
        hw: Some((VID, ULTIMATE_WIRED)),
        grace_sec: 600,
        ..Default::default()
    };
    ctx.add(s, VID, ULTIMATE_WIRED);
}

/// The Ultimate 2C's X-input dongle (310A): the Ultimate 2's read on its vendor channel, which the
/// original C++ BatteryHub asks every 8BitDo pad that has one. Nobody has confirmed it on a 2C, so
/// the pad is listed only when the dongle answers.
const ULTIMATE_2C: u16 = 0x310A;

fn poll_2c_dongle(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, ULTIMATE_2C) {
        return;
    }
    let colls = ctx.find(VID, ULTIMATE_2C, |c| c.page() == 0xFF7A && c.usage() == 0x0001 && c.in_len() as usize == LEN && c.out_len() as usize == LEN);
    let Some(percent) = colls.iter().find_map(|c| HidDev::open(c)?.ask(&REQUEST, REPLY_MS, parse)) else { return };
    let s = DeviceStatus {
        key: "8bitdo:310a".into(),
        name: "8BitDo Ultimate 2C Wireless".into(),
        kind: DeviceKind::Gamepad,
        via: "2.4 GHz receiver".into(),
        percent,
        hw: Some((VID, ULTIMATE_2C)),
        grace_sec: 600,
        ..Default::default()
    };
    ctx.add(s, VID, ULTIMATE_2C);
}

pub fn poll(ctx: &mut PollContext) {
    poll_dinput(ctx);
    poll_2c_dongle(ctx);
    poll_3c(ctx);
    poll_3106(ctx);
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let colls = ctx.find(VID, PID, |c| c.page() == 0xFF7A && c.usage() == 0x0001 && c.in_len() as usize == LEN && c.out_len() as usize == LEN);
    let Some(d) = colls.first().and_then(HidDev::open) else { return };
    let base = DeviceStatus {
        key: "8bitdo:310b".into(),
        name: "8BitDo Ultimate 2".into(),
        kind: DeviceKind::Gamepad,
        via: "2.4 GHz receiver".into(),
        hw: Some((VID, PID)),
        grace_sec: 600,
        ..Default::default()
    };
    let s = match d.ask(&REQUEST, REPLY_MS, parse) {
        Some(percent) => DeviceStatus { percent, ..base },
        None => DeviceStatus { connected: false, ..base },
    };
    ctx.add(s, VID, PID);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dinput_reports() {
        let mut r = [0u8; 34];
        r[0] = 0x04;
        r[14] = 0x80 | 55;
        assert_eq!(parse_dinput(&r, 0x6012), Some((55, true)));
        assert_eq!(parse_dinput(&r[..15], 0x310A), Some((55, true)));
        assert_eq!(parse_dinput(&r[..15], 0x6012), None); // old firmware
        assert_eq!(parse_dinput(&r[..14], 0x310A), None); // the XInput shim's report
        r[14] = 0;
        assert_eq!(parse_dinput(&r, 0x310A), None);
        r[14] = 50;
        r[0] = 0x03;
        assert_eq!(parse_dinput(&r, 0x310A), None);
    }

    #[test]
    fn ultimate_3c_plus_reply() {
        // The start of the reply in #911: 98 %.
        let mut r = [0u8; LEN];
        r[..24].copy_from_slice(&[0x02, 0x05, 0, 0, 0xC0, 0, 0x2E, 0, 0x38, 0x3D, 0x2E, 0, 0, 0, 0, 0, 0, 0, 0x66, 0x20, 0, 0x62, 0x64, 0]);
        assert_eq!(parse_3c(&r), Some(98));
        r[1] = 0x06;
        assert_eq!(parse_3c(&r), None);
        r[..3].copy_from_slice(&REQUEST_3C); // the request read back
        assert_eq!(parse_3c(&r), None);
    }

    #[test]
    fn replies() {
        let mut r = [0u8; LEN];
        r[..6].copy_from_slice(&ANSWER);
        assert_eq!(parse(&r), None); // 0 is no reading
        r[18] = 64;
        assert_eq!(parse(&r), Some(64));
        r[18] = 101;
        assert_eq!(parse(&r), None);
        r[18] = 64;
        r[4] = 0x00; // the device-info answer
        assert_eq!(parse(&r), None);
    }
}
