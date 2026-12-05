//! Gsky wireless-module protocol: keyboards on the Gsky 2.4 GHz module (Dark Project Onionite
//! and others). The dongle exposes a vendor collection `FF60:0061` (33 bytes, report id 0 +
//! 32-byte payload), bidirectional. Protocol recovered from Dark Project's web configurator at
//! https://software.darkproject.eu/ (device router id "GskyWirelessModuleSeries").
//!
//! On the dongle's `FF60:0061` collection:
//!
//!   send  00 05 01 01 0A 07 8B 00 ... 00
//!   reply 05 A1 01 0A 07 8B SS DD BB VV 00 ... 00
//!          SS = sleep timer, DD = debounce, BB = battery level (0..100, clamped), VV = 0x37.
//!
//! Charging state is not reported by the protocol; the cable (same group) is listed as a product
//! and, when present together with the dongle, marks the keyboard as charging.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{self, HidColl, HidDev};

struct Product {
    vid: u16,
    pid: u16,
    name: &'static str,
    /// Receiver and cable of one keyboard share the group, so a charging keyboard is listed once.
    group: &'static str,
    cable: bool,
}

const fn p(vid: u16, pid: u16, name: &'static str, group: &'static str, cable: bool) -> Product {
    Product { vid, pid, name, group, cable }
}

const PRODUCTS: [Product; 2] = [
    p(0x342D, 0xE411, "Dark Project ALU87A Onionite", "DPKB_ONIONITE_87_ANSI_WL", false),
    p(0x342D, 0xE410, "Dark Project ALU87A Onionite", "DPKB_ONIONITE_87_ANSI_WL", true),
];

fn battery_collection(c: &HidColl) -> bool {
    c.page() == 0xFF60 && c.usage() == 0x0061 && c.in_len() as usize >= 9 && c.out_len() as usize >= 33
}

fn request() -> [u8; 33] {
    let mut r = [0u8; 33];
    r[1] = 0x05;
    r[2] = 0x01;
    r[3] = 0x01;
    r[4] = 0x0A;
    r[5] = 0x07;
    r[6] = 0x8B;
    r
}

fn valid_reply(r: &[u8]) -> bool {
    r.len() >= 9
        && r[0] == 0x05
        && r[1] == 0xA1
        && r[2] == 0x01
        && r[3] == 0x0A
        && r[4] == 0x07
        && r[5] == 0x8B
}

/// The receiver id also carries other brands' keyboards (e.g. "RSQ_20055_2.4G"): those keep their
/// own USB product name; `known` is for Dark Project's ("ONIONITE87_2.4G") or a nameless one.
fn shown_name(product: &str, known: &str) -> String {
    let p = product.trim().trim_end_matches("_2.4G");
    if p.is_empty() || p.to_ascii_uppercase().contains("ONIONITE") { known.into() } else { p.into() }
}

fn key(prod: &Product) -> String {
    format!("gsky:{}", prod.group)
}

fn cable_present(ctx: &PollContext, vid: u16, group: &str) -> bool {
    ctx.colls.iter().any(|c| {
        c.vid == vid && PRODUCTS.iter().any(|p| p.cable && p.vid == c.vid && p.pid == c.pid && p.group == group)
    })
}

pub fn poll(ctx: &mut PollContext) {
    for prod in &PRODUCTS {
        let (vid, pid) = (prod.vid, prod.pid);
        if ctx.is_claimed(vid, pid) {
            continue;
        }
        // Only the dongle reports battery; the cable entry is only used for charging detection.
        if prod.cable {
            continue;
        }

        let k = key(prod);
        let is_cable_present = cable_present(ctx, vid, prod.group);

        let colls = ctx.find(vid, pid, battery_collection);
        let Some(c) = colls.first() else { continue; };
        let Some(d) = HidDev::open(c) else { continue; };

        d.flush();
        if !d.write(&request()) {
            continue;
        }
        let mut resp: Option<Vec<u8>> = None;
        for _ in 0..20 {
            if let Some(r) = d.read(100) {
                if valid_reply(&r) {
                    resp = Some(r);
                    break;
                }
            }
        }
        let Some(r) = resp else { continue; };
        let raw = r[8] as i32;
        if raw <= 0 {
            continue;
        }

        let charging = is_cable_present;
        let via = if is_cable_present { "USB cable" } else { "2.4 GHz receiver" };

        ctx.add(
            DeviceStatus {
                key: k,
                name: shown_name(&hid::product_string(c), prod.name),
                kind: DeviceKind::Keyboard,
                via: via.into(),
                percent: raw.min(100),
                charging,
                hw: Some((vid, pid)),
                grace_sec: 1800,
                ..Default::default()
            },
            vid,
            pid,
        );

        // Claim the cable too, so the generic fallback does not list it separately while the
        // dongle is present (charging is already reflected in the entry above).
        if is_cable_present {
            for cp in PRODUCTS.iter().filter(|p| p.cable && p.vid == vid && p.group == prod.group) {
                if ctx.colls.iter().any(|c| c.vid == cp.vid && c.pid == cp.pid) && !ctx.is_claimed(cp.vid, cp.pid) {
                    ctx.claim(cp.vid, cp.pid);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_keyboards_keep_their_name() {
        assert_eq!(shown_name("ONIONITE87_2.4G", "Dark Project"), "Dark Project");
        assert_eq!(shown_name("RSQ_20055_2.4G", "Dark Project"), "RSQ_20055");
        assert_eq!(shown_name("", "Dark Project"), "Dark Project");
    }

    #[test]
    fn request_shape() {
        let r = request();
        assert_eq!(r[0], 0);
        assert_eq!(&r[1..7], &[0x05, 0x01, 0x01, 0x0A, 0x07, 0x8B]);
        assert!(r[7..].iter().all(|&b| b == 0));
    }

    #[test]
    fn reply_validation() {
        let mut r = vec![0u8; 32];
        r[0] = 0x05; r[1] = 0xA1; r[2] = 0x01; r[3] = 0x0A; r[4] = 0x07; r[5] = 0x8B; r[8] = 78;
        assert!(valid_reply(&r));
        r[5] = 0x8C;
        assert!(!valid_reply(&r));
    }

    #[test]
    fn collection_match() {
        let c = HidColl { usage_page: 0xFF60, usage_id: 0x0061, input_len: 33, output_len: 33, ..Default::default() };
        assert!(battery_collection(&c));
        assert!(!battery_collection(&HidColl { usage_page: 0xFF00, ..c.clone() }));
    }

    #[test]
    fn products_share_group() {
        let dongle = PRODUCTS.iter().find(|p| !p.cable).unwrap();
        let cable = PRODUCTS.iter().find(|p| p.cable).unwrap();
        assert_eq!(dongle.group, cable.group);
        assert_eq!(key(dongle), key(cable));
    }

    #[test]
    fn products_non_empty() {
        assert!(!PRODUCTS.is_empty());
    }
}
