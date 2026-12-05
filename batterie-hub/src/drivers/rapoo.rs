//! Rapoo mice on VID 24AE.
//!
//! * VT9 PRO on its older 1K 2.4 GHz receiver (PID 185A). Nothing is sent: the receiver pushes
//!   input report `BB B0 42 40 06 01 15` by itself about every 3 seconds on the vendor collection
//!   FF00:0002 (7-byte input / 7-byte output). The last byte is the battery level in percent: in
//!   issue #374 the receiver reported `15` (21) while Rapoo's software showed 21 %, and at 37 %
//!   the same receiver sent `25`, with every other byte unchanged. Byte 5 is the charge state:
//!   `01` on battery, `02` while charging (captured live on a VT9 PRO: at 95 % `.. 06 01 5F`, then
//!   charging `.. 06 02 5F` while the level rose to 96 %, and `.. 06 01 62` again after unplugging
//!   at 98 %). Bit 1 is read as the charging flag, like the VT7's report below. The VT9 Air's
//!   1200 sends the same frame; its charge byte is assumed to mean the same (not checked there).
//! * VT3 Max Gen2 on its 2.4 GHz receiver (PID 1417, issue #424). The same collection is 19 bytes
//!   and pushes report `07` every 6-10 s while idle, faster while active:
//!   `07 20 00 20 03 20 03 00 4C 00 03 01 01 17 46 00 00 01 B8` was captured at 76 %. Byte 8 is
//!   the percent, bytes 13..14 the mouse's USB pid (4617) in little endian; byte 7 = 0 means the
//!   level is valid (the reporter also saw 2 while charging, which Rapoo A HUB confirmed). The
//!   layout is from pedro3z0/rapoo-software-linux (docs/PROTOCOL.md, "Live status report"); the
//!   reply and the charging meaning were confirmed by the owner on Windows and in a local build.
//!   A second owner's VT3 Max on this receiver sends 1 on battery and 2 on the dock (#424).
//! * VT3SE on its 2.4 GHz dongle (PID 189F, "Rapoo Gaming Device"), which is asked instead of
//!   pushing:
//!
//!   ```text
//!   SetFeature  00 | 80 01 00 00 00 00 00 7E    (IF 2, FF02:0001; checksum = 0xFF - (0x80 + 0x01) = 0x7E)
//!   Input       06 56 PP 00 00 00 00 00         (IF 1, FF01:0001; PP = battery level 0..=100 %)
//!   ```
//!
//!   Protocol from a USB capture of Rapoo's official software and live readings on a VT3SE. Only
//!   this read-only query is sent; nothing else is written to the device. No reply means the
//!   mouse is asleep or switched off (the last known level stays shown, dimmed, during the grace
//!   period).
//!
//! * VT7 Gen-2 on its 2.4 GHz receiver (PID 1413) or charging cable (4613): the same report `07` on
//!   FF00:0002, shorter. Byte 1's high nibble is the link (2 receiver, 1 cable), byte 7 bit 1 is
//!   charging, byte 8 the percent (0 and 1 are placeholders after plugging in). Layout from
//!   battery-hub (src/main/hid/drivers/rapoo.js) and HaloBattery (MIT, providers/rapoo.py, checked on
//!   a VT7 there). Only listened to.
//! * VT3S V2 on its 2.4 GHz receiver (PID 1464, cable 4664): the same report `07` on the 19-byte
//!   FF00:0002 collection, level in byte 8. Captured on the mouse behind issue #647 at 10 %:
//!   `07 20 02 B0 04 B0 04 01 0A 00 03 82 00 64 46 01 02 03 B5` - bytes 3..6 are the DPI
//!   (1200 x 1200), bytes 13..14 the cable's pid (4664) and the last byte a counter that differs
//!   between frames (B2, B3, B5). Charging is taken from byte 7 as on the models above (not seen
//!   here). Only listened to.
//!
//! The push-only collections are only read, for a few seconds per poll. The shared report 07
//! receiver path keeps the last reading and retries after a quiet poll: it can miss a report
//! from a mouse that is still on. A poll that hears nothing does not claim the device.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::drivers::sdi::container_of_interface;
use crate::hid::{HidColl, HidDev};
use crate::util::{Deadline, hex4, sleep_ms};

const VID: u16 = 0x24AE;
const VT9: u16 = 0x185A;
const VT3: u16 = 0x1417;
const VT3SE: u16 = 0x189F;
/// Receivers that push `BB B0 .. LL` by themselves. The VT9 Air's 1200 sends the same frame
/// (mouse_tool, github.com/wjyugutou/mouse_tool, native/src/devices/vt9_air.rs, read only).
/// 1215, 1233 and 1244 send it too (VT3 Pro, VT1 Pro Max with captures, VT3 Pro Max), as the
/// original C++ BatteryHub reads them.
const LISTENED: [(u16, &str); 7] =
    [(VT9, "Rapoo VT9 PRO"), (0x1200, "Rapoo VT9 Air"), (0x1215, "Rapoo VT3 Pro"), (0x1233, "Rapoo VT1 Pro Max"), (0x1244, "Rapoo VT3 Pro Max"),
    // The VT9 Pro 4K's receiver, captured by its owner (#11).
    (0x1601, "Rapoo VT9 Pro 4K"),
    // The keyboard + mouse combo receiver: its owner captured the same frame (#1048).
    (0x1235, "Rapoo mouse")];

const HEADER: [u8; 2] = [0xBB, 0xB0];
const REPORT_LEN: usize = 7;
/// The heartbeat comes every ~3 s; wait a little longer so one is always caught.
const LISTEN_MS: u64 = 3500;

const STATUS_ID: u8 = 0x07;
const STATUS_LEN: usize = 19;
/// The VT3's report comes every ~6-10 s when idle, so a full read waits longer; the quick read
/// must stay short (it runs every 10 s) and only notices a mouse that just woke up.
const STATUS_LISTEN_MS: u64 = 11_000;
const STATUS_QUICK_MS: u64 = 1_500;
const VT3_MOUSE_PID: u16 = 0x4617;

const VT7_RECEIVER: u16 = 0x1413;
const VT7_CABLE: u16 = 0x4613;

const VT3SE_STATUS: u8 = 0x06;
const VT3SE_SUBTYPE: u8 = 0x56;
/// The dongle answers the trigger right away; a short wait is enough.
const VT3SE_REPLY_MS: u64 = 2000;
/// The quick read must not hold the 10 s timer for long.
const VT3SE_QUICK_MS: u64 = 800;

/// Exact feature report (report ID 0x00 + 8-byte payload) that makes a VT3SE answer.
pub const TRIGGER: [u8; 9] = [0x00, 0x80, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x7E];

/// `(percent, charging)` from one legacy input report, if it is the receiver's status report.
/// Charging is byte 5 bit 1 (`02` while charging, `01` on battery), as captured on a VT9 PRO.
pub fn decode(r: &[u8]) -> Option<(i32, bool)> {
    (r.len() == REPORT_LEN && r[..2] == HEADER && (1..=100).contains(&r[6])).then(|| (r[6] as i32, r[5] & 0x02 != 0))
}

/// `(percent, charging)` from a VT3 Max Gen2 status report.
pub fn decode_status(r: &[u8]) -> Option<(i32, bool)> {
    if r.len() != STATUS_LEN || r[0] != STATUS_ID || r[7] > 2 || r[8] > 100 {
        return None;
    }
    // The receiver id alone is shared by other Rapoo firmware; the pid in the frame identifies
    // the mouse behind it (the capture has 17 46 = 0x4617).
    (u16::from_le_bytes([r[13], r[14]]) == VT3_MOUSE_PID).then_some((r[8] as i32, r[7] == 2))
}

/// VT3 and VT7 Max: (receiver, cable, name). Report `07` on the 19-byte FF00:0002 collection as Rapoo
/// Hub's VT_nrf54L decoder reads it, documented by the original C++ BatteryHub (GPL-3.0,
/// src/drivers/rapoo_protocol.h; #668, #851): low nibble of byte 1 = link (0..2), byte 7 = 1 on
/// battery or 2 charging, byte 8 = level. Only listened to.
const NORDIC: [(u16, u16, &str); 18] = [
    (0x1412, 0x4612, "Rapoo VT3"),
    (0x1416, 0x4616, "Rapoo VT7 Max"),
    (0x1410, 0x4610, "Rapoo VT0"),
    (0x1420, 0x4620, "Rapoo VT0 Max"),
    (0x1415, 0x4615, "Rapoo VT1"),
    (0x1444, 0x4644, "Rapoo VT1 Max"),
    (0x1422, 0x4622, "Rapoo VT2"),
    (0x1423, 0x4623, "Rapoo VT2 Max"),
    (0x1411, 0x4611, "Rapoo VT3S"),
    (0x1421, 0x4621, "Rapoo VT3S Max"),
    (0x1414, 0x4614, "Rapoo VT9"),
    (0x1418, 0x4618, "Rapoo VT9 Max"),
    (0x1466, 0x4666, "Rapoo VT9 V2"), // BatteryTray (MIT, passive_mice.rs); not tried here
    (0x1B06, 0x4B06, "Rapoo VT3 Max V2"),
    (0x1462, 0x4662, "Rapoo VT3 V2"), // #890, the reporter's frames
    (0x1464, 0x4664, "Rapoo VT3S V2"), // #647, frames captured live on the mouse
    (0x1460, 0x4660, "Rapoo mouse"), // #1078, the reporter's capture; bytes 13..14 name 4660
    // A 13-byte FF00:0002 with the same report; no cable id known (the original C++ BatteryHub 1.1.3,
    // from a report; not tried on hardware).
    (0x1214, 0x0000, "Rapoo mouse"),
];

/// `(percent, charging)` from a VT_nrf54L status report.
pub fn decode_nordic(r: &[u8]) -> Option<(i32, bool)> {
    (r.len() >= 9 && r[0] == STATUS_ID && r[1] & 0x0F <= 2 && matches!(r[7], 1 | 2) && (1..=100).contains(&r[8])).then(|| (r[8] as i32, r[7] == 2))
}

/// `(percent, charging)` from a VT7 Gen-2 status report.
pub fn decode_vt7(r: &[u8]) -> Option<(i32, bool)> {
    (r.len() >= 9 && r[0] == STATUS_ID && matches!(r[1] & 0xF0, 0x10 | 0x20) && (2..=100).contains(&r[8])).then(|| (r[8] as i32, r[7] & 0x02 != 0))
}

/// Battery level from a VT3SE input report on FF01:0001 (report ID included), 0..=100.
pub fn decode_vt3se(r: &[u8]) -> Option<i32> {
    (r.len() >= 3 && r[0] == VT3SE_STATUS && r[1] == VT3SE_SUBTYPE && r[2] <= 100).then(|| r[2] as i32)
}

fn listen<T>(c: &HidColl, ms: u64, parse: impl Fn(&[u8]) -> Option<T>) -> Option<T> {
    let d = HidDev::open_read_only(c)?;
    let end = Deadline::in_ms(ms);
    while !end.passed() {
        match d.read(end.left_ms()) {
            Some(r) => {
                if let Some(value) = parse(&r) {
                    return Some(value);
                }
            }
            None => sleep_ms(20), // timeout or read error: do not spin
        }
    }
    None
}

/// Asks a VT3SE for its level: one feature report out, one input report back.
fn read_vt3se(input: &HidColl, trigger: &HidColl, ms: u64) -> Option<i32> {
    let rx = HidDev::open_read_only(input).or_else(|| HidDev::open(input))?;
    let tx = HidDev::open_feature_only(trigger).or_else(|| HidDev::open(trigger))?;
    rx.flush();
    if !tx.set_feature(&TRIGGER) {
        return None;
    }
    let end = Deadline::in_ms(ms);
    while !end.passed() {
        if let Some(pct) = rx.read(end.left_ms()).and_then(|r| decode_vt3se(&r)) {
            return Some(pct);
        }
    }
    None
}

/// Pairs each input collection with the feature collection of the same interface (a dongle can
/// expose several), falling back to the only one when there is exactly one of each.
fn paired<'a>(inputs: &'a [HidColl], triggers: &'a [HidColl]) -> Vec<(&'a HidColl, &'a HidColl)> {
    if inputs.len() == 1 && triggers.len() == 1 {
        return vec![(&inputs[0], &triggers[0])];
    }
    let mut out = Vec::new();
    for input in inputs {
        let Some(ic) = container_of_interface(&input.path) else { continue };
        if let Some(trigger) = triggers.iter().find(|t| container_of_interface(&t.path).as_deref() == Some(ic.as_str())) {
            out.push((input, trigger));
        }
    }
    out
}

fn poll_all(ctx: &mut PollContext, quick: bool) {
    for (pid, name) in LISTENED {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0xFF00 && c.usage() == 0x0002 && c.in_len() as usize == REPORT_LEN);
        if let Some((percent, charging)) = colls.iter().find_map(|c| listen(c, LISTEN_MS, decode)) {
            ctx.add(
                DeviceStatus {
                    key: format!("rapoo:{}", hex4(pid).to_lowercase()),
                    name: name.into(),
                    kind: DeviceKind::Mouse,
                    via: "2.4 GHz receiver".into(),
                    hw: Some((VID, pid)),
                    grace_sec: 1800,
                    percent,
                    charging,
                    ..Default::default()
                },
                VID,
                pid,
            );
        }
    }
    if ctx.is_claimed(VID, VT3) {
        return;
    }
    let colls = ctx.find(VID, VT3, |c| c.page() == 0xFF00 && c.usage() == 0x0002 && c.in_len() as usize == STATUS_LEN);
    let window = if quick { STATUS_QUICK_MS } else { STATUS_LISTEN_MS };
    let Some((level, charging)) = colls.iter().find_map(|c| listen(c, window, decode_status)) else { return };
    ctx.add(
        DeviceStatus {
            key: format!("rapoo:{}", hex4(VT3).to_lowercase()),
            name: "Rapoo VT3 Max Gen2".into(),
            kind: DeviceKind::Mouse,
            via: "2.4 GHz receiver".into(),
            hw: Some((VID, VT3)),
            grace_sec: 1800,
            percent: level,
            charging,
            ..Default::default()
        },
        VID,
        VT3,
    );
}

/// A mouse that pushes report 07: cable first, and both connections are one mouse.
fn poll_pushed(ctx: &mut PollContext, quick: bool, (receiver, cable, name): (u16, u16, &str), decode: fn(&[u8]) -> Option<(i32, bool)>) {
    let window = if quick { STATUS_QUICK_MS } else { STATUS_LISTEN_MS };
    let key = format!("rapoo:{}", hex4(receiver).to_lowercase());
    for (pid, via) in [(cable, "USB cable"), (receiver, "2.4 GHz receiver")] {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        if ctx.out.iter().any(|o| o.key == key) {
            ctx.claim(VID, pid);
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0xFF00 && c.usage() == 0x0002 && c.in_len() >= 9);
        let Some((percent, charging)) = colls.iter().find_map(|c| listen(c, window, decode)) else { continue };
        let s = DeviceStatus {
            key: key.clone(),
            name: name.into(),
            kind: DeviceKind::Mouse,
            via: via.into(),
            hw: Some((VID, pid)),
            grace_sec: 1800,
            retry_on_silent_read: pid == receiver,
            percent,
            charging,
            ..Default::default()
        };
        ctx.add(s, VID, pid);
    }
}

fn poll_all_pushed(ctx: &mut PollContext, quick: bool) {
    poll_pushed(ctx, quick, (VT7_RECEIVER, VT7_CABLE, "Rapoo VT7"), decode_vt7);
    for model in NORDIC {
        poll_pushed(ctx, quick, model, decode_nordic);
    }
}

fn poll_vt3se(ctx: &mut PollContext, quick: bool) {
    if ctx.is_claimed(VID, VT3SE) {
        return;
    }
    let inputs = ctx.find(VID, VT3SE, |c| c.page() == 0xFF01 && c.usage() == 0x0001 && c.in_len() >= 8);
    let triggers = ctx.find(VID, VT3SE, |c| c.page() == 0xFF02 && c.usage() == 0x0001 && c.feat_len() == TRIGGER.len() as u16);
    let pairs = paired(&inputs, &triggers);
    if pairs.is_empty() {
        return;
    }
    let ms = if quick { VT3SE_QUICK_MS } else { VT3SE_REPLY_MS };
    let Some(percent) = pairs.iter().find_map(|(input, trigger)| read_vt3se(input, trigger, ms)) else { return };
    ctx.add(
        DeviceStatus {
            key: "rapoo:vt3se".into(),
            name: "Rapoo VT3SE".into(),
            kind: DeviceKind::Mouse,
            via: "2.4 GHz receiver".into(),
            hw: Some((VID, VT3SE)),
            grace_sec: 1800,
            percent,
            ..Default::default()
        },
        VID,
        VT3SE,
    );
}

/// Full poll: wait long enough for the VT3's idle heartbeat.
pub fn poll(ctx: &mut PollContext) {
    poll_all(ctx, false);
    poll_all_pushed(ctx, false);
    poll_vt3se(ctx, false);
}

/// Quick poll (offline / asleep devices): only a short listen, so the 10 s timer is not blocked.
pub fn poll_quick(ctx: &mut PollContext) {
    poll_all(ctx, true);
    poll_all_pushed(ctx, true);
    poll_vt3se(ctx, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(level: u8) -> [u8; REPORT_LEN] {
        [0xBB, 0xB0, 0x42, 0x40, 0x06, 0x01, level]
    }

    fn status(level: u8, charge: u8) -> [u8; STATUS_LEN] {
        let mut r = [0u8; STATUS_LEN];
        r.copy_from_slice(&[0x07, 0x20, 0x00, 0x20, 0x03, 0x20, 0x03, charge, level, 0x00, 0x03, 0x01, 0x01, 0x17, 0x46, 0x00, 0x00, 0x01, 0xB8]);
        r
    }

    #[test]
    fn captured_levels() {
        // Issue #374: Rapoo's software showed 21 % for this frame, and later 37 % for `.. 25`.
        assert_eq!(decode(&frame(21)), Some((21, false)));
        assert_eq!(decode(&frame(0x25)), Some((37, false)));
    }

    #[test]
    fn vt9_pro_charge_state_captured() {
        // Live on a VT9 PRO: 95 % on battery, charging at 96 %, 98 % again after unplugging.
        assert_eq!(decode(&[0xBB, 0xB0, 0x42, 0x40, 0x06, 0x01, 0x5F]), Some((95, false)));
        assert_eq!(decode(&[0xBB, 0xB0, 0x42, 0x40, 0x06, 0x02, 0x5F]), Some((95, true)));
        assert_eq!(decode(&[0xBB, 0xB0, 0x42, 0x40, 0x06, 0x01, 0x62]), Some((98, false)));
        // The VT9 Air shares the frame; its charge byte is assumed to mean the same.
        // VT9 Pro 4K (24AE:1601, #11): the maker's software showed 85 % for this frame.
        assert_eq!(decode(&[0xBB, 0xB0, 0x43, 0x20, 0x03, 0x01, 0x55]), Some((85, false)));
    }

    #[test]
    fn rejects_other_reports() {
        assert_eq!(decode(&[0xB0, 0x42]), None); // the shorter collection
        assert_eq!(decode(&[0xBB, 0xB0, 0x42, 0x40, 0x06, 0x01]), None); // truncated
        assert_eq!(decode(&frame(0)), None);
        assert_eq!(decode(&frame(101)), None);
        let mut r = frame(50);
        r[0] = 0xBA;
        assert_eq!(decode(&r), None);
        r = frame(50);
        r[1] = 0xB1;
        assert_eq!(decode(&r), None);
    }

    #[test]
    fn vt3_captured_frame() {
        // Issue #424: the owner's frame, captured at 76 % on a VT3 Max Gen2 / 2.4 GHz receiver.
        let captured = [0x07u8, 0x20, 0x00, 0x20, 0x03, 0x20, 0x03, 0x00, 0x4C, 0x00, 0x03, 0x01, 0x01, 0x17, 0x46, 0x00, 0x00, 0x01, 0xB8];
        assert_eq!(decode_status(&captured), Some((76, false)));
        assert_eq!(decode_status(&status(100, 2)), Some((100, true)));
        // A later comment on #424: a VT3 Max at 16 % on battery.
        let on_battery = [0x07u8, 0x20, 0x03, 0x40, 0x06, 0x40, 0x06, 0x01, 0x10, 0x00, 0x03, 0x81, 0x00, 0x17, 0x46, 0x00, 0x00, 0x03, 0xB0];
        assert_eq!(decode_status(&on_battery), Some((16, false)));
    }

    #[test]
    fn vt3_rejects_other_frames() {
        assert_eq!(decode_status(&frame(50)), None); // the VT9's 7-byte report
        let mut r = status(50, 0);
        r[0] = 0x06; // command report, not the status push
        assert_eq!(decode_status(&r), None);
        r = status(50, 0);
        r[7] = 0x03; // an unknown state
        assert_eq!(decode_status(&r), None);
        r = status(50, 0);
        r[8] = 101;
        assert_eq!(decode_status(&r), None);
        r = status(50, 0);
        r[14] = 0x00; // not the mouse we know
        assert_eq!(decode_status(&r), None);
        assert_eq!(decode_status(&status(50, 0)[..18]), None); // short read
    }

    #[test]
    fn vt7_reports() {
        assert_eq!(decode_vt7(&[7, 0x20, 0, 0, 0, 0, 0, 1, 64, 0, 0, 0, 0]), Some((64, false)));
        assert_eq!(decode_vt7(&[7, 0x10, 0, 0, 0, 0, 0, 2, 64]), Some((64, true)));
        assert_eq!(decode_vt7(&[7, 0x20, 0, 0, 0, 0, 0, 0, 1]), None); // placeholder
        assert_eq!(decode_vt7(&[7, 0x30, 0, 0, 0, 0, 0, 1, 64]), None); // unknown link
        assert_eq!(decode_vt7(&frame(50)), None);
    }

    #[test]
    fn nordic_reports() {
        assert_eq!(decode_nordic(&[7, 0x20, 0, 0, 0, 0, 0, 1, 64]), Some((64, false)));
        assert_eq!(decode_nordic(&[7, 0x02, 0, 0, 0, 0, 0, 2, 100]), Some((100, true)));
        assert_eq!(decode_nordic(&[7, 0x20, 0, 0, 0, 0, 0, 0, 64]), None); // state not valid
        assert_eq!(decode_nordic(&[7, 0x23, 0, 0, 0, 0, 0, 1, 64]), None); // unknown link
        assert_eq!(decode_nordic(&[7, 0x20, 0, 0, 0, 0, 0, 1, 101]), None);
        assert_eq!(decode_nordic(&frame(50)), None);
        // #890: a VT3 V2 at 100 % on 24AE:1462.
        let vt3v2 = [0x07, 0x20, 0x04, 0xF0, 0x0A, 0xF0, 0x0A, 0x01, 0x64, 0x00, 0x03, 0x01, 0x00, 0x62, 0x46, 0x01, 0x02, 0x02, 0xBB];
        assert_eq!(decode_nordic(&vt3v2), Some((100, false)));
    }

    #[test]
    fn vt3s_v2_captured_frames() {
        // #647: a VT3S V2 on 24AE:1464, captured live at 10 % on the 2.4 GHz receiver.
        let captured = [0x07u8, 0x20, 0x02, 0xB0, 0x04, 0xB0, 0x04, 0x01, 0x0A, 0x00, 0x03, 0x82, 0x00, 0x64, 0x46, 0x01, 0x02, 0x03, 0xB5];
        assert_eq!(decode_nordic(&captured), Some((10, false)));
        // Only the trailing counter differs between two frames a few seconds apart.
        let mut later = captured;
        later[18] = 0xB2;
        assert_eq!(decode_nordic(&later), Some((10, false)));
        // The unused counter must not turn a real reading into a rejection.
        later[18] = 0x00;
        assert_eq!(decode_nordic(&later), Some((10, false)));
    }

    #[test]
    fn vt3se_trigger_frame() {
        assert_eq!(TRIGGER, [0x00, 0x80, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x7E]);
        assert_eq!(0xFFu8.wrapping_sub(TRIGGER[1].wrapping_add(TRIGGER[2])), TRIGGER[8]);
    }

    #[test]
    fn vt3se_replies() {
        // Captured live: 06 56 61 00 00 00 00 00 -> 97 %.
        assert_eq!(decode_vt3se(&[0x06, 0x56, 0x61, 0, 0, 0, 0, 0]), Some(97));
        assert_eq!(decode_vt3se(&[0x06, 0x56, 0x00, 0, 0, 0, 0, 0]), Some(0));
        assert_eq!(decode_vt3se(&[0x06, 0x56, 0x64, 0, 0, 0, 0, 0]), Some(100));
    }

    #[test]
    fn vt3se_rejects_other_reports() {
        assert_eq!(decode_vt3se(&[0x06, 0x56, 0x65, 0, 0, 0, 0, 0]), None);
        assert_eq!(decode_vt3se(&[0x06, 0x55, 0x61, 0, 0, 0, 0, 0]), None);
        assert_eq!(decode_vt3se(&[0x05, 0x56, 0x61, 0, 0, 0, 0, 0]), None);
        assert_eq!(decode_vt3se(&[0x06, 0x56]), None);
        // A VT9 frame is not a VT3SE answer even though it also starts with a level byte.
        assert_eq!(decode_vt3se(&frame(50)), None);
    }
}
