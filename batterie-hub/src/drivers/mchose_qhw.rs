//! MCHOSE G87 V3 keyboard on its 2.4 GHz receiver (3837:1015, issue #888).
//!
//! MCHOSE's CZ SDK (www.mchose.com.cn/cizhou/CZ_SHARED_DATA/) maps the exact product
//! name to QHW on FF80:0001. Its getBattery uses command 0x0904 with no payload.
//! The response has two data bytes: charge state (0 on battery, 1 charging, 2 full)
//! and percentage. The SDK matches the response header and sequence.
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{self, HidColl, HidDev};

const VID: u16 = 0x3837;
const PID: u16 = 0x1015;
const PRODUCT: &str = "MCHOSE G87 V3 2.4G";
/// (product string, name, key). The G98 V3's owner sent this read and got M HUB's level (#996).
const G87: (&str, &str) = ("MCHOSE G87 V3", "mchose:3837:1015:g87v3");
const MODELS: [(&str, (&str, &str)); 2] = [(PRODUCT, G87), ("MCHOSE G98 V3 2.4G", ("MCHOSE G98 V3", "mchose:3837:1015:g98v3"))];
const REPORT_ID: u8 = 0x4D;
const REPORT_LEN: u16 = 64;
const BATTERY_COMMAND: [u8; 2] = 0x0904u16.to_le_bytes();
const ASK_EVERY: Duration = Duration::from_secs(3 * 60);

#[derive(Default)]
struct State {
    asked: Option<Instant>,
    sequence: u8,
    last: Option<((i32, bool), u64)>,
}

static STATE: Mutex<Option<HashMap<String, State>>> = Mutex::new(None);

/// Whether `product` is a keyboard read here, so the other reader of this receiver leaves it alone.
pub fn reads(product: &str) -> bool {
    MODELS.iter().any(|(p, _)| *p == product.trim())
}

fn battery_header(len: u8, sequence: u8) -> [u8; 8] {
    [REPORT_ID, 1, 3, len, BATTERY_COMMAND[0], BATTERY_COMMAND[1], 0, sequence]
}

fn request(sequence: u8) -> [u8; 9] {
    let header = battery_header(0, sequence);
    let mut frame = [0; 9];
    frame[..header.len()].copy_from_slice(&header);
    frame[8] = header[2..].iter().fold(0, |xor, byte| xor ^ byte);
    frame
}

fn decode(report: &[u8], sequence: u8) -> Option<(i32, bool)> {
    if report.len() != usize::from(REPORT_LEN) || !report.starts_with(&battery_header(2, sequence)) {
        return None;
    }
    let (charge, level) = (report[8], report[9]);
    (charge <= 2 && level <= 100).then_some((i32::from(level), charge == 1))
}

fn is_battery_collection(c: &HidColl) -> bool {
    (c.iface, c.page(), c.usage(), c.in_len(), c.out_len(), c.feat_len()) == (2, 0xFF80, 1, REPORT_LEN, REPORT_LEN, 0)
}

fn query(c: &HidColl, sequence: u8) -> Option<(i32, bool)> {
    let d = HidDev::open(c)?;
    if !d.supports_io_report(REPORT_ID) {
        crate::util::debug_log(|| format!("{PRODUCT}: HID report 4D unavailable on FF80:0001"));
        return None;
    }
    let reading = d.ask(&request(sequence), 1000, |report| decode(report, sequence));
    crate::util::debug_log(|| format!("{PRODUCT}: QHW battery query returned {reading:?}"));
    reading
}

pub fn poll_quick(ctx: &mut PollContext) {
    // Quick polls contain only the requested IDs. An omission here is not a removal.
    if ctx.colls.iter().any(|c| (c.vid, c.pid) == (VID, PID)) {
        poll(ctx);
    }
}

pub fn poll(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = state.get_or_insert_with(HashMap::new);
    for (product, model) in MODELS {
        poll_matching(ctx, state, model, |c| hid::product_string(c).trim() == product, query);
    }
}

fn poll_matching(
    ctx: &mut PollContext,
    state: &mut HashMap<String, State>,
    (name, key): (&'static str, &'static str),
    product_matches: impl Fn(&HidColl) -> bool,
    mut query: impl FnMut(&HidColl, u8) -> Option<(i32, bool)>,
) {
    state.retain(|path, _| ctx.colls.iter().any(|c| c.path == *path && (c.vid, c.pid) == (VID, PID) && is_battery_collection(c)));
    ctx.poll_receivers(VID, PID, key,
        |c| is_battery_collection(c) && product_matches(c),
        |c| {
            let reading = state.entry(c.path.clone()).or_default();
            if reading.asked.is_none_or(|asked| asked.elapsed() >= ASK_EVERY) {
                reading.asked = Some(Instant::now());
                reading.last = query(c, reading.sequence).map(|reading| (reading, crate::history::now_secs()));
                reading.sequence = reading.sequence.wrapping_add(1);
            }
            let ((percent, charging), measured_at) = reading.last?;
            Some(DeviceStatus {
                name: name.into(),
                kind: DeviceKind::Keyboard,
                via: "2.4 GHz receiver".into(),
                percent,
                measured_at: Some(measured_at),
                charging,
                hw: Some((VID, PID)),
                grace_sec: 1800,
                ..Default::default()
            })
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_receivers_keep_separate_readings_and_disconnect_independently() {
        let receiver = |path: &str| HidColl { path: path.into(), vid: VID, pid: PID, iface: 2, usage_page: 0xFF80,
            usage_id: 1, input_len: 64, output_len: 64, ..Default::default() };
        let mut ctx = PollContext { colls: vec![receiver("a"), receiver("b")], ..Default::default() };
        let mut state = HashMap::new();
        poll_matching(&mut ctx, &mut state, G87, |_| true, |c, _| Some((if c.path == "a" { 30 } else { 70 }, false)));
        assert_eq!(ctx.out.iter().map(|s| s.percent).collect::<Vec<_>>(), [30, 70]);
        assert_ne!(ctx.out[0].key, ctx.out[1].key);
        let key = ctx.out[1].key.clone();
        let mut ctx = PollContext { colls: vec![receiver("b")], ..Default::default() };
        poll_matching(&mut ctx, &mut state, G87, |_| true, |_, _| panic!("remaining receiver should still be cached"));
        assert_eq!((state.len(), ctx.out[0].key.as_str(), ctx.out[0].percent), (1, key.as_str(), 70));
    }

    #[test]
    fn qhw_battery_request() {
        assert_eq!(request(0), [0x4D, 1, 3, 0, 4, 9, 0, 0, 0x0E]);
        assert_eq!(request(0xFF), [0x4D, 1, 3, 0, 4, 9, 0, 0xFF, 0xF1]);
    }

    #[test]
    fn only_the_reported_battery_collection_matches() {
        let mut c = HidColl { iface: 2, usage_page: 0xFF80, usage_id: 1, input_len: 64, output_len: 64, ..Default::default() };
        assert!(is_battery_collection(&c));
        c.usage_page = 0xFF81;
        assert!(!is_battery_collection(&c));
        c.usage_page = 0xFF80;
        c.iface = 4;
        assert!(!is_battery_collection(&c));
    }

    #[test]
    fn qhw_battery_replies() {
        // Synthetic Windows report using the reply layout from M HUB.
        let mut reply = [0; REPORT_LEN as usize];
        reply[..10].copy_from_slice(&[0x4D, 1, 3, 2, 4, 9, 0, 0x21, 0, 57]);
        assert_eq!(decode(&reply, 0x21), Some((57, false)));
        assert_eq!(decode(&reply, 0x22), None);
        assert_eq!(decode(&reply[..10], 0x21), None);
        reply[8] = 1;
        assert_eq!(decode(&reply, 0x21), Some((57, true)));
        reply[8..10].copy_from_slice(&[2, 100]);
        assert_eq!(decode(&reply, 0x21), Some((100, false)));
        reply[9] = 101;
        assert_eq!(decode(&reply, 0x21), None);
        reply[8..10].copy_from_slice(&[3, 57]);
        assert_eq!(decode(&reply, 0x21), None);
        reply[..9].copy_from_slice(&request(0x21));
        assert_eq!(decode(&reply, 0x21), None);
    }
}
