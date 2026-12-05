//! GameSir Cyclone Pro: its 2.4 GHz dongle (3537:1015) only says "Full" over XInput, while the pad,
//! paired over Bluetooth LE, answers on its info service 8650: notifications of 865F on, write
//! `01 01`, and a 19-byte packet (sometimes after a C9) ends with the level, FF while charging.
//!
//! As the original C++ BatteryHub reads it (GPL-3.0, src/drivers/gamesir_ble.cpp). Not tried on
//! hardware here.
use std::time::Duration;

use windows::Win32::Devices::Properties::DEVPKEY_Device_FriendlyName;

use super::bt_link::{Reading, cached, status};
use super::moto_buds;
use super::sdi::DevSet;
use crate::device::{DeviceKind, PollContext};
use crate::util::Deadline;

pub const DONGLE: (u16, u16) = (0x3537, 0x1015);
const CHARACTERISTIC: u128 = 0x0000865F_0000_1000_8000_00805F9B34FB;
/// (service, write, notify)
const SERVICES: [(u128, u128, u128); 1] = [(0x00008650_0000_1000_8000_00805F9B34FB, CHARACTERISTIC, CHARACTERISTIC)];

fn parse(packet: &[u8]) -> Option<Reading> {
    let packet = match packet {
        [0xC9, rest @ ..] if rest.len() == 19 => rest,
        _ => packet,
    };
    match (packet.len(), *packet.last()?) {
        (19, 0xFF) => Some(Reading::level(-1, true)),
        (19, level @ 0..=100) => Some(Reading::level(i32::from(level), false)),
        _ => None,
    }
}

fn ask(address: u64) -> Option<Reading> {
    let link = moto_buds::open(address, &SERVICES)?;
    let answer = || -> Option<Reading> {
        if !moto_buds::write(&link, &[0x01, 0x01]) {
            return None;
        }
        let end = Deadline::in_ms(3000);
        while !end.passed() {
            if let Some(r) = link.frames.lock().ok()?.iter().find_map(|f| parse(f)) {
                return Some(r);
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        None
    };
    let got = answer();
    moto_buds::unsubscribe(&link);
    got
}

/// The paired pad: (address, container).
fn paired() -> Option<(u64, String)> {
    let set = DevSet::present(Some("BTHLE"))?;
    set.nodes().into_iter().find_map(|n| {
        let hex = n.instance_id.strip_prefix("BTHLE\\DEV_")?.get(..12)?;
        let address = u64::from_str_radix(hex, 16).ok()?;
        let name = n.string(&DEVPKEY_Device_FriendlyName)?;
        name.to_lowercase().starts_with("gamesir-cyclone").then(|| (address, n.container().unwrap_or_else(|| n.instance_id.clone())))
    })
}

pub fn poll(ctx: &mut PollContext) {
    let Some((address, container)) = paired() else { return };
    let dongle = ctx.colls.iter().any(|c| (c.vid, c.pid) == DONGLE);
    if dongle {
        ctx.claim(DONGLE.0, DONGLE.1); // its XInput "Full" is never real
    }
    // The first calls after the link comes up often fail: one retry.
    let read = move || {
        ask(address).or_else(|| {
            std::thread::sleep(Duration::from_millis(1500));
            ask(address)
        })
    };
    let Some(r) = cached(&format!("{address:012X}"), 120, 360, true, read) else { return };
    let mut s = status(&container, "GameSir Cyclone Pro".into(), DeviceKind::Gamepad, r);
    s.vid = DONGLE.0;
    if dongle {
        s.via = "2.4 GHz receiver".into();
    }
    ctx.out.push(s);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_packet() {
        let mut p = [0u8; 20];
        p[0] = 0xC9;
        p[19] = 74;
        assert_eq!(parse(&p).map(|r| (r.percent, r.charging)), Some((74, false)));
        assert_eq!(parse(&p[1..]).map(|r| r.percent), Some(74));
        p[19] = 0xFF;
        assert_eq!(parse(&p).map(|r| (r.percent, r.charging)), Some((-1, true)));
        p[19] = 101;
        assert!(parse(&p).is_none());
        assert!(parse(&p[..10]).is_none());
        assert!(parse(&[]).is_none());
    }
}
