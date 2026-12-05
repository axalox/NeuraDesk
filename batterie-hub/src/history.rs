//! Battery levels of the last 7 days, per device: the hover card's chart (last 24 hours), the
//! dashboard and the statistics.
//!
//! Only real readings are stored. A reading is stored when the level or the charging state
//! changes, and otherwise at most every 10 minutes; the latest reading in between is kept in
//! memory and written when it ends a stretch of readings. A stretch ("segment") ends when a
//! device was not read for longer than the gap limit: the app was closed, the PC was off or the
//! device was disconnected. The first point after such a gap carries the START flag, so charts
//! and statistics never bridge time that was not measured.
//!
//! Stored in `%LOCALAPPDATA%\BatteryHub\<edition>\History.bin`, written to a temporary file next
//! to it and then moved over it, so a crash never leaves half a file. Format: `BHH2`, then per
//! device `key length (u8) | key (UTF-8) | point count (u32 LE) | points (time u32 LE unix
//! seconds, level u8, flags u8)`. The 24-hour history of v1.5 (REG_BINARY `History` in the
//! settings key) is converted on the first start.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// How long points are kept.
pub const KEEP_SECS: u64 = 7 * 24 * 3600;
/// An unchanged level is stored again after this long.
pub const STEP_SECS: u64 = 600;
/// The device was charging (on power) at this reading.
pub const CHARGING: u8 = 1;
/// First reading after a gap: not connected to the point before it.
pub const START: u8 = 2;
/// The device reported a full battery.
pub const FULL: u8 = 4;
const MAGIC: &[u8; 4] = b"BHH2";
const OLD_VALUE: &str = "History";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub t: u64,
    pub level: u8,
    pub flags: u8,
}

impl Point {
    pub fn charging(&self) -> bool {
        self.flags & CHARGING != 0
    }
    pub fn starts(&self) -> bool {
        self.flags & START != 0
    }
    pub fn full(&self) -> bool {
        self.flags & FULL != 0
    }
}

#[derive(Default, Debug, PartialEq, Clone)]
struct Series {
    pts: Vec<Point>,
    /// Latest reading that was not stored (same level and state as the last stored point).
    pending: Option<Point>,
}

#[derive(Default, Debug, PartialEq, Clone)]
pub struct History {
    devices: HashMap<String, Series>,
    dirty: bool,
    generation: u64,
    // A read failed at startup. Until recovery, devices holds just the new samples,
    // with the normal sampling interval and seven-day retention.
    awaiting_load: bool,
}

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Longest time between two readings that still counts as continuous monitoring, for a refresh
/// interval of `minutes`.
pub fn gap_limit(minutes: u32) -> u64 {
    (2 * minutes as u64 * 60).max(15 * 60) + 60
}

impl History {
    /// Adds a reading; returns true when a point was stored. `gap` comes from `gap_limit`.
    pub fn record(&mut self, key: &str, now: u64, level: i32, charging: bool, full: bool, gap: u64) -> bool {
        if !(0..=100).contains(&level) {
            return false;
        }
        let flags = if charging { CHARGING } else { 0 } | if full { FULL } else { 0 };
        let obs = Point { t: now, level: level as u8, flags };
        let s = self.devices.entry(key.to_string()).or_default();
        let Some(&last) = s.pts.last() else {
            s.pts.push(Point { flags: flags | START, ..obs });
            self.mark_dirty();
            return true;
        };
        let seen = s.pending.map(|p| p.t).unwrap_or(last.t);
        if now < seen {
            // The clock moved back. Replace the overlapping tail with a new stretch.
            s.pending = None;
            s.pts.truncate(s.pts.partition_point(|p| p.t < now));
            s.pts.push(Point { flags: flags | START, ..obs });
            self.mark_dirty();
            return true;
        }
        if now - seen > gap {
            // Not read for a while: the stretch ended at the last reading, a new one starts.
            if let Some(p) = s.pending.take() {
                s.pts.push(p);
            }
            s.pts.push(Point { flags: flags | START, ..obs });
            self.mark_dirty();
            return true;
        }
        let state = |p: &Point| p.flags & (CHARGING | FULL);
        if last.level != obs.level || state(&last) != state(&obs) || now - last.t >= STEP_SECS {
            s.pending = None;
            s.pts.push(obs);
            self.mark_dirty();
            true
        } else {
            s.pending = Some(obs);
            false
        }
    }

    /// Stores the readings kept in memory (before saving or exiting).
    pub fn flush(&mut self) {
        let mut changed = false;
        for s in self.devices.values_mut() {
            if let Some(p) = s.pending.take() {
                s.pts.push(p);
                changed = true;
            }
        }
        if changed {
            self.mark_dirty();
        }
    }

    /// Drops points older than 7 days and devices left without points. The newest point before
    /// the cut stays while the stretch goes on, so the level at the start of the 7 days is known.
    /// True if anything went.
    pub fn prune(&mut self, now: u64) -> bool {
        let from = now.saturating_sub(KEEP_SECS);
        let mut changed = false;
        for s in self.devices.values_mut() {
            let n = s.pts.len();
            s.pts.retain(|p| p.t <= now + 300);
            let first = s.pts.iter().position(|p| p.t >= from).unwrap_or(s.pts.len());
            let keep_from = if first < s.pts.len() && first > 0 && !s.pts[first].starts() { first - 1 } else { first };
            s.pts.drain(..keep_from);
            if s.pts.is_empty() && s.pending.is_some_and(|p| p.t < from) {
                s.pending = None;
            }
            changed |= s.pts.len() != n;
        }
        let before = self.devices.len();
        self.devices.retain(|_, s| !s.pts.is_empty() || s.pending.is_some());
        changed |= before != self.devices.len();
        if changed {
            self.mark_dirty();
        }
        changed
    }

    /// Stored points of one device, oldest first.
    pub fn points(&self, key: &str) -> &[Point] {
        self.devices.get(key).map(|s| s.pts.as_slice()).unwrap_or(&[])
    }

    /// Stored points plus the latest reading kept in memory.
    pub fn series(&self, key: &str) -> Vec<Point> {
        let Some(s) = self.devices.get(key) else { return Vec::new() };
        let mut v = s.pts.clone();
        v.extend(s.pending);
        v
    }

    /// Combines the readings of two connections of one physical device under `to` (#644).
    /// Points are sorted by time (the kept key wins an exact tie) and START flags are rebuilt
    /// with `gap`, so the shared statistics never bridge time that was not measured.
    pub fn merge_series(&mut self, from: &str, to: &str, gap: u64) -> bool {
        if from == to {
            return false;
        }
        self.flush();
        let mut moved = false;
        for suffix in ["", "#L", "#R"] {
            let src = format!("{from}{suffix}");
            let dst = format!("{to}{suffix}");
            let Some(other) = self.devices.remove(&src) else { continue };
            moved = true;
            let keep = self.devices.entry(dst).or_default();
            let mut pts: Vec<Point> = keep.pts.drain(..).rev().chain(other.pts.into_iter().rev()).collect();
            pts.sort_by_key(|p| p.t);
            pts.dedup_by_key(|p| p.t);
            let mut prev: Option<u64> = None;
            for p in &mut pts {
                p.flags &= !START;
                if prev.is_none_or(|t| p.t.saturating_sub(t) > gap) {
                    p.flags |= START;
                }
                prev = Some(p.t);
            }
            keep.pts = pts;
            if let Some(p) = other.pending
                && keep.pending.is_none_or(|q| p.t >= q.t)
            {
                keep.pending = Some(p);
            }
        }
        if moved {
            self.mark_dirty();
        }
        moved
    }

    /// Puts a copy of the readings of `key` (and its earbuds) by, before a join mixes them (#818).
    /// The copies are named under the device, so they age out and are deleted with it.
    pub fn keep_before_join(&mut self, key: &str) {
        self.flush();
        for suffix in ["", "#L", "#R"] {
            if let Some(s) = self.devices.get(&format!("{key}{suffix}")).cloned() {
                self.devices.insert(format!("{key}{suffix}#before"), s);
                self.mark_dirty();
            }
        }
    }

    /// Separating: what was read since the join goes, what keep_before_join put by comes back.
    pub fn back_to_before_join(&mut self, key: &str) {
        self.flush();
        for suffix in ["", "#L", "#R"] {
            let name = format!("{key}{suffix}");
            let kept = self.devices.remove(&format!("{name}#before"));
            let had = self.devices.remove(&name).is_some();
            if had || kept.is_some() {
                self.mark_dirty();
            }
            if let Some(s) = kept {
                self.devices.insert(name, s);
            }
        }
    }

    /// Latest reading of a device (stored or not).
    pub fn latest(&self, key: &str) -> Option<Point> {
        let s = self.devices.get(key)?;
        s.pending.or(s.pts.last().copied())
    }

    /// Deletes every reading of a device (and of its parts, e.g. "key#L" / "key#R" for earbuds).
    /// True if anything was there.
    pub fn remove(&mut self, key: &str) -> bool {
        let part = format!("{key}#");
        let before = self.devices.len();
        self.devices.retain(|k, _| k != key && !k.starts_with(&part));
        let changed = before != self.devices.len();
        if changed {
            self.mark_dirty();
        }
        changed
    }

    /// Also erases each joined connection's backups, so separating cannot restore erased readings.
    pub fn remove_connections(&mut self, keys: &[String]) -> bool {
        let mut changed = false;
        for key in keys {
            changed |= self.remove(key);
        }
        changed
    }

    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.devices.keys()
    }

    /// Changes not saved yet.
    pub fn is_dirty(&self) -> bool {
        self.dirty || self.awaiting_load
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut keys: Vec<&String> = self.devices.keys().collect();
        keys.sort();
        let mut out = MAGIC.to_vec();
        for k in keys {
            let kb = k.as_bytes();
            let pts = &self.devices[k].pts;
            if kb.len() > 255 || pts.is_empty() {
                continue;
            }
            out.push(kb.len() as u8);
            out.extend_from_slice(kb);
            out.extend_from_slice(&(pts.len() as u32).to_le_bytes());
            for p in pts {
                out.extend_from_slice(&(p.t.min(u32::MAX as u64) as u32).to_le_bytes());
                out.push(p.level);
                out.push(p.flags);
            }
        }
        out
    }

    /// Reads the format written by `encode`; stops at the first damaged entry.
    pub fn decode(b: &[u8]) -> Self {
        let mut h = History::default();
        let Some(b) = b.strip_prefix(MAGIC.as_slice()) else { return h };
        let mut i = 0;
        while i < b.len() {
            let kl = b[i] as usize;
            let Some(key) = b.get(i + 1..i + 1 + kl).and_then(|k| std::str::from_utf8(k).ok()) else { break };
            i += 1 + kl;
            let Some(n) = b.get(i..i + 4).map(|n| u32::from_le_bytes([n[0], n[1], n[2], n[3]]) as usize) else { break };
            i += 4;
            let Some(raw) = n.checked_mul(6).and_then(|len| b.get(i..i + len)) else { break };
            i += n * 6;
            let mut pts: Vec<Point> = raw
                .as_chunks::<6>()
                .0
                .iter()
                .map(|c| Point { t: u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as u64, level: c[4].min(100), flags: c[5] & (CHARGING | START | FULL) })
                .collect();
            // Out-of-order points (a clock set back) would break the charts: keep time order.
            pts.dedup_by(|b, a| b.t < a.t);
            if !pts.is_empty() {
                pts[0].flags |= START;
                h.devices.insert(key.to_string(), Series { pts, pending: None });
            }
        }
        h
    }

    /// The 24-hour REG_BINARY format of v1.5: `key length | key | count (u16) | (time u32, level u8)`.
    pub fn decode_v1(b: &[u8]) -> Self {
        let mut h = History::default();
        let mut i = 0;
        while i < b.len() {
            let kl = b[i] as usize;
            let Some(key) = b.get(i + 1..i + 1 + kl).and_then(|k| std::str::from_utf8(k).ok()) else { break };
            i += 1 + kl;
            let Some(n) = b.get(i..i + 2).map(|n| u16::from_le_bytes([n[0], n[1]]) as usize) else { break };
            i += 2;
            let Some(raw) = b.get(i..i + n * 5) else { break };
            i += n * 5;
            let mut pts: Vec<Point> = Vec::with_capacity(n);
            for c in raw.as_chunks::<5>().0 {
                let t = u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as u64;
                // v1.5 stored a point at least every 10 minutes while it read the device: a longer
                // pause means it was not read in between.
                let gap = pts.last().is_none_or(|p: &Point| t < p.t || t - p.t > gap_limit(1));
                pts.push(Point { t, level: c[4].min(100), flags: if gap { START } else { 0 } });
            }
            if !pts.is_empty() {
                h.devices.insert(key.to_string(), Series { pts, pending: None });
            }
        }
        h
    }

    /// `%LOCALAPPDATA%\BatteryHub\<edition short name>\History.bin`
    pub fn path(edition: &str) -> PathBuf {
        crate::util::data_dir(edition).join("History.bin")
    }

    /// Loads the history; on the first start after v1.5, converts the old registry value.
    pub fn load(edition: &str, settings_key: &str) -> Self {
        Self::load_from(&Self::path(edition), settings_key)
    }

    fn load_from(path: &Path, settings_key: &str) -> Self {
        match std::fs::read(path) {
            Ok(bytes) => return Self::decode(&bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                crate::util::debug_log(|| format!("cannot load battery history, will retry: {error}"));
                return Self { awaiting_load: true, ..Self::default() };
            }
        }
        match crate::util::reg_get_binary(settings_key, OLD_VALUE) {
            Some(b) => {
                let mut h = Self::decode_v1(&b);
                h.mark_dirty();
                if h.save_to(path).is_ok() {
                    crate::util::reg_delete_value(settings_key, OLD_VALUE);
                }
                h
            }
            None => Self::default(),
        }
    }

    /// Writes the history now (used at exit); clears the dirty flag on success.
    pub fn save_to(&mut self, path: &Path) -> std::io::Result<()> {
        self.recover(path)?;
        write_atomic(path, &self.encode())?;
        self.dirty = false;
        Ok(())
    }

    /// Retry a failed startup read before saving or changing a device's persisted history.
    /// The readings collected since startup form a new stretch on the recovered timeline.
    pub fn recover(&mut self, path: &Path) -> std::io::Result<()> {
        if !self.awaiting_load {
            return Ok(());
        }
        let mut loaded = match std::fs::read(path) {
            Ok(bytes) => Self::decode(&bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e),
        };
        for (key, mut live) in self.devices.drain() {
            let Some(first) = live.pts.first_mut().or(live.pending.as_mut()) else { continue };
            first.flags |= START;
            let saved = loaded.devices.entry(key).or_default();
            if saved.pts.last().is_some_and(|p| p.t > first.t) {
                saved.pts.truncate(saved.pts.partition_point(|p| p.t < first.t));
            }
            saved.pts.append(&mut live.pts);
            saved.pending = live.pending;
            loaded.mark_dirty();
        }
        loaded.prune(now_secs());
        *self = loaded;
        Ok(())
    }

    /// Marks the history as changed so a save of an earlier snapshot cannot clear it.
    pub fn mark_dirty(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.dirty = true;
    }
}

/// Serializes background and immediate saves for one history file.
#[derive(Default)]
pub struct HistoryWriter {
    pending: Option<PendingSave>,
    retry_load_after: Option<std::time::Instant>,
}

struct PendingSave {
    generation: u64,
    ready: std::sync::mpsc::Receiver<()>,
    thread: std::thread::JoinHandle<std::io::Result<()>>,
}

impl HistoryWriter {
    pub fn start(&mut self, history: &mut History, path: PathBuf, notify: impl FnOnce() + Send + 'static) -> bool {
        if history.awaiting_load {
            let now = std::time::Instant::now();
            if self.retry_load_after.is_some_and(|next| now < next) {
                return false;
            }
            if history.recover(&path).is_err() {
                self.retry_load_after = Some(now + std::time::Duration::from_secs(10));
                return false;
            }
        }
        self.retry_load_after = None;
        self.start_write(history, move |data| write_atomic(&path, &data), notify)
    }

    fn start_write(
        &mut self,
        history: &History,
        write: impl FnOnce(Vec<u8>) -> std::io::Result<()> + Send + 'static,
        notify: impl FnOnce() + Send + 'static,
    ) -> bool {
        if self.pending.is_some() || !history.is_dirty() {
            return false;
        }
        let snapshot = history.clone();
        let (sender, ready) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let result = write(snapshot.encode());
            let _ = sender.send(());
            notify();
            result
        });
        self.pending = Some(PendingSave { generation: history.generation, ready, thread });
        true
    }

    /// A signal is only a wake-up. Ignore it until the worker has supplied a completion.
    pub fn finish_ready(&mut self, history: &mut History) -> Option<std::io::Result<()>> {
        if let Err(std::sync::mpsc::TryRecvError::Empty) = self.pending.as_ref()?.ready.try_recv() {
            return None;
        }
        self.finish(history)
    }

    fn finish(&mut self, history: &mut History) -> Option<std::io::Result<()>> {
        let pending = self.pending.take()?;
        let result = pending.thread.join().unwrap_or_else(|_| Err(std::io::Error::other("history writer panicked")));
        if result.is_ok() && history.generation == pending.generation {
            history.dirty = false;
        }
        Some(result)
    }

    /// Waits for the older snapshot, then writes the latest generation if it is still dirty.
    pub fn save_now(&mut self, history: &mut History, path: &Path) -> std::io::Result<()> {
        history.recover(path)?;
        history.flush();
        let _ = self.finish(history);
        if history.is_dirty() {
            history.save_to(path)?;
        }
        Ok(())
    }
}

/// Writes `data` to a temporary file in the same folder, flushes it, then moves it over `path`
/// (MoveFileEx with REPLACE_EXISTING | WRITE_THROUGH). On any error the old file is untouched and
/// the temporary file is removed.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let dir = path.parent().ok_or_else(|| std::io::Error::other("no folder"))?;
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{}.{}.tmp", path.file_name().and_then(|n| n.to_str()).unwrap_or("file"), std::process::id()));
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        crate::util::replace_file(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// The stretches of readings in [from, to], oldest first. A stretch that began before `from`
/// starts at `from` with the level it had then (the last reading before it), so a chart starts at
/// the left edge without inventing a value: between two readings the level is the earlier one.
pub fn segments(pts: &[Point], from: u64, to: u64) -> Vec<Vec<Point>> {
    let mut out: Vec<Vec<Point>> = Vec::new();
    let mut before: Option<Point> = None;
    for &p in pts {
        if p.t > to {
            break;
        }
        if p.t < from {
            before = Some(p);
            continue;
        }
        if p.starts() || out.is_empty() {
            let mut seg = Vec::new();
            if let (false, Some(b)) = (p.starts(), before.take()) {
                seg.push(Point { t: from, flags: b.flags | START, ..b });
            }
            seg.push(p);
            out.push(seg);
        } else if let Some(seg) = out.last_mut() {
            seg.push(p);
        }
        before = None;
    }
    out
}

/// A level held this long stays flat in a curve; shorter plateaus are crossed on a slope.
const FLAT_SECS: u64 = 3600;

/// The line a chart draws for one stretch of `segments`: a smooth curve, not steps. It goes through
/// the changes (of level or charging), with the 1-2-1 average of the sensor charts. Both ends of
/// a long plateau and the first and last reading keep their measured level.
pub fn curve(seg: &[Point]) -> Vec<(Point, f64)> {
    let mut runs = seg.chunk_by(|a, b| a.level == b.level && a.charging() == b.charging()).peekable();
    let mut knots = Vec::new();
    while let Some(run) = runs.next() {
        let first = run[0];
        let last = run[run.len() - 1];
        let flat = last.t.saturating_sub(first.t) >= FLAT_SECS;
        knots.push((first, flat));
        if run.len() > 1 && (flat || runs.peek().is_none()) {
            knots.push((last, flat));
        }
    }
    let at = |i: usize| f64::from(knots[i].0.level);
    knots
        .iter()
        .enumerate()
        .map(|(i, &(p, flat))| {
            let y = if flat || i == 0 || i + 1 == knots.len() { at(i) } else { (at(i - 1) + 2.0 * at(i) + at(i + 1)) / 4.0 };
            (p, y)
        })
        .collect()
}

/// The height of a `curve` at time `t`; None outside it.
pub fn curve_at(line: &[(Point, f64)], t: u64) -> Option<f64> {
    let i = line.iter().rposition(|(p, _)| p.t <= t)?;
    let (a, ya) = line[i];
    match line.get(i + 1) {
        Some((b, yb)) => Some(ya + (yb - ya) * (t - a.t) as f64 / (b.t - a.t).max(1) as f64),
        None => (t == a.t).then_some(ya),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_slopes_between_changes_and_keeps_long_plateaus_flat() {
        let p = |t, level| Point { t, level, flags: 0 };
        // A staircase of short plateaus: only the changes stay, so it is one slope.
        let line = curve(&[p(0, 80), p(600, 80), p(1200, 75), p(1800, 75), p(2400, 70), p(3000, 70)]);
        assert_eq!(line.iter().map(|(p, y)| (p.t, *y)).collect::<Vec<_>>(), [(0, 80.0), (1200, 75.0), (2400, 71.25), (3000, 70.0)]);
        assert_eq!(curve_at(&line, 600), Some(77.5));
        assert_eq!(curve_at(&line, 3000), Some(70.0));
        assert_eq!(curve_at(&line, 3001), None);
        // Hours at one level: both ends of the plateau stay.
        let line = curve(&[p(0, 80), p(20_000, 80), p(20_600, 60)]);
        assert_eq!(line.iter().map(|(p, _)| p.t).collect::<Vec<_>>(), [0, 20_000, 20_600]);
        assert!(curve(&[]).is_empty());
        assert_eq!(curve(&[p(5, 40)]), [(p(5, 40), 40.0)]);
    }

    #[test]
    fn smoothing_preserves_the_measured_level_through_a_long_plateau() {
        let p = |t, level| Point { t, level, flags: 0 };
        for duration in [FLAT_SECS, 2 * FLAT_SECS] {
            let end = 600 + duration;
            let mut pts = vec![p(0, 90)];
            pts.extend((600..=end).step_by(600).map(|t| p(t, 80)));
            pts.push(p(end + 600, 60));
            let line = curve(&pts);
            for t in [600, 600 + duration / 2, end] {
                assert_eq!(curve_at(&line, t), Some(80.0));
            }
        }
    }

    const GAP: u64 = 16 * 60;

    #[test]
    fn keeps_changes_and_every_ten_minutes() {
        let mut h = History::default();
        assert!(h.record("m", 1000, 80, false, false, GAP));
        assert!(!h.record("m", 1060, 80, false, false, GAP)); // same level, 1 min later
        assert!(h.record("m", 1120, 79, false, false, GAP)); // changed
        assert!(h.record("m", 1120 + 600, 79, false, false, GAP)); // unchanged but 10 min later
        assert!(!h.record("m", 2000, -1, false, false, GAP)); // unknown level is not stored
        assert!(h.record("m", 2100, 79, true, false, GAP)); // plugged in: state change is stored
        assert_eq!(h.points("m").len(), 4);
        assert!(h.points("m")[0].starts());
        assert!(h.points("m")[3].charging());
    }

    #[test]
    fn clock_rollback_replaces_overlapping_readings() {
        let mut h = History::default();
        assert!(h.record("m", 900, 90, false, false, GAP));
        assert!(h.record("m", 1000, 80, false, false, GAP));
        assert!(!h.record("m", 1010, 80, false, false, GAP));
        assert!(h.record("m", 990, 70, false, false, GAP));
        h.flush();

        let previous = Point { t: 900, level: 90, flags: START };
        let current = Point { t: 990, level: 70, flags: START };
        assert_eq!(segments(h.points("m"), 0, 990), vec![vec![previous], vec![current]]);
        assert_eq!(History::decode(&h.encode()).points("m"), &[previous, current]);
    }

    #[test]
    fn a_gap_ends_the_stretch_at_the_last_reading() {
        let mut h = History::default();
        h.record("m", 0, 90, false, false, GAP);
        assert!(!h.record("m", 300, 90, false, false, GAP)); // kept in memory only
        // Two hours without a reading (PC off): the 300 s reading is stored, then a new stretch.
        assert!(h.record("m", 7500, 70, false, false, GAP));
        let p = h.points("m");
        assert_eq!(p.iter().map(|p| (p.t, p.starts())).collect::<Vec<_>>(), vec![(0, true), (300, false), (7500, true)]);
        // No line across the gap.
        let segs = segments(p, 0, 8000);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].last().unwrap().t, 300);
    }

    #[test]
    fn merging_connections_combines_points_and_rebuilds_gaps() {
        let mut h = History::default();
        h.record("bt", 0, 50, false, false, GAP);
        h.record("bt", 60, 49, false, false, GAP);
        h.record("2g", 30, 48, false, false, GAP);
        h.record("2g", 2000, 47, true, false, GAP); // a long pause ends the first stretch
        h.record("bt#L", 0, 70, false, false, GAP);
        h.record("2g#L", 100, 69, false, false, GAP);
        assert!(h.merge_series("bt", "2g", GAP));
        assert!(!h.merge_series("bt", "2g", GAP)); // nothing left to move
        assert!(!h.merge_series("2g", "2g", GAP));
        assert!(h.points("bt").is_empty() && h.points("bt#L").is_empty());
        let p = h.points("2g");
        assert_eq!(p.iter().map(|p| (p.t, p.level, p.starts())).collect::<Vec<_>>(), vec![
            (0, 50, true),
            (30, 48, false),
            (60, 49, false),
            (2000, 47, true),
        ]);
        assert!(p[3].charging());
        let l = h.points("2g#L");
        assert_eq!(l.iter().map(|p| (p.t, p.starts())).collect::<Vec<_>>(), vec![(0, true), (100, false)]);
    }

    #[test]
    fn simultaneous_readings_keep_the_latest_reading_of_the_kept_connection() {
        let mut h = History::default();
        h.record("from", 100, 10, false, false, GAP);
        h.record("kept", 100, 70, false, false, GAP);
        h.record("kept", 100, 75, false, false, GAP);
        assert!(h.merge_series("from", "kept", GAP));
        assert_eq!(h.points("kept"), &[Point { t: 100, level: 75, flags: START }]);
        assert_eq!(h.latest("kept").unwrap().level, 75);
    }

    #[test]
    fn flush_stores_the_latest_reading() {
        let mut h = History::default();
        h.record("m", 0, 50, false, false, GAP);
        h.record("m", 120, 50, false, false, GAP);
        assert_eq!(h.latest("m").unwrap().t, 120);
        assert_eq!(h.points("m").len(), 1);
        h.flush();
        assert_eq!(h.points("m").len(), 2);
    }

    #[test]
    fn prunes_after_7_days_but_keeps_the_level_at_the_cut() {
        let mut h = History::default();
        h.record("a", 10, 50, false, false, u64::MAX);
        h.record("a", 10 + KEEP_SECS, 40, false, false, u64::MAX);
        h.record("b", 20, 90, false, false, GAP);
        assert!(h.prune(10 + KEEP_SECS + 15));
        // a@10 continues into the kept point, so it stays as the level at the window's start.
        assert_eq!(h.points("a").len(), 2);
        assert!(h.points("b").is_empty());
        // Once a newer point is past the cut too, it goes.
        h.record("a", 20 + KEEP_SECS + 700, 39, false, false, u64::MAX);
        h.prune(20 + 2 * KEEP_SECS);
        assert_eq!(h.points("a").len(), 2);
        assert_eq!(h.points("a")[0].t, 10 + KEEP_SECS);
    }

    #[test]
    fn round_trip_and_damaged_data() {
        let mut h = History::default();
        h.record("logi:unit:ABC", 1_700_000_000, 85, false, false, GAP);
        h.record("logi:unit:ABC", 1_700_000_600, 84, true, false, GAP);
        h.record("steelseries:2269", 1_700_000_100, 99, true, true, GAP);
        let b = h.encode();
        assert_eq!(History::decode(&b).devices, h.devices);
        let cut = History::decode(&b[..b.len() - 3]);
        assert!(cut.points("logi:unit:ABC").len() == 2 && cut.points("steelseries:2269").is_empty());
        assert_eq!(History::decode(&[]), History::default());
        assert_eq!(History::decode(b"BHH2\x05ab"), History::default());
        // A huge count does not allocate or panic.
        assert_eq!(History::decode(b"BHH2\x01a\xFF\xFF\xFF\xFF"), History::default());
    }

    #[test]
    fn converts_the_v1_5_registry_format() {
        let mut b = Vec::new();
        b.push(1);
        b.push(b'm');
        b.extend_from_slice(&3u16.to_le_bytes());
        for (t, l) in [(1000u32, 80u8), (1600, 79), (9000, 60)] {
            b.extend_from_slice(&t.to_le_bytes());
            b.push(l);
        }
        let h = History::decode_v1(&b);
        let p = h.points("m");
        assert_eq!(p.len(), 3);
        assert!(p[0].starts() && !p[1].starts() && p[2].starts()); // 2 h pause = not measured
    }

    #[test]
    fn segments_start_at_the_window_edge_with_the_held_level() {
        let pts = [Point { t: 0, level: 90, flags: START }, Point { t: 500, level: 80, flags: 0 }, Point { t: 1500, level: 70, flags: 0 }];
        let s = segments(&pts, 1000, 2000);
        assert_eq!(s.len(), 1);
        assert_eq!((s[0][0].t, s[0][0].level), (1000, 80));
        // A stretch that ended before the window is not drawn.
        let pts = [Point { t: 0, level: 90, flags: START }, Point { t: 3000, level: 50, flags: START }];
        let s = segments(&pts, 1000, 4000);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0][0].t, 3000);
    }

    #[test]
    fn atomic_write_replaces_and_keeps_old_file_on_error() {
        let dir = std::env::temp_dir().join(format!("bh-hist-test-{}", std::process::id()));
        let path = dir.join("History.bin");
        write_atomic(&path, b"one").unwrap();
        write_atomic(&path, b"two").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        // No temporary file left behind.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_locked_history_is_reloaded_before_saving_new_readings() {
        use std::fs::OpenOptions;
        use std::os::windows::fs::OpenOptionsExt;

        let directory = std::env::temp_dir().join(format!("bh-history-locked-{}", std::process::id()));
        let t = now_secs() - 300;
        for background in [false, true] {
            let path = directory.join(format!("{background}.bin"));
            let mut original = History::default();
            for key in ["mouse", "headset"] {
                original.record(key, t, 80, false, false, GAP);
            }
            original.record("older-clock", t + 200, 80, false, false, GAP);
            original.save_to(&path).unwrap();
            let lock = OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
            let mut history = History::load_from(&path, "Software\\BatteryHubTestUnused");
            let mut writer = HistoryWriter::default();
            history.record("mouse", t + 60, 79, false, false, GAP);
            history.record("keyboard", t + 60, 55, false, false, GAP);
            history.record("older-clock", t + 120, 70, false, false, GAP);
            assert!(!writer.start(&mut history, path.clone(), || {}));
            assert!(writer.save_now(&mut history, &path).is_err());
            drop(lock);

            if background {
                writer.retry_load_after = None; // next eligible background retry
                assert!(writer.start(&mut history, path.clone(), || {}));
                writer.finish(&mut history).unwrap().unwrap();
            } else {
                writer.save_now(&mut history, &path).unwrap();
            }
            let saved = History::decode(&std::fs::read(path).unwrap());
            assert_eq!(saved.points("mouse").iter().map(|p| p.level).collect::<Vec<_>>(), [80, 79]);
            assert_eq!(saved.latest("headset").unwrap().level, 80);
            assert_eq!(saved.latest("keyboard").unwrap().level, 55);
            assert_eq!(saved.points("older-clock"), &[Point { t: t + 120, level: 70, flags: START }]);
        }
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn immediate_save_waits_for_the_old_snapshot_before_reset_and_exit() {
        let dir = std::env::temp_dir().join(format!("bh-hist-order-{}", std::process::id()));
        let path = dir.join("History.bin");
        let mut history = History::default();
        history.record("reset", 100, 80, false, false, GAP);
        history.record("kept", 100, 60, false, false, GAP);
        let mut writer = HistoryWriter::default();
        let (release, blocked) = std::sync::mpsc::channel();
        let old_path = path.clone();
        assert!(writer.start_write(
            &history,
            move |data| {
                blocked.recv().unwrap();
                write_atomic(&old_path, &data)
            },
            || {},
        ));
        assert!(history.is_dirty());
        assert!(writer.finish_ready(&mut history).is_none());
        assert!(history.remove("reset"));
        assert!(!history.record("kept", 150, 60, false, false, GAP)); // pending at exit
        assert!(!writer.start(&mut history, path.clone(), || {}));
        let unblock = std::thread::spawn(move || release.send(()).unwrap());
        writer.save_now(&mut history, &path).unwrap();
        unblock.join().unwrap();
        assert!(!history.is_dirty());
        let reloaded = History::decode(&std::fs::read(&path).unwrap());
        assert!(reloaded.points("reset").is_empty());
        assert_eq!(reloaded.latest("kept").unwrap().t, 150);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_background_result_clears_only_the_saved_generation() {
        let mut history = History::default();
        let mut writer = HistoryWriter::default();
        history.record("mouse", 100, 80, false, false, GAP);
        assert!(writer.start_write(&history, |_| Ok(()), || {}));
        history.record("mouse", 200, 79, false, false, GAP);
        writer.finish(&mut history).unwrap().unwrap();
        assert!(history.is_dirty());

        assert!(writer.start_write(&history, |_| Err(std::io::Error::other("disk error")), || {}));
        assert!(writer.finish(&mut history).unwrap().is_err());
        assert!(history.is_dirty());
        assert!(writer.start_write(&history, |_| Ok(()), || {}));
        writer.finish(&mut history).unwrap().unwrap();
        assert!(!history.is_dirty());
    }

    #[test]
    fn clock_rollback_is_saved_after_an_older_background_snapshot() {
        let dir = std::env::temp_dir().join(format!("bh-hist-rollback-{}", std::process::id()));
        let path = dir.join("History.bin");
        let mut history = History::default();
        let mut writer = HistoryWriter::default();
        history.record("mouse", 100, 80, false, false, GAP);
        let (release, blocked) = std::sync::mpsc::channel();
        let old_path = path.clone();
        assert!(writer.start_write(&history, move |data| {
            blocked.recv().unwrap();
            write_atomic(&old_path, &data)
        }, || {}));

        assert!(history.record("mouse", 90, 75, false, false, GAP));
        release.send(()).unwrap();
        writer.save_now(&mut history, &path).unwrap();

        let reloaded = History::decode(&std::fs::read(&path).unwrap());
        assert_eq!(reloaded.points("mouse"), &[Point { t: 90, level: 75, flags: START }]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn separating_brings_back_the_readings_from_before_the_join() {
        let mut h = History::default();
        h.record("bt", 1000, 80, false, false, 900);
        h.record("usb", 1100, 40, false, false, 900);
        for k in ["usb", "bt"] {
            h.keep_before_join(k);
        }
        h.merge_series("bt", "usb", 900);
        h.record("usb", 1200, 39, false, false, 900);
        for k in ["bt", "usb"] {
            h.back_to_before_join(k);
        }
        let levels = |k: &str| h.series(k).iter().map(|p| p.level).collect::<Vec<_>>();
        assert_eq!((levels("bt"), levels("usb")), (vec![80], vec![40]));
        assert_eq!(h.keys().count(), 2);
    }

    #[test]
    fn remove_deletes_the_device_and_its_buds() {
        let mut h = History::default();
        for k in ["pods", "pods#L", "pods#R", "podsX", "mouse"] {
            h.record(k, 1000, 50, false, false, 900);
        }
        assert!(h.remove("pods"));
        let mut left: Vec<&String> = h.keys().collect();
        left.sort();
        assert_eq!(left, ["mouse", "podsX"]);
        assert!(!h.remove("pods"));
    }
}
