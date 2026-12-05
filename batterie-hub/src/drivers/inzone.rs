//! Sony INZONE H5 (054C:0EBF) and H9 II (054C:0FA8) headsets on their 2.4 GHz dongles.
//!
//! Protocol as documented by HeadsetControl (GPL-3.0, github.com/Sapd/HeadsetControl,
//! lib/devices/protocols/sony_inzone_protocol.hpp and sony_inzone_h5.hpp); implemented here from
//! those facts. The reporter of issue #328 read the battery this way on their own H5, where the
//! channel is the vendor collection FF04:0001 (HeadsetControl names FF04:0002), so both are asked.
//! Report 02, 64 bytes, a Sony vendor HCI command:
//!
//!   request  02 0C 01 00 FC 08 96 C3 41 04 01 TT TT CS        battery GET to the receiver
//!            TT = transaction id (LE), CS = sum of bytes 6..12
//!   reply    02 LL 04 FF .. 00 96 C3 1x 04 10|A0 TT TT CH PP .. CS
//!            CH = charger (non-zero: charging), PP = percent (FF: headset offline)
//!            CS = sum of bytes 5..LL (at byte LL + 1)
//!
//! Only this read is sent.
use std::sync::atomic::{AtomicU16, Ordering};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::drivers::atk_serial::{Serial, com_ports};
use crate::hid::{HidColl, HidDev};
use crate::util::Deadline;

const VID: u16 = 0x054C;
const H5_PID: u16 = 0x0EBF;
const H9_II_PID: u16 = 0x0FA8;
const REPORT: u8 = 0x02;
const LEN: usize = 64;
const EID_BATTERY: u8 = 0x04;
const GET: u8 = 0x01;
const RET: u8 = 0x10;
const NTFY_ACTIVE: u8 = 0xA0;
const TO_RECEIVER: u8 = 0x41;
const REPLY_MS: u64 = 1500;

static TID: AtomicU16 = AtomicU16::new(2);

/// The next transaction id; 0 and 1 are skipped (the dongle's own pushes carry 1).
fn next_tid() -> u16 {
    let t = TID.fetch_add(1, Ordering::Relaxed);
    if t <= 1 {
        TID.store(3, Ordering::Relaxed);
        2
    } else {
        t
    }
}

pub fn request(tid: u16) -> [u8; LEN] {
    let mut b = [0u8; LEN];
    b[..11].copy_from_slice(&[REPORT, 12, 0x01, 0x00, 0xFC, 8, 0x96, 0xC3, TO_RECEIVER, EID_BATTERY, GET]);
    b[11] = tid as u8;
    b[12] = (tid >> 8) as u8;
    b[13] = b[6..=12].iter().fold(0u8, |a, &x| a.wrapping_add(x));
    b
}

/// (percent, charging) from the battery reply to `tid`; Some(None) when the headset is offline.
pub fn parse(b: &[u8], tid: u16) -> Option<Option<(i32, bool)>> {
    if b.len() < 16 || b[0] != REPORT || b[2] != 0x04 || b[3] != 0xFF || b[5] != 0 || b[6..8] != [0x96, 0xC3] || b[8] >> 4 != 1 {
        return None;
    }
    let n = b[1] as usize;
    if !(12..=LEN - 2).contains(&n) || n + 1 >= b.len() {
        return None;
    }
    if b[5..=n].iter().fold(0u8, |a, &x| a.wrapping_add(x)) != b[n + 1] {
        return None;
    }
    if b[9] != EID_BATTERY || (b[10] != RET && b[10] != NTFY_ACTIVE) || u16::from_le_bytes([b[11], b[12]]) != tid || n < 14 {
        return None;
    }
    let (charger, percent) = (b[13], b[14]);
    match percent {
        0xFF => Some(None),
        p if p <= 100 => Some(Some((p as i32, charger != 0))),
        _ => None,
    }
}

fn read(c: &HidColl) -> Option<Option<(i32, bool)>> {
    let d = HidDev::open(c)?;
    d.flush();
    let tid = next_tid();
    if !d.write(&request(tid)) {
        return None;
    }
    let end = Deadline::in_ms(REPLY_MS);
    while !end.passed() {
        if let Some(v) = d.read(end.left_ms()).and_then(|r| parse(&r, tid)) {
            return Some(v);
        }
    }
    None
}

/// The first-generation H9 / H7 dongle: the same packets, bare, on its USB serial port at 460800
/// (#596, #799). INZONE Hub keeps the port while it runs. From the original C++ BatteryHub
/// (GPL-3.0, src/drivers/sony_inzone.cpp, after INZONE Hub 1.0.20); not tried on hardware here.
const SERIAL_PID: u16 = 0x0E53;
const SERIAL_BAUD: u32 = 460_800;
/// INZONE Buds: three `status, percent` pairs (left, right, case); FF = that bud is in the case.
const BUDS_PID: u16 = 0x0EC2;

/// The battery answer to `tid` in a serial byte stream: Some(None) = headset off.
pub fn find_serial(buf: &[u8], tid: u16) -> Option<Option<(i32, bool)>> {
    for at in 0..buf.len() {
        if buf[at..].first() != Some(&0x04) {
            continue;
        }
        let Some(&len) = buf.get(at + 2) else { break };
        let Some(f) = buf.get(at..at + 3 + len as usize) else { continue };
        let n = f.len();
        if n < 14 || f[1] != 0xFF || f[3] != 0 || f[4..6] != [0x96, 0xC3] || f[6] >> 4 != 1 {
            continue;
        }
        if f[3..n - 1].iter().fold(0u8, |a, &x| a.wrapping_add(x)) != f[n - 1] {
            continue;
        }
        if f[7] != EID_BATTERY || (f[8] != RET && f[8] != NTFY_ACTIVE) || u16::from_le_bytes([f[9], f[10]]) != tid {
            continue;
        }
        return match f[12] {
            0xFF => Some(None),
            p if p <= 100 => Some(Some((i32::from(p), f[11] != 0))),
            _ => None,
        };
    }
    None
}

fn read_serial(port: &str) -> Option<Option<(i32, bool)>> {
    let serial = Serial::open_at(port, SERIAL_BAUD)?;
    let tid = next_tid();
    // The HID report without its two leading bytes is the bare packet.
    if !serial.write_all(&request(tid)[2..14]) {
        return None;
    }
    let mut buf = Vec::new();
    let end = Deadline::in_ms(REPLY_MS);
    while !end.passed() && buf.len() < 4096 {
        buf.extend(serial.read_some()?);
        if let Some(v) = find_serial(&buf, tid) {
            return Some(v);
        }
    }
    None
}

fn poll_serial(ctx: &mut PollContext) {
    // The dongle's HID or audio side shows it is plugged in; only then are serial ports looked up.
    if ctx.is_claimed(VID, SERIAL_PID) || !ctx.products(VID).contains(&(VID, SERIAL_PID)) {
        return;
    }
    let Some(found) = com_ports(VID, SERIAL_PID).iter().find_map(|p| read_serial(p)) else { return };
    let base = DeviceStatus {
        key: "sony:inzone-0e53".into(),
        name: "Sony INZONE H9 / H7".into(),
        kind: DeviceKind::Headset,
        via: "2.4 GHz receiver".into(),
        hw: Some((VID, SERIAL_PID)),
        grace_sec: 3600,
        ..Default::default()
    };
    let s = match found {
        Some((percent, charging)) => DeviceStatus { percent, charging, ..base },
        None => DeviceStatus { connected: false, ..base },
    };
    ctx.add(s, VID, SERIAL_PID);
}

/// `(left, right, case)` from the Buds' reply to `tid` (report id included).
pub fn parse_buds(b: &[u8], tid: u16) -> Option<[Option<i32>; 3]> {
    if b.len() < 3 || b[0] != REPORT {
        return None;
    }
    let n = b[1] as usize;
    if !(18..=b.len().saturating_sub(2)).contains(&n) || b[2] != 0x04 || b[3] != 0xFF || b[6..8] != [0x96, 0xC3] || b[8] >> 4 != 1 {
        return None;
    }
    if b[5..=n].iter().fold(0u8, |a, &x| a.wrapping_add(x)) != b[n + 1] {
        return None;
    }
    if b[9] != EID_BATTERY || (b[10] != RET && b[10] != NTFY_ACTIVE) || u16::from_le_bytes([b[11], b[12]]) != tid {
        return None;
    }
    Some([14, 16, 18].map(|i| (b[i] <= 100).then_some(i32::from(b[i]))))
}

fn poll_buds(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, BUDS_PID) {
        return;
    }
    let colls = ctx.find(VID, BUDS_PID, |c| c.page() == 0xFF04 && c.in_len() as usize == LEN && c.out_len() as usize == LEN);
    if colls.is_empty() {
        return;
    }
    let found = colls.iter().find_map(|c| {
        let d = HidDev::open(c)?;
        let tid = next_tid();
        d.ask(&request(tid), REPLY_MS, |r| parse_buds(r, tid))
    });
    let base = DeviceStatus {
        key: "sony:inzone-buds".into(),
        name: "Sony INZONE Buds".into(),
        kind: DeviceKind::Earbuds,
        via: "2.4 GHz receiver".into(),
        hw: Some((VID, BUDS_PID)),
        grace_sec: 600,
        ..Default::default()
    };
    // No answer with both buds in the case.
    let s = match found {
        Some([left, right, case]) => match [left, right].into_iter().flatten().min() {
            Some(percent) => {
                let part = |label: &str, v: Option<i32>| v.map(|v| format!("{label} {v}%"));
                let detail = [part("L", left), part("R", right), part("case", case)].into_iter().flatten().collect::<Vec<_>>().join(", ");
                DeviceStatus { percent, detail, ..base }
            }
            None => DeviceStatus { connected: false, ..base },
        },
        None => DeviceStatus { connected: false, ..base },
    };
    ctx.add(s, VID, BUDS_PID);
}

pub fn poll(ctx: &mut PollContext) {
    poll_serial(ctx);
    poll_buds(ctx);
    poll_model(ctx, H5_PID, "sony:inzone-h5", "Sony INZONE H5");
    poll_model(ctx, H9_II_PID, "sony:inzone-h9-ii", "Sony INZONE H9 II");
}

fn poll_model(ctx: &mut PollContext, pid: u16, key: &str, name: &str) {
    if ctx.is_claimed(VID, pid) {
        return;
    }
    let colls = ctx.find(VID, pid, |c| c.page() == 0xFF04 && c.in_len() as usize == LEN && c.out_len() as usize == LEN);
    if colls.is_empty() {
        return;
    }
    let base = DeviceStatus {
        key: key.into(),
        name: name.into(),
        kind: DeviceKind::Headset,
        via: "2.4 GHz receiver".into(),
        hw: Some((VID, pid)),
        ..Default::default()
    };
    let s = match colls.iter().find_map(read) {
        Some(Some((level, charging))) => DeviceStatus { percent: level, charging, ..base },
        _ => DeviceStatus { connected: false, ..base },
    };
    ctx.add(s, VID, pid);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(tid: u16, charger: u8, percent: u8) -> Vec<u8> {
        let mut b = vec![0u8; LEN];
        let n = 14;
        b[..11].copy_from_slice(&[REPORT, n as u8, 0x04, 0xFF, 10, 0x00, 0x96, 0xC3, 0x14, EID_BATTERY, RET]);
        b[11] = tid as u8;
        b[12] = (tid >> 8) as u8;
        b[13] = charger;
        b[14] = percent;
        b[n + 1] = b[5..=n].iter().fold(0u8, |a, &x| a.wrapping_add(x));
        b
    }

    #[test]
    fn serial_stream() {
        let hid = reply(7, 0, 64);
        // The bare packet: 04 FF len 00 96 C3 .. as it appears on the port.
        let mut f = vec![0x04, 0xFF, 11, 0x00, 0x96, 0xC3, 0x14, hid[9], hid[10], 7, 0, 0, 64];
        f.push(f[3..].iter().fold(0u8, |a, &x| a.wrapping_add(x)));
        let mut stream = vec![0x01, 0x00];
        stream.extend_from_slice(&f);
        assert_eq!(find_serial(&stream, 7), Some(Some((64, false))));
        assert_eq!(find_serial(&stream, 8), None);
        assert_eq!(find_serial(&stream[..8], 7), None);
    }

    #[test]
    fn h9_ii_power_status() {
        // Power-status reply captured from a connected H9 II on FF04:0001.
        let reply = [0x02, 0x0E, 0x04, 0xFF, 0x0B, 0x00, 0x96, 0xC3, 0x14, 0x04, 0x10, 0x2A, 0x00, 0x00, 0x24, 0xCF];
        assert_eq!(parse(&reply, 42), Some(Some((36, false))));
    }

    #[test]
    fn frames() {
        let r = request(0x0102);
        assert_eq!(r[..14], [0x02, 0x0C, 0x01, 0x00, 0xFC, 0x08, 0x96, 0xC3, 0x41, 0x04, 0x01, 0x02, 0x01, 0xA2]);
        assert_eq!(parse(&reply(7, 0, 100), 7), Some(Some((100, false))));
        assert_eq!(parse(&reply(7, 1, 55), 7), Some(Some((55, true))));
        assert_eq!(parse(&reply(7, 0, 0xFF), 7), Some(None));
        // Another transaction, a broken checksum, our own request read back.
        assert_eq!(parse(&reply(7, 0, 50), 8), None);
        let mut bad = reply(7, 0, 50);
        bad[15] ^= 1;
        assert_eq!(parse(&bad, 7), None);
        assert_eq!(parse(&request(7), 7), None);
    }
}
