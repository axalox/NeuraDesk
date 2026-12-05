//! Cooler Master MM712 (cable 2516:0169) and MM731 (cable 0167), both on the "Cooler Master Mice
//! Dongle" 01B7. As the original C++ BatteryHub reads them (GPL-3.0, src/drivers/coolermaster.cpp);
//! vendor interface 3, usage page FF0A, unnumbered reports:
//!
//!   request  46 81 00 ...
//!   reply    47 81 MM .. .. .. .. .. .. .. [10] level % [11] charging [12] link (0 cable, 1 dongle)
//!
//! A sleeping mouse does not answer. Only this read is sent. Not confirmed on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;
use crate::util::hex4;

const VID: u16 = 0x2516;
/// Cables first: a mouse on its cable and the dongle is listed once.
const PIDS: [u16; 3] = [0x0167, 0x0169, DONGLE];
const DONGLE: u16 = 0x01B7;

#[derive(Debug, PartialEq)]
pub struct Status {
    pub model: u8,
    pub percent: Option<i32>,
    pub charging: bool,
    pub cable: bool,
}

pub fn parse(r: &[u8]) -> Option<Status> {
    if r.len() < 13 || r[..2] != [0x47, 0x81] {
        return None;
    }
    Some(Status { model: r[2], percent: (1..=100).contains(&r[10]).then_some(i32::from(r[10])), charging: r[11] != 0, cable: r[12] == 0 })
}

fn name(pid: u16, model: u8) -> &'static str {
    match (pid, model) {
        (0x0169, _) | (DONGLE, 0x50) => "Cooler Master MM712",
        (0x0167, _) | (DONGLE, 0x70) => "Cooler Master MM731",
        _ => "Cooler Master wireless mouse",
    }
}

pub fn poll(ctx: &mut PollContext) {
    for pid in PIDS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.iface == 3 && c.page() == 0xFF0A);
        let Some(status) = colls.iter().find_map(|c| HidDev::open(c)?.ask(&[0x00, 0x46, 0x81, 0x00], 500, parse)) else { continue };
        let name = name(pid, status.model);
        if ctx.out.iter().any(|o| o.name == name) {
            ctx.claim(VID, pid);
            continue;
        }
        let s = DeviceStatus {
            key: format!("coolermaster:{}", hex4(pid)),
            name: name.into(),
            kind: DeviceKind::Mouse,
            via: if status.cable { "USB cable" } else { "2.4 GHz receiver" }.into(),
            hw: Some((VID, pid)),
            grace_sec: 1800,
            percent: status.percent.unwrap_or(-1),
            charging: status.charging,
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
        let mut r = [0u8; 32];
        r[..3].copy_from_slice(&[0x47, 0x81, 0x50]);
        r[10..13].copy_from_slice(&[64, 0, 1]);
        assert_eq!(parse(&r), Some(Status { model: 0x50, percent: Some(64), charging: false, cable: false }));
        r[10] = 0;
        assert_eq!(parse(&r).unwrap().percent, None);
        r[0] = 0x46; // the request
        assert_eq!(parse(&r), None);
    }
}
