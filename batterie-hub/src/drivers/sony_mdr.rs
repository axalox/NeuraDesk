//! Sony Bluetooth headphones and earbuds: the "MDR" protocol of Sony's headphones app, only to ask
//! for the battery.
//!
//!   frame    3E type seq len(4, big-endian) payload sum 3C     sum of type .. payload;
//!            3C / 3D / 3E inside are sent as 3D (byte & EF)
//!   types    01 acknowledge (seq 1 - the acknowledged one), 0C command / reply
//!   asked    00 00 protocol info, 10 00 battery, 10 01 earbuds, 10 0A their case
//!   replies  11 00 level charging | 11 01 left charging right charging | 11 0A level charging
//!   newer    22 00 battery, answered 23 00 level charging (WH-1000XM5 on the second service,
//!            checked on hardware by GooDAnDReaDY, PR #868)
//!
//! As the original C++ BatteryHub reads them (GPL-3.0, src/drivers/sony_headphones.cpp, after
//! Gadgetbridge). Not tried on hardware here.
use super::bt_link::{Device, Model, Reading, Socket};
use crate::device::{Buds, DeviceKind};
use crate::util::Deadline;

const SERVICES: [u128; 2] = [0x96CC203E_5068_46AD_B32D_E316F5E069BA, 0x956C7B26_D49A_4BA8_B03F_B17D393CB6E2];
const ACK: u8 = 0x01;
const COMMAND: u8 = 0x0C;
const SINGLE: u8 = 0x00;
const DUAL: u8 = 0x01;
const CASE: u8 = 0x0A;

pub(super) const MODEL: Model = Model { matches, read, kind: DeviceKind::Headset, every: super::bt_link::SESSION_EVERY, keep: 660 };

fn matches(d: &Device) -> bool {
    // Sony's vendor id alone is also on its game pads: the class has to say audio.
    SERVICES.iter().any(|&s| d.has(s)) || (d.sony && d.audio())
}

fn encode(kind: u8, seq: u8, payload: &[u8]) -> Vec<u8> {
    let mut raw = vec![kind, seq];
    raw.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    raw.extend_from_slice(payload);
    raw.push(raw.iter().fold(0u8, |a, &b| a.wrapping_add(b)));
    let mut out = vec![0x3E];
    for b in raw {
        if (0x3C..=0x3E).contains(&b) {
            out.extend_from_slice(&[0x3D, b & 0xEF]);
        } else {
            out.push(b);
        }
    }
    out.push(0x3C);
    out
}

/// `(type, seq, payload)` of the bytes between a start and an end byte.
fn decode(inner: &[u8]) -> Option<(u8, u8, Vec<u8>)> {
    let mut raw = Vec::new();
    let mut bytes = inner.iter();
    while let Some(&b) = bytes.next() {
        raw.push(if b == 0x3D { bytes.next()? | 0x10 } else { b });
    }
    let (&sum, body) = raw.split_last()?;
    let payload = body.get(6..)?;
    if u32::from_be_bytes(body[2..6].try_into().ok()?) as usize != payload.len() || body.iter().fold(0u8, |a, &b| a.wrapping_add(b)) != sum {
        return None;
    }
    Some((body[0], body[1], payload.to_vec()))
}

/// Takes the first complete frame off `buf`.
fn take(buf: &mut Vec<u8>) -> Option<(u8, u8, Vec<u8>)> {
    loop {
        let end = buf.iter().position(|&b| b == 0x3C)?;
        let message = buf[..end].iter().rposition(|&b| b == 0x3E).and_then(|start| decode(&buf[start + 1..end]));
        buf.drain(..=end);
        if message.is_some() {
            return message;
        }
    }
}

struct Session<'a> {
    socket: &'a Socket,
    end: Deadline,
    seq: u8,
    buf: Vec<u8>,
}

impl Session<'_> {
    /// Sends `request` and waits up to `ms` for the reply starting with `want`.
    fn ask(&mut self, request: &[u8], want: &[u8], ms: u64) -> Option<Vec<u8>> {
        if !self.socket.send(&encode(COMMAND, self.seq, request)) {
            return None;
        }
        let until = Deadline::in_ms(ms.min(u64::from(self.end.left_ms())));
        loop {
            while let Some((kind, seq, payload)) = take(&mut self.buf) {
                if kind == ACK {
                    self.seq = seq; // the headphones expect this one next
                } else if kind == COMMAND {
                    self.socket.send(&encode(ACK, 1u8.wrapping_sub(seq), &[]));
                    if payload.starts_with(want) {
                        return Some(payload);
                    }
                }
            }
            if until.passed() || self.buf.len() > 8192 {
                return None;
            }
            let more = self.socket.recv(until.left_ms())?;
            self.buf.extend(more);
        }
    }
}

fn level(b: u8) -> Option<i32> {
    (b <= 100).then_some(i32::from(b))
}

fn single(p: &[u8]) -> Option<Reading> {
    let &[0x11 | 0x23, SINGLE, percent, charging, ..] = p else { return None };
    Some(Reading::level(level(percent)?, charging == 1))
}

/// Level 0 = that earbud is not connected.
fn dual(p: &[u8]) -> Option<Buds> {
    let &[0x11, DUAL, left, left_chg, right, right_chg, ..] = p else { return None };
    let bud = |b: u8| level(b).filter(|&l| l > 0).unwrap_or(-1);
    Some(Buds { left: bud(left), right: bud(right), left_charging: left_chg == 1, right_charging: right_chg == 1, case: None })
}

fn case(p: &[u8]) -> Option<(i32, bool)> {
    let &[0x11, CASE, percent, charging, ..] = p else { return None };
    Some((level(percent).filter(|&l| l > 0)?, charging == 1))
}

fn session(socket: &Socket, newer: bool) -> Option<Reading> {
    let mut s = Session { socket, end: Deadline::in_ms(4000), seq: 0, buf: Vec::new() };
    s.ask(&[0x00, 0x00], &[0x01], 1200); // some answer nothing until asked this
    if newer && let Some(r) = s.ask(&[0x22, SINGLE], &[0x23, SINGLE], 1200).and_then(|p| single(&p)) {
        return Some(r);
    }
    if let Some(r) = s.ask(&[0x10, SINGLE], &[0x11, SINGLE], 1200).and_then(|p| single(&p)) {
        return Some(r);
    }
    let mut buds = dual(&s.ask(&[0x10, DUAL], &[0x11, DUAL], 1200)?)?;
    buds.case = s.ask(&[0x10, CASE], &[0x11, CASE], 800).and_then(|p| case(&p));
    Reading::earbuds(buds)
}

fn read(d: &Device) -> Option<Reading> {
    SERVICES.iter().find_map(|&service| session(&Socket::connect(d.addr, service)?, service == SERVICES[1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_are_escaped_and_checked() {
        assert_eq!(encode(COMMAND, 0, &[0x10, 0x00]), [0x3E, 0x0C, 0, 0, 0, 0, 2, 0x10, 0, 0x1E, 0x3C]);
        // A level of 62 % is the start byte, so it is escaped.
        let f = encode(COMMAND, 1, &[0x11, 0x00, 0x3E, 0x00]);
        assert!(f.windows(2).any(|w| w == [0x3D, 0x2E]));
        let mut buf = [&[0x55, 0x3C, 0x3E, 0x01][..], &f, &encode(ACK, 1, &[]), &f[..4]].concat();
        let (kind, seq, payload) = take(&mut buf).unwrap();
        assert_eq!((kind, seq), (COMMAND, 1));
        assert_eq!(single(&payload).map(|r| (r.percent, r.charging)), Some((62, false)));
        assert_eq!(take(&mut buf), Some((ACK, 1, vec![])));
        assert_eq!(take(&mut buf), None);
        assert_eq!(buf.len(), 4); // the unfinished frame waits
        let mut bad = f.clone();
        bad[7] ^= 1;
        assert_eq!(take(&mut bad), None);
    }

    #[test]
    fn battery_replies() {
        let b = dual(&[0x11, 0x01, 80, 0, 0, 0]).unwrap();
        assert_eq!((b.left, b.right), (80, -1));
        assert_eq!(case(&[0x11, 0x0A, 55, 1]), Some((55, true)));
        assert!(single(&[0x11, 0x01, 80, 0]).is_none());
        assert!(single(&[0x11, 0x00, 101, 0]).is_none());
        // A WH-1000XM5's reply as captured in PR #868: 15 %.
        let mut captured = vec![0x3E, 0x0C, 0x01, 0, 0, 0, 4, 0x23, 0, 0x0F, 0, 0x43, 0x3C];
        let (_, _, payload) = take(&mut captured).unwrap();
        assert_eq!(single(&payload).map(|r| (r.percent, r.charging)), Some((15, false)));
    }
}
