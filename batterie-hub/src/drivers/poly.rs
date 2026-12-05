//! Poly / Plantronics headsets (e.g. Voyager 8200 UC) behind the BT600 adapter (047F:02EE / 02F7).
//! As the original C++ BatteryHub reads them (GPL-3.0, src/drivers/plantronics.cpp, from HaloBattery,
//! MIT, confirmed there on hardware, after HeadsetControl). Report 07 on FFA2:0003, 64 bytes:
//!
//!   07 01 01 10 LEN ADDR 00 00 OP GRP ITEM ..    ADDR 00 adapter / 20 headset (replies 00 / 02)
//!
//! After the attach nudge (06 01) and a hello to each, the battery is GET group 0A item 1A, answered
//! `level, count, charging` with percent = level * 100 / (count - 1). No setting is written.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::{Deadline, hex4};

const VID: u16 = 0x047F;
const PIDS: [u16; 2] = [0x02EE, 0x02F7];
const OP_HELLO: u8 = 0x01;
const OP_GET: u8 = 0x02;
const OP_GET_REPLY: u8 = 0x03;
const OP_HELLO_ACK: u8 = 0x08;
const HELLO: (u8, u8) = (0x01, 0x02);
const BATTERY: (u8, u8) = (0x0A, 0x1A);

pub fn frame(op: u8, (group, item): (u8, u8), address: u8) -> [u8; 64] {
    let mut f = [0u8; 64];
    f[..11].copy_from_slice(&[0x07, 0x01, 0x01, 0x10, if op == OP_GET { 0x06 } else { 0x07 }, address, 0, 0, op, group, item]);
    f
}

pub fn is_reply(r: &[u8], op: u8, (group, item): (u8, u8), address: u8) -> bool {
    r.len() > 10 && r[..4] == [0x07, 0x01, 0x01, 0x10] && r[5] == address && r[8] == op && r[9] == group && r[10] == item
}

/// `(percent, charging)` from the battery reply.
pub fn battery(r: &[u8]) -> Option<(i32, bool)> {
    if r.len() < 14 || !is_reply(r, OP_GET_REPLY, BATTERY, 0x02) {
        return None;
    }
    let (level, count) = (i32::from(r[11]), i32::from(r[12]));
    (count >= 2 && level < count).then(|| (level * 100 / (count - 1), r[13] != 0))
}

fn await_reply(d: &HidDev, parse: impl Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
    let end = Deadline::in_ms(1000);
    while !end.passed() {
        let r = d.read(end.left_ms())?;
        if parse(&r) {
            return Some(r);
        }
    }
    None
}

fn read(c: &HidColl) -> Option<(i32, bool)> {
    let d = HidDev::open(c)?;
    d.flush();
    d.write(&[0x06, 0x01]); // the adapter's attach nudge; harmless when attached already
    d.write(&frame(OP_HELLO, HELLO, 0x00));
    await_reply(&d, |r| is_reply(r, OP_HELLO_ACK, HELLO, 0x00));
    if !d.write(&frame(OP_HELLO, HELLO, 0x20)) {
        return None;
    }
    await_reply(&d, |r| is_reply(r, OP_HELLO_ACK, HELLO, 0x02))?; // headset off or not paired
    if !d.write(&frame(OP_GET, BATTERY, 0x20)) {
        return None;
    }
    await_reply(&d, |r| is_reply(r, OP_GET_REPLY, BATTERY, 0x02)).and_then(|r| battery(&r))
}

pub fn poll(ctx: &mut PollContext) {
    for pid in PIDS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.page() == 0xFFA2 && c.usage() == 0x0003);
        let Some((percent, charging)) = colls.iter().find_map(read) else { continue };
        let s = DeviceStatus {
            key: format!("poly:{}", hex4(pid)),
            name: "Poly headset".into(),
            kind: DeviceKind::Headset,
            via: "2.4 GHz dongle".into(),
            hw: Some((VID, pid)),
            grace_sec: 180,
            percent,
            charging,
            ..Default::default()
        };
        ctx.add(s, VID, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        assert_eq!(frame(OP_GET, BATTERY, 0x20)[..11], [0x07, 0x01, 0x01, 0x10, 0x06, 0x20, 0, 0, 0x02, 0x0A, 0x1A]);
        let r = [0x07, 0x01, 0x01, 0x10, 0x0B, 0x02, 0, 0, 0x03, 0x0A, 0x1A, 8, 11, 0, 0, 0];
        assert_eq!(battery(&r), Some((80, false)));
        let mut bad = r;
        bad[12] = 1;
        assert_eq!(battery(&bad), None);
        assert_eq!(battery(&frame(OP_GET, BATTERY, 0x20)), None);
    }
}
