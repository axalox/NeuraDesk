//! Logitech G435 LIGHTSPEED headset, on both of its 2.4 GHz dongles.
//!
//! `046D:0ADF` (newer dongle): not HID++ - the dongle's vendor collection FF00:0001 (unnumbered
//! 64-byte reports) carries CRC-16 framed messages, and "PA" commands inside them reach the
//! headset's radio chip. Protocol from g435-battery-percentage (MIT,
//! github.com/portyporty/g435-battery-percentage, a tray app made from a capture on this headset),
//! as also used by TaskbarVitals (GPL-3.0, github.com/symNistaken/TaskbarVitals,
//! src/drivers/logitech_g435_0adf.cpp, where it was checked on hardware that a read does not
//! interrupt audio or the microphone); implemented here from those facts. Read every minute while
//! the headset answers, so charging shows up promptly; no reply means the headset is off or out of
//! range, and those reads back off to 15 minutes so they do not keep a sleeping headset awake.
//!
//! `046D:0ACB` (older dongle): no CRC framing and no FF00 collection - the battery is readable
//! only through the dongle's bootloader bridge on the vendor collection FFC0, report 6: enter
//! (06 01 03), "PA" commands wrapped in 06 04 03 <len16>, replies read back as feature report 6,
//! leave (06 08 03). Protocol from logitech-g435-battery (MIT,
//! github.com/deddroid/logitech-g435-battery), verified on this dongle. While the bridge is up
//! the dongle's own audio stops (~0.6 s per session), so a session is attempted only while the
//! dongle's playback *and* microphone are silent (WASAPI peak meters, checked right before it);
//! when they are not, the last known level keeps showing and the next chance is taken a minute
//! later. GET_BATTERY is never a session's first command: dongles still in "remote mode 0"
//! answer it with a junk voltage, and the reference reports the dongle hanging outright unless a
//! wireless command went first - the connect status runs first, and the mode is switched to 1
//! only when the first battery answer is implausible. Read at most every minute while the headset
//! answers and audio is silent; when it is off, back off to 15 minutes. The dongle stays hidden
//! from the rest of the driver chain (NEVER_TOUCH in device.rs); it is reached through
//! `device::colls_of`, which is what keeps other drivers from probing it. The known protocols
//! report voltage but no verified charging state. A clear rise can be shown as an estimate.
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev, WriteStatus};
use crate::util::Deadline;

const VID: u16 = 0x046D;
const PID_ADF: u16 = 0x0ADF;
const PID_ACB: u16 = 0x0ACB;
pub(crate) const ACB_PRODUCT: (u16, u16) = (VID, PID_ACB);
const CAT_OTA: u8 = 0x06;
const CAT_WIRELESS: u8 = 0x0E;
const GET_MODE: u8 = 0xE0;
const SET_MODE: u8 = 0xE1;
/// An answering headset's battery level is read at most once per minute.
const QUERY_EVERY: Duration = Duration::from_secs(60);
const ACB_QUERY_EVERY: Duration = QUERY_EVERY;
/// A headset that does not answer is left alone for this long. Polling it every minute kept a
/// sleeping G435 awake (#399), so "off" now means a real backoff.
const OFF_QUERY_EVERY: Duration = Duration::from_secs(15 * 60);
/// After a read blocked by audio (or a failed one) the next try waits at least this long.
const ACB_RETRY: Duration = Duration::from_secs(60);
const MIN_RISE_MV: i32 = 10;
const MAX_CHARGE_SAMPLE_GAP: Duration = Duration::from_secs(3 * 60);

#[derive(Default)]
struct ChargeEstimate {
    last: Option<(Instant, i32)>,
    estimated_at: Option<Instant>,
}

impl ChargeEstimate {
    fn observe(&mut self, at: Instant, mv: i32) {
        let previous = self.last.replace((at, mv));
        let Some((before, previous_mv)) = previous else { return };
        let rise = mv - previous_mv;
        if at.saturating_duration_since(before) >= MAX_CHARGE_SAMPLE_GAP || rise <= -MIN_RISE_MV {
            self.estimated_at = None;
        } else if rise >= MIN_RISE_MV {
            self.estimated_at = Some(at);
        }
    }

    fn active(&self, now: Instant) -> bool {
        self.estimated_at.is_some_and(|at| now.saturating_duration_since(at) < MAX_CHARGE_SAMPLE_GAP)
    }
}

/// Session init from the capture (OTA IOCTL_READ_MAX_LEN, sequence 1 inside).
const SESSION_INIT: [u8; 19] = [0x50, 0x41, 0x06, 0x01, 0x0D, 0x00, 0x25, 0x34, 0x12, 0x5A, 0x5A, 0x01, 0x00, 0x00, 0x00, 0xF0, 0x00, 0x00, 0x00];

fn dbg(msg: &str) {
    static ON: OnceLock<bool> = OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("BATTERYHUB_G435_DEBUG").is_some()) {
        eprintln!("[g435] {msg}");
    }
}

/// CRC-16/XMODEM (poly 1021, init 0).
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}

/// One 64-byte frame.
pub fn frame(cmd: u8, body: &[u8]) -> [u8; 64] {
    let mut f = [0u8; 64];
    f[0] = cmd;
    f[1] = body.len() as u8;
    let n = body.len().min(60);
    f[4..4 + n].copy_from_slice(&body[..n]);
    let crc = crc16(&f);
    f[2] = (crc & 0xFF) as u8;
    f[3] = (crc >> 8) as u8;
    f
}

pub fn pa(category: u8, seq: u8, len: u8, payload: &[u8]) -> Vec<u8> {
    let mut v = vec![0x50, 0x41, category, seq, len];
    v.extend_from_slice(payload);
    v
}

/// Battery voltage from a GET_BATTERY reply; None when absent or not a plausible Li-Po voltage.
pub fn parse_mv(r: &[u8]) -> Option<i32> {
    r.windows(8).find_map(|w| {
        (w[0] == 0x00 && w[1] == 0x07 && w[2] == 0x00 && w[3] == 0x06 && w[5] == 0x00)
            .then(|| w[6] as i32 | (w[7] as i32) << 8)
            .filter(|mv| (2500..=4500).contains(mv))
    })
}

/// Voltage -> % (g435-battery-percentage's curve), piecewise linear.
pub fn percent(mv: i32) -> i32 {
    const V: [i32; 16] = [4200, 4150, 4100, 4050, 4000, 3950, 3900, 3850, 3800, 3750, 3700, 3650, 3600, 3550, 3500, 3400];
    const P: [i32; 16] = [100, 95, 90, 85, 80, 75, 70, 62, 55, 45, 35, 25, 15, 10, 5, 0];
    if mv >= V[0] {
        return 100;
    }
    for i in 1..16 {
        if mv >= V[i] {
            return P[i] + ((P[i - 1] - P[i]) * (mv - V[i]) + (V[i - 1] - V[i]) / 2) / (V[i - 1] - V[i]);
        }
    }
    0
}

pub fn poll(ctx: &mut PollContext) {
    poll_adf(ctx);
    poll_acb(ctx);
}

fn battery_status(base: DeviceStatus, mv: i32, measured_at: Option<u64>) -> DeviceStatus {
    DeviceStatus {
        percent: percent(mv),
        measured_at,
        millivolts: mv,
        ..base
    }
}

// =========================== newer dongle: 046D:0ADF ===========================

/// Sends one frame (report id 0 first) and reads for `wait_ms`; with `want_mv`, stops at a battery reply.
fn transact(d: &HidDev, cmd: u8, body: &[u8], wait_ms: u64, want_mv: bool) -> Option<Option<i32>> {
    let f = frame(cmd, body);
    let mut out = Vec::with_capacity(65);
    out.push(0x00);
    out.extend_from_slice(&f);
    d.flush();
    if !d.write(&out) {
        return None;
    }
    let end = Deadline::in_ms(wait_ms);
    while !end.passed() {
        if let Some(r) = d.read(end.left_ms())
            && want_mv
            && let Some(mv) = parse_mv(&r)
        {
            return Some(Some(mv));
        }
    }
    Some(None)
}

fn read_mv(c: &HidColl) -> Option<Option<i32>> {
    let d = HidDev::open(c)?;
    transact(&d, 0x84, &[0x01], 50, false)?;
    let mut seq: u8 = 2;
    let mut next = |cat: u8, len: u8, payload: &[u8]| {
        let cmd = pa(cat, seq, len, payload);
        seq = seq % 127 + 1;
        cmd
    };
    let steps = (|| {
        transact(&d, 0x85, &[0x01], 50, false)?;
        transact(&d, 0x80, &SESSION_INIT, 450, false)?;
        transact(&d, 0x80, &next(CAT_WIRELESS, 1, &[GET_MODE]), 120, false)?;
        transact(&d, 0x80, &next(CAT_WIRELESS, 2, &[SET_MODE, 0x01]), 120, false)?;
        transact(&d, 0x80, &next(CAT_WIRELESS, 1, &[GET_MODE]), 120, false)?;
        transact(&d, 0x80, &next(CAT_OTA, 1, &[0x00, 0x31]), 250, true)
    })();
    // The session is always closed once it was opened.
    let _ = transact(&d, 0x85, &[0x02], 50, false);
    Some(steps.flatten())
}

#[derive(Default)]
struct AdfState {
    at: Option<Instant>,
    mv: Option<i32>,
    charge: ChargeEstimate,
}

static LAST_ADF: LazyLock<Mutex<AdfState>> = LazyLock::new(|| Mutex::new(AdfState::default()));

pub(crate) fn poll_adf(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID_ADF) {
        return;
    }
    let colls = ctx.find(VID, PID_ADF, |c| c.page() == 0xFF00 && c.usage() == 0x0001 && c.in_len() == 65 && c.out_len() == 65);
    let mut state = LAST_ADF.lock().unwrap_or_else(|e| e.into_inner());
    if colls.is_empty() {
        *state = AdfState::default();
        return;
    }
    let interval = if state.mv.is_some() { QUERY_EVERY } else { OFF_QUERY_EVERY };
    if !state.at.is_some_and(|at| at.elapsed() < interval) {
        let Some(mv) = colls.iter().find_map(read_mv) else {
            state.charge = ChargeEstimate::default();
            return;
        };
        let at = Instant::now();
        state.at = Some(at);
        state.mv = mv;
        if let Some(mv) = mv {
            state.charge.observe(at, mv);
        } else {
            state.charge = ChargeEstimate::default();
        }
    }
    let (mv, measured_at, charging_estimated) =
        (state.mv, state.at.and_then(crate::device::measurement_time), state.charge.active(Instant::now()));
    drop(state);
    let base = DeviceStatus {
        key: "g435:0adf".into(),
        name: "Logitech G435".into(),
        kind: DeviceKind::Headset,
        via: "2.4 GHz receiver".into(),
        hw: Some((VID, PID_ADF)),
        grace_sec: 60,
        charging_estimated,
        ..Default::default()
    };
    let s = match mv {
        Some(mv) => battery_status(base, mv, measured_at),
        None => DeviceStatus { connected: false, ..base },
    };
    ctx.add(s, VID, PID_ADF);
}

// =========================== older dongle: 046D:0ACB ===========================

const ENTER: [u8; 2] = [0x01, 0x03];
const LEAVE: [u8; 2] = [0x08, 0x03];
const PA_CONNECT: [u8; 6] = [0x50, 0x41, 0x0E, 0x01, 0x01, 0xE3];
const PA_BATTERY: [u8; 7] = [0x50, 0x41, 0x06, 0x02, 0x01, 0x00, 0x31];
const PA_SET_MODE: [u8; 7] = [0x50, 0x41, 0x0E, 0x03, 0x02, 0xE1, 0x01];
const PA_BATTERY_2: [u8; 7] = [0x50, 0x41, 0x06, 0x04, 0x01, 0x00, 0x31];

fn bridge_report(len: usize, body: &[u8]) -> Option<Vec<u8>> {
    if len <= body.len() {
        return None;
    }
    let mut report = vec![0; len];
    report[0] = 0x06;
    report[1..1 + body.len()].copy_from_slice(body);
    Some(report)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BridgeResult {
    NotSent,
    Unconfirmed,
    Confirmed,
}

/// One bridge message on report 6, then the 06 5A / 06 FE acknowledgement from the input pipe.
fn bridge_msg(d: &HidDev, body: &[u8]) -> BridgeResult {
    let Some(out) = bridge_report(d.coll().out_len() as usize, body) else { return BridgeResult::NotSent };
    d.flush();
    match d.write_status(&out, 500) {
        WriteStatus::NotSent => return BridgeResult::NotSent,
        WriteStatus::Unconfirmed => return BridgeResult::Unconfirmed,
        WriteStatus::Complete => {}
    }
    let end = Deadline::in_ms(900);
    while !end.passed() {
        let Some(r) = d.read(end.left_ms()) else { break };
        if r.len() >= 2 && r[0] == 0x06 && (r[1] == 0x5A || r[1] == 0xFE) {
            return BridgeResult::Confirmed;
        }
    }
    BridgeResult::Unconfirmed
}

/// A "PA" command to the headset's radio chip, wrapped for the bridge.
fn bridge_pa(d: &HidDev, cmd: &[u8]) -> bool {
    let len = cmd.len() as u16;
    let mut body = vec![0x04, 0x03, len as u8, (len >> 8) as u8];
    body.extend_from_slice(cmd);
    bridge_msg(d, &body) == BridgeResult::Confirmed
}

/// The bridge parks replies in feature report 6; FF in byte 1 means "nothing yet".
fn bridge_frame(d: &HidDev, wait_ms: u64) -> Option<Vec<u8>> {
    let end = Deadline::in_ms(wait_ms);
    loop {
        if let Some(f) = d.get_feature(0x06)
            && f.len() > 1
            && f[1] != 0xFF
        {
            return Some(f);
        }
        if end.passed() {
            return None;
        }
        crate::util::sleep_ms(25);
    }
}

/// Drops pending replies (some commands also produce status frames).
fn bridge_drain(d: &HidDev, max: usize) {
    for _ in 0..max {
        match d.get_feature(0x06) {
            Some(f) if f.len() > 1 && f[1] != 0xFF => {}
            _ => return,
        }
    }
}

fn find(f: &[u8], pat: &[u8]) -> Option<usize> {
    f.windows(pat.len()).position(|w| w == pat)
}

/// Millivolts from a GET_BATTERY reply, if it is a plausible Li-Po voltage.
fn acb_parse_mv(f: &[u8]) -> Option<i32> {
    find(f, &[0x07, 0x00, 0x06]).and_then(|i| {
        let w = f.get(i..i + 8)?;
        (w[3] & 0x80 != 0 && w[4] == 0x00).then(|| w[5] as i32 | (w[6] as i32) << 8).filter(|mv| (2500..=4600).contains(mv))
    })
}

/// Waits for a battery reply. Dongles in remote mode 0 answer with a junk voltage: implausible
/// values pass through as None so the caller can switch the mode and ask again.
fn acb_battery(d: &HidDev) -> Option<i32> {
    let end = Deadline::in_ms(1500);
    loop {
        let f = bridge_frame(d, end.left_ms() as u64)?;
        if let Some(mv) = acb_parse_mv(&f) {
            return Some(mv);
        }
        if end.passed() {
            return None;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AcbLink {
    Offline,
    Online(Option<i32>),
}

fn acb_parse_connection(f: &[u8]) -> Option<bool> {
    // Feature report 6 ends with the valid payload length. Do not read padding as E3=0.
    let len = usize::from(*f.get(63)?);
    let payload = f.get(1..63)?.get(..len)?;
    let i = find(payload, &[0x02, 0x00, 0xE3])?;
    match payload.get(i + 3)? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// One bridge conversation, without enter/leave. No usable connect reply leaves the link unknown.
fn acb_session(d: &HidDev) -> Option<AcbLink> {
    // Connect status first: GET_BATTERY must not be the first command (see module doc).
    if !bridge_pa(d, &PA_CONNECT) {
        return None;
    }
    let end = Deadline::in_ms(1500);
    let connected = loop {
        let f = bridge_frame(d, end.left_ms() as u64)?;
        if let Some(connected) = acb_parse_connection(&f) {
            break connected;
        }
        if end.passed() {
            return None;
        }
    };
    bridge_drain(d, 4);
    if connected {
        Some(AcbLink::Online(acb_read_battery(d)))
    } else {
        Some(AcbLink::Offline)
    }
}

fn acb_read_battery(d: &HidDev) -> Option<i32> {
    if !bridge_pa(d, &PA_BATTERY) {
        return None;
    }
    acb_battery(d).or_else(|| {
        if !bridge_pa(d, &PA_SET_MODE) {
            return None;
        }
        bridge_drain(d, 2);
        if !bridge_pa(d, &PA_BATTERY_2) {
            return None;
        }
        acb_battery(d)
    })
}

/// Runs one bridge session and always leaves the bridge afterwards: while it is up, the dongle's
/// audio is dead. If leaving fails, it is retried on a fresh handle - a stuck bridge would cost
/// the user their audio until replug.
fn acb_read(c: &HidColl) -> Option<AcbLink> {
    let d = HidDev::open(c)?;
    finish_bridge_session(
        bridge_msg(&d, &ENTER),
        || acb_session(&d),
        |attempt| {
            if attempt == 0 {
                return bridge_msg(&d, &LEAVE) == BridgeResult::Confirmed;
            }
            crate::util::sleep_ms(150);
            HidDev::open(c).is_some_and(|d| bridge_msg(&d, &LEAVE) == BridgeResult::Confirmed)
        },
    )
}

fn finish_bridge_session(
    entered: BridgeResult,
    read: impl FnOnce() -> Option<AcbLink>,
    mut leave: impl FnMut(usize) -> bool,
) -> Option<AcbLink> {
    let result = match entered {
        BridgeResult::NotSent => return None,
        BridgeResult::Unconfirmed => {
            dbg("enter: no ack, restoring audio");
            None
        }
        BridgeResult::Confirmed => read(),
    };
    if !(0..3).any(&mut leave) {
        dbg("leave: no ack after recovery attempts");
    }
    result
}

// ---- the audio gate: never cut a stream that is actually flowing ---------------------------
//
// While the 0ACB dongle is in the bridge its audio is stopped, so a session is only safe when
// its own endpoints are silent. Shared with the Razer PS dongle (see src/audio.rs).
fn audio_busy() -> bool {
    !crate::audio::silent("g435")
}

// ---- poll for the older dongle -------------------------------------------------------------

#[derive(Default)]
struct AcbState {
    connected: Option<bool>,
    battery: Option<(i32, u64)>,
    next_attempt: Option<Instant>,
    charge: ChargeEstimate,
}

impl AcbState {
    fn poll(&mut self, now: impl Fn() -> Instant, audio_busy: impl FnOnce() -> bool, read: impl FnOnce() -> Option<AcbLink>) {
        if self.next_attempt.is_some_and(|due| now() < due) {
            return;
        }
        if audio_busy() {
            // Skipping the bridge is not a new offline observation.
            self.next_attempt = Some(now() + ACB_RETRY);
            dbg("read deferred: audio busy or unavailable");
            return;
        }
        let reply = read();
        let at = now();
        let interval = match reply {
            Some(AcbLink::Offline) => {
                dbg("read: headset off");
                self.connected = Some(false);
                self.battery = None;
                self.charge = ChargeEstimate::default();
                OFF_QUERY_EVERY
            }
            Some(AcbLink::Online(mv)) => {
                self.connected = Some(true);
                if let Some(mv) = mv {
                    dbg(&format!("read: {mv} mV, {}%", percent(mv)));
                    self.battery = Some((mv, crate::history::now_secs()));
                    self.charge.observe(at, mv);
                    ACB_QUERY_EVERY
                } else {
                    dbg("read: headset connected, no battery answer");
                    self.charge = ChargeEstimate::default();
                    ACB_RETRY
                }
            }
            None => {
                dbg("read: no connect answer");
                self.charge = ChargeEstimate::default();
                ACB_RETRY
            }
        };
        self.next_attempt = Some(at + interval);
    }

    fn status(&self) -> DeviceStatus {
        let base = DeviceStatus {
            key: "g435:0acb".into(),
            name: "Logitech G435".into(),
            kind: DeviceKind::Headset,
            via: "2.4 GHz receiver".into(),
            hw: Some((VID, PID_ACB)),
            grace_sec: 60,
            connected: self.connected.unwrap_or(true),
            charging_estimated: self.charge.active(Instant::now()),
            ..Default::default()
        };
        match self.battery {
            Some((mv, at)) => battery_status(base, mv, Some(at)),
            None => base,
        }
    }
}

struct AcbCache {
    paths: Vec<String>,
    state: AcbState,
}

impl AcbCache {
    fn state_for<'a>(cache: &'a mut Option<Self>, colls: &[HidColl]) -> Option<&'a mut AcbState> {
        if colls.is_empty() {
            *cache = None;
            return None;
        }
        if !cache.as_ref().is_some_and(|old| old.paths.iter().eq(colls.iter().map(|c| &c.path))) {
            *cache = Some(Self {
                paths: colls.iter().map(|c| c.path.clone()).collect(),
                state: AcbState::default(),
            });
        }
        cache.as_mut().map(|cache| &mut cache.state)
    }
}

static LAST_ACB: Mutex<Option<AcbCache>> = Mutex::new(None);

pub(crate) fn poll_acb(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID_ACB) || crate::device::is_ignored(VID, PID_ACB) {
        return;
    }
    // The lock spans the gate and the session: the dongle must never serve two sessions at once
    // (full and quick poll can run on two threads).
    let mut guard = LAST_ACB.lock().unwrap_or_else(|e| e.into_inner());
    let mut colls: Vec<HidColl> = crate::device::colls_of(VID, PID_ACB).into_iter().filter(|c| c.page() == 0xFFC0 && c.feat_len() >= 64).collect();
    colls.sort_by(|a, b| a.path.cmp(&b.path));
    let Some(state) = AcbCache::state_for(&mut guard, &colls) else { return };
    state.poll(Instant::now, audio_busy, || colls.iter().find_map(acb_read));
    let status = state.status();
    drop(guard);
    ctx.add(status, VID, PID_ACB);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unconfirmed_entry_always_tries_to_restore_audio_with_bounded_retries() {
        let mut attempts = Vec::new();
        let result = finish_bridge_session(
            BridgeResult::Unconfirmed,
            || panic!("cannot read without a confirmed entry"),
            |attempt| {
                attempts.push(attempt);
                false
            },
        );
        assert_eq!(result, None);
        assert_eq!(attempts, [0, 1, 2]);
    }

    #[test]
    fn cleanup_runs_after_a_confirmed_entry_but_not_if_entry_was_never_sent() {
        assert_eq!(finish_bridge_session(BridgeResult::NotSent, || panic!("not entered"), |_| panic!("not entered")), None);
        let mut attempts = Vec::new();
        let result = finish_bridge_session(BridgeResult::Confirmed, || Some(AcbLink::Online(None)), |attempt| {
            attempts.push(attempt);
            attempt == 1
        });
        assert_eq!(result, Some(AcbLink::Online(None)));
        assert_eq!(attempts, [0, 1]);
    }

    #[test]
    fn bridge_report_checks_output_capacity() {
        assert_eq!(bridge_report(0, &[]), None);
        assert_eq!(bridge_report(2, &[1, 2]), None);
        assert_eq!(bridge_report(3, &[1, 2]), Some(vec![6, 1, 2]));
        assert_eq!(bridge_report(5, &[1, 2]), Some(vec![6, 1, 2, 0, 0]));
    }

    #[test]
    fn offline_audio_deferral_retries_without_extending_the_offline_backoff() {
        let now = Instant::now();
        let mut state = AcbState::default();
        state.poll(|| now, || false, || Some(AcbLink::Offline));
        assert!(!state.status().connected);

        let due = now + OFF_QUERY_EVERY;
        state.poll(|| due - Duration::from_secs(1), || panic!("still in offline backoff"), || panic!("too early"));
        state.poll(|| due, || true, || panic!("audio busy or unavailable"));
        assert!(!state.status().connected);

        let retry = due + ACB_RETRY;
        state.poll(|| retry - Duration::from_secs(10), || panic!("still in retry backoff"), || panic!("too early"));
        state.poll(|| retry, || false, || Some(AcbLink::Online(None)));
        let status = state.status();
        assert!(status.connected);
        assert_eq!(status.percent, -1);
        assert_eq!(status.measured_at, None);

        state.poll(|| retry, || panic!("second poll at the same time"), || panic!("duplicate session"));
        state.poll(|| retry + ACB_RETRY, || false, || Some(AcbLink::Online(Some(4050))));
        let status = state.status();
        assert!(status.connected);
        assert_eq!(status.percent, 85);

        let measured_at = status.measured_at;
        assert!(measured_at.is_some());
        let next = retry + ACB_RETRY + ACB_QUERY_EVERY;
        state.poll(|| next, || true, || panic!("audio busy or unavailable"));
        assert_eq!(state.status().measured_at, measured_at);
    }

    #[test]
    fn transport_failure_does_not_confirm_a_connection_or_renew_the_offline_backoff() {
        let now = Instant::now();
        let mut state = AcbState::default();
        state.poll(|| now, || false, || None);
        assert_eq!(state.status().percent, -1);

        let offline_at = now + ACB_RETRY;
        state.poll(|| offline_at, || false, || Some(AcbLink::Offline));
        let next = offline_at + OFF_QUERY_EVERY;
        state.poll(|| next, || false, || None);
        assert!(!state.status().connected);
        state.poll(|| next + ACB_RETRY, || false, || Some(AcbLink::Online(Some(3900))));
        assert!(state.status().connected);
    }

    #[test]
    fn missing_or_replaced_receiver_invalidates_the_acb_cache() {
        let now = Instant::now();
        let mut state = None;
        let original = [HidColl { path: "original".into(), ..Default::default() }];
        let replacement = [HidColl { path: "replacement".into(), ..Default::default() }];

        AcbCache::state_for(&mut state, &original).unwrap().poll(|| now, || false, || Some(AcbLink::Offline));
        assert!(!AcbCache::state_for(&mut state, &original).unwrap().status().connected);
        let new = AcbCache::state_for(&mut state, &replacement).unwrap();
        assert!(new.status().measured_at.is_none());
        new.poll(|| now, || false, || Some(AcbLink::Online(Some(3900))));
        assert!(new.status().connected);

        assert!(AcbCache::state_for(&mut state, &[]).is_none());
        assert!(AcbCache::state_for(&mut state, &replacement).unwrap().status().measured_at.is_none());
    }

    #[test]
    fn g435_voltage_samples_do_not_report_charging_or_external_power() {
        for pid in [PID_ACB, PID_ADF] {
            let base = DeviceStatus { hw: Some((VID, pid)), ..Default::default() };
            // A single rebound, a cached value, a continued rise, and 100% after a long gap.
            for (at, mv) in [(60, 3900), (120, 3904), (120, 3904), (180, 3920), (1800, 4200)] {
                let status = battery_status(base.clone(), mv, Some(at));
                assert_eq!(status.millivolts, mv);
                assert_eq!(status.percent, percent(mv));
                assert_eq!(status.measured_at, Some(at));
                assert!(!status.charging);
                assert!(!status.is_charging_estimated());
                assert!(!status.is_full());
                assert!(!status.status_text().contains('⚡'));
            }
        }
    }

    #[test]
    fn charge_estimate_uses_one_rise_of_at_least_ten_millivolts() {
        let now = Instant::now();
        let mut estimate = ChargeEstimate::default();
        for (minute, mv, active) in [(0, 3900, false), (1, 3904, false), (2, 3913, false), (3, 3923, true), (4, 3923, true), (5, 3913, false)] {
            let at = now + minute * QUERY_EVERY;
            estimate.observe(at, mv);
            assert_eq!(estimate.active(at), active);
        }
    }

    #[test]
    fn charge_estimate_expires_without_new_evidence_and_does_not_span_a_long_gap() {
        let start = Instant::now();
        let mut estimate = ChargeEstimate::default();
        estimate.observe(start, 3900);
        let before_gap = start + QUERY_EVERY;
        estimate.observe(before_gap, 3912);
        assert!(estimate.active(before_gap));
        let after_gap = before_gap + MAX_CHARGE_SAMPLE_GAP;
        estimate.observe(after_gap, 3932);
        assert!(!estimate.active(after_gap));

        let rise_at = after_gap + QUERY_EVERY;
        estimate.observe(rise_at, 4200);
        assert!(estimate.active(rise_at));
        assert!(estimate.active(rise_at + QUERY_EVERY));
        assert!(!estimate.active(rise_at + MAX_CHARGE_SAMPLE_GAP));
    }

    #[test]
    fn acb_disconnect_or_missing_battery_reply_resets_the_charge_estimate() {
        let start = Instant::now();
        for reply in [Some(AcbLink::Offline), Some(AcbLink::Online(None)), None] {
            let mut state = AcbState::default();
            state.poll(|| start, || false, || Some(AcbLink::Online(Some(3900))));
            state.poll(|| start + ACB_QUERY_EVERY, || false, || Some(AcbLink::Online(Some(3910))));
            let status = state.status();
            assert!(status.is_charging_estimated());
            assert!(status.status_text().contains('⚡'));
            assert!(!status.charging);
            assert!(!status.is_full());

            state.poll(|| start + 2 * ACB_QUERY_EVERY, || false, || reply);
            assert!(!state.status().is_charging_estimated());
        }
    }

    #[test]
    fn frames() {
        assert_eq!(crc16(b"123456789"), 0x31C3); // CRC-16/XMODEM check value
        let f = frame(0x84, &[0x01]);
        assert_eq!(&f[..2], &[0x84, 0x01]);
        assert_eq!(f[4], 0x01);
        let mut z = f;
        z[2] = 0;
        z[3] = 0;
        assert_eq!(crc16(&z), u16::from_le_bytes([f[2], f[3]]));
        assert_eq!(pa(CAT_OTA, 7, 1, &[0x00, 0x31]), vec![0x50, 0x41, 0x06, 7, 1, 0x00, 0x31]);
    }

    #[test]
    fn replies_and_curve() {
        let mut r = vec![0u8; 64];
        r[10..18].copy_from_slice(&[0x00, 0x07, 0x00, 0x06, 0x09, 0x00, 0x68, 0x0F]); // 3944 mV
        assert_eq!(parse_mv(&r), Some(3944));
        r[16] = 0x10;
        r[17] = 0x00; // 16 mV: not a voltage
        assert_eq!(parse_mv(&r), None);
        assert_eq!(percent(4250), 100);
        assert_eq!(percent(3300), 0);
        assert_eq!(percent(3800), 55);
        assert!(percent(3944) > 70 && percent(3944) < 75);
    }

    /// Frames captured from a real 0ACB dongle: a mode-0 battery answer is junk (234 mV), the
    /// answer after switching to remote mode 1 holds the level (4050 mV).
    #[test]
    fn acb_replies() {
        let junk = [0x06u8, 0x50, 0x49, 0x01, 0xC0, 0x39, 0x84, 0x2D, 0x02, 0x07, 0x00, 0x06, 0x82, 0x00, 0xEA, 0x00, 0x00, 0x00];
        assert_eq!(acb_parse_mv(&junk), None);
        let real = [0x06u8, 0x50, 0x49, 0x01, 0xC3, 0xBC, 0xFB, 0x17, 0x02, 0x07, 0x00, 0x06, 0x84, 0x00, 0xD2, 0x0F, 0x00, 0x00];
        assert_eq!(acb_parse_mv(&real), Some(4050));
        assert_eq!(percent(4050), 85);
    }

    #[test]
    fn acb_connection_ignores_padding_after_a_truncated_reply() {
        let mut status = [0; 64];
        status[..13].copy_from_slice(&[0x06, 0x50, 0x49, 0x0E, 0xC2, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0xE3, 0x01]);
        status[63] = 12;
        assert_eq!(acb_parse_connection(&status), Some(true));
        status[12] = 0;
        assert_eq!(acb_parse_connection(&status), Some(false));
        status[63] = 11;
        assert_eq!(acb_parse_connection(&status), None);
        status[63] = 12;
        status[12] = 0xFF;
        assert_eq!(acb_parse_connection(&status), None);
    }
}
