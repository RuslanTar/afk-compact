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
use std::io::ErrorKind::{NotADirectory, NotFound};
use std::io::{BufRead, BufReader, Read, Seek};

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

impl Call {
    pub fn new(tool: S, text: S) -> Call {
        let epoch = None;
        Call { tool, text, epoch }
    }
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

/// The refused calls of a session, oldest first. `whole`: false when a file or a folder could not be read
/// to its end, so that there may be more of them (Perl goes on without a word).
#[derive(Debug, Default)]
pub struct Calls {
    pub l: Vec<Call>,
    pub whole: bool,
}

/// transcript::denied_calls.
pub fn denied_calls(path: &[u8], sid: &[u8]) -> Calls {
    let whole = true;
    let mut out = Calls { l: vec![], whole };
    out.file(path);
    for f in out.agent_files(path, sid) {
        out.file(&f);
    }
    let at = |c: &Call| c.epoch.unwrap_or(0.0);
    out.l.sort_by(|a, b| at(a).total_cmp(&at(b)));
    out
}

/// Each line of a file that `want` takes, decoded: main or sidechain rows of that `type`. False when the
/// file could not be read to its end.
fn rows(
    f: &mut impl BufRead,
    kind: &str,
    want: impl Fn(&[u8]) -> bool,
    mut each: impl FnMut(&Val),
) -> bool {
    let mut line = Vec::new();
    loop {
        line.clear();
        match f.read_until(b'\n', &mut line) {
            Ok(0) => return true,
            Ok(_) => {}
            Err(_) => return false,
        }
        if want(&line)
            && let Ok(j) = jsonc::decode(&line)
            && util::is_hash(&j)
            && is(j.get("type"), kind)
        {
            each(&j);
        }
    }
}

impl Calls {
    /// The names in a folder; none when it is not there.
    fn names(&mut self, dir: &[u8]) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        match std::fs::read_dir(fs::path(dir)) {
            Ok(l) => {
                for e in l {
                    match e {
                        Ok(e) => out.push(fs::os_text(&e.file_name())),
                        Err(_) => self.whole = false,
                    }
                }
            }
            Err(e) => self.whole &= matches!(e.kind(), NotFound | NotADirectory),
        }
        out.sort();
        out
    }

    /// transcript::_denied_agent_files.
    fn agent_files(&mut self, path: &[u8], sid: &[u8]) -> Vec<Vec<u8>> {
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
            let w = util::join(&[&d, b"/workflows"]);
            let plain = |r: &[u8]| {
                r.iter().all(|c| word(c) || *c == b'.') && !matches!(r, b"" | b"." | b"..")
            };
            let runs = self.names(&w).into_iter().filter(|r| plain(r));
            let runs: Vec<_> = runs.map(|r| util::join(&[&w, b"/", &r])).collect();
            for d in std::iter::once(d).chain(runs) {
                let l = self.names(&d).into_iter().filter(|n| agent(n));
                out.extend(l.map(|n| util::join(&[&d, b"/", &n])));
            }
            if !out.is_empty() {
                break;
            }
        }
        out.truncate(AGENT_FILES_MAX);
        out
    }

    fn file(&mut self, path: &[u8]) {
        match std::fs::File::open(fs::path(path)) {
            Ok(f) => self.read(f),
            Err(_) => self.whole = false,
        }
    }

    /// transcript::_denied_in_file: the results first, then the calls they refuse, in the same open file:
    /// its path may name another one by then. What was found before a read that failed stays.
    fn read(&mut self, f: impl Read + Seek) {
        let mut f = BufReader::with_capacity(1 << 16, f);
        let mut res: HashMap<S, Option<f64>> = HashMap::new();
        let hinted =
            |l: &[u8]| holds(l, b"\"tool_use_id\"") && HINTS.iter().any(|h| holds(l, h.as_bytes()));
        self.whole &= rows(&mut f, "user", hinted, |j| {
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
        });
        if res.is_empty() {
            return;
        }
        if f.rewind().is_err() {
            self.whole = false;
            return;
        }
        let ids: Vec<Vec<u8>> = res.keys().map(|k| k.0.b.clone()).collect();
        let calls = |l: &[u8]| holds(l, b"\"tool_use\"") && ids.iter().any(|i| holds(l, i));
        let out = &mut self.l;
        self.whole &= rows(&mut f, "assistant", calls, |j| {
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
        });
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Error, Result, SeekFrom};

    const RESULT: &str = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","is_error":true,"content":"Permission to use Bash has been denied"}]}}"#;
    const CALL: &str = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"git push origin main"}}]}}"#;

    fn texts(c: &Calls) -> Vec<String> {
        let one = |c: &Call| String::from_utf8_lossy(&c.text.0.b).into_owned();
        c.l.iter().map(one).collect()
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("store-denied-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A file whose path names another file from the second pass on.
    struct Replaced(std::fs::File, std::path::PathBuf);
    impl Read for Replaced {
        fn read(&mut self, b: &mut [u8]) -> Result<usize> {
            self.0.read(b)
        }
    }
    impl Seek for Replaced {
        fn seek(&mut self, to: SeekFrom) -> Result<u64> {
            let new = self.1.with_extension("new");
            std::fs::write(&new, "{}\n")?;
            std::fs::rename(&new, &self.1)?;
            self.0.seek(to)
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_transcript_replaced_between_the_passes_keeps_its_refusals() {
        let d = folder("replaced");
        let p = d.join("t.jsonl");
        std::fs::write(&p, format!("{CALL}\n{RESULT}\n")).unwrap();
        let mut c = Calls {
            l: vec![],
            whole: true,
        };
        c.read(Replaced(std::fs::File::open(&p).unwrap(), p.clone()));
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            "{}\n",
            "it was replaced"
        );
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(texts(&c), ["git push origin main"]);
        assert!(c.whole);
    }

    /// Reads fail from a place on, from the `pass`-th pass on.
    struct Broken {
        f: Cursor<Vec<u8>>,
        at: u64,
        pass: usize,
    }
    impl Read for Broken {
        fn read(&mut self, b: &mut [u8]) -> Result<usize> {
            let left = self.at.saturating_sub(self.f.position());
            if self.pass == 0 {
                if left == 0 {
                    return Err(Error::other("a read error"));
                }
                let n = b.len().min(usize::try_from(left).unwrap());
                return self.f.read(&mut b[..n]);
            }
            self.f.read(b)
        }
    }
    impl Seek for Broken {
        fn seek(&mut self, to: SeekFrom) -> Result<u64> {
            self.pass = self.pass.saturating_sub(1);
            self.f.seek(to)
        }
    }

    #[test]
    fn a_read_error_keeps_the_refusals_before_it() {
        let text = format!("{CALL}\n{RESULT}\n{{}}\n{{}}\n");
        let at = u64::try_from(text.len() - 3).unwrap();
        for pass in [0, 1] {
            let f = Cursor::new(text.clone().into_bytes());
            let mut c = Calls {
                l: vec![],
                whole: true,
            };
            c.read(Broken { f, at, pass });
            assert_eq!(texts(&c), ["git push origin main"], "pass {pass}");
            assert!(!c.whole, "pass {pass}");
        }
    }

    /// The main transcript cannot be read (a folder stands there): the subagents' refusals count.
    #[cfg(unix)]
    #[test]
    fn one_file_that_cannot_be_read_hides_no_other() {
        let d = folder("agents");
        let main = d.join("s1.jsonl");
        let sub = d.join("s1/subagents");
        std::fs::create_dir_all(&main).unwrap();
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("agent-a.jsonl"), format!("{CALL}\n{RESULT}\n")).unwrap();
        let c = denied_calls(&fs::os_text(main.as_os_str()), b"s1");
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(texts(&c), ["git push origin main"]);
        assert!(!c.whole);
    }
}
