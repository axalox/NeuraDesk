//! Sonix-based Pulsar mice on VID 3710: X2 V3 (cable 3402, 1K dongle 5402), X2 V3 eS and other
//! models on the 8K dongle (cable 3406, dongle 5403). The XS-1 on 5406 is CompX (compx.rs).
//!
//! Protocol as documented by the original C++ BatteryHub (GPL-3.0, src/drivers/pulsar.cpp), from
//! PulsarBattery (github.com/darthsoup/PulsarBattery) and pulsar-mouse-linux
//! (github.com/bluesceada/pulsar-mouse-linux, checked on 5402 there); implemented here from those
//! facts. 64-byte feature report 0, only the battery read is sent:
//!
//!   request  00 08 81 01 00 ... SL SH     SL SH = 16-bit sum of packet bytes 0..61
//!   reply    SS 08 81 01 .. .. PP         SS = 01 answered, 02 pending, 05 pending or not linked;
//!                                         PP = level %, FF = no reading
//!
//! No charging flag: on the cable the mouse is charging, and 0 % from a dongle means the mouse is
//! off. Not confirmed on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{self, HidColl, HidDev};
use crate::util::{hex4, sleep_ms};

const VID: u16 = 0x3710;
/// (product, name on the cable or None for a dongle shared by several models). Cables first.
const PRODUCTS: [(u16, Option<&str>); 4] = [(0x3402, Some("Pulsar X2 V3")), (0x3406, Some("Pulsar X2 V3 eS")), (0x5402, None), (0x5403, None)];
const LEN: usize = 65;

pub fn request() -> [u8; LEN] {
    let mut r = [0u8; LEN];
    r[2..5].copy_from_slice(&[0x08, 0x81, 0x01]);
    let sum: u16 = r[1..63].iter().map(|&b| u16::from(b)).sum();
    r[63..].copy_from_slice(&sum.to_le_bytes());
    r
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reply {
    Battery(i32),
    /// Not answered yet; `true` for status 05, which also means "mouse not linked".
    Pending(bool),
    NoReading,
}

/// A feature reply, report id first. None: not (yet) the answer to our read.
pub fn parse(r: &[u8]) -> Option<Reply> {
    if r.len() < 8 || r[2..5] != [0x08, 0x81, 0x01] {
        return None;
    }
    Some(match r[1] {
        0x01 if r[7] <= 100 => Reply::Battery(i32::from(r[7])),
        0x01 => Reply::NoReading,
        s => Reply::Pending(s == 0x05),
    })
}

/// Some(Some(level)), Some(None) = the dongle says the mouse is not linked, None = no answer.
fn query(c: &HidColl) -> Option<Option<i32>> {
    let d = HidDev::open_feature_only(c)?;
    let mut offline = false;
    for _ in 0..3 {
        if !d.set_feature(&request()) {
            return None;
        }
        for _ in 0..6 {
            sleep_ms(50);
            match parse(&d.get_feature(0)?) {
                Some(Reply::Battery(level)) => return Some(Some(level)),
                Some(Reply::NoReading) => return None,
                Some(Reply::Pending(o)) => offline = o,
                None => {}
            }
        }
    }
    offline.then_some(None)
}

/// PRO Dongle 5405 (#789) and the wired ZYWOO The Chosen X 7401: a zeroed `B4` request on the
/// 65-byte Generic Desktop collection, as documented by the original C++ BatteryHub (GPL-3.0,
/// src/drivers/pulsar.cpp, from USB captures in its issue #911). Not confirmed on hardware here.
const B4: [(u16, &str, bool); 2] = [(0x7401, "Pulsar ZYWOO The Chosen X", true), (0x5405, "Pulsar wireless mouse", false)];

/// `(level, charging)` from `B4 LL .. .. ?? 40 CC` (report id 0 stripped). Byte 4 varies between
/// captures (73, 81, 82, 84, 85, 86), so it is not checked (the original's 1.1.3).
pub fn b4_parse(r: &[u8]) -> Option<(i32, bool)> {
    (r.len() >= 7 && r[0] == 0xB4 && r[1] <= 100 && r[5] == 0x40 && r[6] <= 1).then(|| (i32::from(r[1]), r[6] != 0))
}

fn poll_b4(ctx: &mut PollContext) {
    let mut request = [0u8; LEN];
    request[1] = 0xB4;
    for (pid, name, cable) in B4 {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0x0001 && c.usage() == 0x0000 && c.in_len() as usize == LEN && c.out_len() as usize == LEN);
        let Some((percent, charging)) = colls.iter().find_map(|c| HidDev::open(c)?.ask(&request, 1000, b4_parse)) else { continue };
        let s = DeviceStatus {
            key: format!("pulsar:{}", hex4(pid)),
            name: name.into(),
            kind: DeviceKind::Mouse,
            via: if cable { "USB cable" } else { "2.4 GHz receiver" }.into(),
            hw: Some((VID, pid)),
            grace_sec: 1800,
            percent,
            charging,
            ..Default::default()
        };
        ctx.add(s, VID, pid);
    }
}

pub fn poll(ctx: &mut PollContext) {
    poll_b4(ctx);
    for (pid, cable) in PRODUCTS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let mut colls = ctx.find(VID, pid, |c| c.feat_len() as usize >= LEN);
        // Interface 2 refuses the request on dongles that have both; the higher one comes first.
        colls.sort_by_key(|c| std::cmp::Reverse(c.iface));
        let Some((c, reading)) = colls.iter().find_map(|c| query(c).map(|v| (c, v))) else { continue };
        let name = cable.map(str::to_string).unwrap_or_else(|| {
            let product = hid::product_string(c);
            if product.is_empty() || product.contains("Dongle") || product.contains("Receiver") { "Pulsar wireless mouse".into() } else { product }
        });
        let on_cable = cable.is_some();
        let percent = reading.filter(|&p| p > 0 || on_cable);
        let s = DeviceStatus {
            key: format!("pulsar:{}", hex4(pid)),
            name,
            kind: DeviceKind::Mouse,
            via: if on_cable { "USB cable" } else { "2.4 GHz receiver" }.into(),
            hw: Some((VID, pid)),
            grace_sec: 1800,
            percent: percent.unwrap_or(-1),
            charging: on_cable,
            connected: on_cable || percent.is_some(),
            ..Default::default()
        };
        ctx.add(s, VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(status: u8, level: u8) -> [u8; LEN] {
        let mut r = request();
        r[1] = status;
        r[7] = level;
        r
    }

    #[test]
    fn b4_replies() {
        assert_eq!(b4_parse(&[0xB4, 100, 0, 0, 0x84, 0x40, 0]), Some((100, false)));
        assert_eq!(b4_parse(&[0xB4, 55, 0, 0, 0x73, 0x40, 1]), Some((55, true)));
        assert_eq!(b4_parse(&[0xB4, 55, 0, 0, 0x86, 0x41, 1]), None);
        assert_eq!(b4_parse(&[0xB4, 0, 0, 0, 0, 0, 0]), None); // the request read back
    }

    #[test]
    fn request_checksum() {
        let r = request();
        assert_eq!(r[..5], [0x00, 0x00, 0x08, 0x81, 0x01]);
        assert_eq!(r[63..], [0x8A, 0x00]);
    }

    #[test]
    fn replies() {
        assert_eq!(parse(&reply(0x01, 73)), Some(Reply::Battery(73)));
        assert_eq!(parse(&reply(0x01, 0xFF)), Some(Reply::NoReading));
        assert_eq!(parse(&reply(0x02, 0)), Some(Reply::Pending(false)));
        assert_eq!(parse(&reply(0x05, 0)), Some(Reply::Pending(true)));
        assert_eq!(parse(&[0u8; LEN]), None);
    }
}
