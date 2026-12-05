//! Samsung Galaxy Buds: they send their status by themselves once the serial service is open;
//! nothing is written to them. The Galaxy Buds app holding the connection leaves nothing to read.
//!
//!   Buds+ on   FD size-lo size-hi|flags id payload crc-lo crc-hi DD   (size: low 10 bits)
//!   first Buds FE type size id payload crc-lo crc-hi EE
//!   CRC-16/XMODEM over id + payload
//!   id 61: payload[2] left, [3] right, [7] case      id 60: [1] left, [2] right, [6] case
//!
//! As the original C++ BatteryHub reads them (GPL-3.0, src/drivers/galaxy_buds.cpp, after
//! timschneeb/GalaxyBudsClient). Not tried on hardware here.
use super::bt_link::{Device, Model, Reading, SPP, Socket};
use crate::device::{Buds, DeviceKind};

const SERVICE: u128 = 0x2E73A4AD_332D_41FC_90E2_16BEF06523F2;
const LEGACY: u128 = 0x00001102_0000_1000_8000_00805F9B34FD;

pub(super) const MODEL: Model = Model { matches, read, kind: DeviceKind::Earbuds, every: super::bt_link::SESSION_EVERY, keep: 660 };

fn matches(d: &Device) -> bool {
    d.name.to_lowercase().contains("galaxy buds") || d.has(SERVICE) || d.has(LEGACY)
}

fn crc(data: &[u8]) -> u16 {
    data.iter().fold(0, |c, &b| (0..8).fold(c ^ (u16::from(b) << 8), |c, _| if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 }))
}

/// The buds of one status frame at the start of `f`.
fn frame(f: &[u8], legacy: bool) -> Option<Buds> {
    let (start, stop) = if legacy { (0xFE, 0xEE) } else { (0xFD, 0xDD) };
    if *f.first()? != start {
        return None;
    }
    let size = if legacy {
        usize::from(*f.get(2)?)
    } else {
        let header = u16::from_le_bytes([*f.get(1)?, *f.get(2)?]);
        if header & 0x2000 != 0 {
            return None; // a fragment: firmware data only
        }
        usize::from(header & 0x3FF)
    };
    if size < 3 || *f.get(3 + size)? != stop {
        return None;
    }
    let body = &f[3..3 + size]; // id, payload, crc
    let (data, sum) = body.split_at(size - 2);
    if crc(data).to_le_bytes() != sum {
        return None;
    }
    let (&id, payload) = data.split_first()?;
    let first = match id {
        0x61 => 2,
        0x60 => 1,
        _ => return None,
    };
    // 0 = not there; the Buds+ report 101 for an unknown case.
    let level = |i: usize| payload.get(i).filter(|&&v| (1..=100).contains(&v)).map(|&v| i32::from(v));
    Some(Buds {
        left: level(first).unwrap_or(-1),
        right: level(first + 1).unwrap_or(-1),
        case: (!legacy).then(|| level(first + 5)).flatten().map(|p| (p, false)),
        ..Default::default()
    })
}

fn find(stream: &[u8], legacy: bool) -> Option<Reading> {
    (0..stream.len()).find_map(|at| Reading::earbuds(frame(&stream[at..], legacy)?))
}

fn read(d: &Device) -> Option<Reading> {
    [(SERVICE, false), (SPP, false), (LEGACY, true)]
        .into_iter()
        .find_map(|(service, legacy)| Socket::connect(d.addr, service)?.read_until(3000, |b| find(b, legacy)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrap(data: &[u8], legacy: bool) -> Vec<u8> {
        let size = (data.len() + 2) as u8;
        let mut f = if legacy { vec![0xFE, 0, size] } else { vec![0xFD, size, 0] };
        f.extend_from_slice(data);
        f.extend_from_slice(&crc(data).to_le_bytes());
        f.push(if legacy { 0xEE } else { 0xDD });
        f
    }

    #[test]
    fn status_frames() {
        assert_eq!(crc(b"123456789"), 0x31C3);
        let f = wrap(&[0x61, 1, 2, 90, 85, 0, 0, 0, 40], false);
        let r = find(&[&[0xFD, 0x00][..], &f].concat(), false).unwrap();
        let b = r.buds.unwrap();
        assert_eq!((r.percent, b.left, b.right, b.case), (85, 90, 85, Some((40, false))));
        // A bud out of range and an unknown case.
        let b = find(&wrap(&[0x60, 1, 0, 70, 0, 0, 0, 101], false), false).unwrap().buds.unwrap();
        assert_eq!((b.left, b.right, b.case), (-1, 70, None));
        let old = wrap(&[0x61, 0, 0, 60, 65], true);
        assert_eq!(find(&old, true).map(|r| r.percent), Some(60));
        assert!(find(&old, false).is_none());
        assert!(find(&f[..f.len() - 1], false).is_none());
        let mut bad = f.clone();
        bad[6] ^= 1;
        assert!(find(&bad, false).is_none());
    }
}
