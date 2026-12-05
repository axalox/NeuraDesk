//! VGN keyboards of VGN HUB's "beiying" family on their 2.4 GHz receivers: V98 Pro V3 (258A:024F,
//! 258A:027F), V87 V2 (258A:027B), N75 V2 (391D:2A01) and V108 (391D:2A02).
//!
//! As the original C++ BatteryHub 1.1.1 reads them (GPL-3.0, src/drivers/vgn_client.cpp,
//! vgn_protocol.cpp and vgn_table.inc, exported from VGN's own VHUB client); implemented here from
//! those facts. Vendor collection FF02:0002, report 19 (0x13), 19 bytes:
//!
//!   request  13 | 4A 01 00 ... SS        SS = (13 + sum of the 18 bytes before it) & FF
//!   reply    13 | 4A .. .. .. LL         LL = level %
//!
//! A battery read only; no charging flag. Not confirmed on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{self, HidDev};
use crate::util::hex4;

const REPORT: u8 = 0x13;
const CMD: u8 = 0x4A;
const REPLY_MS: u64 = 1000;
const MODELS: [(u16, u16, &str); 5] = [
    (0x258A, 0x024F, "VGN V98 Pro V3"),
    (0x258A, 0x027F, "VGN V98 Pro V3"),
    (0x258A, 0x027B, "VGN V87 V2"),
    (0x391D, 0x2A01, "VGN N75 V2"),
    (0x391D, 0x2A02, "VGN V108"),
];

/// The output report, report id first.
pub fn request() -> [u8; 20] {
    let mut r = [0u8; 20];
    r[..3].copy_from_slice(&[REPORT, CMD, 0x01]);
    r[19] = r[..19].iter().fold(0u8, |a, &b| a.wrapping_add(b));
    r
}

/// The level in a reply (report id included).
pub fn parse(r: &[u8]) -> Option<i32> {
    // Our own request read back carries 0 at the level's place and 01 after the command.
    (r.len() >= 6 && r[..2] == [REPORT, CMD] && r != &request()[..] && r[5] <= 100).then(|| i32::from(r[5]))
}

pub fn poll(ctx: &mut PollContext) {
    for (vid, pid, name) in MODELS {
        if ctx.is_claimed(vid, pid) {
            continue;
        }
        let colls = ctx.find(vid, pid, |c| c.page() == 0xFF02 && c.usage() == 0x0002 && c.out_len() >= 20 && c.in_len() >= 6);
        let Some((c, percent)) = colls.iter().find_map(|c| {
            let d = HidDev::open(c)?;
            d.ask(&request(), REPLY_MS, parse).or_else(|| d.ask(&request(), REPLY_MS, parse)).map(|p| (c, p))
        }) else {
            continue;
        };
        let product = hid::product_string(c);
        let product = product.trim().trim_end_matches(" Dongle").trim_end_matches(" 2.4G").trim();
        let s = DeviceStatus {
            key: format!("vgn-beiying:{}:{}", hex4(vid), hex4(pid)),
            name: if product.is_empty() { name.into() } else { product.to_string() },
            kind: DeviceKind::Keyboard,
            via: "2.4 GHz receiver".into(),
            hw: Some((vid, pid)),
            grace_sec: 1800,
            percent,
            ..Default::default()
        };
        ctx.add(s, vid, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        let r = request();
        assert_eq!(r[..3], [0x13, 0x4A, 0x01]);
        assert_eq!(r[19], 0x13 + 0x4A + 0x01);
        let mut reply = [0u8; 20];
        reply[..2].copy_from_slice(&[0x13, 0x4A]);
        reply[5] = 76;
        assert_eq!(parse(&reply), Some(76));
        reply[5] = 101;
        assert_eq!(parse(&reply), None);
        assert_eq!(parse(&r), None); // the request read back
        assert_eq!(parse(&[0x13, 0x4B, 0, 0, 0, 50]), None);
    }
}
