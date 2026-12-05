//! EWEADN S7 / S9 series, MACHENIKE L9 X1 8K and RK M3 mice (VID 372E) on their 2.4 GHz receivers or
//! USB cables.
//!
//! Protocol from TaskbarVitals (github.com/symNistaken/TaskbarVitals, GPL-3.0,
//! src/drivers/eweadn.cpp, from EWEADN's web driver, checked on an S9 Pro receiver), the same
//! frames as in VigilWatt (MIT, docs/hardware/brands/eweadn.md); implemented here from those
//! facts. Vendor collection FF00:0001, 64-byte feature report 3:
//!
//!   request  03 SS 50 00 00 CC UU        SS = sum of the bytes after it
//!   reply    03 .. 00 NN 00 .. DD ..     [2] = 0 accepted, NN = data length, data from byte 6
//!   47 00    data[0] = 1 when the mouse is linked to the receiver (receivers only)
//!   4F 81    data[0]: bit 7 charging, bits 0..6 level %
//!
//! MACHENIKE (372E:101F, cables 1020 / 104F; BrimDeck, src/BrimDeck.Core/Brands/Eweadn.cs, from
//! Machenike's web driver) and RK M3 (372E:1019, cable 102A; TaskbarVitals, from RK's web driver,
//! tested on the receiver there) take 4F 81 with sequence number 2 in byte 4, echoed in the reply,
//! whose byte 5 is 1 when the mouse answered; no link check is sent to them.
//!
//! Only these two reads are sent. Not confirmed on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;
use crate::util::{hex4, sleep_ms};

const VID: u16 = 0x372E;
const LEN: usize = 64;
const REPORT: u8 = 0x03;

/// (pid, name, on its cable)
const EWEADN: [(u16, &str, bool); 8] = [
    (0x1026, "EWEADN wireless mouse", false),
    (0x1033, "EWEADN wireless mouse", false),
    (0x103D, "EWEADN wireless mouse", false),
    (0x1055, "EWEADN wireless mouse", false),
    (0x1027, "EWEADN S9 Ultra", true),
    (0x1029, "EWEADN S9 Pro", true),
    (0x105E, "EWEADN S9 Max", true),
    (0x108D, "EWEADN S9 Ultra+", true),
];
/// The same frames with sequence number 2.
const SEQ2: [(u16, &str, bool); 5] = [
    (0x101F, "MACHENIKE L9 X1", false),
    (0x1020, "MACHENIKE L9 X1", true),
    (0x104F, "MACHENIKE L9 X1", true),
    (0x1019, "RK M3", false),
    (0x102A, "RK M3", true),
];

pub fn request(cmd: u8, sub: u8, seq: u8) -> [u8; LEN] {
    let mut r = [0u8; LEN];
    r[0] = REPORT;
    r[2] = 0x50;
    r[4] = seq;
    r[5] = cmd;
    r[6] = sub;
    r[1] = r[2..].iter().fold(0u8, |a, &b| a.wrapping_add(b));
    r
}

/// The first data byte of an accepted reply to the request with sequence number `seq`.
pub fn parse(r: &[u8], seq: u8) -> Option<u8> {
    let ok = r.len() > 6 && r[0] == REPORT && r[2] == 0 && r[4] == seq && r[3] > 0 && 6 + r[3] as usize <= r.len();
    (ok && (seq == 0 || r[5] == 1)).then(|| r[6])
}

/// (level, charging) from the data byte of 4F 81.
pub fn battery(data: u8) -> Option<(i32, bool)> {
    let level = (data & 0x7F) as i32;
    (1..=100).contains(&level).then_some((level, data & 0x80 != 0))
}

fn query(d: &HidDev, cmd: u8, sub: u8, seq: u8) -> Option<u8> {
    if !d.set_feature(&request(cmd, sub, seq)) {
        return None;
    }
    (0..3).find_map(|_| {
        // RK's driver waits 200 ms: an earlier read can return the previous reply.
        sleep_ms(if seq == 0 { 100 } else { 200 });
        d.get_feature(REPORT).and_then(|r| parse(&r, seq))
    })
}

pub fn poll(ctx: &mut PollContext) {
    let all = EWEADN.iter().map(|m| (*m, 0)).chain(SEQ2.iter().map(|m| (*m, 2)));
    for ((pid, name, cable), seq) in all {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0xFF00 && c.usage() == 0x0001 && c.feat_len() as usize == LEN);
        let Some(d) = colls.first().and_then(HidDev::open_feature_only) else { continue };
        let base = DeviceStatus {
            key: format!("eweadn:{}", hex4(pid).to_lowercase()),
            name: name.into(),
            kind: DeviceKind::Mouse,
            via: if cable { "USB cable" } else { "2.4 GHz receiver" }.into(),
            hw: Some((VID, pid)),
            grace_sec: 600,
            ..Default::default()
        };
        // A receiver that says no mouse is linked: asleep or switched off.
        let linked = if cable || seq != 0 { Some(1) } else { query(&d, 0x47, 0x00, seq) };
        let s = match linked {
            None => continue, // not this protocol, or no answer
            Some(1) => match query(&d, 0x4F, 0x81, seq).and_then(battery) {
                Some((percent, charging)) => DeviceStatus { percent, charging, ..base },
                None => continue,
            },
            Some(_) => DeviceStatus { connected: false, ..base },
        };
        ctx.add(s, VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        assert_eq!(request(0x4F, 0x81, 0)[..7], [0x03, 0x20, 0x50, 0x00, 0x00, 0x4F, 0x81]);
        assert_eq!(request(0x4F, 0x81, 2)[..7], [0x03, 0x22, 0x50, 0x00, 0x02, 0x4F, 0x81]);
        // A reply recorded by VigilWatt (73 %), here for sequence number 0.
        let mut r = [0u8; LEN];
        r[..7].copy_from_slice(&[0x03, 0x50, 0x00, 0x0B, 0x00, 0x01, 0x49]);
        assert_eq!(parse(&r, 0).and_then(battery), Some((73, false)));
        assert_eq!(parse(&r, 2), None); // another request's reply
        r[4] = 2;
        assert_eq!(parse(&r, 2).and_then(battery), Some((73, false)));
        r[5] = 0; // the mouse did not answer
        assert_eq!(parse(&r, 2), None);
        r[5] = 1;
        r[2] = 1; // refused
        assert_eq!(parse(&r, 2), None);
        assert_eq!(parse(&request(0x4F, 0x81, 0), 0), None); // the request read back
        assert_eq!(battery(0x80 | 55), Some((55, true)));
        assert_eq!(battery(0), None);
        assert_eq!(battery(101), None);
    }
}
