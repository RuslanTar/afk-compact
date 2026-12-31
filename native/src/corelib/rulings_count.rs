//! rulings_count: what core reads of the rulings' files (plugin/helper/lib/sessions.pm fork_unknown,
//! count_fresh, doc_set; rulings.pm stash_notes). The hooks ask `count_fresh` only with the rulings pages
//! on, where they are Perl's: `status` is its caller. sessions::rulings_unfiled is not here.

use super::hook::actor::says_true;
use super::rc::RunCtx;
use super::transcript_rows::boundary;
use super::{copies, copies_save, sessions, util};
use crate::args::{reserved_sid, valid_sid};
use crate::jsonc::{self, Val};
use crate::plat::fs;
use crate::watch::io::find;
use std::io::{BufRead, BufReader, Seek, SeekFrom};

/// $COUNT_SCAN_MAX: the most of a transcript that is read past the count's check.
const SCAN_MAX: u64 = 64 * 1024 * 1024;

fn read(path: &[u8], max: usize) -> Option<Val> {
    let raw = fs::read_file(path, Some(max))?;
    jsonc::decode(&raw).ok().filter(util::is_hash)
}

/// sessions::fork_unknown: a fork whose pages cannot show its parent's rulings: the parent is not known, or
/// a summary the fork copied is in no document its pages read.
pub fn fork_unknown(rc: &RunCtx, sid: &[u8]) -> bool {
    if !valid_sid(sid) {
        return false;
    }
    let dir = rc
        .watch()
        .map(|w| util::join(&[w, b"/", sid, b"/rulings/"]));
    let file = |name: &[u8], max| read(&util::join(&[dir.as_ref()?, name]), max);
    if let Some(j) = file(b"parent.json", 4096) {
        if util::truthy(j.get("unknown")) {
            return true;
        }
        if util::truthy(j.get("own")) {
            return false;
        }
        let open = file(b"copied.json", 65536).and_then(|c| util::plain_at(&c, "open"));
        let count = |n: &[u8]| {
            (1..=3).contains(&n.len()) && n[0] != b'0' && n.iter().all(u8::is_ascii_digit)
        };
        if open.is_some_and(|n| count(&n.b)) {
            return true;
        }
        let parent = util::plain_at(&j, "parent");
        if parent.is_some_and(|p| valid_sid(&p.b) && !reserved_sid(&p.b) && p.b != sid) {
            return false;
        }
    }
    let why = sessions::lineage(rc, sid).and_then(|l| util::plain_at(&l, "lineage_reason"));
    why.is_some_and(|w| util::is(&w, "fork"))
}

/// A summary a PostCompact check noted.
pub struct Note {
    pub id6: Vec<u8>,
    pub sha: Vec<u8>,
    pub epoch: f64,
}

/// rulings::stash_notes, oldest first.
pub fn stash_notes(rc: &RunCtx, sid: &[u8]) -> Vec<Note> {
    let file = rc
        .watch()
        .map(|w| util::join(&[w, b"/", sid, b"/rulings/stash.json"]));
    let Some(Val::Arr(l)) = file.and_then(|f| read(&f, 65536)?.get("list").cloned()) else {
        return Vec::new();
    };
    let hex = |b: &[u8]| b.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
    let note = |x: &Val| {
        let at = |k: &str| x.get(k).and_then(util::scalar).map(|t| t.b);
        let (id6, sha) = (at("id6")?, at("sha")?);
        let name = util::join(&[&id6, b".post.md"]);
        let ok = super::orphans::id6_of(&name, b".post.md").is_some();
        let epoch = util::epoch_of(x.get("at"))?;
        (ok && sha.len() == 64 && hex(&sha)).then_some(Note { id6, sha, epoch })
    };
    let mut l: Vec<Note> = l
        .iter()
        .filter(|x| util::is_hash(x))
        .filter_map(note)
        .collect();
    l.sort_by(|a, b| a.epoch.total_cmp(&b.epoch));
    l
}

/// sessions::doc_set: `<n>:<epoch>`: the session's saved main summaries and own handoffs, a noted summary once
/// whether its stash still waits or a copy holds it, and the newest one's time.
pub fn doc_set(rc: &RunCtx, sid: &[u8]) -> Option<String> {
    if !valid_sid(sid) {
        return None;
    }
    let notes = stash_notes(rc, sid);
    let mut held: Vec<&[u8]> = Vec::new();
    let mut times: Vec<f64> = Vec::new();
    for c in copies::session_copies(rc, sid, "main", None) {
        let mut t = c.epoch.trunc();
        // a copy is a noted summary's only when it was saved after the note
        let near: Vec<&Note> = notes.iter().filter(|n| t >= n.epoch - 2.0).collect();
        if !near.is_empty()
            && let Some(sha) = copies_save::copy_sha(&c.path.b).0
            && let Some(n) = near.into_iter().find(|n| n.sha == sha.b)
        {
            t = n.epoch.trunc();
            held.push(&n.id6);
        }
        times.push(t);
    }
    let handoffs = copies::session_handoffs(rc, sid, None);
    times.extend(handoffs.iter().map(|h| h.epoch.trunc()));
    for n in notes.iter().filter(|n| !held.contains(&n.id6.as_slice())) {
        let Some(w) = rc.watch() else { continue };
        let stash = util::join(&[w, b"/", sid, b"/pending/", &n.id6, b".post.md"]);
        let is_file = |m: std::fs::Metadata| m.is_file();
        if std::fs::symlink_metadata(fs::path(&stash)).is_ok_and(is_file) {
            times.push(n.epoch.trunc());
        }
    }
    let newest = times.iter().copied().fold(0.0, f64::max);
    Some(format!("{}:{newest}", times.len()))
}

/// sessions::_docs_same.
fn docs_same(rc: &RunCtx, count: &Val, ds: &[u8]) -> bool {
    let sid = util::plain_at(count, "sid").map_or(Vec::new(), |s| s.b);
    doc_set(rc, &sid).is_some_and(|now| now.as_bytes() == ds)
}

/// sessions::count_fresh: no main compaction lies in the transcript past the bytes the count's check read,
/// but the one its PostCompact ran in, and the session's documents are those of the check. `transcript`: the
/// one to hold it against.
pub fn count_fresh(rc: &RunCtx, count: &Val, transcript: Option<&[u8]>) -> bool {
    fresh(rc, count, transcript).unwrap_or(false)
}

fn fresh(rc: &RunCtx, count: &Val, transcript: Option<&[u8]>) -> Option<bool> {
    let digits =
        |b: &[u8], max: usize| (1..=max).contains(&b.len()) && b.iter().all(u8::is_ascii_digit);
    let ts = util::plain_at(count, "ts").filter(|t| digits(&t.b, 15))?;
    let ts: u64 = std::str::from_utf8(&ts.b).ok()?.parse().ok()?;
    let ds = util::plain_at(count, "ds")?.b;
    let colon = ds.iter().position(|c| *c == b':')?;
    if !digits(&ds[..colon], 6) || !digits(&ds[colon + 1..], 12) {
        return None;
    }
    let path = transcript.filter(|t| !t.is_empty())?;
    let size = std::fs::metadata(fs::path(path))
        .ok()
        .filter(|m| m.is_file())?
        .len();
    // the same file under another path is the same transcript
    let read = util::plain_at(count, "tp").filter(|t| !t.b.is_empty())?.b;
    if read != path && fs::dev_ino(&read)? != fs::dev_ino(path)? {
        return None;
    }
    if size == ts {
        return Some(docs_same(rc, count, &ds));
    }
    if size < ts || size - ts > SCAN_MAX {
        return None;
    }
    let mut f = std::fs::File::open(fs::path(path)).ok()?;
    f.seek(SeekFrom::Start(ts)).ok()?;
    let on = |k: &str| count.get(k) == Some(&Val::Bool(true));
    let mut own = on("pc") && !on("own");
    let mut said = false;
    for line in BufReader::new(f).split(b'\n').map_while(Result::ok) {
        let side = says_true(&line, "isSidechain", false);
        if !side && find(&line, b"compact_boundary").is_some() && boundary(&line).is_some() {
            if !own || said {
                return Some(false);
            }
            own = false;
            continue;
        }
        said = said || (!side && is_message(&line));
    }
    Some(docs_same(rc, count, &ds))
}

/// `/"type"\s*:\s*"(?:user|assistant)"/`.
fn is_message(line: &[u8]) -> bool {
    let blank = |b: &[u8]| b.iter().take_while(|c| matches!(c, 9..=13 | b' ')).count();
    let mut rest = line;
    while let Some(i) = find(rest, b"\"type\"") {
        rest = &rest[i + 6..];
        let after = &rest[blank(rest)..];
        let Some(after) = after.strip_prefix(b":") else {
            continue;
        };
        let after = &after[blank(after)..];
        if after.starts_with(b"\"user\"") || after.starts_with(b"\"assistant\"") {
            return true;
        }
    }
    false
}
