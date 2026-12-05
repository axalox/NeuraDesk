//! Alienware AW610M mouse on its 2.4 GHz receiver (0461:4EC0) or USB cable (0461:4E9D), FF00:0001
//! with 65-byte unnumbered reports. Protocol measured on the mouse by zhanghaotian98 (issue #1069),
//! checked there against Alienware Command Center; implemented here from those facts:
//!
//!   request  00 C0 0A 00 ...
//!   reply    00 C0 0A 04 00 01 46 CH 00 .. .. LL     CH 1 = charging, LL [11] = level
//!            00 C0 0A 03 ..                          no fresh reading yet: asked again
//!
//! Only this read is sent. Not tried on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};

const VID: u16 = 0x0461;
/// (pid, connection); the cable first, so it wins when both are present.
const PIDS: [(u16, &str); 2] = [(0x4E9D, "USB cable"), (0x4EC0, "2.4 GHz receiver")];
const LEN: usize = 65;

/// `(level, charging)` from a valid reply, with or without the zero report id that
/// `HidDev::read` drops.
fn parse(r: &[u8]) -> Option<(i32, bool)> {
    let f = r.strip_prefix(&[0]).unwrap_or(r);
    (f.len() >= 11 && f[..3] == [0xC0, 0x0A, 0x04] && f[6] <= 1 && (1..=100).contains(&f[10])).then(|| (i32::from(f[10]), f[6] == 1))
}

fn read(c: &HidColl) -> Option<(i32, bool)> {
    let d = HidDev::open(c)?;
    let mut request = [0u8; LEN];
    request[1..3].copy_from_slice(&[0xC0, 0x0A]);
    (0..3).find_map(|_| d.ask(&request, 300, parse))
}

pub fn poll(ctx: &mut PollContext) {
    for (pid, via) in PIDS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0xFF00 && c.usage() == 0x0001 && usize::from(c.in_len()) == LEN && usize::from(c.out_len()) == LEN);
        let Some((percent, charging)) = colls.iter().find_map(read) else { continue };
        let s = DeviceStatus {
            key: "alienware:aw610m".into(),
            name: "Alienware AW610M".into(),
            kind: DeviceKind::Mouse,
            via: via.into(),
            hw: Some((VID, pid)),
            grace_sec: 300,
            percent,
            charging,
            ..Default::default()
        };
        ctx.add(s, VID, pid);
        break;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_replies() {
        // The owner's capture: 66 %, charging cable state byte 7.
        assert_eq!(parse(&[0, 0xC0, 0x0A, 0x04, 0, 1, 0x46, 0, 0, 0xF1, 2, 0x42]), Some((66, false)));
        assert_eq!(parse(&[0, 0xC0, 0x0A, 0x04, 0, 1, 0x46, 1, 0, 0xE2, 2, 0x43]), Some((67, true)));
        assert_eq!(parse(&[0, 0xC0, 0x0A, 0x03, 0, 1, 0xFA, 0x03, 0, 0, 0, 0]), None);
        // As the driver receives it, without the report id.
        assert_eq!(parse(&[0xC0, 0x0A, 0x04, 0, 1, 0x46, 0, 0, 0xF1, 2, 0x42]), Some((66, false)));
    }
}
