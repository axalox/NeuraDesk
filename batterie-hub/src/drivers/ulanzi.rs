//! Ulanzi Vibe Key AU05, a wireless microphone with keys, on its USB dongle (FFF1:00DD).
//!
//! Protocol as read from Ulanzi Studio's library and checked live on the device by its owner (a
//! BatteryHub device request on Discord, 2026-12-03); implemented here from those facts. Vendor
//! collection FFFC:0001, report 55, 64 bytes each way; bytes 1..57 are TEA (32 rounds, ECB,
//! little-endian words).
//!
//!   request  55 <TEA of 01 01 02 01 and 52 zeros> 00 ...
//!   reply    55 <TEA>, decrypted: [0] & 1F = 01, [1] & 0F = 01, [2] = 02, [3] has bit 10,
//!            [6..8] level in percent, [10] charging, [11] bit 2 = powered off
//!
//! Only this read is sent, and at most every ASK_EVERY: it restarts the keypad's standby timer
//! (5 min by default), as its owner measured.
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;
use crate::util::Deadline;

const VID: u16 = 0xFFF1;
const PID: u16 = 0x00DD;
const REPORT: u8 = 0x55;
const REPLY_MS: u64 = 800;
const ASK_EVERY: Duration = Duration::from_secs(15 * 60);
/// When the keypad was last asked, and its answer with the time of it.
static LAST: Mutex<Option<(Instant, u64, Option<Reply>)>> = Mutex::new(None);
const KEY: [u32; 4] = [0xCAA5_BACA, 0xBC2A_8A6D, 0xCA5A_9EBA, 0x9BB8_8BCA];
const DELTA: u32 = 0x9E37_79B9;

fn encrypt(block: &mut [u8]) {
    let mut a = u32::from_le_bytes(block[..4].try_into().unwrap());
    let mut b = u32::from_le_bytes(block[4..8].try_into().unwrap());
    let mut sum = 0u32;
    for _ in 0..32 {
        sum = sum.wrapping_add(DELTA);
        a = a.wrapping_add((b << 4).wrapping_add(KEY[0]) ^ b.wrapping_add(sum) ^ (b >> 5).wrapping_add(KEY[1]));
        b = b.wrapping_add((a << 4).wrapping_add(KEY[2]) ^ a.wrapping_add(sum) ^ (a >> 5).wrapping_add(KEY[3]));
    }
    block[..4].copy_from_slice(&a.to_le_bytes());
    block[4..8].copy_from_slice(&b.to_le_bytes());
}

fn decrypt(block: &mut [u8]) {
    let mut a = u32::from_le_bytes(block[..4].try_into().unwrap());
    let mut b = u32::from_le_bytes(block[4..8].try_into().unwrap());
    let mut sum = DELTA.wrapping_mul(32);
    for _ in 0..32 {
        b = b.wrapping_sub((a << 4).wrapping_add(KEY[2]) ^ a.wrapping_add(sum) ^ (a >> 5).wrapping_add(KEY[3]));
        a = a.wrapping_sub((b << 4).wrapping_add(KEY[0]) ^ b.wrapping_add(sum) ^ (b >> 5).wrapping_add(KEY[1]));
        sum = sum.wrapping_sub(DELTA);
    }
    block[..4].copy_from_slice(&a.to_le_bytes());
    block[4..8].copy_from_slice(&b.to_le_bytes());
}

pub fn request() -> [u8; 64] {
    let mut r = [0u8; 64];
    r[0] = REPORT;
    r[1..5].copy_from_slice(&[0x01, 0x01, 0x02, 0x01]);
    r[1..57].chunks_exact_mut(8).for_each(encrypt);
    r
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reply {
    /// level, charging
    Level(i32, bool),
    Off,
}

/// A battery reply (report id included); anything else, pushed reports too, is None.
pub fn parse(r: &[u8]) -> Option<Reply> {
    if r.len() < 17 || r[0] != REPORT {
        return None;
    }
    let mut p: [u8; 16] = r[1..17].try_into().ok()?;
    p.chunks_exact_mut(8).for_each(decrypt);
    if p[0] & 0x1F != 0x01 || p[1] & 0x0F != 0x01 || p[2] != 0x02 || p[3] & 0x10 == 0 {
        return None;
    }
    if p[11] & 0x04 != 0 {
        return Some(Reply::Off);
    }
    let level = u16::from_le_bytes([p[6], p[7]]);
    (level <= 100).then_some(Reply::Level(i32::from(level), p[10] != 0))
}

fn read(d: &HidDev) -> Option<Reply> {
    d.flush();
    if !d.write(&request()) {
        return None;
    }
    let end = Deadline::in_ms(REPLY_MS);
    while !end.passed() {
        if let Some(v) = d.read(end.left_ms().max(1)).and_then(|r| parse(&r)) {
            return Some(v);
        }
    }
    None
}

pub fn poll(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let colls = ctx.find(VID, PID, |c| c.page() == 0xFFFC && c.usage() == 0x0001 && c.in_len() == 64 && c.out_len() == 64);
    if colls.is_empty() {
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
        return;
    }
    let base = DeviceStatus {
        key: "ulanzi:vibekey".into(),
        name: "Ulanzi Vibe Key".into(),
        kind: DeviceKind::Microphone,
        via: "2.4 GHz dongle".into(),
        hw: Some((VID, PID)),
        grace_sec: 600,
        ..Default::default()
    };
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let (at, reply) = match *last {
        Some((asked, at, reply)) if asked.elapsed() < ASK_EVERY => (at, reply),
        _ => {
            let reply = colls.first().and_then(HidDev::open).and_then(|d| read(&d));
            let at = crate::history::now_secs();
            // A silent keypad is asked again at the next poll.
            *last = reply.map(|r| (Instant::now(), at, Some(r)));
            (at, reply)
        }
    };
    let status = match reply {
        Some(Reply::Level(percent, charging)) => DeviceStatus { percent, charging, measured_at: Some(at), ..base },
        _ => DeviceStatus { connected: false, ..base },
    };
    ctx.add(status, VID, PID);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reply carrying these decrypted bytes.
    fn reply(plain: [u8; 16]) -> [u8; 64] {
        let mut r = [0u8; 64];
        r[0] = REPORT;
        r[1..17].copy_from_slice(&plain);
        r[1..17].chunks_exact_mut(8).for_each(encrypt);
        r
    }

    #[test]
    fn request_matches_the_owners_bytes() {
        let r = request();
        assert_eq!(r[1..9], [0x18, 0x93, 0x09, 0xDB, 0xEA, 0x8F, 0xC5, 0x28]);
        for block in r[9..57].chunks_exact(8) {
            assert_eq!(block, [0x38, 0x90, 0xC4, 0x99, 0xA3, 0x60, 0xAA, 0xAD]);
        }
        assert_eq!(r[57..], [0; 7]);
    }

    #[test]
    fn reads_the_owners_capture() {
        let mut p = [0x81, 0x01, 0x02, 0x11, 0xAB, 0x0E, 0x3C, 0x00, 0xEA, 0x01, 0, 0, 0, 0, 0, 0];
        assert_eq!(parse(&reply(p)), Some(Reply::Level(60, false)));
        p[10] = 1;
        assert_eq!(parse(&reply(p)), Some(Reply::Level(60, true)));
        p[11] = 0x04;
        assert_eq!(parse(&reply(p)), Some(Reply::Off));
        p[11] = 0;
        p[6] = 101;
        assert_eq!(parse(&reply(p)), None);
        p[2] = 0x03;
        assert_eq!(parse(&reply(p)), None);
    }
}
