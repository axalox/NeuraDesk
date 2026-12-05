//! Glorious wireless mice on Sinowealth's VID 258A (Model O / D family, D 2 PRO), #771. Only the
//! listed products: other brands and keyboards use this vendor id too.
//!
//! The same supplier status query as the Hitscan mice (hitscan.rs), as the original C++ BatteryHub
//! reads them (GPL-3.0, src/drivers/glorious.cpp, from glorious-indicator,
//! github.com/ikajdan/glorious-indicator, and glorious-ctl, github.com/louis4craft/glorious-ctl).
//! Not confirmed on hardware here.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::drivers::hitscan::{Reading, query};

const VID: u16 = 0x258A;
/// (product, name, cable). Cables first: a charging mouse is listed once.
const MODELS: [(u16, &str, bool); 13] = [
    (0x2011, "Glorious Model O Wireless", true),
    (0x2012, "Glorious Model D Wireless", true),
    (0x2013, "Glorious Model O- Wireless", true),
    (0x2014, "Glorious Model D- Wireless", true),
    (0x201A, "Glorious Model D 2 PRO", true),
    (0x2022, "Glorious Model O Wireless", false),
    (0x2023, "Glorious Model D Wireless", false),
    (0x2024, "Glorious Model O- Wireless", false),
    (0x2025, "Glorious Model D- Wireless", false),
    // Its 2.4 GHz receiver, as read by github.com/Rodrigo-200/GloriousBatteryMonitor-Go (its PR 75).
    (0x2027, "Glorious Model O PRO Wireless", false),
    (0x2033, "Glorious Model O 2 Wireless", false),
    (0x2034, "Glorious Model D 2 PRO", false),
    (0x2036, "Glorious Model D 2 PRO", false),
];

pub fn poll(ctx: &mut PollContext) {
    for (pid, name, cable) in MODELS {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.feat_len() == 65);
        let Some(reading) = colls.iter().find_map(query) else { continue };
        let key = format!("glorious:{}", name.to_lowercase().replace(' ', "-"));
        if ctx.out.iter().any(|o| o.key == key) {
            ctx.claim(VID, pid);
            continue;
        }
        let base = DeviceStatus {
            key,
            name: name.into(),
            kind: DeviceKind::Mouse,
            via: if cable { "USB cable" } else { "2.4 GHz receiver" }.into(),
            charging: cable,
            hw: Some((VID, pid)),
            grace_sec: 1800,
            ..Default::default()
        };
        let s = match reading {
            Reading::Awake(percent, charging) => DeviceStatus { percent, charging: charging || cable, ..base },
            Reading::Waking | Reading::Asleep => DeviceStatus { asleep: true, ..base },
        };
        ctx.add(s, VID, pid);
    }
}
