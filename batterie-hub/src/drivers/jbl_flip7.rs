//! JBL Flip 7 (Harman company id 0057, product 2107): its Bluetooth LE control service, only the
//! read-only speaker info request `AA 11 00`.
//!
//!   reply    AA 12 len 00 tag data     tag 42 product id (2 bytes), 44 battery (bit 7 charging),
//!                                      48 classic address (6 bytes)
//!   commands 92 and 96..99 carry a two-byte length
//!
//! As the original C++ BatteryHub reads it (GPL-3.0, src/drivers/jbl_speaker.cpp, protocol from
//! ffrafat/JBLControl). Not tried on hardware here.
use std::time::Duration;

use windows::Storage::Streams::DataReader;

use super::bt_link::{Device, Model, Reading, le_scan};
use super::moto_buds;
use crate::device::DeviceKind;
use crate::util::Deadline;

/// (service, write, notify)
const SERVICES: [(u128, u128, u128); 1] =
    [(0x65786365_6C70_6F69_6E74_2E636F6D0000, 0x65786365_6C70_6F69_6E74_2E636F6D0002, 0x65786365_6C70_6F69_6E74_2E636F6D0001)];
const PRODUCT: u64 = 0x2107;

pub(super) const MODEL: Model = Model { matches, read, kind: DeviceKind::Speaker, every: 60, keep: 300 };

fn matches(d: &Device) -> bool {
    d.name.to_lowercase().contains("jbl flip 7")
}

#[derive(Default, Debug, PartialEq)]
struct Info {
    product: u64,
    battery: Option<(i32, bool)>,
    address: u64,
}

/// What the complete messages of `stream` say about the speaker.
fn info(stream: &[u8]) -> Info {
    let mut out = Info::default();
    let mut rest = stream;
    while let Some(start) = rest.iter().position(|&b| b == 0xAA) {
        rest = &rest[start..];
        let Some(&cmd) = rest.get(1) else { break };
        let long = cmd == 0x92 || (0x96..=0x99).contains(&cmd);
        let header = if long { 4 } else { 3 };
        let Some(head) = rest.get(..header) else { break };
        let len = head[2..].iter().fold(0usize, |a, &b| a << 8 | usize::from(b));
        let Some(body) = rest.get(header..header + len) else { break };
        if let (0x12, &[0, tag, ref data @ ..]) = (cmd, body) {
            let number = || data.iter().fold(0u64, |a, &b| a << 8 | u64::from(b));
            match (tag, data.len()) {
                (0x42, 2) => out.product = number(),
                (0x44, 1) if data[0] & 0x7F <= 100 => out.battery = Some((i32::from(data[0] & 0x7F), data[0] & 0x80 != 0)),
                (0x48, 6) => out.address = number(),
                _ => {}
            }
        }
        rest = &rest[header + len..];
    }
    out
}

/// The battery, when the answers are from the paired speaker: `heard` is the address that was
/// connected to, `paired` the classic one (which the speaker may report byte-reversed).
fn battery(i: &Info, heard: u64, paired: u64) -> Option<(i32, bool)> {
    let reversed = i.address.swap_bytes() >> 16;
    (i.product == PRODUCT && (heard == paired || i.address == paired || reversed == paired)).then_some(i.battery)?
}

fn ask(address: u64, paired: u64) -> Option<(i32, bool)> {
    let link = moto_buds::open(address, &SERVICES)?;
    if !moto_buds::write(&link, &[0xAA, 0x11, 0x00]) {
        return None;
    }
    let end = Deadline::in_ms(3000);
    while !end.passed() {
        let stream = link.frames.lock().ok()?.concat();
        if let Some(b) = battery(&info(&stream), address, paired) {
            return Some(b);
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    None
}

fn read(d: &Device) -> Option<Reading> {
    let mut candidates = le_scan(2500, false, |a| {
        let jbl = || -> windows::core::Result<bool> {
            let data = a.Advertisement()?.GetManufacturerDataByCompanyId(0x0057)?;
            for i in 0..data.Size()? {
                let reader = DataReader::FromBuffer(&data.GetAt(i)?.Data()?)?;
                if reader.UnconsumedBufferLength()? >= 2 && (reader.ReadByte()?, reader.ReadByte()?) == (0x07, 0x21) {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        jbl().unwrap_or(false)
    });
    candidates.truncate(3); // shortcut: three nearest speakers, so a room full of them stays quick
    candidates.push(d.addr);
    candidates.into_iter().find_map(|a| ask(a, d.addr)).map(|(percent, charging)| Reading::level(percent, charging))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaker_info() {
        let paired = 0x0102_0304_0506;
        let stream = [
            0x00, 0xAA, 0x12, 4, 0, 0x42, 0x21, 0x07, 0xAA, 0x92, 0, 1, 0x00, 0xAA, 0x12, 3, 0, 0x44, 0x80 | 66, 0xAA, 0x12, 8, 0, 0x48, 6, 5, 4, 3, 2,
            1,
        ];
        let i = info(&stream);
        assert_eq!(i, Info { product: PRODUCT, battery: Some((66, true)), address: 0x0605_0403_0201 });
        assert_eq!(battery(&i, 0xAABB, paired), Some((66, true))); // reversed address
        assert_eq!(battery(&i, 0xAABB, 0x99), None); // another speaker
        assert_eq!(battery(&info(&stream[..19]), paired, paired), Some((66, true)));
        assert_eq!(battery(&info(&stream[..18]), paired, paired), None);
    }
}
