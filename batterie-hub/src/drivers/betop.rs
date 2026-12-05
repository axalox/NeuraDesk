//! BEITONG (BETOP) BTP-KP70A controller on its 2.4 GHz dongle (20BC:5130, "BTP-KP70A XINPUT DONGLE").
//!
//! Protocol measured on a KP70 by the reporter of issue #212 (as-shipped firmware, Windows 11): the
//! same frame as the KP20 in betop-battery (MIT, github.com/oitsukiii/betop-battery), in plain text.
//! The channel (interface 1, collection 00FF:0003, report 02, 64 bytes) is also described in a
//! KP70 write-up (nekotail.moe, "betop-kp70-nte-protocol"). XInput sees the dongle as a wired pad,
//! so it has no level there.
//!
//!   request  02 15 00 ...              get base info
//!   reply    02 15 LL .. SS ...        LL = level 0..100, SS & 0F = 1 charging
//!
//! 5191 (KP20, checked on hardware by betop-battery), 5159 (KP20D, #327) and 5173 / 5174 (KP70C) are
//! listed with the same query in vigil-watt's catalogue (MIT, github.com/evren-oct/vigil-watt); not
//! tried on hardware here.
//!
//! Only this read is sent. The 20DD ids (a dongle starting up, or its configuration identity) do
//! not answer with a level and are left alone.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::Deadline;

const VID: u16 = 0x20BC;
/// (PID, key, name)
const MODELS: [(u16, &str, &str); 7] = [
    (0x5130, "betop:5130", "BEITONG KP70"),
    // myfinder-device-battery (engine/providers/betop.py, from BrimDeck, Apache-2.0); not tried here.
    (0x5127, "betop:5127", "BEITONG KP40"),
    (0x5160, "betop:5160", "BEITONG KP70B"),
    (0x5191, "betop:5191", "BEITONG KP20"),
    (0x5159, "betop:5159", "BEITONG KP20D"),
    (0x5173, "betop:5173", "BEITONG KP70C"),
    (0x5174, "betop:5174", "BEITONG KP70C"),
];
const REPORT: u8 = 0x02;
const BASE_INFO: u8 = 0x15;
const LEN: usize = 64;
const REPLY_MS: u64 = 500;

pub fn request() -> [u8; LEN] {
    let mut r = [0u8; LEN];
    r[0] = REPORT;
    r[1] = BASE_INFO;
    r
}

/// (level, charging) from a reply (report id included).
pub fn parse(r: &[u8]) -> Option<(i32, bool)> {
    (r.len() >= 5 && r[0] == REPORT && r[1] == BASE_INFO && r[2] <= 100 && r[2..].iter().any(|&b| b != 0)).then(|| (r[2] as i32, r[4] & 0x0F == 1))
}

fn read(c: &HidColl) -> Option<(i32, bool)> {
    let d = HidDev::open(c)?;
    d.flush();
    if !d.write(&request()) {
        return None;
    }
    let end = Deadline::in_ms(REPLY_MS);
    while !end.passed() {
        if let Some(v) = d.read(end.left_ms()).and_then(|r| parse(&r)) {
            return Some(v);
        }
    }
    None
}

pub fn poll(ctx: &mut PollContext) {
    for (pid, key, name) in MODELS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0x00FF && c.usage() == 0x0003 && c.in_len() as usize == LEN && c.out_len() as usize == LEN);
        if colls.is_empty() {
            continue;
        }
        let base = DeviceStatus { key: key.into(), name: name.into(), kind: DeviceKind::Gamepad, via: "2.4 GHz receiver".into(), hw: Some((VID, pid)), grace_sec: 60, ..Default::default() };
        let s = match colls.iter().find_map(read) {
            Some((level, charging)) => DeviceStatus { percent: level, charging, ..base },
            None => DeviceStatus { connected: false, ..base },
        };
        ctx.add(s, VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies() {
        // Measured on the reporter's KP70 (#212).
        let mut r = vec![0u8; LEN];
        r[..16].copy_from_slice(&[0x02, 0x15, 0x5A, 0x00, 0x50, 0x01, 0x00, 0xF0, 0x0F, 0x00, 0x00, 0xD4, 0x72, 0xE7, 0x00, 0x00]);
        assert_eq!(parse(&r), Some((90, false)));
        r[4] = 0x51;
        assert_eq!(parse(&r), Some((90, true)));
        // Our own request read back, another command.
        assert_eq!(parse(&request()), None);
        r[1] = 0x16;
        assert_eq!(parse(&r), None);
    }
}
