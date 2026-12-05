//! SONiX keyboards on their 2.4 GHz dongle: AULA F108 Pro and AJAZZ AK820 MAX (05AC:024F, Apple's
//! vendor id reused), AJAZZ AK980 V2 (0C45:FEFE), AJAZZ AK820 Pro (0C45:FDFD or 0C45:FEFE).
//!
//! Protocol as documented by sonix-keyboard-studio (github.com/donglover69/sonix-keyboard-studio,
//! README "2.4G dongles"), ak820-rs (github.com/deddroid/ak820-rs) and ak820-studio
//! (github.com/usharik/ak820-studio), as used by the original C++ BatteryHub (GPL-3.0,
//! src/drivers/sonix.cpp, tested on an AK820 MAX and an EPOMAKER EA75); implemented here from those
//! facts. The dongle's vendor collection on interface 3 (usage page FF60, usage 0061, 33-byte input
//! and output reports: report id 0 + 32 bytes):
//!
//!   request  20 01 00 ... SS      SS (byte 31) = sum of bytes 0..30
//!   reply    20 01 00 LL ...      LL = level in percent; 0 = keyboard off, out of range or not in 2.4G mode
//!
//! The reply is recognised by its echoed first three bytes. Read-only; no charging indication. Other
//! keyboards on 05AC:024F (no FF60 collection on interface 3) are not touched.
//!
//! When 20 01 gets no answer on 0C45:FEFE, the device-info read is asked there (HaloBattery, MIT,
//! docs/protocols.md "GANSS GS3075T"; BrimDeck, github.com/MoFeng2223/BrimDeck, SonixQuery.cs, from
//! AJAZZ's web driver):
//!
//!   request  AA 10 18 00 ...
//!   reply    55 10 18 00 00 ... [25] = level %, [26] = 1 full on the cable, 2 charging
//!
//! That is the first third of the vendors' 56-byte transfer. All of it is sent, as BatteryMonitor
//! does (github.com/JKWTCN/BatteryMonitor, MIT, AulaHidProvider.cpp, tested there on an F87 Pro V2):
//! `AA 10 18 18`, then `AA 10 08 30 00 00 01` (the last one flagged). It is also asked when 20 01
//! says 0, and once it has answered it is asked first. Both are for an F87 Pro V2 that BatteryHub
//! saw only now and then (Discord, 2026-11-29); not yet confirmed on that keyboard.
//!
//! Receivers that only know the device-info read (AJAZZ / EWEADN / Vega 108 receivers, the Epomaker
//! TH65's): 0C45:FEF9 / FEFA / FEFD / 8012, from BrimDeck's table (SonixQuery.cs, from the vendors'
//! web drivers). With 65-byte reports one request asks for all of it: `AA 10 38 00 00 00 01`. Not
//! tried on hardware here: listed only once they answer.
use std::sync::atomic::{AtomicBool, Ordering};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{self, HidColl, HidDev};
use crate::util::{Deadline, hex4};

/// (vid, pid, interface); -1 = the FF60:0061 collection on any interface. The first three are the
/// documented dongles; the others are the list of the original C++ BatteryHub 1.1.1 (GPL-3.0,
/// src/drivers/sonix.cpp), most of them marked there as untested on hardware. 342D:E411 is not here:
/// gsky.rs reads it.
const DONGLES: [(u16, u16, i32); 40] = [
    (0x05AC, 0x024F, 3),
    (0x0C45, 0xFEFE, 3),
    (0x0C45, 0xFDFD, 3),
    (0x342D, 0xE479, -1), // EPOMAKER P75
    (0x342D, 0xE489, 2),  // EPOMAKER Galaxy100
    (0x342D, 0xE485, -1), // Royal Kludge R75
    (0x342D, 0xE4BC, -1), // Redragon Arlokks K742B
    (0x342D, 0xE4C2, -1), // M1 V5 VIA
    (0x342D, 0xE407, -1), // Lucky65V2
    (0x388D, 0x0003, -1), // Lofree Flow2
    (0x0DB0, 0x0CA0, -1), // MSI FORGE TKL W
    (0x36B0, 0x30BD, -1), // Essential75
    (0x342D, 0xE51A, -1), // NUT65
    (0x342D, 0xE487, -1), // RK 2.4G Dongle
    (0x342D, 0xE537, -1), // WEIKAV MAX102
    (0x19F5, 0x3245, -1), // NuPhy Air75 V2
    (0x362D, 0xD028, -1), // SKN Qinglong
    (0x362D, 0xD030, -1), // Lemokey Link
    (0x362D, 0xD101, -1), // Wireless Link
    (0x342D, 0xE49F, -1), // Spade65
    (0x0DB0, 0x8A8F, -1), // MSI FORGE GK600 TKL
    (0x373B, 0x111F, -1), // ATK A87 Pro
    (0x55D4, 0x0664, -1), // W-SOFLE
    (0xFFFE, 0x003D, -1), // CM81 Zeno
    (0xFFFE, 0x0047, -1), // Vortex NS75
    (0x373B, 0x1053, -1), // MAD60
    (0x6D66, 0x8888, -1), // Zoom75 (#42)
    (0x373B, 0x1151, -1), // ATK A98 Pro
    (0x373B, 0x1193, -1), // REKT Hiro 60
    (0x373B, 0x11FF, -1), // ATK YOGO 75 PRO
    (0x6D66, 0x8572, -1), // Meletrix Zoom64
    (0x36B0, 0x3122, -1), // CIDOO QK104 PRO
    (0x342D, 0xE4C5, -1), // M1 V5 VIA 2.4G
    (0x342D, 0xE471, -1), // EPOMAKER TIDE 75
    (0x19F5, 0x32F5, -1), // NuPhy Halo75 V2
    (0x36B0, 0x3035, -1), // CIDOO QK61
    (0x36B0, 0x3005, -1), // Linky87, "RS 8" (#135)
    (0x342D, 0xEA80, -1), // IO Custom 68 (#658)
    (0x36B0, 0x2003, -1), // wireless 2.4G dongle
    (0x362D, 0xD107, -1), // JZM5
];
const LEN: usize = 32;
const REPLY_MS: u64 = 800;
/// Only this receiver also gets the second read below.
const INFO_DONGLE: (u16, u16) = (0x0C45, 0xFEFE);
/// The second read has answered since the start.
static INFO_ANSWERS: AtomicBool = AtomicBool::new(false);

/// The output report, report id 0 first.
pub fn request() -> [u8; LEN + 1] {
    let mut r = [0u8; LEN + 1];
    r[1] = 0x20;
    r[2] = 0x01;
    r[LEN] = r[1..LEN].iter().fold(0u8, |a, &b| a.wrapping_add(b));
    r
}

/// The level byte of a reply (report id 0 already stripped by the reader).
pub fn parse(r: &[u8]) -> Option<u8> {
    (r.len() >= 4 && r[..3] == [0x20, 0x01, 0x00]).then(|| r[3])
}

/// The second read on 0C45:FEFE, for keyboards that do not answer 20 01 (AULA F87 Pro V2, IO
/// Type 84 Pro): the vendors' web drivers' device info, first packet only.
pub fn info_requests() -> [[u8; LEN + 1]; 3] {
    // (length, offset, last one)
    [(24, 0, 0), (24, 24, 0), (8, 48, 1)].map(|(len, at, last)| {
        let mut r = [0u8; LEN + 1];
        r[1..5].copy_from_slice(&[0xAA, 0x10, len, at]);
        r[7] = last;
        r
    })
}

/// `(level, on external power)` from `55 10 18 00 00 ..`: byte 25 level, byte 26 1 / 2 on power.
pub fn parse_info(r: &[u8]) -> Option<(i32, bool)> {
    (r.len() > 26 && r[..2] == [0x55, 0x10] && r[2] >= 19 && r[3..5] == [0, 0] && (1..=100).contains(&r[25]))
        .then(|| (r[25] as i32, matches!(r[26], 1 | 2)))
}

fn query(d: &HidDev) -> Option<u8> {
    d.flush();
    if !d.write(&request()) {
        return None;
    }
    let end = Deadline::in_ms(REPLY_MS);
    while !end.passed() {
        if let Some(l) = d.read(end.left_ms()).and_then(|r| parse(&r)) {
            return Some(l);
        }
    }
    None
}

/// The second read: the level is in the first reply, the other two requests end the transfer.
fn read_info(d: &HidDev) -> Option<(u8, bool)> {
    let [first, rest @ ..] = info_requests();
    let reply = |r: &[u8]| r.starts_with(&[0x55, 0x10]).then(|| r.to_vec());
    let head = d.ask(&first, REPLY_MS, reply).or_else(|| d.ask(&first, REPLY_MS, reply))?;
    for r in rest {
        d.ask(&r, REPLY_MS, reply);
    }
    parse_info(&head).map(|(level, power)| (level as u8, power))
}

/// `(level, charging)`; level 0 = keyboard off, out of range or not in 2.4G mode.
fn read(c: &HidColl) -> Option<(u8, bool)> {
    let d = HidDev::open(c)?;
    let info = (c.vid, c.pid) == INFO_DONGLE;
    if info && INFO_ANSWERS.load(Ordering::Relaxed) {
        return read_info(&d);
    }
    // The first request can go unanswered while the 2.4 GHz link wakes up.
    let basic = query(&d).or_else(|| query(&d)).map(|level| (level, false));
    if !info || basic.is_some_and(|b| b.0 > 0) {
        return basic;
    }
    let second = read_info(&d);
    if second.is_some() {
        INFO_ANSWERS.store(true, Ordering::Relaxed);
    }
    second.or(basic)
}

fn name(c: &HidColl) -> String {
    let n = hid::product_string(c);
    let n = n.trim().trim_end_matches(" 2.4G").trim();
    if n.is_empty() || n.eq_ignore_ascii_case("usb dongle") || n.to_ascii_lowercase().ends_with("dongle") { "Wireless keyboard".into() } else { n.to_string() }
}

const INFO_ONLY: [u16; 4] = [0xFEF9, 0xFEFA, 0xFEFD, 0x8012];

/// The whole device info in one 65-byte report (report id 0 first).
fn info_request_long() -> [u8; 65] {
    let mut r = [0u8; 65];
    r[1..4].copy_from_slice(&[0xAA, 0x10, 0x38]);
    r[7] = 0x01;
    r
}

fn poll_info_only(ctx: &mut PollContext) {
    for pid in INFO_ONLY {
        if ctx.is_claimed(0x0C45, pid) {
            continue;
        }
        let colls = ctx.find(0x0C45, pid, |c| {
            c.iface == 3 && c.page() == 0xFF60 && c.usage() == 0x0061 && matches!(c.out_len(), 33 | 65) && c.in_len() == c.out_len()
        });
        let found = colls.iter().find_map(|c| {
            let d = HidDev::open(c)?;
            let reading = if c.out_len() == 33 {
                read_info(&d)
            } else {
                d.ask(&info_request_long(), REPLY_MS, parse_info).map(|(level, power)| (level as u8, power))
            };
            reading.map(|r| (c, r))
        });
        let Some((c, (level, charging))) = found else { continue };
        let s = DeviceStatus {
            key: format!("sonix:0c45:{}", hex4(pid)),
            name: name(c),
            kind: DeviceKind::Keyboard,
            via: "2.4 GHz receiver".into(),
            hw: Some((0x0C45, pid)),
            grace_sec: 1800,
            percent: i32::from(level),
            charging,
            ..Default::default()
        };
        ctx.add(s, 0x0C45, pid);
    }
}

pub fn poll(ctx: &mut PollContext) {
    poll_info_only(ctx);
    for (vid, pid, iface) in DONGLES {
        if ctx.is_claimed(vid, pid) {
            continue;
        }
        let colls = ctx.find(vid, pid, |c| {
            (iface < 0 || c.iface == iface) && c.page() == 0xFF60 && c.usage() == 0x0061 && c.out_len() as usize == LEN + 1 && c.in_len() as usize == LEN + 1
        });
        let Some((c, (level, charging))) = colls.iter().find_map(|c| read(c).map(|l| (c, l))) else { continue };
        let base = DeviceStatus {
            key: format!("sonix:{}:{}", hex4(vid), hex4(pid)),
            name: name(c),
            kind: DeviceKind::Keyboard,
            via: "2.4 GHz receiver".into(),
            hw: Some((vid, pid)),
            grace_sec: 1800,
            ..Default::default()
        };
        let s = if (1..=100).contains(&level) { DeviceStatus { percent: level as i32, charging, ..base } } else { DeviceStatus { connected: false, ..base } };
        ctx.add(s, vid, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_frame() {
        let r = request();
        assert_eq!(r.len(), 33);
        assert_eq!(&r[..3], &[0x00, 0x20, 0x01]);
        assert_eq!(r[32], 0x21);
        assert!(r[3..32].iter().all(|&b| b == 0));
    }

    #[test]
    fn device_info() {
        let [first, second, last] = info_requests();
        assert_eq!(first[..8], [0x00, 0xAA, 0x10, 24, 0, 0, 0, 0]);
        assert_eq!(second[..8], [0x00, 0xAA, 0x10, 24, 24, 0, 0, 0]);
        assert_eq!(last[..8], [0x00, 0xAA, 0x10, 8, 48, 0, 0, 1]);
        let mut r = [0u8; 32];
        r[..3].copy_from_slice(&[0x55, 0x10, 0x18]);
        r[25] = 0x27; // the IO Type 84 Pro owner's 39 %
        assert_eq!(parse_info(&r), Some((39, false)));
        r[26] = 2;
        assert_eq!(parse_info(&r), Some((39, true)));
        r[25] = 0;
        assert_eq!(parse_info(&r), None);
        r[25] = 50;
        r[1] = 0x01; // the echo of 20 01 on this report
        assert_eq!(parse_info(&r), None);
        assert_eq!(parse_info(&r[..20]), None);
        assert_eq!(parse_info(&first[1..]), None);
    }

    #[test]
    fn replies() {
        let mut r = vec![0u8; 32];
        r[..4].copy_from_slice(&[0x20, 0x01, 0x00, 87]);
        assert_eq!(parse(&r), Some(87));
        r[3] = 0;
        assert_eq!(parse(&r), Some(0)); // keyboard off / not in 2.4G mode
        assert_eq!(parse(&[0x20, 0x02, 0x00, 50]), None);
        assert_eq!(parse(&[0x21, 0x01, 0x00, 50]), None);
        assert_eq!(parse(&[0x20, 0x01, 0x00]), None);
    }
}
