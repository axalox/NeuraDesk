//! Alienware AW920H headset on its 2.4 GHz dongle (413C:A515). As the original C++ BatteryHub reads
//! it (GPL-3.0, src/drivers/alienware.cpp, from Alienware Command Center, checked there on an
//! AW920H). Interface 5, FF13:0001, 62-byte reports:
//!
//!   request  output report 06:  06 C0 0A 00 ...        (HidD_SetOutputReport)
//!   reply    input report 07:   07 C0 0A 09 00 .. LL CH CR .. .. CL MD XX
//!            [6] level %, [7] 1 = charging, [8] 1 = critical (level then at [11]),
//!            [13] = XOR of bytes 3..12. 07 00 80 = no answer yet.
//!
//! Only this read is sent. Not confirmed on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::{Deadline, sleep_ms};

const VID: u16 = 0x413C;
const PID: u16 = 0xA515;
const LEN: u16 = 62;
const ATTEMPTS: usize = 3;
const ATTEMPT_MS: u64 = 180;

/// `(level, charging)` from a valid reply (report id included).
pub fn parse(r: &[u8]) -> Option<(i32, bool)> {
    if r.len() < 14 || r[..4] != [0x07, 0xC0, 0x0A, 0x09] || r[3..=12].iter().fold(0u8, |a, b| a ^ b) != r[13] || r[6] == 0 {
        return None;
    }
    let level = if r[8] == 1 { r[11] } else { r[6] };
    (level <= 100).then(|| (i32::from(level), r[7] == 1))
}

fn read(c: &HidColl) -> Option<(i32, bool)> {
    let d = HidDev::open(c)?;
    let mut request = [0u8; LEN as usize];
    request[..3].copy_from_slice(&[0x06, 0xC0, 0x0A]);
    for _ in 0..ATTEMPTS {
        if let Some(v) = d.set_output_and_read(&request, 20).and_then(|r| parse(&r)) {
            return Some(v);
        }
        let end = Deadline::in_ms(ATTEMPT_MS);
        while !end.passed() {
            sleep_ms(15);
            if let Some(v) = d.get_input_report(0x07).and_then(|r| parse(&r)) {
                return Some(v);
            }
        }
    }
    None
}

pub fn poll(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let colls = ctx.find(VID, PID, |c| c.iface == 5 && c.page() == 0xFF13 && c.usage() == 0x0001 && c.in_len() == LEN && c.out_len() == LEN);
    if colls.is_empty() {
        return;
    }
    let Some((percent, charging)) = colls.iter().find_map(read) else {
        ctx.claim(VID, PID); // headset off: the app keeps the last level
        return;
    };
    let s = DeviceStatus {
        key: "alienware:a515".into(),
        name: "Alienware AW920H".into(),
        kind: DeviceKind::Headset,
        via: "2.4 GHz dongle".into(),
        hw: Some((VID, PID)),
        grace_sec: 180,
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
    fn captured_reply() {
        // From the original's notes: 95 %, not charging.
        let r = [0x07, 0xC0, 0x0A, 0x09, 0x00, 0x01, 0x5F, 0x00, 0x00, 0x1C, 0x10, 0x5F, 0x02, 0x06];
        let mut full = [0u8; 62];
        full[..14].copy_from_slice(&r);
        full[13] = full[3..=12].iter().fold(0, |a, b| a ^ b);
        assert_eq!(parse(&full), Some((95, false)));
        full[13] ^= 1;
        assert_eq!(parse(&full), None);
        assert_eq!(parse(&[0x07, 0x00, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]), None);
    }
}
