//! copies: finding a session's saved copies (plugin/helper/lib/copies.pm `find`, `session_copies`,
//! `prev_copy`). The rest of copies.pm comes with the hooks and the skills.

use super::rc::RunCtx;
use super::{frontmatter, util};
use crate::jsonc::{PStr, Val};
use crate::plat::fs;
use crate::rx::{Flags, Hay, Rx};
use crate::timefmt;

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

fn copy_name(name: &[u8], sid8: &[u8]) -> Option<()> {
    const STAMP: &[u8] = b"0000-00-00_00-00-00_";
    let (stamp, rest) = name.split_at_checked(STAMP.len())?;
    let same = stamp.iter().zip(STAMP).all(|(c, s)| match s {
        b'0' => c.is_ascii_digit(),
        _ => c == s,
    });
    let mut rest = rest.strip_prefix(sid8).filter(|_| same)?;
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

/// util::parse_iso of a copy's date. In a text of characters its `\d` takes every Unicode digit, and
/// the number Perl makes of such digits ends at the first one outside ASCII (none: 0).
fn epoch_of(date: &PStr) -> Option<f64> {
    if !date.utf8 || date.b.is_ascii() {
        return timefmt::parse_iso(std::str::from_utf8(&date.b).ok()?);
    }
    const ISO: &str =
        r"^(\d{4})-(\d\d)-(\d\d)[T ](\d\d):(\d\d):(\d\d)(?:\.(\d+))?(?:(Z)|([+-])(\d\d):?(\d\d))?$";
    let re = Rx::new(&PStr::ascii(ISO), Flags::default()).ok()?;
    let groups = re.captures_at(&Hay::new(date), 0).ok()??;
    let text = |i: usize| groups.get(i).copied().flatten().map(|(s, e)| &date.b[s..e]);
    let digits = |i: usize| {
        let t = text(i).unwrap_or_default();
        String::from_utf8_lossy(&t[..run(t, u8::is_ascii_digit)]).into_owned()
    };
    let mut iso = format!(
        "{:0>4}-{:0>2}-{:0>2}T{:0>2}:{:0>2}:{:0>2}",
        digits(1),
        digits(2),
        digits(3),
        digits(4),
        digits(5),
        digits(6)
    );
    if !digits(7).is_empty() {
        iso += &format!(".{}", digits(7));
    }
    if text(8).is_some() {
        iso.push('Z');
    } else if let Some(sign) = text(9) {
        let sign = String::from_utf8_lossy(sign);
        iso += &format!("{sign}{:0>2}:{:0>2}", digits(10), digits(11));
    }
    timefmt::parse_iso(&iso)
}

/// The names in a folder that do not start with a dot.
fn shown(dir: &[u8]) -> Vec<Vec<u8>> {
    let mut names = util::list_dir(dir);
    names.retain(|n| !n.starts_with(b"."));
    names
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
    let holds = |b: &PStr| fs::path(&util::join(&[&b.b, b"/compact"])).is_dir();
    let mut buckets: Vec<PStr> = Vec::new();
    for root in rc.read_roots() {
        for repo in shown(root) {
            let repo = util::join(&[root, b"/", &repo]);
            for topic in shown(&repo) {
                buckets.push(PStr::bytes(&util::join(&[&repo, b"/", &topic])));
            }
        }
    }
    buckets.retain(holds);
    if let Some(b) = extra.filter(|b| holds(b)) {
        // Perl's hash of buckets has each name once, in the form it was last given
        buckets.retain(|x| !util::eq(x, b));
        buckets.push(b.clone());
    }
    let sid8 = &sid[..sid.len().min(8)];
    let folder = PStr::ascii(if main {
        "/compact/"
    } else {
        "/compact/subagents/"
    });
    let mut out = Vec::new();
    for b in &buckets {
        let dir = util::cat(&[b, &folder]);
        for name in util::list_dir(&dir.b) {
            if !is_copy_name(&name, sid8) {
                continue;
            }
            let path = util::cat(&[&dir, &PStr::bytes(&name)]);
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
            let at = |k: &str| front.get(k).and_then(util::scalar);
            let is = |k: &str, want: &[u8]| at(k).is_some_and(|v| v.b == want);
            if !is("session_id", sid) || (main && !is("actor", b"main")) {
                continue;
            }
            let epoch = at("date").and_then(|d| epoch_of(&d)).unwrap_or(0.0);
            out.push(SavedCopy {
                path,
                epoch,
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
