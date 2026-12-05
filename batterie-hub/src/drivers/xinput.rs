//! Xbox controllers.
//!  1. Windows.Gaming.Input: every Xbox controller Windows knows, with a real battery report
//!     (remaining / full mWh -> %).
//!  2. XInput fallback: coarse levels (empty / low / medium / full), also covering headsets
//!     plugged into a controller.
use std::sync::OnceLock;

use windows::Gaming::Input::RawGameController;
use windows::System::Power::BatteryStatus;
use windows::Win32::UI::Input::XboxController::{
    BATTERY_DEVTYPE, BATTERY_DEVTYPE_GAMEPAD, BATTERY_DEVTYPE_HEADSET, BATTERY_LEVEL_EMPTY, BATTERY_LEVEL_LOW, BATTERY_LEVEL_MEDIUM, BATTERY_TYPE_DISCONNECTED,
    BATTERY_TYPE_UNKNOWN, BATTERY_TYPE_WIRED, XINPUT_BATTERY_INFORMATION, XINPUT_STATE, XInputGetBatteryInformation, XInputGetState,
};

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::util::{clamp100, hex4, sleep_ms};

/// Vendors whose controllers report a real battery through Windows.Gaming.Input.
fn wgi_vendor(vid: u16) -> bool {
    vid == 0x045E || vid == 0x3537
}

/// Whether Windows.Gaming.Input holds a measured level for this pad. Xbox 360-type pads (also many
/// third-party ones in X-input mode) only know four steps (the original C++ BatteryHub 1.1.3,
/// coarse_level.h).
fn wgi_real_battery(vid: u16, pid: u16) -> bool {
    wgi_vendor(vid) && !(vid == 0x045E && matches!(pid, 0x028E | 0x0719 | 0x02A1))
}

/// Windows synthesizes a 1000/1000 Discharging WGI battery report for Xbox 360 (`045E:028E`) and
/// wired/emulated XInput controllers whose XInput slot reports `BATTERY_TYPE_WIRED` or `UNKNOWN`.
pub fn is_synthetic_wgi_report(vid: u16, pid: u16, rem: i32, full: i32, st: BatteryStatus, xinput_no_battery: bool) -> bool {
    if st != BatteryStatus::Discharging || rem != full {
        return false;
    }
    xinput_no_battery || (vid == 0x045E && pid == 0x028E)
}

/// Products whose connected XInput slot reports `BATTERY_TYPE_WIRED` or `BATTERY_TYPE_UNKNOWN`.
fn xinput_no_battery_products() -> Vec<(u16, u16)> {
    let mut out = Vec::new();
    for user in 0..4u32 {
        let mut st = XINPUT_STATE::default();
        if unsafe { XInputGetState(user, &mut st) } != 0 {
            continue;
        }
        let mut bi = XINPUT_BATTERY_INFORMATION::default();
        if unsafe { XInputGetBatteryInformation(user, BATTERY_DEVTYPE_GAMEPAD, &mut bi) } == 0
            && matches!(bi.BatteryType, BATTERY_TYPE_WIRED | BATTERY_TYPE_UNKNOWN)
            && let Some(id) = slot_product(user)
        {
            out.push(id);
        }
    }
    out
}

/// Returns (added, third_party).
fn poll_wgi(ctx: &mut PollContext) -> (usize, usize) {
    static WARMED: OnceLock<()> = OnceLock::new();
    if WARMED.set(()).is_ok() {
        // The controller list fills in asynchronously after first use.
        let _ = RawGameController::RawGameControllers();
        sleep_ms(300);
    }
    let Ok(list) = RawGameController::RawGameControllers() else { return (0, 0) };
    let no_batt = xinput_no_battery_products();
    let (mut added, mut third) = (0, 0);
    // Claimed after the loop: two identical pads are two entries (#1083).
    let mut read = Vec::new();
    for i in 0..list.Size().unwrap_or(0) {
        let Ok(raw) = list.GetAt(i) else { continue };
        let vid = raw.HardwareVendorId().unwrap_or(0);
        let pid = raw.HardwareProductId().unwrap_or(0);
        if ctx.is_claimed(vid, pid) || !wgi_real_battery(vid, pid) {
            continue;
        }
        let Ok(report) = raw.TryGetBatteryReport() else { continue };
        let rem = report.RemainingCapacityInMilliwattHours().and_then(|r| r.Value()).unwrap_or(0);
        let full = report.FullChargeCapacityInMilliwattHours().and_then(|r| r.Value()).unwrap_or(0);
        let st = report.Status().unwrap_or(BatteryStatus::NotPresent);
        if full <= 0 || st == BatteryStatus::NotPresent {
            continue;
        }
        if is_synthetic_wgi_report(vid, pid, rem, full, st, no_batt.contains(&(vid, pid))) {
            continue;
        }
        let mut name = raw.DisplayName().map(|h| h.to_string()).unwrap_or_default();
        if name.is_empty() {
            name = "Xbox controller".into();
        }
        if vid == 0x3537 {
            name = "GameSir controller".into();
        }
        let s = DeviceStatus {
            key: format!("xbox:{}:{}", hex4(pid), i),
            name,
            kind: DeviceKind::Gamepad,
            via: "Xbox Wireless / Bluetooth".into(),
            percent: clamp100(rem * 100 / full),
            charging: st == BatteryStatus::Charging,
            xinput_product: Some((vid, pid)),
            vid,
            ..Default::default()
        };
        // Windows Gaming Input does not expose when it measured this report.
        ctx.out.push(s);
        read.push((vid, pid));
        added += 1;
        if vid != 0x045E {
            third += 1;
        }
    }
    for (vid, pid) in read {
        ctx.claim(vid, pid);
    }
    (added, third)
}

fn query(user: u32, ty: BATTERY_DEVTYPE) -> Option<XINPUT_BATTERY_INFORMATION> {
    let mut bi = XINPUT_BATTERY_INFORMATION::default();
    let ok = unsafe { XInputGetBatteryInformation(user, ty, &mut bi) } == 0;
    (ok && !matches!(bi.BatteryType, BATTERY_TYPE_DISCONNECTED | BATTERY_TYPE_WIRED | BATTERY_TYPE_UNKNOWN)).then_some(bi)
}

// XInput 1.4 exposes the slot's VID/PID via ordinal 108 (also used by SDL).
// Match the slot before suppressing its duplicate gamepad and headset readings.
pub(crate) fn slot_product(user: u32) -> Option<(u16, u16)> {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::UI::Input::XboxController::XINPUT_CAPABILITIES;

    #[repr(C)]
    #[derive(Default)]
    struct CapabilitiesEx {
        capabilities: XINPUT_CAPABILITIES,
        vendor: u16,
        product: u16,
        version: u16,
        reserved: u16,
        reserved2: u32,
    }
    type Query = unsafe extern "system" fn(u32, u32, u32, *mut CapabilitiesEx) -> u32;
    static QUERY: OnceLock<Option<Query>> = OnceLock::new();
    let query = (*QUERY.get_or_init(|| unsafe {
        let module = GetModuleHandleW(windows::core::w!("xinput1_4.dll")).ok()?;
        let proc = GetProcAddress(module, windows::core::PCSTR(108 as *const u8))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Query>(proc))
    }))?;
    let mut caps = CapabilitiesEx::default();
    (unsafe { query(1, user, 0, &mut caps) } == 0).then_some((caps.vendor, caps.product))
}

pub fn poll(ctx: &mut PollContext) {
    let bt_xbox = ctx.out.iter().any(|s| s.via == "Bluetooth" && s.name.contains("Xbox"));
    // Windows.Gaming.Input loads a whole input stack into the process, so it is only used when an
    // Xbox-type controller is actually there: an XInput slot in use, or a Microsoft / GameSir gamepad
    // collection (Bluetooth controllers).
    let xinput_pad = (0..4u32).any(|u| {
        let mut st = XINPUT_STATE::default();
        unsafe { XInputGetState(u, &mut st) == 0 }
    });
    let hid_pad = ctx.colls.iter().any(|c| wgi_vendor(c.vid) && c.page() == 0x01 && (c.usage() == 0x04 || c.usage() == 0x05));
    let (precise, third) = if bt_xbox || !(xinput_pad || hid_pad) { (0, 0) } else { poll_wgi(ctx) };
    // GameSir pads answer the headset query with their own battery; skip if all precise pads are third-party.
    let skip_headset = precise > 0 && third == precise;
    for user in 0..4u32 {
        let mut state = XINPUT_STATE::default();
        if unsafe { XInputGetState(user, &mut state) } != 0 {
            continue; // only slots with a controller connected
        }
        let pad = query(user, BATTERY_DEVTYPE_GAMEPAD);
        let product = slot_product(user);
        let has_vendor_reading = |hw| ctx.out.iter().any(|s| s.hw == Some(hw) && s.kind == DeviceKind::Gamepad);
        if product.is_some_and(|(vid, pid)| (super::gamesir::supports(vid, pid) || super::gamesir_sapjoy::supports(vid, pid)) && has_vendor_reading((vid, pid))) {
            continue;
        }
        // Read over Bluetooth LE (gamesir_ble.rs, armorx.rs): XInput only ever says "Full" for these.
        if product.is_some_and(|p| [super::gamesir_ble::DONGLE, super::armorx::DONGLE].contains(&p) && ctx.is_claimed(p.0, p.1)) {
            continue;
        }
        let flydigi_hid = product.is_some_and(|(vid, pid)| super::flydigi::supports(vid, pid) && has_vendor_reading((vid, pid)));
        // A pad that is never among the precise ones is listed also beside them.
        let coarse_only = product.is_some_and(|(vid, pid)| !wgi_real_battery(vid, pid) && !ctx.is_claimed(vid, pid));
        for ty in [BATTERY_DEVTYPE_GAMEPAD, BATTERY_DEVTYPE_HEADSET] {
            let is_pad = ty == BATTERY_DEVTYPE_GAMEPAD;
            if is_pad && (flydigi_hid || (bt_xbox || precise > 0) && !coarse_only) {
                continue; // already shown precisely
            }
            if !is_pad && skip_headset {
                continue;
            }
            let bi = if is_pad {
                match pad {
                    Some(p) => p,
                    None => continue,
                }
            } else {
                let Some(bi) = query(user, ty) else { continue };
                if bi.BatteryType == BATTERY_TYPE_UNKNOWN {
                    continue;
                }
                // Xbox One / Series controllers echo their own battery for the headset query.
                if pad.is_some_and(|p| p.BatteryType == bi.BatteryType && p.BatteryLevel == bi.BatteryLevel) {
                    continue;
                }
                bi
            };
            let (percent, text) = match bi.BatteryLevel {
                BATTERY_LEVEL_EMPTY => (5, "Empty"),
                BATTERY_LEVEL_LOW => (25, "Low"),
                BATTERY_LEVEL_MEDIUM => (60, "Medium"),
                _ => (100, "Full"),
            };
            ctx.out.push(DeviceStatus {
                key: format!("xinput:{}:{}", user, ty.0),
                name: if is_pad { format!("Xbox controller {}", user + 1) } else { "Xbox headset".into() },
                kind: if is_pad { DeviceKind::Gamepad } else { DeviceKind::Headset },
                via: "Xbox Wireless".into(),
                percent,
                level_text: text.into(),
                xinput_product: if is_pad { product } else { None },
                ..Default::default()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xbox_360_pads_have_no_measured_level() {
        assert!(wgi_real_battery(0x045E, 0x0B13) && wgi_real_battery(0x3537, 0x105E));
        assert!(!wgi_real_battery(0x045E, 0x028E) && !wgi_real_battery(0x045E, 0x0719) && !wgi_real_battery(0x2DC8, 0x310A));
    }

    #[test]
    fn filters_synthetic_wgi_reports() {
        // Xbox 360 Controller for Windows (045E:028E) or wired/unknown XInput 1000/1000 Discharging.
        assert!(is_synthetic_wgi_report(0x045E, 0x028E, 1000, 1000, BatteryStatus::Discharging, false));
        assert!(is_synthetic_wgi_report(0x3537, 0x1099, 1000, 1000, BatteryStatus::Discharging, true));
        // Genuine wireless Xbox Series controller at 100% or partial discharge is kept.
        assert!(!is_synthetic_wgi_report(0x045E, 0x0B13, 1000, 1000, BatteryStatus::Discharging, false));
        assert!(!is_synthetic_wgi_report(0x045E, 0x02E0, 700, 1000, BatteryStatus::Discharging, true));
        // Charging over USB (Play & Charge) is kept.
        assert!(!is_synthetic_wgi_report(0x045E, 0x0B12, 1000, 1000, BatteryStatus::Charging, true));
    }
}
