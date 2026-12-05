//! VGN devices of VGN HUB's "king", "yongjiaxin" and "ldms" families on their 2.4 GHz receivers.
//! (The "da" family speaks CompX report 8: compx.rs; "kc2": vgn_kc2.rs; "beiying": vgn_beiying.rs.)
//!
//! As the original C++ BatteryHub 1.1.1 reads them (GPL-3.0, src/drivers/vgn_protocol.cpp and
//! vgn_table.inc, exported from VGN's VHUB client); one read per family, reply offsets without the
//! report id:
//!
//!   king        report 20, FF10:0010   11 00 01 01 00 01 00 08  ->  [7] = 08, [15] bit 1 clear = on
//!                                      the cable, [16] level
//!   yongjiaxin  report 0,  FF01:0010   55 30 ...                ->  55 30 .. .. .. .. .. .. LL CA
//!   ldms        report A0, FFA0:0002   02 25 ...                ->  02 25 LL
//!
//! Not confirmed on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;
use crate::util::hex4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Family {
    King,
    Yongjiaxin,
    LdMs,
}

/// (vid, pid, name, family)
const MODELS: [(u16, u16, &str, Family); 9] = [
    (0x372E, 0x10AD, "VGN Dragonfly King", Family::King),
    (0x9981, 0x7002, "VGN Dragonfly King", Family::King),
    (0x391D, 0x1A01, "VGN Dragonfly 3 SE", Family::Yongjiaxin),
    (0x391D, 0x1A03, "VGN Dragonfly 3 Pro", Family::Yongjiaxin),
    (0x391D, 0x1A09, "VGN wireless mouse", Family::Yongjiaxin),
    (0x391D, 0x1A0A, "VGN wireless mouse", Family::Yongjiaxin),
    (0x391D, 0x1A18, "VGN Dragonfly F1 V2 Extreme", Family::LdMs),
    (0x391D, 0x1A29, "VGN Falcon 3 Extreme+", Family::LdMs),
    (0x391D, 0x1A2A, "VGN Falcon 3 Extreme", Family::LdMs),
];
/// Two more yongjiaxin receivers of the same table.
const MORE: [(u16, u16, &str, Family); 2] =
    [(0x391D, 0x1A14, "VGN wireless mouse", Family::Yongjiaxin), (0x391D, 0x1A16, "VGN wireless mouse", Family::Yongjiaxin)];

impl Family {
    fn collection(self) -> (u16, u16) {
        match self {
            Family::King => (0xFF10, 0x0010),
            Family::Yongjiaxin => (0xFF01, 0x0010),
            Family::LdMs => (0xFFA0, 0x0002),
        }
    }
}

/// The output report, report id first.
pub fn request(family: Family) -> Vec<u8> {
    let (report, body, len): (u8, &[u8], usize) = match family {
        Family::King => (0x20, &[0x11, 0x00, 0x01, 0x01, 0x00, 0x01, 0x00, 0x08], 8),
        Family::Yongjiaxin => (0x00, &[0x55, 0x30], 64),
        Family::LdMs => (0xA0, &[0x02, 0x25], 32),
    };
    let mut r = vec![0u8; len + 1];
    r[0] = report;
    r[1..1 + body.len()].copy_from_slice(body);
    r
}

/// `(level, on the cable)` from a reply as read (a report id 0 is stripped, others stay).
pub fn parse(r: &[u8], family: Family) -> Option<(i32, bool)> {
    let body = match family {
        Family::King => r.strip_prefix(&[0x20]).unwrap_or(r),
        Family::Yongjiaxin => r,
        Family::LdMs => r.strip_prefix(&[0xA0]).unwrap_or(r),
    };
    let (level, cable) = match family {
        Family::King => {
            let d = body.get(7..17)?;
            (d[0] == 0x08).then(|| (d[9], d[8] & 0x02 == 0))?
        }
        // The request read back has no level at [8] either, but is 0 there: refused below.
        Family::Yongjiaxin => (body.len() >= 10 && body[..2] == [0x55, 0x30] && body[2..].iter().any(|&b| b != 0)).then(|| (body[8], body[9] == 1))?,
        Family::LdMs => (body.len() >= 3 && body[..2] == [0x02, 0x25] && body[2..].iter().any(|&b| b != 0)).then(|| (body[2], false))?,
    };
    (level <= 100).then_some((i32::from(level), cable))
}

pub fn poll(ctx: &mut PollContext) {
    for (vid, pid, name, family) in MODELS.into_iter().chain(MORE) {
        if ctx.is_claimed(vid, pid) {
            continue;
        }
        let (page, usage) = family.collection();
        let colls = ctx.find(vid, pid, |c| c.page() == page && c.usage() == usage && c.out_len() >= 8 && c.in_len() >= 8);
        let found = colls.iter().find_map(|c| {
            let d = HidDev::open(c)?;
            let ask = || d.ask(&request(family), 1000, |r| parse(r, family));
            ask().or_else(ask)
        });
        let Some((percent, cable)) = found else { continue };
        let s = DeviceStatus {
            key: format!("vgn-hub:{}:{}", hex4(vid), hex4(pid)),
            name: name.into(),
            kind: DeviceKind::Mouse,
            via: "2.4 GHz receiver".into(),
            hw: Some((vid, pid)),
            grace_sec: 1800,
            percent,
            charging: cable,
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
        assert_eq!(request(Family::King)[..9], [0x20, 0x11, 0, 0x01, 0x01, 0, 0x01, 0, 0x08]);
        let mut king = vec![0x20u8; 1];
        king.extend([0; 7]);
        king.extend([0x08, 0, 0, 0, 0, 0, 0, 0, 0x02, 66]);
        assert_eq!(parse(&king, Family::King), Some((66, false)));
        let mut y = [0u8; 64];
        y[..2].copy_from_slice(&[0x55, 0x30]);
        y[8..10].copy_from_slice(&[81, 1]);
        assert_eq!(parse(&y, Family::Yongjiaxin), Some((81, true)));
        assert_eq!(parse(&request(Family::Yongjiaxin)[1..], Family::Yongjiaxin), None);
        assert_eq!(parse(&[0xA0, 0x02, 0x25, 40], Family::LdMs), Some((40, false)));
        assert_eq!(parse(&[0xA0, 0x02, 0x26, 40], Family::LdMs), None);
    }
}
