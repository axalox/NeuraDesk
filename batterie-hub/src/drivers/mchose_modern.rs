//! MCHOSE's newer (Nordic) mice on VID 3837: the K7 V2 Ultra+ on its receiver 3837:1014 or USB cable
//! 3837:4028, and the other receivers M HUB groups with it (1018, e.g. the A7 V3 Ultra+; 1016, 102C,
//! 102D). The older Realtek receivers on this VID (1001, 100A..100C, 1012) are mchose.rs's.
//!
//! Protocol from MCHOSE's own M HUB web driver (readDeviceInfo, command 0x0900) as documented by
//! MchoseBatteryTray (MIT, github.com/HifumiDaisuki01/MchoseBatteryTray, PROTOCOL.md) and the original
//! C++ BatteryHub (GPL-3.0, src/drivers/mchose_modern.cpp: verified on the K7 V2 Ultra+ receiver and
//! cable; the other receiver ids are M HUB's newMouseWirelessPids); implemented here from those facts.
//! Vendor collection FF01:0001 (64-byte input / output report 4D):
//!
//!   request  4D 01 01 00 00 09 00 00 XX           read (01), length 0, command 0x0900 (LE),
//!                                                 XX = xor of bytes 2..7
//!   reply    4D 01 FF LL 00 09 BB QQ <LL data> XX XX = xor of bytes 2..7+LL
//!            data[0..1] = 3837 (LE), [10] link (0 none, 1 cable, 2 receiver), [11] 1 = charging,
//!            [12] level %
//!
//! With the mouse off the receiver answers with a short frame (LL = 1, FF): shown as disconnected.
//! Only this read is sent; nothing is written to the mouse.
//!
//! A request restarts the mouse's sleep timer (the same as the BY keyboards, #954): with the mouse
//! kept awake the display never turns off after Win+L. So while nobody has used the PC for
//! USER_AWAY, a receiver that has answered is not asked, and its last level is shown dimmed.
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{self, HidColl, HidDev};
use crate::util::{Deadline, hex4, sleep_ms};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

const VID: u16 = 0x3837;
/// 101C / 101D (V7 Pro): the same frame in battery-hub's table of M HUB's newer mice.
const RECEIVERS: [u16; 7] = [0x1014, 0x1018, 0x1016, 0x102C, 0x102D, 0x101C, 0x101D];
const CABLE: u16 = 0x4028;
const REPORT: u8 = 0x4D;
const CMD_INFO: u16 = 0x0900;
const DATA: usize = 8;

/// These receivers report dock charging through the existing device-info read.
/// They stay plugged in when charging starts, so Windows sends no device-change event.
pub fn is_receiver(vid: u16, pid: u16) -> bool {
    vid == VID && RECEIVERS.contains(&pid)
}

fn xor(b: &[u8], from: usize, to: usize) -> u8 {
    b[from..=to].iter().fold(0, |a, &x| a ^ x)
}

pub fn request() -> [u8; 64] {
    let mut r = [0u8; 64];
    r[..6].copy_from_slice(&[REPORT, 0x01, 0x01, 0x00, (CMD_INFO & 0xFF) as u8, (CMD_INFO >> 8) as u8]);
    r[DATA] = xor(&r, 2, 7);
    r
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Info {
    /// Level, charging.
    Battery(i32, bool),
    /// The receiver answered, but no mouse is linked.
    NotLinked,
}

/// Decodes one input report (report ID included) as the reply to the device-info read.
pub fn decode(r: &[u8]) -> Option<Info> {
    if r.len() < DATA + 2 || r[0] != REPORT || u16::from_le_bytes([r[4], r[5]]) != CMD_INFO {
        return None;
    }
    let len = r[3] as usize;
    if DATA + len >= r.len() {
        return None;
    }
    if len < 14 {
        // Header only, FF in place of the model id: the mouse is off or asleep. Our own request
        // read back (length 0) is not an answer.
        return (len == 1 && r[DATA] == 0xFF).then_some(Info::NotLinked);
    }
    if r[DATA + len] != xor(r, 2, 7 + len) || u16::from_le_bytes([r[DATA], r[DATA + 1]]) != VID {
        return None;
    }
    if r[DATA + 10] == 0 {
        return Some(Info::NotLinked);
    }
    (r[DATA + 12] <= 100).then(|| Info::Battery(r[DATA + 12] as i32, r[DATA + 11] == 1))
}

fn read(c: &HidColl) -> Option<Info> {
    let d = HidDev::open(c)?;
    d.flush();
    let end = Deadline::in_ms(1000);
    for attempt in 0..3 {
        if attempt > 0 {
            if end.left_ms() <= 150 {
                break;
            }
            sleep_ms(150);
        }
        if !d.write_timeout(&request(), 250) {
            continue;
        }
        let reply = Deadline::in_ms(250.min(end.left_ms() as u64));
        while !reply.passed() {
            if let Some(info) = d.read(reply.left_ms()).and_then(|r| decode(&r)) {
                return Some(info);
            }
        }
    }
    None
}

/// A request restarts the mouse's sleep timer over (#954): while nobody has used the PC for this
/// long, a receiver that has answered is not asked and its last level is shown dimmed.
const USER_AWAY: Duration = Duration::from_secs(30);

/// Time since the last keyboard or mouse input; zero when Windows doesn't say.
fn idle() -> Duration {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        if !GetLastInputInfo(&mut last).as_bool() {
            return Duration::ZERO;
        }
        Duration::from_millis(u64::from(GetTickCount().wrapping_sub(last.dwTime)))
    }
}

#[derive(Default)]
struct State {
    /// The last status shown for the receiver, kept while the user is away.
    last: Option<DeviceStatus>,
}

static STATE: Mutex<Option<HashMap<u16, State>>> = Mutex::new(None);

fn with<R>(pid: u16, f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new).entry(pid).or_default())
}

/// Some(status) to show without asking while the user is away; None when the receiver may be asked.
fn left_alone(idle: Duration, last: Option<&DeviceStatus>) -> Option<DeviceStatus> {
    let last = last.filter(|_| idle >= USER_AWAY)?;
    Some(DeviceStatus { asleep: true, ..last.clone() })
}

/// K87 V3 keyboard receiver (#273): the same device-info read on FF80:0001, as the original C++
/// BatteryHub does it (GPL-3.0, src/drivers/mchose_modern.cpp), at most every KEYBOARD_EVERY.
const K87: u16 = 0x1015;
const KEYBOARD_EVERY: Duration = Duration::from_secs(3 * 60);
static K87_LAST: Mutex<Option<(Instant, Option<Info>)>> = Mutex::new(None);

/// A keyboard reply: as decode(), but its data block is longer and starts `37 38 23 20`.
pub fn decode_keyboard(r: &[u8]) -> Option<Info> {
    let info = decode(r)?;
    let len = r[3] as usize;
    let keyboard = len >= 20 && r[DATA + 2..DATA + 4] == [0x23, 0x20];
    (len == 1 || keyboard).then_some(info)
}

fn poll_k87(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, K87) {
        return;
    }
    let mut colls = ctx.find(VID, K87, |c| c.page() == 0xFF80 && c.usage() == 0x0001 && c.in_len() == 64 && c.out_len() == 64);
    colls.retain(|c| !crate::drivers::mchose_qhw::reads(&hid::product_string(c)));
    let Some(first) = colls.first() else { return };
    let mut last = K87_LAST.lock().unwrap_or_else(|e| e.into_inner());
    let (at, info) = match &*last {
        Some((at, info)) if at.elapsed() < KEYBOARD_EVERY => (*at, info.clone()),
        _ => {
            let info = colls.iter().find_map(|c| {
                let d = HidDev::open(c)?;
                d.ask(&request(), 1000, decode_keyboard)
            });
            let at = Instant::now();
            *last = Some((at, info.clone()));
            (at, info)
        }
    };
    let name = hid::product_string(first);
    let name = name.trim().trim_end_matches(" 2.4G");
    let base = DeviceStatus {
        key: format!("mchose:3837:{}", hex4(K87)),
        name: if name.is_empty() { "MCHOSE K87 V3".into() } else { name.to_string() },
        kind: DeviceKind::Keyboard,
        via: "2.4 GHz receiver".into(),
        hw: Some((VID, K87)),
        grace_sec: 1800,
        ..Default::default()
    };
    let s = match info {
        Some(Info::Battery(percent, charging)) => DeviceStatus { percent, charging, measured_at: crate::device::measurement_time(at), ..base },
        _ => DeviceStatus { asleep: true, ..base },
    };
    ctx.add(s, VID, K87);
}

pub fn poll(ctx: &mut PollContext) {
    poll_k87(ctx);
    for pid in RECEIVERS.into_iter().chain([CABLE]) {
        if !ctx.colls.iter().any(|c| c.vid == VID && c.pid == pid) {
            with(pid, |s| *s = State::default()); // unplugged: start over
            continue;
        }
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0xFF01 && c.usage() == 0x0001 && c.in_len() == 64 && c.out_len() == 64);
        if colls.is_empty() {
            continue;
        }
        // Only the wireless receivers sleep; a cable is asked as before.
        if pid != CABLE
            && let Some(s) = with(pid, |st| left_alone(idle(), st.last.as_ref()))
        {
            ctx.add(s, VID, pid);
            continue;
        }
        let Some((c, info)) = colls.iter().find_map(|c| read(c).map(|i| (c, i))) else { continue };
        let name = hid::product_string(c);
        let name = name.trim();
        let cable = pid == CABLE;
        let base = DeviceStatus {
            key: format!("mchose:3837:{}", hex4(pid)),
            name: if name.is_empty() { "MCHOSE mouse".into() } else { name.to_string() },
            kind: DeviceKind::Mouse,
            via: if cable { "USB cable" } else { "2.4 GHz receiver" }.into(),
            hw: Some((VID, pid)),
            grace_sec: 1800,
            ..Default::default()
        };
        let s = match info {
            Info::Battery(level, charging) => DeviceStatus { percent: level, charging: charging || cable, ..base },
            Info::NotLinked => DeviceStatus { connected: false, ..base },
        };
        if !cable {
            with(pid, |st| st.last = Some(s.clone()));
        }
        ctx.add(s, VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A device-info reply with the given data block, checksum filled in.
    fn reply(data: &[u8]) -> Vec<u8> {
        let mut f = vec![0u8; 64];
        f[..8].copy_from_slice(&[REPORT, 0x01, 0x01, data.len() as u8, 0x00, 0x09, 0x00, 0x00]);
        f[DATA..DATA + data.len()].copy_from_slice(data);
        f[DATA + data.len()] = xor(&f, 2, 7 + data.len());
        f
    }

    fn info(link: u8, charging: u8, level: u8) -> Vec<u8> {
        let mut d = vec![0u8; 14];
        d[..4].copy_from_slice(&[0x37, 0x38, 0x23, 0x20]);
        d[10] = link;
        d[11] = charging;
        d[12] = level;
        reply(&d)
    }

    #[test]
    fn a_receiver_is_left_alone_while_the_user_is_away() {
        let last = DeviceStatus { percent: 60, ..Default::default() };
        assert!(left_alone(Duration::from_secs(1), Some(&last)).is_none()); // in use: asked
        assert!(left_alone(USER_AWAY, None).is_none()); // never read: asked
        let shown = left_alone(USER_AWAY, Some(&last)).unwrap();
        assert_eq!((shown.percent, shown.asleep), (60, true));
    }

    #[test]
    fn request_frame() {
        // xor(01 00 00 09 00 00) = 08
        assert_eq!(request()[..9], [0x4D, 0x01, 0x01, 0x00, 0x00, 0x09, 0x00, 0x00, 0x08]);
    }

    #[test]
    fn battery() {
        // The original's K7 V2 Ultra+ readings: 29 % on the receiver, 25 % charging on the cable.
        assert_eq!(decode(&info(2, 0, 29)), Some(Info::Battery(29, false)));
        assert_eq!(decode(&info(1, 1, 25)), Some(Info::Battery(25, true)));
    }

    #[test]
    fn not_linked() {
        assert_eq!(decode(&reply(&[0xFF])), Some(Info::NotLinked));
        assert_eq!(decode(&info(0, 0, 0)), Some(Info::NotLinked));
    }

    #[test]
    fn rejected() {
        assert_eq!(decode(&request()), None); // echo
        let mut bad = info(2, 0, 50);
        bad[DATA + 14] ^= 1;
        assert_eq!(decode(&bad), None); // checksum
        assert_eq!(decode(&info(2, 0, 101)), None);
        let mut other = info(2, 0, 50);
        other[5] = 0x0A;
        assert_eq!(decode(&other), None); // other command
    }
}
