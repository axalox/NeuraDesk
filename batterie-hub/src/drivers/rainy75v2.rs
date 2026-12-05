//! WOBKEY Rainy75 V2 on its 2.4 GHz receiver (36B0:3071) or USB cable (36B0:3075).
//!
//! Protocol as read from WOBKEY's WOBHub 2.0.13 driver and checked on the receiver by an owner
//! (issue #1126, there against the keyboard's own display); implemented here from those facts.
//! Vendor collection FF60:0061 with 257-byte reports (report id 0):
//!
//!   request  BE BB 04 ED
//!   reply    BE BB LL PP ST .. ED     LL = frame length (06, 0A or 0E), PP = level %,
//!                                     ST 0 on battery, 1 full, 2 charging
//!
//! Only this read is sent. A sleeping keyboard does not answer; the last level stays.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;

const VID: u16 = 0x36B0;
/// The cable first: both connections are one keyboard.
const PIDS: [(u16, &str); 2] = [(0x3075, "USB cable"), (0x3071, "2.4 GHz receiver")];
const KEY: &str = "rainy75v2";

/// (level, state) of a battery frame, without the report id.
fn parse(r: &[u8]) -> Option<(i32, u8)> {
    let len = usize::from(*r.get(2)?);
    (r.starts_with(&[0xBE, 0xBB]) && matches!(len, 0x06 | 0x0A | 0x0E) && r.get(len - 1) == Some(&0xED) && (1..=100).contains(&r[3]) && r[4] <= 2)
        .then(|| (i32::from(r[3]), r[4]))
}

pub fn poll(ctx: &mut PollContext) {
    for (pid, via) in PIDS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        if ctx.out.iter().any(|o| o.key == KEY) {
            ctx.claim(VID, pid);
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0xFF60 && c.usage() == 0x0061 && c.in_len() == 257 && c.out_len() == 257);
        let found = colls.iter().find_map(|c| HidDev::open(c)?.ask(&[0x00, 0xBE, 0xBB, 0x04, 0xED], 2000, parse));
        let Some((percent, state)) = found else { continue };
        let s = DeviceStatus {
            key: KEY.into(),
            name: "WOBKEY Rainy75 V2".into(),
            kind: DeviceKind::Keyboard,
            via: via.into(),
            hw: Some((VID, pid)),
            grace_sec: 3600,
            percent,
            charging: state == 2,
            full: state == 1,
            ..Default::default()
        };
        ctx.add(s, VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies() {
        // The owner's: 87 %, as on the keyboard's display.
        assert_eq!(parse(&[0xBE, 0xBB, 0x06, 0x57, 0x00, 0xED, 0]), Some((87, 0)));
        assert_eq!(parse(&[0xBE, 0xBB, 0x0A, 40, 2, 0, 0, 0, 0, 0xED]), Some((40, 2)));
        assert_eq!(parse(&[0xBE, 0xBB, 0x04, 0xED]), None); // the request read back
        assert_eq!(parse(&[0xBE, 0x65, 0x05, 0x00, 0xED]), None);
        assert_eq!(parse(&[0xBE, 0xBB, 0x06, 101, 0, 0xED]), None);
        assert_eq!(parse(&[0xBE, 0xBB, 0x06, 50, 0]), None);
    }
}
