//! publish_base: the file the unchanged ledger lines of a draft come from (publish.pm `_newer_own`,
//! `_ledger_base`), the files that say which approvals are spent, and the saved copy begin recorded.

use super::perl::{S, fmt, s};
use super::sctx::{self, Sctx};
use super::stamps::sha256_file;
use super::store::{Doc, read_doc, stem_of};
use super::store_lists::{cut_off, imported, is_handoff, twin_buckets};
use super::sutil::{self, glue, str_at};
use super::{pins, stage};
use crate::corelib::util::{self, defined_at};
use crate::jsonc::{PStr, Val};
use crate::plat::fs;
use std::collections::HashMap;

/// The stage's record of the base (begin.rs); None: a stage of a version before 0.1.29.
fn record(s: &Val) -> Option<&Val> {
    s.get("ledger_base").filter(|r| util::is_hash(r))
}

/// The time of the base. A list or an object is its address in Perl, a number past every time: no file is newer.
fn epoch_of(r: Option<&Val>) -> Option<f64> {
    match r?.get("epoch")? {
        Val::Null => None,
        Val::Arr(_) | Val::Obj(_) | Val::Map(_) => Some(f64::INFINITY),
        e => Some(util::number_of(Some(e))),
    }
}

/// publish::_newer_own: the newest handoff this session saved in the stage's folder after the own chain's
/// file that begin took (all of them when it took none).
pub fn newer_own(c: &Sctx, s: &Val, bucket: &PStr, sid: &PStr, own: Option<&PStr>) -> Option<Doc> {
    let rec = record(s);
    let since = epoch_of(rec).or_else(|| {
        let d = read_doc(own.filter(|p| sutil::is_file(p))?)?;
        d.epoch.map(|e| e as f64)
    });
    let since = since.unwrap_or(0.0);
    let epoch = |d: &Doc| d.epoch.unwrap_or(0);
    // older files are not read; every time is looked at before the first read, as in Perl
    let mut paths = files(c, bucket);
    paths.retain(|p| {
        let m = std::fs::metadata(fs::path(&p.b)).ok();
        m.map_or(0, |m| sutil::mtime(&m)) as f64 >= since
    });
    // (one at a time: of the other sessions' files no text is kept)
    let own_handoff = |d: &Doc| {
        let who = d.parsed.get("session_id");
        let mine = who.map_or(sid.b.is_empty(), |w| util::eq(w, sid));
        is_handoff(d) && !imported(d) && mine
    };
    let l = paths.iter().filter_map(read_doc).filter(own_handoff);
    let mut l: Vec<Doc> = l.collect();
    l.sort_by(|a, b| {
        let t = epoch(b).cmp(&epoch(a));
        t.then_with(|| b.path.key_form().cmp(&a.path.key_form()))
    });
    let n = l.into_iter().next()?;
    let was = rec.and_then(|r| defined_at(r, "path"));
    let was = was.or_else(|| own.cloned());
    let same = was.is_some_and(|w| util::eq(&w, &n.path));
    (!same && epoch(&n) as f64 > since).then_some(n)
}

/// The `.md` files of the stage's folder in every read root.
fn files(c: &Sctx, bucket: &PStr) -> Vec<PStr> {
    let mut out = Vec::new();
    for b in twin_buckets(c, bucket) {
        let l = sutil::list_dir(&b).into_iter();
        let l = l.filter(|f| f.b.ends_with(b".md"));
        out.extend(l.map(|f| glue(&[&b, &"/", &f])));
    }
    out
}

/// The files that say which approvals are spent: the own chain's (this folder's, and `own`), and the
/// session's last handoff elsewhere. The pin is read before the folder, as in Perl: a handoff that is published
/// meanwhile changes the pin after its file is there.
pub fn past_files(
    c: &Sctx,
    bucket: &PStr,
    sid: &PStr,
    own: Option<&PStr>,
) -> (Vec<PStr>, Option<PStr>) {
    let last = pins::pin_read(c, sid);
    let last = last.and_then(|p| util::plain_at(p.get("last_handoff")?, "path"));
    let mut line = vec![sctx::sid8(sid)];
    line.extend(c.chain(sid, 3).iter().map(|l| sctx::sid8(&l.sid)));
    let marks: Vec<S> = line.iter().map(|x| s(&format!("_{x}_"))).collect();
    let named = |p: &PStr| {
        let f = S(sutil::basename(p));
        marks.iter().any(|m| f.index(m).is_some_and(|at| at > 0))
    };
    let here = files(c, bucket).into_iter().filter(named);
    (own.cloned().into_iter().chain(here).collect(), last)
}

/// publish::_ledger_base's answer.
#[derive(Default)]
pub struct LedgerBase {
    pub text: Option<S>,
    /// The lines before the text in its file.
    pub at: usize,
    pub file: Option<PStr>,
    /// The handoff saved after begin that it is.
    pub newer: Option<S>,
    /// Why there is no text though begin had one, and the ids it counted there.
    pub why: Option<S>,
    pub expected: Option<Val>,
}

fn of_doc(d: &Doc, file: &PStr) -> LedgerBase {
    let (text, body) = (S(d.text.clone()), S(d.parsed.body.clone()));
    let from = text.index(&body).unwrap_or(0);
    LedgerBase {
        at: text.0.b[..from].iter().filter(|c| **c == b'\n').count(),
        text: Some(body),
        file: Some(file.clone()),
        ..LedgerBase::default()
    }
}

/// publish::_ledger_base: a handoff this session saved after begin, which holds the older lines too; else the
/// stage's copy of the file begin read, or that file, when it has the recorded sum; else none, and why. A stage
/// without a record publishes with `text`.
pub fn ledger_base(
    c: &Sctx,
    dir: &PStr,
    s: &Val,
    text: Option<S>,
    newer: Option<&Doc>,
) -> LedgerBase {
    let Some(rec) = record(s) else {
        return LedgerBase {
            text,
            ..LedgerBase::default()
        };
    };
    if let Some(n) = newer {
        let cut = if cut_off(c, n) {
            " (cut off: it has no end line, so look for its missing lines in the one before it)"
        } else {
            ""
        };
        return LedgerBase {
            newer: Some(fmt("{}{}", &[&S(stem_of(&n.path)), &S::from(cut)])),
            ..of_doc(n, &n.path)
        };
    }
    // (a damaged path is one that names no file: the stage's copy is looked at all the same)
    let Some(path) = defined_at(rec, "path") else {
        return LedgerBase::default();
    };
    let sum = defined_at(rec, "sha256").unwrap_or_else(|| PStr::ascii(""));
    let kept = glue(&[dir, &"/", &stage::LEDGER_BASE]);
    for p in [&kept, &path] {
        let own = sutil::is_file(p).then(|| sha256_file(p).unwrap_or_default());
        if own.is_some_and(|h| util::is(&sum, &h))
            && let Some(d) = read_doc(p)
        {
            return of_doc(&d, &path);
        }
    }
    let how = if sutil::is_file(&path) {
        "changed"
    } else {
        "is gone"
    };
    LedgerBase {
        why: Some(fmt(
            "{} {} since begin, and the copy in the stage too",
            &[&S(path), &S::from(how)],
        )),
        expected: rec.get("ids").cloned(),
        ..LedgerBase::default()
    }
}

/// Reads a withheld line of the base where it stands: in an older file of this folder.
pub struct Older {
    dirs: Vec<PStr>,
    read: HashMap<S, Vec<S>>,
}

impl Older {
    pub fn new(c: &Sctx, bucket: &PStr, own: Option<&PStr>) -> Older {
        let own = own.map(sutil::dirname).into_iter();
        Older {
            dirs: own.chain(twin_buckets(c, bucket)).collect(),
            read: HashMap::new(),
        }
    }

    pub fn line(&mut self, file: &S, n: usize) -> Option<S> {
        let dirs = &self.dirs;
        let l = self.read.entry(file.clone()).or_insert_with(|| {
            let mut all = dirs.iter().map(|d| glue(&[d, &"/", &file.0]));
            let p = all.find(sutil::is_file);
            let t = p.and_then(|p| sutil::read_text(&p, None));
            t.map(|t| S(t).lines()).unwrap_or_default()
        });
        // (Perl's index -1 is the last line)
        match n {
            0 => l.last().cloned(),
            n => l.get(n - 1).cloned(),
        }
    }
}

/// The saved copy begin recorded, and its path; one that is gone or changed is none.
pub fn saved_copy(s: &Val) -> Option<(S, PStr)> {
    let r = s.get("ledger_copy").filter(|r| util::is_hash(r))?;
    let p = str_at(r, "path").filter(sutil::is_file)?;
    let sum = defined_at(r, "sha256").unwrap_or_else(|| PStr::ascii(""));
    if !util::is(&sum, &sha256_file(&p).unwrap_or_default()) {
        return None;
    }
    Some((S(read_doc(&p)?.parsed.body), p))
}
