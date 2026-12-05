//! Delux M800 / M800 Pro and the original Ninjutso Sora (the same platform) on the receiver
//! `248A:5B2F` or the cable `248A:5B2E` (#323). The Sora is told apart by its product string;
//! Delux models report their 4-byte ASCII tag (`M800`, `M802`) at bytes 8..12.
//!
//! Protocol as documented by the original C++ BatteryHub (GPL-3.0, src/drivers/misc_mice.cpp,
//! PollDeluxM800), M800Control (github.com/DarkModeBR/M800Control, PROTOCOLO.md) and
//! m800-pro-driver (github.com/xb-bx/m800-pro-driver, main.c); implemented here from those facts
//! and verified on a Delux M800 over both its `248A:5B2F` receiver and `248A:5B2E` cable.
//! Feature report `0C` (33 bytes) on `FF00:0001`, only the read-only INFO query (`0x20`) is sent:
//!
//!   request  0C 01 20 00 NN 00 00 ...  NN = sequence number, which the dongle wants to see rise
//!   reply    0C 01 20 00 .. .. [6] len .. [8..12] model .. [18] level % [19] state
//!            state: 0 = on battery, 1 = charging, 2 = full
//!
//! The first reply often comes back empty (`len == 0`) on both the receiver and the cable, so the
//! query is retried up to three times. While charging (`state == 1`), the ADC measures charger
//! voltage and immediately reports 100 % (`0x64`), matching m800-pro-driver's handling (which
//! ignores byte 18 while charging) and M800Control's cable capture; no percentage is shown until
//! `state == 2` (full) so the taskbar shows green "Charging" instead of a false 100 % full spike.
use std::sync::atomic::{AtomicU8, Ordering};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{self, HidColl, HidDev};
use crate::util::sleep_ms;

const VID: u16 = 0x248A;
const CABLE: u16 = 0x5B2E;
const RECEIVER: u16 = 0x5B2F;
const REPORT: u8 = 0x0C;
const ATTEMPTS: usize = 3;

static SEQUENCE: AtomicU8 = AtomicU8::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub linked: bool,
    pub percent: Option<i32>,
    pub charging: bool,
    pub full: bool,
    pub model: [u8; 4],
}

/// Device name from the USB product string and the 4-byte ASCII model tag at bytes 8..12.
pub fn model_name(product: &str, model: &[u8; 4]) -> &'static str {
    if product.to_ascii_lowercase().contains("sora") {
        "Ninjutso Sora"
    } else if model == b"M800" {
        "Delux M800"
    } else {
        "Delux M800 Pro"
    }
}

/// A feature reply (report id included).
pub fn parse(r: &[u8]) -> Option<Reading> {
    if r.len() < 20 || r[0] != REPORT || r[2] != 0x20 || r[3] != 0 || r[18] > 100 || r[19] > 2 {
        return None;
    }
    let linked = (r[6] != 0 && (r[18] > 0 || r[19] != 0)) || r[18] > 0;
    let charging = linked && r[19] != 0;
    let full = linked && r[19] == 2;
    let percent = match r[19] {
        2 if linked => Some(100),
        1 => None, // ADC reads charger voltage (~100 %) while charging
        _ => (linked && r[18] > 0).then_some(i32::from(r[18])),
    };
    Some(Reading { linked, percent, charging, full, model: [r[8], r[9], r[10], r[11]] })
}

fn ask(d: &HidDev) -> Option<Reading> {
    let seq = SEQUENCE.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    if !d.set_feature(&[REPORT, 0x01, 0x20, 0x00, seq]) {
        return None;
    }
    sleep_ms(20);
    d.get_feature(REPORT).and_then(|r| parse(&r))
}

fn query(c: &HidColl) -> Option<Reading> {
    let d = HidDev::open_feature_only(c)?;
    let mut last = None;
    for _ in 0..ATTEMPTS {
        let Some(r) = ask(&d) else { continue };
        if r.linked {
            return Some(r);
        }
        last = Some(r);
    }
    last
}

fn status(pid: u16, product: &str, reading: Reading) -> DeviceStatus {
    let receiver = pid == RECEIVER;
    let level_text = if reading.charging && !reading.full && reading.percent.is_none() { "Charging".into() } else { String::new() };
    DeviceStatus {
        key: "delux:m800".into(),
        name: model_name(product, &reading.model).into(),
        kind: DeviceKind::Mouse,
        via: if receiver { "2.4 GHz receiver" } else { "USB cable" }.into(),
        hw: Some((VID, pid)),
        grace_sec: 1800,
        percent: reading.percent.unwrap_or(-1),
        level_text,
        charging: reading.charging,
        full: reading.full,
        connected: reading.linked,
        ..Default::default()
    }
}

pub fn poll(ctx: &mut PollContext) {
    for pid in [CABLE, RECEIVER] {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        if ctx.out.iter().any(|o| o.key == "delux:m800") {
            ctx.claim(VID, pid);
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0xFF00 && c.usage() == 0x0001 && c.feat_len() >= 33);
        let receiver = pid == RECEIVER;
        let Some((c, reading)) = colls.iter().find_map(|c| query(c).map(|r| (c, r))) else { continue };
        // A cable that reports nothing linked leaves the receiver to answer.
        if !receiver && !reading.linked {
            continue;
        }
        ctx.add(status(pid, &hid::product_string(c), reading), VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(linked: u8, model: &[u8; 4], level: u8, state: u8) -> [u8; 33] {
        let mut r = [0u8; 33];
        r[0] = REPORT;
        r[1] = 0x01;
        r[2] = 0x20;
        r[6] = linked;
        r[8..12].copy_from_slice(model);
        r[18] = level;
        r[19] = state;
        r
    }

    #[test]
    fn captured_replies() {
        // Real capture on 248A:5B2F (Delux M800): 40 % (0x28), discharging.
        let m800_rx: [u8; 33] = [
            0x0C, 0x01, 0x20, 0x00, 0x02, 0x01, 0x10, 0x00, 0x4D, 0x38, 0x30, 0x30, 0x29, 0x01, 0x00, 0x25, 0x25, 0xFF, 0x28, 0x00, 0xFF, 0x00, 0x00, 0x00,
            0x07, 0x04, 0x20, 0x38, 0xFF, 0xC7, 0x67, 0x09, 0x6D,
        ];
        assert_eq!(parse(&m800_rx), Some(Reading { linked: true, percent: Some(40), charging: false, full: false, model: *b"M800" }));

        // Real capture from M800Control (M802 on cable): state 1 (charging) reports bogus 100 % at
        // byte 18 due to charger voltage, so no percentage is exposed while charging.
        let m802_cable: [u8; 33] = [
            0x0C, 0x01, 0x20, 0x00, 0x01, 0x01, 0x10, 0x00, 0x4D, 0x38, 0x30, 0x32, 0x25, 0x01, 0x00, 0x70, 0x15, 0xFF, 0x64, 0x01, 0xFF, 0x01, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0xFF, 0x53, 0x15, 0x87, 0x06,
        ];
        assert_eq!(parse(&m802_cable), Some(Reading { linked: true, percent: None, charging: true, full: false, model: *b"M802" }));
    }

    #[test]
    fn replies() {
        assert_eq!(parse(&reply(0x10, b"M802", 64, 0)), Some(Reading { linked: true, percent: Some(64), charging: false, full: false, model: *b"M802" }));
        assert_eq!(parse(&reply(0x10, b"M802", 100, 1)), Some(Reading { linked: true, percent: None, charging: true, full: false, model: *b"M802" }));
        assert_eq!(parse(&reply(0x10, b"M802", 0, 2)), Some(Reading { linked: true, percent: Some(100), charging: true, full: true, model: *b"M802" }));
        assert_eq!(parse(&reply(0, b"\0\0\0\0", 0, 0)), Some(Reading { linked: false, percent: None, charging: false, full: false, model: [0; 4] }));
        assert_eq!(parse(&reply(0x10, b"M800", 0, 0)), Some(Reading { linked: false, percent: None, charging: false, full: false, model: *b"M800" }));
        assert_eq!(parse(&reply(1, b"M802", 101, 0)), None);
        assert_eq!(parse(&reply(1, b"M802", 50, 3)), None);
        assert_eq!(parse(&[0x0C, 0, 0x21]), None);
    }

    #[test]
    fn status_and_names() {
        let chg = status(CABLE, "USB Gaming Mouse", parse(&reply(0x10, b"M800", 100, 1)).unwrap());
        assert_eq!(chg.name, "Delux M800");
        assert_eq!(chg.via, "USB cable");
        assert!(chg.is_charging());
        assert!(!chg.is_full());
        assert_eq!(chg.percent, -1);
        assert_eq!(chg.status_text(), "Charging ⚡");

        let full = status(CABLE, "USB Gaming Mouse", parse(&reply(0x10, b"M802", 99, 2)).unwrap());
        assert_eq!(full.name, "Delux M800 Pro");
        assert!(full.is_full());
        assert_eq!(full.status_text(), "100% ✓");

        let sora = status(RECEIVER, "Ninjutso Sora Receiver", parse(&reply(0x10, b"M800", 72, 0)).unwrap());
        assert_eq!(sora.name, "Ninjutso Sora");
        assert_eq!(sora.via, "2.4 GHz receiver");
        assert_eq!(sora.percent, 72);
    }
}
