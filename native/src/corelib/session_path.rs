//! Where a session's transcript is (plugin/helper/lib/skills/approvals.pm `transcript_path`,
//! skills/jobs.pm `transcript_of`), by its folders and its per-process records (skills/ctx.pm `records`).
//!
//! `roots` are the handoff roots to read, the effective one first (`RunCtx::read_roots`).

use super::{sessions, spelled, util};
use crate::args::SidForm;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;

/// skills::util::abs_path: a path as an absolute one with its links followed, as text; where Perl's
/// Cwd::abs_path has no answer, the path joined to the current folder. None for an empty one.
pub fn abs_path(p: &PStr) -> Option<PStr> {
    if p.b.is_empty() {
        return None;
    }
    let env = |k: &str| util::text(&util::env(k).unwrap_or_default());
    let mut p = p.clone();
    if p.b == b"~" || p.b.starts_with(b"~/") {
        let rest = PStr {
            b: p.b[1..].to_vec(),
            utf8: p.utf8,
        };
        p = util::cat(&[&env("HOME"), &rest]);
    }
    if !util::is_abs(&p.b) {
        let cwd = util::text(&fs::here().unwrap_or_default());
        p = util::cat(&[&cwd, &PStr::ascii("/"), &p]);
    }
    Some(util::abs_path(&p.b).map_or(p, |r| util::text(&r)))
}

/// `s/[^A-Za-z0-9]/-/g`: a folder's name under `projects`: a dash for each other character of a text, for
/// each other byte of bytes; the text's kind stays.
pub fn slug(p: &PStr) -> PStr {
    let one = |c: u64| match u8::try_from(c) {
        Ok(c) if c.is_ascii_alphanumeric() => char::from(c),
        _ => '-',
    };
    let slug: String = p.code_points().into_iter().map(one).collect();
    PStr {
        b: slug.into_bytes(),
        utf8: p.utf8,
    }
}

/// `<config dir>/projects/<slug>/<sid>.jsonl`, when that is a file.
fn transcript_in(folder: &PStr, sid: &[u8]) -> Option<PStr> {
    let env = |k: &str| util::env(k).map(|v| util::text(&v));
    let home = || {
        let home = env("HOME").unwrap_or_else(|| PStr::ascii(""));
        util::cat(&[&home, &PStr::ascii("/.claude")])
    };
    let p = util::cat(&[
        &env("CLAUDE_CONFIG_DIR").unwrap_or_else(home),
        &PStr::ascii("/projects/"),
        &slug(folder),
        &PStr::ascii("/"),
        &PStr::bytes(sid),
        &PStr::ascii(".jsonl"),
    ]);
    fs::path(&p.b).is_file().then_some(p)
}

/// skills::ctx::records' entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub pid: Vec<u8>,
    pub epoch: Vec<u8>,
    pub live: bool,
    pub sid8: Vec<u8>,
    pub path: Vec<u8>,
    /// The record's object; an empty one when it holds none.
    pub data: Val,
}

/// The pid, the epoch, whether it is a live- one, the sid8.
type Name<'a> = (&'a [u8], &'a [u8], bool, &'a [u8]);

/// `<pid>-<epoch>.<live|ended>-<sid8>.json`: its parts.
fn record_name(name: &[u8]) -> Option<Name<'_>> {
    let (pid, rest) = util::digits(name);
    let (epoch, rest) = util::digits(rest.strip_prefix(b"-")?);
    let (live, rest) = match rest.strip_prefix(b".live-") {
        Some(rest) => (true, rest),
        None => (false, rest.strip_prefix(b".ended-")?),
    };
    let sid8 = rest.strip_suffix(b".json")?;
    let word = |c: &u8| c.is_ascii_digit() || c.is_ascii_lowercase();
    let ok = !pid.is_empty() && !epoch.is_empty() && !sid8.is_empty() && sid8.iter().all(word);
    ok.then_some((pid, epoch, live, sid8))
}

/// skills::ctx::records: the per-process records of every session, or of the ones with this sid8; a name
/// that two roots have counts once, the first root's.
pub fn records(roots: &[&[u8]], only: Option<&[u8]>) -> Vec<Record> {
    let mut out = Vec::new();
    let mut seen: Vec<Vec<u8>> = Vec::new();
    for dir in roots
        .iter()
        .filter(|r| !r.is_empty())
        .map(|r| sessions::by_pid(r))
    {
        for name in util::list_dir(&dir) {
            let Some((pid, epoch, live, sid8)) = record_name(&name) else {
                continue;
            };
            if only.is_some_and(|o| o != sid8) || seen.contains(&name) {
                continue;
            }
            let path = util::join(&[&dir, b"/", &name]);
            let raw = fs::read_file_skills(&path, Some(65536));
            let data = raw.and_then(|r| jsonc::decode(&r).ok());
            let mut data = data.filter(util::is_hash).unwrap_or(Val::Map(Vec::new()));
            spelled::turn(&mut data, &spelled::RECORD, spelled::To::Host);
            out.push(Record {
                pid: pid.to_vec(),
                epoch: epoch.to_vec(),
                live,
                sid8: sid8.to_vec(),
                path,
                data,
            });
            seen.push(name);
        }
    }
    out
}

/// skills::jobs::transcript_of: the session's transcript by the cwd of its process records and by `cwd`
/// (the job's), these sorted.
pub fn transcript_of(roots: &[&[u8]], sid: &[u8], cwd: Option<&PStr>) -> Option<PStr> {
    let mut cwds: Vec<PStr> = cwd.into_iter().cloned().collect();
    for r in records(roots, None) {
        let id = r.data.get("session_id").and_then(util::scalar);
        if id.is_some_and(|id| util::eq(&id, &PStr::bytes(sid))) {
            cwds.extend(r.data.get("cwd").and_then(util::scalar));
        }
    }
    cwds.sort_by(|a, b| a.key_form().cmp(&b.key_form()));
    cwds.dedup_by(|a, b| util::eq(a, b));
    cwds.iter().find_map(|c| transcript_in(c, sid))
}

/// skills::approvals::transcript_path: the session's transcript by these folders, as given and with
/// their links followed, then by its records (`roots` None: Perl's call without a context).
pub fn transcript_path(roots: Option<&[&[u8]]>, sid: &[u8], cwds: &[&PStr]) -> Option<PStr> {
    if !SidForm::Ctx.valid(sid) {
        return None;
    }
    let both = |c: &&PStr| [Some((*c).clone()), abs_path(c)];
    let folders = cwds.iter().flat_map(both).flatten();
    let own = folders
        .filter(|c| !c.b.is_empty())
        .find_map(|c| transcript_in(&c, sid));
    own.or_else(|| transcript_of(roots?, sid, None))
}
