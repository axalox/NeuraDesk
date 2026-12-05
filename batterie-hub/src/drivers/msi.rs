//! MSI VERSA 300 ELITE WIRELESS (0DB0:9E22) and Clutch GM31 Lightweight Wireless (receiver 0D3C,
//! cable 0D3B). As the original C++ BatteryHub reads them (GPL-3.0, src/drivers/msi.cpp, from MSI
//! Center's module; the GM31 checked there against MSI Center). Interface 1:
//!
//!   request  00 0F 20 00 ...
//!   reply    0F 20 .. .. [14] bit 7 = charging, bits 0..6 = level %
//!
//! 0 % while not charging is a sleeping mouse. MSI Center's mode switch (41 80) is not sent. The
//! GM41 (0D4C / 0D4B) is left out: it has no query and its pushed value is only a fitted estimate.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;
use crate::util::hex4;

const VID: u16 = 0x0DB0;
/// (pid, usage page, usage, name, cable)
const MODELS: [(u16, u16, u16, &str, bool); 3] = [
    (0x9E22, 0xFF0D, 0x00B0, "MSI Versa 300 Elite Wireless", false),
    (0x0D3B, 0xFF00, 0x0001, "MSI Clutch GM31 Lightweight Wireless", true),
    (0x0D3C, 0xFF00, 0x0001, "MSI Clutch GM31 Lightweight Wireless", false),
];

/// `(level, charging)` from a status frame (report id 0 stripped).
pub fn parse(r: &[u8]) -> Option<(i32, bool)> {
    (r.len() >= 15 && r[..2] == [0x0F, 0x20] && r[14] & 0x7F <= 100).then(|| (i32::from(r[14] & 0x7F), r[14] & 0x80 != 0))
}

pub fn poll(ctx: &mut PollContext) {
    for (pid, page, usage, name, cable) in MODELS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        if ctx.out.iter().any(|o| o.name == name) {
            ctx.claim(VID, pid);
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.iface == 1 && c.page() == page && c.usage() == usage && c.out_len() >= 65 && c.in_len() >= 65);
        let Some((percent, charging)) = colls.iter().find_map(|c| HidDev::open(c)?.ask(&[0x00, 0x0F, 0x20], 1000, parse)) else { continue };
        let base = DeviceStatus {
            key: format!("msi:{}", hex4(pid)),
            name: name.into(),
            kind: DeviceKind::Mouse,
            via: if cable { "USB cable" } else { "2.4 GHz receiver" }.into(),
            hw: Some((VID, pid)),
            grace_sec: 1800,
            ..Default::default()
        };
        let s = if percent == 0 && !charging { DeviceStatus { asleep: true, ..base } } else { DeviceStatus { percent, charging, ..base } };
        ctx.add(s, VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_frame() {
        // The GM31's frame from the original's notes: 86 %, matching MSI Center.
        let r = [0x0F, 0x20, 0, 0, 0x23, 0x05, 0x7A, 0x91, 0, 0, 0, 0, 0x05, 0x80, 0x56, 0];
        assert_eq!(parse(&r), Some((86, false)));
        assert_eq!(parse(&r[..14]), None);
        assert_eq!(parse(&[0x00; 16]), None);
    }
}
