//! Razer wireless mice, keyboards and dongles (VID 1532), 90-byte feature report protocol:
//!   [0] status  [1] transaction id  [2..3] remaining packets  [4] protocol type  [5] data size
//!   [6] command class  [7] command id  [8..87] arguments  [88] crc (xor of 2..87)  [89] reserved
//! Battery: class 07 id 80 -> args[1] = 0..255. Charging: class 07 id 84 -> args[1] = 1.
//! Reference: OpenRazer.
use crate::device::{DeviceKind, DeviceStatus, DpiState, PollContext};
use crate::hid::{self, HidColl, HidDev};
use crate::util::{clamp100, guess_kind, hex4, sleep_ms};

fn keyboard_battery_tid(pid: u16) -> u8 {
    match pid {
        0x025C | 0x0271 | 0x0290 | 0x0296 | 0x02BA | 0x02C9 | 0x02D2 | 0x02D5 => 0x9F,
        0x0258 | 0x0292 | 0x0298 | 0x02B9 | 0x02CD | 0x02D4 | 0x02D7 => 0x1F,
        0x025A => 0x3F,
        _ => 0,
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Rz {
    Ok,
    Offline,
    Unsupported,
    NoReply,
}

fn command(d: &HidDev, tid: u8, cls: u8, id: u8, size: u8) -> (Rz, Vec<u8>) {
    command_args(d, tid, cls, id, size, &[])
}

/// One transaction; `args` go into the report's argument area (bytes 8..88). The response's
/// argument area is returned on success.
fn command_args(d: &HidDev, tid: u8, cls: u8, id: u8, size: u8, args: &[u8]) -> (Rz, Vec<u8>) {
    let mut rep = vec![0u8; 91]; // [0] = report id 0, then the 90-byte report
    {
        let r = &mut rep[1..];
        r[1] = tid;
        r[5] = size;
        r[6] = cls;
        r[7] = id;
        let n = args.len().min(80);
        r[8..8 + n].copy_from_slice(&args[..n]);
        let crc = r[2..88].iter().fold(0u8, |a, b| a ^ b);
        r[88] = crc;
    }
    let kb = keyboard_battery_tid(d.coll().pid) != 0;
    let mut send = true;
    let mut res = Rz::NoReply;
    for attempt in 0..8 {
        if send && !d.set_feature(&rep) {
            return (Rz::NoReply, vec![]);
        }
        sleep_ms(if kb {
            5
        } else if attempt == 0 {
            15
        } else {
            40
        });
        send = true;
        res = Rz::NoReply;
        let Some(resp) = d.get_feature(0).filter(|r| r.len() >= 91) else { continue };
        let a = &resp[1..];
        let crc = a[2..88].iter().fold(0u8, |x, y| x ^ y);
        if a[1] != tid || a[2] != 0 || a[3] != 0 || a[4] != 0 || a[5] != size || a[6] != cls || a[7] != id || a[88] != crc {
            continue; // Synapse shares the mailbox
        }
        match a[0] {
            0x01 => send = false, // busy
            0x02 => return (Rz::Ok, a[8..88].to_vec()),
            0x04 => res = Rz::Offline,
            0x03 | 0x05 => return (Rz::Unsupported, vec![]),
            _ => {}
        }
    }
    (res, vec![])
}

fn clean_name(mut n: String) -> String {
    for suf in [" Dongle", " (Wired)", " (Wireless)", " Wireless Receiver", " Receiver", " HyperSpeed Dongle"] {
        if n.len() > suf.len() && n.ends_with(suf) {
            n.truncate(n.len() - suf.len());
        }
    }
    if n.is_empty() { "Razer device".into() } else { n }
}

fn kind(colls: &[HidColl], vid: u16, pid: u16, name: &str) -> DeviceKind {
    // A known keyboard id is a keyboard whatever it calls itself: the DeathStalker V2 Pro reports
    // "DSV2 Pro" and exposes a mouse collection next to the keyboard one (#795).
    if keyboard_battery_tid(pid) != 0 {
        return DeviceKind::Keyboard;
    }
    let n = name.to_lowercase();
    if n.contains("keyboard") || n.contains("blackwidow") || n.contains("huntsman") || n.contains("ornata") || n.contains("deathstalker") {
        return DeviceKind::Keyboard;
    }
    let k = hid::kind_from_collections(colls, vid, pid);
    if k != DeviceKind::Other { k } else { guess_kind(name) }
}

/// Settings value (DWORD): 0 = no DPI chips on the hover card, and mice are not asked for DPI.
pub const DPI_VALUE: &str = "MouseDpi";

pub fn dpi_shown() -> bool {
    crate::util::reg_get_dword(crate::install::TASKBAR.settings_key, DPI_VALUE) != Some(0)
}

/// A DPI write is running: the hover card and the DPI dialog share this, one write at a time.
pub static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Reads the DPI stage table (mouse class 04, command 86): args[1] = active stage token,
/// args[2] = stage count, and from args[3] on 7 bytes per stage: token, X (2, big endian),
/// Y (2, big endian), 2 reserved. Values are kept as X (X = Y on every Razer mouse seen).
fn dpi_read(d: &HidDev, tid: u8) -> Option<DpiState> {
    let (r, a) = command_args(d, tid, 0x04, 0x86, 0x02, &[0]);
    if r != Rz::Ok || a.len() < 3 {
        return None;
    }
    let active_token = a[1];
    let count = a[2] as usize;
    if !(1..=5).contains(&count) || a.len() < 3 + 7 * count {
        return None;
    }
    let mut stages = Vec::with_capacity(count);
    for i in 0..count {
        let b = &a[3 + 7 * i..3 + 7 * (i + 1)];
        let x = u16::from_be_bytes([b[1], b[2]]);
        let y = u16::from_be_bytes([b[3], b[4]]);
        if !(100..=20000).contains(&x) || !(100..=20000).contains(&y) {
            return None;
        }
        stages.push((b[0], x));
    }
    let active = stages.iter().position(|s| s.0 == active_token)?;
    Some(DpiState { active, stages })
}

/// Writes the whole stage table back (class 04, command 06): storage 1 saves it on the mouse.
/// The active token in it is the stage the mouse switches to, so this both picks a stage and
/// applies a changed value of the stage in use.
fn dpi_write(d: &HidDev, tid: u8, st: &DpiState) -> bool {
    if st.stages.is_empty() || st.active >= st.stages.len() {
        return false;
    }
    let mut a = vec![1u8, st.stages[st.active].0, st.stages.len() as u8];
    for (id, v) in &st.stages {
        a.push(*id);
        a.extend_from_slice(&v.to_be_bytes());
        a.extend_from_slice(&v.to_be_bytes());
        a.push(0);
        a.push(0);
    }
    let (r, _) = command_args(d, tid, 0x04, 0x06, 0x02, &a);
    r == Rz::Ok
}

/// Candidate transaction ids for a product (the battery command's list).
fn tids_for(pid: u16) -> Vec<u8> {
    let kb = keyboard_battery_tid(pid);
    if kb != 0 { vec![kb] } else { vec![0x1F, 0x3F, 0xFF, 0x08, 0x9F] }
}

/// Finds the 91-byte feature collection of `vid:pid`, its transaction id, and its DPI table.
fn open_dpi(vid: u16, pid: u16) -> Option<(HidDev, u8, DpiState)> {
    for c in hid::enum_hid() {
        if c.vid != vid || c.pid != pid || c.feat_len() != 91 {
            continue;
        }
        let Some(d) = HidDev::open_feature_only(&c) else { continue };
        for t in tids_for(pid) {
            if let Some(st) = dpi_read(&d, t) {
                return Some((d, t, st));
            }
        }
    }
    None
}

/// Reads the stages without changing anything (the dialog starts from them).
pub fn read_dpi(vid: u16, pid: u16) -> Option<DpiState> {
    open_dpi(vid, pid).map(|(_, _, st)| st)
}

/// Makes `slot` the stage the mouse is on (left-click on the card's chip).
pub fn set_dpi_stage(vid: u16, pid: u16, slot: usize) -> Option<DpiState> {
    let (d, tid, mut st) = open_dpi(vid, pid)?;
    if slot >= st.stages.len() {
        return None;
    }
    st.active = slot;
    if !dpi_write(&d, tid, &st) {
        return None;
    }
    dpi_read(&d, tid)
}

/// Changes the DPI of `slot` and writes the table back. On the stage in use the new value takes
/// effect at once (the write keeps it active); on another stage the mouse keeps its stage.
pub fn set_dpi_value(vid: u16, pid: u16, slot: usize, value: u16) -> Option<DpiState> {
    if !(100..=20000).contains(&value) {
        return None;
    }
    let (d, tid, mut st) = open_dpi(vid, pid)?;
    let s = st.stages.get_mut(slot)?;
    s.1 = value;
    if !dpi_write(&d, tid, &st) {
        return None;
    }
    dpi_read(&d, tid)
}

pub fn poll(ctx: &mut PollContext) {
    let first = ctx.out.len();
    for (vid, pid) in ctx.products(0x1532) {
        for c in ctx.find(vid, pid, |c| c.feat_len() == 91) {
            let Some(d) = HidDev::open_feature_only(&c) else { continue };
            let kb_tid = keyboard_battery_tid(pid);
            let tids: Vec<u8> = if kb_tid != 0 { vec![kb_tid] } else { vec![0x1F, 0x3F, 0xFF, 0x08, 0x9F] };
            let (mut res, mut tid, mut args, mut saw_offline) = (Rz::NoReply, 0u8, vec![], false);
            for t in tids {
                let (r, a) = command(&d, t, 0x07, 0x80, 0x02);
                if r == Rz::Ok {
                    (res, tid, args) = (r, t, a);
                    break;
                }
                saw_offline |= r == Rz::Offline;
            }
            if res != Rz::Ok && saw_offline {
                res = Rz::Offline;
            }
            if res != Rz::Ok && res != Rz::Offline {
                continue;
            }
            let name = clean_name(hid::product_string(&c));
            let mut s = DeviceStatus {
                key: format!("razer:{}", hex4(pid)),
                kind: kind(&ctx.colls, vid, pid, &name),
                name,
                via: "Razer receiver".into(),
                grace_sec: 120,
                ..Default::default()
            };
            if res == Rz::Offline {
                s.connected = false;
            } else {
                s.percent = clamp100((args[1] as i32 * 100 + 127) / 255);
                let (r, ch) = command(&d, tid, 0x07, 0x84, 0x02);
                if r == Rz::Ok {
                    s.charging = ch[1] == 1;
                }
                // Mice keep their DPI stages on board; keyboards and headsets do not answer.
                s.dpi = dpi_shown().then(|| dpi_read(&d, tid)).flatten();
            }
            // Cable + receiver can report the same device; keep a live reading over an offline one.
            if let Some(e) = ctx.out[first..].iter_mut().find(|o| o.name == s.name) {
                if !e.connected && s.connected {
                    e.connected = true;
                    e.percent = s.percent;
                    e.stamp_measurement();
                }
                e.charging |= s.charging;
                ctx.claim(vid, pid);
            } else {
                ctx.add(DeviceStatus { hw: Some((vid, pid)), ..s }, vid, pid);
            }
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::kind;
    use crate::device::DeviceKind;
    use crate::hid::HidColl;

    #[test]
    fn a_keyboard_id_is_a_keyboard_whatever_its_name() {
        // DeathStalker V2 Pro: receiver (0290) and cable (0292) report "DSV2 Pro" and expose a
        // mouse collection next to the keyboard one (#795); the id decides. 0296 / 0298 = TKL.
        for pid in [0x0290, 0x0292, 0x0296, 0x0298] {
            let mouse = HidColl { vid: 0x1532, pid, usage_page: 0x01, usage_id: 0x02, ..Default::default() };
            assert_eq!(kind(&[mouse], 0x1532, pid, "DSV2 Pro"), DeviceKind::Keyboard);
        }
        // An id outside the table keeps the old order: the mouse collection decides.
        let mouse = HidColl { vid: 0x1532, pid: 0x00A4, usage_page: 0x01, usage_id: 0x02, ..Default::default() };
        assert_eq!(kind(&[mouse], 0x1532, 0x00A4, "Razer Mouse Dock Pro"), DeviceKind::Mouse);
    }
}
