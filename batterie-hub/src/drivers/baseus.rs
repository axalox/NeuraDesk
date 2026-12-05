//! Baseus Eli 10i Fit earbuds. Windows shows them at 100% all the time; the real levels of both
//! buds and the case are on a vendor Bluetooth LE service.
//!
//! Protocol notes from the BatteryHub user relexua (Android HCI log, checked on Windows against the
//! Baseus app):
//!
//!   write BA 02   notify AA 02 LL .. RR ..   left / right level %
//!   write BA 27   notify AA 27 CC ..         case level % (also pushed unasked)
//!
//! The buds' LE address differs from the classic one, so it is taken from Windows' connected LE
//! devices (another program may hold that link, and the buds then stop advertising: relexua) or
//! learned from their advertisement ("Eli 10i Fit"). Only looked for while Windows reports the buds
//! as connected; only these two battery requests are written. Not tried on hardware here.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Devices::Bluetooth::Advertisement::{BluetoothLEAdvertisementReceivedEventArgs, BluetoothLEAdvertisementWatcher, BluetoothLEScanningMode};
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Foundation::TypedEventHandler;
use windows::Win32::Devices::Properties::DEVPKEY_Device_FriendlyName;
use windows::core::Ref;

use super::moto_buds;
use super::sdi::{DevSet, IS_CONNECTED};
use crate::ble;
use crate::device::{Buds, DeviceKind, DeviceStatus, PollContext};

const NAME: &str = "eli 10i fit";
const SERVICES: [(u128, u128, u128); 1] =
    [(0x53527AA4_29F7_AE11_4E74_997334782568, 0xEE684B1A_1E9B_ED3E_EE55_F894667E92AC, 0x654B749C_E37F_AE1F_EBAB_40CA133E3690)];
const SCAN: Duration = Duration::from_secs(3);
const REPLY: Duration = Duration::from_millis(2500);
const CACHE_SECS: u64 = 300;
const RETRY_SECS: u64 = 60;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Levels {
    left: Option<i32>,
    right: Option<i32>,
    case: Option<i32>,
}

/// 1..=100; anything else (0 for a bud that is not there) is not a level.
fn level(b: u8) -> Option<i32> {
    (1..=100).contains(&b).then_some(b as i32)
}

/// The levels in the notifications received so far (the latest of each kind).
fn levels(frames: &[Vec<u8>]) -> Levels {
    let mut out = Levels::default();
    for f in frames {
        match f.as_slice() {
            [0xAA, 0x02, left, _, right, ..] => (out.left, out.right) = (level(*left), level(*right)),
            [0xAA, 0x27, case, ..] => out.case = level(*case),
            _ => {}
        }
    }
    out
}

/// The device key of the buds at classic Bluetooth address `addr`.
pub(super) fn key(addr: u64) -> String {
    format!("baseus:{addr:012X}")
}

/// Connected classic devices carrying the buds' name.
fn connected() -> Vec<(u64, String)> {
    if !super::bluetooth::any_connected() {
        return Vec::new();
    }
    let Some(set) = DevSet::present(Some("BTHENUM")) else { return Vec::new() };
    let mut out: Vec<(u64, String)> = Vec::new();
    for n in set.nodes() {
        let Some(addr) = n.instance_id.find("\\DEV_").and_then(|p| u64::from_str_radix(n.instance_id.get(p + 5..p + 17)?, 16).ok()) else { continue };
        let Some(name) = n.string(&DEVPKEY_Device_FriendlyName) else { continue };
        if name.to_lowercase().contains(NAME) && n.boolean(&IS_CONNECTED).unwrap_or(false) && !out.iter().any(|d| d.0 == addr) {
            out.push((addr, name));
        }
    }
    out
}

/// The device's address in a Bluetooth LE device id: "BluetoothLE#BluetoothLE<adapter>-aa:bb:cc:dd:ee:ff".
fn id_address(id: &str) -> Option<u64> {
    let hex = id.rsplit('-').next()?.replace(':', "");
    (hex.len() == 12).then(|| u64::from_str_radix(&hex, 16).ok())?
}

/// The buds among the LE devices Windows is connected to right now.
fn find_connected_le() -> Option<u64> {
    let selector = BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected).ok()?;
    let list = ble::wait(DeviceInformation::FindAllAsyncAqsFilter(&selector).ok()?, 4000)?;
    list.into_iter().find(|d| d.Name().is_ok_and(|n| n.to_string().to_lowercase().contains(NAME))).and_then(|d| id_address(&d.Id().ok()?.to_string()))
}

/// Listens for the buds' advertisement and gives the address it came from. Active scanning: the
/// name may only be in the scan response.
fn find_le_address() -> Option<u64> {
    let found = Arc::new(AtomicU64::new(0));
    let sink = found.clone();
    let watcher = BluetoothLEAdvertisementWatcher::new().ok()?;
    watcher.SetScanningMode(BluetoothLEScanningMode::Active).ok()?;
    watcher
        .Received(&TypedEventHandler::new(move |_, args: Ref<BluetoothLEAdvertisementReceivedEventArgs>| {
            if let Some(a) = args.as_ref()
                && a.Advertisement()?.LocalName()?.to_string().to_lowercase().contains(NAME)
            {
                sink.store(a.BluetoothAddress()?, Ordering::Relaxed);
            }
            Ok(())
        }))
        .ok()?;
    watcher.Start().ok()?;
    let end = Instant::now() + SCAN;
    while found.load(Ordering::Relaxed) == 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = watcher.Stop();
    Some(found.load(Ordering::Relaxed)).filter(|&a| a != 0)
}

fn read(le: u64) -> Option<Levels> {
    let link = moto_buds::open(le, &SERVICES)?;
    if !moto_buds::write(&link, &[0xBA, 0x02]) {
        return None;
    }
    moto_buds::write(&link, &[0xBA, 0x27]); // the case also reports unasked
    let end = Instant::now() + REPLY;
    loop {
        let got = link.frames.lock().ok().map(|f| levels(&f))?;
        let buds = got.left.is_some() || got.right.is_some();
        if buds && got.case.is_some() || Instant::now() >= end {
            return buds.then_some(got);
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

#[derive(Default, Clone, Copy)]
struct State {
    le: Option<u64>,
    failed: Option<Instant>,
    last: Option<(Instant, Levels)>,
}

fn states() -> &'static Mutex<HashMap<u64, State>> {
    static M: OnceLock<Mutex<HashMap<u64, State>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

pub fn poll(ctx: &mut PollContext) {
    for (addr, name) in connected() {
        let mut st = states().lock().ok().and_then(|m| m.get(&addr).copied()).unwrap_or_default();
        if st.failed.is_none_or(|t| t.elapsed().as_secs() >= RETRY_SECS) {
            let le = st.le.or_else(find_connected_le).or_else(find_le_address);
            match le.and_then(read) {
                Some(mut got) => {
                    // The case reports on its own time: keep its last level.
                    got.case = got.case.or(st.last.and_then(|l| l.1.case));
                    st = State { le, failed: None, last: Some((Instant::now(), got)) };
                }
                // The address may have changed: look for it again next time.
                None => st = State { le: None, failed: Some(Instant::now()), ..st },
            }
            if let Ok(mut m) = states().lock() {
                m.insert(addr, st);
            }
        }
        let Some((at, got)) = st.last else { continue };
        if at.elapsed().as_secs() > CACHE_SECS {
            continue;
        }
        let buds = Buds {
            left: got.left.unwrap_or(-1),
            right: got.right.unwrap_or(-1),
            left_charging: false,
            right_charging: false,
            case: got.case.map(|c| (c, false)),
        };
        let Some((percent, charging)) = buds.weaker() else { continue };
        let case = got.case.map(|c| format!("case {c}%")).unwrap_or_default();
        ctx.out.push(DeviceStatus {
            key: key(addr),
            name,
            kind: DeviceKind::Earbuds,
            via: "Bluetooth".into(),
            percent,
            measured_at: crate::device::measurement_time(at),
            charging,
            detail: format!("{}  {case}", buds.text()),
            buds: Some(buds),
            grace_sec: 300,
            ..Default::default()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_in_a_device_id() {
        assert_eq!(id_address("BluetoothLE#BluetoothLE00:11:22:33:44:55-aa:bb:cc:dd:ee:ff"), Some(0xAABB_CCDD_EEFF));
        assert_eq!(id_address("BluetoothLE#BluetoothLE00:11:22:33:44:55"), None);
    }

    #[test]
    fn notifications() {
        // The reporter's samples: both buds at 90 %, the case at 76 %.
        let buds = vec![0xAA, 0x02, 0x5A, 0x00, 0x5A, 0x01];
        let case = vec![0xAA, 0x27, 0x4C, 0x00];
        assert_eq!(levels(&[buds.clone(), case]), Levels { left: Some(90), right: Some(90), case: Some(76) });
        assert_eq!(levels(&[buds, vec![0xAA, 0x02, 0x00, 0, 80, 0]]), Levels { left: None, right: Some(80), case: None });
        assert_eq!(levels(&[vec![0xAA, 0x02, 0x5A], vec![0xBA, 0x02], vec![0xAA, 0x27, 0xFF]]), Levels::default());
    }
}
