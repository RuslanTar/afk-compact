//! hook/actor: whose compaction a hook payload is (plugin/helper/cmd/hook.pl _sub_payload,
//! _subagent_how, _who, _subagent_skip).

use crate::corelib::rc::RunCtx;
use crate::corelib::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;

/// `/"<key>"\s*:\s*true/` in a line of bytes; `word`: and no word character after it.
pub fn says_true(line: &[u8], key: &str, word: bool) -> bool {
    let quoted = format!("\"{key}\"");
    let space = |b: &[u8]| b.iter().take_while(|c| matches!(c, 9..=13 | b' ')).count();
    let mut rest = line;
    while let Some(i) = crate::watch::io::find(rest, quoted.as_bytes()) {
        rest = &rest[i + quoted.len()..];
        let after = &rest[space(rest)..];
        let Some(after) = after.strip_prefix(b":") else {
            continue;
        };
        let after = after[space(after)..].strip_prefix(b"true");
        let part = |c: &u8| c.is_ascii_alphanumeric() || *c == b'_';
        if after.is_some_and(|a| !word || !a.first().is_some_and(part)) {
            return true;
        }
    }
    false
}

/// hook.pl _sub_payload: the payload's `agent_id` is a text with a character that is no blank. Any
/// other one reads as the main session's.
pub fn sub_payload(p: &Val) -> bool {
    util::plain_at(p, "agent_id").is_some_and(|a| util::has_nonspace(&a))
}

/// The payload's transcript path when it is a text that is not empty.
pub fn transcript(p: &Val) -> Option<PStr> {
    util::plain_at(p, "transcript_path").filter(|t| !t.b.is_empty())
}

/// `agent-([^/]*)\.jsonl` as the path's last part: what is between.
fn agent_file(path: &[u8]) -> Option<&[u8]> {
    let name = path.rsplit(|c| *c == b'/').next()?;
    name.strip_prefix(b"agent-")?.strip_suffix(b".jsonl")
}

/// hook.pl _subagent_how: a subagent's compaction whose payload names none, told by its transcript:
/// `path`, or `sidechain` when its first row is one.
pub fn subagent_how(p: &Val) -> Option<&'static str> {
    let tp = transcript(p)?;
    let mut parts = tp.b.rsplit(|c| *c == b'/');
    let (last, dir) = (parts.next().unwrap_or(b""), parts.next());
    if (!last.is_empty() && dir == Some(b"subagents")) || agent_file(&tp.b).is_some() {
        return Some("path");
    }
    let head = fs::read_file(&tp.b, Some(65536))?;
    let first = head.split(|c| *c == b'\n').next().unwrap_or(b"");
    says_true(first, "isSidechain", true).then_some("sidechain")
}

/// hook.pl _who: None: the payload names no actor (the main session, or a subagent whose payload is
/// written like its); else the subagent's id, empty when only its transcript shows it is one.
pub fn who(p: &Val) -> Option<PStr> {
    if sub_payload(p) {
        return util::plain_at(p, "agent_id");
    }
    subagent_how(p)?;
    let tp = transcript(p)?;
    let id = agent_file(&tp.b).unwrap_or(b"");
    Some(PStr {
        b: id.to_vec(),
        utf8: tp.utf8,
    })
}

/// hook.pl _subagent_skip: whether the transcript shows a subagent; one `rulings_subagent` row then.
pub fn subagent_skip(rc: &mut RunCtx, p: &Val, hook: &str) -> bool {
    let Some(how) = subagent_how(p) else {
        return false;
    };
    let row = vec![("hook", jsonc::s(hook)), ("how", jsonc::s(how))];
    rc.emit("rulings_subagent", row);
    true
}
