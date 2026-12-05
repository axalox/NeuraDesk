//! AJAZZ AJ139 V2 MC mouse on its 2.4 GHz receiver (VID A8A5, PID 2255) or USB cable (A8A4:2255). The
//! product id is shared with other AJAZZ models on the same chip, so the mouse gets a generic name.
//! The VGN Dragonfly 3 Pro's receiver (391D:1A03) answers the same battery read on the same
//! collection, as tested on the mouse by PromiseTzZ (issue #272); it gets only that read.
//!
//! Protocol as documented by ajazz-aj139-macos (MIT, github.com/werquess/ajazz-aj139-macos,
//! PROTOCOL.md, "checked against a real device") and as used by the original C++ BatteryHub (GPL-3.0,
//! src/drivers/misc_mice.cpp); implemented here from those facts. Vendor collection FF01:0010,
//! unnumbered 64-byte output / input reports:
//!
//!   request  55 30 A5 2E 2E 00 ...    command 30 (battery), read (A5), checksum = low byte of the
//!                                     sum of bytes 4..63 (2E), length 2E
//!   reply    AA 30 .. .. .. .. .. .. LL PP    LL = level %, PP non-zero on USB power
//!
//! On receiver collections with 64-byte input/output reports, the F0 30 battery query is tried when
//! the existing query fails or gets no valid reply.
//! Only this read is sent; the configuration-write command and the Bluetooth OTA service are never
//! touched. A level of 0 from the receiver means the mouse is off or out of range.
//!
//! The AJ139P V3 MAX (A8A5:2266) on the same collection: a listen recording made while its AJAZZ app
//! ran shows the replies `AA 30 A5 0B 0A 01 01 01 LL PP` (91 %, then charging). A reply repeats the
//! request's bytes 1..7, so the request sent is `55 30 A5 0B 0A 01 01 01`; not confirmed on hardware
//! with this app.
//!
//! The Smailwolf RS6 (firmware FYA6-3311 V4.0.3) answers 100 % and no charging whatever its charge
//! is, also while off; its own app hides the battery for that reason. So the AJ139 receiver is first
//! asked whether the mouse is online (cmd ED, from PR #816), and a sleeping one is not read.
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::{Deadline, hex4};

const PID: u16 = 0x2255;
const RECEIVER_VID: u16 = 0xA8A5;
const CABLE_VID: u16 = 0xA8A4;
const PID_V3_MAX: u16 = 0x2266;
/// (VID, PID, cable, name)
const DEVICES: [(u16, u16, bool, &str); 4] = [
    (RECEIVER_VID, PID, false, "AJAZZ wireless mouse"),
    (CABLE_VID, PID, true, "AJAZZ wireless mouse"),
    (0x391D, 0x1A03, false, "VGN Dragonfly 3 Pro"),
    (RECEIVER_VID, PID_V3_MAX, false, "AJAZZ AJ139P V3 MAX"),
];
const CMD_BATTERY: u8 = 0x30;
const CMD_ONLINE: u8 = 0xED;
/// The online reply's state byte: 2 = awake, 1 = asleep or off, 0 = on the cable.
const ONLINE_ASLEEP: u8 = 1;
const WAIT_MS: u64 = 700;
/// A level that changes by more than this within one poll is a source switch or a misread, not a
/// battery that filled up in a minute. The cable can claim 100 % while the receiver still reports
/// the real level; switching between the two answers made the icon jump.
const MAX_JUMP: i32 = 12;
/// A big change is accepted once it has held for this long (a real charge over a longer gap).
const JUMP_SETTLE: Duration = Duration::from_secs(5 * 60);
/// Receiver readings kept to even out the level off the charger.
const WINDOW: usize = 12;
/// Older readings are dropped, but the last few always stay (long refresh intervals).
const WINDOW_AGE: Duration = Duration::from_secs(15 * 60);
const MIN_KEPT: usize = 3;
/// A rise this big is a charge, once a second reading confirms it.
const CHARGE_JUMP: i32 = 10;

/// The output report, report ID 0 first.
pub fn request() -> [u8; 65] {
    let mut r = [0u8; 65];
    let p = &mut r[1..];
    p[..5].copy_from_slice(&[0x55, CMD_BATTERY, 0xA5, 0x00, 0x2E]);
    p[3] = p[4..].iter().fold(0u8, |a, &x| a.wrapping_add(x));
    r
}

/// The AJ139P V3 MAX's battery request, report ID 0 first.
fn v3_request() -> [u8; 65] {
    let mut r = [0u8; 65];
    r[1..9].copy_from_slice(&[0x55, CMD_BATTERY, 0xA5, 0x0B, 0x0A, 0x01, 0x01, 0x01]);
    r
}

fn freq_request() -> [u8; 64] {
    let mut r = [0u8; 64];
    r[..8].copy_from_slice(&[0xF0, CMD_BATTERY, 0xA5, 0x0B, 0x2E, 0x01, 0x01, 0x01]);
    r
}

fn online_request() -> [u8; 64] {
    let mut r = [0u8; 64];
    r[..3].copy_from_slice(&[0xF0, CMD_ONLINE, 0x01]);
    r
}

/// Online reply F0 ED 01 SS: Some(state).
fn decode_online(r: &[u8]) -> Option<u8> {
    (r.len() >= 4 && r[..3] == [0xF0, CMD_ONLINE, 0x01]).then(|| r[3])
}

/// Asks whether the mouse is there; None when the receiver does not answer that question.
fn online(d: &HidDev) -> Option<u8> {
    if !d.write(&online_request()) {
        return None;
    }
    let end = Deadline::in_ms(WAIT_MS);
    while !end.passed() {
        if let Some(state) = d.read(end.left_ms()).and_then(|r| decode_online(&r)) {
            return Some(state);
        }
    }
    None
}

/// Battery reply (64 bytes, no report ID): Some((level, on USB power)).
pub fn decode(r: &[u8]) -> Option<(i32, bool)> {
    (r.len() >= 10 && r[0] == 0xAA && r[1] == CMD_BATTERY && r[8] <= 100).then(|| (r[8] as i32, r[9] != 0))
}

fn freq_checksum(r: &[u8]) -> u8 {
    r[4..].iter().fold(0u8, |a, &x| a.wrapping_add(x))
}

fn decode_freq_reply(r: &[u8]) -> Option<(i32, bool)> {
    if r.len() != 64
        || r[0] != 0xF0
        || r[1] != CMD_BATTERY
        || r[2] != 0xA5
        || r[3] != freq_checksum(r)
        || r[4] != 0x2E
        || r[5..8] != [0x01, 0x01, 0x01]
        || r[8] > 100
        || r[9] > 1
    {
        return None;
    }
    Some((r[8] as i32, r[9] == 1))
}

fn supported_collection(c: &HidColl) -> bool {
    let min_len = if c.vid == CABLE_VID { 65 } else { 64 };
    DEVICES.iter().any(|&(v, p, _, _)| c.vid == v && c.pid == p)
        && c.page() == 0xFF01
        && c.usage() == 0x0010
        && c.out_len() >= min_len
        && c.in_len() >= min_len
}

fn uses_freq_query(c: &HidColl, receiver: bool) -> bool {
    receiver && c.vid == RECEIVER_VID && c.pid == PID && c.page() == 0xFF01 && c.usage() == 0x0010 && c.out_len() == 64 && c.in_len() == 64
}

fn should_try_freq_query(eligible: bool, legacy_request_sent: bool, legacy_wait_expired: bool) -> bool {
    eligible && (!legacy_request_sent || legacy_wait_expired)
}

fn read(c: &HidColl, receiver: bool) -> Option<(i32, bool)> {
    let d = HidDev::open(c)?;
    d.flush();
    let f0_eligible = uses_freq_query(c, receiver);
    // Only an explicit "asleep" stops the read: other receivers need not answer this question.
    if f0_eligible && online(&d) == Some(ONLINE_ASLEEP) {
        return None;
    }
    let legacy_request_sent = d.write(&if c.pid == PID_V3_MAX { v3_request() } else { request() });
    let mut request_sent = legacy_request_sent;
    let mut freq_attempted = false;
    if should_try_freq_query(f0_eligible, legacy_request_sent, false) {
        freq_attempted = true;
        request_sent |= d.write(&freq_request());
    }
    if !request_sent {
        return None;
    }
    let mut end = Deadline::in_ms(WAIT_MS);
    loop {
        while !end.passed() {
            if let Some(r) = d.read(end.left_ms()) {
                if let Some(v) = decode(&r) {
                    return Some(v);
                }
                if let Some(v) = decode_freq_reply(&r) {
                    return Some(v);
                }
            }
        }
        if !freq_attempted && should_try_freq_query(f0_eligible, legacy_request_sent, true) {
            freq_attempted = true;
            if d.write(&freq_request()) {
                end = Deadline::in_ms(WAIT_MS);
                continue;
            }
        }
        break;
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Receiver,
    Cable,
}

impl Source {
    fn via(self) -> &'static str {
        match self {
            Self::Receiver => "2.4 GHz receiver",
            Self::Cable => "USB cable",
        }
    }
}

#[derive(Clone)]
struct Stable {
    level: i32,
    charging: bool,
    source: Source,
    /// Time of the last real reading: a big jump is only trusted after this was this old.
    at: Instant,
    /// The latest raw receiver readings, oldest first.
    recent: Vec<(Instant, i32)>,
}

/// The level to show for a new reading off the charger. An AJ139 V2 MC reports coarse steps, dips of
/// 3-20 points under load and an 80 % placeholder after waking, as measured by aj139-battery-tray
/// (MIT, github.com/DiogoSaraiva14/aj139-battery-tray). So the highest recent reading is shown and it
/// only goes down, unless the mouse was charged.
fn settle(recent: &mut Vec<(Instant, i32)>, shown: i32, level: i32, now: Instant) -> i32 {
    let high = shown + CHARGE_JUMP;
    let charged = level >= high && recent.last().is_some_and(|&(_, previous)| previous >= high);
    recent.push((now, level));
    while recent.len() > WINDOW || recent.len() > MIN_KEPT && now.duration_since(recent[0].0) > WINDOW_AGE {
        recent.remove(0);
    }
    if charged {
        recent.drain(..recent.len() - 2);
        return level;
    }
    let peak = recent.iter().map(|&(_, l)| l).max().unwrap_or(level);
    // Every recent reading above the shown level is a small top-up.
    let topped_up = recent.len() >= MIN_KEPT && recent.iter().all(|&(_, l)| l > shown);
    if peak < shown || topped_up { peak } else { shown }
}

static LAST: Mutex<Option<Stable>> = Mutex::new(None);

/// The cable and the 2.4 GHz receiver of AJ139 are the same mouse. Its cable answer can report
/// 100 % as soon as it is plugged in, even while the receiver reports the real level (e.g. 50 %).
/// The receiver is authoritative whenever it is plugged in; the cable only adds charging, and a
/// silent / zero receiver never replaces the last known level with the cable's 100 %. When only the
/// cable is present, implausible jumps are held until they have lasted a few minutes.
fn choose_reading(
    receiver_present: bool,
    cable_present: bool,
    receiver: Option<(i32, bool)>,
    cable: Option<(i32, bool)>,
    last: Option<Stable>,
) -> Option<Stable> {
    let now = Instant::now();
    if receiver_present {
        if let Some((level, power)) = receiver.filter(|(level, _)| *level > 0) {
            let charging = power || cable_present;
            let previous = last.filter(|s| !charging && s.source == Source::Receiver && s.level >= 0);
            let (level, recent) = match previous {
                Some(mut prev) => (settle(&mut prev.recent, prev.level, level, now), prev.recent),
                None => (level, vec![(now, level)]),
            };
            return Some(Stable { level, charging, source: Source::Receiver, at: now, recent });
        }
        // The receiver exists but the mouse is silent / off. With the cable in, keep showing the
        // last receiver level as charging; without a level yet, show an unknown level, not 100 %.
        if cable_present {
            if let Some(prev) = last.filter(|s| s.source == Source::Receiver && s.level >= 0) {
                return Some(Stable { charging: true, ..prev });
            }
            return Some(Stable { level: -1, charging: true, source: Source::Receiver, at: now, recent: Vec::new() });
        }
        return None;
    }
    let Some((level, power)) = cable else {
        return None;
    };
    let charging = power || cable_present;
    if let Some(prev) = last
        && (level - prev.level).abs() > MAX_JUMP
        && now.duration_since(prev.at) < JUMP_SETTLE
    {
        return Some(Stable { charging: prev.charging || charging, ..prev });
    }
    Some(Stable { level, charging, source: Source::Cable, at: now, recent: Vec::new() })
}

pub fn poll(ctx: &mut PollContext) {
    let mut receiver = None;
    let mut cable = None;
    let (mut receiver_present, mut cable_present) = (false, false);
    for (vid, pid, is_cable, name) in DEVICES {
        if ctx.is_claimed(vid, pid) {
            continue;
        }
        let colls = ctx.find(vid, pid, supported_collection);
        if colls.is_empty() {
            continue;
        }
        // Claim both ids even when no answer arrives: the other one, and the generic fallbacks,
        // must not report this mouse a second time.
        ctx.claim(vid, pid);
        let found = colls.iter().find_map(|c| read(c, !is_cable));
        if vid == RECEIVER_VID && pid == PID {
            receiver_present = true;
            receiver = found;
        } else if is_cable {
            cable_present = true;
            cable = found;
        } else {
            // A level of 0 means the mouse is off or out of range.
            let s = match found.filter(|&(level, _)| level > 0) {
                Some((level, power)) => DeviceStatus {
                    key: format!("ajazz139:{}:{}", hex4(vid), hex4(pid)),
                    name: name.into(),
                    kind: DeviceKind::Mouse,
                    via: "2.4 GHz receiver".into(),
                    hw: Some((vid, pid)),
                    grace_sec: 1800,
                    percent: level,
                    charging: power,
                    ..Default::default()
                },
                None => DeviceStatus {
                    key: format!("ajazz139:{}:{}", hex4(vid), hex4(pid)),
                    name: name.into(),
                    kind: DeviceKind::Mouse,
                    via: "2.4 GHz receiver".into(),
                    hw: Some((vid, pid)),
                    grace_sec: 1800,
                    connected: false,
                    ..Default::default()
                },
            };
            ctx.add(s, vid, pid);
        }
    }
    if receiver_present || cable_present {
        let cached = LAST.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let picked = choose_reading(receiver_present, cable_present, receiver, cable, cached);
        // A silent mouse (asleep or empty) keeps its remembered level for when the cable goes in.
        if picked.is_some() {
            LAST.lock().unwrap_or_else(|e| e.into_inner()).clone_from(&picked);
        }
        let hw = if receiver_present { (RECEIVER_VID, PID) } else { (CABLE_VID, PID) };
        let s = DeviceStatus {
            key: format!("ajazz139:{}:{}", hex4(RECEIVER_VID), hex4(PID)),
            name: "AJAZZ wireless mouse".into(),
            kind: DeviceKind::Mouse,
            via: picked.as_ref().map(|s| s.source.via()).unwrap_or(if receiver_present { "2.4 GHz receiver" } else { "USB cable" }).into(),
            hw: Some(hw),
            grace_sec: 1800,
            connected: picked.is_some(),
            percent: picked.as_ref().map(|s| s.level).unwrap_or(-1),
            measured_at: picked.as_ref().filter(|s| s.level >= 0).and_then(|s| crate::device::measurement_time(s.at)),
            charging: picked.as_ref().is_some_and(|s| s.charging),
            ..Default::default()
        };
        ctx.add(s, RECEIVER_VID, PID);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_frame() {
        assert_eq!(request()[..7], [0x00, 0x55, 0x30, 0xA5, 0x2E, 0x2E, 0x00]);
        assert!(request()[7..].iter().all(|&b| b == 0));
    }

    #[test]
    fn battery_reply() {
        let mut r = vec![0u8; 64];
        r[..3].copy_from_slice(&[0xAA, 0x30, 0xA5]);
        r[8] = 76;
        assert_eq!(decode(&r), Some((76, false)));
        r[9] = 1;
        assert_eq!(decode(&r), Some((76, true)));
    }

    #[test]
    fn v3_max() {
        assert_eq!(v3_request()[..10], [0x00, 0x55, 0x30, 0xA5, 0x0B, 0x0A, 0x01, 0x01, 0x01, 0x00]);
        // A reply from the recording of an AJ139P V3 MAX.
        let mut r = vec![0u8; 64];
        r[..10].copy_from_slice(&[0xAA, 0x30, 0xA5, 0x0B, 0x0A, 0x01, 0x01, 0x01, 0x5B, 0x01]);
        assert_eq!(decode(&r), Some((91, true)));
    }

    #[test]
    fn other_reports() {
        let mut r = vec![0u8; 64];
        r[..2].copy_from_slice(&[0xAA, 0xFA]);
        r[8] = 50;
        assert_eq!(decode(&r), None);
        r[1] = 0x30;
        r[8] = 0xFF;
        assert_eq!(decode(&r), None);
        assert_eq!(decode(&request()[1..]), None); // our own request read back
    }

    #[test]
    fn collection_size_boundary() {
        let mut c = HidColl { vid: RECEIVER_VID, pid: PID, usage_page: 0xFF01, usage_id: 0x0010, input_len: 64, output_len: 64, ..Default::default() };
        assert!(supported_collection(&c));

        c.input_len = 63;
        assert!(!supported_collection(&c));
        c.input_len = 64;
        c.output_len = 63;
        assert!(!supported_collection(&c));
    }

    #[test]
    fn cable_requires_65_byte_collection() {
        let mut c = HidColl { vid: CABLE_VID, pid: PID, usage_page: 0xFF01, usage_id: 0x0010, input_len: 64, output_len: 64, ..Default::default() };
        assert!(!supported_collection(&c));

        c.input_len = 65;
        c.output_len = 65;
        assert!(supported_collection(&c));
    }

    fn freq_reply(percent: u8, charging: u8) -> Vec<u8> {
        let mut r = vec![0u8; 64];
        r[..8].copy_from_slice(&[0xF0, 0x30, 0xA5, 0x00, 0x2E, 0x01, 0x01, 0x01]);
        r[8] = percent;
        r[9] = charging;
        r[3] = freq_checksum(&r);
        r
    }

    #[test]
    fn online_reply() {
        assert_eq!(&online_request()[..4], &[0xF0, 0xED, 0x01, 0x00]);
        assert_eq!(decode_online(&[0xF0, 0xED, 0x01, 0x02]), Some(2));
        assert_eq!(decode_online(&[0xF0, 0xED, 0x01, 0x01]), Some(ONLINE_ASLEEP));
        assert_eq!(decode_online(&[0xF0, 0x30, 0x01, 0x02]), None);
        assert_eq!(decode_online(&[0xF0, 0xED, 0x01]), None);
    }

    #[test]
    fn freq_request_frame() {
        let r = freq_request();
        assert_eq!(&r[..8], &[0xF0, 0x30, 0xA5, 0x0B, 0x2E, 0x01, 0x01, 0x01]);
        assert!(r[8..].iter().all(|&b| b == 0));
    }

    #[test]
    fn freq_battery_reply() {
        assert_eq!(decode_freq_reply(&freq_reply(100, 0)), Some((100, false)));
        assert_eq!(decode_freq_reply(&freq_reply(37, 1)), Some((37, true)));
    }

    #[test]
    fn freq_battery_reply_rejects_invalid_reports() {
        let mut r = freq_reply(50, 0);
        r[0] = 0xF1;
        assert_eq!(decode_freq_reply(&r), None);

        let mut r = freq_reply(50, 0);
        r[1] = 0x31;
        assert_eq!(decode_freq_reply(&r), None);

        let mut r = freq_reply(50, 0);
        r[2] = 0xA4;
        assert_eq!(decode_freq_reply(&r), None);

        let mut r = freq_reply(50, 0);
        r[4] = 0x2D;
        assert_eq!(decode_freq_reply(&r), None);

        assert_eq!(decode_freq_reply(&freq_reply(101, 0)), None);
        assert_eq!(decode_freq_reply(&freq_reply(50, 2)), None);
        assert_eq!(decode_freq_reply(&freq_reply(50, 0)[..63]), None);
    }

    #[test]
    fn freq_battery_reply_rejects_mismatched_response_fields() {
        for (index, value) in [(3, 0x94), (5, 0), (6, 0), (7, 0)] {
            let mut r = freq_reply(50, 0);
            r[index] = value;
            assert_eq!(decode_freq_reply(&r), None, "unexpected response field at byte {index}");
        }
    }

    #[test]
    fn f0_query_requires_receiver_64_byte_collection() {
        let mut c = HidColl { vid: RECEIVER_VID, pid: PID, usage_page: 0xFF01, usage_id: 0x0010, input_len: 64, output_len: 64, ..Default::default() };
        assert!(uses_freq_query(&c, true));
        assert!(!uses_freq_query(&c, false));

        c.vid = CABLE_VID;
        assert!(!uses_freq_query(&c, true));
        c.vid = RECEIVER_VID;
        c.input_len = 65;
        assert!(!uses_freq_query(&c, true));
        c.input_len = 64;
        c.output_len = 65;
        assert!(!uses_freq_query(&c, true));
        c.output_len = 64;
        c.pid = 0x2256;
        assert!(!uses_freq_query(&c, true));
        c.pid = PID;
        c.usage_page = 0xFF02;
        assert!(!uses_freq_query(&c, true));
        c.usage_page = 0xFF01;
        c.usage_id = 0x0011;
        assert!(!uses_freq_query(&c, true));
    }

    #[test]
    fn f0_receiver_keeps_generic_name() {
        let mut ctx = PollContext::default();
        ctx.colls.push(HidColl {
            path: String::new(),
            vid: RECEIVER_VID,
            pid: PID,
            usage_page: 0xFF01,
            usage_id: 0x0010,
            input_len: 64,
            output_len: 64,
            ..Default::default()
        });

        poll(&mut ctx);

        assert_eq!(ctx.out[0].name, "AJAZZ wireless mouse");
    }

    #[test]
    fn freq_fallback_waits_for_legacy_timeout() {
        assert!(should_try_freq_query(true, false, false));
        assert!(!should_try_freq_query(true, true, false));
        assert!(should_try_freq_query(true, true, true));
        assert!(!should_try_freq_query(false, true, true));
    }

    fn snapshot(s: Option<Stable>) -> Option<(i32, bool, Source)> {
        s.map(|s| (s.level, s.charging, s.source))
    }

    #[test]
    fn cable_does_not_overwrite_the_receiver_level() {
        // Plugged in: the cable reports 100 %, the receiver still reports the real 50 %.
        assert_eq!(
            snapshot(choose_reading(true, true, Some((50, false)), Some((100, true)), None)),
            Some((50, true, Source::Receiver))
        );
        // Only one connection present: keep its own level.
        assert_eq!(
            snapshot(choose_reading(true, false, Some((50, false)), None, None)),
            Some((50, false, Source::Receiver))
        );
        assert_eq!(
            snapshot(choose_reading(false, true, None, Some((76, true)), None)),
            Some((76, true, Source::Cable))
        );
        assert_eq!(snapshot(choose_reading(true, false, Some((0, false)), None, None)), None);
        assert_eq!(snapshot(choose_reading(false, false, None, None, None)), None);
    }

    #[test]
    fn a_silent_receiver_holds_its_last_level_instead_of_jumping_to_the_cable() {
        let prev = Stable { level: 50, charging: false, source: Source::Receiver, at: Instant::now(), recent: Vec::new() };
        assert_eq!(
            snapshot(choose_reading(true, true, Some((0, false)), Some((100, true)), Some(prev.clone()))),
            Some((50, true, Source::Receiver))
        );
        // With no level ever read, show an unknown level rather than the inflated cable 100 %.
        assert_eq!(
            snapshot(choose_reading(true, true, Some((0, false)), Some((100, true)), None)),
            Some((-1, true, Source::Receiver))
        );
    }

    #[test]
    fn a_sudden_change_from_the_cable_waits_a_few_minutes() {
        let prev = Stable { level: 40, charging: true, source: Source::Cable, at: Instant::now(), recent: Vec::new() };
        assert_eq!(
            snapshot(choose_reading(false, true, None, Some((100, true)), Some(prev.clone()))),
            Some((40, true, Source::Cable))
        );
        let old = Stable { at: Instant::now() - JUMP_SETTLE - Duration::from_secs(1), ..prev.clone() };
        assert_eq!(
            snapshot(choose_reading(false, true, None, Some((100, true)), Some(old))),
            Some((100, true, Source::Cable))
        );
        // Small changes are real charges and go through at once.
        let prev = Stable { at: Instant::now(), ..prev.clone() };
        assert_eq!(
            snapshot(choose_reading(false, true, None, Some((41, true)), Some(prev.clone()))),
            Some((41, true, Source::Cable))
        );
    }

    /// Feeds raw readings one refresh apart and returns the level shown after each.
    fn shown_levels(every: Duration, raw: &[i32]) -> Vec<i32> {
        let start = Instant::now();
        let mut recent = vec![(start, raw[0])];
        let mut shown = raw[0];
        let mut out = vec![shown];
        for (i, &level) in raw.iter().enumerate().skip(1) {
            shown = settle(&mut recent, shown, level, start + every * i as u32);
            out.push(shown);
        }
        out
    }

    const MINUTE: Duration = Duration::from_secs(60);

    #[test]
    fn dips_are_ignored_and_a_real_drop_shows_later() {
        let mut raw = vec![100, 80, 100];
        raw.extend([90; 12]);
        raw.extend([92, 80, 90]);
        let shown = shown_levels(MINUTE, &raw);
        assert_eq!(shown[..14], [100; 14]); // the dip and the first eleven 90s
        assert_eq!(shown[14..], [90; 4]); // then 90, which neither a 92 nor a dip moves
    }

    #[test]
    fn a_rise_needs_a_second_reading() {
        // One 80 after waking, on a mouse at 34 %.
        assert_eq!(shown_levels(MINUTE, &[34, 34, 80, 34]), [34; 4]);
        // Charged elsewhere.
        assert_eq!(shown_levels(MINUTE, &[34, 34, 80, 80, 80]), [34, 34, 34, 80, 80]);
        // Started during a dip.
        assert_eq!(shown_levels(MINUTE, &[70, 90, 90]), [70, 70, 90]);
    }

    #[test]
    fn a_long_refresh_interval_waits_for_three_readings() {
        let hour = Duration::from_secs(3600);
        assert_eq!(shown_levels(hour, &[90, 70, 80, 70]), [90, 90, 90, 80]);
    }

    #[test]
    fn charging_shows_the_raw_level() {
        let at = Instant::now();
        let prev = Stable { level: 80, charging: false, source: Source::Receiver, at, recent: vec![(at, 80)] };
        let next = choose_reading(true, false, Some((85, true)), None, Some(prev.clone()));
        assert_eq!(snapshot(next), Some((85, true, Source::Receiver)));
    }

    #[test]
    fn source_labels() {
        assert_eq!(Source::Receiver.via(), "2.4 GHz receiver");
        assert_eq!(Source::Cable.via(), "USB cable");
    }
}
