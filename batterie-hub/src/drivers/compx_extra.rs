//! More mice on CompX's "report 8" protocol (see compx.rs, whose frame helpers are reused here):
//!
//! * Scyrox V6 / V8 on the "SCYROX 8K Dongle" 3554:F5F7 and on their USB cable 3554:F5F6. Both mice
//!   share the receiver, which does not say which one is linked: shown as "Scyrox V6 / V8".
//!   Ids and protocol from HaloBattery (MIT, github.com/HeyOkay/HaloBattery, providers/pulsar.py,
//!   measured on hardware in HaloBattery issue #182), MouseDock (MIT,
//!   github.com/late-autumn-gif/mousedock, docs/SCYROX-V6-V8-LEGACY.md, read off Scyrox's official
//!   S-Center web driver) and BrimDeck (Apache-2.0, github.com/MoFeng2223/BrimDeck,
//!   src/BrimDeck.Core/DeviceProtocols.cs).
//! * ATK mice on the "ATK Mouse 8K Dongle" 373B:101B (ATK Fire X 8K and other ATK 8K mice). Listed on
//!   the same frame by HaloBattery (providers/pulsar.py, CHANGELOG) and BrimDeck (ATK receivers);
//!   its collections are the CompX family's (FF02:0002 plus FF03..FF06).
//! * ATK "Wireless mouse 8k dongle" 373B:111A, verified with an ATK U2 Ultra on Windows.
//!   Its FF02:0002 collection has 17-byte Input and Output report 08 and no Feature reports.
//! * Mice on CompX's newer receivers with the same collections (FF02:0002 17/17 on interface 1 plus
//!   FF03..FF05): Gravastar Mercury X 3554:F575 (issue #170, read by the original C++ BatteryHub's
//!   Kysona driver, GPL-3.0, src/drivers/kysona.cpp, which sends this frame to every 3554 receiver
//!   but the AULA keyboard ones), LAMZU 1K Champion Receiver 3554:F50D (#149), IO Aurora Receiver
//!   3554:FB08 (#151), Red Square Kiro 1K Receiver 3554:FB5A (#153) and VGN DragonFly F2 Ultra+
//!   3554:FB49 (#166), VGN DragonFly F2 Pro Max 3554:FB3E (#524, checked on the reporter's mouse), Ardor Gaming Phantom Pro 3554:F5C4 (#181) / Phantom Pro V2 3554:F52D
//!   (#185), and Force One Phantom PRO: wireless receiver 3554:F5CC / USB 3554:F5CA (#622, both expose FF02:0002).
//!   A receiver that does not speak the protocol gives no checksummed reply and is
//!   asked again only once a minute.
//!
//! * Other ATK / VXE mice and receivers: the ids ATK HUB (ATK's web driver) reads with this frame
//!   and the ones measured with it, as collected in BrimDeck (DeviceProtocols.cs, CompxOfficial and
//!   CompxFramed). None tried here: one is listed only once it gives a level.
//!
//! Implemented here from those facts. On interface 1, vendor collection FF02:0002 (17-byte input and
//! output report 08):
//!
//!   request  08 CC 00 ... 00 SS          SS (byte 16) = 0x55 - sum(bytes 0..15)
//!   cmd 03   reply [6] = 1 when the mouse is linked to the receiver, 0 when it is not
//!   cmd 04   reply [6] = level 0..100, [7] = 1 on USB power (charging), [8..9] = mV (big endian)
//!
//! Only these two commands are sent (read-only; no pairing, DPI or firmware command). Our own request
//! read back is not a reply. A receiver whose mouse is off, asleep or out of range is shown as
//! disconnected.
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::drivers::compx::{CMD_POWER, CMD_STATUS, parse_power, parse_status, request};
use crate::hid::{self, HidColl, HidDev};
use crate::util::Deadline;

const LEN: u16 = 17;
const ATK_111A: (u16, u16) = (0x373B, 0x111A);
const REPLY_MS: u64 = 300;
/// Nothing answered at all: ask again only after this (the entry stays, disconnected).
const SILENT_QUERY_EVERY: Duration = Duration::from_secs(60);

struct Product {
    vid: u16,
    pid: u16,
    name: &'static str,
    /// Receiver and cable of one mouse share the key, so a charging mouse is listed once.
    key: &'static str,
    cable: bool,
}

const PRODUCTS: [Product; 18] = [
    Product { vid: 0x3554, pid: 0xF5F7, name: "Scyrox V6 / V8", key: "scyrox:v6v8", cable: false },
    Product { vid: 0x3554, pid: 0xF5F6, name: "Scyrox V6 / V8", key: "scyrox:v6v8", cable: true },
    Product { vid: 0x373B, pid: 0x101B, name: "ATK 8K mouse", key: "compx:373b:101b", cable: false },
    Product { vid: ATK_111A.0, pid: ATK_111A.1, name: "ATK 8K mouse", key: "compx:373b:111a", cable: false },
    // "Wireless mouse 8k dongle-L": ATK A9 Ultimate (HaloBattery providers/pulsar.py), ATK F1 V2
    // (issue #130); BatteryTray (MIT, src/providers/oem_mouse.rs) reads it with the same frame.
    Product { vid: 0x373B, pid: 0x11D9, name: "ATK 8K mouse", key: "compx:373b:11d9", cable: false },
    Product { vid: 0x373B, pid: 0x11B6, name: "ATK A9 Ultimate", key: "compx:373b:11d9", cable: true },
    Product { vid: 0x3554, pid: 0xF575, name: "Gravastar Mercury X", key: "compx:3554:f575", cable: false },
    Product { vid: 0x3554, pid: 0xF50D, name: "LAMZU mouse", key: "compx:3554:f50d", cable: false },
    Product { vid: 0x3554, pid: 0xFB08, name: "IO Aurora", key: "compx:3554:fb08", cable: false },
    Product { vid: 0x3554, pid: 0xFB09, name: "Dark Project Novus SE", key: "compx:3554:fb08", cable: true},
    Product { vid: 0x3554, pid: 0xFB5A, name: "Red Square Kiro", key: "compx:3554:fb5a", cable: false },
    Product { vid: 0x3554, pid: 0xFB49, name: "VGN DragonFly F2 Ultra+", key: "compx:3554:fb49", cable: false },
    // VGN DragonFly F2 Pro Max (#524): the same collections; the status and power frames checked on
    // the reporter's own mouse.
    Product { vid: 0x3554, pid: 0xFB3E, name: "VGN DragonFly F2 Pro Max", key: "compx:3554:fb3e", cable: false },
    // Ardor Gaming Phantom Pro (#181) and Phantom Pro V2 (#185): the same collections.
    Product { vid: 0x3554, pid: 0xF5C4, name: "Ardor Gaming Phantom Pro", key: "compx:3554:f5c4", cable: false },
    Product { vid: 0x3554, pid: 0xF52D, name: "Ardor Gaming Phantom Pro V2", key: "compx:3554:f52d", cable: false },
    // "Wireless mouse 8k NANO dongle-L" (ATK ZERO, #204): Joule (github.com/DillanCidral/Joule,
    // CompxProvider.cs) reads it with this frame, confirmed on an A9 Ultra V2; also in BatteryTray.
    Product { vid: 0x373B, pid: 0x11FE, name: "ATK 8K mouse", key: "compx:373b:11fe", cable: false },
    // Force One Phantom PRO: the 2.4 GHz receiver and wired identity share the same FF02:0002 battery protocol.
    Product { vid: 0x3554, pid: 0xF5CC, name: "Force One Phantom PRO", key: "compx:3554:f5cc", cable: false },
    Product { vid: 0x3554, pid: 0xF5CA, name: "Force One Phantom PRO", key: "compx:3554:f5cc", cable: true },
];

/// ATK ids (373B) listed only once they answer.
const ATK_HUB: [u16; 162] = [
    0x1014, 0x1015, 0x1016, 0x1017, 0x1018, 0x1019, 0x102E, 0x102F, 0x1030, 0x1031, 0x103C, 0x103D,
    0x103E, 0x1045, 0x104A, 0x104B, 0x104C, 0x105B, 0x1065, 0x1066, 0x1067, 0x1068, 0x1069, 0x106A,
    0x1084, 0x1086, 0x1087, 0x10AC, 0x10C7, 0x10C8, 0x10CA, 0x10CB, 0x10CC, 0x10E7, 0x10E8, 0x10E9,
    0x10FD, 0x1106, 0x1107, 0x110D, 0x110E, 0x1115, 0x1116, 0x1117, 0x111B, 0x1135, 0x113E, 0x113F,
    0x1149, 0x114A, 0x114B, 0x114C, 0x1157, 0x1158, 0x1159, 0x115B, 0x115C, 0x115D, 0x115E, 0x11A0,
    0x11A6, 0x11A7, 0x11A9, 0x11AA, 0x11AB, 0x11B3, 0x11C8, 0x11CC, 0x11CD, 0x11CE, 0x11CF,
    0x11D2, 0x11D8, 0x11DD, 0x11E3, 0x11E4, 0x11E5, 0x11E7, 0x11EC, 0x11ED, 0x11F0, 0x11F2, 0x11F3,
    0x11F5, 0x11F6, 0x11F7, 0x11F9, 0x11FD, 0x1201, 0x120A, 0x120B, 0x120D, 0x120E, 0x121F, 0x1230,
    0x1245, 0x1246, 0x1248, 0x1249, 0x124A, 0x124E, 0x1256, 0x125A, 0x1266, 0x1269, 0x126C, 0x126D,
    0x126E, 0x126F, 0x1270, 0x1271, 0x1273, 0x1274, 0x127A, 0x127C, 0x127E, 0x127F, 0x1285, 0x1289,
    0x128A, 0x128B, 0x128C, 0x128D, 0x128E, 0x1292, 0x1293, 0x1296, 0x129B, 0x129C, 0x129D, 0x12A2,
    0x12A7, 0x12A8, 0x12A9, 0x12AB, 0x12AF, 0x12B0, 0x12B3, 0x12B4, 0x12BF, 0x12C6, 0x12CC, 0x12D7,
    0x12DA, 0x12E9, 0x12F7, 0x12F9, 0x12FA, 0x12FB, 0x12FF, 0x1303, 0x1316, 0x131A, 0x132A, 0x132B,
    0x133B, 0x1340, 0x1341, 0x1342, 0x1358, 0x1359, 0x1363,
];

#[derive(Debug, PartialEq, Eq)]
pub enum Reading {
    /// Level, on USB power, millivolts.
    Power(i32, bool, i32),
    /// The receiver answered, but no mouse is linked or the mouse did not answer.
    Away,
}

/// Combines the replies to cmd 03 (linked) and cmd 04 (power); None when nothing valid came back.
pub fn combine(linked: Option<bool>, power: Option<(i32, bool, i32)>) -> Option<Reading> {
    if linked == Some(false) {
        return Some(Reading::Away);
    }
    match power {
        Some((level, on_power, mv)) => Some(Reading::Power(level, on_power, mv)),
        None => linked.map(|_| Reading::Away),
    }
}

/// Parses one input report as the reply to `cmd`; our own request read back is not a reply.
pub fn parse_reply<T>(cmd: u8, r: &[u8], parse: fn(&[u8]) -> Option<T>) -> Option<T> {
    if r.len() >= LEN as usize && r[..LEN as usize] == request(cmd) {
        return None;
    }
    parse(r)
}

fn query<T>(d: &HidDev, cmd: u8, parse: fn(&[u8]) -> Option<T>) -> Option<T> {
    d.flush();
    if !d.write(&request(cmd)) {
        return None;
    }
    let end = Deadline::in_ms(REPLY_MS);
    while !end.passed() {
        if let Some(v) = d.read(end.left_ms()).and_then(|r| parse_reply(cmd, &r, parse)) {
            return Some(v);
        }
    }
    None
}

fn battery_collection(c: &HidColl, cable: bool) -> bool {
    let interface_matches = if (c.vid, c.pid) == ATK_111A { c.iface == 1 && c.feat_len() == 0 } else { cable || c.iface == 1 };
    interface_matches && c.page() == 0xFF02 && c.usage() == 0x0002 && c.in_len() == LEN && c.out_len() == LEN
}

fn checked_atk_111a_reply(r: &[u8], min_payload: u8) -> Option<&[u8]> {
    // The status and echoed address must be zero. In the measured power reply, the declared
    // payload counts the two battery fields, and millivolts follow those bytes.
    (r.len() == usize::from(LEN) && r[2..5] == [0, 0, 0] && (min_payload..=10).contains(&r[5])).then_some(r)
}

fn parse_atk_111a_status(r: &[u8]) -> Option<bool> {
    parse_status(checked_atk_111a_reply(r, 1)?)
}

fn parse_atk_111a_power(r: &[u8]) -> Option<(i32, bool, i32)> {
    parse_power(checked_atk_111a_reply(r, 2)?)
}

fn read(c: &HidColl) -> Option<Reading> {
    let d = HidDev::open(c)?;
    let atk_111a = (c.vid, c.pid) == ATK_111A;
    if atk_111a && !d.supports_io_report(0x08) {
        return None;
    }
    let linked = query(&d, CMD_STATUS, if atk_111a { parse_atk_111a_status } else { parse_status });
    if linked == Some(false) {
        return Some(Reading::Away);
    }
    combine(linked, query(&d, CMD_POWER, if atk_111a { parse_atk_111a_power } else { parse_power }))
}

/// Recognises whether a receiver's product string names IO Aurora or Dark Project Novus SE.
/// Both share VID 0x3554 / PID 0xFB08, so the USB product string is the only thing that
/// distinguishes them; an empty / unrecognised string keeps the historical default (IO Aurora).
pub fn name_from_product_string(product: &str) -> Option<&'static str> {
    let p = product.to_lowercase();
    if p.contains("dark project") && p.contains("novus se") {
        Some("Dark Project Novus SE")
    } else {
        Some("IO Aurora")
    }
}

static NEXT_TRY: Mutex<Option<HashMap<(u16, u16), Instant>>> = Mutex::new(None);

pub fn poll(ctx: &mut PollContext) {
    let hub = ATK_HUB.iter().map(|&pid| (Product { vid: 0x373B, pid, name: "ATK mouse", key: "", cable: false }, true));
    for (p, only_when_answering) in PRODUCTS.into_iter().map(|p| (p, false)).chain(hub) {
        let (vid, pid) = (p.vid, p.pid);
        let key = if p.key.is_empty() { format!("compx:373b:{pid:04x}") } else { p.key.to_string() };
        if ctx.is_claimed(vid, pid) {
            continue;
        }
        let colls = ctx.find(vid, pid, |c| battery_collection(c, p.cable));
        if colls.is_empty() {
            continue;
        }
        // IO Aurora and Dark Project Novus SE share VID/PID 3554:FB08; tell them apart by the
        // USB product string (Dark Project's dongle names itself "Dark Project ...").
        let name = if vid == 0x3554 && pid == 0xFB08 {
            let product = colls.iter().map(hid::product_string).collect::<Vec<_>>().join(" ");
            name_from_product_string(&product).unwrap_or(p.name)
        } else {
            p.name
        };
        let due = {
            let mut g = NEXT_TRY.lock().unwrap_or_else(|e| e.into_inner());
            g.get_or_insert_with(HashMap::new).get(&(vid, pid)).is_none_or(|t| Instant::now() >= *t)
        };
        let reading = if due { colls.iter().find_map(read) } else { None };
        if due {
            let mut g = NEXT_TRY.lock().unwrap_or_else(|e| e.into_inner());
            let m = g.get_or_insert_with(HashMap::new);
            if reading.is_none() {
                m.insert((vid, pid), Instant::now() + SILENT_QUERY_EVERY);
            } else {
                m.remove(&(vid, pid));
            }
        }
        let base = DeviceStatus {
            key: key.clone(),
            name: name.into(),
            kind: DeviceKind::Mouse,
            via: if p.cable { "USB cable" } else { "2.4 GHz receiver" }.into(),
            hw: Some((vid, pid)),
            grace_sec: 1800,
            ..Default::default()
        };
        match reading {
            Some(Reading::Power(level, on_power, mv)) => {
                let charging = on_power || p.cable;
                // Receiver and cable both present (charging): one entry.
                if let Some(o) = ctx.out.iter_mut().find(|o| o.key == key) {
                    *o = DeviceStatus { percent: level, charging, millivolts: mv, hw: o.hw, via: o.via.clone(), ..base };
                    o.stamp_measurement();
                    ctx.claim(vid, pid);
                } else {
                    ctx.add(DeviceStatus { percent: level, charging, millivolts: mv, ..base }, vid, pid);
                }
            }
            _ if only_when_answering => {}
            _ if p.cable => ctx.claim(vid, pid), // the cable alone does not answer: nothing to show
            _ => {
                if ctx.out.iter().any(|o| o.key == key) {
                    ctx.claim(vid, pid);
                } else {
                    ctx.add(DeviceStatus { connected: false, ..base }, vid, pid);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drivers::compx::checksum;

    fn reply(bytes: &[u8]) -> Vec<u8> {
        let mut f = vec![0u8; 17];
        f[..bytes.len()].copy_from_slice(bytes);
        f[16] = checksum(&f);
        f
    }

    #[test]
    fn requests() {
        // 08 03 ... 4A and 08 04 ... 49: the whole frame sums to 0x55.
        assert_eq!(request(CMD_STATUS)[16], 0x4A);
        assert_eq!(request(CMD_POWER)[16], 0x49);
    }

    #[test]
    fn power_reply() {
        // HaloBattery's F5F7 test: 90 %, on battery, 4076 mV (0x0FEC).
        let r = reply(&[0x08, 0x04, 0, 0, 0, 0, 90, 0, 0x0F, 0xEC]);
        assert_eq!(combine(Some(true), parse_power(&r)), Some(Reading::Power(90, false, 4076)));
        let r = reply(&[0x08, 0x04, 0, 0, 0, 0, 63, 1, 0x10, 0x04]);
        assert_eq!(combine(Some(true), parse_power(&r)), Some(Reading::Power(63, true, 4100)));
    }

    #[test]
    fn mouse_away() {
        let off = reply(&[0x08, 0x03, 0, 0, 0, 0, 0]);
        assert_eq!(combine(parse_status(&off), None), Some(Reading::Away));
        let on = reply(&[0x08, 0x03, 0, 0, 0, 0, 1]);
        assert_eq!(combine(parse_status(&on), None), Some(Reading::Away));
        assert_eq!(combine(None, None), None);
    }

    #[test]
    fn rejected_replies() {
        let mut bad = reply(&[0x08, 0x04, 0, 0, 0, 0, 90]);
        bad[16] ^= 1; // checksum
        assert_eq!(parse_power(&bad), None);
        assert_eq!(parse_power(&reply(&[0x08, 0x04, 0, 0, 0, 0, 101])), None); // level
        assert_eq!(parse_power(&reply(&[0x08, 0x03, 0, 0, 0, 0, 90])), None); // other command
    }

    #[test]
    fn echo_is_not_a_reply() {
        // Our own request read back must not count as "0 %" or "not linked".
        assert_eq!(parse_reply(CMD_POWER, &request(CMD_POWER), parse_power), None);
        assert_eq!(parse_reply(CMD_STATUS, &request(CMD_STATUS), parse_status), None);
        let r = reply(&[0x08, 0x04, 0, 0, 0, 0, 90, 0, 0x0F, 0xEC]);
        assert_eq!(parse_reply(CMD_POWER, &r, parse_power), Some((90, false, 4076)));
    }

    #[test]
    fn atk_111a_collection() {
        let product = PRODUCTS.iter().find(|p| (p.vid, p.pid) == ATK_111A).unwrap();
        assert_eq!(product.name, "ATK 8K mouse");
        assert_eq!(product.key, "compx:373b:111a");
        assert!(!product.cable);
        let c =
            HidColl { vid: product.vid, pid: product.pid, iface: 1, usage_page: 0xFF02, usage_id: 2, input_len: LEN, output_len: LEN, ..Default::default() };
        assert!(battery_collection(&c, false));
        assert!(!battery_collection(&HidColl { feature_len: 8, ..c.clone() }, false));
        assert!(!battery_collection(&HidColl { usage_page: 0xFF04, ..c.clone() }, false));
        assert!(!battery_collection(&HidColl { iface: 2, ..c.clone() }, true));
        assert!(battery_collection(&HidColl { pid: 0x11B6, iface: 2, ..c.clone() }, true));
        assert!(!battery_collection(&HidColl { output_len: LEN - 1, ..c.clone() }, false));
        assert!(battery_collection(&HidColl { pid: 0x101B, feature_len: 8, ..c }, false));
    }

    #[test]
    fn atk_111a_status_replies() {
        for (value, expected) in [(0, Some(false)), (1, Some(true)), (2, None)] {
            let r = reply(&[0x08, CMD_STATUS, 0, 0, 0, 1, value]);
            assert_eq!(parse_reply(CMD_STATUS, &r, parse_atk_111a_status), expected);
        }
        assert_eq!(parse_reply(CMD_STATUS, &request(CMD_STATUS), parse_atk_111a_status), None);
        assert_eq!(parse_atk_111a_status(&reply(&[0x08, CMD_STATUS, 0, 0, 0, 0, 1])), None);
    }

    #[test]
    fn atk_111a_power_replies() {
        let measured = [0x08, CMD_POWER, 0, 0, 0, 2, 0x1E, 0, 0x0E, 0x78, 0, 0, 0, 0, 0, 0, 0xA3];
        assert_eq!(parse_reply(CMD_POWER, &measured, parse_atk_111a_power), Some((30, false, 3704)));
        let charging = reply(&[0x08, CMD_POWER, 0, 0, 0, 2, 0, 1, 0x0E, 0x78]);
        assert_eq!(parse_reply(CMD_POWER, &charging, parse_atk_111a_power), Some((0, true, 3704)));

        assert_eq!(parse_reply(CMD_POWER, &request(CMD_POWER), parse_atk_111a_power), None);
        assert_eq!(parse_atk_111a_power(&measured[..16]), None);
        for (i, value) in [(0, 7), (1, CMD_STATUS), (2, 1), (3, 1), (4, 1), (5, 0), (5, 1), (5, 11), (6, 101), (7, 2)] {
            let mut invalid = measured;
            invalid[i] = value;
            invalid[16] = checksum(&invalid);
            assert_eq!(parse_atk_111a_power(&invalid), None, "byte {i} set to {value}");
        }
        let mut bad_checksum = measured;
        bad_checksum[16] ^= 1;
        assert_eq!(parse_atk_111a_power(&bad_checksum), None);
    }

    #[test]
    fn only_listed_ids() {
        assert!(PRODUCTS.iter().all(|p| !(p.vid == 0x3554 && (p.pid == 0xFA09 || p.pid == 0xFB40))));
        let phantom_wireless = PRODUCTS.iter().find(|p| p.vid == 0x3554 && p.pid == 0xF5CC).unwrap();
        let phantom_wired = PRODUCTS.iter().find(|p| p.vid == 0x3554 && p.pid == 0xF5CA).unwrap();
        assert_eq!(phantom_wireless.name, "Force One Phantom PRO");
        assert!(!phantom_wireless.cable);
        assert!(phantom_wired.cable);
        assert_eq!(phantom_wireless.key, phantom_wired.key);

        let atk_wireless = PRODUCTS.iter().find(|p| p.vid == 0x373B && p.pid == 0x11D9).unwrap();
        let atk_wired = PRODUCTS.iter().find(|p| p.vid == 0x373B && p.pid == 0x11B6).unwrap();
        assert!(!atk_wireless.cable);
        assert!(atk_wired.cable);
        assert_eq!(atk_wireless.key, "compx:373b:11d9");
        assert_eq!(atk_wireless.key, atk_wired.key);
        assert!(!ATK_HUB.contains(&0x11B6));
    }
}
