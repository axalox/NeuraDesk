//! Akko 8K mouse receivers (38EE:000C V9 Dash Pro; 38EE:000F "Akko 8K Receiver", shared by the Dash
//! V9 Ultra and the Tan 8, #637).
//!
//! Protocol from TaskbarVitals (github.com/symNistaken/TaskbarVitals, GPL-3.0,
//! src/drivers/akko.cpp, after B1Chat/BatteryWatch, MIT; checked on both receivers there), the same
//! request as battery-hub (src/main/hid/drivers/akko.js); implemented here from those facts. Vendor
//! collection FF1C:0092, 64-byte reports:
//!
//!   request  04 72 00 1A 03 00 00 55 ...      bytes 1..2 = sum of bytes 3.. (LE)
//!   reply    04 .. .. 1A .. .. .. .. LL CH    LL = level %, CH non-zero while charging
//!
//! Only this status read is sent. Not confirmed on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;
use crate::util::hex4;

const VID: u16 = 0x38EE;
const LEN: usize = 64;
const REPLY_MS: u64 = 500;
const REQUEST: [u8; 8] = [0x04, 0x72, 0x00, 0x1A, 0x03, 0x00, 0x00, 0x55];

const MICE: [(u16, &str); 2] = [(0x000C, "Akko V9 Dash Pro"), (0x000F, "Akko 8K mouse")];

/// (level, charging) from a status reply (report id included). 0 is refused: the request read back
/// has it.
pub fn parse(r: &[u8]) -> Option<(i32, bool)> {
    (r.len() >= 10 && r[0] == 0x04 && r[3] == 0x1A && (1..=100).contains(&r[8])).then(|| (r[8] as i32, r[9] != 0))
}

pub fn poll(ctx: &mut PollContext) {
    for (pid, name) in MICE {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0xFF1C && c.usage() == 0x0092 && c.in_len() as usize == LEN && c.out_len() as usize == LEN);
        let Some(d) = colls.first().and_then(HidDev::open) else { continue };
        let base = DeviceStatus {
            key: format!("akko:{}", hex4(pid).to_lowercase()),
            name: name.into(),
            kind: DeviceKind::Mouse,
            via: "2.4 GHz receiver".into(),
            hw: Some((VID, pid)),
            grace_sec: 1800,
            ..Default::default()
        };
        let s = match (0..2).find_map(|_| d.ask(&REQUEST, REPLY_MS, parse)) {
            Some((percent, charging)) => DeviceStatus { percent, charging, ..base },
            None => DeviceStatus { connected: false, ..base },
        };
        ctx.add(s, VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        let sum: u32 = REQUEST[3..].iter().map(|&b| b as u32).sum();
        assert_eq!(REQUEST[1..3], (sum as u16).to_le_bytes());
        assert_eq!(parse(&[4, 0, 0, 0x1A, 0, 0, 0, 0, 87, 0]), Some((87, false)));
        assert_eq!(parse(&[4, 0, 0, 0x1A, 0, 0, 0, 0, 40, 1]), Some((40, true)));
        assert_eq!(parse(&[4, 0x72, 0, 0x1A, 3, 0, 0, 0x55, 0, 0]), None); // the request read back
        assert_eq!(parse(&[4, 0, 0, 0x1B, 0, 0, 0, 0, 87, 0]), None);
        assert_eq!(parse(&[4, 0, 0, 0x1A, 0, 0, 0, 0, 101, 0]), None);
    }
}
