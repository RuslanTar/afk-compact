//! watch/cache: the watcher's kept read state (plugin/helper/lib/watch/cache.pm, whose header gives the
//! files): the rows of the kinds the rules read, from `<sid>/watch-cache/` and the bytes the streams got
//! since. `load` reads only. `save` is not here: only the Stop that holds the sweeper's lock writes
//! the cache, and what it needs (`new`, `state`, `rebuilt`) is kept.

use super::ctx::Ctx;
use super::io;
use crate::corelib::util;
use crate::jsonc::{self, Num, Val};
use crate::plat::fs;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::time::Instant;

/// cache.pm's $V.
const VERSION: i64 = 2;
const STREAMS: [&str; 4] = ["classic", "mod", "rollup", "alerts"];
const DIRS: [&str; 2] = ["dispatch", "events"];

/// The kept rows by where they are from.
#[derive(Clone, Debug, Default)]
pub struct Rows {
    pub classic: Vec<Val>,
    pub modr: Vec<Val>,
    pub rollup: Vec<Val>,
    pub alerts: Vec<Val>,
    pub dispatch: Vec<Val>,
    pub events: Vec<Val>,
}

impl Rows {
    fn of(&mut self, source: &[u8]) -> Option<&mut Vec<Val>> {
        Some(match source {
            b"classic" => &mut self.classic,
            b"mod" => &mut self.modr,
            b"rollup" => &mut self.rollup,
            b"alerts" => &mut self.alerts,
            b"dispatch" => &mut self.dispatch,
            b"events" => &mut self.events,
            _ => return None,
        })
    }
}

/// A cache load.
#[derive(Clone, Debug)]
pub struct Cache {
    pub rows: Rows,
    /// False when the deadline cut the read: no rule runs on part of a stream.
    pub complete: bool,
    /// The kept cache did not fit and everything was read again.
    pub rebuilt: bool,
    /// The lines to add to rows.jsonl.
    pub new: Vec<u8>,
    pub state: Val,
}

pub fn dir_of(ctx: &Ctx) -> Vec<u8> {
    ctx.in_dir(b"watch-cache")
}

fn stream(ctx: &Ctx, name: &str) -> Vec<u8> {
    match name {
        "classic" => ctx.classic_log(),
        "mod" => ctx.mod_log(),
        "rollup" => ctx.in_dir(b"compactions.jsonl"),
        _ => ctx.alerts_log(),
    }
}

/// `(stat)[1]` and `(stat)[7]`: the inode, as text, and the size.
fn stat(path: &[u8]) -> Option<(Vec<u8>, u64)> {
    let key = fs::dev_ino(path)?;
    let ino = key.split_once(':')?.1.as_bytes().to_vec();
    Some((ino, std::fs::metadata(fs::path(path)).ok()?.len()))
}

/// The inode as the state holds it: a number where it is one.
fn ino_val(ino: &[u8]) -> Val {
    let text = std::str::from_utf8(ino).unwrap_or("");
    text.parse::<u64>().map_or_else(
        |_| io::bstr(ino),
        |n| Val::Num(i64::try_from(n).map_or(Num::Uv(n), Num::Iv)),
    )
}

fn count(n: u64) -> Val {
    Val::Num(Num::Iv(i64::try_from(n).unwrap_or(i64::MAX)))
}

fn offset(s: &Val) -> f64 {
    s.get("off").map_or(0.0, io::number)
}

/// watch::cache::load for these row kinds. Past `deadline` it stops at a whole line.
pub fn load(ctx: &Ctx, kinds: &[&str], deadline: Option<Instant>) -> Cache {
    let mut sorted = kinds.to_vec();
    sorted.sort_unstable();
    let sig = io::fnv8(format!("{VERSION},{}", sorted.join(",")).as_bytes());
    let dir = dir_of(ctx);
    let mut c = Cache {
        rows: Rows::default(),
        complete: true,
        rebuilt: false,
        new: Vec::new(),
        state: Val::Null,
    };
    let kept = io::read_json_file(&util::join(&[&dir, b"/state.json"]))
        .filter(|st| fits(ctx, st, &sig))
        .and_then(|st| {
            let len = io::number(st.get("len")?) as usize;
            let rows = read_rows(&util::join(&[&dir, b"/rows.jsonl"]), len)?;
            Some((st, rows))
        });
    (c.state, c.rows) = kept.unwrap_or_else(|| {
        c.rebuilt = true;
        let st = jsonc::map(vec![
            ("v", Val::Num(Num::Iv(VERSION))),
            ("kinds", jsonc::s(&sig)),
            ("len", Val::Num(Num::Iv(0))),
            ("src", Val::Map(Vec::new())),
            ("dir", Val::Map(Vec::new())),
        ]);
        (st, Rows::default())
    });
    for name in STREAMS {
        if c.complete {
            c.read_stream(name, &stream(ctx, name), kinds, deadline);
        }
    }
    for name in DIRS {
        if c.complete {
            c.read_dir(name, &ctx.in_dir(name.as_bytes()), kinds, deadline);
        }
    }
    c
}

/// Whether a kept state is of this version and these kinds, and no stream it read is gone, replaced or
/// shorter than what was read of it.
fn fits(ctx: &Ctx, st: &Val, sig: &str) -> bool {
    let len = io::text_at(st, "len");
    let hash = |k: &str| st.get(k).is_some_and(util::is_hash);
    let own = st.get("v").map_or(0.0, io::number) == VERSION as f64
        && io::word_at(st, "kinds") == sig.as_bytes()
        && len.is_some_and(|l| !l.is_empty() && l.iter().all(u8::is_ascii_digit))
        && hash("src")
        && hash("dir");
    own && STREAMS.iter().all(|name| {
        let Some(s) = st.get("src").and_then(|s| s.get(name)) else {
            return true;
        };
        if !util::is_hash(s) {
            return true;
        }
        match stat(&stream(ctx, name)) {
            None => offset(s) <= 0.0,
            Some((ino, size)) => {
                io::word_at(s, "ino") == ino && size as f64 >= offset(s) // word_at: '' for none
            }
        }
    })
}

/// cache.pm `_read_rows`: the first `len` bytes of rows.jsonl; None when they are not all there, or not
/// all rows.
fn read_rows(path: &[u8], len: usize) -> Option<Rows> {
    let mut rows = Rows::default();
    if len == 0 {
        return Some(rows);
    }
    let data = fs::read_file(path, Some(len))?;
    if data.len() != len || data.last() != Some(&b'\n') {
        return None;
    }
    for line in util::split(&data, b'\n') {
        let w = io::decode(line).filter(util::is_hash)?;
        let source = io::text_at(&w, "s")?;
        let to = rows.of(&source)?;
        let mut r = w.get("r").filter(|r| util::is_hash(r))?.clone();
        if source == b"dispatch"
            && let Some(f) = io::text_at(&w, "f")
        {
            dispatch_nonce(&mut r, &f);
        }
        to.push(r);
    }
    Some(rows)
}

/// cache.pm `_dispatch_nonce`: a record with no nonce has its file name's.
fn dispatch_nonce(r: &mut Val, file: &[u8]) {
    if r.get("nonce").is_none_or(|n| *n == Val::Null)
        && let Some(nonce) = nonce_file(file)
    {
        io::set(r, "nonce", io::bstr(nonce));
    }
}

/// `\A([0-9a-f]{8})\.json\z`.
fn nonce_file(f: &[u8]) -> Option<&[u8]> {
    f.strip_suffix(b".json")
        .filter(|n| n.len() == 8 && n.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')))
}

/// A row on one line: its bytes with no line end.
fn unended(line: &[u8]) -> &[u8] {
    let n = line.iter().rev().take_while(|c| matches!(c, b'\r' | b'\n'));
    &line[..line.len() - n.count()]
}

impl Cache {
    fn late(&mut self, deadline: Option<Instant>) -> bool {
        let late = deadline.is_some_and(|d| Instant::now() >= d);
        self.complete &= !late;
        late
    }

    /// The state's entry `state->{group}{name}`, made when it is not there.
    fn slot(&mut self, group: &str, name: &str) -> &mut Val {
        let g = io::get_mut(&mut self.state, group).expect("a checked state");
        if !g.get(name).is_some_and(util::is_hash) {
            io::set(g, name, Val::Map(Vec::new()));
        }
        io::get_mut(g, name).expect("set above")
    }

    fn read_stream(&mut self, name: &str, path: &[u8], kinds: &[&str], deadline: Option<Instant>) {
        let Some((ino, size)) = stat(path) else {
            return;
        };
        let s = self.slot("src", name);
        let same = io::word_at(s, "ino") == ino;
        let mut off = if same { offset(s) as u64 } else { 0 };
        io::set(s, "ino", ino_val(&ino));
        io::set(s, "off", count(off));
        if size <= off {
            return;
        }
        let Ok(mut f) = std::fs::File::open(fs::path(path)) else {
            return;
        };
        let _ = f.seek(SeekFrom::Start(off));
        let mut f = BufReader::new(f);
        let of_kind = |ev: &[u8]| kinds.iter().any(|k| k.as_bytes() == ev);
        let alert = |ev: &[u8]| ev == b"alert" || ev == b"alert_closed";
        let takes = |ev: &[u8]| match name {
            "alerts" => alert(ev),
            "rollup" => true,
            _ => of_kind(ev),
        };
        let (mut n, mut line) = (0u64, Vec::new());
        loop {
            n += 1;
            if n.is_multiple_of(64) && self.late(deadline) {
                break;
            }
            line.clear();
            // a last line with no newline is still being written: the next load reads it
            if f.read_until(b'\n', &mut line).is_err() || line.last() != Some(&b'\n') {
                break;
            }
            off += line.len() as u64;
            if name != "rollup" && !io::has_ev(&line, takes) {
                continue;
            }
            let raw = unended(&line);
            if raw.iter().all(|c| io::space(*c)) {
                continue;
            }
            let Some(r) = io::decode(raw).filter(util::is_hash) else {
                continue;
            };
            if !takes(&io::word_at(&r, "ev")) {
                continue;
            }
            self.new.extend(util::join(&[
                b"{\"s\":\"",
                name.as_bytes(),
                b"\",\"r\":",
                raw,
                b"}\n",
            ]));
            self.rows.of(name.as_bytes()).expect("a source").push(r);
        }
        io::set(self.slot("src", name), "off", count(off));
    }

    fn read_dir(&mut self, name: &str, dir: &[u8], kinds: &[&str], deadline: Option<Instant>) {
        let dispatch = name == "dispatch";
        let mut n = 0u64;
        // there also for a folder that is not
        self.slot("dir", name);
        for f in util::list_dir(dir) {
            let named = if dispatch {
                nonce_file(&f).is_some()
            } else {
                f.ends_with(b".json")
            };
            let Ok(key) = std::str::from_utf8(&f) else {
                continue; // no name of the plugin's
            };
            // `!$seen->{$f}`: what the state holds is 1
            if !named
                || self
                    .slot("dir", name)
                    .get(key)
                    .is_some_and(|v| io::number(v) != 0.0)
            {
                continue;
            }
            n += 1;
            if n.is_multiple_of(32) && self.late(deadline) {
                break;
            }
            let path = util::join(&[dir, b"/", &f]);
            let Some(raw) = fs::read_file(&path, Some(io::MAX_JSON)).filter(|r| !r.is_empty())
            else {
                continue;
            };
            let Some(mut r) = io::decode(&raw).filter(util::is_hash) else {
                continue;
            };
            io::set(self.slot("dir", name), key, Val::Num(Num::Iv(1)));
            let ev = io::word_at(&r, "ev");
            if !dispatch && !kinds.iter().any(|k| k.as_bytes() == ev) {
                continue;
            }
            // decoded, so no string holds a raw line end
            let mut one: Vec<u8> = Vec::with_capacity(raw.len());
            for c in &raw {
                match c {
                    b'\r' | b'\n' if one.ends_with(b"\n") => {}
                    b'\r' | b'\n' => one.push(b'\n'),
                    c => one.push(*c),
                }
            }
            for c in one.iter_mut().filter(|c| **c == b'\n') {
                *c = b' ';
            }
            let end = one
                .iter()
                .rposition(|c| !io::space(*c))
                .map_or(0, |i| i + 1);
            if dispatch {
                dispatch_nonce(&mut r, &f);
            }
            self.new.extend(util::join(&[
                b"{\"f\":",
                &io::encode(&io::bstr(&f)),
                b",\"r\":",
                &one[..end],
                b",\"s\":\"",
                name.as_bytes(),
                b"\"}\n",
            ]));
            self.rows.of(name.as_bytes()).expect("a source").push(r);
        }
    }
}
