//! WAIZOWL OGM mice (OGM PRO V2 and its colour variants): on the Nordic-based 2.4 GHz receiver
//! (VID 1915, PID 0728) and on the USB cable (PID 07A0). The Owlnest web driver lists more 1915 ids
//! of the OGM / Cloud family with the same frames; only these two were checked on hardware here,
//! so only they are asked.
//!
//! Protocol read from the public Owlnest web configurator (owlnest.waizowl.com) and checked on an
//! OGM PRO V2. Vendor collection FF0A:0001, no report ID, 64-byte payload: the command, zero
//! padding to 63 bytes and a checksum byte at index 63, `(0xA1 - sum(bytes 0..63)) mod 256`. A frame
//! without the checksum is answered with `1F 00 81 01 ...` and ignored.
//!
//!   receiver  host  41 00 81 01 ... CK   reply  41 00 8C 01 00 00 LL 00 00 04 06 ...
//!   cable     host  01 00 81 01 ... CK   reply  01 00 8C 01 00 01 LL 00 00 03 03 ...
//!             LL = level in percent (byte 6). Nothing else is written.
//!
//! Byte 5 is 0 on the receiver and 1 on the cable; it is taken as the charging flag (seen on the
//! cable only, not separated yet from "charged": the mouse read 100 on the cable). The receiver
//! answers from its cache, so a sleeping mouse still gives its last level; the card dims it after
//! `grace_sec`.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::Deadline;

const VID: u16 = 0x1915;

/// One way the mouse shows up: product id, battery command (its first byte also starts the reply)
/// and the connection named on the card.
struct Mode {
    pid: u16,
    cmd: [u8; 4],
    via: &'static str,
}

const MODES: [Mode; 2] = [
    Mode { pid: 0x0728, cmd: [0x41, 0x00, 0x81, 0x01], via: "2.4 GHz receiver" },
    Mode { pid: 0x07A0, cmd: [0x01, 0x00, 0x81, 0x01], via: "USB cable" },
];

/// The 64-byte payload for `cmd`, preceded by the report ID 0 that Windows needs.
pub fn request(cmd: &[u8]) -> [u8; 65] {
    let mut r = [0u8; 65];
    r[1..1 + cmd.len()].copy_from_slice(cmd);
    let sum: u32 = r[1..64].iter().map(|&b| u32::from(b)).sum();
    r[64] = (0xA1u32.wrapping_sub(sum) & 0xFF) as u8;
    r
}

/// Level and charging flag of one input report (report ID already stripped): the reply to `cmd`.
pub fn decode(r: &[u8], cmd: &[u8; 4]) -> Option<(i32, bool)> {
    if r.len() < 7 || r[0] != cmd[0] || r[1] != 0x00 || r[2] != 0x8C {
        return None;
    }
    let level = i32::from(r[6]);
    (1..=100).contains(&level).then_some((level, r[5] == 1))
}

fn read(c: &HidColl, cmd: &[u8; 4]) -> Option<(i32, bool)> {
    let d = HidDev::open(c)?;
    d.flush();
    for _ in 0..2 {
        if !d.write_timeout(&request(cmd), 150) {
            continue;
        }
        let end = Deadline::in_ms(500);
        while !end.passed() {
            if let Some(v) = d.read(end.left_ms().min(100)).and_then(|r| decode(&r, cmd)) {
                return Some(v);
            }
        }
    }
    None
}

pub fn poll(ctx: &mut PollContext) {
    for m in &MODES {
        if ctx.is_claimed(VID, m.pid) {
            continue;
        }
        let colls = ctx.find(VID, m.pid, |c| c.page() == 0xFF0A && c.usage() == 1);
        let Some(c) = colls.first() else { continue };
        let base = DeviceStatus {
            key: format!("waizowl_ogm:{VID:04x}:{:04x}", m.pid),
            name: "WAIZOWL OGM mouse".into(),
            kind: DeviceKind::Mouse,
            via: m.via.into(),
            hw: Some((VID, m.pid)),
            grace_sec: 1800,
            ..Default::default()
        };
        let s = match read(c, &m.cmd) {
            Some((level, charging)) => DeviceStatus { percent: level, charging, ..base },
            None => DeviceStatus { connected: false, ..base },
        };
        ctx.add(s, VID, m.pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_is_checksummed() {
        let r = request(&MODES[0].cmd);
        assert_eq!(r[0], 0);
        assert_eq!(r[1..5], MODES[0].cmd);
        let sum: u32 = r[1..64].iter().map(|&b| u32::from(b)).sum();
        assert_eq!((sum + u32::from(r[64])) % 256, 0xA1);
        // Measured on the mouse: 41 00 81 01 -> checksum 0xDE.
        assert_eq!(r[64], 0xDE);
    }

    #[test]
    fn decodes_the_measured_replies() {
        let receiver = [0x41, 0x00, 0x8C, 0x01, 0x00, 0x00, 0x63, 0x00, 0x00, 0x04, 0x06];
        assert_eq!(decode(&receiver, &MODES[0].cmd), Some((99, false)));
        let cable = [0x01, 0x00, 0x8C, 0x01, 0x00, 0x01, 0x64, 0x00, 0x00, 0x03, 0x03];
        assert_eq!(decode(&cable, &MODES[1].cmd), Some((100, true)));
        // The refusal for a frame without checksum, a reply to another command and a zero level.
        assert_eq!(decode(&[0x1F, 0x00, 0x81, 0x01, 0, 0, 0], &MODES[0].cmd), None);
        assert_eq!(decode(&cable, &MODES[0].cmd), None);
        assert_eq!(decode(&[0x41, 0x00, 0x8C, 0x01, 0, 0, 0x00], &MODES[0].cmd), None);
    }
}
