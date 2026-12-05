//! Switch Pro-compatible controllers (057E:2009), also the GameSir Tarantula Pro receiver in Switch
//! mode. As the original C++ BatteryHub reads them (GPL-3.0, src/drivers/switch_pro.cpp, after
//! SDL_hidapi_switch.c): byte 2 of the full input report 30 holds the level in bits 5..7 (0..4) and
//! charging in bit 4. Only listened to: Steam or another program must switch full reports on.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{self, HidDev};
use crate::util::{Deadline, fnv1a};

const VID: u16 = 0x057E;
const PID: u16 = 0x2009;
const LISTEN_MS: u64 = 350;

/// `(percent in steps of 25, charging)` from input report 30.
pub fn parse(r: &[u8]) -> Option<(i32, bool)> {
    if r.len() < 13 || r[0] != 0x30 {
        return None;
    }
    let level = i32::from(r[2] >> 5);
    (level <= 4).then(|| (level * 25, r[2] & 0x10 != 0 && level < 4))
}

pub fn poll(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID) {
        return;
    }
    // One entry per controller: several can be connected, told apart by their device path.
    let mut found = Vec::new();
    for c in ctx.find(VID, PID, |c| c.page() == 0x01 && matches!(c.usage(), 0x04 | 0x05) && c.in_len() >= 13) {
        let Some(d) = HidDev::open_read_only(&c) else { continue };
        let end = Deadline::in_ms(LISTEN_MS);
        while !end.passed() {
            let Some(r) = d.read(end.left_ms()) else { break };
            let Some((percent, charging)) = parse(&r) else { continue };
            let product = hid::product_string(&c);
            found.push(DeviceStatus {
                key: format!("switchpro:{}", fnv1a(&c.path)),
                name: if product.is_empty() { "Nintendo Switch Pro Controller".into() } else { product },
                kind: DeviceKind::Gamepad,
                via: "2.4 GHz receiver".into(),
                vid: VID,
                hw: Some((VID, PID)),
                grace_sec: 300,
                percent,
                charging,
                ..Default::default()
            });
            break;
        }
    }
    if !found.is_empty() {
        ctx.claim(VID, PID);
        for s in found {
            ctx.push(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels() {
        let mut r = [0u8; 64];
        r[0] = 0x30;
        r[2] = 0x60;
        assert_eq!(parse(&r), Some((75, false)));
        r[2] = 0x50;
        assert_eq!(parse(&r), Some((50, true)));
        r[2] = 0x90; // full and on power
        assert_eq!(parse(&r), Some((100, false)));
        r[2] = 0xE0; // 7: not a level
        assert_eq!(parse(&r), None);
        r[0] = 0x3F;
        assert_eq!(parse(&r), None);
    }
}
