//! watch/supersede: closes the alert rows an older version wrote under a rule that changed since, when the
//! rule as it is now would not raise them (plugin/helper/lib/watch/supersede.pm, whose header gives the
//! mark's rules). It runs last in a Stop, in the time left, over every session of the store.

use super::alerts::{self, alert_id, log_line};
use super::cache;
use super::compactions::{history_boundary, idle_compaction, observed_from, rollup_idle};
use super::ctx::{Ctx, by};
use super::files::write_atomic;
use super::hook::sid_ok;
use super::hooks::{attributed_path, copy_rows, copy_text, is_pointer, time_at};
use super::io::{self, Die};
use super::ledger_shape::ledger_diff;
use super::rows::{Guard, Kind, Reader};
use super::rules::{KINDS, Session, landed, load_session};
use super::shape::Times;
use super::spec::{self, Spec};
use super::task_dirs::{Places, item_id, own_file, progress_mtime};
use super::values::{at, digits, is, items, key, text};
use crate::corelib::util;
use crate::jsonc::{self, Val};
use crate::lock::perl_numify;
use crate::plat::fs;
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};

/// supersede.pm's %CHANGED: the version each re-checked rule last changed in.
const CHANGED: [(&str, &str); 6] = [
    ("A-01", "0.1.3"),
    ("A-05", "0.1.3"),
    ("A-11", "0.1.3"),
    ("A-15", "0.1.3"),
    ("A-09", "0.1.4"),
    ("A-27", "0.1.4"),
];
/// supersede.pm's $RECHECK: the version the re-check itself last changed in.
const RECHECK: &str = "0.1.26";
const MARK: &str = "superseded";
/// 0.1.3's own mark: checked by 0.1.3 unless it names its version.
const MARK_013: &str = "superseded-0.1.3";
/// supersede.pm's $QUIET_S.
const QUIET_S: f64 = 900.0;
const MAX_COPY: usize = 1 << 20;
const MAX_LINE: usize = 2 << 20;

type Version = [f64; 3];

/// `\A[0-9]+\.[0-9]+\.[0-9]+`.
fn version(b: &[u8]) -> Option<Version> {
    let (mut out, mut rest) = ([0.0; 3], b);
    for (i, n) in out.iter_mut().enumerate() {
        if i > 0 {
            rest = rest.strip_prefix(b".")?;
        }
        let (own, after) = util::digits(rest);
        if own.is_empty() {
            return None;
        }
        *n = perl_numify(own);
        rest = after;
    }
    Some(out)
}

/// supersede.pm `older`: the row was written before its rule changed and by an older version than the one
/// running, which has that change.
fn older(row: Option<&[u8]>, running: &[u8], rule: &str) -> bool {
    let rule = version(rule.as_bytes()).unwrap_or_default();
    let run = version(running);
    if run.is_some_and(|r| r < rule) {
        return false;
    }
    match row.and_then(version) {
        None => true,
        Some(v) => v < rule && run.is_none_or(|r| v < r),
    }
}

/// supersede.pm `_kept`: a check of an unchanged log by the running version (None: not known, so it has
/// every change) would find what the mark's version found.
fn kept(mark: Version, run: Option<Version>, changed: &[(&str, &str)]) -> bool {
    let at = |v: &str| version(v.as_bytes()).unwrap_or_default();
    let newer = |rule: Version| rule > mark && run.is_none_or(|r| rule <= r);
    mark >= at(RECHECK) && !changed.iter().any(|(_, v)| newer(at(v)))
}

fn is_link(p: &[u8]) -> bool {
    std::fs::symlink_metadata(fs::path(p)).is_ok_and(|m| m.file_type().is_symlink())
}

/// supersede.pm `_mark`: the log's size and the version when it was checked last.
fn mark(dir: &[u8]) -> Option<(f64, Option<Vec<u8>>)> {
    [MARK, MARK_013].iter().find_map(|name| {
        let p = util::join(&[dir, b"/", name.as_bytes()]);
        let was = own_file(&p).then(|| fs::read_file(&p, Some(128)))??;
        let (size, rest) = util::digits(&was);
        if size.is_empty() {
            return None;
        }
        let blanks = rest.iter().take_while(|c| io::space(**c)).count();
        let word = rest[blanks..].split(|c| io::space(*c)).next();
        let word = word.filter(|w| blanks > 0 && !w.is_empty());
        let named = word.map(<[u8]>::to_vec);
        let own = (*name == MARK_013).then(|| b"0.1.3".to_vec());
        Some((perl_numify(size), named.or(own)))
    })
}

/// supersede.pm `run`: every session's alerts log that changed since its last check, or that this version
/// could close more of, one run at a time.
pub fn run(ctx: &Ctx, spec: &Spec) -> Result<usize, Die> {
    let w = &ctx.watch;
    if !fs::path(w).is_dir() || is_link(w) {
        return Ok(0);
    }
    let Some(lock) = io::open_locked(&util::join(&[w, b"/.supersede.lock"])) else {
        return Ok(0);
    };
    let word = |v: &Vec<u8>| {
        let own = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'+' | b'-');
        (1..=32).contains(&v.len()) && v.iter().all(own)
    };
    let run = util::plain(&ctx.plugin_version).map(|p| p.b).filter(word);
    let run = run.unwrap_or_else(|| b"unknown".to_vec());
    let known = version(&run);
    let mut n = 0;
    for f in util::list_dir(w) {
        let sid = f.strip_suffix(b".alerts.jsonl").filter(|s| sid_ok(Some(s)));
        let Some(sid) = sid else { continue };
        let log = util::join(&[w, b"/", &f]);
        if is_link(&log) {
            continue;
        }
        let Ok(size) = std::fs::metadata(fs::path(&log)).map(|m| m.len()) else {
            continue;
        };
        let dir = util::join(&[w, b"/", sid]);
        let own = util::join(&[&dir, b"/", MARK.as_bytes()]);
        if is_link(&own) {
            continue;
        }
        let was = mark(&dir);
        let by = was.as_ref().and_then(|(_, v)| v.as_deref());
        let named = by.and_then(version);
        let by_v = named.unwrap_or([0.0, 1.0, 3.0]);
        let same = named.is_some_and(|v| kept(v, known, &CHANGED))
            || match known {
                Some(run) => by_v >= run,
                None => by == Some(run.as_slice()),
            };
        if same && was.as_ref().is_some_and(|(n, _)| *n == size as f64) {
            continue;
        }
        ctx.tick()?;
        let (closed, bytes) = session(ctx, spec, sid, &log)?;
        n += closed;
        // the size before the check and what this run added: a row another process adds meanwhile makes
        // the next Stop check again. A later version's mark stays.
        if by.is_none() || known.is_none_or(|run| by_v <= run) {
            let line = [format!("{} ", size + bytes).as_bytes(), &run, b"\n"].concat();
            write_atomic(&own, &line);
        }
    }
    drop(lock);
    Ok(n)
}

/// supersede.pm `session`: the rows closed in one alerts log, and the bytes added to it.
fn session(ctx: &Ctx, spec: &Spec, sid: &[u8], log: &[u8]) -> Result<(usize, u64), Die> {
    let (rows, closed) = alerts::split_rows(&io::read_jsonl(log, Some(&log_line)).0);
    let run = util::plain(&ctx.plugin_version).map_or_else(Vec::new, |p| p.b);
    let changed = |r: &Val| {
        let rule = io::word_at(r, "rule");
        let c = CHANGED.iter().find(|(k, _)| k.as_bytes() == rule)?;
        let own = older(text(r, "plugin_version").as_deref(), &run, c.1);
        (own && !closed.contains_key(&io::word_at(r, "alert_id"))).then_some(*c)
    };
    let rows: Vec<_> = rows.iter().filter_map(|r| Some((r, changed(r)?))).collect();
    if rows.is_empty() {
        return Ok((0, 0));
    }
    let own = ctx.of_session(sid);
    let past = Past::new(&own, spec);
    let (mut n, mut bytes, mut seen) = (0, 0, HashSet::new());
    for (r, (rule, since)) in rows {
        let id = io::word_at(r, "alert_id");
        if !seen.insert(id.clone()) {
            continue;
        }
        ctx.tick()?;
        spec::gave_up();
        if !past.superseded(r, rule)? || spec::gave_up() {
            continue;
        }
        let reason = format!("superseded: rule changed in {since}");
        let fields = vec![
            // as the alert row has it: a number stays one
            ("alert_id", r.get("alert_id").cloned().unwrap_or(Val::Null)),
            ("rule", jsonc::s(rule)),
            ("reason", jsonc::s(&reason)),
        ];
        let row = own.row("alert_closed", fields, by("main"));
        if own.write_row(log, &row) {
            n += 1;
            bytes += io::encode(&row).len() as u64 + 1;
        }
    }
    Ok((n, bytes))
}

/// A boundary record a sweep row kept, and its time.
struct Bound {
    t: Option<f64>,
    v: Val,
}

/// The boundary records by the alert ids their compactions take, and those of the main transcript, by line.
#[derive(Default)]
struct Bounds {
    all: Vec<Bound>,
    by_id: HashMap<String, usize>,
    main: Vec<(f64, usize)>,
}

/// What a session's own files recorded, each read when it is first asked for.
struct Past<'a> {
    ctx: &'a Ctx,
    spec: &'a Spec,
    places: Places<'a>,
    session: OnceCell<Session>,
    observed: OnceCell<Option<f64>>,
    bounds: OnceCell<Bounds>,
    copies: OnceCell<Vec<Val>>,
    items: OnceCell<HashMap<String, Val>>,
    state: OnceCell<Val>,
}

/// `/\A[0-9a-f]{8}\z/`.
fn hex8(n: &[u8]) -> bool {
    n.len() == 8 && n.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

/// supersede.pm `_true`: `1` or `true`, as a word too; any other text is not.
fn is_true(v: &Val, k: &str) -> bool {
    match v.get(k) {
        Some(Val::Bool(b)) => *b,
        _ => text(v, k).is_some_and(|t| t == b"1" || t == b"true"),
    }
}

/// The nonce of an alert's key.
fn key_nonce(r: &Val) -> Option<Vec<u8>> {
    let k = r.get("key").filter(|k| util::is_hash(k))?;
    text(k, "nonce").filter(|n| hex8(n))
}

impl<'a> Past<'a> {
    fn new(ctx: &'a Ctx, spec: &'a Spec) -> Past<'a> {
        Past {
            ctx,
            spec,
            places: Places::new(ctx),
            session: OnceCell::new(),
            observed: OnceCell::new(),
            bounds: OnceCell::new(),
            copies: OnceCell::new(),
            items: OnceCell::new(),
            state: OnceCell::new(),
        }
    }

    fn session(&self) -> &Session {
        let load = || load_session(self.ctx, &cache::load(self.ctx, KINDS, None));
        self.session.get_or_init(load)
    }

    /// supersede.pm `superseded`: the rule as it is now would not raise this row. One that cannot be tied
    /// to its compaction, continue or item stays open.
    fn superseded(&self, r: &Val, rule: &str) -> Result<bool, Die> {
        let none = Val::Null;
        let evidence = r.get("evidence").unwrap_or(&none);
        match rule {
            // an item with a known output path is checked as before
            "A-11" => return Ok(!is_true(evidence, "output_known") && self.unchecked(r)),
            "A-09" => return Ok(self.nothing_lost(r, evidence)),
            "A-27" => return self.no_continue(evidence),
            _ => {}
        }
        if rule == "A-05" && is(evidence, "source", "rollup") {
            // no swept boundary: the idle skip alone applies
            let Some(nonce) = key_nonce(r) else {
                return Ok(false);
            };
            let s = self.session();
            let idle = s.rollup.get(&nonce).and_then(rollup_idle);
            let d = s.disp.get(&nonce);
            return Ok(idle_compaction(s, idle.map(str::as_bytes), None, d));
        }
        let bounds = self.bounds();
        let id = String::from_utf8(io::word_at(r, "alert_id")).unwrap_or_default();
        let Some(b) = bounds.by_id.get(&id).map(|i| &bounds.all[*i]) else {
            return Ok(false);
        };
        Ok(self.is_history(b) || rule == "A-05" && self.is_idle(b))
    }

    fn is_history(&self, b: &Bound) -> bool {
        let own = is_true(&b.v, "postcompact") || text(&b.v, "join").is_some();
        let observed = self.observed.get_or_init(|| observed_from(self.ctx));
        history_boundary(b.t, own, *observed)
    }

    fn is_idle(&self, b: &Bound) -> bool {
        let s = self.session();
        let nonce = text(&b.v, "nonce");
        let roll = nonce.as_ref().and_then(|n| s.rollup.get(n));
        let joined = text(&b.v, "join").is_some();
        let d = nonce.filter(|_| joined).and_then(|n| s.disp.get(&n));
        let idle = roll.and_then(rollup_idle).map(|w| w.as_bytes().to_vec());
        let idle = idle.or_else(|| at(&b.v, "idle").map(io::text_of));
        let place = Some((b.t, b.v.get("idle_notice")));
        idle_compaction(s, idle.as_deref(), place, d)
    }

    /// supersede.pm `_bounds`: the boundary records of the session's sweep rows, the last of each.
    fn bounds(&self) -> &Bounds {
        self.bounds.get_or_init(|| {
            let mut out = Bounds::default();
            let sweep = |line: &[u8]| io::has_ev(line, |ev| ev == b"sweep");
            let rows = io::read_jsonl(&self.ctx.classic_log(), Some(&sweep)).0;
            for row in rows.iter().filter(|r| is(r, "ev", "sweep")) {
                for b in items(row.get("boundaries"))
                    .iter()
                    .filter(|b| util::is_hash(b))
                {
                    let i = out.all.len();
                    let line = digits(b.get("line")).filter(|_| is(row, "actor", "main"));
                    out.main.extend(line.map(|l| (l, i)));
                    out.all.push(Bound {
                        t: text(b, "ts").and_then(|t| io::parse_iso(&t)),
                        v: b.clone(),
                    });
                    let name = at(b, "uuid").or_else(|| at(b, "line"));
                    let Some(name) = name.and_then(util::plain) else {
                        continue;
                    };
                    let part = Some(util::join(&[b"b:", &name.b]));
                    let sid = self.ctx.sid.as_deref();
                    let hookless = [part.clone(), Some(b"hookless".to_vec())];
                    for (rule, parts) in [
                        ("A-01", &hookless[..1]),
                        ("A-05", &hookless[..1]),
                        ("A-15", &hookless[..]),
                    ] {
                        out.by_id.insert(alert_id(rule, sid, parts), i);
                    }
                }
            }
            out
        })
    }

    /// supersede.pm `_a09`: no id is lost between the compaction's copy and the one saved before it, by the
    /// rule of today. Each is read as its summary had it.
    fn nothing_lost(&self, r: &Val, evidence: &Val) -> bool {
        let Some(nonce) = key_nonce(r).filter(|_| is(evidence, "ledger_src", "copy")) else {
            return false;
        };
        let main = r.get("key").is_some_and(|k| is(k, "actor", "main"));
        let rows = self.copies.get_or_init(|| copy_rows(self.ctx));
        let ok = |c: &&Val| {
            is(c, "ev", "copy")
                && landed(&io::word_at(c, "result"))
                && is(c, "slot", "main") == main
        };
        let mut ok: Vec<(f64, &Val)> = rows
            .iter()
            .filter(ok)
            .map(|c| (time_at(c, "ts"), c))
            .collect();
        ok.sort_by(|a, b| a.0.total_cmp(&b.0));
        let of_nonce = |c: &Val| io::word_at(c, "nonce") == nonce;
        let Some(own) = ok.iter().find(|(_, c)| of_nonce(c)).copied() else {
            return false;
        };
        let posts = self.session().rows_of("postcompact").iter();
        let post = posts
            .map(|p| &p.v)
            .find(|p| io::word_at(p, "nonce_found") == nonce);
        let until = post.map_or(own.0, |p| time_at(p, "ts"));
        // the newest first; of two at one time the first in the log
        let mut before: Vec<(f64, &Val)> = ok
            .iter()
            .filter(|(t, c)| !of_nonce(c) && *t <= until)
            .copied()
            .collect();
        before.sort_by(|a, b| b.0.total_cmp(&a.0));
        if before.is_empty() {
            return false;
        }
        let mut texts = Vec::new();
        for (_, c) in std::iter::once(own).chain(before) {
            let rel = attributed_path(rows, c.get("id6")).or_else(|| at(c, "rel_path"));
            let Some(rel) = rel.and_then(util::plain).map(|p| p.b) else {
                return false;
            };
            if rel.split(|c| *c == b'/').any(|p| p == b"..") {
                return false;
            }
            let path = match rel.first() {
                Some(b'/') => rel,
                _ => util::join(&[&self.ctx.root, b"/", &rel]),
            };
            let Some(body) = fs::read_file(&path, Some(MAX_COPY)) else {
                return false;
            };
            if is_pointer(&body) {
                // it holds no summary: skipped as an earlier copy; as the compaction's own there is
                // nothing to compare
                if texts.is_empty() {
                    return false;
                }
                continue;
            }
            texts.push(copy_text(&body, self.spec));
            if let [own, before] = &texts[..] {
                let times = Times::of(self.spec);
                let d = ledger_diff(own, Some(before), "copy", self.spec, &times);
                return d.lost.is_some_and(|l| l.iter().sum::<usize>() == 0);
            }
        }
        false
    }

    /// supersede.pm `_a27`: the continue's last main boundary is a history boundary or an idle compaction,
    /// or the row is the plugin's handoff-turn submit and no continue.
    fn no_continue(&self, evidence: &Val) -> Result<bool, Die> {
        let Some(line) = digits(evidence.get("line")) else {
            return Ok(false);
        };
        let bounds = self.bounds();
        let mut last: Option<(f64, usize)> = None;
        for (l, i) in &bounds.main {
            if *l < line && last.is_none_or(|(b, _)| *l > b) {
                last = Some((*l, *i));
            }
        }
        if let Some(b) = last.map(|(_, i)| &bounds.all[i])
            && (self.is_history(b) || self.is_idle(b))
        {
            return Ok(true);
        }
        self.submit_at(line)
    }

    /// supersede.pm `_ht_submit_at`: the main transcript's row at this line is a handoff-turn submit by its
    /// text.
    fn submit_at(&self, line: f64) -> Result<bool, Die> {
        let dirs = self.places.project_dirs();
        let (Some(d), true) = (dirs.first(), line >= 1.0) else {
            return Ok(false);
        };
        let sid = self.ctx.sid.as_deref().unwrap_or(b"");
        let p = util::join(&[d, b"/", sid, b".jsonl"]);
        if is_link(&p) {
            return Ok(false);
        }
        let Ok(f) = std::fs::File::open(fs::path(&p)) else {
            return Ok(false);
        };
        let (mut f, mut row, mut n) = (BufReader::new(f), Vec::new(), 0_u64);
        loop {
            row.clear();
            if !matches!(f.read_until(b'\n', &mut row), Ok(len) if len > 0) {
                return Ok(false);
            }
            n += 1;
            if n.is_multiple_of(2000) {
                self.ctx.tick()?;
            }
            if n as f64 >= line {
                break;
            }
        }
        let row = Some(row).filter(|r| r.len() <= MAX_LINE);
        let Some(j) = row.and_then(|r| io::decode(&r)).filter(util::is_hash) else {
            return Ok(false);
        };
        let f = Reader::new(&self.ctx.brand, Vec::new(), Guard::none()).classify(&j);
        Ok(f.kind == Kind::Continue && f.ht_submit)
    }

    /// supersede.pm `_a11_unchecked`: the item has no output the watcher can see, or one that moved in the
    /// 15 minutes before the alert or since: the rule never flags what it cannot check.
    fn unchecked(&self, r: &Val) -> bool {
        let id = String::from_utf8(io::word_at(r, "alert_id")).unwrap_or_default();
        let Some(t) = self.items.get_or_init(|| self.find_items()).get(&id) else {
            return true;
        };
        let state = self.state.get_or_init(|| main_state(self.ctx));
        let outputs = state.get("session").and_then(|s| s.get("task_out"));
        let kept = outputs.and_then(|o| key(o, &io::word_at(t, "id")));
        let kept = kept.and_then(util::plain).map(|p| p.b);
        let runs = state.get("carry").and_then(|c| c.get("task_runs"));
        let out = kept
            .filter(|p| fs::path(p).exists())
            .or_else(|| self.places.task_output(t, runs));
        let moved = out.and_then(|p| progress_mtime(&p));
        let then = text(r, "ts").and_then(|t| io::parse_iso(&t));
        !moved.zip(then).is_some_and(|(m, t)| m <= t - QUIET_S)
    }

    /// The session's background items by their A-11 alert ids: those of its slots, and those a task output
    /// file is there for.
    fn find_items(&self) -> HashMap<String, Val> {
        let sid = self.ctx.sid.as_deref();
        let of = |id: &[u8]| alert_id("A-11", sid, &[Some(id.to_vec())]);
        let mut out = HashMap::new();
        for t in self.session().bg.iter().flat_map(|s| &s.tasks) {
            if let Some(id) = text(t, "id") {
                out.insert(of(&id), t.clone());
            }
        }
        for d in self.places.task_dirs() {
            for f in util::list_dir(d) {
                let Some(id) = f.strip_suffix(b".output").filter(|id| item_id(id)) else {
                    continue;
                };
                let rest = &id[1..];
                let word = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit();
                let hex = |c: &u8| matches!(c, b'0'..=b'9' | b'a'..=b'f');
                let short = rest.len() == 8 && rest.iter().all(word);
                let kind = match id[0] {
                    b'b' if short => "shell",
                    b'a' if rest.len() == 16 && rest.iter().all(hex) => "subagent",
                    b'w' if short => "workflow",
                    _ => "other",
                };
                let t = jsonc::map(vec![("id", io::bstr(id)), ("type", jsonc::s(kind))]);
                out.entry(of(id)).or_insert(t);
            }
        }
        out
    }
}

/// supersede.pm `_state`: the session's main sweep state: the offsets file that holds `session`.
fn main_state(ctx: &Ctx) -> Val {
    let dir = ctx.in_dir(b"offsets");
    let files = util::list_dir(&dir).into_iter();
    let files = files.filter(|f| f.ends_with(b".off"));
    files
        .map(|f| util::join(&[&dir, b"/", &f]))
        .filter(|p| !is_link(p))
        .filter_map(|p| io::read_json_file(&p))
        .find(|s| s.get("session").is_some_and(util::is_hash))
        .unwrap_or(Val::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_of_older_versions() {
        let o = |v: Option<&str>, run: &str, rule: &str| {
            older(v.map(str::as_bytes), run.as_bytes(), rule)
        };
        assert!(o(Some("0.1.2"), "0.1.4", "0.1.4"));
        assert!(o(None, "0.1.4", "0.1.4"));
        assert!(o(Some("0.1.2"), "?", "0.1.3"));
        assert!(!o(Some("0.1.4"), "0.1.30", "0.1.4"));
        assert!(!o(Some("0.1.2"), "0.1.3", "0.1.4"));
        assert!(!o(Some("0.1.10"), "0.2.0", "0.1.4"));
    }

    #[test]
    fn a_mark_is_kept_from_the_recheck_on() {
        let v = |x: &str| version(x.as_bytes()).unwrap();
        for run in [Some(v("0.1.28")), Some(v("0.2.0")), None] {
            for (mark, want) in [
                ("0.1.3", false),
                ("0.1.25", false),
                ("0.1.26", true),
                ("0.1.27", true),
            ] {
                assert_eq!(kept(v(mark), run, &CHANGED), want, "{mark} {run:?}");
            }
        }
    }

    /// AT-AN-45's three Stops: a rule that changes in 0.1.30 counts from the version that has the change, and
    /// for a version not known at once; not for a mark that has it.
    #[test]
    fn a_rule_changed_since_the_mark_reads_the_log_again() {
        let v = |x: &str| version(x.as_bytes()).unwrap();
        let mut changed = CHANGED.to_vec();
        changed.push(("A-11", "0.1.30"));
        for (mark, run, want) in [
            ("0.1.28", Some("0.1.29"), true),
            ("0.1.28", Some("0.1.30"), false),
            ("0.1.29", Some("0.2.0"), false),
            ("0.1.28", None, false),
            ("0.1.30", Some("0.1.30"), true),
            ("0.1.30", Some("0.1.31"), true),
            ("0.1.31", None, true),
            ("0.1.25", Some("0.1.25"), false),
        ] {
            assert_eq!(kept(v(mark), run.map(v), &changed), want, "{mark} {run:?}");
        }
    }
}
