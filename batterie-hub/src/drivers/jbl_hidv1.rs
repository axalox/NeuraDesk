//! JBL Quantum 350, 360, 610 and 810 Wireless dongles ("HIDV1"). As the original C++ BatteryHub reads
//! them (GPL-3.0, src/drivers/jbl.cpp, from JBL QuantumENGINE, jbl-quantum-linux and QuantumEngine;
//! the 810's level matched QuantumENGINE on a real dongle). Two feature reports are only read:
//!
//!   68  one byte: 01 = headset connected
//!   49  one byte: level %
//!
//! A reply counts only when it starts with the asked report id (the firmware answers an unknown id
//! with the previous one). Not confirmed on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::hex4;

const VID: u16 = 0x0ECB;
const LINK: u8 = 0x68;
const BATTERY: u8 = 0x49;
/// (pid, interface, usage page or 0 for any, name)
const MODELS: [(u16, i32, u16, &str); 4] = [
    (0x206B, 3, 0x0001, "JBL Quantum 350 Wireless"),
    (0x205C, 5, 0, "JBL Quantum 610 Wireless"),
    (0x2115, 5, 0x0001, "JBL Quantum 360 Wireless"),
    (0x2069, 5, 0, "JBL Quantum 810 Wireless"),
];

/// The payload byte of the reply to feature report `id`.
pub fn byte(r: &[u8], id: u8) -> Option<u8> {
    (r.len() >= 2 && r[0] == id).then(|| r[1])
}

fn read(c: &HidColl) -> Option<i32> {
    let d = HidDev::open_read_only(c)?;
    let ask = |id: u8| d.get_feature(id).and_then(|r| byte(&r, id));
    if ask(LINK)? != 1 {
        return None;
    }
    ask(BATTERY).filter(|&l| l <= 100).map(i32::from)
}

pub fn poll(ctx: &mut PollContext) {
    for (pid, iface, page, name) in MODELS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.iface == iface && c.feat_len() >= 2 && (page == 0 || (c.page() == page && c.usage() == 0)));
        let Some(percent) = colls.iter().find_map(read) else { continue };
        let s = DeviceStatus {
            key: format!("jbl:{}", hex4(pid)),
            name: name.into(),
            kind: DeviceKind::Headset,
            via: "2.4 GHz receiver".into(),
            hw: Some((VID, pid)),
            grace_sec: 180,
            percent,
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
        assert_eq!(byte(&[0x49, 75, 0], BATTERY), Some(75));
        assert_eq!(byte(&[0x68, 1], BATTERY), None); // the previous report's answer
        assert_eq!(byte(&[0x49], BATTERY), None);
    }
}
