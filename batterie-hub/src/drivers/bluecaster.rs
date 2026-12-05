//! Headphones connected through BlueCaster (github.com/SeiyaFunaokaJP/BlueCaster).
//!
//! BlueCaster takes a USB Bluetooth adapter over with WinUSB and drives it through BTstack itself,
//! so the headphones it connects are not in Windows' Bluetooth stack and Windows keeps no battery
//! property for them (the Bluetooth driver never sees them). BlueCaster learns the level from the
//! hands-free profile - the headphones report it with the HFP HF indicator "battery level"
//! (AT+BIEV=2,<level>), logged as "HFP: battery level 66% (HF indicator)" - or from the LE Audio
//! Battery Service, and publishes it to its window process in a state snapshot.
//!
//! That snapshot comes over the per-user named pipe \\.\pipe\bluecaster-<user SID>, BlueCaster's
//! documented IPC for third-party tools (docs/integration.md in its repository): several clients
//! may be connected at once, the window keeps its own connection, and only the method list needs
//! requests - a snapshot arrives by itself once a client says hello:
//!   -> {"type":"hello","protocol":1,"client":"batteryhub/2.1.1"}
//!   <- {"type":"welcome","protocol":1,"server":"bluecaster-core/3.0.1","features":[...]}
//!   <- {"type":"snapshot","rev":64,"state":{ ... "stream":{ "state":"streaming",
//!        "profile":"MR260 | aptX Adaptive LL", "battery":66, "battery_refused":false, ... } ... }}
//! A message is a 4-byte little-endian length followed by that many bytes of UTF-8 JSON.
//!
//! The protocol may still change between releases, so the parse below is strict: anything
//! unexpected means no device is reported. Nothing is ever sent to the adapter or the headphones,
//! and without a running core (no pipe) there is nothing to open: one directory search per poll.
//
//! 2.0.x and earlier served the pipe as \\.\pipe\a2dpwb-<user SID>; 3.0.0 answers on both names
//! and keeps the old one for at least six months, so both are searched. A core started as the
//! keyboard service answers on \\.\pipe\bluecaster-service instead, which the same search finds.
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_WRITE_DATA, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_MODE, FindClose, FindFirstFileW, FindNextFileW, OPEN_EXISTING, ReadFile, SECURITY_IDENTIFICATION,
    SECURITY_SQOS_PRESENT, WIN32_FIND_DATAW, WriteFile,
};
use windows::Win32::System::Pipes::PeekNamedPipe;
use windows::Win32::System::Threading::Sleep;
use windows::core::HSTRING;

use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::util::Deadline;

/// The name the core logs and shows for us: any name and version, as BlueCaster asks of a client.
fn hello() -> String {
    format!(r#"{{"type":"hello","protocol":1,"client":"batteryhub/{}"}}"#, crate::install::VERSION)
}
const WAIT_MS: u64 = 900; // handshake + snapshot; the core answers at once
const MESSAGES: usize = 4; // welcome, then the snapshot
const MAX_MESSAGE: usize = 4 << 20; // the snapshot is about 7 KB
const POLL_MS: u32 = 10;
const GRACE_SEC: u32 = 300;

/// The names of the running cores' pipes (`bluecaster-<SID>` one per user session, the service's
/// `bluecaster-service`, and the pre-3.0 `a2dpwb-<SID>`).
fn pipe_names() -> Vec<String> {
    let new = pipes_of(r"\\.\pipe\bluecaster-*");
    let mut names = new.clone();
    for old in pipes_of(r"\\.\pipe\a2dpwb-*") {
        if new_name(&old).is_none_or(|n| !new.contains(&n)) {
            names.push(old);
        }
    }
    names
}

/// `a2dpwb-<SID>` is the same core that 3.0.0 also serves as `bluecaster-<SID>`: read it once.
fn new_name(old: &str) -> Option<String> {
    old.strip_prefix("a2dpwb-").map(|sid| format!("bluecaster-{sid}"))
}

fn pipes_of(pattern: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut fd = unsafe { std::mem::zeroed::<WIN32_FIND_DATAW>() };
    let Ok(find) = (unsafe { FindFirstFileW(&HSTRING::from(pattern), &mut fd) }) else {
        return names;
    };
    loop {
        let end = fd.cFileName.iter().position(|c| *c == 0).unwrap_or(fd.cFileName.len());
        names.push(String::from_utf16_lossy(&fd.cFileName[..end]));
        if unsafe { FindNextFileW(find, &mut fd) }.is_err() {
            break;
        }
    }
    let _ = unsafe { FindClose(find) };
    names
}

struct Pipe(HANDLE);

impl Drop for Pipe {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

impl Pipe {
    fn open(name: &str) -> Option<Self> {
        // Read and data write only: GENERIC_WRITE also asks for FILE_CREATE_PIPE_INSTANCE, which the
        // core's service pipe refuses (BlueCaster's integration notes).
        let path = HSTRING::from(format!(r"\\.\pipe\{name}"));
        // Identification only: whatever answers on this name cannot impersonate the user.
        let flags = FILE_FLAGS_AND_ATTRIBUTES(SECURITY_SQOS_PRESENT.0 | SECURITY_IDENTIFICATION.0);
        // shortcut: synchronous pipe, so a server that never takes the hello would hold the read of
        // the devices; use overlapped I/O if that is ever seen.
        unsafe { CreateFileW(&path, GENERIC_READ.0 | FILE_WRITE_DATA.0, FILE_SHARE_MODE(0), None, OPEN_EXISTING, flags, None) }
            .ok()
            .filter(|h| !h.is_invalid())
            .map(Self)
    }

    fn write_all(&self, data: &[u8]) -> bool {
        let mut wrote = 0u32;
        unsafe { WriteFile(self.0, Some(data), Some(&mut wrote), None) }.is_ok() && wrote as usize == data.len()
    }

    /// Reads exactly `buf`, waiting for the core to write it until `end` (a pipe read would
    /// otherwise block forever).
    fn read_all(&self, buf: &mut [u8], end: &Deadline) -> bool {
        let mut done = 0;
        while done < buf.len() {
            if end.passed() {
                return false;
            }
            let mut avail = 0u32;
            if unsafe { PeekNamedPipe(self.0, None, 0, None, Some(&mut avail), None) }.is_err() {
                return false;
            }
            if avail == 0 {
                unsafe { Sleep(POLL_MS) };
                continue;
            }
            let want = (buf.len() - done).min(avail as usize);
            let mut got = 0u32;
            if unsafe { ReadFile(self.0, Some(&mut buf[done..done + want]), Some(&mut got), None) }.is_err() || got == 0 {
                return false;
            }
            done += got as usize;
        }
        true
    }
}

/// A length-prefixed message on the pipe.
fn framed(msg: &str) -> Vec<u8> {
    let mut f = (msg.len() as u32).to_le_bytes().to_vec();
    f.extend_from_slice(msg.as_bytes());
    f
}

fn read_message(pipe: &Pipe, end: &Deadline) -> Option<String> {
    let mut len = [0u8; 4];
    if !pipe.read_all(&mut len, end) {
        return None;
    }
    let n = u32::from_le_bytes(len) as usize;
    if n == 0 || n > MAX_MESSAGE {
        return None;
    }
    let mut msg = vec![0u8; n];
    pipe.read_all(&mut msg, end).then(|| String::from_utf8_lossy(&msg).into_owned())
}

/// The number after `key` searched from `from`, None when it is missing or not a number
/// (`"battery":null`, which is what the core sends while the headphones report nothing).
fn number_after(s: &str, from: usize, key: &str) -> Option<i32> {
    let bytes = s.as_bytes();
    let at = s.get(from..)?.find(key)? + from + key.len();
    let mut end = at;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    (end > at).then(|| s[at..end].parse().ok()).flatten()
}

/// The string after `key` searched from `from`, with the JSON escapes decoded. Device names are
/// UTF-8 and reach us as-is.
fn string_after(s: &str, from: usize, key: &str) -> String {
    let Some(at) = s.get(from..).and_then(|t| t.find(key)).map(|i| i + from + key.len()) else {
        return String::new();
    };
    let Some(rest) = s[at..].strip_prefix('"') else {
        return String::new();
    };
    let mut out = String::new();
    let mut it = rest.chars();
    while let Some(c) = it.next() {
        match c {
            '"' => break,
            '\\' => match it.next() {
                Some('n' | 'r' | 't') => out.push(' '),
                Some('u') => {
                    let hex: String = it.by_ref().take(4).collect();
                    if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                        out.push(ch);
                    }
                }
                Some(e) => out.push(e),
                None => break,
            },
            c => out.push(c),
        }
    }
    out
}

fn snapshot(text: &str) -> Option<DeviceStatus> {
    // The level of the connected headphones sits in "stream"; settings.battery_low_percent is a
    // different key, and "battery_refused" means they did not report one.
    let stream = text.find("\"stream\":{")?;
    let percent = number_after(text, stream, "\"battery\":")?;
    if !(0..=100).contains(&percent) {
        return None;
    }
    // "MR260 | aptX Adaptive LL": the profile names the device and the running codec, so the name
    // before the separator stays the same while the codec changes.
    let profile = string_after(text, stream, "\"profile\":");
    let device = profile.rsplit_once(" | ").map_or(profile.as_str(), |(name, _)| name);
    let device = if device.is_empty() { "Bluetooth headset" } else { device };
    Some(DeviceStatus {
        key: format!("bluecaster:{device}"),
        name: device.into(),
        // The headphones are not in Windows' Bluetooth stack: this level comes from BlueCaster.
        via: "Bluetooth".into(),
        kind: DeviceKind::Headset,
        percent,
        grace_sec: GRACE_SEC,
        ..Default::default()
    })
}

pub fn poll(ctx: &mut PollContext) {
    for name in pipe_names() {
        let Some(pipe) = Pipe::open(&name) else { continue };
        let mut state = None;
        if pipe.write_all(&framed(&hello())) {
            let end = Deadline::in_ms(WAIT_MS);
            for _ in 0..MESSAGES {
                let Some(msg) = read_message(&pipe, &end) else { break };
                if msg.contains("\"type\":\"snapshot\"") {
                    state = Some(msg);
                    break;
                }
            }
        }
        drop(pipe);
        if let Some(status) = state.as_deref().and_then(snapshot) {
            ctx.push(status);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SNAPSHOT: &str = concat!(
        r#"{"type":"snapshot","rev":64,"state":{"settings":{"battery_low_percent":20},"stream":{"state":"streaming","#,
        r#""profile":"MR260 | aptX Adaptive LL","battery":66,"battery_refused":false,"codec":"aptX Adaptive"}}}"#
    );

    #[test]
    fn a_streaming_snapshot_is_a_headset() {
        let s = snapshot(SNAPSHOT).unwrap();
        assert_eq!(s.key, "bluecaster:MR260");
        assert_eq!(s.name, "MR260");
        assert_eq!(s.percent, 66);
        assert_eq!(s.via, "Bluetooth");
        assert_eq!(s.kind, DeviceKind::Headset);
        assert_eq!(s.grace_sec, GRACE_SEC);
    }

    #[test]
    fn the_settings_key_is_not_the_level() {
        // Only settings.battery_low_percent: no headphones connected, nothing to report.
        assert!(snapshot(r#"{"state":{"settings":{"battery_low_percent":20}}}"#).is_none());
        // battery refused / null while the headphones report nothing.
        for battery in ["null", "true", "101"] {
            let t = format!(r#"{{"state":{{"stream":{{"profile":"X","battery":{battery}}}}}}}"#);
            assert!(snapshot(&t).is_none(), "{t}");
        }
    }

    #[test]
    fn a_profile_without_a_codec_is_the_name() {
        let t = r#"{"stream":{"profile":"WH-1000XM5","battery":0}}"#;
        assert_eq!(snapshot(t).unwrap().name, "WH-1000XM5");
        let t = r#"{"stream":{"profile":"","battery":42}}"#;
        assert_eq!(snapshot(t).unwrap().name, "Bluetooth headset");
    }

    #[test]
    fn string_escapes() {
        assert_eq!(string_after(r#"{"profile":"A \"B\" \u00e9"}"#, 0, "\"profile\":"), "A \"B\" é");
        assert_eq!(string_after(r#"{"profile":7}"#, 0, "\"profile\":"), "");
        assert_eq!(string_after(r#"{"a":1}"#, 0, "\"profile\":"), "");
    }

    #[test]
    fn the_handshake_names_the_client_and_its_version() {
        let h = hello();
        assert!(h.starts_with(r#"{"type":"hello","protocol":1,"client":"batteryhub/"#), "{h}");
        assert!(h.contains(crate::install::VERSION));
        assert!(h.ends_with("\"}"));
    }

    #[test]
    fn the_old_pipe_name_is_the_same_core() {
        assert_eq!(new_name("a2dpwb-S-1-5-21-42").as_deref(), Some("bluecaster-S-1-5-21-42"));
        assert_eq!(new_name("bluecaster-S-1-5-21-42"), None);
    }

    #[test]
    fn messages_are_length_prefixed() {
        let f = framed("{\"a\":1}");
        assert_eq!(&f[..4], &[7, 0, 0, 0]);
        assert_eq!(&f[4..], b"{\"a\":1}");
    }
}
