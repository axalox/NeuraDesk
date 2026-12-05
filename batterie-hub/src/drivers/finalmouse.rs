//! Finalmouse UltralightX (dongle 361D:0100) and Starlight X (0300 / 0301).
//!
//! As the original C++ BatteryHub reads them (GPL-3.0, src/drivers/finalmouse.cpp, from xpanel as
//! ported by OpenMouse mouse-protocol and FinalmousePollingRateSwitcher). Vendor page FF00, frames
//! `RID LEN 80|CMD N payload`; only reads are sent: the one xpanel starts with (21 / 57), then 96,
//! which makes the dongle push its status:
//!
//!   5   battery voltage mV (LE)          38  level %, then mV
//!   37  charging (1)                     36  link (0 = mouse away)
//!
//! Not confirmed on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::{Deadline, hex4, interpolate};

const VID: u16 = 0x361D;
const VOLTAGE: u8 = 5;
const LINK: u8 = 36;
const CHARGING: u8 = 37;
const LEVEL: u8 = 38;
const WAKE_ALL: u8 = 96;
/// (pid, name, Starlight, output report, input report, first read)
const MODELS: [(u16, &str, bool, u8, u8, u8); 3] = [
    (0x0100, "Finalmouse UltralightX", false, 0x04, 0x05, 21),
    (0x0300, "Finalmouse Starlight X", true, 0x01, 0x02, 57),
    (0x0301, "Finalmouse Starlight X", true, 0x01, 0x02, 57),
];

#[derive(Debug, Default, PartialEq)]
pub struct Status {
    pub level: Option<i32>,
    pub mv: i32,
    pub charging: Option<bool>,
    pub linked: Option<bool>,
}

/// xpanel's voltage curve.
pub fn percent(mv: i32) -> i32 {
    interpolate(mv, &[4380, 4170, 3880, 3740, 3660, 3620, 3000], &[100, 75, 50, 25, 10, 5, 0])
}

/// Adds one input report (report id included) to what is known.
pub fn decode(r: &[u8], input: u8, st: &mut Status) {
    if r.len() < 4 || r[0] != input {
        return;
    }
    let inner = (r[1] as usize).min(r.len() - 2);
    if inner < 2 {
        return;
    }
    let p = &r[4..4 + (r[3] as usize).min(inner - 2).min(r.len() - 4)];
    let mv = |at: usize| Some(i32::from(u16::from_le_bytes([*p.get(at)?, *p.get(at + 1)?]))).filter(|&v| v > 0 && v < 5000);
    match r[2] {
        VOLTAGE => st.mv = mv(0).unwrap_or(st.mv),
        LEVEL if p.len() >= 3 && p[0] <= 100 => {
            st.level = Some(i32::from(p[0]));
            st.mv = mv(1).unwrap_or(st.mv);
        }
        CHARGING if !p.is_empty() => st.charging = Some(p[0] == 1),
        LINK if !p.is_empty() => st.linked = Some(p[0] != 0),
        _ => {}
    }
}

fn query(c: &HidColl, starlight: bool, output: u8, input: u8, first: u8) -> Option<Status> {
    let d = HidDev::open(c)?;
    let get = |cmd: u8| d.write(&[output, 2, 0x80 | cmd, 0]);
    if !get(first) || !get(WAKE_ALL) {
        return None;
    }
    let mut st = Status::default();
    let mut end = Deadline::in_ms(1000);
    let mut shortened = false;
    while !end.passed() {
        // The Starlight's own percentage is preferred over its voltage, so it is waited for.
        let level = st.level.is_some() || (!starlight && st.mv > 0);
        if level && st.charging.is_some() {
            break;
        }
        if level && !shortened {
            end = Deadline::in_ms(150.min(end.left_ms() as u64));
            shortened = true;
        }
        let Some(r) = d.read(end.left_ms()) else { break };
        decode(&r, input, &mut st);
    }
    Some(st)
}

pub fn poll(ctx: &mut PollContext) {
    for (pid, name, starlight, output, input, first) in MODELS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let mut colls = ctx.find(VID, pid, |c| c.page() == 0xFF00 && (starlight || c.usage() == 1) && c.in_len() >= 4 && c.out_len() >= 4);
        colls.sort_by_key(|c| c.usage() != 1);
        for c in &colls {
            let Some(st) = query(c, starlight, output, input, first) else { continue };
            let percent = st.level.or_else(|| (st.mv > 0).then(|| percent(st.mv)));
            if percent.is_none() && st.linked != Some(false) {
                continue;
            }
            let s = DeviceStatus {
                key: format!("finalmouse:{}", hex4(pid)),
                name: name.into(),
                kind: DeviceKind::Mouse,
                via: "2.4 GHz receiver".into(),
                hw: Some((VID, pid)),
                grace_sec: 1800,
                percent: percent.unwrap_or(-1),
                asleep: percent.is_none(),
                millivolts: st.mv,
                charging: st.charging == Some(true),
                ..Default::default()
            };
            ctx.add(s, VID, pid);
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_burst() {
        let mut st = Status::default();
        decode(&[0x05, 4, VOLTAGE, 2, 0xA8, 0x0F], 0x05, &mut st); // 4008 mV
        assert_eq!(st.mv, 4008);
        decode(&[0x05, 3, CHARGING, 1, 1], 0x05, &mut st);
        decode(&[0x05, 5, LEVEL, 3, 64, 0xA8, 0x0F], 0x05, &mut st);
        assert_eq!((st.level, st.charging), (Some(64), Some(true)));
        decode(&[0x02, 3, LINK, 1, 0], 0x05, &mut st); // another report id
        assert_eq!(st.linked, None);
        assert_eq!(percent(3880), 50);
        assert_eq!(percent(4500), 100);
    }
}
