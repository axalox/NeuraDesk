//! The phone's level from Microsoft Phone Link's Start menu card (#863, #864, contributed by
//! whytomato): an Adaptive Card in Phone Link's package folder, in the language of Windows. Only
//! read, and only used when the card names the same, connected phone.
//!
//! Simplified Chinese is the card seen by the contributor; the English and Japanese texts are the
//! ones the original C++ BatteryHub reads (GPL-3.0, src/drivers/phonelink_protocol.h). A card in
//! another language is ignored and the Bluetooth level stays.
use std::{fs, path::PathBuf, time::Duration};

use windows::{Data::Json::JsonObject, core::HSTRING};

use crate::device::PHONE_LINK_TEXTS;
use crate::i18n::{tr, trf};

/// What follows the phone's name in the card's spoken text while it is connected.
const CONNECTED: [&str; 3] = [" - 已连接到你的电脑", " - Connected to your PC", " - PC に接続しました"];
/// Deeper than any card layout; stops a malformed file from recursing for long.
const MAX_DEPTH: usize = 16;

fn children(object: &JsonObject, field: &str) -> impl Iterator<Item = JsonObject> + use<> {
    let array = object.GetNamedArray(&HSTRING::from(field)).ok();
    let size = array.as_ref().and_then(|a| a.Size().ok()).unwrap_or(0);
    (0..size).filter_map(move |i| array.as_ref()?.GetObjectAt(i).ok())
}

/// `(level, charging)` from the battery indicator's tooltip.
fn status(tooltip: &str) -> Option<(i32, bool)> {
    let (rest, states): (&str, &[(&str, bool)]) = if let Some(r) = tooltip.strip_prefix("电池电量剩余 ") {
        (r, &[("，正在充电", true), ("", false), ("，未在充电", false), ("，未充电", false)])
    } else if let Some(r) = tooltip.strip_prefix("Battery ") {
        (r, &[(" remaining, charging", true), (" remaining", false)])
    } else {
        // Charging is not established for Japanese cards.
        (tooltip.strip_prefix("バッテリー 残量 ")?, &[("", false)])
    };
    let (number, state) = rest.split_once('%')?;
    let percent: u8 = number.parse().ok()?;
    let state = state.trim_end_matches('。');
    let charging = states.iter().find(|(s, _)| *s == state)?.1;
    (percent <= 100).then_some((i32::from(percent), charging))
}

pub(super) struct Reading {
    pub percent: i32,
    pub charging: bool,
    pub detail: String,
}

fn reported(percent: i32, charging: bool, age: Duration) -> Reading {
    let [link, waiting, old] = PHONE_LINK_TEXTS;
    let minutes = age.as_secs() / 60;
    if minutes >= 30 {
        return Reading { percent: -1, charging: false, detail: tr(waiting) };
    }
    let detail = if minutes >= 3 { trf(old, &[("minutes", &minutes.to_string())]) } else { tr(link) };
    Reading { percent, charging, detail }
}

pub(super) fn reading(device_name: &str) -> Option<Reading> {
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(
        "Packages/Microsoft.YourPhone_8wekyb3d8bbwe/LocalState/StartMenu/StartMenuCompanion.json",
    );
    let meta = fs::metadata(&path).ok()?;
    if meta.len() > 2 * 1024 * 1024 {
        return None;
    }
    let data = fs::read_to_string(path).ok()?;
    let (percent, charging) = parse_card(&data, device_name)?;
    Some(reported(percent, charging, meta.modified().ok()?.elapsed().ok()?))
}

/// The first battery tooltip in the card's layout (body / columns / items only).
fn find_status(node: &JsonObject, depth: usize) -> Option<(i32, bool)> {
    if let Some(found) = node.GetNamedString(&HSTRING::from("tooltip")).ok().and_then(|t| status(&t.to_string())) {
        return Some(found);
    }
    if depth >= MAX_DEPTH {
        return None;
    }
    ["body", "columns", "items"].iter().find_map(|field| children(node, field).find_map(|c| find_status(&c, depth + 1)))
}

fn parse_card(data: &str, device_name: &str) -> Option<(i32, bool)> {
    let card = JsonObject::Parse(&HSTRING::from(data.trim_start_matches('\u{feff}'))).ok()?;
    let spoken = card.GetNamedString(&HSTRING::from("speak")).ok()?.to_string();
    let name = CONNECTED.iter().find_map(|suffix| spoken.strip_suffix(suffix))?;
    if name != device_name {
        return None;
    }
    find_status(&card, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quiet_connected_card_does_not_jump_to_the_coarse_bluetooth_level() {
        let last = reported(97, true, Duration::from_secs(181));
        assert_eq!((last.percent, last.charging), (97, true));
        assert!(last.detail.contains('3'));
        let expired = reported(97, true, Duration::from_secs(1800));
        assert_eq!((expired.percent, expired.charging), (-1, false));
    }

    #[test]
    fn phone_link_status_texts() {
        assert_eq!(status("电池电量剩余 96%，正在充电"), Some((96, true)));
        assert_eq!(status("电池电量剩余 95%"), Some((95, false)));
        assert_eq!(status("Battery 80% remaining"), Some((80, false)));
        assert_eq!(status("Battery 80% remaining, charging"), Some((80, true)));
        assert_eq!(status("バッテリー 残量 55%"), Some((55, false)));
        assert_eq!(status("Battery 80%"), None);
        assert_eq!(status("电池状态不可用"), None);
        assert_eq!(status("电池电量剩余 104%"), None);
    }

    #[test]
    fn matches_only_the_connected_phone() {
        let card = r#"{"speak":"Test phone - 已连接到你的电脑","body":[{"columns":[{"items":[{"tooltip":"电池电量剩余 96%，正在充电"}]}]}]}"#;
        assert_eq!(parse_card(card, "Test phone"), Some((96, true)));
        assert_eq!(parse_card(card, "Other phone"), None);
        assert_eq!(parse_card(&card.replace("已连接到你的电脑", "已从电脑断开连接"), "Test phone"), None);
        let english = r#"{"speak":"Test phone - Connected to your PC","body":[{"items":[{"tooltip":"Battery 40% remaining"}]}]}"#;
        assert_eq!(parse_card(english, "Test phone"), Some((40, false)));
    }
}
