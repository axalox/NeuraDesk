//! Xbox wireless headsets (#721): they speak GIP, which only Windows' own driver sees, so their
//! level is asked from Windows' GameInput. Only the first GameInput API (v0) reports a battery
//! (`IGameInputDevice::GetBatteryState`); Windows' own GameInput.dll provides it. The interfaces and
//! layouts used here are those of `GameInput.h` v0 in Microsoft's Microsoft.GameInput package.
//!
//! GameInput is loaded only while an Xbox Wireless Adapter or such a headset is plugged in.
//!
//! When it reports no level, Windows' own interface to the GIP driver, `\\.\XboxGIP`, is listened to
//! (the way Xbox LED and power-off tools open it): after its re-enumerate request each device
//! announces itself and its messages can be read. A message is a 20-byte header (device id u64,
//! command u8 at 8) and the GIP payload: announce (02) has the vendor and product id at 8 and 10,
//! status (03) one byte that the xone Linux driver names: bit 7 connected, bits 2-3 battery type
//! (0 = none), bits 0-1 low / normal / high / full. In the capture of #721 the headset sent 87, full,
//! which is what the Xbox Accessories app showed.
//!
//! Nothing is sent to a device. Not confirmed on a headset here.
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{GUID, HRESULT, s, w};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};

const VID: u16 = 0x045E;
const HEADSET: u16 = 0x0B17;
/// The Xbox Wireless Adapters and the headset's own id (as reported in #721).
const PLUGGED: [&str; 3] = ["VID_045E&PID_02E6", "VID_045E&PID_02FE", "VID_045E&PID_0B17"];
const IID_GAME_INPUT_V0: GUID = GUID::from_u128(0x11BE2A7E_4254_445A_9C09_FFC40F006918);
/// Every GameInputKind: a headset must not be filtered out for having no controls.
const ANY_KIND: u32 = 0x010F_113F;
const STATUS_CONNECTED: u32 = 0x1;
const BLOCKING_ENUMERATION: u32 = 2;
const CAPABILITY_AUDIO: u32 = 0x1;
/// Vtable slots (IUnknown's three first), in the order the header declares them.
const QUERY_INTERFACE: usize = 0;
const RELEASE: usize = 2;
const REGISTER_DEVICE_CALLBACK: usize = 9;
const UNREGISTER_CALLBACK: usize = 13;
const GET_DEVICE_INFO: usize = 3;
const GET_BATTERY_STATE: usize = 5;

const GIP_PATH: &str = r"\\.\XboxGIP";
const GIP_REENUMERATE: u32 = 0x4000_1CD0;
const GIP_HEADER: usize = 20;
const GIP_ANNOUNCE: u8 = 0x02;
const GIP_STATUS: u8 = 0x03;

/// What one XboxGIP message says.
#[derive(Debug, PartialEq, Eq)]
pub enum Gip {
    /// Vendor and product id.
    Announce(u16, u16),
    /// `(percent, name)` of the coarse level; None while there is no battery reading.
    Battery(Option<(i32, &'static str)>),
}

/// The device id and content of one message read from XboxGIP.
pub fn gip_message(m: &[u8]) -> Option<(u64, Gip)> {
    let id = u64::from_le_bytes(m.get(..8)?.try_into().ok()?);
    let payload = m.get(GIP_HEADER..)?;
    let what = match m[8] {
        GIP_ANNOUNCE if payload.len() >= 12 => Gip::Announce(u16::from_le_bytes([payload[8], payload[9]]), u16::from_le_bytes([payload[10], payload[11]])),
        GIP_STATUS => {
            let status = *payload.first()?;
            let known = status & 0x80 != 0 && status & 0x0C != 0;
            Gip::Battery(known.then(|| [(25, "Low"), (50, "Medium"), (75, "Medium"), (100, "Full")][usize::from(status & 3)]))
        }
        _ => return None,
    };
    Some((id, what))
}

/// The headset's latest level from XboxGIP: it sends its status when it likes, so a thread listens.
static GIP_LEVEL: Mutex<Option<((i32, &'static str), Instant)>> = Mutex::new(None);
static LISTENING: AtomicBool = AtomicBool::new(false);

/// Starts the listener unless it runs. It ends when the adapter and the headset are unplugged.
fn listen() {
    if LISTENING.swap(true, Ordering::SeqCst) {
        return;
    }
    let started = std::thread::Builder::new().name("xbox-gip".into()).spawn(|| {
        let c = HidColl { path: GIP_PATH.into(), input_len: 4096, ..Default::default() };
        if let Some(d) = HidDev::open(&c).filter(|d| d.control(GIP_REENUMERATE)) {
            let mut headset = None;
            let mut checked = Instant::now();
            loop {
                let began = Instant::now();
                match d.read_raw(5000).and_then(|m| gip_message(&m)) {
                    Some((id, Gip::Announce(VID, HEADSET))) => headset = Some(id),
                    Some((id, Gip::Battery(level))) if headset == Some(id) => {
                        *GIP_LEVEL.lock().unwrap_or_else(|e| e.into_inner()) = level.map(|level| (level, Instant::now()));
                    }
                    Some(_) => {}
                    // A read that fails at once must not spin.
                    None if began.elapsed() < Duration::from_millis(100) => std::thread::sleep(Duration::from_secs(1)),
                    None => {}
                }
                if checked.elapsed() > Duration::from_secs(30) {
                    checked = Instant::now();
                    if !plugged() {
                        break;
                    }
                }
            }
        }
        *GIP_LEVEL.lock().unwrap_or_else(|e| e.into_inner()) = None;
        LISTENING.store(false, Ordering::SeqCst);
    });
    if started.is_err() {
        LISTENING.store(false, Ordering::SeqCst);
    }
}

/// The beginning of GameInputDeviceInfo, up to the capabilities.
#[repr(C)]
struct InfoHead {
    info_size: u32,
    vendor_id: u16,
    product_id: u16,
    revision: u16,
    interface_number: u8,
    collection_number: u8,
    usage: [u16; 2],
    hardware_version: [u16; 4],
    firmware_version: [u16; 4],
    device_id: [u8; 32],
    root_id: [u8; 32],
    family: i32,
    capabilities: u32,
}

/// GameInputBatteryState.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Battery {
    pub charge_rate: f32,
    pub max_charge_rate: f32,
    pub remaining: f32,
    pub full: f32,
    /// -1 unknown, 0 not present, 1 discharging, 2 idle, 3 charging.
    pub status: i32,
}

/// `(percent, charging)` from a battery state that reports a level.
pub fn level(b: &Battery) -> Option<(i32, bool)> {
    if !matches!(b.status, 1..=3) || b.full.is_nan() || b.full <= 0.0 || !(0.0..=b.full * 1.01).contains(&b.remaining) {
        return None;
    }
    Some((((b.remaining / b.full * 100.0).round() as i32).clamp(0, 100), b.status == 3))
}

#[derive(Clone, Copy, Debug)]
struct Seen {
    vid: u16,
    pid: u16,
    capabilities: u32,
    battery: Battery,
}

/// Filled by the callback during one enumeration. A static, so a late callback can never write
/// through a dangling pointer.
static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

/// The function in vtable slot `slot` of the COM object `object`.
unsafe fn slot(object: *mut c_void, slot: usize) -> *const c_void {
    unsafe { *(*(object as *const *const *const c_void)).add(slot) }
}

unsafe extern "system" fn on_device(_token: u64, _context: *mut c_void, device: *mut c_void, _time: u64, _now: u32, _before: u32) {
    if device.is_null() {
        return;
    }
    unsafe {
        let get_info: unsafe extern "system" fn(*mut c_void) -> *const InfoHead = std::mem::transmute(slot(device, GET_DEVICE_INFO));
        let info = get_info(device);
        if info.is_null() {
            return;
        }
        let get_battery: unsafe extern "system" fn(*mut c_void, *mut Battery) = std::mem::transmute(slot(device, GET_BATTERY_STATE));
        let mut battery = Battery::default();
        get_battery(device, &mut battery);
        let seen = Seen { vid: (*info).vendor_id, pid: (*info).product_id, capabilities: (*info).capabilities, battery };
        SEEN.lock().unwrap_or_else(|e| e.into_inner()).push(seen);
    }
}

/// The v0 IGameInput object, made once.
fn game_input() -> Option<*mut c_void> {
    static OBJECT: OnceLock<Option<usize>> = OnceLock::new();
    OBJECT
        .get_or_init(|| unsafe {
            let library: HMODULE = LoadLibraryExW(w!("GameInput.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let create: unsafe extern "system" fn(*mut *mut c_void) -> HRESULT = std::mem::transmute(GetProcAddress(library, s!("GameInputCreate"))?);
            let mut any = std::ptr::null_mut();
            if create(&mut any).is_err() || any.is_null() {
                return None;
            }
            // Ask for v0 by its id, so that a newer library cannot hand over another layout.
            let query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT = std::mem::transmute(slot(any, QUERY_INTERFACE));
            let mut v0 = std::ptr::null_mut();
            let got = query(any, &IID_GAME_INPUT_V0, &mut v0);
            let release: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(slot(any, RELEASE));
            release(any);
            (got.is_ok() && !v0.is_null()).then_some(v0 as usize)
        })
        .map(|p| p as *mut c_void)
}

/// Every connected GameInput device with its battery state.
fn enumerate() -> Vec<Seen> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let Some(input) = game_input() else { return Vec::new() };
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).clear();
    type Callback = unsafe extern "system" fn(u64, *mut c_void, *mut c_void, u64, u32, u32);
    unsafe {
        let register: unsafe extern "system" fn(*mut c_void, *mut c_void, u32, u32, u32, *mut c_void, Callback, *mut u64) -> HRESULT =
            std::mem::transmute(slot(input, REGISTER_DEVICE_CALLBACK));
        let mut token = 0u64;
        let null = std::ptr::null_mut();
        if register(input, null, ANY_KIND, STATUS_CONNECTED, BLOCKING_ENUMERATION, null, on_device, &mut token).is_err() {
            return Vec::new();
        }
        let unregister: unsafe extern "system" fn(*mut c_void, u64, u64) -> bool = std::mem::transmute(slot(input, UNREGISTER_CALLBACK));
        unregister(input, token, 2_000_000);
    }
    std::mem::take(&mut *SEEN.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Whether one of these USB ids is present.
fn present(ids: &[&str]) -> bool {
    crate::drivers::sdi::present_ids("USB").iter().any(|id| {
        let id = id.to_ascii_uppercase();
        ids.iter().any(|p| id.contains(p))
    })
}

fn plugged() -> bool {
    present(&PLUGGED)
}

fn status(pid: u16, percent: i32, charging: bool, level_text: &str) -> DeviceStatus {
    DeviceStatus {
        key: format!("xbox-headset:{pid:04x}"),
        name: "Xbox Wireless Headset".into(),
        kind: DeviceKind::Headset,
        via: "Wireless adapter".into(),
        vid: VID,
        percent,
        charging,
        level_text: level_text.into(),
        grace_sec: 60,
        ..Default::default()
    }
}

pub fn poll(ctx: &mut PollContext) {
    if !plugged() {
        return;
    }
    let before = ctx.out.len();
    for d in enumerate() {
        // Controllers are read by xinput.rs; a headset is the Microsoft device with audio, or the id
        // the headset of #721 reports, which may come without that capability.
        if d.vid != VID || (d.capabilities & CAPABILITY_AUDIO == 0 && d.pid != HEADSET) {
            continue;
        }
        let Some((percent, charging)) = level(&d.battery) else { continue };
        let s = status(d.pid, percent, charging, "");
        if !ctx.out.iter().any(|o| o.key == s.key) {
            ctx.push(s);
        }
    }
    if ctx.out.len() > before {
        return;
    }
    listen();
    let heard = *GIP_LEVEL.lock().unwrap_or_else(|e| e.into_inner());
    // Only while the headset's own node is there: switched off, it must not keep its last level.
    if let Some(((percent, text), at)) = heard
        && present(&["VID_045E&PID_0B17"])
    {
        ctx.out.push(DeviceStatus { measured_at: crate::device::measurement_time(at), ..status(HEADSET, percent, false, text) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_match_the_header() {
        assert_eq!(std::mem::offset_of!(InfoHead, vendor_id), 4);
        assert_eq!(std::mem::offset_of!(InfoHead, device_id), 32);
        assert_eq!(std::mem::offset_of!(InfoHead, capabilities), 100);
        assert_eq!(std::mem::size_of::<Battery>(), 20);
    }

    #[test]
    fn gip_messages() {
        let message = |command: u8, payload: &[u8]| {
            let mut m = vec![0x7E, 0xED, 0x82, 0xF6, 0xC7, 0x4F, 0, 0, command, 0x20, 1, 0, payload.len() as u8, 0, 0, 0, 0, 0, 0, 0];
            m.extend_from_slice(payload);
            m
        };
        let id = 0x4FC7_F682_ED7E;
        // The announce and status payloads in the capture of #721.
        let announce = message(2, &[0x7E, 0xED, 0x82, 0xF6, 0xC7, 0x4F, 0, 0, 0x5E, 0x04, 0x17, 0x0B]);
        assert_eq!(gip_message(&announce), Some((id, Gip::Announce(VID, HEADSET))));
        assert_eq!(gip_message(&message(3, &[0x87, 0, 0, 0])), Some((id, Gip::Battery(Some((100, "Full"))))));
        assert_eq!(gip_message(&message(3, &[0x80, 0, 0, 0])), Some((id, Gip::Battery(None))));
        assert_eq!(gip_message(&message(3, &[0x07, 0, 0, 0])), Some((id, Gip::Battery(None))));
        assert_eq!(gip_message(&message(3, &[])), None);
        assert_eq!(gip_message(&[0; 12]), None);
    }

    #[test]
    fn levels() {
        let b = |remaining, full, status| Battery { remaining, full, status, ..Default::default() };
        assert_eq!(level(&b(620.0, 1000.0, 1)), Some((62, false)));
        assert_eq!(level(&b(1000.0, 1000.0, 3)), Some((100, true)));
        assert_eq!(level(&b(0.0, 0.0, 1)), None);
        assert_eq!(level(&b(500.0, 1000.0, 0)), None); // no battery
        assert_eq!(level(&b(500.0, 1000.0, -1)), None);
        assert_eq!(level(&b(f32::NAN, 1000.0, 1)), None);
    }

    /// By hand: `cargo test --lib xbox_headset -- --ignored --nocapture` lists what this PC's
    /// GameInput reports, which checks the calls without a headset.
    #[test]
    #[ignore = "reads this PC's input devices"]
    fn this_pc() {
        let all = enumerate();
        println!("GameInput available: {}, devices: {}", game_input().is_some(), all.len());
        for d in all {
            println!("{:04X}:{:04X} capabilities {:#X} battery {:?}", d.vid, d.pid, d.capabilities, d.battery);
        }
    }
}
