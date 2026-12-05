//! Mice on CompX's "report 8" protocol (VID 3554, CompX's ODM id, ATK's 373B and Pulsar's 3710): Pulsar X2 V2 /
//! X2H / X2A / Xlite V3, XS-1 TenZ, Kysona M600, ATK VXE R1 SE+, VXE Dragonfly R1 Pro (Max) and the LAMZU
//! Atlantis / Thorn generation on the "LAMZU 4K Receiver", and the Attack Shark R11 Ultra. Each product id is listed explicitly;
//! nothing else on these vendor ids gets a frame (3554:FA09 is an AULA keyboard receiver, aula.rs; on the shared
//! 3554:FB40 only a 17-byte FF02:0002 collection is asked, AULA's reports there are 20 bytes).
//!
//! Protocol and ids as documented by the Linux kernel's hid-pulsar driver (GPL-2.0+,
//! drivers/hid/hid-pulsar.c and hid-ids.h, formerly hid-kysona), vxe-r1-pro-max-battery (MIT,
//! github.com/S1berla/vxe-r1-pro-max-battery, docs/protocol.md, verified on 3554:F58A) and
//! HaloBattery (MIT, github.com/HeyOkay/HaloBattery, providers/compx.py and providers/lamzu.py for
//! the LAMZU 3554:F510 / F50F ids, from OpenMouse-Project/mouse-protocol's Atlantis notes), and as
//! used by the original C++ BatteryHub (GPL-3.0, src/drivers/kysona.cpp); implemented here from
//! those facts. On interface 1, vendor collection FF02:0002 (17-byte input and output report 08):
//!
//!   request  08 CC 00 ... 00 SS          SS (byte 16) = 0x55 - sum(bytes 0..15)
//!   cmd 03   reply [6] = 1 when the mouse is linked to the receiver, 0 when it is not
//!   cmd 04   reply [6] = level 0..100, [7] = 1 on USB power (charging), [8..9] = mV (big endian)
//!
//! A reply counts only with the echoed command and a valid checksum. Read-only: no setting is
//! written. A mouse that is off or asleep is left out (the app keeps its last level, dimmed).
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};
use crate::util::Deadline;

const LEN: usize = 17;
const REPORT: u8 = 0x08;
pub const CMD_STATUS: u8 = 0x03;
pub const CMD_POWER: u8 = 0x04;
const REPLY_MS: u64 = 300;
/// Nothing answered at all (receiver without this protocol, or link down): ask again after this.
const SILENT_QUERY_EVERY: Duration = Duration::from_secs(60);

struct Product {
    vid: u16,
    pid: u16,
    name: &'static str,
    /// Receiver and cable of one mouse share the group, so a charging mouse is listed once.
    group: &'static str,
    cable: bool,
}

const fn p(vid: u16, pid: u16, name: &'static str, group: &'static str, cable: bool) -> Product {
    Product { vid, pid, name, group, cable }
}

const PRODUCTS: [Product; 92] = [
    p(0x3554, 0xF5BC, "Dark Project ME5 Pro", "darkproject-me5", false),
    // Redragon M916 family (K1NG), also Machenike's L7 Air 4K: receiver and cable, the same 08 04
    // read tested on an M916-ULT by MouseBatteryIndicator
    // (github.com/yassine-akkari/MouseBatteryIndicator, README "Protocol").
    p(0x3554, 0xF54F, "Wireless mouse", "m916", false),
    p(0x3554, 0xF54D, "Wireless mouse", "m916", true),
    p(0x3554, 0xF508, "Pulsar mouse", "pulsar1k", false),
    p(0x3554, 0xF509, "Pulsar mouse", "pulsar4k", false),
    p(0x3554, 0xF507, "Pulsar mouse", "pulsar-cable", true),
    p(0x3554, 0xF57C, "Kysona M600", "m600", false),
    // Shared by the Kysona M600 v2, Redragon K1NG Pro / M913 and Taidu TSG808 (issue #87).
    p(0x3554, 0xF5D5, "Wireless mouse", "m600v2", false),
    p(0x3554, 0xF57D, "Kysona M600", "m600", true),
    p(0x373B, 0x1085, "VXE R1 SE+", "r1se", false),
    p(0x3554, 0xF58F, "VXE R1 SE+", "r1se", true),
    p(0x3554, 0xF58A, "VXE Dragonfly R1", "r1pro", false),
    p(0x3554, 0xF58C, "VXE Dragonfly R1", "r1pro", true),
    // Six LAMZU models (Atlantis OG V2 / Mini / Mini Pro, Thorn, Maya, Paro) share these ids.
    p(0x3554, 0xF510, "LAMZU mouse", "lamzu4k", false),
    p(0x3554, 0xF50F, "LAMZU mouse", "lamzu4k", true),
    // Zaopin ZPW MAX 8K receiver: confirmed on hardware by Joule (MIT, github.com/DillanCidral/Joule,
    // CompxProvider and docs/supported-devices.md); other Zaopin mice share it.
    p(0x3554, 0xF527, "Zaopin mouse", "zaopin8k", false),
    p(0x3554, 0xF524, "Zaopin mouse", "zaopin1k", false), // #348
    p(0x3554, 0xF526, "Zaopin mouse", "zaopin1k", true),
    // ATK NK receiver: measured on an ATK A9 SE by HaloBattery (providers/pulsar.py, issue #347),
    // also listed by Joule; other ATK mice share it.
    p(0x373B, 0x10C9, "ATK mouse", "atk10c9", false),
    // ATK Dragonfly A9 Mini+ on the "Wireless mouse 8k dongle-L": checked on hardware.
    p(0x373B, 0x1278, "ATK mouse", "atk8k", false),
    // ATK A9 Air+ on the "Wireless mouse 8k NANO dongle-L" (#940): its owner reads it with these
    // frames in battery-hub (src/main/hid/drivers/kysona.js). Not tried on hardware here.
    p(0x373B, 0x1279, "ATK A9 Air+", "atk1279", false),
    // Pulsar XS-1 8K Gen.2 receiver and its wired TenZ identity; both use report 8.
    p(0x3710, 0x5406, "Pulsar TenZ", "pulsar-xs1", false),
    // Pulsar Link 8K dongle: listed for this read by myfinder-device-battery (pulsar.py); not tried here.
    p(0x3710, 0x5501, "Pulsar wireless mouse", "pulsar-link8k", false),
    // 3710:3415 / interface 1 / FF02:0002 (17-byte reports), verified with the original BatteryHub.
    p(0x3710, 0x3415, "Pulsar TenZ", "pulsar-xs1", true),
    // Attack Shark R11 Ultra: receiver and cable, verified on both by AS-R11Ultra-Battery-Tray (MIT,
    // github.com/pixelinterest/AS-R11Ultra-Battery-Tray, protocol.md).
    p(0x3554, 0xFB44, "Attack Shark R11 Ultra", "r11ultra", false),
    p(0x3554, 0xFB43, "Attack Shark R11 Ultra", "r11ultra", true),
    // VGN Dragonfly 4K receiver and cable (the VXE R1 Pro on it), from HaloBattery
    // (providers/pulsar.py, its issue #323); the same FF02:0002 17-byte collection (issues #435, #506).
    p(0x3554, 0xF505, "VGN Dragonfly", "vgn4k", false),
    p(0x3554, 0xF506, "VGN Dragonfly", "vgn4k", true),
    // Hitscan Hyperlight: 1K receiver 0200, cable 0100 and the older 8K dongle 0300 with this
    // layout, mapped from USB captures of Hitscan Utility by sopparus/hitscan-battery and listed by
    // HaloBattery (providers/pulsar.py, verified in its #158). The newer 8K dongle has no FF02:0002
    // collection and is read by hitscan.rs.
    p(0x3770, 0x0200, "Hitscan Hyperlight", "hitscan", false),
    p(0x3770, 0x0300, "Hitscan Hyperlight", "hitscan", false),
    p(0x3770, 0x0100, "Hitscan Hyperlight", "hitscan", true),
    // Scyrox "Turbo 8k" dongle, also under Attack Shark, KSN and EWEADN 8K mice (#223, #526, #546,
    // #598, #662); read on a Scyrox V8S in OpenMouse mouse-protocol (AGPL-3.0, docs/scyrox-v8s-testing.md).
    p(0x3554, 0xF517, "Wireless mouse", "f517", false),
    // The VXE R1 SE+ receiver (#415, #597, #640, #765), verified in OpenMouse mouse-protocol
    // (src/drivers/atk).
    p(0x3554, 0xF58E, "VXE R1 SE+", "r1se", false),
    // GravaStar Mercury X PRO receiver (#646, #665): id from GravaStar's Control Hub, as listed in
    // OpenMouse mouse-protocol (src/drivers/gravastar).
    p(0x3554, 0xF54B, "GravaStar Mercury X", "mercuryx-f54b", false),
    // ATK X1 Ultimate 2.0+ (#752): ATK HUB's device table, as extracted in OpenMouse mouse-protocol.
    p(0x373B, 0x1286, "ATK X1 Ultimate", "atk1286", false),
    // VXE MAD R: "MAD 1K Dongle" 104D, "MAD 8K DONGLE" 1040 (#544) and the USB cable 103F ("MAD R")
    // are one mouse, so they share a group. Cable and 1K dongle checked on hardware by the author of
    // PR #865; the 8K dongle exposes the same FF02:0002 17/17 collection (#544) and is listed with
    // the cable by github.com/dkbednarczyk/madr (Apache-2.0).
    p(0x373B, 0x104D, "VXE MAD R", "madr", false),
    p(0x373B, 0x1040, "VXE MAD R", "madr", false),
    p(0x373B, 0x103F, "VXE MAD R", "madr", true),
    // Not confirmed per id: receivers reported with the same collections (FF02:0002 17/17 plus
    // FF03..FF05). Only the read-only commands 03 and 04 are sent and only a checksummed reply
    // counts; a receiver that does not answer is left out.
    p(0x3554, 0xF53E, "Dark Project Nexus", "f53e", false), // #52, #614
    p(0x3554, 0xF55D, "Redragon mouse", "f55d", false), // #655, #656
    p(0x3554, 0xFB3F, "IO Aurora Pro", "fb3f", false), // #626, #673
    p(0x3554, 0xFB50, "VGN DragonFly F1 SE", "fb50", false), // #701
    p(0x3554, 0xFB5C, "Kreo Anzu", "fb5c", false), // #739
    p(0x3554, 0xF503, "VGN / ATK Dragonfly F1", "f503", false), // #298, #711, #722
    p(0x3554, 0xF5E4, "Monka mouse", "f5e4", false),
    p(0x379A, 0x3328, "HATOR Quasar 3 PRO", "quasar3pro", false),
    p(0x3554, 0xFB40, "IO Aurora Pro", "fb40", false), // receiver id shared with AULA keyboards
    p(0x3554, 0xFB2A, "Akko mouse", "fb2a", false),
    p(0x379A, 0x0CEC, "HATOR Quasar 3 Ultra", "quasar3ultra", false),
    p(0x379A, 0x3319, "HATOR Quasar 3 Ultima", "quasar3ultima", false), // #831
    p(0x373B, 0x11F4, "ATK Dragonfly A9 NB Ultra", "atk11f4", false),
    // ATK X1 Pro / Pro Max dongle: read on hardware by HaloBattery (its #230), also listed by BrimDeck.
    p(0x373B, 0x101A, "ATK mouse", "atk101a", false),
    // DELUX receiver: in BrimDeck's list of the receivers its driver reads with this frame.
    p(0x3554, 0xFB23, "DELUX mouse", "fb23", false),
    // Not confirmed on this id: reported with the same collections as the other HATOR receivers.
    p(0x379A, 0x3901, "HATOR Pulsar 3 Ultra", "pulsar3ultra", false),
    // HATOR Pulsar 3 PRO Wireless receiver: the same FF02:0002 17/17 collection on interface 1 with
    // FF03..FF05 beside it, from the device request of its owner.
    p(0x379A, 0x3904, "HATOR Pulsar 3 PRO", "pulsar3pro", false),
    // Not confirmed on these ids either: reported with the CompX receivers' collections.
    p(0x379A, 0x0CF0, "HATOR Quasar 3WL", "quasar3wl", false),
    p(0x260D, 0x1156, "DAREU CM610 MAX", "cm610max", false), // #926
    p(0x260D, 0x1115, "DAREU A950 PRO", "a950pro", false), // #1027, both queries sent by its owner
    p(0x260D, 0x1261, "DAREU AE6 V2", "ae6v2", false), // #927
    // MpandaMouse 4K (#856): read by the original C++ BatteryHub, as its reporter confirms there.
    p(0x3554, 0xF5AC, "MpandaMouse 4K", "f5ac", false),
    // Read by the original C++ BatteryHub 1.1.1 on these same frames: Lunacy One and the AJ179 V2
    // receiver (its CompX driver asks every 3554 receiver), Zenith Pro on its receiver and cable (src/drivers/zenith.cpp,
    // observed on hardware there) and ENDORFY LIV Plus (src/drivers/endorfy.cpp).
    p(0x3554, 0xF53C, "Lunacy One", "f53c", false),
    p(0x3554, 0xF514, "AJAZZ AJ179 V2", "f514", false),
    p(0x260D, 0x1114, "Zenith Pro", "zenith", false),
    p(0x260D, 0x1143, "Zenith Pro", "zenith", true),
    p(0x3299, 0x00A7, "ENDORFY LIV Plus Wireless", "liv-plus", false),
    // From the original C++ BatteryHub 1.1.1 (src/drivers/corsair.cpp, kysona.cpp, dareu.cpp).
    p(0x1B1C, 0x2B2A, "Corsair Sabre V2 Pro", "corsair-sabre-v2pro", false),
    p(0x1B1C, 0x2B34, "Corsair Sabre V2 Pro MG", "corsair-sabre-v2pro-mg", false),
    p(0x373B, 0x1272, "ATK mouse", "atk1272", false),
    p(0x260D, 0x1196, "DAREU A950 Wing", "a950wing", true),
    p(0x260D, 0x1154, "DAREU A950 Wing", "a950wing", false),
    // The CHERRY XTRFY 1K receiver, captured on these frames for the original (src/drivers/cherry.cpp).
    p(0x046A, 0x0330, "CHERRY XTRFY mouse", "cherry-xtrfy", false),
    // VGN HUB's "da" family receivers, from the original's vgn_table.inc: the same report 8 power read.
    p(0x3554, 0xF50B, "VGN mouse", "vgn-f50b", false),
    p(0x3554, 0xFB3E, "VGN Y2 Ultra", "vgn-fb3e", false),
    p(0x3554, 0xFB49, "VGN mouse", "vgn-fb49", false),
    p(0x3554, 0xFB4A, "VGN UFO Pro", "vgn-fb4a", false),
    p(0x3554, 0xFB4B, "VGN UFO Ultra", "vgn-fb4b", false),
    p(0x3554, 0xFB52, "VGN Y2 Master", "vgn-fb52", false),
    p(0x3554, 0xFB54, "VGN Y2 Pro Max", "vgn-fb54", false),
    p(0x3554, 0xFB56, "VGN F2 Master", "vgn-fb56", false),
    p(0x3554, 0xFB58, "VGN mouse", "vgn-fb58", false),
    p(0x391D, 0x102D, "VGN Dragonfly F2 MasterGT", "vgn-102d", false),
    p(0x391D, 0x1039, "VGN Dragonfly 3 MINI SE+", "vgn-1039", false),
    p(0x391D, 0x1A05, "VGN mouse", "vgn-1a05", false),
    p(0x391D, 0x1A1A, "VGN Dragonfly 3 MasterGT", "vgn-1a1a", false),
    p(0x391D, 0x1A2F, "VGN Dragonfly Y2 V2 MasterGT", "vgn-1a2f", false),
    p(0x391D, 0x1A30, "VGN Dragonfly F2 Turbo", "vgn-1a30", false),
    p(0x391D, 0x1A31, "VGN Dragonfly F2 Turbo+", "vgn-1a31", false),
    p(0x391D, 0x1A32, "VGN Dragonfly F1 V2 SE+", "vgn-1a32", false),
    // Not confirmed on this id: the PWNage receiver reports the CompX receivers' collections
    // (FF02:0002 17/17 plus FF03..FF05), from the device request of its owner.
    p(0x3662, 0x2012, "PWNage Symm 3", "pwnage-symm3", false),
    // Not confirmed on these ids either: their owners' reports show the same collections.
    p(0x3710, 0x5504, "Pulsar wireless mouse", "pulsar-5504", false),
    p(0x3738, 0x00B0, "ENDORFY LIV Wireless", "liv", false),
    p(0x379A, 0x3308, "HATOR Quasar 3UL", "quasar3ul", false),
];

pub fn checksum(b: &[u8]) -> u8 {
    b[..LEN - 1].iter().fold(0x55u8, |a, &x| a.wrapping_sub(x))
}

pub fn request(cmd: u8) -> [u8; LEN] {
    let mut r = [0u8; LEN];
    r[0] = REPORT;
    r[1] = cmd;
    r[LEN - 1] = checksum(&r);
    r
}

fn valid(r: &[u8], cmd: u8) -> bool {
    r.len() >= LEN && r[0] == REPORT && r[1] == cmd && r[LEN - 1] == checksum(r)
}

/// Reply to cmd 03: Some(mouse linked).
pub fn parse_status(r: &[u8]) -> Option<bool> {
    (valid(r, CMD_STATUS) && r[6] <= 1).then(|| r[6] == 1)
}

/// Reply to cmd 04: Some((level, on power, millivolts)).
pub fn parse_power(r: &[u8]) -> Option<(i32, bool, i32)> {
    (valid(r, CMD_POWER) && r[6] <= 100 && r[7] <= 1).then(|| (r[6] as i32, r[7] == 1, ((r[8] as i32) << 8) | r[9] as i32))
}

fn parse_reply<T>(cmd: u8, r: &[u8], parse: fn(&[u8]) -> Option<T>) -> Option<T> {
    if r.len() >= LEN && r[..LEN] == request(cmd) {
        return None;
    }
    parse(r)
}

fn query<T>(d: &HidDev, cmd: u8, parse: fn(&[u8]) -> Option<T>) -> Option<T> {
    d.flush();
    if !d.write(&request(cmd)) {
        return None;
    }
    let end = Deadline::in_ms(REPLY_MS);
    while !end.passed() {
        if let Some(v) = d.read(end.left_ms()).and_then(|r| parse_reply(cmd, &r, parse)) {
            return Some(v);
        }
    }
    None
}

enum Reading {
    Power(i32, bool, i32),
    /// The receiver answered: no mouse linked, or linked but the mouse did not answer.
    Away,
}

fn read(c: &HidColl) -> Option<Reading> {
    let d = HidDev::open(c)?;
    let linked = query(&d, CMD_STATUS, parse_status);
    if linked == Some(false) {
        return Some(Reading::Away);
    }
    match query(&d, CMD_POWER, parse_power) {
        Some((level, power, mv)) => Some(Reading::Power(level, power, mv)),
        None => linked.map(|_| Reading::Away),
    }
}

static NEXT_TRY: Mutex<Option<HashMap<(u16, u16), Instant>>> = Mutex::new(None);

/// Last level each mouse reported on battery, for mice whose level reads high while charging.
static ON_BATTERY: Mutex<Option<HashMap<String, i32>>> = Mutex::new(None);

/// Mice whose own level reads high while charging.
fn level_rises_on_charge(prod: &Product) -> bool {
    prod.group == "madr"
}

/// The charger raises the voltage the mouse's level comes from, so on the cable it reads high (a
/// MAD R at 70 % says 90-95 % at once, and stays there until the charge is done). While charging,
/// the level last read on battery is shown, or none when there is none. 100 % passes: the mouse
/// says it when the charge has finished.
fn shown_level(on_battery: &mut Option<i32>, level: i32, charging: bool) -> i32 {
    if !charging {
        *on_battery = Some(level);
        return level;
    }
    if level >= 100 {
        return level;
    }
    on_battery.unwrap_or(-1)
}

fn key(prod: &Product) -> String {
    format!("compx:{}", prod.group)
}

fn presence_anchor(ctx: &PollContext, prod: &Product, vid: u16, pid: u16) -> (u16, u16) {
    if prod.cable && vid == 0x3710 && ctx.colls.iter().any(|c| c.vid == vid && c.pid == 0x5406) { (vid, 0x5406) } else { (vid, pid) }
}

fn add_or_merge(ctx: &mut PollContext, mut s: DeviceStatus, prod: &Product, vid: u16, pid: u16) {
    if let Some(existing) = ctx.out.iter_mut().find(|o| o.key == s.key) {
        if prod.cable && vid == 0x3710 {
            existing.percent = s.percent;
            s.stamp_measurement();
            existing.measured_at = s.measured_at;
            existing.millivolts = s.millivolts;
            existing.charging = s.charging;
            existing.via = std::mem::take(&mut s.via);
        } else {
            existing.charging |= s.charging;
        }
        ctx.claim(vid, pid);
    } else {
        ctx.add(s, vid, pid);
    }
}

fn battery_collection(vid: u16, c: &HidColl) -> bool {
    if vid == 0x3710 || (vid == 0x3554 && c.pid == 0xF5BC) {
        c.page() == 0xFF02 && c.usage() == 0x0002 && c.iface == 1 && c.in_len() as usize == LEN && c.out_len() as usize == LEN
    } else if vid == 0x3554 && c.pid == 0xFB40 {
        c.page() == 0xFF02 && c.usage() == 0x0002 && c.in_len() as usize == LEN && c.out_len() as usize == LEN
    } else {
        c.page() >= 0xFF00 && c.in_len() as usize == LEN && c.out_len() as usize == LEN
    }
}

pub fn poll(ctx: &mut PollContext) {
    for prod in &PRODUCTS {
        let (vid, pid) = (prod.vid, prod.pid);
        if ctx.is_claimed(vid, pid) {
            continue;
        }
        let mut colls = ctx.find(vid, pid, |c| battery_collection(vid, c));
        if colls.is_empty() {
            continue;
        }
        // FF02:0002 on interface 1 is the battery channel; other 17-byte vendor collections come after.
        colls.sort_by_key(|c| !(c.page() == 0xFF02 && c.usage() == 0x0002 && c.iface == 1));
        let due = {
            let mut g = NEXT_TRY.lock().unwrap_or_else(|e| e.into_inner());
            g.get_or_insert_with(HashMap::new).get(&(vid, pid)).is_none_or(|t| Instant::now() >= *t)
        };
        if !due {
            continue;
        }
        let reading = colls.iter().find_map(read);
        {
            let mut g = NEXT_TRY.lock().unwrap_or_else(|e| e.into_inner());
            let m = g.get_or_insert_with(HashMap::new);
            if reading.is_none() {
                m.insert((vid, pid), Instant::now() + SILENT_QUERY_EVERY);
            } else {
                m.remove(&(vid, pid));
            }
        }
        let Some(Reading::Power(level, power, mv)) = reading else {
            if reading.is_some() {
                ctx.claim(vid, pid); // off or asleep: the app keeps the last level
            }
            continue;
        };
        let logical_key = key(prod);
        // Pulsar's reply byte 7 is authoritative for both USB and radio. Other cable drivers may
        // omit that bit, so preserve their established cable-means-powered behavior.
        let charging = if vid == 0x3710 { power } else { power || prod.cable };
        let level = if level_rises_on_charge(prod) {
            let mut g = ON_BATTERY.lock().unwrap_or_else(|e| e.into_inner());
            let m = g.get_or_insert_with(HashMap::new);
            let mut on_battery = m.get(&logical_key).copied();
            let shown = shown_level(&mut on_battery, level, charging);
            if let Some(l) = on_battery {
                m.insert(logical_key.clone(), l);
            }
            shown
        } else {
            level
        };
        // Keep the receiver as the presence anchor when it is also plugged in. That gives the
        // last-known reading its grace period if the mouse briefly reconnects after cable removal.
        let s = DeviceStatus {
            key: logical_key,
            name: prod.name.into(),
            kind: DeviceKind::Mouse,
            via: if prod.cable { "USB cable" } else { "2.4 GHz receiver" }.into(),
            percent: level,
            charging,
            millivolts: mv,
            hw: Some(presence_anchor(ctx, prod, vid, pid)),
            grace_sec: 1800,
            ..Default::default()
        };
        add_or_merge(ctx, s, prod, vid, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(bytes: &[u8]) -> Vec<u8> {
        let mut f = vec![0u8; LEN];
        f[..bytes.len()].copy_from_slice(bytes);
        f[LEN - 1] = checksum(&f);
        f
    }

    #[test]
    fn requests() {
        // vxe-r1-pro-max-battery docs/protocol.md
        let r = request(CMD_STATUS);
        assert_eq!(r[..2], [0x08, 0x03]);
        assert_eq!(r[16], 0x4A);
        assert!(r[2..16].iter().all(|&b| b == 0));
        assert_eq!(request(CMD_POWER)[16], 0x49);
    }

    #[test]
    fn status_reply() {
        // Online reply recorded on 3554:F58A (vxe-r1-pro-max-battery).
        let r = [0x08, 0x03, 0, 0, 0, 0x01, 0x01, 0xC5, 0x1B, 0x07, 0, 0, 0, 0, 0, 0, 0x61];
        assert_eq!(parse_status(&r), Some(true));
        assert_eq!(parse_status(&frame(&[0x08, 0x03, 0, 0, 0, 0x01, 0x00])), Some(false));
        let mut bad = r;
        bad[16] = 0x62;
        assert_eq!(parse_status(&bad), None);
    }

    #[test]
    fn power_reply() {
        // 95 %, on battery, 0x101A mV (kernel layout; the doc's example has a mistyped checksum).
        let r = frame(&[0x08, 0x04, 0, 0, 0, 0x02, 0x5F, 0x00, 0x10, 0x1A]);
        assert_eq!(parse_power(&r), Some((95, false, 4122)));
        assert_eq!(parse_power(&frame(&[0x08, 0x04, 0, 0, 0, 0x02, 0x40, 0x01, 0x10, 0x60])), Some((64, true, 4192)));
        assert_eq!(parse_power(&frame(&[0x08, 0x04, 0, 0, 0, 0x02, 0x65, 0x00])), None); // 101 %
        assert_eq!(parse_power(&frame(&[0x08, 0x03, 0, 0, 0, 0x02, 0x40, 0x00])), None); // other command
        assert_eq!(parse_power(&r[..10]), None);
    }

    #[test]
    fn me5_8k_captured_replies() {
        let status = [0x08, 0x03, 0, 0, 0, 0x01, 0x01, 0x51, 0x48, 0x4A, 0, 0, 0, 0, 0, 0, 0x65];
        let power = [0x08, 0x04, 0, 0, 0, 0x02, 0x1E, 0, 0x0E, 0x88, 0, 0, 0, 0, 0, 0, 0x93];
        let power_next = [0x08, 0x04, 0, 0, 0, 0x02, 0x1E, 0, 0x0E, 0x8D, 0, 0, 0, 0, 0, 0, 0x8E];
        assert_eq!(parse_status(&status), Some(true));
        let offline = [0x08, 0x03, 0, 0, 0, 0x01, 0, 0x51, 0x48, 0x4A, 0, 0, 0, 0, 0, 0, 0x66];
        assert_eq!(parse_status(&offline), Some(false));
        assert_eq!(parse_power(&offline), None);
        assert_eq!(parse_power(&power), Some((30, false, 3720)));
        assert_eq!(parse_power(&power_next), Some((30, false, 3725)));
        let mut bad = power;
        bad[16] ^= 1;
        assert_eq!(parse_power(&bad), None);
        assert_eq!(parse_power(&power[..16]), None);
    }

    #[test]
    fn request_echo_is_not_a_battery_or_link_reply() {
        assert_eq!(parse_reply(CMD_STATUS, &request(CMD_STATUS), parse_status), None);
        assert_eq!(parse_reply(CMD_POWER, &request(CMD_POWER), parse_power), None);
        assert_eq!(parse_power(&frame(&[0x08, 0x04, 0, 0, 0, 2, 0, 0, 0x0D, 0xAC])), Some((0, false, 3500)));
        assert_eq!(parse_status(&frame(&[0x08, 0x03, 0, 0, 0, 1, 0])), Some(false));
    }

    #[test]
    fn me5_8k_uses_only_its_confirmed_channel_and_identity() {
        let prod = PRODUCTS.iter().find(|p| p.vid == 0x3554 && p.pid == 0xF5BC).unwrap();
        assert_eq!(prod.name, "Dark Project ME5 Pro");
        assert_eq!(key(prod), "compx:darkproject-me5");
        assert!(!prod.cable);
        assert!(!PRODUCTS.iter().any(|p| p.vid == 0x3554 && matches!(p.pid, 0xF5B9 | 0xFB2D)));
        let coll = HidColl {
            vid: prod.vid,
            pid: prod.pid,
            iface: 1,
            usage_page: 0xFF02,
            usage_id: 0x0002,
            input_len: 17,
            output_len: 17,
            ..Default::default()
        };
        assert!(battery_collection(prod.vid, &coll));
        assert!(!battery_collection(prod.vid, &HidColl { iface: 2, ..coll.clone() }));
        assert!(!battery_collection(prod.vid, &HidColl { usage_page: 0xFF06, ..coll.clone() }));
        assert!(!battery_collection(prod.vid, &HidColl { usage_id: 0, ..coll.clone() }));
        assert!(!battery_collection(prod.vid, &HidColl { input_len: 49, ..coll.clone() }));
        assert!(!battery_collection(prod.vid, &HidColl { output_len: 49, ..coll }));
    }

    #[test]
    fn only_listed_ids() {
        assert!(PRODUCTS.iter().all(|p| !(p.vid == 0x3554 && p.pid == 0xFA09)));
        assert!(PRODUCTS.iter().any(|p| p.pid == 0xF58C && p.cable));
        assert!(PRODUCTS.iter().any(|p| p.pid == 0xF510 && !p.cable));
        assert!(PRODUCTS.iter().any(|p| p.vid == 0x3710 && p.pid == 0x5406 && p.name == "Pulsar TenZ"));
        assert!(PRODUCTS.iter().any(|p| p.vid == 0x3710 && p.pid == 0x3415 && p.cable));
    }

    #[test]
    fn pulsar_uses_only_its_validated_battery_collection() {
        let coll =
            |iface, page, usage| HidColl { iface, usage_page: page, usage_id: usage, input_len: LEN as u16, output_len: LEN as u16, ..Default::default() };
        assert!(battery_collection(0x3710, &coll(1, 0xFF02, 0x0002)));
        assert!(!battery_collection(0x3710, &coll(2, 0xFF02, 0x0002)));
        assert!(!battery_collection(0x3710, &coll(1, 0xFF03, 0x0002)));
        assert!(!battery_collection(0x3710, &coll(1, 0xFF02, 0x0003)));
        assert!(battery_collection(0x3554, &coll(2, 0xFF03, 0x0002)));
    }

    #[test]
    fn pulsar_cable_and_receiver_keep_one_identity_and_charge_state() {
        let receiver = PRODUCTS.iter().find(|p| p.vid == 0x3710 && p.pid == 0x5406).unwrap();
        let cable = PRODUCTS.iter().find(|p| p.vid == 0x3710 && p.pid == 0x3415).unwrap();
        assert_eq!(key(receiver), key(cable));

        let mut ctx = PollContext::default();
        ctx.colls.push(HidColl { vid: receiver.vid, pid: receiver.pid, ..Default::default() });
        ctx.add(
            DeviceStatus {
                key: key(receiver),
                name: receiver.name.into(),
                percent: 95,
                charging: false,
                via: "2.4 GHz receiver".into(),
                hw: Some((receiver.vid, receiver.pid)),
                ..Default::default()
            },
            receiver.vid,
            receiver.pid,
        );
        assert_eq!(presence_anchor(&ctx, cable, cable.vid, cable.pid), (receiver.vid, receiver.pid));
        add_or_merge(
            &mut ctx,
            DeviceStatus { key: key(cable), name: cable.name.into(), percent: 95, charging: true, via: "USB cable".into(), ..Default::default() },
            cable,
            cable.vid,
            cable.pid,
        );
        assert_eq!(ctx.out.len(), 1);
        assert_eq!(ctx.out[0].key, "compx:pulsar-xs1");
        assert_eq!(ctx.out[0].via, "USB cable");
        assert!(ctx.out[0].charging);
        assert_eq!(ctx.out[0].hw, Some((receiver.vid, receiver.pid)));
        assert!(ctx.is_claimed(cable.vid, cable.pid));
    }

    #[test]
    fn madr_cable_and_dongles_are_one_mouse() {
        let find = |pid| PRODUCTS.iter().find(|p| p.vid == 0x373B && p.pid == pid).unwrap();
        let (dongle_1k, dongle_8k, cable) = (find(0x104D), find(0x1040), find(0x103F));
        assert!(!dongle_1k.cable && !dongle_8k.cable && cable.cable);
        assert_eq!(key(dongle_1k), "compx:madr");
        assert_eq!(key(dongle_8k), key(dongle_1k));
        assert_eq!(key(cable), key(dongle_1k));
        assert!([dongle_1k, dongle_8k, cable].iter().all(|p| p.name == "VXE MAD R"));

        // Charging on the cable with the 1K dongle also plugged in: one entry, charging.
        let mut ctx = PollContext::default();
        let dongle = DeviceStatus { key: key(dongle_1k), name: dongle_1k.name.into(), percent: 80, via: "2.4 GHz receiver".into(), ..Default::default() };
        add_or_merge(&mut ctx, dongle, dongle_1k, dongle_1k.vid, dongle_1k.pid);
        let wired = DeviceStatus { key: key(cable), name: cable.name.into(), percent: 80, charging: true, via: "USB cable".into(), ..Default::default() };
        add_or_merge(&mut ctx, wired, cable, cable.vid, cable.pid);
        assert_eq!(ctx.out.len(), 1);
        assert!(ctx.out[0].charging);
        assert!(ctx.is_claimed(0x373B, 0x104D) && ctx.is_claimed(0x373B, 0x103F));
    }

    #[test]
    fn madr_charging_shows_the_level_on_battery() {
        // Recorded on a MAD R (2026-11-30), one full charge on the cable: 70 % on battery at
        // 3984 mV; plugged in, the mouse said 90 % (4051 mV), 95 % 21 s later, and stayed at 95 %
        // for 35 minutes while the voltage rose to 4197 mV in 10 minutes and then held at about
        // 4.2 V. It said 100 % when the charge finished, and still 100 % (4205 mV) unplugged.
        let mut on_battery = None;
        assert_eq!(shown_level(&mut on_battery, 70, false), 70);
        assert_eq!(shown_level(&mut on_battery, 90, true), 70);
        assert_eq!(shown_level(&mut on_battery, 95, true), 70);
        assert_eq!(shown_level(&mut on_battery, 100, true), 100); // the charge has finished
        assert_eq!(shown_level(&mut on_battery, 100, false), 100);
        // A later charge starts from the new level on battery.
        assert_eq!(shown_level(&mut on_battery, 85, false), 85);
        assert_eq!(shown_level(&mut on_battery, 95, true), 85);
        // Never seen on battery (the app started while it charged): unknown, not 95 %.
        assert_eq!(shown_level(&mut None, 95, true), -1);
        assert_eq!(shown_level(&mut None, 100, true), 100);
    }

    #[test]
    fn madr_captured_replies() {
        // Recorded on a VXE MAD R, interface 1, FF02:0002, over the USB cable 373B:103F and the
        // 1K dongle 373B:104D. Both answer cmd 03 with the same frame while the mouse is linked.
        let linked = [0x08, 0x03, 0, 0, 0, 0x01, 0x01, 0xA5, 0x7C, 0x2D, 0, 0, 0, 0, 0, 0, 0xFA];
        let cable = [0x08, 0x04, 0, 0, 0, 0x02, 0x5F, 0x01, 0x10, 0x7A, 0, 0, 0, 0, 0, 0, 0x5D];
        let dongle = [0x08, 0x04, 0, 0, 0, 0x02, 0x64, 0x00, 0x10, 0x5D, 0, 0, 0, 0, 0, 0, 0x76];
        assert_eq!(parse_status(&linked), Some(true));
        assert_eq!(parse_power(&cable), Some((95, true, 4218)));
        assert_eq!(parse_power(&dongle), Some((100, false, 4189)));
        // The dongle with the mouse switched off, or with the mouse moved to the cable: not linked,
        // and cmd 04 gets no reply.
        let unlinked = [0x08, 0x03, 0, 0, 0, 0x01, 0x00, 0xA5, 0x7C, 0x2D, 0, 0, 0, 0, 0, 0, 0xFB];
        assert_eq!(parse_status(&unlinked), Some(false));
    }
}
