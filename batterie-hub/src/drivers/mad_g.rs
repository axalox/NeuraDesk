//! MADLIONS MAD G mouse (VID 373B: wired 100D, 2.4 GHz 1K dongles 100F / 1010)
//! on Holtek's FF10:0001 vendor interface, as documented in `mad_g.md`:
//!
//!   feature  00 82 00 00 00 00 00 00 00   (GetConfigData)
//!   input    82 .. .. .. .. .. .. .. BB LL   BB = bits 0..6 level (0..=100), bit 7 charging; LL = linkStatus (1 = linked)
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::Deadline;

const VID: u16 = 0x373B;

struct Model {
    pid: u16,
    name: &'static str,
    cable: bool,
}

/// Wired model first so a plugged-in mouse takes precedence over its dongle.
const MODELS: [Model; 3] = [
    Model { pid: 0x100D, name: "MADLIONS MAD G", cable: true },
    Model { pid: 0x100F, name: "MADLIONS MAD G", cable: false },
    Model { pid: 0x1010, name: "MADLIONS MAD G", cable: false },
];

/// Parses a `0x82` (`GetConfigData`) input report (report ID stripped).
/// Returns `Some(Some((percent, charging)))` when linked, `Some(None)` when disconnected/asleep,
/// or `None` for unrelated/invalid reports.
pub fn parse(r: &[u8]) -> Option<Option<(i32, bool)>> {
    if r.len() < 10 || r[0] != 0x82 {
        return None;
    }
    if r[9] == 0 {
        return Some(None);
    }
    let level = i32::from(r[8] & 0x7F);
    if level > 100 {
        return None;
    }
    Some(Some((level, (r[8] & 0x80) != 0)))
}

fn read(c: &HidColl) -> Option<Option<(i32, bool)>> {
    let d = HidDev::open(c)?;
    d.flush();
    if !d.set_feature(&[0x00, 0x82]) {
        return None;
    }
    let end = Deadline::in_ms(700);
    while !end.passed() {
        if let Some(v) = parse(&d.read(end.left_ms())?) {
            return Some(v);
        }
    }
    None
}

pub fn poll(ctx: &mut PollContext) {
    let key = "mad_g";
    for m in MODELS {
        if ctx.is_claimed(VID, m.pid) {
            continue;
        }
        let colls = ctx.find(VID, m.pid, |c| c.page() == 0xFF10 && c.usage() == 0x0001 && c.feat_len() >= 9 && c.in_len() >= 11);
        let Some(found) = colls.iter().find_map(read) else { continue };
        ctx.claim(VID, m.pid);
        let Some((percent, charging)) = found else { continue };
        if ctx.out.iter().any(|o| o.key == key) {
            continue;
        }
        ctx.push(DeviceStatus {
            key: key.into(),
            name: m.name.into(),
            kind: DeviceKind::Mouse,
            via: if m.cable { "USB cable" } else { "2.4 GHz receiver" }.into(),
            vid: VID,
            hw: Some((VID, m.pid)),
            grace_sec: 1800,
            percent,
            charging,
            ..Default::default()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_config_data() {
        // Captured responses from mad_g.md: 0x24 = 36% not charging, 0xA6 = 38% charging.
        assert_eq!(parse(&[0x82, 0x01, 0x01, 0x00, 0xFF, 0x03, 0x00, 0x00, 0x24, 0x01]), Some(Some((36, false))));
        assert_eq!(parse(&[0x82, 0x01, 0x01, 0x00, 0xFF, 0x03, 0x00, 0x00, 0xA6, 0x01]), Some(Some((38, true))));
        assert_eq!(parse(&[0x82, 0, 0, 0, 0, 0, 0, 0, 0, 1]), Some(Some((0, false))));
        assert_eq!(parse(&[0x82, 0, 0, 0, 0, 0, 0, 0, 0x80 | 100, 1]), Some(Some((100, true))));
        assert_eq!(parse(&[0x82, 0, 0, 0, 0, 0, 0, 0, 0x80 | 50, 0]), Some(None));
        assert_eq!(parse(&[0x82, 0, 0, 0, 0, 0, 0, 0, 101, 1]), None);
        assert_eq!(parse(&[0x82, 0, 0, 0, 0, 0, 0, 0, 0x80 | 101, 1]), None);
        assert_eq!(parse(&[0xFA, 0x11, 0x01, 0, 0, 0, 0, 0, 50, 1]), None);
        assert_eq!(parse(&[0x82, 0, 0, 0, 0, 0, 0, 0, 50]), None);
    }
}
