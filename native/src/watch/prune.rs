//! watch/prune: `watch prune --days N` (plugin/helper/lib/watch/prune.pm, whose header has the rules):
//! the logs of old sessions, deleted a whole session at a time. No hook calls it.
//!
//! A session's set is its three logs and its folder, by a session id that is a UUID. It goes when every
//! file of it was last written before the cut. It stays whole when anything in it is newer, is a link or
//! no plain file, cannot be looked at, lies in `<sid>/pending/`, or is a lock that is held or in use.

use super::io;
use crate::corelib::lock_view::{self, State};
use crate::corelib::util;
use crate::lock::{self, Os};
use crate::plat::fs;
use std::collections::BTreeMap;
use std::fs::{File, Metadata};
use std::time::UNIX_EPOCH;

/// What a run deleted: files, their sets' bytes, the sessions gone and those kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pruned {
    pub files: i64,
    pub bytes: i64,
    pub sessions: i64,
    pub kept: i64,
}

/// What one set, or one path of it, holds.
#[derive(Default)]
struct Found {
    newest: i64,
    files: Vec<Vec<u8>>,
    /// Each after what it holds.
    dirs: Vec<Vec<u8>>,
    bytes: i64,
}

impl Found {
    fn add(&mut self, o: Found) {
        self.newest = self.newest.max(o.newest);
        self.files.extend(o.files);
        self.dirs.extend(o.dirs);
        self.bytes += o.bytes;
    }
}

/// The time of the last write in whole seconds; one that is not known is never old.
fn written(m: &Metadata) -> i64 {
    let Ok(t) = m.modified() else { return i64::MAX };
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs_f64().ceil() as i64),
    }
}

/// The names in a folder; None when it cannot be read to its end.
fn names(dir: &[u8]) -> Option<Vec<Vec<u8>>> {
    let l = std::fs::read_dir(fs::path(dir)).ok()?;
    l.map(|e| Some(fs::os_text(&e.ok()?.file_name()))).collect()
}

/// _walk: everything under a path, no link followed; None for a link, a special file and what cannot be
/// looked at.
fn walk(path: &[u8]) -> Option<Found> {
    let m = std::fs::symlink_metadata(fs::path(path)).ok()?;
    if m.is_file() {
        return Some(Found {
            newest: written(&m),
            files: vec![path.to_vec()],
            dirs: Vec::new(),
            bytes: m.len() as i64,
        });
    }
    if !m.is_dir() {
        return None;
    }
    let mut all = Found::default();
    for n in names(path)? {
        all.add(walk(&util::join(&[path, b"/", &n]))?);
    }
    all.dirs.push(path.to_vec());
    Some(all)
}

/// _hold: the lock files open, each with its OS lock; None when one is held, was written since the cut,
/// cannot be locked, or its name leads to another file by then. One that waits for such a lock then finds
/// its name gone, and starts again on a new file.
fn hold(cut: f64, locks: &[&Vec<u8>]) -> Option<Vec<File>> {
    let mut held = Vec::new();
    for l in locks {
        let mut o = std::fs::OpenOptions::new();
        let f = o.read(true).write(true).open(fs::path(l)).ok()?;
        if lock::os_lock(&f, false) != Os::Locked || lock::named(&f, l) != Some(true) {
            return None;
        }
        if written(&f.metadata().ok()?) as f64 >= cut || lock_view::state(l) == State::Held {
            return None;
        }
        held.push(f);
    }
    Some(held)
}

/// A session id that is a UUID, at the start of a name.
fn uuid(name: &[u8]) -> Option<(&[u8], &[u8])> {
    let (id, rest) = name.split_at_checked(36)?;
    let ok = id.iter().enumerate().all(|(i, c)| match i {
        8 | 13 | 18 | 23 => *c == b'-',
        _ => c.is_ascii_hexdigit(),
    });
    ok.then_some((id, rest))
}

/// prune: the sets under `watch` older than `days` before `now`.
pub fn prune(watch: &[u8], days: i64, now: f64) -> Pruned {
    let cut = now - (days * 86400) as f64;
    let mut res = Pruned::default();
    let own = std::fs::symlink_metadata(fs::path(watch));
    if !own.is_ok_and(|m| m.is_dir()) {
        return res;
    }
    let mut by: BTreeMap<Vec<u8>, Vec<Vec<u8>>> = BTreeMap::new();
    for n in names(watch).unwrap_or_default() {
        let Some((id, end)) = uuid(&n) else { continue };
        let ends: [&[u8]; 4] = [b"", b".jsonl", b".classic.jsonl", b".alerts.jsonl"];
        if ends.contains(&end) {
            by.entry(id.to_ascii_lowercase()).or_default().push(n);
        }
    }
    let top = util::join(&[watch, b"/"]);
    for set in by.into_values() {
        if !remove(&top, &set, cut, &mut res) {
            res.kept += 1;
        }
    }
    res
}

/// One session's set, its names under `top`: false when it is kept.
fn remove(top: &[u8], set: &[Vec<u8>], cut: f64, res: &mut Pruned) -> bool {
    let mut all = Found::default();
    for n in set {
        let Some(f) = walk(&util::join(&[top, n])) else {
            return false;
        };
        all.add(f);
    }
    // a stash (a summary not saved yet, or one kept after a copy that did not match) is never deleted
    let stash = |f: &Vec<u8>| {
        let below = &f[top.len()..];
        io::find(below, b"/").is_some_and(|i| below[i..].starts_with(b"/pending/"))
    };
    if all.files.iter().any(stash) || all.newest as f64 >= cut {
        return false;
    }
    let (locks, files): (Vec<_>, Vec<_>) = all.files.iter().partition(|f| f.ends_with(b".lock"));
    // held until this set is gone
    let Some(_held) = hold(cut, &locks) else {
        return false;
    };
    let gone = files
        .into_iter()
        .chain(locks)
        .filter(|f| std::fs::remove_file(fs::path(f)).is_ok())
        .count() as i64;
    for d in &all.dirs {
        let _ = std::fs::remove_dir(fs::path(d));
    }
    res.files += gone;
    res.bytes += all.bytes;
    res.sessions += i64::from(gone > 0);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_uuid_names_a_session() {
        let id = b"5e55A001-0c0f-4f1e-9a00-00000000a001";
        let of = |end: &[u8]| {
            let n = [&id[..], end].concat();
            uuid(&n).map(|(i, e)| (i.to_vec(), e.to_vec()))
        };
        assert_eq!(of(b".x"), Some((id.to_vec(), b".x".to_vec())));
        assert_eq!(uuid(b"5e55a001-0c0f-4f1e-9a00-00000000a00"), None);
        assert_eq!(uuid(b"5e55a001_0c0f-4f1e-9a00-00000000a001"), None);
        assert_eq!(uuid(b"5e55g001-0c0f-4f1e-9a00-00000000a001"), None);
    }
}
