//! DARKRIM SHADOW headset receiver (3654:6901). As the original C++ BatteryHub reads it (GPL-3.0,
//! src/drivers/darkrim.cpp, from DARKRIM's own app, tested there on hardware). Interface 3,
//! FF02:0002, 65-byte reports; only the battery GET is sent:
//!
//!   request  00 | FE SQ 10 00 01 00 01 02 00 01 00 CRC     CRC-16/CCITT-FALSE, big endian
//!   reply    FE SQ 10 00 02 00 CH LN LN <TLVs> CRC         TLV 01: bit 7 charging, bits 0..6 level
use std::sync::atomic::{AtomicU8, Ordering};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::HidDev;

const VID: u16 = 0x3654;
const PID: u16 = 0x6901;

static SEQUENCE: AtomicU8 = AtomicU8::new(0);

pub fn crc16(data: &[u8]) -> u16 {
    data.iter().fold(0xFFFFu16, |mut crc, &b| {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
        crc
    })
}

/// The output report, report id 0 first.
pub fn request(seq: u8) -> [u8; 14] {
    let body = [0xFE, seq, 0x10, 0x00, 0x01, 0x00, 0x01, 0x02, 0x00, 0x01, 0x00];
    let mut r = [0u8; 14];
    r[1..12].copy_from_slice(&body);
    r[12..].copy_from_slice(&crc16(&body).to_be_bytes());
    r
}

/// `(level, charging)` from the reply to `seq` (report id 0 stripped).
pub fn parse(r: &[u8], seq: u8) -> Option<(i32, bool)> {
    if r.len() < 11 || r[..6] != [0xFE, seq, 0x10, 0x00, 0x02, 0x00] || r[6] > 1 {
        return None;
    }
    let len = usize::from(u16::from_le_bytes([r[7], r[8]]));
    if len > 53 || len + 11 > r.len() {
        return None;
    }
    let end = 9 + len;
    if crc16(&r[..end]) != u16::from_be_bytes([r[end], r[end + 1]]) {
        return None;
    }
    let mut at = 9;
    while at + 2 <= end {
        let (kind, size) = (r[at], r[at + 1] as usize);
        at += 2;
        if at + size > end {
            return None;
        }
        if kind == 1 && size == 1 && r[at] & 0x7F <= 100 {
            return Some((i32::from(r[at] & 0x7F), r[at] & 0x80 != 0));
        }
        at += size;
    }
    None
}

pub fn poll(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let colls = ctx.find(VID, PID, |c| c.iface == 3 && c.page() == 0xFF02 && c.usage() == 0x0002 && c.in_len() == 65 && c.out_len() == 65);
    let found = colls.iter().find_map(|c| {
        let seq = SEQUENCE.fetch_add(1, Ordering::Relaxed) % 15 + 1;
        HidDev::open(c)?.ask(&request(seq), 800, |r| parse(r, seq))
    });
    let Some((percent, charging)) = found else { return };
    let s = DeviceStatus {
        key: "darkrim:shadow".into(),
        name: "DARKRIM SHADOW".into(),
        kind: DeviceKind::Headset,
        via: "2.4 GHz receiver".into(),
        hw: Some((VID, PID)),
        grace_sec: 600,
        percent,
        charging,
        ..Default::default()
    };
    ctx.add(s, VID, PID);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_and_reply() {
        assert_eq!(crc16(b"123456789"), 0x29B1);
        let mut r = vec![0xFE, 3, 0x10, 0x00, 0x02, 0x00, 0x00, 3, 0, 0x01, 0x01, 0x80 | 64];
        let crc = crc16(&r);
        r.extend_from_slice(&crc.to_be_bytes());
        assert_eq!(parse(&r, 3), Some((64, true)));
        assert_eq!(parse(&r, 4), None); // another request's answer
        r[11] = 10;
        assert_eq!(parse(&r, 3), None); // checksum
    }
}
