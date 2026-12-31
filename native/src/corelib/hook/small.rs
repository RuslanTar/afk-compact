//! hook/small: SubagentStop, StopFailure and PermissionDenied (plugin/helper/cmd/hook.pl). Core alone
//! writes the last two's rows; `watcher: off` stops them. A denied call's reason and input are read in memory
//! and only their fixed classes are written.

use super::{Call, Done, actor};
use crate::corelib::rc::{Emit, RunCtx};
use crate::corelib::rollup_rows::stream_tail;
use crate::corelib::settings::Resolved;
use crate::corelib::transcript_rows::boundary;
use crate::corelib::util;
use crate::corelib::{jobrec, sidecar_write};
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs::{self, Died};
use crate::rx::{Flags, Hay, Rx};
use crate::watch::io::find;

/// reconcile.pm's $TOL_S and $MAIN_WINDOW_S: how far a boundary row may lie from its PostCompact.
const TOL_S: f64 = 2.0;
const MAIN_WINDOW_S: f64 = 600.0;
/// The denied call is the plugin's when it is among this many after a block or a heal of its own.
const CAUSED_BY_CALLS: usize = 10;
const TAIL: u64 = 256 * 1024;

/// hook.pl _watcher_off: the setting trimmed and in lower case.
pub fn watcher_off(s: &Resolved) -> bool {
    util::is(&util::trim(&util::lc(&s.text("watcher"))), "off")
}

/// The payload's text when it holds only such characters, 1 to `max`; a final newline stays in it.
fn token(p: &Val, key: &str, max: usize, ok: impl Fn(&u8) -> bool) -> Val {
    let good = |t: &PStr| {
        let b = t.b.strip_suffix(b"\n").unwrap_or(&t.b);
        (1..=max).contains(&b.len()) && b.iter().all(&ok)
    };
    let v = p
        .get(key)
        .filter(|v| util::plain(v).is_some_and(|t| good(&t)));
    v.cloned().unwrap_or_else(|| jsonc::s("other"))
}

fn has_agent(p: &Val) -> bool {
    p.get("agent_id").is_some_and(|a| *a != Val::Null)
}

/// A row of the payload's actor: unknown inside a subagent.
fn emit(c: &mut Call, ev: &str, fields: Vec<(&str, Val)>) {
    let who = if has_agent(&c.payload) {
        "unknown"
    } else {
        "main"
    };
    let o = Emit {
        actor: Some(PStr::ascii(who)),
        ..Emit::default()
    };
    c.rc.emit_with(ev, fields, &o);
}

pub fn stop_failure(c: &mut Call) -> Result<Done, Died> {
    if !watcher_off(&c.rc.settings) {
        let class = token(&c.payload, "error", 40, |c| {
            c.is_ascii_lowercase() || *c == b'_'
        });
        emit(c, "stop_failure", vec![("error_class", class)]);
    }
    Ok(Done::default())
}

/// The background tasks and the scheduled prompts in the session's slot files; no row, no watcher.
pub fn subagent_stop(c: &mut Call) -> Result<Done, Died> {
    if let Some(d) = c.rc.sid_dir() {
        sidecar_write::write(&d, &c.payload, "SubagentStop", jobrec::records_of)?;
    }
    Ok(Done::default())
}

const REASON: [(&str, &str); 4] = [
    (
        "classifier-unavailable",
        r"classifier.{0,40}(unavailable|error|failed|timed? ?out)|(unavailable|error).{0,20}classifier",
    ),
    ("classifier-policy", r"classifier|auto[- ]mode|policy"),
    (
        "user",
        r"\buser\b.{0,20}(denied|rejected|declined)|(rejected|declined) by (the )?user",
    ),
    (
        "rule",
        r"\brule\b|deny list|denylist|permissions?\.deny|settings",
    ),
];
const GUARD: [(&str, &str); 5] = [
    ("sleep-poll", r"\bsleep\b|\bpoll(ing)?\b|wait loop"),
    (
        "secret",
        r"secret|credential|token|password|\.env\b|api[_ -]?key",
    ),
    ("routing", r"rout(e|ing)|delegat|model"),
    ("write-guard", r"write|edit|protected|read-only|readonly"),
    ("scope", r"outside|scope|directory|working dir|path"),
];

/// The first class whose pattern matches (`/i`), else `other`.
fn class_of(rules: &[(&'static str, &str)], text: &PStr) -> &'static str {
    let flags = Flags {
        i: true,
        ..Flags::default()
    };
    let hay = Hay::new(text);
    let hit = rules.iter().find(|(_, re)| {
        let rx = Rx::new(&PStr::ascii(re), flags);
        rx.and_then(|rx| rx.is_match(&hay)).unwrap_or(false)
    });
    hit.map_or("other", |(class, _)| class)
}

/// The setting deny_class_patterns holds rules: their patterns are matched without regard to case, which
/// is Perl's to do (hook/mod.rs hands the call over).
pub fn has_deny_patterns(s: &Resolved) -> bool {
    util::has_nonspace(&s.text("deny_class_patterns"))
}

pub fn permission_denied(c: &mut Call) -> Result<Done, Died> {
    if watcher_off(&c.rc.settings) {
        return Ok(Done::default());
    }
    let tool = token(&c.payload, "tool_name", 80, |c| {
        c.is_ascii_alphanumeric() || b"_.:-".contains(c)
    });
    let reason = util::plain_at(&c.payload, "reason").unwrap_or_else(|| PStr::ascii(""));
    let input = match c.payload.get("tool_input") {
        Some(v @ (Val::Bool(_) | Val::Arr(_) | Val::Obj(_) | Val::Map(_))) => jsonc::encode(v),
        v => v.and_then(util::scalar).unwrap_or_else(|| PStr::ascii("")),
    };
    let hay = util::cat(&[&reason, &PStr::ascii("\n"), &input]);
    let (why, guard) = (class_of(&REASON, &reason), class_of(&GUARD, &hay));
    let tail = actor::transcript(&c.payload)
        .filter(|t| fs::path(&t.b).is_file())
        .and_then(|t| util::read_tail(&t.b, 512 * 1024));
    let (kind, inject, heal) = turn_kind(&c.rc, tail.as_deref());
    let by = if has_agent(&c.payload) {
        "session"
    } else {
        caused_by(inject, heal, tail.as_deref())
    };
    let row = vec![
        ("tool_name", tool),
        ("reason_class", jsonc::s(why)),
        ("guard_class", jsonc::s(guard)),
        ("turn_kind", jsonc::s(kind)),
        ("caused_by", jsonc::s(by)),
    ];
    emit(c, "permission_denied", row);
    Ok(Done::default())
}

fn is_at(r: &Val, key: &str, word: &str) -> bool {
    r.get(key)
        .and_then(util::scalar)
        .is_some_and(|t| util::is(&t, word))
}

/// hook.pl _turn_kind: the turn's kind by the newest rows after the last Stop, the time of the plugin's
/// block behind it, and the time of a heal after that Stop.
fn turn_kind(rc: &RunCtx, tail: Option<&[u8]>) -> (&'static str, Option<f64>, Option<f64>) {
    let Some(d) = rc.sid_dir() else {
        return ("other", None, None);
    };
    let raw = fs::read_file(&util::join(&[&d, b"/last-stop"]), None).unwrap_or_default();
    let word = raw
        .split(|c| matches!(c, 9..=13 | b' '))
        .find(|w| !w.is_empty());
    let last = word.and_then(|w| util::epoch_of(Some(&Val::Str(PStr::bytes(w)))));
    let last = last.unwrap_or(0.0);
    // the newest row of the kind that has a time, when it is after that Stop
    let newest = |rows: &[Val], ev: &str| {
        let mut own = rows.iter().rev().filter(|r| is_at(r, "ev", ev));
        own.find_map(|r| util::epoch_of(r.get("ts")))
            .filter(|e| *e > last)
    };
    let evs = ["resume_receipt", "heal", "copy"];
    let classic = stream_tail(rc.stream_path(b"classic").as_deref(), Some(&evs), TAIL);
    let heal = newest(&classic, "heal");
    let rolls = util::join(&[&d, b"/compactions.jsonl"]);
    let post = stream_tail(Some(&rolls), None, TAIL)
        .iter()
        .filter(|r| is_at(r, "actor", "main"))
        .filter_map(|r| util::epoch_of(r.get("ts")))
        .filter(|e| *e > last)
        .reduce(f64::max);
    if let Some(at) = post.or_else(|| pending_post(&d, last, tail?, &classic)) {
        return ("post-compaction", Some(at), heal);
    }
    if let Some(at) = newest(&classic, "resume_receipt") {
        return ("resume", Some(at), heal);
    }
    let nudges = stream_tail(rc.stream_path(b"mod").as_deref(), Some(&["nudge"]), TAIL);
    match newest(&nudges, "nudge") {
        Some(at) => ("nudge", Some(at), heal),
        None => ("other", None, heal),
    }
}

/// `/\A(?:[0-9a-f]{6}|h[0-9a-f]{5}(?:-\d+)?)\.post\.json\z/`.
fn is_pending(name: &[u8]) -> bool {
    let Some(id) = name.strip_suffix(b".post.json") else {
        return false;
    };
    let hex = |b: &[u8]| b.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
    match id.strip_prefix(b"h") {
        None => id.len() == 6 && hex(id),
        Some(h) if h.len() == 5 => hex(h),
        Some(h) => {
            let n = h.get(6..).unwrap_or(b"");
            h.get(5) == Some(&b'-')
                && hex(&h[..5])
                && !n.is_empty()
                && n.iter().all(u8::is_ascii_digit)
        }
    }
}

/// hook.pl _pending_post: the time of a PostCompact record after the last Stop that no copy row names yet
/// and whose main boundary row is in the transcript's end; the 20 newest are looked at.
fn pending_post(d: &[u8], last: f64, tail: &[u8], classic: &[Val]) -> Option<f64> {
    let dir = util::join(&[d, b"/pending"]);
    let mut recs: Vec<(f64, Val)> = Vec::new();
    for name in util::list_dir(&dir).iter().filter(|n| is_pending(n)) {
        let raw = fs::read_file(&util::join(&[&dir, b"/", name]), None);
        let rec = raw
            .and_then(|r| jsonc::decode(&r).ok())
            .filter(util::is_hash);
        let at = rec.as_ref().and_then(|r| util::epoch_of(r.get("ts")));
        if let (Some(at), Some(rec)) = (at.filter(|e| *e > last), rec) {
            recs.push((at, rec));
        }
    }
    if recs.is_empty() {
        return None;
    }
    recs.sort_by(|a, b| b.0.total_cmp(&a.0));
    let id = |r: &Val, k: &str| r.get(k).and_then(util::scalar);
    let failed = |r: &&Val| id(r, "result").is_some_and(|t| t.b.starts_with(b"failed"));
    let copies: Vec<&Val> = classic
        .iter()
        .filter(|r| is_at(r, "ev", "copy") && !failed(r))
        .collect();
    let copied = |r: &Val| {
        ["id6", "nonce"].iter().any(|k| {
            id(r, k).is_some_and(|x| {
                copies
                    .iter()
                    .any(|c| id(c, k).is_some_and(|y| util::eq(&x, &y)))
            })
        })
    };
    let bounds: Vec<f64> = tail
        .split(|c| *c == b'\n')
        .filter(|l| find(l, b"compact_boundary").is_some())
        .filter(|l| !actor::says_true(l, "isSidechain", false))
        .filter_map(|l| Some(boundary(l)?.epoch))
        .collect();
    let near = |e: f64| {
        bounds
            .iter()
            .any(|b| *b >= e - TOL_S && *b <= e + MAIN_WINDOW_S)
    };
    let hit = recs.iter().take(20).find(|(e, r)| !copied(r) && near(*e));
    hit.map(|(e, _)| *e)
}

/// hook.pl _calls_since: the main thread's tool calls after `since` in the transcript's end.
fn calls_since(tail: &[u8], since: f64) -> usize {
    let mut n = 0;
    for l in tail.split(|c| *c == b'\n') {
        if find(l, b"\"tool_use\"").is_none() {
            continue;
        }
        let Some(j) = jsonc::decode(l).ok().filter(util::is_hash) else {
            continue;
        };
        let main = is_at(&j, "type", "assistant") && !util::truthy(j.get("isSidechain"));
        if !main || util::epoch_of(j.get("timestamp")).is_none_or(|e| e <= since) {
            continue;
        }
        if let Some(Val::Arr(l)) = j.get("message").and_then(|m| m.get("content")) {
            n += l.iter().filter(|p| is_at(p, "type", "tool_use")).count();
        }
    }
    n
}

/// hook.pl _caused_by: `plugin` within the first 10 calls after a block or a heal of the plugin's, or when
/// the transcript cannot be read.
fn caused_by(inject: Option<f64>, heal: Option<f64>, tail: Option<&[u8]>) -> &'static str {
    let Some(since) = [inject, heal].into_iter().flatten().reduce(f64::max) else {
        return "session";
    };
    match tail.map(|t| calls_since(t, since)) {
        Some(n) if n > CAUSED_BY_CALLS => "session",
        _ => "plugin",
    }
}
