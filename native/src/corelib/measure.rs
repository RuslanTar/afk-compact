//! measure: the facts measured by code (plugin/helper/lib/measure.pm): the block of `measure
//! --compact`, its one-line and facts forms, and the checkpoint's measured block. The order of the
//! lines, and why the cap cuts them from the end, is told at measure.pm's top.

use super::git::{self, Measure, Status};
use super::gsd::{self, Ask, Hash, Session, caps, cat, every, hit, join, list_of, lit, object, rx};
use super::hook::limit::{self, Timed};
use super::queue::{self, Lane};
use super::rc::{RunCtx, number};
use super::{copies, plugver, sidecar, util};
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use crate::timefmt;

/// The block's size in bytes.
pub const MAX: usize = 3000;
/// The budget of a call that names none, in ms.
const BUDGET_MS: i64 = 7000;
const CUT_LABELS_MAX: usize = 160;
const BRIEF_MAX: usize = 600;

/// The current folder, as Perl's Cwd::getcwd gives it.
pub fn here() -> Option<Vec<u8>> {
    let dir = std::env::current_dir().ok()?;
    Some(fs::os_text(dir.as_os_str()))
}

/// measure::shown: every time in a text printed for the model goes to `<watch>/<sid>/stamps.log`, so
/// that the watcher knows it for a measured one. Never fails its caller.
pub fn shown(rc: &RunCtx, text: &PStr) {
    let (Some(watch), Some(sid)) = (rc.watch(), rc.sid().filter(|s| !s.is_empty())) else {
        return;
    };
    let re = rx!(
        r"(?<![0-9])([0-9]{4}-[0-9]{2}-[0-9]{2})[ T]([0-9]{2}:[0-9]{2})(?::[0-9]{2}(?:\.[0-9]+)?)? ?(Z|[+-][0-9]{2}:?[0-9]{2})(?![0-9])"
    );
    let mut l: Vec<String> = Vec::new();
    for m in every(re, text) {
        let part = |i: usize| String::from_utf8_lossy(&m.text(i).b).into_owned();
        let zone = match part(3).as_str() {
            "Z" => "+0000".to_string(),
            z => z.replace(':', ""),
        };
        let t = format!("{} {} {zone}", part(1), part(2));
        if !l.contains(&t) {
            l.push(t);
        }
    }
    if l.is_empty() {
        return;
    }
    let now = timefmt::iso(timefmt::now(), false);
    let rows: String = l.iter().map(|t| format!("{now}\t{t}\n")).collect();
    let file = util::join(&[watch, b"/", sid, b"/stamps.log"]);
    let _ = crate::lock::append(&file, rows.as_bytes());
}

fn own(b: &Option<Vec<u8>>, or: &str) -> PStr {
    b.as_deref().map_or_else(|| lit(or), PStr::bytes)
}

fn git_lines(g: &Measure) -> Vec<PStr> {
    let say = |l: &str| vec![PStr::ascii(l)];
    match g.status {
        Status::Timeout => return say("git: not measured (timeout)"),
        Status::Unavailable => return say("git: unavailable"),
        Status::NotGit => return say("git: not a repository"),
        Status::Ok => {}
    }
    // with no upstream, or one whose ref is gone, the commits not pushed are unknown
    let up = match g.upstream {
        "none" => "no upstream".to_string(),
        "gone" => "upstream gone".to_string(),
        _ => format!("ahead {} behind {}", g.ahead, g.behind),
    };
    let op =
        g.op.map_or(String::new(), |o| format!(" · {o} in progress"));
    let mut out = vec![cat!(
        "git: branch ",
        g.branch.clone().unwrap_or_else(|| lit("(detached)")),
        " · HEAD ",
        own(&g.head, "-"),
        " · ",
        g.count.to_string(),
        " changed · ",
        up,
        op
    )];
    out.extend(g.porcelain.iter().map(|l| cat!("  ", l)));
    if g.count > 20 {
        out.push(PStr::ascii(&format!("  (+{} more)", g.count - 20)));
    }
    out
}

/// When a sidecar slot was written.
fn slot_time(slot: &Val) -> String {
    let t = util::epoch_of(slot.get("ts"));
    timefmt::stamp(t.unwrap_or_else(timefmt::now))
}

fn task_line(t: &Val) -> PStr {
    cat!("  ", t.at("id"), " · ", t.at("type"), " · ", t.at("status"))
}

fn inflight_lines(slot: Option<&Val>) -> Result<Vec<PStr>, String> {
    let Some(slot) = slot else {
        return Ok(vec![PStr::ascii("In flight: not listed (no sidecar yet)")]);
    };
    let (tasks, crons) = (list_of(slot.at("tasks"))?, list_of(slot.at("crons"))?);
    let head = format!("In flight (sidecar {}):", slot_time(slot));
    if tasks.is_empty() && crons.is_empty() {
        return Ok(vec![PStr::ascii(&format!("{head} nothing listed"))]);
    }
    let mut out = vec![PStr::ascii(&head)];
    for t in tasks {
        let mut l = task_line(object(t)?);
        let path = t.at("output_path");
        if path.defined() {
            let there = fs::path(&path.text().b).exists();
            let end = if there { " (exists)" } else { " (missing)" };
            l = cat!(l, " · output ", path, end);
        }
        out.push(l);
    }
    out.extend(crons.iter().map(|c| cat!("  ", c, " · cron · scheduled")));
    Ok(out)
}

/// One file of this compaction's evidence.
#[derive(Clone, Debug, PartialEq)]
pub struct Evidence {
    pub origin: PStr,
    pub copy: Option<PStr>,
    pub status: PStr,
}

fn evidence_lines(rows: &[Evidence]) -> Vec<PStr> {
    let told = ["copied", "redacted", "dup", "ref-only"];
    let told = |r: &&Evidence| told.iter().any(|s| util::is(&r.status, s));
    let l: Vec<&Evidence> = rows.iter().filter(told).collect();
    if l.is_empty() {
        return Vec::new();
    }
    let mut out = vec![PStr::ascii("Evidence (automatic copies):")];
    for r in l.iter().take(8) {
        let copy = r
            .copy
            .as_ref()
            .map_or_else(|| lit("-"), |c| util::abbrev(&c.b));
        out.push(cat!("  ", r.origin, " → ", copy, " (", r.status, ")"));
    }
    if l.len() > 8 {
        out.push(PStr::ascii(&format!("  (+{} more)", l.len() - 8)));
    }
    out
}

/// measure::gsd_session: this session's GSD lines within `ms`.
pub fn gsd_session(
    rc: &RunCtx,
    cwd: Option<&[u8]>,
    worktree: Option<&[u8]>,
    transcript: Option<&[u8]>,
    ms: i64,
) -> Session {
    if ms < 100 {
        return Session::timeout();
    }
    let dir = rc.sid_dir().filter(|d| fs::path(d).is_dir());
    let ask = Ask {
        sid: rc.sid(),
        transcript,
        cwd,
        worktree,
        cache_dir: dir.as_deref(),
        budget_ms: Some(ms),
    };
    gsd::session(rc, &ask)
}

/// measure::cap: the lines from the top that fit in `max` bytes, then how many were cut; `named`: the
/// command a note that names them ends with.
pub fn cap(lines: &[PStr], max: usize, named: Option<&PStr>) -> PStr {
    let text = join("\n", lines);
    if text.b.len() <= max {
        return text;
    }
    let mut size = 0;
    let mut kept = 0;
    for (i, l) in lines.iter().enumerate() {
        let tag = format!("(+{} lines)", lines.len() - i);
        if size + l.b.len() + 1 + tag.len() > max {
            break;
        }
        kept += 1;
        size += l.b.len() + 1;
    }
    let note = match named {
        Some(cmd) => cut_note(lines, kept, cmd),
        None => PStr::ascii(&format!("(+{} lines)", lines.len() - kept)),
    };
    let mut all = lines[..kept].to_vec();
    all.push(note);
    join("\n", &all)
}

/// A line's label: the words before its first colon or parenthesis.
fn label(l: &PStr) -> Option<PStr> {
    let re = rx!(r"\A([A-Za-z][A-Za-z0-9 \/_.-]{0,40}?)\s*[:(]");
    caps(re, l)?.get(1)
}

/// measure::cut_note: the labels of the lines from `from` on, each once; an indented line takes the
/// label of the line it sits under.
fn cut_note(lines: &[PStr], from: usize, cmd: &PStr) -> PStr {
    let own = |l: &PStr| hit(rx!(r"\A\S"), l).then(|| label(l)).flatten();
    let mut under = lines[..from].iter().filter_map(own).next_back();
    let mut names: Vec<PStr> = Vec::new();
    for l in &lines[from..] {
        let x = own(l);
        let inner = under.clone().filter(|_| hit(rx!(r"\A\s"), l));
        let name = x.clone().or(inner).unwrap_or_else(|| lit("line"));
        under = x.or(under);
        if !names.iter().any(|n| util::eq(n, &name)) {
            names.push(name);
        }
    }
    let mut list = PStr::ascii("");
    for n in &names {
        let next = if list.b.is_empty() {
            n.clone()
        } else {
            cat!(list, ", ", n)
        };
        if util::length(&next) > CUT_LABELS_MAX {
            list = cat!(list, ", …");
            break;
        }
        list = next;
    }
    let n = lines.len() - from;
    let (what, it) = if n == 1 {
        ("line", "it")
    } else {
        ("lines", "them")
    };
    let head = format!("(+{n} {what} cut: ");
    cat!(head, list, "; `", cmd, "` prints ", it, ")")
}

/// The status of a sweep's row by the scan its MANIFEST.tsv names.
fn scan_status(scan: &PStr) -> Option<&'static str> {
    let all = [
        ("full", "copied"),
        ("redacted", "redacted"),
        ("excerpt", "redacted"),
        ("ref-only", "ref-only"),
        ("withheld", "withheld"),
    ];
    all.into_iter()
        .find(|(k, _)| util::is(scan, k))
        .map(|(_, v)| v)
}

/// measure::_sweep_rows: the rows of the sweep that claimed `swept/<nonce6>` for this nonce.
fn sweep_rows(sid_dir: &[u8], nonce: &[u8]) -> Option<Vec<Evidence>> {
    let claim = fs::read_file(&util::join(&[sid_dir, b"/swept/", &nonce[..6]]), None)?;
    let claim = PStr::bytes(&claim);
    let m = caps(rx!(r"^([0-9a-f]{8})?\t([^\n]+)"), &claim)?;
    let dest = m.text(2).b;
    if m.get(1).is_none_or(|n| n.b != nonce) || !fs::path(&dest).is_dir() {
        return None;
    }
    let list = fs::read_file(&util::join(&[&dest, b"/MANIFEST.tsv"]), None).unwrap_or_default();
    let list = util::text(&list);
    let mut rows = Vec::new();
    for l in util::split(&list.b, b'\n') {
        let f: Vec<PStr> = util::split(l, b'\t')
            .into_iter()
            .map(|f| PStr {
                b: f.to_vec(),
                utf8: list.utf8,
            })
            .collect();
        let Some(status) = f.get(7).and_then(scan_status) else {
            continue;
        };
        if !util::is(&f[0], "copy_path") {
            rows.push(Evidence {
                origin: f[1].clone(),
                copy: Some(f[0].clone()).filter(|c| !util::is(c, "-")),
                status: PStr::ascii(status),
            });
        }
    }
    Some(rows)
}

/// measure::_evidence_rows: of this compaction's checkpoint, else of its sweep; with no nonce, of this
/// session's newest checkpoint.
fn evidence_rows(sid_dir: &[u8], nonce: Option<&[u8]>) -> Result<Vec<Evidence>, String> {
    let dir = util::join(&[sid_dir, b"/checkpoint/"]);
    let files = match nonce {
        Some(n) => {
            let file = util::join(&[&dir, n, b".json"]);
            if !fs::path(&file).is_file() {
                return Ok(sweep_rows(sid_dir, n).unwrap_or_default());
            }
            vec![file]
        }
        None => {
            let names = util::list_dir(&dir).into_iter();
            let mut l: Vec<(i64, Vec<u8>)> = names
                .filter(|n| n.strip_suffix(b"\n").unwrap_or(n).ends_with(b".json"))
                .map(|n| util::join(&[&dir, &n]))
                .map(|p| {
                    let m = std::fs::metadata(fs::path(&p));
                    (m.map_or(0, |m| queue::mtime(&m)), p)
                })
                .collect();
            l.sort_by_key(|(t, _)| *t);
            l.into_iter().rev().map(|(_, p)| p).collect()
        }
    };
    let row = |r: &Val| {
        let r = object(r)?;
        Ok(Evidence {
            origin: r.at("origin").text(),
            copy: Some(r.at("copy")).filter(|c| c.defined()).map(Val::text),
            status: r.at("status").text(),
        })
    };
    for f in files {
        let raw = fs::read_file(&f, None).and_then(|raw| jsonc::decode(&raw).ok());
        if let Some(j) = raw.filter(util::is_hash) {
            let own = j.at("evidence_rows");
            let l = if matches!(own, Val::Arr(_)) {
                own
            } else {
                j.at("evidence_map")
            };
            return list_of(l)?.iter().map(row).collect();
        }
    }
    Ok(Vec::new())
}

/// What measure::compact is given: results its caller has already, and how to print.
#[derive(Default)]
pub struct Given<'a> {
    pub git: Option<Measure>,
    pub lane: Option<Lane>,
    pub worktree: Option<Vec<u8>>,
    pub gsd: Option<Session>,
    pub evidence: Option<Vec<Evidence>>,
    /// The summary's approvals, checked.
    pub approvals: Vec<PStr>,
    pub transcript: Option<&'a [u8]>,
    pub budget_ms: Option<i64>,
    pub max: Option<usize>,
    /// No cap.
    pub all: bool,
    /// The cap's note names what it cut.
    pub named: bool,
    /// No row.
    pub quiet: bool,
}

/// What is left of a budget, at most `cap`.
struct Budget(i64);

impl Budget {
    fn new(ms: Option<i64>) -> (i64, Budget) {
        let t0 = timefmt::clock_ms();
        (t0, Budget(t0 + ms.unwrap_or(BUDGET_MS)))
    }

    fn left(&self, cap: i64) -> i64 {
        limit::within(self.own(cap))
    }

    /// `left` without a session start's limit.
    fn own(&self, cap: i64) -> i64 {
        (self.0 - timefmt::clock_ms()).min(cap)
    }

    fn git(&self, cwd: Option<&[u8]>) -> Measure {
        if self.left(2000) < 200 {
            return Measure {
                status: Status::Timeout,
                ..Measure::default()
            };
        }
        // git's own time, as the queue's below
        git::measure(&Timed, cwd, Some(self.own(2000)))
    }
}

/// A `measure` row: the text's bytes and how long it took.
fn row(rc: &mut RunCtx, text: &PStr, t0: i64, form: Option<&'static str>) {
    let ms = timefmt::clock_ms() - t0;
    let mut f = vec![("bytes", number(text.b.len())), ("ms", gsd::int(ms))];
    f.extend(form.map(|k| (k, Val::Bool(true))));
    rc.emit("measure", f);
}

/// measure::compact: the block.
pub fn compact(
    rc: &mut RunCtx,
    cwd: Option<&[u8]>,
    nonce: Option<&[u8]>,
    given: Given,
) -> Result<PStr, String> {
    let (t0, budget) = Budget::new(given.budget_ms);
    util::trace("measure");
    let sid = rc.sid().unwrap_or(b"").to_vec();
    let sid_dir = rc.sid_dir();
    let g = given.git.unwrap_or_else(|| budget.git(cwd));
    let mut worktree = given.worktree.or_else(|| g.toplevel.clone());
    if worktree.is_none() && g.status == Status::Ok && budget.left(2000) >= 200 {
        let ms = budget.left(2000).max(0).unsigned_abs();
        worktree = git::where_is(&Timed, cwd, ms).toplevel;
    }
    let mut l: Vec<PStr> = Vec::new();
    if let Some(p) = plugver::line(rc) {
        l.push(cat!("plugin: ", p, " (tell the user)"));
    }
    let gsd = given.gsd.unwrap_or_else(|| {
        let ms = budget.left(gsd::SCAN_MS);
        gsd_session(rc, cwd, worktree.as_deref(), given.transcript, ms)
    });
    l.extend(gsd.lines);
    l.extend(git_lines(&g));
    l.extend(given.approvals);
    let slot = sid_dir.as_deref().and_then(sidecar::newest);
    l.extend(inflight_lines(slot.as_ref())?);
    let rows = match (given.evidence, sid_dir.as_deref()) {
        (Some(rows), _) => rows,
        (None, Some(d)) => evidence_rows(d, nonce)?,
        (None, None) => Vec::new(),
    };
    l.extend(evidence_lines(&rows));
    let mut lane = given.lane;
    let cmd = rc.settings.text("queue_cmd");
    if lane.is_none() && !cmd.b.is_empty() && budget.left(3000) >= 200 {
        // the queue's own time: what the limit takes of it is not the program's fault
        let ms = budget.own(3000).max(0).unsigned_abs();
        lane = Some(queue::lane(rc, &sid, &cmd, ms, false));
    }
    let named = lane.as_ref().and_then(Lane::named);
    l.extend(named.and_then(|n| n.queued_line.clone()));
    let text = if given.all {
        join("\n", &l)
    } else {
        let cmd = given.named.then(|| cut_cmd(rc, &sid)).flatten();
        cap(&l, given.max.unwrap_or(MAX), cmd.as_ref())
    };
    if !given.quiet {
        row(rc, &text, t0, None);
    }
    Ok(text)
}

/// measure::cut_cmd: the command a cut note names; None with the rulings setting off.
fn cut_cmd(rc: &RunCtx, sid: &[u8]) -> Option<PStr> {
    let on = rc.settings.value("rulings_pages").on() && rc.ctx.store_cmd().is_some();
    on.then(|| {
        cat!(
            "<store> measure --sid ",
            PStr::bytes(sid),
            " --compact --all"
        )
    })
}

/// A slot's tasks, and those whose status says they run (`/\A(?:running|pending)\z/i`).
fn running(slot: &Val) -> Result<(usize, Vec<&Val>), String> {
    let all = list_of(slot.at("tasks"))?;
    let mut l = Vec::new();
    for t in all {
        let s = object(t)?.at("status").text().b.to_ascii_lowercase();
        if s == b"running" || s == b"pending" {
            l.push(t);
        }
    }
    Ok((all.len(), l))
}

const NOT_MEASURED: &str = "Not measured (out of time): ";

/// measure::facts: the lines of the block after a compaction that kept Claude Code's own form; empty
/// when none applies.
pub fn facts(
    rc: &mut RunCtx,
    cwd: Option<&[u8]>,
    nonce: Option<&[u8]>,
    transcript: Option<&[u8]>,
    budget_ms: Option<i64>,
) -> Result<PStr, String> {
    let (t0, budget) = Budget::new(budget_ms);
    let sid = rc.sid().unwrap_or(b"").to_vec();
    let mut l: Vec<PStr> = Vec::new();
    let g = budget.git(cwd);
    if let Some(op) = g.op.filter(|_| g.status == Status::Ok) {
        let on = g.branch.clone().unwrap_or_else(|| lit("a detached HEAD"));
        l.push(cat!("Git: ", op, " in progress on ", on, "."));
    }
    if g.status == Status::Timeout {
        let what = "whether a merge or rebase is in progress.";
        l.push(cat!(NOT_MEASURED, what));
    }
    let slot = rc.sid_dir().as_deref().and_then(sidecar::newest);
    if let Some(slot) = slot {
        let (_, running) = running(&slot)?;
        if !running.is_empty() {
            let at = slot_time(&slot);
            l.push(cat!("Running when the last turn ended (", at, "):"));
        }
        for t in running {
            let path = t.at("output_path");
            l.push(match path.defined() {
                true => cat!(task_line(t), " · output ", path),
                false => task_line(t),
            });
        }
    }
    let ms = budget.left(gsd::SCAN_MS);
    let looped = gsd_session(rc, cwd, g.toplevel.as_deref(), transcript, ms);
    l.extend(loop_lines(looped));
    l.extend(earlier(rc, &sid, nonce));
    let text = join("\n", &l);
    row(rc, &text, t0, Some("facts"));
    Ok(text)
}

/// The driver's line, or that it was not measured.
///
/// Not as in Perl, whose engine has no limit: a scan that gave up is told too.
pub(crate) fn loop_lines(s: Session) -> Vec<PStr> {
    let what = "whether a loop skill is running.";
    match s.status {
        "timeout" => vec![cat!(NOT_MEASURED, what)],
        "unread" if !s.lines.is_empty() => vec![cat!("Not measured (a pattern gave up): ", what)],
        _ => {
            let active = |l: &PStr| l.b.starts_with(b"Active driver");
            s.lines.into_iter().filter(active).collect()
        }
    }
}

/// Where the summaries before this one are.
fn earlier(rc: &RunCtx, sid: &[u8], nonce: Option<&[u8]>) -> Vec<PStr> {
    let mut l = Vec::new();
    let all = copies::session_copies(rc, sid, "main", None);
    let other = |c: &copies::SavedCopy| nonce.is_none_or(|n| c.front.at("nonce").text().b != n);
    let (pointers, texts): (Vec<_>, Vec<_>) =
        all.into_iter().filter(other).partition(|c| c.pointer);
    // a pointer holds no summary: its line names the transcript the summaries are in
    if let Some(p) = pointers.last() {
        let n = pointers.len();
        let head = format!(
            "Earlier summaries of this conversation: {n} {} only in Claude Code's transcript",
            if n == 1 { "is" } else { "are" }
        );
        let at = p.front.at("transcript_path").plain();
        let at = at.filter(|t| !t.b.is_empty());
        let at = at.map_or_else(|| lit(""), |t| cat!(" ", util::abbrev(&t.b)));
        l.push(cat!(head, at, " (rows marked isCompactSummary)."));
    }
    if let Some(newest) = texts.last() {
        let dir = fs::dirname(&newest.path.b);
        let n = texts.iter().filter(|c| fs::dirname(&c.path.b) == dir);
        let n = n.count();
        let head = format!(
            "Earlier summaries of this conversation (read-only, {n} {} from before this one): ",
            if n == 1 { "file" } else { "files" }
        );
        let sid8 = PStr::bytes(&sid[..sid.len().min(8)]);
        l.push(cat!(head, util::abbrev(&dir), "/*_", sid8, "_c*.md"));
    }
    l
}

/// measure::brief: one line of at most 600 bytes for the `[idle-return]` context line.
pub fn brief(rc: &mut RunCtx, cwd: Option<&[u8]>) -> Result<PStr, String> {
    let t0 = timefmt::clock_ms();
    let g = git::measure(&git::Host, cwd, Some(2000));
    let state = match g.status {
        Status::Ok => {
            let branch = g.branch.clone().unwrap_or_else(|| lit("(detached)"));
            let dirty = format!(", dirty {}", g.count);
            cat!("git: ", branch, " @ ", own(&g.head, "-"), dirty)
        }
        _ => git_lines(&g).remove(0),
    };
    let slot = rc.sid_dir().as_deref().and_then(sidecar::newest);
    let flight = match &slot {
        None => "in flight: not listed".to_string(),
        Some(s) => {
            let (all, run) = running(s)?;
            let run = run.len();
            format!("in flight: {run} running, {} ended", all - run)
        }
    };
    let mut line = cat!(state, " · ", flight);
    if line.b.len() > BRIEF_MAX {
        line = cat!("git: branch name too long · ", flight);
    }
    row(rc, &line, t0, Some("brief"));
    Ok(line)
}
