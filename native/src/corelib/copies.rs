//! copies: finding a session's saved copies (plugin/helper/lib/copies.pm `find`, `session_copies`,
//! `prev_copy`). The rest of copies.pm comes with the hooks and the skills.

use super::rc::RunCtx;
use super::{frontmatter, util};
use crate::jsonc::{PStr, Val};
use crate::plat::fs;

/// A saved copy: its file, and its frontmatter's `date` in epoch seconds (0 when it has none that
/// reads as a time).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedCopy {
    pub path: PStr,
    pub epoch: f64,
    /// copies::is_pointer: a saved file that holds no summary text.
    pub pointer: bool,
    /// Its frontmatter as frontmatter::read gives it (`nonce`, `transcript_path`, `verdict`, ...).
    pub front: Val,
}

/// `$NO_TEXT`: a pointer's `summary_text`.
pub const NO_TEXT: &str = "not saved";

/// copies::is_pointer: a saved file that holds no summary text.
pub fn is_pointer(front: &Val) -> bool {
    util::plain_at(front, "summary_text").is_some_and(|t| util::is(&t, NO_TEXT))
}

/// How many bytes at the start of `b` are `ok`.
fn run(b: &[u8], ok: fn(&u8) -> bool) -> usize {
    b.iter().take_while(|c| ok(c)).count()
}

/// `<stamp>_<sid8>[-a<agent>]_c<n>-<slug>.md`, as the pattern of session_copies takes it (its `$`
/// also takes one newline after the name).
fn is_copy_name(name: &[u8], sid8: &[u8]) -> bool {
    copy_name(name.strip_suffix(b"\n").unwrap_or(name), sid8).is_some()
}

/// What follows `<stamp>_` in a file name.
pub(super) fn after_stamp(name: &[u8]) -> Option<&[u8]> {
    const STAMP: &[u8] = b"0000-00-00_00-00-00_";
    let (stamp, rest) = name.split_at_checked(STAMP.len())?;
    let same = stamp.iter().zip(STAMP).all(|(c, s)| match s {
        b'0' => c.is_ascii_digit(),
        _ => c == s,
    });
    same.then_some(rest)
}

fn copy_name(name: &[u8], sid8: &[u8]) -> Option<()> {
    let mut rest = after_stamp(name)?.strip_prefix(sid8)?;
    if let Some(agent) = rest.strip_prefix(b"-a") {
        let n = run(agent, u8::is_ascii_alphanumeric);
        rest = agent.get(n..).filter(|_| n > 0)?;
    }
    let rest = rest.strip_prefix(b"_c")?;
    let digits = run(rest, u8::is_ascii_digit);
    let rest = rest[digits..].strip_prefix(b"-")?;
    let slug = run(rest, |c| matches!(c, b'0'..=b'9' | b'a'..=b'z' | b'-'));
    (digits > 0 && slug > 0 && &rest[slug..] == b".md").then_some(())
}

/// The names in a folder that do not start with a dot.
fn shown(dir: &[u8]) -> Vec<Vec<u8>> {
    let mut names = util::list_dir(dir);
    names.retain(|n| !n.starts_with(b"."));
    names
}

/// The buckets of every read root, and `extra`, that hold `end` as a folder.
fn buckets(rc: &RunCtx, extra: Option<&PStr>, end: &[u8]) -> Vec<PStr> {
    let holds = |b: &PStr| fs::path(&util::join(&[&b.b, end])).is_dir();
    let mut out: Vec<PStr> = Vec::new();
    for root in rc.read_roots() {
        for repo in shown(root) {
            let repo = util::join(&[root, b"/", &repo]);
            for topic in shown(&repo) {
                out.push(PStr::bytes(&util::join(&[&repo, b"/", &topic])));
            }
        }
    }
    out.retain(holds);
    if let Some(b) = extra.filter(|b| holds(b)) {
        // Perl's hash of buckets has each name once, in the form it was last given
        out.retain(|x| !util::eq(x, b));
        out.push(b.clone());
    }
    out
}

/// The session's files in these folders whose name is `named` and whose frontmatter is `own`, oldest
/// first.
fn files_of(
    sid: &[u8],
    dirs: Vec<PStr>,
    named: impl Fn(&PStr, &[u8]) -> bool,
    own: impl Fn(&Val) -> bool,
) -> Vec<SavedCopy> {
    let mut out = Vec::new();
    for dir in &dirs {
        for name in util::list_dir(&dir.b) {
            let path = util::cat(&[dir, &PStr::bytes(&name)]);
            if !named(&path, &name) {
                continue;
            }
            let Some(mut raw) = fs::read_file(&path.b, Some(8192)) else {
                continue;
            };
            // a block that the limit cut off is read as if it ended there
            if !raw.windows(5).any(|w| w == b"\n---\n") {
                raw.extend_from_slice(b"\n---\n");
            }
            let Some(front) = frontmatter::read(&raw) else {
                continue;
            };
            let id = front.get("session_id").and_then(util::scalar);
            if id.is_none_or(|v| v.b != sid) || !own(&front) {
                continue;
            }
            out.push(SavedCopy {
                path,
                epoch: util::epoch_of(front.get("date")).unwrap_or(0.0),
                pointer: is_pointer(&front),
                front,
            });
        }
    }
    out.sort_by(|a, b| {
        a.epoch
            .total_cmp(&b.epoch)
            .then_with(|| a.path.key_form().cmp(&b.path.key_form()))
    });
    out
}

/// Whether a key of the frontmatter reads as `want`.
fn says(front: &Val, key: &str, want: &str) -> bool {
    let v = front.get(key).and_then(util::scalar);
    v.is_some_and(|v| util::is(&v, want))
}

fn sid8(sid: &[u8]) -> &[u8] {
    &sid[..sid.len().min(8)]
}

/// copies::session_copies: the copies of the session, oldest first, in every bucket of every read
/// root and in `extra`. `actor`: `main`, or any other word for the sub-agents'.
pub fn session_copies(
    rc: &RunCtx,
    sid: &[u8],
    actor: &str,
    extra: Option<&PStr>,
) -> Vec<SavedCopy> {
    let main = actor == "main";
    let folder = PStr::ascii(if main {
        "/compact/"
    } else {
        "/compact/subagents/"
    });
    let dirs = buckets(rc, extra, b"/compact");
    files_of(
        sid,
        dirs.iter().map(|b| util::cat(&[b, &folder])).collect(),
        |_, name| is_copy_name(name, sid8(sid)),
        |front| !main || says(front, "actor", "main"),
    )
}

/// copies::session_handoffs: the session's own published handoffs, oldest first, at the top of the
/// same buckets: neither an imported copy nor a repository export.
pub fn session_handoffs(rc: &RunCtx, sid: &[u8], extra: Option<&PStr>) -> Vec<SavedCopy> {
    let dirs = buckets(rc, extra, b"");
    let named = |path: &PStr, name: &[u8]| {
        let name = name.strip_suffix(b"\n").unwrap_or(name);
        let rest = after_stamp(name).and_then(|r| r.strip_prefix(sid8(sid)));
        let slug = rest.and_then(|r| r.strip_prefix(b"_")?.strip_suffix(b".md"));
        // (a FIFO of that name is not opened)
        slug.is_some_and(|s| !s.is_empty()) && fs::path(&path.b).is_file()
    };
    let own = |front: &Val| {
        let from = front.get("imported_from").and_then(util::scalar);
        says(front, "kind", "handoff")
            && from.is_none_or(|f| f.b.is_empty())
            && !says(front, "export", "repo")
    };
    let slash = PStr::ascii("/");
    files_of(
        sid,
        dirs.iter().map(|b| util::cat(&[b, &slash])).collect(),
        named,
        own,
    )
}

/// `@SLOTS`: the folders of a bucket that hold copies.
pub const SLOTS: [&str; 3] = ["compact", "compact/subagents", "compact/unattributed"];

/// copies::find: the first copy in the bucket whose name ends in this id (`/[-_]<id6>\.md$/`).
pub fn find(bucket: &PStr, id6: &[u8]) -> Option<PStr> {
    let ours = |name: &Vec<u8>| {
        let name = name.strip_suffix(b"\n").unwrap_or(name);
        let stem = name.strip_suffix(b".md").and_then(|n| n.strip_suffix(id6));
        matches!(stem, Some([.., b'-' | b'_']))
    };
    SLOTS.iter().find_map(|s| {
        let dir = util::cat(&[bucket, &PStr::ascii(&format!("/{s}"))]);
        let name = util::list_dir(&dir.b).into_iter().find(ours)?;
        Some(util::cat(&[&dir, &PStr::ascii("/"), &PStr::bytes(&name)]))
    })
}

/// copies::prev_copy: the session's newest main copy; with `text`, None when that one is a pointer.
pub fn prev_copy(rc: &RunCtx, sid: &[u8], bucket: &PStr, text: bool) -> Option<PStr> {
    let last = session_copies(rc, sid, "main", Some(bucket)).pop()?;
    (!(text && last.pointer)).then_some(last.path)
}
