//! watchexport/content: what a bundle is made from (plugin/helper/lib/watch/export.pm): the sessions'
//! logs, the summaries and handoffs the user may add, the log folder's sizes, and `--since`.

use super::transform::{Transform, object};
use crate::corelib::util;
use crate::jsonc::{Num, Val, map};
use crate::plat::fs;
use crate::timefmt;
use crate::watch::io;
use std::collections::BTreeMap;
use std::fs::Metadata;

/// $SUMMARY_MAX_BYTES: a larger summary or handoff is not offered.
const CONTENT_MAX: u64 = 1 << 20;

/// `lstat`.
fn lstat(p: &[u8]) -> Option<Metadata> {
    std::fs::symlink_metadata(fs::path(p)).ok()
}

/// `!-l $p && -f $p`.
pub fn plain_file(p: &[u8]) -> bool {
    lstat(p).is_some_and(|m| m.is_file())
}

/// `!-l $p && -d $p`.
fn plain_dir(p: &[u8]) -> bool {
    lstat(p).is_some_and(|m| m.is_dir())
}

fn under(dir: &[u8], name: &[u8]) -> Vec<u8> {
    util::join(&[dir, b"/", name])
}

// ------------------------------------------------------------------ the logs

/// One session's logs under the watch folder.
#[derive(Default)]
struct Logs {
    /// The mod's, the classic, the alerts and the rollup stream, in the order they are read.
    streams: [Option<Vec<u8>>; 4],
    events: Option<Vec<u8>>,
}

/// `$SID_RE`.
fn session_name(b: &[u8]) -> bool {
    (1..=64).contains(&b.len())
        && b[0].is_ascii_alphanumeric()
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-')
}

/// sessions: the sessions under the watch folder by name; links are not followed.
fn sessions(watch: &[u8]) -> BTreeMap<Vec<u8>, Logs> {
    let mut out: BTreeMap<Vec<u8>, Logs> = BTreeMap::new();
    for f in util::list_dir(watch) {
        let p = under(watch, &f);
        let Some(m) = lstat(&p) else { continue };
        if m.is_file() {
            let ends: [(&[u8], usize); 3] = [
                (b".classic.jsonl", 1),
                (b".alerts.jsonl", 2),
                (b".jsonl", 0),
            ];
            let of = ends.iter().find_map(|(end, i)| {
                let sid = f.strip_suffix(*end).filter(|s| !s.is_empty())?;
                Some((sid, *i))
            });
            if let Some((sid, i)) = of.filter(|(sid, _)| session_name(sid)) {
                out.entry(sid.to_vec()).or_default().streams[i] = Some(p);
            }
        } else if m.is_dir() && session_name(&f) {
            let rollup = Some(under(&p, b"compactions.jsonl")).filter(|p| plain_file(p));
            let events = Some(under(&p, b"events")).filter(|p| plain_dir(p));
            if rollup.is_some() || events.is_some() {
                let s = out.entry(f).or_default();
                (s.streams[3], s.events) = (rollup, events);
            }
        }
    }
    out
}

/// _rows_of_session: every row the session's logs hold, as they were written.
fn rows_of(s: &Logs) -> Vec<Val> {
    let streams = s.streams.iter().flatten();
    let mut rows: Vec<Val> = streams.flat_map(|p| io::read_jsonl(p, None).0).collect();
    if let Some(dir) = &s.events {
        let names = util::list_dir(dir).into_iter();
        let files = names
            .filter(|f| f.ends_with(b".json"))
            .map(|f| under(dir, &f));
        rows.extend(
            files
                .filter(|p| plain_file(p))
                .filter_map(|p| io::read_json_file(&p))
                .filter(util::is_hash),
        );
    }
    rows
}

/// The rows of all sessions: (session, its rows), by the session's name.
pub fn all_rows(watch: &[u8]) -> Vec<(Vec<u8>, Vec<Val>)> {
    let s = sessions(watch).into_iter();
    s.map(|(sid, l)| (sid, rows_of(&l))).collect()
}

// ------------------------------------------------------------------ --since

/// _month_days: the month's days; February has 29 in a Gregorian leap year.
fn month_days(y: i64, m: i64) -> i64 {
    match m {
        4 | 6 | 9 | 11 => 30,
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        _ => 31,
    }
}

/// _since: `<N>d` before now, or the start of a real calendar day (PF-6). Err: neither.
pub fn since(arg: &[u8], now: f64) -> Result<f64, ()> {
    let number = |d: &[u8]| -> Option<i64> {
        let ok = !d.is_empty() && d.iter().all(u8::is_ascii_digit);
        ok.then(|| d.iter().fold(0, |n, c| n * 10 + i64::from(c - b'0')))
    };
    if let Some(d) = arg.strip_suffix(b"d")
        && (1..=5).contains(&d.len())
        && d[0] != b'0'
        && let Some(n) = number(d)
    {
        return Ok(now - (n * 86400) as f64);
    }
    if arg.len() != 10 || arg[4] != b'-' || arg[7] != b'-' {
        return Err(());
    }
    let part = |from: usize, to: usize| number(&arg[from..to]).ok_or(());
    let (y, m, d) = (part(0, 4)?, part(5, 7)?, part(8, 10)?);
    if !(1..=12).contains(&m) || !(1..=month_days(y, m)).contains(&d) {
        return Err(());
    }
    let t = timefmt::mktime(0, 0, 0, d, m - 1, y - 1900).ok_or(())?;
    Ok(t as f64)
}

// ------------------------------------------------------------------ summaries and handoffs

/// A file the user may add.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub path: Vec<u8>,
    pub bytes: u64,
}

/// _bucket_dirs: `<root>/<repo>/<bucket>`, no link among them.
fn bucket_dirs(root: &[u8]) -> Vec<Vec<u8>> {
    let dirs = |d: &[u8]| -> Vec<Vec<u8>> {
        let names = util::list_dir(d).into_iter();
        names
            .filter(|n| !n.starts_with(b"."))
            .map(|n| under(d, &n))
            .filter(|p| plain_dir(p))
            .collect()
    };
    if !plain_dir(root) {
        return Vec::new();
    }
    dirs(root).iter().flat_map(|r| dirs(r)).collect()
}

/// _md_files: a folder's own `.md` files, changed at `since` or later, none too large and no link.
fn md_files(dir: &[u8], since: Option<f64>) -> Vec<File> {
    if !plain_dir(dir) {
        return Vec::new();
    }
    let one = |f: Vec<u8>| {
        let path = Some(f)
            .filter(|f| !f.starts_with(b".") && f.ends_with(b".md"))
            .map(|f| under(dir, &f))?;
        let m = lstat(&path).filter(|m| m.is_file() && m.len() <= CONTENT_MAX)?;
        if let Some(since) = since {
            let t = m.modified().ok()?;
            let t = match t.duration_since(std::time::UNIX_EPOCH) {
                Ok(d) => d.as_secs() as f64,
                Err(e) => -e.duration().as_secs_f64().ceil(),
            };
            if t < since {
                return None;
            }
        }
        Some(File {
            path,
            bytes: m.len(),
        })
    };
    util::list_dir(dir).into_iter().filter_map(one).collect()
}

/// summary_files: the saved copies of main compactions.
pub fn summary_files(root: &[u8], since: Option<f64>) -> Vec<File> {
    let dirs = bucket_dirs(root).into_iter();
    dirs.flat_map(|b| md_files(&under(&b, b"compact"), since))
        .collect()
}

type Front = BTreeMap<Vec<u8>, Vec<u8>>;

/// _frontmatter: the keys of a file the plugin wrote; None when it has none in its first 16 KB.
fn front(path: &[u8]) -> Option<Front> {
    let head = fs::read_file(path, Some(16384))?;
    let line_end = |b: &[u8]| -> usize {
        match b {
            [b'\r', b'\n', ..] => 2,
            [b'\n', ..] => 1,
            _ => 0,
        }
    };
    let rest = head.strip_prefix(b"---")?;
    let n = line_end(rest);
    let rest = &rest[(n > 0).then_some(n)?..];
    let end = (0..rest.len()).find(|&i| {
        let n = line_end(&rest[i..]);
        let close = rest[i + n..].strip_prefix(b"---");
        n > 0 && close.is_some_and(|c| line_end(c) > 0)
    })?;
    let mut out = Front::new();
    let mut lines = rest[..end].split(|c| *c == b'\n').peekable();
    while let Some(l) = lines.next() {
        // the last line's end is the block's, already off: a `\r` it still has is its own
        let ended = lines.peek().is_some();
        let l = l.strip_suffix(b"\r").filter(|_| ended).unwrap_or(l);
        let n = l
            .iter()
            .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
            .count();
        let Some(v) = l[n..].strip_prefix(b":").filter(|_| n > 0) else {
            continue;
        };
        let blank = |c: &u8| matches!(c, b' ' | b'\t');
        let from = v.iter().take_while(|c| blank(c)).count();
        let to = v.len() - v[from..].iter().rev().take_while(|c| blank(c)).count();
        out.insert(l[..n].to_vec(), v[from..to].to_vec());
    }
    Some(out)
}

/// handoff_files: the published handoffs, no imported copy of a teammate's export and no export.
pub fn handoff_files(root: &[u8], since: Option<f64>) -> Vec<File> {
    let own = |f: &File| {
        front(&f.path).is_some_and(|fm| {
            let is = |k: &str, v: &str| fm.get(k.as_bytes()).is_some_and(|x| x == v.as_bytes());
            let from = fm.get(&b"imported_from"[..]);
            is("kind", "handoff")
                && is("writer", "handoff")
                && from.is_none_or(Vec::is_empty)
                && !fm.contains_key(&b"export"[..])
        })
    };
    let dirs = bucket_dirs(root).into_iter();
    dirs.flat_map(|b| md_files(&b, since)).filter(own).collect()
}

/// A summary or handoff as it goes in the bundle, and where it is.
pub struct Content {
    pub name: String,
    pub data: Vec<u8>,
    pub path: Vec<u8>,
}

/// _content_entries: the files of a kind, each named by a keyed hash of its path.
pub fn entries(kind: &str, files: &[File], x: &Transform) -> Vec<Content> {
    let salt = kind.strip_suffix('s').unwrap_or(kind);
    let salt = if kind == "summaries" { "summary" } else { salt };
    let one = |f: &File| {
        let data = fs::read_file(&f.path, Some(CONTENT_MAX as usize))?;
        let name = x.hash(&util::join(&[salt.as_bytes(), b":", &f.path]))?;
        Some(Content {
            name: format!("{kind}/{name}.md"),
            data,
            path: f.path.clone(),
        })
    };
    files.iter().filter_map(one).collect()
}

// ------------------------------------------------------------------ sizes.json

/// _kind: the kind of a file under the watch folder, by its path there.
fn kind(r: &[u8]) -> &'static str {
    let parts: Vec<&[u8]> = r.split(|c| *c == b'/').collect();
    let ends = |e: &str| r.len() > e.len() && r.ends_with(e.as_bytes());
    let known = |list: &[&'static str], b: &[u8]| list.iter().copied().find(|k| k.as_bytes() == b);
    if parts.len() == 1 {
        return match r {
            _ if ends(".classic.jsonl") => "classic_stream",
            _ if ends(".alerts.jsonl") => "alerts",
            _ if ends(".jsonl") => "mod_stream",
            b"version.json" => "version",
            b"export-salt" | b"install-id" => "key",
            _ => "other",
        };
    }
    const IN_SESSION: [&str; 10] = [
        "events",
        "dispatch",
        "pending",
        "bg",
        "handoff-turn",
        "checkpoint",
        "watch-cache",
        "offsets",
        "heal",
        "resume-claimed",
    ];
    const TOP: [&str; 5] = ["fingerprints", "keyset", "notice", "reports", ".orphans"];
    match parts[1] {
        b"compactions.jsonl" if parts.len() == 2 => return "rollup",
        d if parts.len() > 2 => {
            if let Some(k) = known(&IN_SESSION, d) {
                return k;
            }
        }
        b"jobs.jsonl" => return "jobs",
        _ => {}
    }
    known(&TOP, parts[0]).unwrap_or("other")
}

fn walk(dir: &[u8], watch: &[u8], depth: usize, out: &mut BTreeMap<&'static str, (i64, i64)>) {
    for e in util::list_dir(dir) {
        let p = under(dir, &e);
        let Some(m) = lstat(&p) else { continue };
        if m.is_dir() {
            if depth < 6 {
                walk(&p, watch, depth + 1, out);
            }
        } else if m.is_file() {
            let at = out.entry(kind(&p[watch.len() + 1..])).or_default();
            at.0 += 1;
            at.1 += m.len() as i64;
        }
    }
}

/// _sizes: how many files and bytes the watch folder holds, per kind.
pub fn sizes(watch: &[u8]) -> Val {
    let mut kinds = BTreeMap::new();
    walk(watch, watch, 0, &mut kinds);
    let n = |n: i64| Val::Num(Num::Iv(n));
    let pair = |(files, bytes): (i64, i64)| map(vec![("bytes", n(bytes)), ("files", n(files))]);
    let sum = kinds.values().fold((0, 0), |s, k| (s.0 + k.0, s.1 + k.1));
    let kinds = kinds.into_iter();
    map(vec![
        ("total", pair(sum)),
        (
            "kinds",
            object(kinds.map(|(k, v)| (k.as_bytes().to_vec(), pair(v)))),
        ),
    ])
}
