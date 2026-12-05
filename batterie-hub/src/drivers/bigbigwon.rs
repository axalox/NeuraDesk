//! BIGBIG WON controllers on their 2.4 GHz dongle, and on the cable - both use `413D:2104`.
//!
//! The product exposes three interfaces: 0 is XInput (which is why Windows calls it an Xbox 360
//! pad and reports only "wired"), 1 is a keyboard, and 2 is the vendor configuration collection:
//! usage page 0xFF7A, usage 1, 64-byte input and output reports, no report ID. Frames are
//! `A5 len cmd payload... sum`, `sum` being the low 8 bits of the sum of every byte before it.
//!
//! * `04 GetDevicePowerInfo` - `A5 04 04 AD` answers `A5 06 04 <level> <state> <sum>`, the level
//!   in percent and the state `1` while charging.
//! * `FA GetWirelessFlag` - `A5 04 FA A3` answers `01` on the cable and `00` on the dongle.
//! * `E2 GetMode` - `A5 04 E2 8B` answers the model name in ASCII.
//!
//! The protocol is documented by padtune (<https://github.com/deddroid/padtune>, docs/PROTOCOL.md)
//! from captures of BIGBIG WON's own PC tool. Checked on a `ZJ-BLACK_F` here, on the dongle:
//! `A5 06 04 4F 00 FE` for 79 %. An idle dongle (no controller linked) is `413D:2106` and is left
//! alone.
//!
//! The level comes from a voltage estimate, so it overshoots while charging and settles back after
//! the cable is pulled; the charging flag is the reliable part of a reading.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};

const VID: u16 = 0x413D;
const PID: u16 = 0x2104;
/// The vendor configuration collection (`MI_02`): usage page 0xFF7A, usage 1. Its page is unique on
/// this product, so the interface number is not matched - an idle dongle publishes the same page
/// without an `MI_` part in its path.
const PAGE: u16 = 0xFF7A;
const REPLY_MS: u64 = 800;

/// Strips an optional leading report-ID byte and checks the trailing sum. Returns the frame.
fn frame(f: &[u8]) -> Option<&[u8]> {
    let f = f.strip_prefix(&[0x00]).unwrap_or(f);
    let len = usize::from(*f.get(1)?);
    if f.first() != Some(&0xA5) || len < 3 || len > f.len() {
        return None;
    }
    let sum = f[..len - 1].iter().fold(0u8, |a, &b| a.wrapping_add(b));
    (sum == f[len - 1]).then(|| &f[..len])
}

/// `A5 06 04 <level> <state> <sum>`.
fn power(f: &[u8]) -> Option<(i32, bool)> {
    let f = frame(f)?;
    if f[2] != 0x04 || f.len() < 6 {
        return None;
    }
    let level = i32::from(f[3]);
    (level <= 100).then_some((level, f[4] == 1))
}

/// `A5 05 FA <flag> <sum>`: true on the cable.
///
/// A frame that claims to be three bytes long is legal (`A5 03 <sum>`) and has no flag byte, so the
/// length is checked before byte 3 is touched - and with `then`, not `then_some`, which would read
/// that byte even when the command is not FA (the release profile aborts on a panic).
fn on_cable(f: &[u8]) -> Option<bool> {
    let f = frame(f)?;
    (f.len() >= 5 && f[2] == 0xFA).then(|| f[3] == 0x01)
}

/// `A5 xx E2 <prefix> <name> <sum>`: the printable part of the payload is the model.
fn model(f: &[u8]) -> Option<String> {
    let f = frame(f)?;
    if f[2] != 0xE2 || f.len() < 6 {
        return None;
    }
    let name: String = f[4..f.len() - 1].iter().filter(|b| b.is_ascii_graphic()).map(|&b| char::from(b)).collect();
    let name = name.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
    (!name.is_empty()).then(|| name.to_string())
}

fn read(coll: &HidColl) -> Option<DeviceStatus> {
    let dev = HidDev::open(coll)?;
    let (percent, charging) = dev.ask(&[0x00, 0xA5, 0x04, 0x04, 0xAD], REPLY_MS, power)?;
    let via = if dev.ask(&[0x00, 0xA5, 0x04, 0xFA, 0xA3], REPLY_MS, on_cable) == Some(true) { "USB cable" } else { "2.4 GHz receiver" };
    let name = dev.ask(&[0x00, 0xA5, 0x04, 0xE2, 0x8B], REPLY_MS, model).map_or_else(|| "BIGBIG WON controller".to_string(), |m| format!("BIGBIG WON {m}"));
    Some(DeviceStatus {
        key: "bigbigwon:2104".into(),
        name,
        via: via.into(),
        kind: DeviceKind::Gamepad,
        percent,
        charging,
        hw: Some((VID, PID)),
        grace_sec: 120,
        ..Default::default()
    })
}

pub fn poll(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let colls = ctx.find(VID, PID, |c| c.page() == PAGE);
    if let Some(status) = colls.iter().find_map(read) {
        ctx.add(status, VID, PID);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The frame read from a ZJ-BLACK_F on its dongle: 79 %, not charging.
    const REPLY: [u8; 6] = [0xA5, 0x06, 0x04, 0x4F, 0x00, 0xFE];

    #[test]
    fn reads_a_level_and_a_state() {
        assert_eq!(power(&REPLY), Some((79, false)));
        let mut charging = REPLY;
        charging[4] = 1;
        charging[5] = 0x00; // wrong on purpose: the sum is A5+06+04+4F+01 = 0xFF
        assert_eq!(power(&charging), None);
        charging[5] = 0xFF;
        assert_eq!(power(&charging), Some((79, true)));
    }

    #[test]
    fn a_leading_report_id_is_stripped() {
        let mut with_id = [0u8; 7];
        with_id[0] = 0x00;
        with_id[1..].copy_from_slice(&REPLY);
        assert_eq!(power(&with_id), Some((79, false)));
    }

    #[test]
    fn names_the_model() {
        // Read from a Black Shark Dark Magician (BH02) on its dongle: the trailing 0x46 is the sum,
        // not part of the name.
        let frame = [0xA5, 0x10, 0xE2, 0x18, 0x09, 0x01, 0x5A, 0x4A, 0x2D, 0x42, 0x4C, 0x41, 0x43, 0x4B, 0x5F, 0x46];
        assert_eq!(model(&frame).as_deref(), Some("ZJ-BLACK"));
    }

    /// A three-byte frame (`A5 03 <sum>`) is checksum-legal and has neither a command nor a flag
    /// byte. Reading byte 3 of it would abort the whole program, so it must simply be refused.
    #[test]
    fn a_frame_without_a_payload_is_refused() {
        let header_only = [0xA5, 0x03, 0xA8];
        assert_eq!(frame(&header_only), Some(&header_only[..]));
        assert_eq!(on_cable(&header_only), None);
        assert_eq!(power(&header_only), None);
        assert_eq!(model(&header_only), None);
    }

    #[test]
    fn reads_the_wireless_flag() {
        assert_eq!(on_cable(&[0xA5, 0x05, 0xFA, 0x00, 0xA4]), Some(false)); // dongle
        assert_eq!(on_cable(&[0xA5, 0x05, 0xFA, 0x01, 0xA5]), Some(true)); // cable
        assert_eq!(on_cable(&[0xA5, 0x05, 0x04, 0x00, 0xAE]), None); // another command
    }

    #[test]
    fn rejects_broken_frames() {
        assert_eq!(frame(&[]), None);
        assert_eq!(frame(&[0x00]), None);
        assert_eq!(frame(&[0xA5]), None);
        assert_eq!(frame(&[0xA5, 0x09, 0x04]), None); // claims nine bytes, holds three
        assert_eq!(frame(&[0x00, 0xA5, 0x00, 0x00]), None); // zero length
        assert_eq!(power(&[0xA5, 0x06, 0x04, 0x4F, 0x00, 0x00]), None); // wrong sum
        assert_eq!(power(&[0xA5, 0x06, 0x04, 0x65, 0x00, 0x14]), None); // 101 %
    }
}
