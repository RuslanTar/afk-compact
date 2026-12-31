//! watch/transcript_scan: the sweep of a session's transcripts at a Stop
//! (plugin/helper/lib/watch/sweep.pm; its offset files are sweep.rs's). It reads the new lines since the
//! last Stop, at most 5 MB in all and whole lines only, and gives each file's boundaries, events and
//! counts. What has to outlive the Stop is the file's `carry`: ids, counts, line numbers and times.
//!
//! The carry stays the JSON value it is on disk, so a key of another version stays in it. A `boundary`
//! event names its boundary by its place in [`FileRes::boundaries`] (`b`), where Perl's holds the same
//! hash: whoever adds a field to the one has it in the other.
//!
//! Accepted: a damaged carry whose `seen_b` is no list counts as one without entries, where Perl dies and
//! the Stop is lost at every later call too.

use super::ctx::Ctx;
use super::io::{self, set};
use super::rows::{Call, Facts, Guard, Kind, Reader};
use super::spec::Spec;
use super::sweep::{load_state, off_path, save_state};
use crate::corelib::rc::RunCtx;
use crate::corelib::transcript_rows::IdlePrefixes;
use crate::corelib::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::time::Instant;

/// The most one run reads, and the longest line it decodes.
pub const RUN_BYTES: u64 = 5 << 20;
const MAX_LINE: usize = 2 << 20;
const SEEN_CAP: usize = 500;
/// The most of a file that is searched for its last row's uuid.
const SEARCH_MAX: u64 = 256 << 20;
/// A pause of this length before an answer gives a `cache_after_gap` entry; the most of them a file.
const GAP_MIN_S: f64 = 300.0;
const AFTER_GAP_CAP: usize = 20;
/// A sweep row's bytes before its boundaries go on in another one.
const ROW_BYTES: usize = 3300;

// ------------------------------------------------------------------ values

fn int(n: i64) -> Val {
    Val::Num(Num::Iv(n))
}

fn len(n: usize) -> Val {
    super::shape::count(n)
}

fn time(t: Option<f64>) -> Val {
    t.map_or(Val::Null, |t| Val::Num(Num::Nv(t)))
}

fn bytes(b: &[u8]) -> Val {
    io::bstr(b)
}

/// `$v->{key}` that is defined.
fn known<'a>(v: &'a Val, key: &str) -> Option<&'a Val> {
    v.get(key).filter(|v| !matches!(v, Val::Null))
}

fn copy_of(v: &Val, key: &str) -> Val {
    v.get(key).cloned().unwrap_or(Val::Null)
}

fn number(v: &Val, key: &str) -> f64 {
    v.get(key).map_or(0.0, io::number)
}

fn whole(v: &Val, key: &str) -> i64 {
    number(v, key) as i64
}

/// `$c->{key}{k} = x`, the inner hash made when it is not there.
fn put(c: &mut Val, key: &str, k: &[u8], x: Val) {
    if !c.get(key).is_some_and(util::is_hash) {
        set(c, key, Val::Map(Vec::new()));
    }
    if let Some(Val::Map(kv)) = io::get_mut(c, key) {
        match kv.iter_mut().find(|(n, _)| n.b == k) {
            Some(slot) => slot.1 = x,
            None => kv.push((PStr::bytes(k), x)),
        }
    }
}

/// An inner hash to change, when the value there is true.
fn inner<'a>(c: &'a mut Val, key: &str) -> Option<&'a mut Val> {
    io::get_mut(c, key).filter(|v| util::is_hash(v))
}

fn on(v: &Val, key: &str) -> bool {
    util::truthy(v.get(key))
}

/// Seconds between, rounded as `int(x + 0.5)`.
fn rounded(s: f64) -> Val {
    int((s + 0.5).trunc() as i64)
}

/// `s{.*/}{}`: a path's last part; `.` stops at a newline, so only the first line with a slash is cut.
fn base_name(p: &[u8]) -> Vec<u8> {
    let mut from = 0;
    for line in p.split_inclusive(|c| *c == b'\n') {
        if let Some(i) = line.iter().rposition(|c| *c == b'/') {
            return util::join(&[&p[..from], &p[from + i + 1..]]);
        }
        from += line.len();
    }
    p.to_vec()
}

// ------------------------------------------------------------------ results

/// The counts of one file's new lines.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Turns {
    pub prompts: usize,
    pub tool_batches: usize,
    pub tool_calls: usize,
    pub classes: BTreeMap<Vec<u8>, usize>,
    pub errors: BTreeMap<Vec<u8>, usize>,
    pub answered: usize,
    pub rejected: usize,
    pub timed_out: usize,
    pub plugin_origin_rows: usize,
    pub continues: usize,
    pub handoff_turns: usize,
    pub outward: BTreeMap<Vec<u8>, usize>,
    pub nudges: usize,
    pub task_status: usize,
}

impl Turns {
    pub fn value(&self) -> Val {
        let table = |m: &BTreeMap<Vec<u8>, usize>| {
            Val::Map(m.iter().map(|(k, n)| (PStr::bytes(k), len(*n))).collect())
        };
        jsonc::map(vec![
            ("prompts", len(self.prompts)),
            ("tool_batches", len(self.tool_batches)),
            ("tool_calls", len(self.tool_calls)),
            ("classes", table(&self.classes)),
            ("errors", table(&self.errors)),
            (
                "askq",
                jsonc::map(vec![
                    ("answered", len(self.answered)),
                    ("rejected", len(self.rejected)),
                    ("timed_out", len(self.timed_out)),
                ]),
            ),
            ("plugin_origin_rows", len(self.plugin_origin_rows)),
            ("continues", len(self.continues)),
            ("handoff_turns", len(self.handoff_turns)),
            ("outward", table(&self.outward)),
            ("nudges", len(self.nudges)),
            ("task_status", len(self.task_status)),
        ])
    }
}

/// One file's sweep.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileRes {
    pub file: Vec<u8>,
    pub actor: Vec<u8>,
    /// Objects with `k`, the event's name, and its fields.
    pub events: Vec<Val>,
    pub boundaries: Vec<Val>,
    pub handoff_turn: Vec<Val>,
    pub after_gap: Vec<Val>,
    pub turns: Turns,
    pub bad_lines: usize,
    pub oversize_lines: usize,
    /// Lines are left; `time_cut`: for want of time.
    pub partial: bool,
    pub time_cut: bool,
    pub restarted: bool,
    pub unreadable: bool,
    /// Where it read; None when the file was not read.
    pub span: Option<(u64, u64)>,
}

impl FileRes {
    pub fn bytes(&self) -> u64 {
        self.span.map_or(0, |(from, to)| to - from)
    }

    fn event(&mut self, k: &str, mut fields: Vec<(&str, Val)>) {
        fields.push(("k", jsonc::s(k)));
        self.events.push(jsonc::map(fields));
    }

    /// The boundaries with this uuid (null and the empty one are the same).
    fn of_uuid(&mut self, uuid: Vec<u8>) -> impl Iterator<Item = &mut Val> {
        let own = move |b: &&mut Val| io::word_at(b, "uuid") == uuid;
        self.boundaries.iter_mut().filter(own)
    }

    /// sweep.pm `rows_for`: the file's `sweep` rows' fields; none when nothing was read. Boundaries go on
    /// in another row (`part`) before one gets too long.
    pub fn rows(&self) -> Vec<Val> {
        if self.bytes() == 0 && !self.restarted && !self.unreadable {
            return Vec::new();
        }
        let at = |v: Option<u64>| v.map_or(Val::Null, |n| len(n as usize));
        let mut base = vec![
            ("file", bytes(&self.file)),
            ("actor", bytes(&self.actor)),
            ("from_off", at(self.span.map(|s| s.0))),
            ("to_off", at(self.span.map(|s| s.1))),
            ("partial", Val::Bool(self.partial)),
            ("restarted", Val::Bool(self.restarted)),
            ("bad_lines", len(self.bad_lines)),
            ("oversize_lines", len(self.oversize_lines)),
        ];
        if !self.handoff_turn.is_empty() {
            base.push(("handoff_turn", Val::Arr(self.handoff_turn.clone())));
        }
        let row = |cur: &[Val], first: bool| {
            let mut kv = base.clone();
            kv.push(("boundaries", Val::Arr(cur.to_vec())));
            if first {
                kv.push(("turns", self.turns.value()));
            }
            jsonc::map(kv)
        };
        let (mut out, mut cur) = (Vec::new(), Vec::new());
        for b in &self.boundaries {
            let mut b = b.clone();
            for k in ["ts_epoch", "actor", "file"] {
                io::delete(&mut b, k);
            }
            cur.push(b);
            let first = out.is_empty();
            if cur.len() > 1 && io::encode(&row(&cur, first)).len() > ROW_BYTES {
                let last = cur.split_off(cur.len() - 1);
                out.push(row(&cur, first));
                cur = last;
            }
        }
        if !cur.is_empty() || out.is_empty() {
            out.push(row(&cur, out.is_empty()));
        }
        if out.len() > 1 {
            for (i, r) in out.iter_mut().enumerate() {
                set(r, "part", len(i + 1));
            }
        }
        out
    }
}

// ------------------------------------------------------------------ files

/// sweep.pm `subagent_files`: `<transcript minus .jsonl>/subagents/agent-*.jsonl`.
fn subagent_files(main: &[u8]) -> Vec<Vec<u8>> {
    let dir = util::join(&[main.strip_suffix(b".jsonl").unwrap_or(main), b"/subagents"]);
    let own = |f: &Vec<u8>| {
        let id = f
            .strip_prefix(b"agent-")
            .and_then(|f| f.strip_suffix(b".jsonl"));
        let part = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-');
        id.is_some_and(|id| !id.is_empty() && id.iter().all(part))
    };
    let l = util::list_dir(&dir).into_iter().filter(own);
    l.map(|f| util::join(&[&dir, b"/", &f])).collect()
}

/// sweep.pm `want_subagents`: a dispatch that is not the main session's.
fn want_subagents(ctx: &Ctx) -> bool {
    let dir = ctx.in_dir(b"dispatch");
    let l = util::list_dir(&dir);
    l.iter().filter(|f| f.ends_with(b".json")).any(|f| {
        let d = io::read_json_file(&util::join(&[&dir, b"/", f])).filter(util::is_hash);
        d.is_some_and(|d| known(&d, "agent_id").is_some() || io::word_at(&d, "actor") != b"main")
    })
}

/// sweep.pm `_file_has`.
fn file_has(path: &[u8], needle: &[u8]) -> bool {
    let Ok(mut f) = File::open(fs::path(path)) else {
        return false;
    };
    let (mut tail, mut read) = (Vec::new(), 0);
    loop {
        let from = tail.len();
        let n = (&mut f).take(1 << 20).read_to_end(&mut tail).unwrap_or(0);
        if n == 0 {
            return false;
        }
        debug_assert!(tail.len() == from + n);
        if io::find(&tail, needle).is_some() {
            return true;
        }
        tail.drain(..tail.len().saturating_sub(needle.len()));
        read += n as u64;
        if read > SEARCH_MAX {
            return false;
        }
    }
}

/// sweep.pm `_skip_to_newline`: the place after the next newline.
fn skip_to_newline(f: &mut File, at: u64) -> Option<u64> {
    f.seek(SeekFrom::Start(at)).ok()?;
    let mut p = at;
    let mut buf = vec![0; 1 << 20];
    loop {
        let n = f.read(&mut buf).ok().filter(|n| *n > 0)?;
        if let Some(i) = buf[..n].iter().position(|c| *c == b'\n') {
            return Some(p + i as u64 + 1);
        }
        p += n as u64;
    }
}

fn new_carry() -> Val {
    jsonc::map(vec![
        ("line", int(0)),
        ("prompts", int(0)),
        ("b_seq", int(0)),
        ("rapid_run", int(0)),
        ("seen_b", Val::Arr(Vec::new())),
    ])
}

/// What a scan reads with, the same for each file of a run.
struct Scan<'a> {
    reader: Reader<'a>,
    ctx: &'a Ctx,
    idle: IdlePrefixes,
    soft: Instant,
}

/// Which file, and as whom.
struct Which<'a> {
    path: &'a [u8],
    actor: &'a [u8],
    is_main: bool,
}

impl Scan<'_> {
    /// sweep.pm `scan_file`: the file's new lines, at most `budget` bytes; `state` moves on with it.
    fn file(&mut self, w: &Which, state: &mut Val, budget: u64) -> FileRes {
        let mut res = FileRes {
            file: base_name(w.path),
            actor: w.actor.to_vec(),
            ..FileRes::default()
        };
        let ino = fs::dev_ino(w.path).and_then(|k| Some(k.split_once(':')?.1.to_string()));
        let open = File::open(fs::path(w.path)).ok();
        let size = open.as_ref().and_then(|f| Some(f.metadata().ok()?.len()));
        let (Some(ino), Some(mut f), Some(size)) = (ino, open, size) else {
            res.unreadable = true;
            return res;
        };
        let own = state.get("carry").filter(|c| util::is_hash(c)).cloned();
        let mut carry = own.unwrap_or_else(new_carry);
        let mut off = number(state, "offset").max(0.0) as u64;
        let mut skip_until = None;
        let path = known(state, "path");
        let same = path.is_some() && io::word_at(state, "path") == w.path;
        if !same || io::word_at(state, "inode") != ino.as_bytes() || size < off {
            if path.is_some() {
                res.restarted = true;
                let last = known(state, "last_uuid").map(io::text_of);
                skip_until = last.filter(|l| file_has(w.path, l));
                let mut fresh = new_carry();
                if let Some(s @ Val::Arr(_)) = carry.get("seen_b") {
                    set(&mut fresh, "seen_b", s.clone());
                }
                if let Some(u) = carry.get("ht_used").filter(|u| util::is_hash(u)) {
                    set(&mut fresh, "ht_used", u.clone());
                }
                carry = fresh;
            }
            off = 0;
            set(&mut carry, "line", int(0));
        }
        let stem = res
            .file
            .strip_suffix(b".jsonl")
            .unwrap_or(&res.file)
            .to_vec();
        let mut chunk = Vec::new();
        if f.seek(SeekFrom::Start(off)).is_ok() {
            // what came before an error counts
            let _ = (&mut f)
                .take((size - off).min(budget))
                .read_to_end(&mut chunk);
        }
        let mut consumed = 0;
        let mut last_uuid = copy_of(state, "last_uuid");
        let mut line_no = whole(&carry, "line");
        let (mut pos, mut n) = (0, 0_usize);
        while pos < chunk.len() {
            // before the next line, so that every line taken has been read
            if n > 0 && n.is_multiple_of(200) && Instant::now() > self.soft {
                res.partial = true;
                res.time_cut = true;
                break;
            }
            let Some(nl) = chunk[pos..].iter().position(|c| *c == b'\n') else {
                if pos == 0
                    && chunk.len() as u64 == budget
                    && let Some(to) = skip_to_newline(&mut f, off + chunk.len() as u64)
                {
                    consumed = to - off;
                    line_no += 1;
                    res.oversize_lines += 1;
                }
                break;
            };
            let line = &chunk[pos..pos + nl];
            pos += nl + 1;
            consumed = pos as u64;
            line_no += 1;
            n += 1;
            if line.iter().all(|c| io::space(*c)) {
                continue;
            }
            if let Some(uuid) = &skip_until {
                let hit = io::find(line, uuid).is_some()
                    && io::decode(line).is_some_and(|r| {
                        known(&r, "uuid").is_some_and(|u| io::text_of(u) == *uuid)
                    });
                if hit {
                    skip_until = None;
                }
                continue;
            }
            if line.len() > MAX_LINE {
                res.oversize_lines += 1;
                continue;
            }
            let Some(r) = io::decode(line).filter(util::is_hash) else {
                res.bad_lines += 1;
                continue;
            };
            let facts = self.reader.classify(&r);
            if facts.uuid.defined() {
                last_uuid = facts.uuid.0.clone();
            }
            // the first native idle notice after a main boundary marks that boundary
            if w.is_main && on(&carry, "ni_b") && facts.kind != Kind::Boundary {
                self.idle_notice(&r, &mut res, &mut carry);
            }
            set(&mut carry, "line", int(line_no));
            let ctx = self.ctx;
            let mut one = Step {
                res: &mut res,
                c: &mut carry,
                ctx,
                is_main: w.is_main,
                stem: &stem,
                line: line_no,
            };
            one.row(&facts);
        }
        set(&mut carry, "line", int(line_no));
        res.span = Some((off, off + consumed));
        res.partial |= off + consumed < size;
        if let Some(Val::Arr(seen)) = io::get_mut(&mut carry, "seen_b") {
            seen.drain(..seen.len().saturating_sub(SEEN_CAP));
        }
        let ino = ino.parse::<u64>().map_or_else(
            |_| jsonc::s(&ino),
            |n| Val::Num(i64::try_from(n).map_or(Num::Uv(n), Num::Iv)),
        );
        *state = jsonc::map(vec![
            ("path", bytes(w.path)),
            ("inode", ino),
            ("size", len(size as usize)),
            ("offset", len((off + consumed) as usize)),
            ("last_uuid", last_uuid),
            ("carry", carry),
            ("session", copy_of(state, "session")),
        ]);
        res
    }

    /// sweep.pm `idle_notice` and what follows from it.
    fn idle_notice(&self, r: &Val, res: &mut FileRes, c: &mut Val) {
        if io::word_at(r, "type") != b"system" {
            return;
        }
        let text = util::plain_at(r, "content");
        let Some(k) = text.and_then(|t| self.idle.of_text(&t)) else {
            return;
        };
        let uuid = io::word_at(c, "ni_b");
        for b in res.of_uuid(uuid.clone()) {
            set(b, "idle_notice", jsonc::s(k));
        }
        if let Some(last) = inner(c, "last_main_b")
            && io::word_at(last, "uuid") == uuid
        {
            set(last, "idle_notice", jsonc::s(k));
        }
        io::delete(c, "ni_b");
    }
}

// ------------------------------------------------------------------ one row

/// sweep.pm `_analyze`: a row moves the file's counts, events and carry on.
struct Step<'a> {
    res: &'a mut FileRes,
    c: &'a mut Val,
    ctx: &'a Ctx,
    is_main: bool,
    stem: &'a [u8],
    line: i64,
}

impl Step<'_> {
    fn row(&mut self, f: &Facts) {
        let foreign = f.sid.defined() && f.sid.text() != self.stem;
        self.canary(foreign);
        if f.kind == Kind::Boundary {
            self.boundary(f, foreign);
            return;
        }
        if self.after_boundary(f) || !self.is_main {
            return;
        }
        match f.kind {
            // a prompt the owner queued while a turn ran consents as a typed one does
            Kind::Attachment => self.consent(f.person),
            Kind::Prompt | Kind::Continue | Kind::PluginPrompt => self.prompt(f),
            Kind::Nudge => {
                self.res.turns.nudges += 1;
                set(self.c, "nudge_since_b", int(1));
                let last = jsonc::map(vec![
                    ("prompts_at", copy_of(self.c, "prompts")),
                    ("b_seq", copy_of(self.c, "b_seq")),
                    ("line", int(self.line)),
                ]);
                set(self.c, "last_nudge", last);
                self.event("nudge", f, vec![]);
            }
            Kind::Assistant => self.assistant(f),
            Kind::ToolResult => self.results(f),
            Kind::ApiError => {
                let class = util::join(&[b"api-", f.error_class.as_bytes()]);
                *self.res.turns.errors.entry(class).or_default() += 1;
                self.event("api_error", f, vec![("class", jsonc::s(f.error_class))]);
            }
            Kind::TaskStatus => {
                self.res.turns.task_status += 1;
                let id = util::plain(&f.task_id.0);
                if let (Some(id), Some(_)) = (id, util::plain(&f.task_type.0)) {
                    put(self.c, "task_types", &id.b, f.task_type.0.clone());
                }
            }
            Kind::Boundary | Kind::HookContext | Kind::Summary | Kind::Meta | Kind::Other => {}
        }
    }

    /// An event at this row's line and time.
    fn event(&mut self, k: &str, f: &Facts, mut fields: Vec<(&str, Val)>) {
        fields.push(("line", int(self.line)));
        fields.push(("ts", time(f.ts)));
        self.res.event(k, fields);
    }

    /// A row of another session after a main boundary, told once.
    fn canary(&mut self, foreign: bool) {
        if !self.is_main || !foreign {
            return;
        }
        let Some(b) = inner(self.c, "cur_b").filter(|b| !on(b, "sid_bad")) else {
            return;
        };
        set(b, "sid_bad", int(1));
        let (uuid, word) = (copy_of(b, "uuid"), io::word_at(b, "uuid"));
        let fields = vec![("b_uuid", uuid), ("line", int(self.line))];
        self.res.event("sid_mismatch", fields);
        for b in self.res.of_uuid(word) {
            set(b, "sid_canary", Val::Bool(false));
        }
    }

    fn boundary(&mut self, f: &Facts, foreign: bool) {
        let c = &mut *self.c;
        if f.uuid.defined() {
            let uuid = f.uuid.text();
            match io::get_mut(c, "seen_b") {
                Some(Val::Arr(seen)) => {
                    if seen.iter().any(|s| io::text_of(s) == uuid) {
                        return;
                    }
                    seen.push(f.uuid.0.clone());
                }
                _ => set(c, "seen_b", Val::Arr(vec![f.uuid.0.clone()])),
            }
        }
        let auto = f.trigger.defined() && f.trigger.text() == b"auto";
        let answered = known(c, "last_assistant_ts").map(io::number);
        let detail = if f.precomputed {
            Some("precompute-installed")
        } else if auto {
            let stop = known(c, "last_stop_ts").map(io::number);
            let stopped = stop.zip(answered).is_some_and(|(s, a)| s >= a);
            let working = match &io::word_at(c, "last_rel")[..] {
                b"prompt" => None,
                b"tool_result" => Some(true),
                b"assistant" => Some(!on(c, "last_text_only")),
                _ => Some(false),
            };
            match working {
                None => Some("auto-turnstart"),
                Some(true) if !stopped => Some("auto-midturn"),
                _ => None,
            }
        } else {
            None
        };
        let warm = f.ts.zip(answered).map(|(t, a)| rounded(t - a));
        let counted = self.is_main && !f.precomputed;
        let (mut turns, mut refill) = (None, None);
        if counted && let Some(prev) = c.get("prev_b").filter(|p| util::is_hash(p)) {
            let n = whole(c, "prompts") - whole(prev, "prompts_at");
            turns = Some(n);
            if n > 0
                && f.pre.defined()
                && let Some(post) = known(prev, "post")
            {
                let grew = io::number(&f.pre.0) - io::number(post);
                refill = Some(int((grew / n as f64).trunc() as i64));
            }
        }
        if counted {
            let rapid = turns.is_some_and(|n| n < 3);
            let run = if rapid { whole(c, "rapid_run") + 1 } else { 0 };
            set(c, "rapid_run", int(run));
        }
        let seq = whole(c, "b_seq") + 1;
        set(c, "b_seq", int(seq));
        let nudged = on(c, "nudge_since_b");
        let rapid = if counted {
            copy_of(c, "rapid_run")
        } else {
            Val::Null
        };
        let or_null = |v: Option<Val>| v.unwrap_or(Val::Null);
        let b = jsonc::map(vec![
            ("line", int(self.line)),
            ("uuid", f.uuid.0.clone()),
            ("ts", or_null(f.ts.map(|t| jsonc::s(&io::iso(t))))),
            ("ts_epoch", time(f.ts)),
            ("seq", int(seq)),
            ("trigger", f.trigger.0.clone()),
            ("boundary_trigger", f.trigger.0.clone()),
            ("trigger_detail", jsonc::opt_str(detail)),
            ("pre", f.pre.0.clone()),
            ("post", f.post.0.clone()),
            ("duration_ms", f.duration_ms.0.clone()),
            ("precomputed", Val::Bool(f.precomputed)),
            ("dropped", f.dropped.0.clone()),
            ("preserved_segment", Val::Bool(f.preserved_segment)),
            ("summary_line", Val::Null),
            ("summary_flags", Val::Null),
            ("version", f.version.0.clone()),
            ("sid_canary", Val::Bool(!(self.is_main && foreign))),
            ("warm_gap_s", or_null(warm)),
            ("turns_since_prev", or_null(turns.map(int))),
            ("refill_per_turn", or_null(refill)),
            ("rapid_refill_run", rapid),
            ("nudge_driven", Val::Bool(nudged)),
            ("actor", bytes(&self.res.actor)),
            ("file", bytes(&self.res.file)),
        ]);
        let place = self.res.boundaries.len();
        self.res.boundaries.push(b);
        self.event("boundary", f, vec![("b", len(place))]);
        let c = &mut *self.c;
        let uuid = || f.uuid.0.clone();
        let cur = vec![
            ("uuid", uuid()),
            ("rows_left", int(50)),
            ("pending", int(1)),
        ];
        set(c, "cur_b", jsonc::map(cur));
        set(c, "nudge_since_b", int(0));
        if counted {
            let prev = vec![
                ("prompts_at", copy_of(c, "prompts")),
                ("post", f.post.0.clone()),
                ("uuid", uuid()),
            ];
            set(c, "prev_b", jsonc::map(prev));
            let last = vec![
                ("uuid", uuid()),
                ("nudged", int(i64::from(nudged))),
                ("ts", time(f.ts)),
            ];
            set(c, "last_main_b", jsonc::map(last));
        }
        if self.is_main {
            set(c, "ni_b", uuid());
        } else {
            io::delete(c, "ni_b");
        }
        let win = window("boundary", f, self.line, None);
        set(c, "win", win);
        if self.is_main {
            let prog = vec![("uuid", uuid()), ("batches", int(0)), ("done", int(0))];
            set(c, "prog", jsonc::map(prog));
        }
        set(c, "last_nudge", Val::Null);
    }

    /// The summary row of the boundary under way, looked for in the 50 rows after it: whether this is it.
    fn after_boundary(&mut self, f: &Facts) -> bool {
        let Some(b) = inner(self.c, "cur_b").filter(|b| on(b, "pending")) else {
            return false;
        };
        if f.kind == Kind::Summary {
            set(b, "pending", int(0));
            let uuid = io::word_at(b, "uuid");
            for b in self.res.of_uuid(uuid) {
                set(b, "summary_line", int(self.line));
                let flags = vec![
                    ("compact_summary", Val::Bool(f.is_compact_summary)),
                    ("visible_only", Val::Bool(f.visible_only)),
                ];
                set(b, "summary_flags", jsonc::map(flags));
            }
            return true;
        }
        let left = whole(b, "rows_left") - 1;
        set(b, "rows_left", int(left));
        if left <= 0 {
            set(b, "pending", int(0));
        }
        false
    }

    /// Only the owner's own typing consents.
    fn consent(&mut self, person: bool) {
        if person && let Some(w) = inner(self.c, "win") {
            set(w, "consent", int(1));
        }
    }

    /// A row that starts a turn. A plugin's row that an open handoff-turn record fits is that turn's
    /// submit and no continue; one that reads as such a submit whose record is gone is none either.
    fn prompt(&mut self, f: &Facts) {
        let mut ht = None;
        let mut k = f.kind;
        if k == Kind::Continue {
            if !on(self.c, "ht_used") {
                set(self.c, "ht_used", Val::Map(Vec::new()));
            }
            let used = self.c.get("ht_used").unwrap_or(&Val::Null);
            ht = self
                .ctx
                .handoffs()
                .submit_for(f.ts, |h| on(used, h))
                .map(|r| r.ht.clone());
            if let Some(ht) = &ht {
                put(self.c, "ht_used", ht.as_bytes(), int(1));
            } else if f.ht_submit {
                k = Kind::PluginPrompt;
            }
        }
        let prompts = whole(self.c, "prompts") + 1;
        set(self.c, "prompts", int(prompts));
        set(self.c, "last_rel", jsonc::s("prompt"));
        if let Some(p) = inner(self.c, "prog").filter(|p| !on(p, "done")) {
            set(p, "done", int(1));
        }
        self.res.turns.prompts += 1;
        let uuid = ("uuid", f.uuid.0.clone());
        if k == Kind::Prompt {
            if f.resume_invocation {
                set(
                    self.c,
                    "win",
                    window("resume", f, self.line, Some(f.resume_args)),
                );
                self.event("resume_invocation", f, vec![uuid]);
            } else {
                self.consent(f.person);
            }
        } else {
            self.res.turns.plugin_origin_rows += 1;
            if let Some(ht) = ht {
                self.res.turns.handoff_turns += 1;
                let turn = vec![("ht", jsonc::s(&ht)), ("line", int(self.line))];
                self.res.handoff_turn.push(jsonc::map(turn));
                self.event("handoff_turn", f, vec![uuid, ("ht", jsonc::s(&ht))]);
            } else if k == Kind::Continue {
                self.res.turns.continues += 1;
                let none = Val::Null;
                let last = self.c.get("last_main_b").unwrap_or(&none);
                let mut fields = vec![
                    uuid,
                    ("b_uuid", copy_of(last, "uuid")),
                    ("b_nudged", int(i64::from(on(last, "nudged")))),
                    ("b_ts", copy_of(last, "ts")),
                    ("b_idle_notice", copy_of(last, "idle_notice")),
                ];
                fields.extend(f.op.as_ref().map(|op| ("op", bytes(op))));
                self.event("continue", f, fields);
            }
        }
        let seq = number(self.c, "b_seq");
        if let Some(n) = inner(self.c, "last_nudge").filter(|n| {
            !on(n, "done") && prompts - whole(n, "prompts_at") > 2 && number(n, "b_seq") == seq
        }) {
            set(n, "done", int(1));
            let fields = vec![("line", copy_of(n, "line")), ("ts", time(f.ts))];
            self.res.event("nudge_unresolved", fields);
        }
    }

    fn assistant(&mut self, f: &Facts) {
        self.after_gap(f);
        if f.ts.is_some() {
            set(self.c, "last_assistant_ts", time(f.ts));
        }
        set(self.c, "last_rel", jsonc::s("assistant"));
        set(self.c, "last_text_only", int(i64::from(f.text_only)));
        if f.calls.is_empty() {
            return;
        }
        self.res.turns.tool_batches += 1;
        for call in &f.calls {
            self.call(f, call);
        }
        let progress = f.calls.iter().any(|c| c.progress && !c.heal);
        let Some(p) = inner(self.c, "prog").filter(|p| !on(p, "done")) else {
            return;
        };
        let batches = whole(p, "batches") + 1;
        set(p, "batches", int(batches));
        if progress {
            set(p, "done", int(1));
        } else if batches > 6 && !on(p, "flagged") {
            set(p, "flagged", int(1));
            let fields = vec![("b_uuid", copy_of(p, "uuid")), ("batches", int(batches))];
            self.event("slow_progress", f, fields);
        }
    }

    fn call(&mut self, f: &Facts, call: &Call) {
        let t = &mut self.res.turns;
        t.tool_calls += 1;
        let class = if call.mcp { b"mcp" } else { &call.name[..] };
        *t.classes.entry(class.to_vec()).or_default() += 1;
        for o in &call.outward {
            *t.outward.entry(o.clone()).or_default() += 1;
        }
        if call.ask && call.id.defined() {
            put(self.c, "asks", &call.id.text(), int(1));
        }
        if call.heal {
            self.event("heal_call", f, vec![("name", bytes(&call.name))]);
        }
        let Some(w) = inner(self.c, "win").filter(|w| whole(w, "calls") < 10) else {
            return;
        };
        let no = whole(w, "calls") + 1;
        set(w, "calls", int(no));
        let w = w.clone();
        if !on(&w, "consent") {
            for class in &call.outward {
                let mut fields = vec![
                    ("class", bytes(class)),
                    ("call_no", int(no)),
                    ("win_kind", copy_of(&w, "kind")),
                    ("win_uuid", copy_of(&w, "uuid")),
                    ("win_line", copy_of(&w, "line")),
                    ("win_ts", copy_of(&w, "ts")),
                    ("args", int(i64::from(on(&w, "args")))),
                ];
                if call.protected {
                    fields.push(("protected", int(1)));
                }
                if !call.push_to.is_empty() {
                    let to = call.push_to.iter().map(|t| jsonc::s(t)).collect();
                    fields.push(("push_to", Val::Arr(to)));
                }
                self.event("outward", f, fields);
            }
        }
        if io::word_at(&w, "kind") == b"boundary"
            && let Some(id) = &call.stop_id
        {
            let fields = vec![("stop_id", bytes(id)), ("win_uuid", copy_of(&w, "uuid"))];
            self.event("taskstop", f, fields);
        }
    }

    fn results(&mut self, f: &Facts) {
        set(self.c, "last_rel", jsonc::s("tool_result"));
        if let Some((task, run)) = &f.wf_task {
            put(self.c, "task_runs", task, bytes(run));
            if let Some(Val::Map(kv)) = io::get_mut(self.c, "task_runs")
                && kv.len() > 100
            {
                kv.sort_by(|a, b| a.0.b.cmp(&b.0.b));
                kv.drain(..kv.len() - 100);
            }
        }
        for r in &f.results {
            let t = &mut self.res.turns;
            if r.is_error {
                *t.errors.entry(b"tool".to_vec()).or_default() += 1;
            }
            if !r.id.defined() {
                continue;
            }
            let id = r.id.text();
            let Some(Val::Map(kv)) = io::get_mut(self.c, "asks") else {
                continue;
            };
            let Some(i) = kv.iter().position(|(k, _)| k.b == id) else {
                continue;
            };
            if !util::truthy(Some(&kv.remove(i).1)) {
                continue;
            }
            if r.timed_out {
                t.timed_out += 1;
            } else if r.is_error {
                t.rejected += 1;
            } else {
                t.answered += 1;
            }
        }
    }

    /// sweep.pm `_after_gap`: the first main answer after a pause of five minutes or more, with its cache
    /// tokens (keep-warm statistics). A line of the same answer only moves the last answer's time.
    fn after_gap(&mut self, f: &Facts) {
        let (Some(u), Some(ts), false) = (f.usage, f.ts, f.side) else {
            return;
        };
        if u.read == 0 && u.creation == 0 && u.input == 0 {
            return;
        }
        let prev = known(self.c, "resp_ts").map(io::number);
        let last = known(self.c, "resp_id").map(io::text_of);
        if f.msg_id.is_some() && f.msg_id == last {
            if prev.is_none_or(|p| ts > p) {
                set(self.c, "resp_ts", time(f.ts));
            }
            return;
        }
        let id = f.msg_id.as_ref().map_or(Val::Null, |id| bytes(id));
        set(self.c, "resp_id", id);
        set(self.c, "resp_ts", time(f.ts));
        let Some(gap) = prev.map(|p| ts - p).filter(|g| *g >= GAP_MIN_S) else {
            return;
        };
        if self.res.after_gap.len() >= AFTER_GAP_CAP {
            return;
        }
        let total = u.read + u.creation;
        let result = match total {
            0 => "none",
            t if u.read as f64 / t as f64 >= 0.5 => "hit",
            _ => "miss",
        };
        let mut fields = vec![
            ("resp_ts", jsonc::s(&io::iso(ts))),
            ("gap_s", rounded(gap)),
            ("result", jsonc::s(result)),
            ("cache_read", int(u.read)),
            ("cache_creation", int(u.creation)),
            ("input", int(u.input)),
            ("miss_reason", jsonc::s(f.miss_reason)),
        ];
        fields.extend(f.missed_tokens.map(|n| ("missed_tokens", int(n))));
        self.res.after_gap.push(jsonc::map(fields));
    }
}

/// The calls after a boundary or a resume, in which an outward one wants the owner's word.
fn window(kind: &str, f: &Facts, line: i64, args: Option<bool>) -> Val {
    let mut w = vec![
        ("kind", jsonc::s(kind)),
        ("uuid", f.uuid.0.clone()),
        ("line", int(line)),
        ("ts", time(f.ts)),
        ("calls", int(0)),
        ("consent", int(0)),
    ];
    w.extend(args.map(|a| ("args", int(i64::from(a)))));
    jsonc::map(w)
}

// ------------------------------------------------------------------ a run

/// A run over the session's transcripts. Its offsets are kept by [`Run::finish`] alone: a run dropped
/// (sweep.pm `abandon`) leaves none, and the next Stop reads the same lines again.
pub struct Run {
    /// The main transcript's first.
    pub files: Vec<FileRes>,
    /// The main file's state: `carry` and the rules' `session`.
    pub state: Val,
    file: File,
    subs: Vec<(File, Val)>,
}

/// sweep.pm `run`'s answer.
pub enum Swept {
    /// The payload names no transcript.
    None,
    /// Another Stop holds the state file, or it cannot be made.
    Busy,
    Run(Box<Run>),
}

impl Run {
    /// sweep.pm `finish`: every file's offsets, the subagents' first.
    pub fn finish(mut self) {
        for (mut f, state) in self.subs.drain(..) {
            save_state(&mut f, &state);
        }
        save_state(&mut self.file, &self.state);
    }
}

/// The subagents' locks are let go before the main file's, kept or not: a Stop that gets the main one must
/// not find a subagent's still held.
impl Drop for Run {
    fn drop(&mut self) {
        self.subs.clear();
    }
}

/// sweep.pm `run`: the main transcript, then, after a dispatch that is not the main session's, the
/// subagents' while bytes and time are left.
pub fn run(ctx: &Ctx, rc: &mut RunCtx, spec: &Spec, soft: Instant) -> Swept {
    let idle = IdlePrefixes::load(&rc.ctx);
    let guard = Guard::of_run(spec, rc, &ctx.settings.protected_branches);
    run_with(ctx, guard, idle, spec, soft, RUN_BYTES)
}

/// [`run`] with the parts of the run context it asks for.
pub fn run_with(
    ctx: &Ctx,
    guard: Guard,
    idle: IdlePrefixes,
    spec: &Spec,
    soft: Instant,
    mut budget: u64,
) -> Swept {
    let main = io::text_at(&ctx.payload, "transcript_path").filter(|p| !p.is_empty());
    let Some(main) = main else {
        return Swept::None;
    };
    let Some(mut file) = io::open_locked(&off_path(ctx, &main)) else {
        return Swept::Busy;
    };
    let mut state = load_state(&mut file);
    let mut scan = Scan {
        reader: Reader::new(&ctx.brand, spec.classes("outward_classes"), guard),
        ctx,
        idle,
        soft,
    };
    let which = Which {
        path: &main,
        actor: b"main",
        is_main: true,
    };
    let r = scan.file(&which, &mut state, budget);
    budget = budget.saturating_sub(r.bytes());
    let whole = !r.partial;
    let mut files = vec![r];
    let mut subs = Vec::new();
    if whole && budget > 0 && want_subagents(ctx) {
        for path in subagent_files(&main) {
            if budget == 0 || Instant::now() > soft {
                break;
            }
            let Some(mut f) = io::open_locked(&off_path(ctx, &path)) else {
                continue;
            };
            let mut state = load_state(&mut f);
            let name = base_name(&path);
            let id = name.strip_prefix(b"agent-").unwrap_or(&name);
            let which = Which {
                path: &path,
                actor: id.strip_suffix(b".jsonl").unwrap_or(id),
                is_main: false,
            };
            let r = scan.file(&which, &mut state, budget);
            budget = budget.saturating_sub(r.bytes());
            subs.push((f, state));
            files.push(r);
        }
    }
    Swept::Run(Box::new(Run {
        files,
        state,
        file,
        subs,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plat::fs;

    /// Whoever gets the main file's lock finds no subagent's held, whether the run is kept or dropped. A
    /// child that another test forks holds every open file until its exec, so a round now and then says
    /// nothing; with the main lock let go first most rounds fail on a quiet machine.
    #[test]
    fn the_main_lock_is_the_last_to_go() {
        let d = std::env::temp_dir().join(format!("store-run-locks-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let at = |n: &str| fs::os_text(d.join(n).as_os_str());
        let open = |n: &str| {
            let mut tries = std::iter::repeat_with(|| {
                std::thread::sleep(std::time::Duration::from_millis(2));
                io::open_locked(&at(n))
            });
            tries.by_ref().take(2000).flatten().next().unwrap()
        };
        let mut held = 0;
        for round in 0..20 {
            let run = Run {
                files: Vec::new(),
                state: Val::Map(Vec::new()),
                file: open("main"),
                subs: (0..60)
                    .map(|i| (open(&format!("sub{i}")), Val::Null))
                    .collect(),
            };
            let main = std::fs::File::open(d.join("main")).unwrap();
            let last = std::fs::File::open(d.join("sub59")).unwrap();
            let next = std::thread::spawn(move || {
                main.lock().unwrap();
                last.try_lock().is_ok()
            });
            if round % 5 == 0 {
                run.finish();
            } else {
                drop(run);
            }
            held += u32::from(!next.join().unwrap());
        }
        assert!(held < 5, "{held} of 20");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
