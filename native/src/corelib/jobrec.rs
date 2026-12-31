//! jobrec: the job records of `log --stream jobs` (plugin/helper/lib/jobrec.pm). The mod sends the
//! raw fields of a background shell, or of a TaskStop; here they become one row of
//! `<watch>/<sid>/jobs.jsonl`.
//!
//! - **The caller check** ([`caller_ok`]): only a helper whose parent is the recorded Claude Code
//!   process of this session may write, its start time read now.
//! - **Secrets**: the command is scanned before the row is built; one with a HARD hit is never in
//!   it, only its sha256 and the rules' ids.
//!
//! Not here: `unmatched` and `on_stop` (hooks). $OUTPUT_PATH_SOURCE is its shipped value, `result-text`, alone; `none` and
//! `layout` are switches of the Perl source that nothing sets.

use super::cachestate;
use super::log;
use super::rc::{Emit, RunCtx};
use super::sessions;
use super::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs::{self, Died};
use crate::proc::ident;
use crate::rx::{Flags, Hay, Rx};
use crate::{secrets, sha, timefmt};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// $RESULT_TEXT_MAX: how much of a Bash result is searched, in characters.
const RESULT_TEXT_MAX: usize = 4000;
/// $LAUNCHED_MAX: a longer launched_at is not kept.
const LAUNCHED_MAX: usize = 64;

pub fn jobs_path(sid_dir: &[u8]) -> Vec<u8> {
    util::join(&[sid_dir, b"/jobs.jsonl"])
}

pub fn pending_path(sid_dir: &[u8]) -> Vec<u8> {
    util::join(&[sid_dir, b"/jobs-pending.jsonl"])
}

/// jobrec::owner's answer: the session's live process record.
#[derive(Clone, Debug)]
pub struct Owner {
    /// `0 + pid` of the record.
    pub pid: f64,
    pub lstart: Val,
    pub cwd: Option<PStr>,
}

/// A job's `owner`. On `windows` it says that its pid is a Windows one (live_records.rs `write_live`):
/// [`owner`] has matched it with this helper's own reading of the process.
fn owner_field(o: &Owner, windows: bool) -> Val {
    let mut f = Vec::new();
    if windows {
        f.push(("impl", jsonc::s(crate::lock::NATIVE_WIN)));
    }
    f.push(("pid", Val::Num(jsonc::nv_add_zero(o.pid))));
    f.push(("lstart", o.lstart.clone()));
    jsonc::obj(f)
}

/// Perl's `$`: the end, or before one final newline.
fn end(b: &[u8]) -> &[u8] {
    b.strip_suffix(b"\n").unwrap_or(b)
}

fn digits(b: &[u8]) -> bool {
    !b.is_empty() && b.iter().all(u8::is_ascii_digit)
}

/// A record's name, `<pid>-<epoch>.<kind>-<sid8>.json`: (`<pid>-<epoch>`, `<pid>`, `<sid8>`).
fn record_name<'a>(name: &'a [u8], kind: &str) -> Option<(&'a [u8], &'a [u8], &'a [u8])> {
    let b = end(name).strip_suffix(b".json")?;
    let dot = b.iter().position(|&c| c == b'.')?;
    let (who, rest) = (&b[..dot], &b[dot + 1..]);
    let sid8 = rest.strip_prefix(kind.as_bytes())?.strip_prefix(b"-")?;
    let dash = who.iter().position(|&c| c == b'-')?;
    let (pid, epoch) = (&who[..dash], &who[dash + 1..]);
    (digits(pid) && digits(epoch)).then_some((who, pid, sid8))
}

/// `$j->{key} eq $text`, an undef on the left as the empty string; never for a list or an object.
fn says(j: &Val, key: &str, text: &[u8]) -> bool {
    match j.get(key) {
        None | Some(Val::Null) => text.is_empty(),
        Some(v) => util::scalar(v).is_some_and(|p| p.key_form().as_ref() == text),
    }
}

/// The live records of a session, the last by name first; `list`: the folder's names. Listed twice
/// as Perl does, the ended twins first, so that a record made in between is found.
fn live_records(sid8: &[u8], mut list: impl FnMut() -> Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    let first = list();
    let ended: HashSet<(&[u8], &[u8])> = first
        .iter()
        .filter_map(|n| record_name(n, "ended"))
        .filter(|(_, _, s)| !s.is_empty() && !s.contains(&b'.'))
        .map(|(who, _, s)| (who, s))
        .collect();
    let mut live = list();
    live.retain(|n| {
        record_name(n, "live").is_some_and(|(who, _, s)| s == sid8 && !ended.contains(&(who, s)))
    });
    live.reverse();
    live
}

/// jobrec::owner: the live record of this session for the Claude Code process this helper runs
/// under; the last by name. A record with an `ended-` twin does not count.
pub fn owner(rc: &mut RunCtx) -> Option<Owner> {
    let dir = sessions::by_pid(rc.root()?);
    let c = rc.claude().clone();
    let sid = rc.sid().unwrap_or(b"").to_vec();
    let sid8 = &sid[..sid.len().min(8)];
    for n in live_records(sid8, || util::list_dir(&dir)) {
        let pid = record_name(&n, "live").and_then(|(_, pid, _)| std::str::from_utf8(pid).ok());
        if pid.and_then(|p| p.parse().ok()) != Some(c.pid) {
            continue;
        }
        let raw = fs::read_file(&util::join(&[&dir, b"/", &n]), None).unwrap_or_default();
        let Some(j) = jsonc::decode(&raw).ok().filter(util::is_hash) else {
            continue;
        };
        let started = match (j.get("pid_lstart"), &c.lstart) {
            (None | Some(Val::Null), _) | (_, None) => false,
            (Some(r), Some(l)) => util::scalar(r)
                .zip(util::scalar(l))
                .is_some_and(|(r, l)| ident::same_start_text(&start_text(&l), &start_text(&r))),
        };
        if !started || !says(&j, "session_id", &sid) {
            continue;
        }
        return Some(Owner {
            pid: j.get("pid").and_then(secrets::numeric).unwrap_or(0.0),
            lstart: j.get("pid_lstart").cloned().unwrap_or(Val::Null),
            cwd: rooted(&j, "cwd"),
        });
    }
    None
}

/// A start time as text, the same for the same characters.
fn start_text(p: &PStr) -> String {
    String::from_utf8_lossy(&p.key_form()).into_owned()
}

/// A field that is a plain text starting with `/`.
fn rooted(v: &Val, key: &str) -> Option<PStr> {
    util::plain_at(v, key).filter(|p| p.b.first() == Some(&b'/'))
}

/// jobrec::caller_ok: the owner, or why this caller may not write: `no-record`, `parent`.
pub fn caller_ok(rc: &mut RunCtx) -> Result<Owner, &'static str> {
    let o = owner(rc).ok_or("no-record")?;
    let parent = ident::parent();
    let lstart = util::scalar(&o.lstart).map(|l| String::from_utf8_lossy(&l.b).into_owned());
    let proven = parent as f64 == o.pid && ident::alive_verified(Some(parent), lstart.as_deref());
    if proven { Ok(o) } else { Err("parent") }
}

/// jobrec::cwd_slug: the project folder name Claude Code uses, every character that is not an
/// ASCII letter or digit a `-`.
fn cwd_slug(p: &PStr) -> Vec<u8> {
    let one = |c: u64| match u8::try_from(c) {
        Ok(c) if c.is_ascii_alphanumeric() => c,
        _ => b'-',
    };
    p.code_points().into_iter().map(one).collect()
}

fn rx(cell: &'static OnceLock<Rx>, src: &str) -> &'static Rx {
    cell.get_or_init(|| Rx::new(&PStr::ascii(src), Flags::default()).expect("a pattern of jobrec"))
}

/// The first group of each match.
fn found(rx: &Rx, text: &PStr) -> Vec<PStr> {
    let all = rx.all(&Hay::new(text)).unwrap_or_default();
    all.iter()
        .filter_map(|g| g.get(1).copied().flatten())
        .map(|(a, b)| PStr {
            b: text.b[a..b].to_vec(),
            utf8: text.utf8,
        })
        .collect()
}

/// jobrec::path_from_result_text: the output file a Bash result names, the task's own first.
fn path_from_result_text(text: Option<&PStr>, task: &PStr) -> Option<PStr> {
    static TASKS: OnceLock<Rx> = OnceLock::new();
    static WRITTEN: OnceLock<Rx> = OnceLock::new();
    let t = util::head(text.filter(|t| !t.b.is_empty())?, RESULT_TEXT_MAX);
    let tasks = rx(
        &TASKS,
        r#"(/[^\s'"`<>|;]+/tasks/[A-Za-z0-9._-]+\.output)\b"#,
    );
    let all = found(tasks, &t);
    let own = util::join(&[b"/", &task.b, b".output"]);
    let named = all.iter().find(|p| p.b.ends_with(&own)).or(all.first());
    if let Some(p) = named {
        return Some(p.clone());
    }
    let written = rx(
        &WRITTEN,
        r#"output (?:is being )?written to:?\s+(/[^\s'"`<>|;]+)"#,
    );
    found(written, &t).into_iter().next()
}

/// jobrec::path_from_layout: `<tmp>/claude-<uid>/<cwd slug>/<sid>/tasks/<task>.output`. None on
/// Windows, where Claude Code's folder has another form and nothing would agree with it.
fn path_from_layout(sid: &[u8], cwd: Option<&PStr>, task: &PStr) -> Option<PStr> {
    let base = if cfg!(target_os = "macos") {
        "/private/tmp"
    } else {
        "/tmp"
    };
    let top = format!("{base}/claude-{}/", fs::real_uid()?);
    Some(PStr::bytes(&util::join(&[
        top.as_bytes(),
        &cwd_slug(cwd?),
        b"/",
        sid,
        b"/tasks/",
        &task.b,
        b".output",
    ])))
}

/// jobrec::output_path's answer.
struct Output {
    path: Val,
    source: &'static str,
    candidates: Val,
    check: &'static str,
}

/// jobrec::output_path: the result text's path, when a layout candidate (from the shell's folder, or
/// from the session's first one) is the same.
fn output_path(
    j: &Val,
    sid: &[u8],
    task: &PStr,
    cwd: Option<&PStr>,
    start: Option<&PStr>,
) -> Output {
    let text = util::plain_at(j, "result_text");
    let told = path_from_result_text(text.as_ref(), task);
    let layout = path_from_layout(sid, cwd, task);
    let session = path_from_layout(sid, start, task).filter(|s| layout.as_ref() != Some(s));
    let kept = util::plain_at(j, "background_output_path").filter(|p| {
        let line = PStr {
            b: end(&p.b).to_vec(),
            utf8: p.utf8,
        };
        line.b.first() == Some(&b'/')
            && !line.b.contains(&b'\n')
            && (2..=1025).contains(&util::length(&line))
    });
    let candidate = |p: &Option<PStr>| match p {
        Some(p) => jsonc::obj(vec![
            ("path", Val::Str(p.clone())),
            ("exists", Val::Bool(fs::path(&p.b).exists())),
        ]),
        None => Val::Null,
    };
    let mut kv = vec![
        ("result_text", candidate(&told)),
        ("layout", candidate(&layout)),
    ];
    if session.is_some() {
        kv.push(("layout_session", candidate(&session)));
    }
    kv.push(("background_output_path", kept.map_or(Val::Null, Val::Str)));
    let mut layouts = [&layout, &session].into_iter().flatten().peekable();
    let check = match &told {
        None => "no-path",
        Some(_) if layouts.peek().is_none() => "no-layout",
        Some(t) if layouts.any(|l| util::eq(l, t)) => "agrees",
        Some(_) => "differs",
    };
    let path = told.filter(|_| check == "agrees");
    Output {
        source: if path.is_some() {
            "result-text"
        } else {
            "none"
        },
        path: path.map_or(Val::Null, Val::Str),
        candidates: jsonc::obj(kv),
        check,
    }
}

/// jobrec::_bool_true: a JSON true, or `1` or `true` as a text.
fn is_true(v: Option<&Val>) -> Val {
    let on = match v {
        Some(Val::Bool(b)) => *b,
        v => v
            .and_then(util::plain)
            .is_some_and(|p| matches!(end(&p.b), b"1" | b"true")),
    };
    Val::Bool(on)
}

/// jobrec::add_pending: heal-check --bump's row in `jobs-pending.jsonl`; `epoch` None: 1.
pub fn add_pending(
    rc: &mut RunCtx,
    sid_dir: &[u8],
    sha256: &[u8],
    origin_sid: Val,
    task_id: Val,
    epoch: Option<&Val>,
) -> Result<(), Died> {
    if sha256.len() != 64
        || !sha256
            .iter()
            .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err("jobrec: pending needs sha256".to_string().into());
    }
    let epoch = match epoch.filter(|e| **e != Val::Null) {
        Some(Val::Num(n)) => *n,
        Some(v) => jsonc::nv_add_zero(util::number_of(Some(v))),
        None => Num::Iv(1),
    };
    let env = rc.envelope(&Emit {
        actor: Some(PStr::ascii("main")),
        writer: Some(PStr::ascii("helper")),
        ..Emit::default()
    });
    let f = vec![
        ("sha256", Val::Str(PStr::bytes(sha256))),
        ("origin_sid", origin_sid),
        ("task_id", task_id),
        ("epoch", Val::Num(epoch)),
    ];
    let row = log::row(&rc.ctx, "relaunch_pending", jsonc::obj(f), env);
    log::append(&pending_path(sid_dir), &row)
}

/// jobrec::record_of: the newest job row of a task.
pub fn record_of(sid_dir: Option<&[u8]>, task: Option<&PStr>) -> Option<Val> {
    let task = task?;
    records_of(sid_dir, std::slice::from_ref(task)).remove(task.key_form().as_ref())
}

/// jobrec::records_of: the newest job row of each task, by the id's characters (`PStr::key_form`),
/// from one read of jobs.jsonl. The lines are taken newest first until each id has its row, and only
/// a line that may name a wanted id is decoded.
pub fn records_of(sid_dir: Option<&[u8]>, tasks: &[PStr]) -> HashMap<Vec<u8>, Val> {
    let mut found = HashMap::new();
    let mut want: HashSet<Vec<u8>> = tasks.iter().map(|t| t.key_form().into_owned()).collect();
    let Some(dir) = sid_dir.filter(|_| !want.is_empty()) else {
        return found;
    };
    // an id with any other character can be written with another escape: then every line is decoded
    let plain = |c: &u8| c.is_ascii_alphanumeric() || b"._:/-".contains(c);
    let all = want.iter().any(|t| t.is_empty() || !t.iter().all(plain));
    let raw = fs::read_file(&jobs_path(dir), None).unwrap_or_default();
    for l in util::split(&raw, b'\n').into_iter().rev() {
        if want.is_empty() {
            break;
        }
        if !(all || escaped(l) || names_wanted(l, &want)) {
            continue;
        }
        let Some(r) = jsonc::decode(l).ok().filter(|r| says(r, "ev", b"job")) else {
            continue;
        };
        if let Some(id) = word(&r, "task_id")
            && want.remove(&id)
        {
            found.insert(id, r);
        }
    }
    found
}

/// A line with an escape that could spell a key or an id another way: `\u0020` to `\u007f`, `\/`.
fn escaped(l: &[u8]) -> bool {
    l.windows(2).any(|w| w == br"\/")
        || (l.windows(6)).any(|w| w.starts_with(br"\u00") && matches!(w[4], b'2'..=b'7'))
        || (l.len() >= 5 && {
            let w = &l[l.len() - 5..];
            w.starts_with(br"\u00") && matches!(w[4], b'2'..=b'7')
        })
}

/// jobrec::_names_wanted: a "task_id" of the line has a wanted value, or anything but a plain string
/// behind it.
fn names_wanted(l: &[u8], want: &HashSet<Vec<u8>>) -> bool {
    const KEY: &[u8] = b"\"task_id\"";
    let blank = |b: &[u8]| {
        b.iter()
            .take_while(|c| util::space(u64::from(**c), false))
            .count()
    };
    let mut i = 0;
    while let Some(k) = l[i..].windows(KEY.len()).position(|w| w == KEY) {
        let mut j = i + k + KEY.len();
        j += blank(&l[j..]);
        if l.get(j) != Some(&b':') {
            return true;
        }
        j += 1;
        j += blank(&l[j..]);
        if l.get(j) != Some(&b'"') {
            return true;
        }
        j += 1;
        let n = l[j..]
            .iter()
            .take_while(|c| !matches!(c, b'"' | b'\\'))
            .count();
        if l.get(j + n) != Some(&b'"') || want.contains(&l[j..j + n]) {
            return true;
        }
        i = j + n + 1;
    }
    false
}

/// jobrec::read_rows: the objects of a file of JSON lines.
pub fn read_rows(f: &[u8]) -> Vec<Val> {
    let raw = fs::read_file(f, None).unwrap_or_default();
    util::split(&raw, b'\n')
        .into_iter()
        .filter_map(|l| jsonc::decode(l).ok())
        .filter(util::is_hash)
        .collect()
}

/// `"$task\t$sha"`, a task id and a command's sha256: one text, so a tab in either part of a
/// damaged row moves the border between them, as in Perl.
pub type Claim = Vec<u8>;

pub(super) fn claim(task: &[u8], sha: &[u8]) -> Claim {
    util::join(&[task, b"\t", sha])
}

/// `$row->{key} // ''`; None for a list or an object, which equals nothing.
pub(super) fn word(row: &Val, key: &str) -> Option<Vec<u8>> {
    match row.get(key) {
        None | Some(Val::Null) => Some(Vec::new()),
        Some(v) => util::scalar(v).map(|p| p.key_form().into_owned()),
    }
}

/// jobrec::_match_pending: the newest pending relaunch of this command that no job row names yet,
/// on disk or among `claimed`.
fn match_pending(sid_dir: &[u8], sha: &str, claimed: &HashSet<Claim>) -> Option<Val> {
    let pending = read_rows(&pending_path(sid_dir));
    if pending.is_empty() {
        return None;
    }
    let done: HashSet<Claim> = read_rows(&jobs_path(sid_dir))
        .iter()
        .filter(|r| says(r, "ev", b"job"))
        .filter_map(|r| Some(claim(&word(r, "relaunch_of")?, &word(r, "command_sha256")?)))
        .collect();
    pending.into_iter().rev().find(|p| {
        says(p, "sha256", sha.as_bytes())
            && word(p, "task_id").is_none_or(|t| {
                let c = claim(&t, sha.as_bytes());
                !done.contains(&c) && !claimed.contains(&c)
            })
    })
}

/// The relaunch's epoch: the pending row's and one more; 2 when that is no whole number. Without
/// one Perl adds 1 to an undef (and says so on stderr, which is not copied). `\d` takes every
/// script's digits, the sum only the ASCII ones it starts with.
fn next_epoch(p: &Val) -> Num {
    let Some(v) = p.get("epoch").filter(|v| **v != Val::Null) else {
        return Num::Iv(1);
    };
    static DIGITS: OnceLock<Rx> = OnceLock::new();
    let whole = |t: &PStr| {
        rx(&DIGITS, r"^\d+$")
            .is_match(&Hay::new(t))
            .unwrap_or(false)
    };
    let Some(text) = util::scalar(v).filter(whole) else {
        return Num::Iv(2);
    };
    // another script's digit ends the number, and what is left is a float in Perl
    let ascii = end(&text.b).iter().all(u8::is_ascii_digit);
    let own = text.b.iter().take_while(|c| c.is_ascii_digit());
    let n: String = std::iter::once('0')
        .chain(own.map(|&c| char::from(c)))
        .collect();
    let next = n.parse::<u64>().ok().and_then(|n| n.checked_add(1));
    match next.filter(|_| ascii) {
        Some(n) => i64::try_from(n).map_or(Num::Uv(n), Num::Iv),
        None => jsonc::nv_add_zero(n.parse::<f64>().unwrap_or(f64::INFINITY) + 1.0),
    }
}

/// `\A[A-Za-z0-9._:-]{1,128}\z`
fn is_task_id(b: &[u8]) -> bool {
    (1..=128).contains(&b.len())
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b':' | b'-'))
}

fn fits(row: &Val) -> bool {
    jsonc::encode_bytes(row).len() < log::MAX
}

/// jobrec::complete: one input object as its row. Err: a die text, a refused line's with ` (stdin
/// line <k>)`. `claimed`: the pending relaunches that earlier lines of the batch fulfilled.
pub fn complete(
    rc: &mut RunCtx,
    j: &Val,
    owner: &Owner,
    claimed: &mut HashSet<Claim>,
    k: usize,
) -> Result<Val, String> {
    let refused = |why: &str| Err(format!("usage: {why} (stdin line {k})"));
    let kind = match j.get("kind") {
        None | Some(Val::Null) => b"job".to_vec(),
        Some(v) => util::scalar(v).map_or(Vec::new(), |p| p.b),
    };
    if !matches!(end(&kind), b"job" | b"stop") {
        return refused("kind job|stop");
    }
    let task_id = j.get("task_id").cloned().unwrap_or(Val::Null);
    let Some(task) = util::plain(&task_id).filter(|t| is_task_id(&t.b)) else {
        return refused("task_id missing or malformed");
    };
    let env = rc.envelope(&Emit {
        actor: Some(PStr::ascii("main")),
        writer: Some(PStr::ascii("helper")),
        ..Emit::default()
    });
    if kind == b"stop" {
        let f = vec![("kind", jsonc::s("stop")), ("task_id", task_id)];
        return Ok(log::row(&rc.ctx, "stop", jsonc::obj(f), env));
    }
    let command = j.get("command").cloned().unwrap_or(Val::Null);
    let Some(cmd) = util::plain(&command).filter(|c| !c.b.is_empty()) else {
        return refused("command missing");
    };
    let sha = sha::hex256(&cmd.b);
    // each rule once, by its id's text; a list or an object is like no other
    let mut hard: Vec<Val> = Vec::new();
    let mut seen = HashSet::new();
    for h in rc.scan(&cmd)?.into_iter().filter(|h| h.class == "HARD") {
        if util::scalar(&h.id).is_none_or(|t| seen.insert(t.key_form().into_owned())) {
            hard.push(h.id);
        }
    }
    let cwd = rooted(j, "cwd");
    let bg = util::plain_at(j, "backgrounded");
    let bg = ["flag", "user", "timeout", "other"]
        .into_iter()
        .find(|w| bg.as_ref().is_some_and(|b| util::is(b, w)))
        .unwrap_or("other");
    let launched = util::plain_at(j, "launched_at")
        .filter(|l| util::length(l) <= LAUNCHED_MAX)
        .filter(|l| cachestate::epoch(l).is_some())
        .unwrap_or_else(|| PStr::ascii(&timefmt::iso(timefmt::now(), false)));
    let sid = rc.sid().unwrap_or(b"").to_vec();
    let out = output_path(j, &sid, &task, cwd.as_ref(), owner.cwd.as_ref());
    let pending = rc.sid_dir().and_then(|d| match_pending(&d, &sha, claimed));
    if let Some(t) = pending.as_ref().and_then(|p| word(p, "task_id")) {
        claimed.insert(claim(&t, sha.as_bytes()));
    }
    let epoch = pending.as_ref().map_or(Num::Iv(1), next_epoch);
    let relaunch_of = pending
        .and_then(|p| p.get("task_id").cloned())
        .unwrap_or(Val::Null);
    // level 0: the full row; 1: no candidate paths; 2: no cwd and no output path either
    let build = |command: Val, withheld: Val, level: u8| {
        let far = |v: Val| if level < 2 { v } else { Val::Null };
        let f = vec![
            ("kind", jsonc::s("job")),
            ("task_id", task_id.clone()),
            ("launched_at", Val::Str(launched.clone())),
            ("owner", owner_field(owner, cfg!(windows))),
            ("cwd", far(cwd.clone().map_or(Val::Null, Val::Str))),
            ("command", command),
            ("command_sha256", jsonc::s(&sha)),
            ("command_withheld", withheld),
            ("is_read_only", is_true(j.get("is_read_only"))),
            ("sandbox_disabled", is_true(j.get("sandbox_disabled"))),
            ("backgrounded", jsonc::s(bg)),
            ("output_path", far(out.path.clone())),
            (
                "output_path_source",
                jsonc::s(if level < 2 { out.source } else { "none" }),
            ),
            ("output_path_check", far(jsonc::s(out.check))),
            (
                "output_path_candidates",
                if level < 1 {
                    out.candidates.clone()
                } else {
                    Val::Null
                },
            ),
            ("relaunch_of", relaunch_of.clone()),
            ("epoch", Val::Num(epoch)),
        ];
        log::row(&rc.ctx, "job", jsonc::obj(f), env.clone())
    };
    let mut row = if hard.is_empty() {
        build(command.clone(), Val::Null, 0)
    } else {
        build(Val::Null, Val::Arr(hard), 0)
    };
    // a command too long for one row is withheld like a secret; then the paths go
    for level in 0..=2 {
        if fits(&row) {
            break;
        }
        let why = Val::Arr(vec![jsonc::s("row-too-large")]);
        row = build(Val::Null, why, level);
    }
    if !fits(&row) {
        return refused("job row over 4 KB without its command, paths and cwd");
    }
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_records_name_is_read_as_the_perl_pattern_reads_it() {
        let live = |n: &str| {
            record_name(n.as_bytes(), "live").map(|(w, p, s)| {
                [w, p, s]
                    .map(|x| String::from_utf8(x.to_vec()).unwrap())
                    .join(" ")
            })
        };
        assert_eq!(
            live("12-34.live-abcd1234.json").as_deref(),
            Some("12-34 12 abcd1234")
        );
        assert_eq!(
            live("12-34.live-a.b.json\n").as_deref(),
            Some("12-34 12 a.b")
        );
        for bad in [
            "12-34.ended-abcd1234.json",
            "12.live-a.json",
            "x-1.live-a.json",
            "1-.live-a.json",
            "1-2-3.live-a.json",
            "1-2.live-a.jso",
        ] {
            assert_eq!(live(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_record_made_after_the_first_listing_is_found() {
        let names =
            |l: &[&str]| -> Vec<Vec<u8>> { l.iter().map(|n| n.as_bytes().into()).collect() };
        let run = |first: &[&str], then: &[&str]| {
            let mut lists = vec![names(then), names(first)];
            live_records(b"abcd1234", || lists.pop().unwrap())
        };
        let (a, b) = ("7-1.live-abcd1234.json", "7-2.live-abcd1234.json");
        let ended = "7-2.ended-abcd1234.json";
        assert_eq!(run(&[], &[a, b]), names(&[b, a]));
        assert_eq!(run(&[ended], &[a, b]), names(&[a]));
        // ended in between: still live, as Perl has read the ended ones already
        assert_eq!(run(&[b], &[b, ended]), names(&[b]));
        assert_eq!(run(&[a], &["7-1.live-other123.json"]), names(&[]));
    }

    #[test]
    fn an_epoch_counts_on_as_perl_counts() {
        let e = |v: &str| {
            let j = jsonc::decode(format!("{{\"epoch\":{v}}}").as_bytes()).unwrap();
            jsonc::fmt_num(next_epoch(&j))
        };
        let want = [
            ("null", "1"),
            ("1", "2"),
            ("\"007\"", "8"),
            ("\"3\\n\"", "4"),
            ("-1", "2"),
            ("1.5", "2"),
            ("\"x\"", "2"),
            ("\"\"", "2"),
            ("[]", "2"),
            ("\"\\u0663\"", "1"),
            ("\"12\\u0663\\n\"", "13"),
            ("\"1x\"", "2"),
            ("\"\\u00b2\"", "2"),
            ("9223372036854775807", "9223372036854775808"),
            ("18446744073709551615", "1.84467440737096e+19"),
            ("\"18446744073709551614\\n\"", "18446744073709551615"),
            ("\"18446744073709551614\\u0663\"", "1.84467440737096e+19"),
            ("\"9007199254740993\\u0663\\n\"", "9.00719925474099e+15"),
            ("\"00000000000000000000012\\u0663\"", "13"),
        ];
        for (v, n) in want {
            assert_eq!(e(v), n, "{v}");
        }
    }

    #[test]
    fn an_owner_on_windows_says_which_pid_it_holds() {
        let o = Owner {
            pid: 42.0,
            lstart: jsonc::s("x"),
            cwd: None,
        };
        let text = |windows| jsonc::encode_bytes(&owner_field(&o, windows));
        assert_eq!(text(false), br#"{"pid":42,"lstart":"x"}"#);
        assert_eq!(
            text(true),
            br#"{"impl":"native-win","pid":42,"lstart":"x"}"#
        );
    }
}
