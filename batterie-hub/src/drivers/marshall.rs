//! Marshall EMBERTON II speaker. Paired it is audio only, so Windows has no level; its Bluetooth LE
//! side has the standard Battery Level, readable without pairing. That side uses a changing address,
//! which the speaker tells on Google Fast Pair's stream of the classic pairing as soon as it opens
//! (`03 01` model id, `03 02` LE address; group, code, 2-byte length, data). Nothing is written.
//!
//! As the original C++ BatteryHub reads it (GPL-3.0, src/drivers/marshall.cpp, tested there on a
//! real speaker). Not tried on hardware here.
use windows::Devices::Bluetooth::BluetoothAddressType;

use super::bt_link::{Device, FAST_PAIR_STREAM, Model, Reading, Socket, le_battery, le_scan};
use crate::device::DeviceKind;

/// Fast Pair model ids checked on hardware.
const EMBERTON_II: u32 = 0x15AE46;

pub(super) const MODEL: Model = Model { matches, read, kind: DeviceKind::Speaker, every: 120, keep: 360 };

fn matches(d: &Device) -> bool {
    d.name.to_lowercase().starts_with("emberton") && d.has(FAST_PAIR_STREAM)
}

/// `(model id, LE address)` once the stream has sent both.
fn identity(stream: &[u8]) -> Option<(u32, u64)> {
    let (mut model, mut address) = (None, None);
    let mut rest = stream;
    while let [group, code, hi, lo, tail @ ..] = rest {
        let len = usize::from(u16::from_be_bytes([*hi, *lo]));
        let Some(data) = tail.get(..len) else { break };
        let number = || data.iter().fold(0u64, |a, &b| a << 8 | u64::from(b));
        match (*group, *code, len) {
            (0x03, 0x01, 3) => model = Some(number() as u32),
            (0x03, 0x02, 6) => address = Some(number()).filter(|&a| a != 0),
            _ => {}
        }
        rest = &tail[len..];
    }
    Some((model?, address?))
}

fn read(d: &Device) -> Option<Reading> {
    let (model, le) = Socket::connect(d.addr, FAST_PAIR_STREAM)?.read_until(2000, identity)?;
    if model != EMBERTON_II {
        return None;
    }
    // Windows only opens a random address it has just heard.
    le_scan(5000, true, move |a| a.BluetoothAddress().is_ok_and(|x| x == le));
    Some(Reading::level(le_battery(le, BluetoothAddressType::Random, true)?, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_identity() {
        let stream = [0x03, 0x01, 0, 3, 0x15, 0xAE, 0x46, 0x04, 0x01, 0, 0, 0x03, 0x02, 0, 6, 0x5A, 1, 2, 3, 4, 5];
        assert_eq!(identity(&stream), Some((EMBERTON_II, 0x5A0102030405)));
        assert_eq!(identity(&stream[..stream.len() - 1]), None);
    }
}
