//! Headsets on Airoha dongles with the generic battery query: the ENDORFY Viro Wireless (3738:0072)
//! and the AKG N9 Hybrid (0ECB:20D9, checked on one for the original C++ BatteryHub against AKG's
//! app, src/drivers/akg.cpp).
//!
//! As the original C++ BatteryHub reads it (GPL-3.0, src/drivers/endorfy.cpp): the dongle has the
//! stock Airoha layout (FF13:0001, 62-byte reports), asked with Airoha's generic RACE "get battery"
//! query as documented by HaloBattery (MIT, github.com/HeyOkay/HaloBattery, providers/skullcandy.py
//! and audeze.py):
//!
//!   request  output report 06:  06 07 80 05 5A 03 00 D6 0C 00
//!   reply    input report 07, read with GetInputReport: RACE frames `05 TT <len LE> D6 0C ..`; the
//!            battery is the 5D frame with payload `00 <role> <percent>`. A frame can be split over
//!            several reports, and queued ones are drained first (the original's 1.1.3, from a user
//!            who debugged it on an AKG)
//!
//! There is no charging flag. Not confirmed on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::sleep_ms;

/// (vid, pid, key, name)
const MODELS: [(u16, u16, &str, &str); 2] =
    [(0x3738, 0x0072, "endorfy:viro", "ENDORFY Viro Wireless"), (0x0ECB, 0x20D9, "akg:20d9", "AKG N9 Hybrid")];
const LEN: u16 = 62;
const IN_REPORT: u8 = 0x07;
const REQUEST: [u8; 10] = [0x06, 0x07, 0x80, 0x05, 0x5A, 0x03, 0x00, 0xD6, 0x0C, 0x00];
const READS: usize = 12;
const READ_GAP_MS: u64 = 60;

/// RACE bytes put back together from the valid bytes of successive reports 07.
#[derive(Default)]
pub struct Stream(Vec<u8>);

impl Stream {
    /// Adds one report; the percent once a whole battery indication has arrived.
    pub fn feed(&mut self, r: &[u8]) -> Option<i32> {
        if r.len() < 4 || r[0] != IN_REPORT {
            return None;
        }
        // Byte 1 counts the valid bytes from byte 3 on; what follows is left over from earlier answers.
        self.0.extend_from_slice(&r[3..r.len().min(3 + r[1] as usize)]);
        loop {
            let start = self.0.iter().position(|&b| b == 0x05).unwrap_or(self.0.len());
            self.0.drain(..start);
            if self.0.len() < 4 {
                return None;
            }
            let len = u16::from_le_bytes([self.0[2], self.0[3]]) as usize;
            if len > 256 {
                self.0.drain(..1); // not a frame header
                continue;
            }
            if self.0.len() < 4 + len {
                return None; // the rest is in the next report
            }
            let f: Vec<u8> = self.0.drain(..4 + len).collect();
            if f[1] == 0x5D && len >= 5 && f[4..6] == [0xD6, 0x0C] && f[6] == 0 && f[8] <= 100 {
                return Some(i32::from(f[8]));
            }
        }
    }
}

/// One query: queued reports are drained first, so that none is taken for the answer.
fn exchange(d: &HidDev) -> Option<i32> {
    let mut last = None;
    for _ in 0..32 {
        let r = d.get_input_report(IN_REPORT);
        let empty = r.as_ref().is_none_or(|r| r.get(1) == Some(&0));
        let same = r == last;
        last = r;
        if empty || same {
            break;
        }
    }
    if !d.write(&REQUEST) {
        return None;
    }
    let mut stream = Stream::default();
    let mut fed = false;
    for attempt in 0..READS {
        sleep_ms(READ_GAP_MS);
        let Some(r) = d.get_input_report(IN_REPORT) else { continue };
        // An unchanged report holds nothing new; only the very last read may take it as the answer.
        if last.as_ref() == Some(&r) && (fed || attempt + 1 < READS) {
            continue;
        }
        fed = true;
        let level = stream.feed(&r);
        last = Some(r);
        if level.is_some() {
            return level;
        }
    }
    None
}

fn read(c: &HidColl) -> Option<i32> {
    let d = HidDev::open(c)?;
    exchange(&d).or_else(|| exchange(&d))
}

pub fn poll(ctx: &mut PollContext) {
    for (vid, pid, key, name) in MODELS {
        poll_model(ctx, vid, pid, key, name);
    }
}

fn poll_model(ctx: &mut PollContext, vid: u16, pid: u16, key: &str, name: &str) {
    if ctx.is_claimed(vid, pid) {
        return;
    }
    let colls = ctx.find(vid, pid, |c| c.page() == 0xFF13 && c.usage() == 0x0001 && c.in_len() == LEN && c.out_len() == LEN);
    if colls.is_empty() {
        return;
    }
    let Some(percent) = colls.iter().find_map(read) else {
        ctx.claim(vid, pid); // no other driver writes to this dongle
        return;
    };
    let s = DeviceStatus {
        key: key.into(),
        name: name.into(),
        kind: DeviceKind::Headset,
        via: "2.4 GHz dongle".into(),
        hw: Some((vid, pid)),
        // Multipoint and Bluetooth source switches leave a dongle without answers for a while.
        grace_sec: 600,
        percent,
        ..Default::default()
    };
    ctx.add(s, vid, pid);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn race_frames() {
        // An acknowledgement (5B) followed by the indication (5D) in one report.
        let r = [
            0x07, 0x14, 0x80, 0x05, 0x5B, 0x03, 0x00, 0xD6, 0x0C, 0x00, 0x05, 0x5D, 0x05, 0x00, 0xD6, 0x0C, 0x00, 0x00, 77,
        ];
        assert_eq!(Stream::default().feed(&r), Some(77));
        assert_eq!(Stream::default().feed(&r[..10]), None); // the acknowledgement alone
        let mut bad = r;
        bad[18] = 101;
        assert_eq!(Stream::default().feed(&bad), None);
        // The same bytes split over two reports.
        let mut s = Stream::default();
        let first = [&[0x07, 0x0B, 0x80][..], &r[3..14]].concat();
        let second = [&[0x07, 0x09, 0x80][..], &r[14..]].concat();
        assert_eq!(s.feed(&first), None);
        assert_eq!(s.feed(&second), Some(77));
    }
}
