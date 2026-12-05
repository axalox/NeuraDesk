//! Les pilotes de BatteryHub (github.com/ferloom/Wireless-Device-Battery-Monitor, GPL-3.0-or-later,
//! recodage en Rust de l'original C++ de krisgfx9), copiés TELS QUELS.
//!
//! ⛔ CE FICHIER EST À NOUS : `tools/batterie_hub_sync.py` ne l'écrase jamais. Il ne liste que les
//! modules de l'amont dont les pilotes ont besoin ; tout le reste (fenêtres, réglages, mesures
//! du processeur…) n'est pas copié. Aucune modification locale dans les autres fichiers.
#![cfg(windows)]

pub mod audio;
pub mod ble;
pub mod device;
pub mod drivers;
pub mod hid;
pub mod history;
pub mod i18n;
pub mod install;
pub mod report;
pub mod update;
pub mod util;

pub use device::{DeviceKind, DeviceStatus, poll_all_devices};
