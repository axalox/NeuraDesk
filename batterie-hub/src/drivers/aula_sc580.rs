//! AULA SC580 mouse on its 2.4 GHz receiver (089D:062F) or USB cable (088D:062E).
//!
//! Protocol as documented by github.com/noonomyen/aula-sc580-cli (PROTOCOL.md, verified there on
//! the mouse); implemented here from those facts. Vendor collection FF02, 32-byte reports without
//! a report id:
//!
//!   request  30 00 01 00 ... CC                CC (byte 31) = sum of bytes 4..30
//!   reply    30 SS 01 LL model(4) .. .. .. .. CH PP ON    SS 0 = ok (2 = asleep), CH 0 on battery,
//!                                              1 charging, 2 full, PP level %, ON linked
//!
//! Only this read is sent. A sleeping mouse gives no reading; the last level stays. Not tried on
//! hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;
use crate::util::{hex4, sleep_ms};

const IDS: [(u16, u16, &str); 2] = [(0x088D, 0x062E, "USB cable"), (0x089D, 0x062F, "2.4 GHz receiver")];
const KEY: &str = "aula:sc580";

/// (level, state, model is the SC580's).
fn parse(r: &[u8]) -> Option<(i32, u8, bool)> {
    if r.len() < 32 || r[0] != 0x30 || r[1] != 0 || r[3] < 0x0B {
        return None;
    }
    let sum = r[4..31].iter().fold(0u8, |a, &b| a.wrapping_add(b));
    (sum == r[31] && r[12] <= 2 && r[13] <= 100 && r[14] != 0).then(|| (i32::from(r[13]), r[12], &r[4..8] == b"M137"))
}

pub fn poll(ctx: &mut PollContext) {
    for (vid, pid, via) in IDS {
        if ctx.is_claimed(vid, pid) {
            continue;
        }
        if ctx.out.iter().any(|o| o.key == KEY) {
            ctx.claim(vid, pid);
            continue;
        }
        let colls = ctx.find(vid, pid, |c| c.page() == 0xFF02 && c.in_len() == 33 && c.out_len() == 33);
        let found = colls.iter().find_map(|c| {
            let d = HidDev::open(c)?;
            (0..2).find_map(|n| {
                if n > 0 {
                    sleep_ms(300);
                }
                d.ask(&[0x00, 0x30, 0x00, 0x01], 500, parse)
            })
        });
        let Some((percent, state, sc580)) = found else { continue };
        // Other mice of the same platform share the ids.
        let name = if sc580 { "AULA SC580".into() } else { format!("Wireless mouse {}", hex4(pid)) };
        let s = DeviceStatus {
            key: KEY.into(),
            name,
            kind: DeviceKind::Mouse,
            via: via.into(),
            hw: Some((vid, pid)),
            grace_sec: 3600,
            percent,
            charging: state == 1,
            full: state == 2,
            ..Default::default()
        };
        ctx.add(s, vid, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_documented_trace() {
        let mut r = [0u8; 32];
        r[..15].copy_from_slice(&[0x30, 0, 1, 0x0B, 0x4D, 0x31, 0x33, 0x37, 0x01, 0x16, 0x11, 0xAA, 0x00, 0x48, 0x01]);
        r[31] = r[4..31].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        assert_eq!(parse(&r), Some((72, 0, true)));
        r[1] = 2; // asleep
        assert_eq!(parse(&r), None);
        r[1] = 0;
        r[13] = 50; // checksum no longer matches
        assert_eq!(parse(&r), None);
    }
}
