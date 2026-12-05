//! Nothing / CMF earbuds: one battery request on their classic serial service.
//!
//!   frame  55 60 01 cmd-lo cmd-hi len 00 seq payload crc-lo crc-hi   (CRC-16/MODBUS over all before)
//!   query  cmd C007, no payload
//!   reply  cmd C007 (or the E001 push): N, then N pairs (02 left / 03 right / 04 case,
//!          bit 7 charging + percent)
//!
//! As the original C++ BatteryHub reads them (GPL-3.0, src/drivers/nothing_ear.cpp, after
//! radiance-project/ear-web, Vadim-Karpenko/ear-tray and pedrordgs/nothing-ear). Not tried on
//! hardware here.
use super::bt_link::{Device, Model, Reading, Socket};
use crate::device::{Buds, DeviceKind};

const SERVICE: u128 = 0xAEAC4A03_DFF5_498F_843A_34487CF133EB;

pub(super) const MODEL: Model = Model { matches, read, kind: DeviceKind::Earbuds, every: super::bt_link::SESSION_EVERY, keep: 660 };

fn matches(d: &Device) -> bool {
    let n = d.name.to_lowercase();
    d.has(SERVICE)
        || (n.contains("nothing") && (n.contains("ear") || n.contains("buds")))
        || ["ear (", "ear 3a", "cmf buds"].iter().any(|s| n.contains(s))
}

fn crc(data: &[u8]) -> u16 {
    data.iter().fold(0xFFFF, |c, &b| (0..8).fold(c ^ u16::from(b), |c, _| if c & 1 != 0 { (c >> 1) ^ 0xA001 } else { c >> 1 }))
}

fn query() -> [u8; 10] {
    let mut f = [0x55, 0x60, 0x01, 0x07, 0xC0, 0x00, 0x00, 0x01, 0x00, 0x00];
    let sum = crc(&f[..8]).to_le_bytes();
    f[8..].copy_from_slice(&sum);
    f
}

/// The buds of one battery frame at the start of `f`.
fn frame(f: &[u8]) -> Option<Buds> {
    if f.get(..3)? != [0x55, 0x60, 0x01] || !matches!(u16::from_le_bytes([*f.get(3)?, *f.get(4)?]), 0xC007 | 0xE001) {
        return None;
    }
    let end = 8 + usize::from(*f.get(5)?);
    if f.get(end..end + 2)? != crc(&f[..end]).to_le_bytes() {
        return None;
    }
    let payload = &f[8..end];
    let pairs = payload.get(1..1 + 2 * usize::from(*payload.first()?))?;
    let mut buds = Buds { left: -1, right: -1, ..Default::default() };
    for p in pairs.as_chunks::<2>().0 {
        let (level, charging) = (i32::from(p[1] & 0x7F), p[1] & 0x80 != 0);
        if level > 100 {
            continue;
        }
        match p[0] {
            0x02 => (buds.left, buds.left_charging) = (level, charging),
            0x03 => (buds.right, buds.right_charging) = (level, charging),
            0x04 => buds.case = Some((level, charging)),
            _ => {}
        }
    }
    Some(buds)
}

fn find(stream: &[u8]) -> Option<Reading> {
    (0..stream.len()).find_map(|at| Reading::earbuds(frame(&stream[at..])?))
}

fn read(d: &Device) -> Option<Reading> {
    let s = Socket::connect(d.addr, SERVICE)?;
    if !s.send(&query()) {
        return None;
    }
    s.read_until(2000, find)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_frame() {
        assert_eq!(crc(b"123456789"), 0x4B37);
        assert_eq!(query()[..8], [0x55, 0x60, 0x01, 0x07, 0xC0, 0x00, 0x00, 0x01]);
        let mut f = vec![0x55, 0x60, 0x01, 0x07, 0xC0, 7, 0, 1, 3, 0x02, 80, 0x03, 0x80 | 75, 0x04, 50];
        let sum = crc(&f);
        f.extend_from_slice(&sum.to_le_bytes());
        let mut stream = vec![0x00, 0x55];
        stream.extend_from_slice(&f);
        let r = find(&stream).unwrap();
        assert_eq!((r.percent, r.charging), (75, true)); // the weaker bud
        assert_eq!(r.buds.unwrap().case, Some((50, false)));
        assert!(find(&f[..f.len() - 1]).is_none());
        f[10] = 81;
        assert!(find(&f).is_none()); // wrong checksum
        assert!(find(&query()).is_none()); // our request read back
    }
}
