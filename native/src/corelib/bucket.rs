//! bucket: the folder of a session's handoffs (plugin/helper/lib/bucket.pm): the session's pin, its
//! predecessor's (one hop), the ticket in the branch, the topic, else `general`. Never asks, never
//! writes a pin. A pin or lineage file is read from the effective root, else from the legacy one;
//! the path is always under the effective root.
//!
//! A name that is a character string (a ticket or a pin's session id with a character outside ASCII
//! in the text around it) joined to the root's bytes encodes the path twice, as in Perl: both
//! helpers must find the same folder (native/README.md, "Slice A's shared base").

use super::git::{self, Where};
use super::rc::RunCtx;
use super::settings_rules::{TicketRe, Unsupported, ticket, ticket_re};
use super::userre::{Capture, Entry, Pattern};
use super::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;

/// What chose the bucket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Pin,
    PinLineage,
    Branch,
    Topic,
    General,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Pin => "pin",
            Source::PinLineage => "pin-lineage",
            Source::Branch => "branch",
            Source::Topic => "topic",
            Source::General => "general",
        }
    }
}

/// bucket::resolve's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Bucket {
    /// `<root>/<rel>`: a file is named by its bytes.
    pub path: PStr,
    pub rel: PStr,
    pub source: Source,
    pub repo: Vec<u8>,
    pub at: Where,
}

/// `<root>/.sessions/<sid><end>`.
fn session_file(root: &[u8], sid: &PStr, end: &str) -> Vec<u8> {
    let parts = [
        &PStr::bytes(root),
        &PStr::ascii("/.sessions/"),
        sid,
        &PStr::ascii(end),
    ];
    util::cat(&parts).b
}

/// `..` as a whole part of the path; `$` also takes the place before a final newline.
fn climbs(b: &[u8]) -> bool {
    let body = b.strip_suffix(b"\n").unwrap_or(b);
    b.split(|&c| c == b'/').any(|p| p == b"..") || body.split(|&c| c == b'/').any(|p| p == b"..")
}

/// `s{^/+|/+$}{}g`, with the same `$`.
fn no_outer_slashes(b: &[u8]) -> Vec<u8> {
    let start = b.iter().take_while(|&&c| c == b'/').count();
    let b = &b[start..];
    let (body, end) = match b.strip_suffix(b"\n") {
        Some(body) => (body, &b"\n"[..]),
        None => (b, &b""[..]),
    };
    let keep = body
        .iter()
        .rposition(|&c| c != b'/')
        .map_or(0, |last| last + 1);
    [&body[..keep], end].concat()
}

/// bucket::_pin_bucket: the bucket a root's pin of this session names, relative to that root.
pub fn pin_bucket(root: &[u8], sid: &PStr) -> Option<Vec<u8>> {
    if sid.b.is_empty() {
        return None;
    }
    let raw = fs::read_file(&session_file(root, sid, ".json"), None)?;
    let j = jsonc::decode(&raw).ok().filter(util::is_hash)?;
    let b = match j.get("bucket")? {
        h if util::is_hash(h) => util::plain_at(h, "path"),
        v => util::plain(v),
    };
    let mut b = fs::expand_tilde(&b.filter(|b| !b.b.is_empty())?.b);
    if b.starts_with(b"/") {
        let c = fs::clean_path(&b, None)?;
        let whole = [&c[..], b"/"].concat();
        if !whole.starts_with(&[root, b"/"].concat()) {
            return None;
        }
        b = c.get(root.len() + 1..).unwrap_or(b"").to_vec();
    }
    let b = no_outer_slashes(&b);
    (!b.is_empty() && !climbs(&b)).then_some(b)
}

/// bucket::_pin_of: the bucket of the first read root that holds the session's pin; None too when
/// that pin names no bucket (the effective root's pin wins even then).
pub fn pin_of(rc: &RunCtx, sid: &PStr) -> Option<Vec<u8>> {
    if sid.b.is_empty() {
        return None;
    }
    let holds = |r: &&[u8]| fs::path(&session_file(r, sid, ".json")).exists();
    let root = rc.read_roots().into_iter().find(holds)?;
    pin_bucket(root, sid)
}

/// bucket::slug: lower case, runs of anything but letters and digits as one `-`, 48 at most.
pub fn slug(s: &PStr) -> String {
    let mut out = String::new();
    for c in util::lc(s).b {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(char::from(c));
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let mut out = out.trim_end_matches('-').to_string();
    out.truncate(48);
    out
}

/// settings::ticket of a branch, the user's own pattern under userre's time bound.
pub(crate) fn branch_ticket(rc: &mut RunCtx, branch: &PStr) -> Result<Option<PStr>, Unsupported> {
    let re = ticket_re(rc.settings.value("ticket_pattern"));
    if matches!(re, TicketRe::Unsupported) {
        return Err(Unsupported);
    }
    rc.with_re(|user, ses| {
        ticket(branch, &re, &mut |rx, s| {
            let e = Entry {
                re: Pattern::Re(rx.clone()),
                at: 1,
            };
            match user.capture(ses, "ticket_pattern", &e, s) {
                Capture::Match { whole, first } => Ok(Some(vec![Some(whole), first])),
                Capture::NoMatch | Capture::Stopped => Ok(None),
                Capture::Unsupported => Err(Unsupported),
            }
        })
    })
}

/// bucket::resolve. `at`: the caller's git::where, else the cwd is asked. An error only for a
/// ticket_pattern this helper cannot match, which `RunCtx::init` has refused before.
pub fn resolve(
    rc: &mut RunCtx,
    sid: &[u8],
    cwd: Option<&[u8]>,
    topic: Option<&PStr>,
    at: Option<Where>,
) -> Result<Bucket, Unsupported> {
    let root = rc.root().unwrap_or(b"").to_vec();
    let at = at.unwrap_or_else(|| git::where_is(&git::Host, cwd, git::TIMEOUT_MS));
    let repo = at
        .repo
        .clone()
        .or_else(|| cwd.map(fs::basename))
        .filter(|r| !r.is_empty() && r != b"/")
        .unwrap_or_else(|| b"general".to_vec());
    let sid = PStr::bytes(sid);
    let under = |name: &PStr| util::cat(&[&PStr::bytes(&repo), &PStr::ascii("/"), name]);
    let previous = |rc: &RunCtx| {
        let raw = rc
            .read_roots()
            .into_iter()
            .find_map(|r| fs::read_file(&session_file(r, &sid, ".lineage.json"), None))?;
        let l: Val = jsonc::decode(&raw).ok().filter(util::is_hash)?;
        let prev = util::scalar(l.get("previous_session_id")?)?;
        if util::is(&prev, "unknown") {
            return None;
        }
        pin_of(rc, &prev)
    };
    let (rel, source) = if let Some(b) = pin_of(rc, &sid) {
        (PStr::bytes(&b), Source::Pin)
    } else if let Some(b) = previous(rc) {
        (PStr::bytes(&b), Source::PinLineage)
    } else {
        let id = match &at.branch {
            Some(b) => branch_ticket(rc, b)?,
            None => None,
        };
        let topic = topic.map(slug).filter(|t| !t.is_empty());
        match (id, topic) {
            (Some(id), _) => (under(&id), Source::Branch),
            (None, Some(t)) => (under(&PStr::ascii(&t)), Source::Topic),
            (None, None) => (under(&PStr::ascii("general")), Source::General),
        }
    };
    Ok(Bucket {
        path: util::cat(&[&PStr::bytes(&root), &PStr::ascii("/"), &rel]),
        rel,
        source,
        repo,
        at,
    })
}
