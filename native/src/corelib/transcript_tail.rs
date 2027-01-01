//! transcript, what is read off a transcript's end and beside it (plugin/helper/lib/transcript.pm
//! `last_prompt_epoch`, `subagent_files`, `temp_paths`).

use super::util;
use crate::jsonc::{self, Val};
use crate::plat::fs;
use std::collections::HashSet;

fn is_file(p: &[u8]) -> bool {
    fs::path(p).is_file()
}

/// transcript::last_prompt_epoch: the time of the last row the user typed (no tool result, compact
/// summary, meta or sub-agent row) in the last 2 MB.
pub fn last_prompt_epoch(path: Option<&[u8]>) -> Option<f64> {
    let tail = util::read_tail(path.filter(|p| is_file(p))?, 2 * 1024 * 1024)?;
    let mut best: Option<f64> = None;
    for line in util::split(&tail, b'\n') {
        if !line.windows(6).any(|w| w == b"\"user\"") {
            continue;
        }
        let row = jsonc::decode(line).ok().filter(util::is_hash);
        let Some(row) = row.filter(|r| has(r, "type", "user")) else {
            continue;
        };
        let not = ["isCompactSummary", "isMeta", "isSidechain"];
        if not.iter().any(|k| util::truthy(row.get(k))) {
            continue;
        }
        let message = row.get("message").filter(|m| util::is_hash(m));
        if let Some(Val::Arr(l)) = message.and_then(|m| m.get("content"))
            && l.iter()
                .any(|x| util::is_hash(x) && has(x, "type", "tool_result"))
        {
            continue;
        }
        if let Some(t) = util::epoch_of(row.get("timestamp")) {
            best = Some(best.map_or(t, |b| b.max(t)));
        }
    }
    best
}

fn has(v: &Val, key: &str, word: &str) -> bool {
    let v = v.get(key).and_then(util::scalar);
    v.is_some_and(|v| util::is(&v, word))
}

/// A sub-agent's transcript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubagentFile {
    pub path: Vec<u8>,
    pub agent_id: Vec<u8>,
}

/// transcript::subagent_files: `<folder>/<stem or sid>/subagents/agent-<id>.jsonl` beside the main
/// transcript, of the first of the two that has any.
pub fn subagent_files(path: Option<&[u8]>, sid: Option<&[u8]>) -> Vec<SubagentFile> {
    let Some(path) = path.filter(|p| !p.is_empty()) else {
        return Vec::new();
    };
    let dir = fs::dirname(path);
    let name = fs::basename(path);
    let stem = name.strip_suffix(b".jsonl").unwrap_or(&name);
    for base in [Some(stem), sid].into_iter().flatten() {
        let d = util::join(&[&dir, b"/", base, b"/subagents"]);
        let mut out = Vec::new();
        for f in util::list_dir(&d) {
            // `$` takes a final newline
            let n = f.strip_suffix(b"\n").unwrap_or(&f);
            let id = n
                .strip_prefix(b"agent-")
                .and_then(|n| n.strip_suffix(b".jsonl"));
            let word = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-');
            if let Some(id) = id.filter(|id| !id.is_empty() && id.iter().all(word)) {
                out.push(SubagentFile {
                    path: util::join(&[&d, b"/", &f]),
                    agent_id: id.to_vec(),
                });
            }
        }
        if !out.is_empty() {
            return out;
        }
    }
    Vec::new()
}

/// `[^\s"'<>\\|;&\x60]` of bytes: what a path cited in a transcript is made of.
fn in_word(c: u8) -> bool {
    !matches!(
        c,
        b'\t'..=b'\r' | b' ' | b'"' | b'\'' | b'<' | b'>' | b'\\' | b'|' | b';' | b'&' | b'`'
    )
}

fn at(b: &[u8], from: usize, word: &[u8]) -> Option<usize> {
    let found = b.get(from..)?.windows(word.len()).position(|w| w == word)?;
    Some(from + found)
}

/// `(?:/private)?/(?:tmp|var/folders)/` and a character more, at the start of `b`.
fn is_temp(b: &[u8]) -> bool {
    let b = b.strip_prefix(b"/private").unwrap_or(b);
    let rest = b.strip_prefix(b"/tmp/");
    let rest = rest.or_else(|| b.strip_prefix(b"/var/folders/"));
    rest.is_some_and(|r| !r.is_empty())
}

/// `[..]*/tasks/[A-Za-z0-9_.-]+\.output` at the start of `b`, as the greedy pattern takes it: the last
/// `/tasks/` that a name follows, and the last `.output` of that name. Where it ends.
fn task_output(b: &[u8]) -> Option<usize> {
    const TASKS: &[u8] = b"/tasks/";
    const END: &[u8] = b".output";
    let mut to = b.len();
    while let Some(i) = b[..to].windows(TASKS.len()).rposition(|w| w == TASKS) {
        let name = &b[i + TASKS.len()..];
        let word = |c: &&u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-');
        let name = &name[..name.iter().take_while(word).count()];
        let end = name.windows(END.len()).rposition(|w| w == END);
        if let Some(k) = end.filter(|k| *k > 0) {
            return Some(i + TASKS.len() + k + END.len());
        }
        to = i + TASKS.len() - 1;
    }
    None
}

/// The paths of one word: an anchored temp path runs to the word's end; a tasks/*.output is taken at
/// the word's start and right after another match.
fn word_paths(w: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < w.len() {
        if is_temp(&w[pos..]) {
            out.push(&w[pos..]);
            break;
        }
        if let Some(n) = task_output(&w[pos..]) {
            out.push(&w[pos..pos + n]);
            pos += n;
            continue;
        }
        let next = (pos + 1..w.len()).find(|&i| w[i] == b'/' && is_temp(&w[i..]));
        out.extend(next.map(|i| &w[i..]));
        break;
    }
    out
}

/// The paths found, each once, in order (`s/[),.:]+$//` first).
#[derive(Default)]
struct Found {
    seen: HashSet<Vec<u8>>,
    list: Vec<Vec<u8>>,
}

impl Found {
    fn add(&mut self, p: &[u8]) {
        let end = p.iter().rposition(|c| !b"),.:".contains(c));
        let p = p[..end.map_or(0, |i| i + 1)].to_vec();
        if self.seen.insert(p.clone()) {
            self.list.push(p);
        }
    }
}

/// `$t =~ m{^/.+}`, then `s{/+$}{}`: a temp folder of the environment, without its last slashes.
pub(super) fn temp_folder(t: Option<&[u8]>) -> Option<&[u8]> {
    let mut t = t.filter(|t| t.len() > 1 && util::is_abs(t) && t[1] != b'\n')?;
    while let [rest @ .., b'/'] = t {
        t = rest;
    }
    Some(t)
}

/// The system's temp folder by the environment: TMPDIR; on Windows, where it is rarely set, TEMP or TMP.
pub(super) fn temp_env() -> Option<Vec<u8>> {
    if !cfg!(windows) {
        return util::env("TMPDIR");
    }
    let given = |n| util::env(n).filter(|v| !v.is_empty());
    let t = ["TMPDIR", "TEMP", "TMP"].into_iter().find_map(given)?;
    Some(crate::plat::output_form(&t, crate::plat::OsKind::HOST))
}

/// Every `\\` as `/`.
#[cfg(any(windows, test))]
fn slashes(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let two = b[i..].starts_with(br"\\");
        out.push(if two { b'/' } else { b[i] });
        i += 1 + usize::from(two);
    }
    out
}

/// transcript::temp_paths: the temp paths cited in the last 5 MB: under /tmp and /var/folders and the
/// tasks' outputs, then those under `tmpdir`.
pub fn temp_paths(path: Option<&[u8]>, tmpdir: Option<&[u8]>) -> Vec<Vec<u8>> {
    let tail = path
        .filter(|p| is_file(p))
        .and_then(|p| util::read_tail(p, 5 * 1024 * 1024));
    let Some(tail) = tail else { return Vec::new() };
    // (a transcript is JSON: there each `\` of a Windows path is written twice)
    #[cfg(windows)]
    let tail = slashes(&tail);
    let mut found = Found::default();
    let anchors: [&[u8]; 3] = [b"/tmp/", b"/var/folders/", b"/tasks/"];
    for w in tail.split(|&c| !in_word(c)) {
        if anchors.iter().any(|a| at(w, 0, a).is_some()) {
            word_paths(w).into_iter().for_each(|p| found.add(p));
        }
    }
    if let Some(t) = temp_folder(tmpdir) {
        let under = util::join(&[t, b"/"]);
        let mut pos = 0;
        while let Some(s) = at(&tail, pos, &under) {
            let rest = &tail[s + under.len()..];
            let n = rest.iter().take_while(|&&c| in_word(c)).count();
            pos = s + 1;
            if n > 0 {
                pos = s + under.len() + n;
                found.add(&tail[s..pos]);
            }
        }
    }
    found.list
}
