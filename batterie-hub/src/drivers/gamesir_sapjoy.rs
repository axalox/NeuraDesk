//! GameSir Super Nova / NovaPro (T4NPro) and Tarantula Pro: the "device info" read on their vendor
//! collection (FFA0, 32-byte output report 07, 64-byte input report 06). In XInput they only look
//! like a wired pad.
//!
//! As the original C++ BatteryHub reads them (GPL-3.0, src/drivers/gamesir_sapjoy.cpp, from GameSir's
//! own client; confirmed on a NovaPro there):
//!
//!   request  07 03 0A 01
//!   reply    06 LL 0A 01 .. [13] level %, FF = charging (no level then)
//!
//! 3537:103E / 1050 are receivers, 100E the NovaPro's cable. Only this read is sent. Not tried on
//! hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{self, HidDev};

const VID: u16 = 0x3537;
/// (product, how it is connected); the cable first.
const PRODUCTS: [(u16, &str); 3] = [(0x100E, "USB cable"), (0x103E, "2.4 GHz receiver"), (0x1050, "2.4 GHz receiver")];
const REQUEST: [u8; 4] = [0x07, 0x03, 0x0A, 0x01];

pub fn supports(vid: u16, pid: u16) -> bool {
    vid == VID && PRODUCTS.iter().any(|p| p.0 == pid)
}

/// (level or -1, charging) from a device-info reply.
fn battery(r: &[u8]) -> Option<(i32, bool)> {
    if r.len() < 15 || r[0] != 0x06 || r[2..4] != REQUEST[2..] {
        return None;
    }
    match r[13] {
        0xFF => Some((-1, true)),
        level => Some((i32::from(level.min(100)), false)),
    }
}

pub fn poll(ctx: &mut PollContext) {
    for (pid, via) in PRODUCTS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0xFFA0 && c.out_len() == 32 && c.in_len() == 64 && c.feat_len() == 0);
        let Some((c, (percent, charging))) = colls.iter().find_map(|c| HidDev::open(c)?.ask(&REQUEST, 900, battery).map(|b| (c, b))) else { continue };
        let product = hid::product_string(c);
        let status = DeviceStatus {
            key: format!("gamesir:{pid:04X}"),
            name: if product.trim().is_empty() { "GameSir controller".into() } else { product.trim().to_string() },
            kind: DeviceKind::Gamepad,
            via: via.into(),
            percent,
            charging,
            hw: Some((VID, pid)),
            grace_sec: 600,
            ..Default::default()
        };
        ctx.add(status, VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies() {
        let mut r = [0u8; 64];
        r[..4].copy_from_slice(&[0x06, 0x0E, 0x0A, 0x01]);
        r[13] = 0x60; // 96 %, as GameSir's own app showed
        assert_eq!(battery(&r), Some((96, false)));
        r[13] = 0xFF;
        assert_eq!(battery(&r), Some((-1, true)));
        r[13] = 200;
        assert_eq!(battery(&r), Some((100, false)));
        r[2] = 0x0B;
        assert_eq!(battery(&r), None);
        assert_eq!(battery(&r[..14]), None);
    }
}
