//! denied: the tool calls of a session, its subagents and workflow agents included, that Claude Code
//! refused (plugin/helper/lib/transcript.pm `denied_calls` and what it asks): the auto-mode classifier, a
//! rule, a built-in safety check, the permission mode or the user at the prompt, not a hook. The text of a
//! call stays in memory: it tells which approval a denial covers, and is never logged or printed.

use super::perl::{S, holds, join};
use super::quotes::{blocks, content, hash, is, plain, row_epoch, text_of};
use crate::corelib::util;
use crate::jsonc::{self, Val};
use crate::plat::fs;
use std::collections::HashMap;
use std::io::{BufRead, BufReader};

/// `@DENIED`: the texts of a refusal, for versions that write no `permissionDecision`.
#[rustfmt::skip]
const DENIED: [&str; 12] = [
    r"\A\s*Permission for this action (?:was|has been) denied by (?:the )?(?:Claude Code )?auto[- ]mode classifier",
    r"\A\s*Permission to use \S+ (?:[\s\S]*? )?has been denied",
    r"\A\s*(?:<tool_use_error>\s*)?File is in a directory that is denied by your permission settings",
    r"\A\s*Permission for this command was denied by a built-in Claude Code safety check",
    r"\A\s*Claude requested permissions to write to [\s\S]+?, but you haven't granted it yet",
    r"\A\s*Claude requested permissions to edit [\s\S]+? which is a sensitive file",
    r"\A\s*This command requires approval",
    r"\A\s*This (?:Bash )?command contains multiple operations\. The following parts? requires? approval",
    r"\A\s*A [A-Za-z ]{1,40} in this command can't be checked before it runs",
    r"\A\s*\S+ (?:from|to) '[^\n]*?' was blocked by a deny rule",
    r"\A\s*The user doesn't want to proceed with this tool use",
    r"\A\s*Permission for this tool use[ ]was denied\. The tool use[ ]was rejected",
];

/// `@DENIED_HINTS`: words one of the texts above holds.
const HINTS: [&str; 9] = [
    "denied",
    "want to proceed",
    "haven't granted",
    "\"reject\"",
    "sensitive file",
    "requires approval",
    "require approval",
    "can't be checked",
    "deny rule",
];

const VALUE_MAX: usize = 200;
const TEXT_MAX: usize = 2000;
const AGENT_FILES_MAX: usize = 2000;

/// A refused call: its tool and the words of its input.
#[derive(Clone, Debug)]
pub struct Call {
    pub tool: S,
    pub text: S,
    epoch: Option<f64>,
}

/// transcript::_denied_class, as far as it is asked here: whether the result is a denial.
fn is_denied(j: &Val, text: Option<&S>, results: usize) -> bool {
    let pd = hash(j.get("permissionDecision")).filter(|_| results == 1);
    if let Some(pd) = pd
        && let Some(d) = plain(pd.get("decision"))
    {
        return d == "reject" && !is(pd.get("source"), "hook") && !is(pd.get("reasonType"), "hook");
    }
    text.is_some_and(|t| DENIED.iter().any(|p| t.m(*p, "")))
}

/// transcript::denied_calls, oldest first; None: the main transcript cannot be read.
pub fn denied_calls(path: &[u8], sid: &[u8]) -> Option<Vec<Call>> {
    if !fs::path(path).is_file() {
        return None;
    }
    let mut out = in_file(path)?;
    for f in agent_files(path, sid) {
        out.extend(in_file(&f).unwrap_or_default());
    }
    let at = |c: &Call| c.epoch.unwrap_or(0.0);
    out.sort_by(|a, b| at(a).total_cmp(&at(b)));
    Some(out)
}

/// transcript::_denied_agent_files.
fn agent_files(path: &[u8], sid: &[u8]) -> Vec<Vec<u8>> {
    let dir = fs::dirname(path);
    let name = fs::basename(path);
    let stem = name.strip_suffix(b".jsonl").unwrap_or(&name);
    let word = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-');
    let agent = |n: &[u8]| {
        let mid = n.strip_prefix(b"agent-");
        let mid = mid.and_then(|n| n.strip_suffix(b".jsonl"));
        mid.is_some_and(|m| !m.is_empty() && m.iter().all(word))
    };
    let mut out = Vec::new();
    for base in [stem, sid].into_iter().filter(|b| !b.is_empty()) {
        let d = util::join(&[&dir, b"/", base, b"/subagents"]);
        if !fs::path(&d).is_dir() {
            continue;
        }
        let mut add = |d: &[u8]| {
            let l = util::list_dir(d).into_iter().filter(|n| agent(n));
            out.extend(l.map(|n| util::join(&[d, b"/", &n])));
        };
        add(&d);
        let w = util::join(&[&d, b"/workflows"]);
        for run in util::list_dir(&w) {
            let plain = !run.is_empty() && run.iter().all(|c| word(c) || *c == b'.');
            let p = util::join(&[&w, b"/", &run]);
            if plain && run != b"." && run != b".." && fs::path(&p).is_dir() {
                add(&p);
            }
        }
        if !out.is_empty() {
            break;
        }
    }
    out.truncate(AGENT_FILES_MAX);
    out
}

/// Each line of a file that `want` takes, decoded: main or sidechain rows of that `type`.
fn rows(
    path: &[u8],
    kind: &str,
    want: impl Fn(&[u8]) -> bool,
    mut each: impl FnMut(&Val),
) -> Option<()> {
    let mut f = BufReader::with_capacity(1 << 16, std::fs::File::open(fs::path(path)).ok()?);
    let mut line = Vec::new();
    while f.read_until(b'\n', &mut line).ok()? > 0 {
        if want(&line)
            && let Ok(j) = jsonc::decode(&line)
            && util::is_hash(&j)
            && is(j.get("type"), kind)
        {
            each(&j);
        }
        line.clear();
    }
    Some(())
}

/// transcript::_denied_in_file.
fn in_file(path: &[u8]) -> Option<Vec<Call>> {
    let mut res: HashMap<S, Option<f64>> = HashMap::new();
    let hinted =
        |l: &[u8]| holds(l, b"\"tool_use_id\"") && HINTS.iter().any(|h| holds(l, h.as_bytes()));
    rows(path, "user", hinted, |j| {
        let tr = blocks(content(j), "tool_result");
        for it in &tr {
            let Some(id) = plain(it.get("tool_use_id")).filter(|i| !i.is_empty()) else {
                continue;
            };
            let c = it.get("content");
            let text = match c {
                Some(Val::Arr(_)) => Some(text_of(c)),
                c => plain(c),
            };
            if is_denied(j, text.as_ref(), tr.len()) {
                res.insert(id, row_epoch(j));
            }
        }
    })?;
    let mut out = Vec::new();
    if res.is_empty() {
        return Some(out);
    }
    let ids: Vec<Vec<u8>> = res.keys().map(|k| k.0.b.clone()).collect();
    let calls = |l: &[u8]| holds(l, b"\"tool_use\"") && ids.iter().any(|i| holds(l, i));
    rows(path, "assistant", calls, |j| {
        for it in blocks(content(j), "tool_use") {
            let Some(id) = plain(it.get("id")).filter(|i| res.contains_key(i)) else {
                continue;
            };
            let Some(tool) = plain(it.get("name")).filter(|t| !t.is_empty()) else {
                continue;
            };
            let epoch = res.remove(&id).flatten().or_else(|| row_epoch(j));
            let text = call_text(&tool, it.get("input"));
            out.push(Call { tool, text, epoch });
        }
    })?;
    Some(out)
}

/// transcript::_denied_text.
fn call_text(tool: &S, input: Option<&Val>) -> S {
    let t = match hash(input) {
        None => plain(input).unwrap_or_default(),
        Some(i) if *tool == "Bash" => plain(i.get("command")).unwrap_or_default(),
        Some(i)
            if ["Write", "Edit", "MultiEdit", "NotebookEdit"]
                .iter()
                .any(|t| tool == t) =>
        {
            let l = ["file_path", "notebook_path"].iter();
            join(" ", &l.filter_map(|k| plain(i.get(k))).collect::<Vec<_>>())
        }
        Some(i) => {
            let mut v = Vec::new();
            values(i, 0, &mut v);
            join(" ", &v)
        }
    };
    if t.len() > TEXT_MAX {
        t.head(TEXT_MAX)
    } else {
        t
    }
}

fn values(x: &Val, depth: usize, out: &mut Vec<S>) {
    if depth > 3 {
        return;
    }
    match x {
        Val::Map(m) | Val::Obj(m) => {
            let mut l: Vec<(S, &Val)> = m.iter().map(|(k, v)| (S(k.clone()), v)).collect();
            l.sort_by(|a, b| a.0.cmp(&b.0));
            l.iter().for_each(|(_, v)| values(v, depth + 1, out));
        }
        Val::Arr(l) => l.iter().for_each(|v| values(v, depth + 1, out)),
        x => out.extend(plain(Some(x)).filter(|x| x.len() <= VALUE_MAX)),
    }
}
