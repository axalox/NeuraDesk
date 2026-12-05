//! AULA, MCHOSE, Redragon and Cyberlynx wireless keyboards on "BY" 2.4 GHz receivers:
//! 3554:FA09 and 3554:FB40 (CompX, shared by several brands) and MCHOSE's 41E4:2001.
//!
//! Protocol as documented by Device-Battery-Info (github.com/PyFlat/Device-Battery-Info, PR 6),
//! womier-l65-linux (github.com/deepan-alve/womier-l65-linux, windows/l65w.ps1), sanshoku issue 36
//! (github.com/ushineko/sanshoku) and MCHOSE's M HUB web driver, as collected in the original C++
//! BatteryHub (GPL-3.0, src/drivers/aula.cpp); implemented here from those facts. The receiver's
//! vendor collection (usage page FF02 or FF04, usage 0002, 20-byte input and output reports):
//!
//!   request  13 4A PK 00 ... SS       PK 00 / 01 (alternated on resends), SS = sum of bytes 0..18
//!   reply    13 CC .. .. .. LL ST .. SS
//!            CC  4A, possibly with the top bit set
//!            LL  battery level 1..100
//!            ST  high nibble 1 = on the cable / charging (AULA: 01 on battery, 10 with the cable)
//!            SS  sum of bytes 0..18; MCHOSE firmware leaves it 00 in single-packet frames
//!            (byte 2 = 01, byte 3 = 00)
//!
//! The receiver also pushes unrelated 13 frames and can echo the request (all-zero payload); both
//! are skipped. A dozing keyboard leaves the first request unanswered, so it is resent every
//! 1.3 s within one 4 s deadline. The same receiver ids are used by keyboards that do not speak
//! this protocol (the Redragon K673 ignores it, and every request wakes it), so a receiver that has
//! never answered is asked less and less often once it has stayed silent for 5 minutes (5, 10, 20,
//! 40 minutes, then hourly). While a keyboard that has answered sleeps, the app shows it asleep
//! with its last level; it is then asked at most every ASLEEP_QUERY_EVERY. A request starts a
//! keyboard's sleep timer over (#954), so while nobody has used the PC for USER_AWAY a keyboard that
//! has answered isn't asked at all, and its last level is shown dimmed.
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{self, HidColl, HidDev};
use crate::util::{Deadline, hex4};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

/// 41E4:2004 is the receiver of the MCHOSE G98 V2 / G98 Pro (#933): the same request, read on both
/// in HaloBattery (#378 there) and FerrisPulse; not tried on hardware here.
/// 258A:01BB is a MCHOSE G98 Pro received on a SinoWealth-based dongle: it answers the same
/// getBattery frame on ff02:0002 (verified on hardware here: 83 %, flags 0x00, checksum ok).
const RECEIVERS: [(u16, u16); 5] = [
    (0x3554, 0xFA09),
    (0x3554, 0xFB40),
    (0x41E4, 0x2001),
    (0x41E4, 0x2004),
    (0x258A, 0x01BB),
];
const REPORT: u8 = 0x13;
const CMD_IDENTITY: u8 = 0x05;
const CMD_BATTERY: u8 = 0x4A;
const LEN: usize = 20;
/// Models the BY device-info reply names, on receivers that many keyboards share: ((VID, PID),
/// the receiver's USB product name, the reply's six model bytes, the keyboard's name).
const MODELS: [((u16, u16), &str, [u8; 6], &str); 2] = [
    ((0x41E4, 0x2001), "MCHOSE 2.4G Wireless", [0x03, 0, 0, 0, 0x03, 0x35], "MCHOSE G75 PRO V2"), // #892
    ((0x3554, 0xFA09), "2.4G Wireless Receiver", [0x03, 0, 0, 0, 0x03, 0x1A], "Cyberlynx RX75 Pro"), // #891
];
const IDENTITY_RETRY: Duration = Duration::from_secs(5 * 60);
const DEADLINE_MS: u64 = 4000;
const RESEND_MS: u64 = 1300;
const MISSES_BEFORE_BACKOFF: u32 = 3;
const BACKOFF_AFTER: Duration = Duration::from_secs(5 * 60);
const FIRST_BACKOFF: Duration = Duration::from_secs(5 * 60);
const MAX_BACKOFF: Duration = Duration::from_secs(60 * 60);
const ASLEEP_QUERY_EVERY: Duration = Duration::from_secs(60);
const USER_AWAY: Duration = Duration::from_secs(30);

/// Time since the last keyboard or mouse input; zero when Windows doesn't say.
pub(super) fn idle() -> Duration {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        if !GetLastInputInfo(&mut last).as_bool() {
            return Duration::ZERO;
        }
        Duration::from_millis(u64::from(GetTickCount().wrapping_sub(last.dwTime)))
    }
}

/// While the user is away, a keyboard that has answered isn't asked: Some(what is listed instead),
/// which is nothing for one that had already stopped answering.
fn left_alone(idle: Duration, last: Option<&DeviceStatus>, silent: bool) -> Option<Option<DeviceStatus>> {
    let last = last.filter(|_| idle >= USER_AWAY)?;
    Some((!silent).then(|| DeviceStatus { asleep: true, ..last.clone() }))
}

fn sum(b: &[u8]) -> u8 {
    b.iter().fold(0u8, |a, &x| a.wrapping_add(x))
}

pub fn request(packets: u8) -> [u8; LEN] {
    frame(CMD_BATTERY, packets)
}

fn frame(command: u8, packets: u8) -> [u8; LEN] {
    let mut r = [0u8; LEN];
    r[0] = REPORT;
    r[1] = command;
    r[2] = packets;
    r[LEN - 1] = sum(&r[..LEN - 1]);
    r
}

/// The BY device-info response carries six model bytes before the firmware fields.
fn decode_model(r: &[u8]) -> Option<[u8; 6]> {
    if r.len() != LEN || !r.starts_with(&[REPORT, CMD_IDENTITY, 1, 0]) || r[19] != sum(&r[..19]) {
        return None;
    }
    let model: [u8; 6] = r[5..11].try_into().ok()?;
    (model != [0; 6]).then_some(model)
}

/// Decodes one input report (report ID included): Some((level, charging)).
pub fn decode(r: &[u8]) -> Option<(i32, bool)> {
    if r.len() < LEN || r[0] != REPORT || r[1] & 0x7F != CMD_BATTERY {
        return None;
    }
    if r[4..LEN - 1].iter().all(|&b| b == 0) {
        return None; // echo of a request
    }
    let checksum = r[LEN - 1] == sum(&r[..LEN - 1]);
    let mchose = r[LEN - 1] == 0 && r[2] == 1 && r[3] == 0;
    if !checksum && !mchose {
        return None;
    }
    let level = r[5];
    if !(1..=100).contains(&level) {
        return None;
    }
    Some((level as i32, r[6] >> 4 == 1))
}

fn query(d: &HidDev) -> Option<(i32, bool)> {
    let end = Deadline::in_ms(DEADLINE_MS);
    let mut sent = 0u8;
    let mut next_send = Deadline::in_ms(0);
    d.flush();
    while !end.passed() {
        if next_send.passed() {
            if !d.write(&request(sent & 1)) {
                return None;
            }
            sent = sent.wrapping_add(1);
            next_send = Deadline::in_ms(RESEND_MS);
        }
        let wait = next_send.left_ms().min(end.left_ms()).max(1);
        let started = Instant::now();
        match d.read(wait) {
            Some(r) => {
                if let Some(v) = decode(&r) {
                    return Some(v);
                }
            }
            // An error returns at once (receiver unplugged); a timeout takes the full wait.
            None if started.elapsed().as_millis() + 20 < wait as u128 => return None,
            None => {}
        }
    }
    None
}

#[derive(Default)]
struct State {
    /// The last level read off the cable (or at full), and when.
    before: Option<(i32, u64)>,
    answered: bool,
    /// The last reading, and whether the keyboard has left a request unanswered since.
    last: Option<DeviceStatus>,
    silent: bool,
    misses: u32,
    backoffs: u32,
    first_miss: Option<Instant>,
    next_try: Option<Instant>,
    identity: Option<Identity>,
}

struct Identity {
    path: String,
    model: Option<[u8; 6]>,
    retry_at: Instant,
}

static STATE: Mutex<Option<HashMap<(u16, u16), State>>> = Mutex::new(None);

fn with<R>(id: (u16, u16), f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new).entry(id).or_default())
}

fn is_by_collection(c: &HidColl) -> bool {
    matches!(c.page(), 0xFF02 | 0xFF04) && c.usage() == 0x0002 && c.out_len() as usize >= LEN && c.in_len() as usize >= LEN
}

fn receiver_model(c: &HidColl, d: &HidDev, product: &str) -> Option<[u8; 6]> {
    let id = (c.vid, c.pid);
    if !MODELS.iter().any(|m| m.0 == id && product.trim().eq_ignore_ascii_case(m.1))
        || (c.iface, c.page(), c.in_len() as usize, c.out_len() as usize) != (1, 0xFF02, LEN, LEN)
    {
        return None;
    }
    let now = Instant::now();
    let identify = with(id, |s| {
        if s.identity.as_ref().is_some_and(|i| i.path == c.path && (i.model.is_some() || now < i.retry_at)) {
            return false;
        }
        s.identity = Some(Identity { path: c.path.clone(), model: None, retry_at: now + IDENTITY_RETRY });
        true
    });
    if identify && let Some(model) = d.ask(&frame(CMD_IDENTITY, 1), 400, decode_model) {
        with(id, |s| {
            if let Some(i) = s.identity.as_mut().filter(|i| i.path == c.path) {
                i.model = Some(model);
            }
        });
    }
    with(id, |s| s.identity.as_ref().filter(|i| i.path == c.path).and_then(|i| i.model))
}

fn name(product: &str, id: (u16, u16), model: Option<[u8; 6]>) -> String {
    if id == (0x258A, 0x01BB) {
        return "MCHOSE G98 Pro".into();
    }
    if let Some(m) = MODELS.iter().find(|m| m.0 == id && model == Some(m.2)) {
        return m.3.into();
    }
    let p = product.trim();
    let generic = p.is_empty() || p.contains("2.4G Wireless") || p.to_ascii_lowercase().contains("receiver");
    if !generic {
        p.to_string()
    } else if id.0 == 0x41E4 || p.contains("MCHOSE") {
        "MCHOSE wireless keyboard".into()
    } else {
        "AULA wireless keyboard".into()
    }
}

/// With the cable in, the level stays where it was when charging began (an F84 read 17 % for as long
/// as it was wired: the original C++ BatteryHub 1.1.3), so the one from before is shown next to the
/// bolt, and the reading again once it says full. (level, when it was read; -1 when none is known).
fn shown_level(level: i32, charging: bool, before: Option<(i32, u64)>) -> (i32, Option<u64>) {
    if !charging || level == 100 {
        return (level, None);
    }
    before.map_or((-1, None), |(level, at)| (level, Some(at)))
}

pub fn poll(ctx: &mut PollContext) {
    for (vid, pid) in RECEIVERS {
        let colls = ctx.find(vid, pid, is_by_collection);
        if !ctx.colls.iter().any(|c| c.vid == vid && c.pid == pid) {
            with((vid, pid), |s| *s = State::default()); // unplugged: start over
            continue;
        }
        if colls.is_empty() || ctx.is_claimed(vid, pid) {
            continue;
        }
        if let Some(shown) = with((vid, pid), |s| left_alone(idle(), s.last.as_ref(), s.silent)) {
            if let Some(s) = shown {
                ctx.add(s, vid, pid);
            }
            continue;
        }
        if with((vid, pid), |s| s.next_try.is_some_and(|t| Instant::now() < t)) {
            continue;
        }
        let found = colls.iter().find_map(|c| {
            let d = HidDev::open(c)?;
            let battery = query(&d)?;
            Some((c, d, battery))
        });
        let now = Instant::now();
        let Some((c, d, (level, charging))) = found else {
            with((vid, pid), |s| {
                if s.answered {
                    s.silent = true;
                    s.next_try = Some(now + ASLEEP_QUERY_EVERY);
                    return;
                }
                s.misses += 1;
                let first = *s.first_miss.get_or_insert(now);
                if s.misses >= MISSES_BEFORE_BACKOFF && now - first >= BACKOFF_AFTER {
                    let doublings = s.backoffs.min(4);
                    s.backoffs += 1;
                    s.next_try = Some(now + (FIRST_BACKOFF * (1 << doublings)).min(MAX_BACKOFF));
                }
            });
            // Not listed: a keyboard that answered before is shown asleep by the app.
            continue;
        };
        with((vid, pid), |s| {
            *s = State { answered: true, identity: s.identity.take(), before: s.before, ..Default::default() };
        });
        let product = hid::product_string(c);
        let model = receiver_model(c, &d, &product);
        let (percent, measured_at) = with((vid, pid), |s| {
            let shown = shown_level(level, charging, s.before);
            if !charging || level == 100 {
                s.before = Some((level, crate::history::now_secs()));
            }
            shown
        });
        let s = DeviceStatus {
            key: format!("aula:{}:{}", hex4(vid), hex4(pid)),
            name: name(&product, (vid, pid), model),
            kind: DeviceKind::Keyboard,
            via: "2.4 GHz receiver".into(),
            percent,
            measured_at,
            charging,
            hw: Some((vid, pid)),
            grace_sec: 1800,
            ..Default::default()
        };
        with((vid, pid), |st| {
            let measured_at = s.measured_at.or_else(|| Some(crate::history::now_secs()));
            st.last = Some(DeviceStatus { measured_at, ..s.clone() });
        });
        ctx.add(s, vid, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keyboard_is_left_alone_while_the_user_is_away() {
        let last = DeviceStatus { percent: 60, ..Default::default() };
        let away = USER_AWAY;
        assert!(left_alone(Duration::from_secs(1), Some(&last), false).is_none()); // in use: asked
        assert!(left_alone(away, None, false).is_none()); // never read: asked
        let shown = left_alone(away, Some(&last), false).unwrap().unwrap();
        assert_eq!((shown.percent, shown.asleep), (60, true));
        assert!(left_alone(away, Some(&last), true).unwrap().is_none()); // already silent
    }

    #[test]
    fn level_while_charging() {
        assert_eq!(shown_level(60, false, None), (60, None));
        assert_eq!(shown_level(17, true, Some((55, 9))), (55, Some(9)));
        assert_eq!(shown_level(17, true, None), (-1, None));
        assert_eq!(shown_level(100, true, Some((55, 9))), (100, None));
    }

    #[test]
    fn request_frame() {
        let r = request(0);
        assert_eq!(&r[..3], &[0x13, 0x4A, 0x00]);
        assert_eq!(r[19], 0x5D);
        assert_eq!(request(1)[19], 0x5E);
    }

    #[test]
    fn g75_pro_v2_model_and_battery_replies() {
        let product = "MCHOSE 2.4G Wireless";
        let id = (0x41E4, 0x2001);
        let identity = [0x13, 0x05, 1, 0, 0x0A, 3, 0, 0, 0, 3, 0x35, 1, 0, 0, 0, 0, 0, 0, 0, 0x5F];
        let battery = [0x13, 0x4A, 1, 0, 2, 0x55, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xB6];
        assert_eq!(decode_model(&identity), Some(MODELS[0].2));
        assert_eq!(decode(&battery), Some((85, false)));
        assert_eq!(name(product, id, decode_model(&identity)), "MCHOSE G75 PRO V2");
        assert_eq!(name(product, id, Some([0x03, 0, 0, 0, 0x01, 0x15])), "MCHOSE wireless keyboard");
        assert_eq!(name(product, id, None), "MCHOSE wireless keyboard");
    }

    #[test]
    fn rx75_pro_model_reply_names_only_that_keyboard() {
        let (product, id) = ("2.4G Wireless Receiver", (0x3554, 0xFA09));
        let mut response = [0x13, 0x05, 0x01, 0x00, 0x0A, 0x03, 0x00, 0x00, 0x00, 0x03, 0x1A, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x44];
        let model = decode_model(&response);
        assert_eq!(model, Some(MODELS[1].2));
        assert_eq!(name(product, id, model), "Cyberlynx RX75 Pro");
        assert_eq!(name("MCHOSE 2.4G Wireless", (0x41E4, 0x2001), model), "MCHOSE wireless keyboard");
        assert_eq!(decode_model(&frame(CMD_IDENTITY, 1)), None);
        response[10] = 0x35;
        assert_eq!(decode_model(&response), None); // checksum
        response[19] = 0x5F;
        assert_eq!(name(product, id, decode_model(&response)), "AULA wireless keyboard");
    }

    fn reply(cmd: u8, b2: u8, b3: u8, level: u8, state: u8, with_sum: bool) -> Vec<u8> {
        let mut r = vec![0u8; LEN];
        r[0] = 0x13;
        r[1] = cmd;
        r[2] = b2;
        r[3] = b3;
        r[5] = level;
        r[6] = state;
        if with_sum {
            r[19] = sum(&r[..19]);
        }
        r
    }

    #[test]
    fn replies() {
        // AULA: 01 on battery, 10 with the cable in.
        assert_eq!(decode(&reply(0x4A, 0x00, 0x00, 76, 0x01, true)), Some((76, false)));
        assert_eq!(decode(&reply(0xCA, 0x00, 0x00, 54, 0x10, true)), Some((54, true)));
        // MCHOSE single-packet frame with the trailer left at 0.
        assert_eq!(decode(&reply(0x4A, 0x01, 0x00, 90, 0x00, false)), Some((90, false)));
    }

    #[test]
    fn not_replies() {
        assert_eq!(decode(&request(0)), None); // echo
        assert_eq!(decode(&reply(0x0A, 0x00, 0x00, 50, 0x01, true)), None); // pushed status frame
        assert_eq!(decode(&reply(0x4A, 0x00, 0x00, 50, 0x01, false)), None); // bad checksum
        assert_eq!(decode(&reply(0x4A, 0x00, 0x00, 0, 0x01, true)), None); // no level
        assert_eq!(decode(&reply(0x4A, 0x00, 0x00, 150, 0x01, true)), None);
        assert_eq!(decode(&[0x13, 0x4A, 0x00]), None);
    }
}
