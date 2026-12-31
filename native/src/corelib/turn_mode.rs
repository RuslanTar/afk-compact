//! turn_mode: `<watch>/<sid>/restart-mode.json`, the newest main Stop's permission mode and effort with its
//! time, and the transcript path the hooks noted (plugin/helper/lib/restart.pm note_stop, note_post).

use super::restart::{json_file, now_ms};
use super::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs::Died;

const MODES: [&str; 6] = [
    "acceptEdits",
    "auto",
    "bypassPermissions",
    "default",
    "dontAsk",
    "plan",
];
const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
const KEYS: [&str; 5] = ["v", "stop_mode", "stop_effort", "stop_at", "transcript"];
/// restart::_json_file's default limit does not apply here: the file is this module's own.
const MAX: usize = 1 << 20;

fn path(dir: &[u8]) -> Vec<u8> {
    util::join(&[dir, b"/restart-mode.json"])
}

fn at(m: &Val, key: &str) -> Val {
    m.get(key).cloned().unwrap_or(Val::Null)
}

/// restart::_write_mode: every key, in the order of `KEYS`.
fn write(dir: &[u8], values: [Val; 4]) -> Result<(), Died> {
    let v = [Val::Num(Num::Iv(1))].into_iter().chain(values);
    let mut line = jsonc::encode_bytes(&jsonc::obj(KEYS.into_iter().zip(v).collect()));
    line.push(b'\n');
    util::write_atomic(&path(dir), &line, 0o600)
}

/// The value when it is one of these words.
fn word(v: Option<&Val>, words: &[&str]) -> Val {
    let known = |p: &PStr| words.iter().any(|w| util::is(p, w));
    v.and_then(util::plain)
        .filter(known)
        .map_or(Val::Null, Val::Str)
}

/// restart::_payload_transcript.
fn transcript(p: &Val) -> Option<PStr> {
    let ok = |t: &PStr| {
        t.b.first() == Some(&b'/')
            && !t.b.iter().any(|c| matches!(c, b'\n' | b'\r'))
            && util::length(t) <= 4096
    };
    util::plain_at(p, "transcript_path").filter(ok)
}

/// A main session's payload: no `agent_id`.
fn is_main(p: &Val) -> bool {
    p.get("agent_id").is_none_or(|a| *a == Val::Null)
}

/// restart::note_stop.
pub fn note_stop(dir: &[u8], p: &Val) -> Result<(), Died> {
    if !is_main(p) {
        return Ok(());
    }
    let old = json_file(&path(dir), MAX);
    let effort = p.get("effort").filter(|e| util::is_hash(e));
    let kept = || old.as_ref().map_or(Val::Null, |m| at(m, "transcript"));
    write(
        dir,
        [
            word(p.get("permission_mode"), &MODES),
            word(effort.and_then(|e| e.get("level")), &EFFORTS),
            Val::Num(Num::Iv(now_ms())),
            transcript(p).map_or_else(kept, Val::Str),
        ],
    )
}

/// restart::note_post.
pub fn note_post(dir: &[u8], p: &Val) -> Result<(), Died> {
    let Some(t) = transcript(p).filter(|_| is_main(p)) else {
        return Ok(());
    };
    let m = json_file(&path(dir), MAX).unwrap_or(Val::Null);
    let have = m.get("transcript").and_then(util::scalar);
    if have.is_some_and(|h| util::eq(&h, &t)) {
        return Ok(());
    }
    let [mode, effort, stop] = ["stop_mode", "stop_effort", "stop_at"].map(|k| at(&m, k));
    write(dir, [mode, effort, stop, Val::Str(t)])
}
