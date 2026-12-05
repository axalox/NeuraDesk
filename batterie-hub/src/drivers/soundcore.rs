//! Anker Soundcore headphones and earbuds: the battery requests of their own serial service, or the
//! battery message of Google Fast Pair's stream.
//!
//!   request  08 EE 00 00 00 group id 0A 00 sum                 sum of all bytes before it
//!   reply    09 FF 00 00 01 group id len-lo len-hi body sum    len of the whole packet
//!   asked    01 05 serial (its model code gives the scale), 01 03 level, 01 04 charging,
//!            01 01 state (for those that answer no 01 03)
//!
//! As the original C++ BatteryHub reads them (GPL-3.0, src/drivers/soundcore.cpp, scales and frames
//! from Oppzippy/OpenSCQ30; checked there on a Life Q30). Not tried on hardware here.
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use super::bt_link::{Device, FAST_PAIR_STREAM, Model, Reading, SPP, Socket};
use crate::device::{Buds, DeviceKind};

const STATE: [u8; 2] = [0x01, 0x01];
const LEVEL: [u8; 2] = [0x01, 0x03];
const CHARGING: [u8; 2] = [0x01, 0x04];
const SERIAL: [u8; 2] = [0x01, 0x05];

const NAMES: [&str; 18] = [
    "soundcore", "anker", "life q20", "life q30", "life q35", "life tune", "life p3", "life a3", "life dot", "life note", "space q45", "space one",
    "space a40", "liberty ", "sport x", "aerofit", "aeroclip", "sleep a",
];

pub(super) const MODEL: Model = Model { matches, read, kind: DeviceKind::Headset, every: super::bt_link::SESSION_EVERY, keep: 1800 };

/// Soundcore's own services: 0CF12D31-FAC3-4553-BD80-D6832E7xxxxx.
fn vendor(service: u128) -> bool {
    service & !0xF_FFFF == 0x0CF12D31_FAC3_4553_BD80_D6832E700000
}

fn matches(d: &Device) -> bool {
    let n = d.name.to_lowercase();
    d.services.iter().any(|&s| vendor(s)) || (d.audio() && NAMES.iter().any(|s| n.contains(s)))
}

/// How a raw level byte maps to percent: `(raw + offset) * 100 / max`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Scale {
    max: i32,
    offset: i32,
}

const FIFTHS: Scale = Scale { max: 5, offset: 0 };
const TENTHS: Scale = Scale { max: 10, offset: 1 };

fn scale_of_model(code: &str) -> Scale {
    match code {
        "3005" | "3062" | "3388" | "3876" | "3957" => TENTHS,
        "3959" => Scale { max: 10, offset: 0 },
        "3954" => Scale { max: 100, offset: 0 },
        _ => FIFTHS,
    }
}

fn scale_of_name(name: &str) -> Option<Scale> {
    let n = name.to_lowercase();
    let has = |list: &[&str]| list.iter().any(|s| n.contains(s));
    if has(&["liberty 4 pro"]) {
        Some(Scale { max: 100, offset: 0 })
    } else if has(&["space one pro", "liberty 5", "aeroclip"]) {
        Some(TENTHS)
    } else if has(&["p30i", "r50i nc"]) {
        Some(Scale { max: 10, offset: 0 })
    } else {
        None
    }
}

fn is_earbuds_model(code: &str) -> bool {
    code.as_bytes().get(1) == Some(&b'9') || matches!(code, "3031" | "3330" | "3388" | "3876")
}

/// The four-digit model code at the start of the 16-character serial number in a reply.
fn model_code(body: &[u8]) -> Option<String> {
    let serial = |at: usize| {
        body.get(at..at + 16).filter(|s| {
            s[0] == b'3' && s[1..4].iter().all(u8::is_ascii_digit) && s[4..].iter().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
        })
    };
    let firmware = |at: usize| {
        body.get(at..at + 5).is_some_and(|f| f[2] == b'.' && [0, 1, 3, 4].iter().all(|&i| f[i].is_ascii_digit()))
    };
    // It follows the firmware version(s); else the first one not running on from digits.
    let after_firmware = (0..body.len()).filter(|&i| firmware(i)).find_map(|i| serial(if firmware(i + 5) { i + 10 } else { i + 5 }));
    let anywhere = || (0..body.len()).filter(|&i| i == 0 || !(body[i - 1].is_ascii_digit() || body[i - 1] == b'.')).find_map(serial);
    after_firmware.or_else(anywhere).map(|s| String::from_utf8_lossy(&s[..4]).into_owned())
}

fn request(cmd: [u8; 2]) -> [u8; 10] {
    let mut r = [0x08, 0xEE, 0, 0, 0, cmd[0], cmd[1], 0x0A, 0, 0];
    r[9] = r[..9].iter().fold(0u8, |a, &b| a.wrapping_add(b));
    r
}

/// The body of the reply to `cmd` somewhere in `stream`.
fn packet(stream: &[u8], cmd: [u8; 2]) -> Option<Vec<u8>> {
    (0..stream.len()).find_map(|at| {
        let f = &stream[at..];
        if f.get(..5)? != [0x09, 0xFF, 0, 0, 0x01] || f.get(5..7)? != cmd {
            return None;
        }
        let len = usize::from(u16::from_le_bytes([*f.get(7)?, *f.get(8)?]));
        let f = f.get(..len).filter(|_| len >= 10)?;
        (f[..len - 1].iter().fold(0u8, |a, &b| a.wrapping_add(b)) == f[len - 1]).then(|| f[9..len - 1].to_vec())
    })
}

/// FF (a bud that is away) and impossible values are no level.
fn percent(raw: u8, scale: Scale) -> Option<i32> {
    (raw != 0xFF).then(|| ((i32::from(raw) + scale.offset) * 100 / scale.max).min(100))
}

/// A level reply: one byte for headphones, left and right for earbuds.
fn levels(body: &[u8], scale: Scale) -> Option<Reading> {
    match *body {
        [one] => Some(Reading::level(percent(one, scale)?, false)),
        [left, right, ..] => {
            Reading::earbuds(Buds { left: percent(left, scale).unwrap_or(-1), right: percent(right, scale).unwrap_or(-1), ..Default::default() })
        }
        _ => None,
    }
}

fn with_charging(r: Reading, body: &[u8]) -> Reading {
    match (r.buds, body) {
        (None, &[c, ..]) => Reading { charging: c == 1, ..r },
        (Some(b), &[left, right, ..]) => Reading::earbuds(Buds { left_charging: left == 1, right_charging: right == 1, ..b }).unwrap_or(r),
        _ => r,
    }
}

/// The state reply: `level, charging` for headphones;
/// `linked, host, left, right, left charging, right charging` for earbuds.
fn state(body: &[u8], scale: Scale, earbuds: bool) -> Option<Reading> {
    if earbuds {
        let r = levels(body.get(2..4)?, scale)?;
        Some(with_charging(r, body.get(4..6)?))
    } else {
        let r = levels(body.get(..1)?, scale)?;
        Some(with_charging(r, body.get(1..2)?))
    }
}

/// Fast Pair's `03 03 len(2) levels`: bit 7 charging, 7F away.
fn fast_pair(stream: &[u8]) -> Option<Reading> {
    let mut rest = stream;
    while let [group, code, hi, lo, tail @ ..] = rest {
        let len = usize::from(u16::from_be_bytes([*hi, *lo]));
        let data = tail.get(..len)?;
        if (*group, *code) == (0x03, 0x03) {
            let level = |b: u8| (b & 0x7F <= 100).then_some(i32::from(b & 0x7F));
            return match *data {
                [one] => Some(Reading::level(level(one)?, one & 0x80 != 0)),
                [left, right, ..] => Reading::earbuds(Buds {
                    left: level(left).unwrap_or(-1),
                    right: level(right).unwrap_or(-1),
                    left_charging: left & 0x80 != 0,
                    right_charging: right & 0x80 != 0,
                    case: None,
                }),
                _ => None,
            };
        }
        rest = &tail[len..];
    }
    None
}

fn exchange(s: &Socket, cmd: [u8; 2], ms: u64) -> Option<Vec<u8>> {
    if !s.send(&request(cmd)) {
        return None;
    }
    s.read_until(ms, |b| packet(b, cmd))
}

/// `(scale, earbuds)` of each device, asked once.
fn models() -> &'static Mutex<HashMap<u64, (Scale, bool)>> {
    static M: OnceLock<Mutex<HashMap<u64, (Scale, bool)>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

fn ask(s: &Socket, d: &Device) -> Option<Reading> {
    let of_code = |code: String| (scale_of_model(&code), is_earbuds_model(&code));
    let known = models().lock().ok()?.get(&d.addr).copied();
    let (mut scale, mut earbuds) = known.unwrap_or_else(|| {
        let from_serial = exchange(s, SERIAL, 600).and_then(|b| model_code(&b)).map(of_code);
        from_serial.unwrap_or((scale_of_name(&d.name).unwrap_or(FIFTHS), false))
    });
    let reading = match exchange(s, LEVEL, 1000).and_then(|b| levels(&b, scale)) {
        Some(r) => Some(match exchange(s, CHARGING, 800) {
            Some(b) => with_charging(r, &b),
            None => r,
        }),
        None => exchange(s, STATE, 1200).and_then(|body| {
            if let Some(code) = model_code(&body) {
                (scale, earbuds) = of_code(code);
            }
            state(&body, scale, earbuds)
        }),
    }?;
    // Kept only once the device has answered.
    models().lock().ok()?.insert(d.addr, (scale, earbuds));
    Some(reading)
}

fn read(d: &Device) -> Option<Reading> {
    let own = d.services.iter().copied().filter(|&s| vendor(s));
    own.chain([FAST_PAIR_STREAM, SPP]).find_map(|service| {
        let s = Socket::connect(d.addr, service)?;
        if service == FAST_PAIR_STREAM { s.read_until(3000, fast_pair) } else { ask(&s, d) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(cmd: [u8; 2], body: &[u8]) -> Vec<u8> {
        let mut f = vec![0x09, 0xFF, 0, 0, 0x01, cmd[0], cmd[1], 10 + body.len() as u8, 0];
        f.extend_from_slice(body);
        f.push(f.iter().fold(0u8, |a, &b| a.wrapping_add(b)));
        f
    }

    #[test]
    fn packets_and_scales() {
        assert_eq!(request(LEVEL), [0x08, 0xEE, 0, 0, 0, 0x01, 0x03, 0x0A, 0, 0x04]);
        let stream = [&[0x09][..], &reply(CHARGING, &[0]), &reply(LEVEL, &[4])].concat();
        assert_eq!(packet(&stream, LEVEL), Some(vec![4]));
        assert_eq!(packet(&stream[..stream.len() - 1], LEVEL), None);
        assert_eq!(packet(&request(LEVEL), LEVEL), None);
        assert_eq!(levels(&[4], FIFTHS).map(|r| r.percent), Some(80));
        assert_eq!(levels(&[9], TENTHS).map(|r| r.percent), Some(100));
        assert!(levels(&[0xFF], FIFTHS).is_none());
        let r = with_charging(levels(&[3, 0xFF], FIFTHS).unwrap(), &[1, 0]);
        assert_eq!((r.percent, r.charging, r.buds.unwrap().right), (60, true, -1));
        let r = state(&[1, 0, 5, 2, 0, 1], FIFTHS, true).unwrap();
        assert_eq!((r.percent, r.charging), (40, true));
        assert_eq!(state(&[2, 1], FIFTHS, false).map(|r| (r.percent, r.charging)), Some((40, true)));
    }

    #[test]
    fn model_codes_and_services() {
        assert_eq!(model_code(b"\x01\x0204.333028ABCDEF123456").as_deref(), Some("3028"));
        assert_eq!(model_code(b"01.2301.233959ABCDEF123456").as_deref(), Some("3959"));
        assert_eq!(model_code(b"nothing here"), None);
        assert_eq!(scale_of_model("3959"), Scale { max: 10, offset: 0 });
        assert!(is_earbuds_model("3959") && !is_earbuds_model("3028"));
        assert!(vendor(0x0CF12D31_FAC3_4553_BD80_D6832E70AB12));
        assert!(!vendor(SPP));
    }

    #[test]
    fn fast_pair_battery_message() {
        let stream = [0x03, 0x01, 0, 3, 1, 2, 3, 0x03, 0x03, 0, 3, 0x80 | 90, 70, 0x7F];
        let r = fast_pair(&stream).unwrap();
        assert_eq!((r.percent, r.charging, r.buds.unwrap().left), (70, false, 90));
        assert!(fast_pair(&stream[..10]).is_none());
    }
}
