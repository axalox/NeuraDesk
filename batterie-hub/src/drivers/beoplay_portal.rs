//! Bang & Olufsen Beoplay Portal (PC / PlayStation) on its Beoplay Portal Link C dongle
//! (0CD4:1038). The dongle has no vendor HID channel (only consumer keys) and its USB serial port
//! is undocumented, but the headset keeps a Bluetooth LE side for the Bang & Olufsen app with the
//! standard Battery Service (0x180F, Battery Level 0x2A19), readable without pairing, as B&O's own
//! web updater (update.bang-olufsen.com) reads it. It is found by the Bang & Olufsen company id
//! (0x0103) in its scan response, whose first two bytes are the product id (0x6015 for the PC / PS
//! edition), or by its name. Its address is a resolvable private one that changes every few
//! minutes, so the headset is looked for again before every read, and an old address is never
//! tried. Read, and let go again: nothing is written.
//!
//! The level carries no charging flag. While the headset is plugged into the PC with its USB cable
//! (0CD4:1036) it charges, so that is shown as charging (and as full at 100 %).
//!
//! Checked on hardware: a Beoplay Portal PC/PS (model DH2P, firmware 1.1.4) on its Link C dongle,
//! read without pairing it (the headset in use on the dongle at the time).
use windows::Devices::Bluetooth::Advertisement::BluetoothLEAdvertisementReceivedEventArgs;
use windows::Devices::Bluetooth::BluetoothAddressType;
use windows::Storage::Streams::DataReader;

use super::bt_link::{Reading, SESSION_EVERY, cached, le_battery, le_scan, status};
use crate::device::{DeviceKind, PollContext};

/// Bang & Olufsen's USB vendor id.
pub const VENDOR: u16 = 0x0CD4;
/// The Beoplay Portal Link C dongle.
pub const DONGLE: (u16, u16) = (VENDOR, 0x1038);
/// The headset itself on its USB cable (audio, charging).
pub const HEADSET_USB: (u16, u16) = (VENDOR, 0x1036);
/// Bang & Olufsen's Bluetooth company id.
const COMPANY: u16 = 0x0103;
/// Beoplay Portal PC / PS in the first two bytes of the manufacturer data.
const PRODUCT_PC_PS: [u8; 2] = [0x60, 0x15];

/// Bang & Olufsen manufacturer data of a Beoplay Portal PC / PS.
fn is_portal_data(data: &[u8]) -> bool {
    data.starts_with(&PRODUCT_PC_PS)
}

fn is_portal_name(name: &str) -> bool {
    name.trim().to_lowercase().starts_with("beoplay portal")
}

fn is_portal(a: &BluetoothLEAdvertisementReceivedEventArgs) -> bool {
    let Ok(adv) = a.Advertisement() else { return false };
    if adv.LocalName().is_ok_and(|n| is_portal_name(&n.to_string())) {
        return true;
    }
    let Ok(list) = adv.GetManufacturerDataByCompanyId(COMPANY) else { return false };
    (0..list.Size().unwrap_or(0)).any(|i| {
        list.GetAt(i)
            .and_then(|m| m.Data())
            .ok()
            .and_then(|buf| {
                let len = buf.Length().ok()? as usize;
                let mut v = vec![0u8; len];
                DataReader::FromBuffer(&buf).ok()?.ReadBytes(&mut v).ok()?;
                Some(v)
            })
            .is_some_and(|d| is_portal_data(&d))
    })
}

fn read(charging: bool) -> Option<Reading> {
    // Not heard: switched off or out of range (its last address has expired by now anyway).
    let address = *le_scan(6000, true, is_portal).first()?;
    let level = le_battery(address, BluetoothAddressType::Random, false)?;
    Some(Reading::level(level, charging))
}

fn present(ids: &[String], (vid, pid): (u16, u16)) -> bool {
    let want = format!("VID_{vid:04X}&PID_{pid:04X}");
    ids.iter().any(|id| id.to_ascii_uppercase().contains(&want))
}

pub fn poll(ctx: &mut PollContext) {
    let ids = super::sdi::present_ids("USB");
    let dongle = present(&ids, DONGLE);
    let cable = present(&ids, HEADSET_USB);
    if !dongle && !cable {
        return; // no Bluetooth scan for everyone else
    }
    // Headphones: read at most every five minutes (see SESSION_EVERY), the first read waited for.
    // A level is kept for 15 minutes, past a missed read or two, and then the headset goes.
    let reading = cached("beoplay-portal", SESSION_EVERY, 900, true, move || read(cable));
    ctx.claim(DONGLE.0, DONGLE.1);
    if let Some(r) = reading {
        // One row even when the headset's address changes.
        let mut s = status("beoplay-portal", "Beoplay Portal".into(), DeviceKind::Headset, r);
        s.vid = VENDOR;
        s.via = if dongle { "2.4 GHz receiver" } else { "USB cable" }.into();
        ctx.out.push(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_the_portal() {
        // Scan response of a Beoplay Portal PC/PS: product 0x6015, then its serial number 35799149.
        assert!(is_portal_data(&[0x60, 0x15, 0x35, 0x79, 0x91, 0x49]));
        assert!(!is_portal_data(&[0x60, 0x1A, 0x00, 0x00])); // Beocom EX
        assert!(!is_portal_data(&[0x60]));
        assert!(is_portal_name("Beoplay Portal PC/P"));
        assert!(is_portal_name("beoplay portal"));
        assert!(!is_portal_name("Beoplay H95"));
    }

    #[test]
    fn usb_ids() {
        let ids = vec![r"USB\VID_0CD4&PID_1038&MI_03\9&18D29FB6&0&0003".to_string()];
        assert!(present(&ids, DONGLE));
        assert!(!present(&ids, HEADSET_USB));
    }
}
