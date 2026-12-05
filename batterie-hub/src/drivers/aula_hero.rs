//! AULA HERO keyboards (HERO 68 Air, and HERO 75 HE which reports the same collections) on the
//! "8K Wireless Receiver" 372E:106C.
//!
//! Protocol from the C++ BatteryHub as continued at github.com/umuterdev/BatteryHub (GPL-3.0,
//! src/drivers/aula.cpp, after a USB capture of AULA Hub, read on a HERO 68 Air); implemented here
//! from those facts. 20-byte reports on FF60:0061, report id 09:
//!
//!   frame    09 66 CC II TT <14 bytes> SS     II = frame 1..5, TT = 0E data / 00 ACK / 08 trailer
//!                                             from the PC / 07 trailer from the keyboard; the top
//!                                             bits of CC, II and TT count the frames sent
//!   message  4 data frames (SS = sum of bytes 1..18) and a trailer: byte 12 = FF - sum of the 56
//!            message bytes, byte 13 = sum of bytes 1..12
//!   ACK      each data and trailer frame is acknowledged: bytes 2..4 back with the type bits
//!            cleared, byte 5 = sum of bytes 1..4
//!   battery  message 09 87 00 00 01 00 ..; reply 87 00 00 01 00 02 LL FF (LL = level, FF 10 =
//!            charging). The keyboard also pushes FE 05 LL FF by itself.
//!
//! Only this read and its acknowledgements are sent. Not tried on hardware here.
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::Deadline;

const VID: u16 = 0x372E;
const PID: u16 = 0x106C;
const LEN: usize = 20;
const REPORT: u8 = 0x09;
const MAGIC: u8 = 0x66;
const DATA: u8 = 0x0E;
const ACK: u8 = 0x00;
const TRAILER_PC: u8 = 0x08;
const TRAILER_KEYBOARD: u8 = 0x07;
/// The whole exchange takes some 30 ms while the keyboard is awake.
const DEADLINE_MS: u64 = 1000;
const RESEND_MS: u32 = 150;
/// A silent keyboard is not asked more often than this: every request may wake it.
const SILENT_EVERY: Duration = Duration::from_secs(60);

type Frame = [u8; LEN];

fn sum(b: &[u8]) -> u8 {
    b.iter().fold(0u8, |a, &x| a.wrapping_add(x))
}

fn header(counter: u8, index: u8, kind: u8) -> Frame {
    let mut f = [0u8; LEN];
    let bit = |mask: u8| if counter & mask != 0 { 0x80 } else { 0 };
    f[..5].copy_from_slice(&[REPORT, MAGIC, 0x05 | bit(4), index | bit(2), kind | bit(1)]);
    f
}

/// The five frames of the battery request.
fn request() -> [Frame; 5] {
    let mut msg = [0u8; 56];
    msg[..5].copy_from_slice(&[0x09, 0x87, 0x00, 0x00, 0x01]);
    std::array::from_fn(|i| {
        let n = i as u8 + 1; // frame number, and the counter AULA Hub starts at
        let mut f = header(n, n, if i < 4 { DATA } else { TRAILER_PC });
        if i < 4 {
            f[5..19].copy_from_slice(&msg[i * 14..(i + 1) * 14]);
            f[19] = sum(&f[1..19]);
        } else {
            f[12] = 0xFF - sum(&msg);
            f[13] = sum(&f[1..13]);
        }
        f
    })
}

fn ack(r: &[u8]) -> Frame {
    let mut f = [0u8; LEN];
    f[..5].copy_from_slice(&[REPORT, MAGIC, r[2], r[3], r[4] & 0x80]);
    f[5] = sum(&f[1..5]);
    f
}

fn is_ack_for(r: &[u8], sent: &Frame) -> bool {
    r[4] & 0x7F == ACK && r[2] == sent[2] && r[3] == sent[3] && r[4] & 0x80 == sent[4] & 0x80 && r[5] == sum(&r[1..5])
}

/// What the keyboard's frames have said so far.
#[derive(Default)]
struct Reply {
    /// (level, charging).
    level: Option<(i32, bool)>,
    /// The battery reply's message is being received / its trailer has arrived.
    open: bool,
    done: bool,
}

impl Reply {
    /// Takes one frame from the keyboard; true when it has to be acknowledged.
    fn take(&mut self, r: &[u8]) -> bool {
        match r[4] & 0x7F {
            DATA if r[19] == sum(&r[1..19]) => {
                if r[3] & 0x7F == 1 {
                    self.open = false;
                    let level = |at: usize| (1..=100).contains(&r[at]).then(|| (i32::from(r[at]), r[at + 1] & 0x10 != 0));
                    if r[5] == 0x87 && level(11).is_some() {
                        self.level = level(11);
                        self.open = true;
                    } else if r[5..7] == [0xFE, 0x05] && self.level.is_none() {
                        self.level = level(7); // pushed by itself; the reply is still waited for
                    }
                }
                true
            }
            TRAILER_KEYBOARD => {
                self.done |= self.open;
                self.open = false;
                true
            }
            _ => false, // an ACK, or a damaged data frame the keyboard will send again
        }
    }
}

/// Reads one frame and acknowledges it when needed. None on timeout.
fn next(d: &HidDev, ms: u32, reply: &mut Reply) -> Option<Vec<u8>> {
    let end = Deadline::in_ms(u64::from(ms));
    while !end.passed() {
        let r = d.read(end.left_ms())?;
        if r.len() < LEN || r[..2] != [REPORT, MAGIC] {
            continue;
        }
        if reply.take(&r) {
            d.write(&ack(&r));
        }
        return Some(r);
    }
    None
}

fn query(c: &HidColl) -> Option<(i32, bool)> {
    let d = HidDev::open(c)?;
    d.flush();
    let end = Deadline::in_ms(DEADLINE_MS);
    let mut reply = Reply::default();
    // Each frame is sent again until the keyboard acknowledges it.
    for frame in request() {
        let mut acked = false;
        while !acked && !end.passed() {
            if !d.write(&frame) {
                return None;
            }
            let resend = Deadline::in_ms(u64::from(RESEND_MS.min(end.left_ms())));
            while !acked && !resend.passed() {
                let Some(r) = next(&d, resend.left_ms(), &mut reply) else { break };
                acked = is_ack_for(&r, &frame);
            }
        }
        if !acked {
            return None;
        }
    }
    while !(reply.level.is_some() && reply.done) && !end.passed() {
        if next(&d, end.left_ms(), &mut reply).is_none() {
            break;
        }
    }
    reply.level
}

static NEXT_TRY: Mutex<Option<Instant>> = Mutex::new(None);

pub fn poll(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let colls = ctx.find(VID, PID, |c| c.page() == 0xFF60 && c.usage() == 0x0061 && c.out_len() as usize >= LEN && c.in_len() as usize >= LEN);
    let mut next_try = NEXT_TRY.lock().unwrap_or_else(|e| e.into_inner());
    if colls.is_empty() {
        *next_try = None;
        return;
    }
    if next_try.is_some_and(|t| Instant::now() < t) {
        return;
    }
    // Not listed while silent: a keyboard that answered before is shown asleep by the app.
    let Some((percent, charging)) = colls.iter().find_map(query) else {
        *next_try = Some(Instant::now() + SILENT_EVERY);
        return;
    };
    *next_try = None;
    drop(next_try);
    let s = DeviceStatus {
        key: "aula-hero:106c".into(),
        name: "AULA wireless keyboard".into(),
        kind: DeviceKind::Keyboard,
        via: "2.4 GHz receiver".into(),
        percent,
        charging,
        hw: Some((VID, PID)),
        grace_sec: 1800,
        ..Default::default()
    };
    ctx.add(s, VID, PID);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_frames() {
        let f = request();
        assert_eq!(f[0][..11], [0x09, 0x66, 0x05, 0x01, 0x8E, 0x09, 0x87, 0x00, 0x00, 0x01, 0x00]);
        assert_eq!(f[1][..5], [0x09, 0x66, 0x05, 0x82, 0x0E]);
        assert_eq!(f[4][..5], [0x09, 0x66, 0x85, 0x05, 0x88]);
        assert_eq!(f[4][12], 0xFF - (0x09u8 + 0x87 + 0x01));
        for d in &f[..4] {
            assert_eq!(d[19], sum(&d[1..19]));
        }
        let a = ack(&f[1]);
        assert!(is_ack_for(&a, &f[1]));
        assert!(!is_ack_for(&a, &f[0]));
    }

    #[test]
    fn battery_reply() {
        let data = |index: u8, payload: &[u8]| {
            let mut f = header(index, index, DATA);
            f[5..5 + payload.len()].copy_from_slice(payload);
            f[19] = sum(&f[1..19]);
            f
        };
        let mut r = Reply::default();
        assert!(r.take(&data(1, &[0xFE, 0x05, 40, 0x00])));
        assert_eq!(r.level, Some((40, false)));
        assert!(r.take(&header(5, 5, TRAILER_KEYBOARD)));
        assert!(!r.done); // that was the push, not the reply
        assert!(r.take(&data(1, &[0x87, 0, 0, 1, 0, 2, 85, 0x10])));
        assert!(r.take(&header(5, 5, TRAILER_KEYBOARD)));
        assert!(r.done);
        assert_eq!(r.level, Some((85, true)));
        let mut bad = data(1, &[0x87, 0, 0, 1, 0, 2, 50, 0]);
        bad[19] ^= 1;
        assert!(!r.take(&bad));
        assert_eq!(r.level, Some((85, true)));
    }
}
