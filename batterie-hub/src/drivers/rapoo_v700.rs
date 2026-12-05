//! Rapoo V700DIY-75 keyboard on its 2.4 GHz receiver `24AE:1907` ("Rapoo 2.4G Wireless Device").
//!
//! Nothing is sent: the receiver pushes a 24-byte status report by itself about every 5 s on the
//! vendor collection FF00:0002 (interface 2). Captured live on a V700DIY-75:
//!
//! ```text
//! on battery, 69 %   BD 01 00 6E 64 64 00 01 46 <15 bytes of changing data>
//! charging           BD 01 00 6E 64 64 00 02 48 ...   (72 %), then ... 02 49 ..., 02 4A ... as it charged
//! ```
//!
//! Byte 7 is the power state (`01` battery, `02` charging) and byte 8 the level in percent (the
//! keyboard's own indicator showed 69 % next to a reported 0x46 = 70). The rest of the frame
//! changes every time and is not used. Only listened to.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;
use crate::util::{Deadline, sleep_ms};

const VID: u16 = 0x24AE;
const PID: u16 = 0x1907;
const REPORT: u8 = 0xBD;
/// The report comes every ~5 s; wait a little longer so one is always caught.
const LISTEN_MS: u64 = 5_500;
/// The quick read only has to notice a keyboard that just woke up.
const QUICK_MS: u64 = 1_500;

/// `(percent, charging)` from one status report (report ID included).
pub fn decode(r: &[u8]) -> Option<(i32, bool)> {
    (r.len() >= 9 && r[0] == REPORT && matches!(r[7], 1 | 2) && (1..=100).contains(&r[8])).then(|| (r[8] as i32, r[7] == 2))
}

fn read(ctx: &mut PollContext, ms: u64) {
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let colls = ctx.find(VID, PID, |c| c.page() == 0xFF00 && c.usage() == 0x0002 && c.in_len() >= 9);
    let reading = colls.iter().find_map(|c| {
        let d = HidDev::open_read_only(c)?;
        let end = Deadline::in_ms(ms);
        while !end.passed() {
            match d.read(end.left_ms()) {
                Some(r) => {
                    if let Some(v) = decode(&r) {
                        return Some(v);
                    }
                }
                None => sleep_ms(20),
            }
        }
        None
    });
    let Some((percent, charging)) = reading else { return };
    ctx.add(
        DeviceStatus {
            key: "rapoo:1907".into(),
            name: "Rapoo V700DIY-75".into(),
            kind: DeviceKind::Keyboard,
            via: "2.4 GHz receiver".into(),
            hw: Some((VID, PID)),
            grace_sec: 1800,
            percent,
            charging,
            ..Default::default()
        },
        VID,
        PID,
    );
}

pub fn poll(ctx: &mut PollContext) {
    read(ctx, LISTEN_MS);
}

pub fn poll_quick(ctx: &mut PollContext) {
    read(ctx, QUICK_MS);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(state: u8, level: u8) -> Vec<u8> {
        let mut r = vec![0xBD, 0x01, 0x00, 0x6E, 0x64, 0x64, 0x00, state, level];
        r.resize(24, 0x5A);
        r
    }

    #[test]
    fn battery_and_charging() {
        assert_eq!(decode(&frame(1, 0x46)), Some((70, false)));
        assert_eq!(decode(&frame(2, 0x4A)), Some((74, true)));
    }

    #[test]
    fn rejected() {
        assert_eq!(decode(&frame(0, 50)), None);
        assert_eq!(decode(&frame(1, 0)), None);
        assert_eq!(decode(&frame(1, 101)), None);
        assert_eq!(decode(&[0xBD, 1, 0]), None);
        let mut other = frame(1, 50);
        other[0] = 0x07;
        assert_eq!(decode(&other), None);
    }
}
