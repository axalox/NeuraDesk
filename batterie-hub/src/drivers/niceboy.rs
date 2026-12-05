//! Mice on the Telink "Wireless Receiver" 248A:FA02: the Niceboy MW400, and the Empire Gaming RF908,
//! sold on the same receiver.
//!
//! Protocol as documented by TaskbarVitals (GPL-3.0, github.com/symNistaken/TaskbarVitals,
//! src/drivers/niceboy.cpp: from Niceboy's MW400 configuration app, WillGetBatteryThread /
//! RefreshBatteryStatus, and replies read from an MW400); implemented here from those facts.
//! Interface 0, vendor collection 0001:0000 with report 05 (33 bytes in and out):
//!
//!   request  05 24 FA 48 00 ...
//!   reply    05 .. FA 48 LO HI CC     raw = LO | HI << 8, mV = raw * 990 / 240, CC = charging;
//!                                     LO, HI and CC all 0 = mouse asleep or off
//!   level    the app's table in 10 % steps: 4200 mV 100 %, 4100 90, 4000 80, 3900 70, 3800 60,
//!            3700 50, 3500 40, 3400 30, 3200 20, below 10 %
//!
//! The 248A vendor id is shared by other Telink receivers, so only this product id is matched. Only
//! this read is sent.
//!
//! Genesis Zircon mice (331A) take the same request on the same kind of collection: in a USBPcap
//! capture of a Zircon 660 (#425) the reply `05 28 FA 48 08 04 00` is 4257 mV, 100 %, which is what
//! Genesis' app showed. 502E (660 Pro) and 503C (500 G2) report the same collection, on another
//! interface for the latter; they are unconfirmed and listed only once they answer.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};

/// (vid, pid, interface or -1 for any, key, name)
const DEVICES: [(u16, u16, i32, &str, &str); 4] = [
    (0x248A, 0xFA02, 0, "niceboy:fa02", "Wireless mouse (Niceboy MW400 receiver)"),
    (0x331A, 0x502D, -1, "zircon:502d", "Genesis Zircon 660"),
    (0x331A, 0x502E, -1, "zircon:502e", "Genesis Zircon 660 Pro"),
    (0x331A, 0x503C, -1, "zircon:503c", "Genesis Zircon 500 G2"),
];
const REPORT: u8 = 0x05;
const REPLY_MS: u64 = 500;
const REQUEST: [u8; 4] = [REPORT, 0x24, 0xFA, 0x48];

#[derive(Debug, PartialEq, Eq)]
pub enum Reading {
    Asleep,
    Level { percent: i32, mv: i32, charging: bool },
}

pub fn percent(mv: i32) -> i32 {
    const MV: [i32; 9] = [4200, 4100, 4000, 3900, 3800, 3700, 3500, 3400, 3200];
    const PCT: [i32; 9] = [100, 90, 80, 70, 60, 50, 40, 30, 20];
    MV.iter().zip(PCT).find(|(m, _)| mv >= **m).map(|(_, p)| p).unwrap_or(10)
}

pub fn decode(r: &[u8]) -> Option<Reading> {
    if r.len() < 7 || r[0] != REPORT || r[2] != 0xFA || r[3] != 0x48 {
        return None;
    }
    if r[4] | r[5] | r[6] == 0 {
        return Some(Reading::Asleep);
    }
    let mv = (r[4] as i32 | (r[5] as i32) << 8) * 990 / 240;
    Some(Reading::Level { percent: percent(mv), mv, charging: r[6] != 0 })
}

fn read(c: &HidColl) -> Option<Reading> {
    HidDev::open(c)?.ask(&REQUEST, REPLY_MS, decode)
}

pub fn poll(ctx: &mut PollContext) {
    for (vid, pid, iface, key, name) in DEVICES {
        ctx.poll_receivers(
            vid,
            pid,
            key,
            |c| (iface < 0 || c.iface == iface) && c.page() == 0x0001 && c.usage() == 0x0000 && c.in_len() == 33 && c.out_len() == 33,
            |c| {
                let reading = read(c)?;
                let base = DeviceStatus { name: name.into(), kind: DeviceKind::Mouse, via: "2.4 GHz receiver".into(), hw: Some((vid, pid)), grace_sec: 1800, ..Default::default() };
                Some(match reading {
                    Reading::Asleep => DeviceStatus { asleep: true, ..base },
                    Reading::Level { percent, mv, charging } => DeviceStatus { percent, millivolts: mv, charging, ..base },
                })
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies() {
        // The documented example: raw 1002 = 4133 mV = 90 %, not charging.
        assert_eq!(decode(&[0x05, 0x49, 0xFA, 0x48, 0xEA, 0x03, 0x00]), Some(Reading::Level { percent: 90, mv: 4133, charging: false }));
        assert_eq!(decode(&[0x05, 0x49, 0xFA, 0x48, 0, 0, 0]), Some(Reading::Asleep));
        assert_eq!(decode(&[0x05, 0x49, 0xFA, 0x47, 0xEA, 0x03, 0x00]), None);
        assert_eq!(percent(3000), 10);
        assert_eq!(percent(4300), 100);
        // The Zircon 660 of #425, shown as 100 % by its app.
        assert_eq!(decode(&[0x05, 0x28, 0xFA, 0x48, 0x08, 0x04, 0x00]), Some(Reading::Level { percent: 100, mv: 4257, charging: false }));
    }
}
