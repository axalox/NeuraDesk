//! Devices that report their battery to Windows as a USB HID battery (the HidBatt driver), with no
//! vendor channel: the level Windows shows in Settings is read from the same battery device, with
//! the documented battery IOCTLs. Only the ids listed here are read (a UPS or a laptop battery is
//! never taken for a device).
//!
//! QCY H3 Pro in USB mode (3654:4A55): its report shows HidBatt beside the audio and media-key
//! interfaces (issue #144). Not confirmed on hardware here.
use std::ffi::c_void;

use windows::core::{GUID, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Power::{
    BATTERY_CHARGING, BATTERY_INFORMATION, BATTERY_QUERY_INFORMATION, BATTERY_STATUS, BATTERY_WAIT_STATUS, BatteryInformation,
    IOCTL_BATTERY_QUERY_INFORMATION, IOCTL_BATTERY_QUERY_STATUS, IOCTL_BATTERY_QUERY_TAG,
};

use crate::device::{DeviceKind, DeviceStatus, PollContext};

/// The battery device interface class (GUID_DEVICE_BATTERY).
const BATTERY_CLASS: GUID = GUID::from_u128(0x72631e54_78a4_11d0_bcf7_00aa00b7b32a);

const DEVICES: [(u16, u16, &str, DeviceKind); 1] = [(0x3654, 0x4A55, "QCY H3 Pro", DeviceKind::Headset)];

/// Whether a battery interface path (hid#vid_3654&pid_4a55&...) belongs to `vid`:`pid`.
fn is_of(path: &str, vid: u16, pid: u16) -> bool {
    path.to_ascii_lowercase().contains(&format!("vid_{vid:04x}&pid_{pid:04x}"))
}

/// Percent from the remaining and full capacity (both in the battery's own unit).
fn level(capacity: u32, full: u32) -> Option<i32> {
    (full > 0 && full != u32::MAX && capacity != u32::MAX).then(|| ((capacity as u64 * 100 + full as u64 / 2) / full as u64).min(100) as i32)
}

/// The paths of the battery devices present.
fn battery_paths() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let Ok(di) = SetupDiGetClassDevsW(Some(&BATTERY_CLASS), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) else { return out };
        let mut ifd = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
        let mut i = 0;
        while SetupDiEnumDeviceInterfaces(di, None, &BATTERY_CLASS, i, &mut ifd).is_ok() {
            i += 1;
            let mut need = 0u32;
            let _ = SetupDiGetDeviceInterfaceDetailW(di, &ifd, None, 0, Some(&mut need), None);
            if need < size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 {
                continue;
            }
            // u32 storage: aligned for the header.
            let mut buf = vec![0u32; (need as usize).div_ceil(4)];
            let det = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*det).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(di, &ifd, Some(det), need, None, None).is_ok() {
                let path = std::ptr::addr_of!((*det).DevicePath) as *const u16;
                out.push(PCWSTR(path).to_string().unwrap_or_default());
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(di);
    }
    out
}

/// One battery IOCTL; None when it fails.
unsafe fn ioctl<I, O: Default>(h: HANDLE, code: u32, input: &I) -> Option<O> {
    let mut out = O::default();
    let mut n = 0u32;
    unsafe {
        DeviceIoControl(
            h,
            code,
            Some(input as *const I as *const c_void),
            size_of::<I>() as u32,
            Some(&mut out as *mut O as *mut c_void),
            size_of::<O>() as u32,
            Some(&mut n),
            None,
        )
        .ok()?;
    }
    Some(out)
}

/// (percent, charging) of the battery device at `path`.
fn read(path: &str) -> Option<(i32, bool)> {
    let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
    unsafe {
        let h = CreateFileW(
            PCWSTR(wide.as_ptr()),
            (GENERIC_READ | GENERIC_WRITE).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
        .ok()?;
        let result = (|| {
            let tag: u32 = ioctl(h, IOCTL_BATTERY_QUERY_TAG, &0u32).filter(|t| *t != 0)?;
            let query = BATTERY_QUERY_INFORMATION { BatteryTag: tag, InformationLevel: BatteryInformation, AtRate: 0 };
            let info: BATTERY_INFORMATION = ioctl(h, IOCTL_BATTERY_QUERY_INFORMATION, &query)?;
            let wait = BATTERY_WAIT_STATUS { BatteryTag: tag, ..Default::default() };
            let status: BATTERY_STATUS = ioctl(h, IOCTL_BATTERY_QUERY_STATUS, &wait)?;
            Some((level(status.Capacity, info.FullChargedCapacity)?, status.PowerState & BATTERY_CHARGING != 0))
        })();
        let _ = CloseHandle(h);
        result
    }
}

pub fn poll(ctx: &mut PollContext) {
    for (vid, pid, name, kind) in DEVICES {
        // The battery list is read only while the device is plugged in.
        if ctx.is_claimed(vid, pid) || !ctx.products(vid).contains(&(vid, pid)) {
            continue;
        }
        let Some((percent, charging)) = battery_paths().iter().filter(|p| is_of(p, vid, pid)).find_map(|p| read(p)) else { continue };
        let s = DeviceStatus {
            key: format!("hidbatt:{vid:04x}:{pid:04x}"),
            name: name.into(),
            kind,
            via: "USB cable".into(),
            percent,
            charging,
            hw: Some((vid, pid)),
            ..Default::default()
        };
        ctx.add(s, vid, pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_and_levels() {
        let path = r"\\?\hid#vid_3654&pid_4a55&mi_03&col02#8&1&0&0001#{72631e54-78a4-11d0-bcf7-00aa00b7b32a}";
        assert!(is_of(path, 0x3654, 0x4A55));
        assert!(!is_of(r"\\?\acpi#pnp0c0a#1#{72631e54}", 0x3654, 0x4A55));
        assert_eq!(level(57, 100), Some(57));
        assert_eq!(level(2999, 4000), Some(75));
        assert_eq!(level(110, 100), Some(100));
        assert_eq!(level(50, 0), None);
        assert_eq!(level(u32::MAX, 100), None);
    }
}
