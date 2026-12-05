//! Three mice with their own twist on a battery read, as the original C++ BatteryHub reads them
//! (GPL-3.0, src/drivers/chimera.cpp, zebronics.cpp and scyrox.cpp). Not confirmed on hardware here.
//!
//! * Chimera V2 (3554:F512), FF02:0002: the CompX power read `08 04`; its status reply differs from
//!   CompX's, so only the power read is sent.
//! * Zebronics (3554:FC0A), FF02:0002: feature report 06 is only read:
//!   `06 00 02 00 NN LL .. ..`, LL = level %.
//! * Scyrox V12M (395A:0006), FF00:0002, 64 bytes: the read-only profile request `08 01 .. 09`; the
//!   frame of the active profile carries the level at byte 20.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::drivers::compx::{CMD_POWER, parse_power, request};
use crate::hid::{HidColl, HidDev};
use crate::util::Deadline;

const CHIMERA: (u16, u16) = (0x3554, 0xF512);
const ZEBRONICS: (u16, u16) = (0x3554, 0xFC0A);
const SCYROX: (u16, u16) = (0x395A, 0x0006);

/// The level in Zebronics' feature report (report id included).
pub fn zebronics_parse(r: &[u8]) -> Option<i32> {
    (r.len() >= 8 && r[..3] == [0x06, 0x00, 0x02] && r[5] <= 100).then(|| i32::from(r[5]))
}

pub fn scyrox_request() -> [u8; 64] {
    let mut r = [0u8; 64];
    r[..2].copy_from_slice(&[0x08, 0x01]);
    r[63] = 0x09;
    r
}

/// Some(level) from the active profile's frame, Some(None) at the end of the stream (or our request
/// read back), None for any other frame.
pub fn scyrox_parse(r: &[u8]) -> Option<Option<i32>> {
    if r.len() != 64 || r[..2] != [0x08, 0x01] {
        return None;
    }
    if r[3] == 0 {
        return Some(None);
    }
    if r[62] == 1 || r[4] > 3 || r[4] != r[5] || !(1..=5).contains(&r[7]) {
        return None; // another profile
    }
    Some((r[20] <= 100).then(|| i32::from(r[20])))
}

fn chimera(c: &HidColl) -> Option<(i32, bool)> {
    let d = HidDev::open(c)?;
    d.ask(&request(CMD_POWER), 500, parse_power).map(|(level, charging, _)| (level, charging))
}

fn zebronics(c: &HidColl) -> Option<(i32, bool)> {
    let d = HidDev::open_feature_only(c)?;
    d.get_feature(0x06).and_then(|r| zebronics_parse(&r)).map(|level| (level, false))
}

fn scyrox(c: &HidColl) -> Option<(i32, bool)> {
    let d = HidDev::open(c)?;
    d.flush();
    if !d.write(&scyrox_request()) {
        return None;
    }
    let end = Deadline::in_ms(1500);
    while !end.passed() {
        if let Some(found) = scyrox_parse(&d.read(end.left_ms())?) {
            d.flush(); // drop the rest of the profile stream
            return found.map(|level| (level, false));
        }
    }
    None
}

type Read = fn(&HidColl) -> Option<(i32, bool)>;

pub fn poll(ctx: &mut PollContext) {
    let models: [((u16, u16), &str, &str, u16, u16, Read); 3] = [
        (CHIMERA, "chimera:v2", "Chimera V2", 0xFF02, 0x0002, chimera),
        (ZEBRONICS, "zebronics:fc0a", "Zebronics wireless mouse", 0xFF02, 0x0002, zebronics),
        (SCYROX, "scyrox:v12m", "Scyrox V12M", 0xFF00, 0x0002, scyrox),
    ];
    for ((vid, pid), key, name, page, usage, read) in models {
        if ctx.is_claimed(vid, pid) {
            continue;
        }
        let colls = ctx.find(vid, pid, |c| c.page() == page && c.usage() == usage);
        let Some((percent, charging)) = colls.iter().find_map(read) else { continue };
        let s = DeviceStatus {
            key: key.into(),
            name: name.into(),
            kind: DeviceKind::Mouse,
            via: "2.4 GHz receiver".into(),
            hw: Some((vid, pid)),
            grace_sec: 1800,
            percent,
            charging,
            ..Default::default()
        };
        ctx.add(s, vid, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zebronics_report() {
        assert_eq!(zebronics_parse(&[0x06, 0x00, 0x02, 0x00, 0xDB, 100, 0x14, 0x80]), Some(100));
        assert_eq!(zebronics_parse(&[0x06, 0x00, 0x03, 0x00, 0xDB, 100, 0x14, 0x80]), None);
    }

    #[test]
    fn scyrox_frames() {
        let r = scyrox_request();
        assert_eq!((r[0], r[1], r[63]), (0x08, 0x01, 0x09));
        let mut f = [0u8; 64];
        f[..8].copy_from_slice(&[0x08, 0x01, 0, 1, 2, 2, 0, 3]);
        f[20] = 64;
        assert_eq!(scyrox_parse(&f), Some(Some(64)));
        f[5] = 1; // not the active profile
        assert_eq!(scyrox_parse(&f), None);
        assert_eq!(scyrox_parse(&r), Some(None)); // the request read back
    }
}
