//! Mice on the shared "DriverCore" vendor id 373E (LAMZU, Arbiter Studio and unbranded mice such as
//! the "R6 Mouse 2.4G" 373E:0022), on their 2.4 GHz receivers or USB cables.
//!
//! Protocol as documented by the original C++ BatteryHub (GPL-3.0, src/drivers/arbiter.cpp and
//! lamzu.cpp, from the Arbiter Web HUB and LAMZU Aurora web drivers' "IsNewProtocol" getBatPer()),
//! the same read-only status query HaloBattery (MIT, providers/wlmouse.py) documents for WLMOUSE
//! (wlmouse.rs); implemented here from those facts. Vendor collection FFFF (65-byte feature report 0):
//!
//!   SetFeature  00 | 00 00 02 02 00 83 | 00 ...          (status query)
//!   GetFeature  [00] SS .. .. 02 .. 83 CC NN ...         SS = A1 / A2 answered, A0 = mouse asleep
//!                                                        CC = 1 on the cable (charging), NN = level %
//!
//! The legacy receivers report zero when the mouse is off or not linked. The shared Aurora 8K
//! receiver uses A0/A3 for pending/busy, A2 for unsupported, and accepts a successful 0% reading.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{self, HidColl, HidDev};
use crate::util::{hex4, sleep_ms};

const VID: u16 = 0x373E;
const AURORA_8K_RECEIVER: (u16, u16) = (0x37B0, 0x0001);
/// LAMZU's other vendor id: only these receivers, as its bootloader ids must not get the query.
/// Paro Aurora 8K (#778), listed on the same query in OpenMouse mouse-protocol (src/lamzu).
/// Maya 8K: the same feature query 83 in MouseDock (docs/device-db, "lamzu_feature83"); the id is
/// also named by lamzuctl. Thorn V2 (0030 / 0032 / 0040, #667) and Orcus (0042 / 0056): ids and the
/// same query in the original C++ BatteryHub (src/drivers/lamzu.cpp, from LAMZU's Aurora web driver).
/// The other ids are the rest of that table (Tachi, Inca, Maya, Paro, Thorn, Atlantis, Maya M / X).
/// 002E is the "8K Dongle V2" of a device request, with the same feature collection; unconfirmed.
const LAMZU_37B0: [u16; 43] = [
    0x000E, 0x0015, 0x0030, 0x0032, 0x0040, 0x0042, 0x0056, 0x001F, 0x0005, 0x000B, 0x000C, 0x001C, 0x001E, 0x0009, 0x000F, 0x0010, 0x0011, 0x0013, 0x0007,
    0x000D, 0x0017, 0x0019, 0x001B, 0x0021, 0x0003, 0x0023, 0x0025, 0x0027, 0x0028, 0x002B, 0x002A, 0x003E, 0x003F, 0x002C, 0x0052, 0x003A, 0x003B, 0x0044,
    0x003C, 0x0050, 0x0046, 0x002E, AURORA_8K_RECEIVER.1,
];
/// The 37B0 ids that are the mouse on its cable.
// shortcut: cable and receiver of one LAMZU mouse show as two entries; pair them once a user reports both ids.
const LAMZU_CABLES: [u16; 20] = [
    0x0030, 0x0040, 0x0042, 0x0056, 0x0005, 0x0007, 0x0009, 0x0011, 0x0017, 0x001C, 0x001F, 0x0021, 0x0025, 0x0028, 0x002C, 0x003A, 0x003C, 0x003E, 0x0044,
    0x0046,
];
const QUERY: [u8; 7] = [0x00, 0x00, 0x00, 0x02, 0x02, 0x00, 0x83];

#[derive(Debug, PartialEq)]
pub enum Reply {
    Battery {
        percent: i32,
        charging: bool,
    },
    /// The receiver answered but the mouse sleeps, is off or not linked.
    Offline,
}

/// Decodes a feature report, with or without the leading report id byte.
pub fn decode(r: &[u8]) -> Option<Reply> {
    let (st, chg, lvl) = if r.len() >= 9 && r[4] == 0x02 && r[6] == 0x83 && r[0] == 0x00 {
        (r[1], r[7], r[8])
    } else if r.len() >= 8 && r[3] == 0x02 && r[5] == 0x83 {
        (r[0], r[6], r[7])
    } else {
        return None;
    };
    match st {
        0xA0 => Some(Reply::Offline),
        0xA1 | 0xA2 if lvl == 0 && chg == 0 => Some(Reply::Offline),
        0xA1 | 0xA2 if lvl <= 100 => Some(Reply::Battery { percent: lvl as i32, charging: chg == 0x01 }),
        _ => None,
    }
}

// On the shared Aurora receiver A0 (pending) and A3 (busy) can precede a valid reply.
// The request and response are documented in OpenMouse-Project/mouse-protocol#235.
fn decode_shared_aurora(r: &[u8]) -> Option<Reply> {
    let frame = r.strip_prefix(&[0]).unwrap_or(r);
    match frame {
        [0xA1, _, _, len, 0, 0x83, charging, percent @ 0..=100, ..] if *len >= 2 && usize::from(*len) <= frame.len() - 6 => {
            Some(Reply::Battery { percent: i32::from(*percent), charging: *charging == 1 })
        }
        [0xA2, ..] => Some(Reply::Offline), // unsupported
        _ => None,
    }
}

fn read_battery_reply(product: (u16, u16), mut read_after: impl FnMut(u64) -> Option<Vec<u8>>) -> Option<Reply> {
    let shared_aurora = product == AURORA_8K_RECEIVER;
    // The shared receiver can take several seconds to reach a sleeping mouse (OpenMouse #235).
    let delays_ms: &[u64] = if shared_aurora { &[0, 30, 30, 30, 300, 300, 300, 300, 300, 300, 300, 300] } else { &[50; 16] };
    let decode_reply = if shared_aurora { decode_shared_aurora } else { decode };
    delays_ms.iter().find_map(|&delay| decode_reply(&read_after(delay)?))
}

fn query(c: &HidColl) -> Option<Reply> {
    let d = HidDev::open_feature_only(c).or_else(|| HidDev::open(c))?;
    if !d.set_feature(&QUERY) {
        return None;
    }
    read_battery_reply((c.vid, c.pid), |delay| {
        sleep_ms(delay);
        d.get_feature(0)
    })
}

fn key(vid: u16, pid: u16) -> String {
    if vid == VID { format!("drivercore:{}", hex4(pid)) } else { format!("drivercore:{}:{}", hex4(vid), hex4(pid)) }
}

pub fn poll(ctx: &mut PollContext) {
    let lamzu = LAMZU_37B0.map(|pid| (0x37B0, pid));
    for (vid, pid) in ctx.products(VID).into_iter().chain(lamzu) {
        if ctx.is_claimed(vid, pid) {
            continue;
        }
        let shared_aurora = (vid, pid) == AURORA_8K_RECEIVER;
        let colls = ctx.find(vid, pid, |c| c.page() == 0xFFFF && c.feat_len() == 65 && (!shared_aurora || c.usage() == 0));
        if colls.is_empty() {
            continue;
        }
        let name = if shared_aurora {
            "LAMZU Aurora 8K Receiver".into()
        } else {
            let product = crate::report::clean_name(&hid::product_string(&colls[0]));
            if product.is_empty() || product == "?" { format!("Mouse {}", hex4(pid)) } else { product }
        };
        let base = DeviceStatus {
            key: key(vid, pid),
            name,
            kind: DeviceKind::Mouse,
            via: if vid == 0x37B0 && LAMZU_CABLES.contains(&pid) { "USB cable" } else { "2.4 GHz receiver" }.into(),
            hw: Some((vid, pid)),
            grace_sec: 1800,
            ..Default::default()
        };
        let s = match colls.iter().find_map(query) {
            Some(Reply::Battery { percent, charging }) => DeviceStatus { percent, charging, ..base },
            Some(Reply::Offline) | None => DeviceStatus { connected: false, ..base },
        };
        ctx.add(s, vid, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_aurora_receiver_without_a_mouse_has_no_connected_reading() {
        let coll = HidColl { vid: 0x37B0, pid: 0x0001, iface: 2, usage_page: 0xFFFF, feature_len: 65, ..Default::default() };
        let mut ctx = PollContext { colls: vec![coll.clone()], ..Default::default() };
        poll(&mut ctx);
        assert!(ctx.is_claimed(0x37B0, 0x0001));
        assert_eq!(ctx.out.len(), 1);
        assert!(!ctx.out[0].connected);
        assert_eq!(ctx.out[0].name, "LAMZU Aurora 8K Receiver");

        let mut others = PollContext { colls: vec![HidColl { usage_id: 1, ..coll.clone() }, HidColl { pid: 0x0002, ..coll }], ..Default::default() };
        poll(&mut others);
        assert!(others.claimed.is_empty());
    }

    #[test]
    fn shared_aurora_battery_exchange() {
        assert_eq!(QUERY, [0, 0, 0, 2, 2, 0, 0x83]);
        let mut frame = [0u8; 65];
        frame[..9].copy_from_slice(&[0, 0xA1, 0, 0, 2, 0, 0x83, 1, 73]);
        assert_eq!(decode_shared_aurora(&frame), Some(Reply::Battery { percent: 73, charging: true }));
        frame[7..9].copy_from_slice(&[0, 56]);
        assert_eq!(decode_shared_aurora(&frame[1..]), Some(Reply::Battery { percent: 56, charging: false }));
        for (charging, percent) in [(0, 0), (1, 100)] {
            frame[7..9].copy_from_slice(&[charging, percent]);
            assert_eq!(decode_shared_aurora(&frame), Some(Reply::Battery { percent: i32::from(percent), charging: charging == 1 }));
        }
        for status in [0xA0, 0xA3] {
            frame[1] = status;
            assert_eq!(decode_shared_aurora(&frame), None);
        }
        frame[1] = 0xA2;
        assert_eq!(decode_shared_aurora(&frame), Some(Reply::Offline));
    }

    #[test]
    fn shared_aurora_waits_for_a_slow_waking_mouse() {
        let mut elapsed = 0;
        let result = read_battery_reply((0x37B0, 0x0001), |delay| {
            elapsed += delay;
            let status = if elapsed >= 2490 { 0xA1 } else if elapsed < 90 { 0xA0 } else { 0xA3 };
            Some(vec![0, status, 0, 0, 2, 0, 0x83, 0, 82])
        });
        assert_eq!(result, Some(Reply::Battery { percent: 82, charging: false }));
        assert_eq!(elapsed, 2490);
    }

    #[test]
    fn shared_aurora_requires_a_complete_battery_reply() {
        let reply = [0, 0xA1, 0, 0, 2, 0, 0x83, 0, 69];
        assert_eq!(decode_shared_aurora(&reply[..8]), None);
        assert_eq!(decode_shared_aurora(&QUERY), None);
        for (index, value) in [(1, 0x55), (4, 1), (4, 3), (5, 1), (6, 0x81), (8, 101)] {
            let mut r = reply;
            r[index] = value;
            assert_eq!(decode_shared_aurora(&r), None);
        }
    }

    fn reply(lead: bool, st: u8, chg: u8, lvl: u8) -> Vec<u8> {
        let mut r = vec![0u8; 65];
        let o = lead as usize;
        r[o..o + 8].copy_from_slice(&[st, 0x00, 0x00, 0x02, 0x02, 0x83, chg, lvl]);
        r
    }

    #[test]
    fn the_other_vendor_id_has_its_own_keys() {
        assert_ne!(key(VID, 0x000E), key(0x37B0, 0x000E));
        assert_eq!(key(VID, 0x0022), format!("drivercore:{}", hex4(0x0022)));
    }

    #[test]
    fn battery() {
        assert_eq!(decode(&reply(true, 0xA1, 0, 77)), Some(Reply::Battery { percent: 77, charging: false }));
        assert_eq!(decode(&reply(false, 0xA2, 1, 50)), Some(Reply::Battery { percent: 50, charging: true }));
    }

    #[test]
    fn offline() {
        assert_eq!(decode(&reply(true, 0xA0, 0, 0)), Some(Reply::Offline));
        assert_eq!(decode(&reply(false, 0xA1, 0, 0)), Some(Reply::Offline));
    }

    #[test]
    fn rejected() {
        // Our own query read back, an unknown status, and a level out of range.
        let mut q = vec![0u8; 65];
        q[..7].copy_from_slice(&QUERY);
        assert_eq!(decode(&q), None);
        assert_eq!(decode(&reply(true, 0x55, 0, 50)), None);
        assert_eq!(decode(&reply(true, 0xA1, 0, 101)), None);
    }
}
