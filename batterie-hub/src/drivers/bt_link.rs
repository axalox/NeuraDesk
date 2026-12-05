//! Bluetooth plumbing shared by the drivers that connect to a device to ask for its battery, and
//! the poll of those on classic Bluetooth (the `MODELS` table).
//!
//! Connecting takes seconds and fails while a device is busy or out of range, so every read runs on
//! its own thread, at most every `every` seconds, and a poll reports the latest answer. Only a
//! device's first read is waited for, so it shows at once.
//!
//! A reading is stored under the key the generic Bluetooth fallback uses for the same device
//! ("bt:{container}"), so a name, icon and history set before a model got its own driver stay, and
//! the fallback (bluetooth.rs) leaves the device to the driver.
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Devices::Bluetooth::Advertisement::{BluetoothLEAdvertisementReceivedEventArgs, BluetoothLEAdvertisementWatcher, BluetoothLEScanningMode};
use windows::Devices::Bluetooth::GenericAttributeProfile::{GattCharacteristicUuids, GattCommunicationStatus, GattServiceUuids};
use windows::Devices::Bluetooth::{BluetoothAddressType, BluetoothCacheMode, BluetoothLEDevice};
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::DataReader;
use windows::Win32::Devices::Bluetooth::{AF_BTH, BTHPROTO_RFCOMM, SOCKADDR_BTH};
use windows::Win32::Devices::Properties::DEVPKEY_Device_FriendlyName;
use windows::Win32::Networking::WinSock::{
    SEND_RECV_FLAGS, SO_RCVTIMEO, SO_SNDTIMEO, SOCK_STREAM, SOCKET, SOL_SOCKET, WSADATA, WSAStartup, closesocket, connect, recv, send, setsockopt, socket,
};
use windows::core::{GUID, Ref};

use super::sdi::{CLASS_OF_DEVICE, DevSet, IS_CONNECTED};
use super::{galaxy_buds, jbl_flip7, marshall, nothing_ear, sony_mdr, soundcore};
use crate::ble;
use crate::device::{Buds, DeviceKind, DeviceStatus, PollContext};
use crate::util::Deadline;

/// The standard Serial Port Profile service.
pub(super) const SPP: u128 = 0x00001101_0000_1000_8000_00805F9B34FB;
/// Google Fast Pair's Message Stream.
pub(super) const FAST_PAIR_STREAM: u128 = 0xDF21FE2C_2515_4FDB_8886_F12C4D67927C;

const SOCKET_MS: u32 = 4000;
const FIRST_WAIT: Duration = Duration::from_secs(4);

// ---- RFCOMM -------------------------------------------------------------------------------------

/// A Winsock Bluetooth serial socket, closed on drop.
pub(super) struct Socket(SOCKET);

impl Drop for Socket {
    fn drop(&mut self) {
        unsafe { closesocket(self.0) };
    }
}

impl Socket {
    /// An RFCOMM connection to the service `service` of the device at `addr`.
    pub(super) fn connect(addr: u64, service: u128) -> Option<Self> {
        static STARTED: OnceLock<bool> = OnceLock::new();
        if !*STARTED.get_or_init(|| unsafe { WSAStartup(0x0202, &mut WSADATA::default()) } == 0) {
            return None;
        }
        let s = Socket(unsafe { socket(AF_BTH as i32, SOCK_STREAM, BTHPROTO_RFCOMM as i32) }.ok()?);
        s.timeout(SO_SNDTIMEO, SOCKET_MS);
        // Port 0: Windows looks the channel up in the device's service records by this id.
        let to = SOCKADDR_BTH { addressFamily: AF_BTH, btAddr: addr, serviceClassId: GUID::from_u128(service), port: 0 };
        let connected = unsafe { connect(s.0, (&raw const to).cast(), size_of::<SOCKADDR_BTH>() as i32) } == 0;
        connected.then_some(s)
    }

    fn timeout(&self, which: i32, ms: u32) {
        unsafe { setsockopt(self.0, SOL_SOCKET, which, Some(&ms.to_le_bytes())) };
    }

    pub(super) fn send(&self, data: &[u8]) -> bool {
        unsafe { send(self.0, data, SEND_RECV_FLAGS(0)) == data.len() as i32 }
    }

    /// The next bytes, waiting at most `ms`; None when the time is up or the link closed.
    pub(super) fn recv(&self, ms: u32) -> Option<Vec<u8>> {
        self.timeout(SO_RCVTIMEO, ms.max(1)); // 0 would wait for ever
        let mut chunk = [0u8; 512];
        let n = unsafe { recv(self.0, &mut chunk, SEND_RECV_FLAGS(0)) };
        (n > 0).then(|| chunk[..n as usize].to_vec())
    }

    /// Collects bytes for at most `ms`, until `parse` finds its answer in all that has arrived.
    pub(super) fn read_until<T>(&self, ms: u64, mut parse: impl FnMut(&[u8]) -> Option<T>) -> Option<T> {
        let end = Deadline::in_ms(ms);
        let mut got = Vec::new();
        while !end.passed() && got.len() < 8192 {
            got.extend(self.recv(end.left_ms())?);
            if let Some(v) = parse(&got) {
                return Some(v);
            }
        }
        None
    }
}

// ---- paired classic devices ---------------------------------------------------------------------

/// A classic Bluetooth device Windows reports as connected.
#[derive(Clone, Debug, Default)]
pub(super) struct Device {
    pub addr: u64,
    pub name: String,
    pub container: String,
    /// Class of Device (major class in bits 8..13), 0 when unknown.
    pub class: u32,
    /// The services Windows made a node for.
    pub services: Vec<u128>,
    /// One of those nodes carries Sony's vendor id.
    pub sony: bool,
}

impl Device {
    pub(super) fn has(&self, service: u128) -> bool {
        self.services.contains(&service)
    }
    /// Audio class, or no class to go by.
    pub(super) fn audio(&self) -> bool {
        self.class == 0 || (self.class >> 8) & 0x1F == 0x04
    }
}

/// `(address, service, Sony's)` of a profile node:
/// "BTHENUM\{uuid}_VID&0002054C_PID&0D58\8&..&0&AABBCCDDEEFF_C00000000".
fn service_node(id: &str) -> Option<(u64, u128, bool)> {
    let id = id.to_ascii_uppercase();
    let uuid = id.strip_prefix("BTHENUM\\{")?.get(..36)?.replace('-', "");
    let end = id.rfind("_C00000000")?;
    let addr = u64::from_str_radix(id.get(end.checked_sub(12)?..end)?, 16).ok()?;
    Some((addr, u128::from_str_radix(&uuid, 16).ok()?, id.contains("_VID&0002054C_")))
}

fn connected() -> Vec<Device> {
    if !super::bluetooth::any_connected() {
        return Vec::new();
    }
    let Some(set) = DevSet::present(Some("BTHENUM")) else { return Vec::new() };
    let mut devices: BTreeMap<u64, Device> = BTreeMap::new();
    let mut services = Vec::new();
    for n in set.nodes() {
        if let Some(s) = service_node(&n.instance_id) {
            services.push(s);
            continue;
        }
        let Some(hex) = n.instance_id.strip_prefix("BTHENUM\\DEV_").and_then(|r| r.get(..12)) else { continue };
        let Ok(addr) = u64::from_str_radix(hex, 16) else { continue };
        if !n.boolean(&IS_CONNECTED).unwrap_or(false) {
            continue; // never page a device that is not connected
        }
        let Some(name) = n.string(&DEVPKEY_Device_FriendlyName) else { continue };
        let container = n.container().unwrap_or_else(|| n.instance_id.clone());
        let class = n.u32(&CLASS_OF_DEVICE).unwrap_or(0);
        devices.insert(addr, Device { addr, name, container, class, ..Default::default() });
    }
    for (addr, service, sony) in services {
        if let Some(d) = devices.get_mut(&addr) {
            d.services.push(service);
            d.sony |= sony;
        }
    }
    devices.into_values().collect()
}

// ---- readings -----------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub(super) struct Reading {
    pub percent: i32,
    pub charging: bool,
    pub buds: Option<Buds>,
    pub(super) measured_at: Option<u64>,
}

impl Reading {
    pub(super) fn level(percent: i32, charging: bool) -> Self {
        Self { percent, charging, buds: None, measured_at: None }
    }
    /// Earbuds show their weaker bud; None when neither bud reports.
    pub(super) fn earbuds(buds: Buds) -> Option<Self> {
        let (percent, charging) = buds.weaker()?;
        Some(Self { percent, charging, buds: Some(buds), measured_at: None })
    }
}

#[derive(Default)]
struct Slot {
    tried: Option<Instant>,
    /// Failed reads in a row.
    failures: u32,
    /// The full read (see READS) that last asked for the device.
    seen: Option<u32>,
    running: bool,
    last: Option<(Instant, Reading)>,
    accessed: Option<Instant>,
}

const MAX_SLOTS: usize = 128;
const SLOT_IDLE: Duration = Duration::from_secs(15 * 60);

fn reserve_slot(slots: &mut HashMap<String, Slot>, id: &str, now: Instant) -> bool {
    slots.retain(|key, slot| key == id || slot.running || slot.accessed.is_some_and(|at| now.saturating_duration_since(at) < SLOT_IDLE));
    if slots.len() >= MAX_SLOTS && !slots.contains_key(id) {
        let oldest = slots.iter().filter(|(_, slot)| !slot.running).min_by_key(|(_, slot)| slot.accessed).map(|(key, _)| key.clone());
        let Some(oldest) = oldest else { return false };
        slots.remove(&oldest);
    }
    slots.entry(id.to_string()).or_default().accessed = Some(now);
    true
}

fn slots() -> &'static Mutex<HashMap<String, Slot>> {
    static M: OnceLock<Mutex<HashMap<String, Slot>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

/// Models read this rarely, or more rarely, open a session on the audio link: the original C++
/// BatteryHub 1.1.3 limits those to one in five minutes after a report of videos pausing while it read
/// headphones (cause not confirmed), and backs off from a device that does not answer.
pub(super) const SESSION_EVERY: u64 = 300;
/// Full reads so far, counted by poll(). A device that missed one was away: it is read again at
/// once. Counted in reads, not seconds, so it holds at every refresh interval.
static READS: AtomicU32 = AtomicU32::new(0);

/// Seconds until the next read of a model read every `every` seconds.
fn wait_secs(every: u64, failures: u32) -> u64 {
    match failures {
        0 => every,
        n if every >= SESSION_EVERY => (every << (n - 1).min(3)).min(1800),
        _ => every.min(60),
    }
}

/// The latest answer of the device `id`, at most `keep` seconds old. Starts `read` on a thread of
/// its own when `every` seconds have passed (see wait_secs for failed reads). With
/// `wait_first` the device's first read is waited for a few seconds.
pub(super) fn cached(id: &str, every: u64, keep: u64, wait_first: bool, read: impl FnOnce() -> Option<Reading> + Send + 'static) -> Option<Reading> {
    let mut first = None;
    {
        let mut m = slots().lock().ok()?;
        if !reserve_slot(&mut m, id, Instant::now()) {
            return None;
        }
        let slot = m.get_mut(id)?;
        let reads = READS.load(Ordering::Relaxed);
        if slot.seen.is_some_and(|n| reads.wrapping_sub(n) > 1) {
            (slot.tried, slot.failures) = (None, 0);
        }
        slot.seen = Some(reads);
        let wait = wait_secs(every, slot.failures);
        if !slot.running && slot.tried.is_none_or(|t| t.elapsed().as_secs() >= wait) {
            let (done, rx) = mpsc::channel();
            first = (wait_first && slot.tried.is_none()).then_some(rx);
            slot.running = true;
            slot.tried = Some(Instant::now());
            let id = id.to_string();
            std::thread::spawn(move || {
                let got = read();
                if let Ok(mut m) = slots().lock() {
                    let Some(slot) = m.get_mut(&id) else { return };
                    slot.running = false;
                    slot.failures = if got.is_some() { 0 } else { slot.failures + 1 };
                    if let Some(mut r) = got {
                        // Charging without a level: the last known one stays next to the bolt.
                        if r.percent < 0 {
                            if let Some((_, previous)) = slot.last {
                                r.percent = previous.percent;
                                r.measured_at = previous.measured_at;
                            }
                        } else {
                            r.measured_at = Some(crate::history::now_secs());
                        }
                        slot.last = Some((Instant::now(), r));
                    }
                }
                let _ = done.send(());
            });
        }
    }
    if let Some(rx) = first {
        let _ = rx.recv_timeout(FIRST_WAIT);
    }
    let m = slots().lock().ok()?;
    m.get(id)?.last.filter(|(at, _)| at.elapsed().as_secs() < keep).map(|l| l.1)
}

/// The row of the device with the container `container`.
pub(super) fn status(container: &str, name: String, kind: DeviceKind, r: Reading) -> DeviceStatus {
    let detail = r.buds.map_or_else(String::new, |b| {
        let case = b.case.map(|(p, c)| format!("case {p}%{}", if c { " ⚡" } else { "" })).unwrap_or_default();
        format!("{}  {case}", b.text())
    });
    DeviceStatus {
        key: format!("bt:{container}"),
        name,
        kind: if r.buds.is_some() { DeviceKind::Earbuds } else { kind },
        via: "Bluetooth".into(),
        percent: r.percent,
        measured_at: r.measured_at,
        charging: r.charging,
        buds: r.buds,
        detail,
        grace_sec: 300,
        ..Default::default()
    }
}

// ---- Bluetooth LE -------------------------------------------------------------------------------

/// Addresses whose advertisements `wanted` accepts, heard within `ms`, strongest first. With
/// `first_only` it stops at the first one. Active scanning: a name may only be in the scan response.
pub(super) fn le_scan(ms: u64, first_only: bool, wanted: impl Fn(&BluetoothLEAdvertisementReceivedEventArgs) -> bool + Send + 'static) -> Vec<u64> {
    let found: Arc<Mutex<HashMap<u64, i16>>> = Default::default();
    let sink = found.clone();
    let listen = || -> windows::core::Result<()> {
        let watcher = BluetoothLEAdvertisementWatcher::new()?;
        watcher.SetScanningMode(BluetoothLEScanningMode::Active)?;
        watcher.Received(&TypedEventHandler::new(move |_, args: Ref<BluetoothLEAdvertisementReceivedEventArgs>| {
            if let Some(a) = args.as_ref()
                && wanted(a)
                && let Ok(mut m) = sink.lock()
            {
                m.insert(a.BluetoothAddress()?, a.RawSignalStrengthInDBm()?);
            }
            Ok(())
        }))?;
        watcher.Start()?;
        let end = Deadline::in_ms(ms);
        while !end.passed() && !(first_only && found.lock().is_ok_and(|m| !m.is_empty())) {
            std::thread::sleep(Duration::from_millis(100));
        }
        watcher.Stop()
    };
    let _ = listen();
    let mut out: Vec<(u64, i16)> = found.lock().map(|m| m.iter().map(|(&a, &r)| (a, r)).collect()).unwrap_or_default();
    out.sort_by_key(|&(_, rssi)| std::cmp::Reverse(rssi));
    out.into_iter().map(|(a, _)| a).collect()
}

/// The standard Battery Level of a Bluetooth LE device that need not be paired, read and nothing
/// else; the connection is closed afterwards. With `settle` it is read again 2.5 s later and the
/// second value used (some devices first answer a placeholder 100 %).
pub(super) fn le_battery(addr: u64, kind: BluetoothAddressType, settle: bool) -> Option<i32> {
    let device = ble::wait(BluetoothLEDevice::FromBluetoothAddressWithBluetoothAddressTypeAsync(addr, kind).ok()?, 5000)?;
    let read = || -> Option<i32> {
        let found = ble::wait(device.GetGattServicesForUuidWithCacheModeAsync(GattServiceUuids::Battery().ok()?, BluetoothCacheMode::Uncached).ok()?, 15000)?;
        if found.Status().ok()? != GattCommunicationStatus::Success {
            return None;
        }
        let service = found.Services().ok()?.GetAt(0).ok()?;
        let level = || -> Option<i32> {
            let chars = ble::wait(
                service.GetCharacteristicsForUuidWithCacheModeAsync(GattCharacteristicUuids::BatteryLevel().ok()?, BluetoothCacheMode::Uncached).ok()?,
                10000,
            )?;
            let level = chars.Characteristics().ok()?.GetAt(0).ok()?;
            let once = || -> Option<i32> {
                let r = ble::wait(level.ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached).ok()?, 8000)?;
                if r.Status().ok()? != GattCommunicationStatus::Success {
                    return None;
                }
                let byte = DataReader::FromBuffer(&r.Value().ok()?).ok()?.ReadByte().ok()?;
                (byte <= 100).then_some(i32::from(byte))
            };
            let value = once()?;
            if !settle {
                return Some(value);
            }
            std::thread::sleep(Duration::from_millis(2500));
            once()
        };
        let value = level();
        let _ = service.Close();
        value
    };
    let value = read();
    let _ = device.Close();
    value
}

// ---- the classic models -------------------------------------------------------------------------

pub(super) struct Model {
    pub matches: fn(&Device) -> bool,
    pub read: fn(&Device) -> Option<Reading>,
    /// Without separate buds in the reading.
    pub kind: DeviceKind,
    pub every: u64,
    pub keep: u64,
}

/// The first match reads the device, so the broad name matches come last.
const MODELS: [Model; 6] = [sony_mdr::MODEL, nothing_ear::MODEL, soundcore::MODEL, marshall::MODEL, jbl_flip7::MODEL, galaxy_buds::MODEL];

pub fn poll(ctx: &mut PollContext) {
    READS.fetch_add(1, Ordering::Relaxed);
    for d in connected() {
        let Some(m) = MODELS.iter().find(|m| (m.matches)(&d)) else { continue };
        let address = format!("{:012X}", d.addr);
        if ctx.out.iter().any(|o| o.key.ends_with(&address)) {
            continue; // already read by its own driver (moto_buds.rs, baseus.rs)
        }
        let (read, device) = (m.read, d.clone());
        if let Some(r) = cached(&address, m.every, m.keep, true, move || read(&device)) {
            ctx.out.push(status(&d.container, d.name, m.kind, r));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_nodes() {
        let id = r"BTHENUM\{96cc203e-5068-46ad-b32d-e316f5e069ba}_VID&0002054c_PID&0d58\8&2f3a&0&AC800A123456_C00000000";
        assert_eq!(service_node(id), Some((0xAC800A123456, 0x96CC203E_5068_46AD_B32D_E316F5E069BA, true)));
        let local = r"BTHENUM\{00001101-0000-1000-8000-00805F9B34FB}_LOCALMFG&0000\8&1&0&001122334455_C00000000";
        assert_eq!(service_node(local), Some((0x001122334455, SPP, false)));
        assert_eq!(service_node(r"BTHENUM\DEV_AC800A123456\8&1&0&BLUETOOTHDEVICE_AC800A123456"), None);
        assert_eq!(service_node(r"BTHENUM\{short"), None);
    }

    #[test]
    fn waits() {
        assert_eq!((wait_secs(300, 0), wait_secs(300, 1), wait_secs(300, 2), wait_secs(300, 9)), (300, 300, 600, 1800));
        assert_eq!((wait_secs(120, 1), wait_secs(30, 4)), (60, 30));
    }

    #[test]
    fn readings_are_cached() {
        let r = cached("test-first", 3600, 3600, true, || Some(Reading::level(55, false)));
        assert_eq!(r.map(|r| r.percent), Some(55));
        // Not read again before its time.
        let r = cached("test-first", 3600, 3600, true, || Some(Reading::level(1, false)));
        assert_eq!(r.map(|r| r.percent), Some(55));
        assert!(cached("test-failed", 3600, 3600, true, || None).is_none());
        // Asked by the next full read too: still not due. Missing from one: read again at once.
        let read = |percent| cached("test-first", 3600, 3600, true, move || Some(Reading::level(percent, false)));
        READS.fetch_add(1, Ordering::Relaxed);
        assert_eq!(read(2).map(|r| r.percent), Some(55));
        READS.fetch_add(2, Ordering::Relaxed);
        let _ = read(3); // starts the read
        let heard = (0..200).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            read(4).is_some_and(|r| r.percent == 3)
        });
        assert!(heard);
    }

    #[test]
    fn cache_evicts_old_idle_slots_and_preserves_in_flight_reads() {
        let now = Instant::now();
        let stale = now - SLOT_IDLE;
        let mut cache = HashMap::from([
            ("running".into(), Slot { running: true, accessed: Some(stale), ..Default::default() }),
            ("stale".into(), Slot { accessed: Some(stale), ..Default::default() }),
        ]);
        assert!(reserve_slot(&mut cache, "fresh", now));
        assert!(!cache.contains_key("stale"));
        for index in 0..MAX_SLOTS {
            assert!(reserve_slot(&mut cache, &index.to_string(), now));
        }
        assert_eq!(cache.len(), MAX_SLOTS);
        assert!(cache.contains_key("running"));
    }
}
