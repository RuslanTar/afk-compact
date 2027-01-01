//! prune: old evidence and disposable copies (plugin/helper/lib/skills/prune.pm, whose header gives the
//! rules): a dry run lists them and prints a plan; `--apply --plan H` deletes exactly that plan.
//!
//! **Handed to Perl** (`End::Perl`), always before anything is deleted: a root, a protected entry or a file
//! or folder to delete with a name that is not ASCII (prune_guard.rs). With no Perl the launcher refuses such
//! a call. On Windows no call is, whatever would hand it over elsewhere (a pattern in the settings that only Perl
//! reads, rc.rs `NeedsPerl`): the run refuses (`kept_here`). Perl under Git Bash reads no `C:/` path, so it would
//! miss what a handoff cites; its own prune refuses there too. There every path is compared in one form (prune_paths.rs), and a run that meets a root, a protected
//! entry or a copy of a young handoff whose place cannot be told refuses and deletes nothing.
//!
//! The deletions follow Perl's order: each file is guarded, then looked at again (gone, or changed since the
//! plan), then unlinked; then the MANIFEST rows of what is gone are marked; then empty folders go by
//! rmdir alone.

use super::cli::{self, Cli, End, lit};
use super::core;
use super::prune_guard::{Entry, Guard, Verdict, guard, verdict};
use super::prune_paths::{Heads, folded, key_of, own_name, plain, told};
use super::sctx::{Sctx, after};
use super::store::{self, Doc, read_manifest};
use super::sutil::{
    self, abbrev_home, abs_or, abs_path, exists, glue, is_dir, is_link, list_dir, lstat, mtime,
    str_at,
};
use crate::corelib::cachestate;
use crate::corelib::disposable_legacy::disposable_legacy;
use crate::corelib::settings_rules;
use crate::corelib::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::{self, OsKind, fs};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;

const DEFAULT_DAYS: i64 = 14;
/// How many folders of a root are listed without --all.
const LIST_MAX: usize = 40;
/// How much of a draft's evidence rows is read.
const TEXT_MAX: usize = 2 * 1024 * 1024;
const MB: f64 = 1_048_576.0;

const OS: OsKind = OsKind::HOST;
const WINDOWS: bool = cfg!(windows);

/// A string as a key of a set: the same characters are the same key.
type Key = Vec<u8>;

fn key(p: &PStr) -> Key {
    p.key_form().into_owned()
}

/// A file name as a key: on Windows letter case does not count.
fn name_key(n: &PStr) -> Key {
    folded(&key(n), OS)
}

/// A path as a key: on Windows one key for all its spellings.
fn path_key(p: &PStr) -> Key {
    key_of(p, OS)
}

/// prune.pm `_size`.
fn size(b: u64) -> String {
    match b {
        1_048_576.. => format!("{:.1} MB", b as f64 / MB),
        1.. => format!("{} KB", b.div_ceil(1024)),
        0 => "0 KB".into(),
    }
}

fn word(n: usize, one: &'static str, more: &'static str) -> &'static str {
    if n == 1 { one } else { more }
}

fn under(dir: &PStr, name: &PStr) -> PStr {
    glue(&[dir, &"/", name])
}

fn dotted(name: &PStr) -> bool {
    name.b.starts_with(b".")
}

fn real_dir(p: &PStr) -> bool {
    lstat(p).is_some_and(|m| m.is_dir())
}

fn real_file(p: &PStr) -> bool {
    lstat(p).is_some_and(|m| m.is_file())
}

/// prune.pm `_dirs`: the real subfolders, dot names left out.
fn dirs(dir: &PStr) -> Vec<PStr> {
    let mut l = list_dir(dir);
    l.retain(|n| !dotted(n) && real_dir(&under(dir, n)));
    l
}

/// The path without its last part, and that part, none of them over a line's end.
fn cut_last(p: &PStr) -> Option<(PStr, PStr)> {
    let i = p.b.iter().rposition(|&c| c == b'/')?;
    if i + 1 == p.b.len() || p.b[..i].contains(&b'\n') {
        return None;
    }
    let part = |b: &[u8]| PStr {
        b: b.to_vec(),
        utf8: p.utf8,
    };
    Some((part(&p.b[..i]), part(&p.b[i + 1..])))
}

/// prune.pm `_forms`: the path, and with its folder's links resolved.
fn forms(p: &PStr) -> [Key; 2] {
    if WINDOWS {
        let p = plain(p, OS);
        // a share is never asked for: a text's `//host/x` is most often a web address. One that a drive
        // stands for is found from the drive's side
        let asked = told(&p.b, OS).filter(|t| !t.starts_with(b"//"));
        let real = asked.and_then(|_| abs_path(&p));
        return [path_key(&p), path_key(real.as_ref().unwrap_or(&p))];
    }
    let real = cut_last(p).and_then(|(d, b)| {
        let d = if d.b.is_empty() { PStr::ascii("/") } else { d };
        Some(under(&abs_path(&d)?, &b))
    });
    [key(p), key(real.as_ref().unwrap_or(p))]
}

/// prune.pm `_newest`: the latest change of a folder and of everything in it.
fn newest(dir: &PStr) -> i64 {
    let mut ep = lstat(dir).map_or(0, |m| mtime(&m));
    let mut stack = vec![dir.clone()];
    while let Some(d) = stack.pop() {
        for e in list_dir(&d) {
            let p = under(&d, &e);
            let Some(m) = lstat(&p) else { continue };
            ep = ep.max(mtime(&m));
            if m.is_dir() {
                stack.push(p);
            }
        }
    }
    ep
}

// ------------------------------------------------------------------ names

/// `\A[0-9]{4}-[0-9]{2}-[0-9]{2}`: what stands behind it.
fn day(b: &[u8]) -> Option<&[u8]> {
    let (d, rest) = b.split_at_checked(10)?;
    let ok = d.iter().enumerate().all(|(i, c)| match i {
        4 | 7 => *c == b'-',
        _ => c.is_ascii_digit(),
    });
    ok.then_some(rest)
}

fn is_day(n: &PStr) -> bool {
    day(&n.b).is_some_and(<[u8]>::is_empty)
}

/// `<day>_<hh>-<mm>-<ss>_<sid8>`: the sid8 and what stands behind it.
fn stamped(b: &[u8]) -> Option<(&[u8], &[u8])> {
    let (t, rest) = day(b)?.split_at_checked(10)?;
    let ok = t.iter().enumerate().all(|(i, c)| match i {
        0 | 9 => *c == b'_',
        3 | 6 => *c == b'-',
        _ => c.is_ascii_digit(),
    });
    let (sid8, rest) = rest.split_at_checked(8)?;
    let hex = |c: &u8| matches!(c, b'0'..=b'9' | b'a'..=b'f');
    (ok && sid8.iter().all(hex)).then_some((sid8, rest))
}

/// `[0-9a-z]{6}`: the id6 and what stands behind it.
fn id6(b: &[u8]) -> Option<(&[u8], &[u8])> {
    let (id, rest) = b.split_at_checked(6)?;
    let own = |c: &u8| c.is_ascii_digit() || c.is_ascii_lowercase();
    id.iter().all(own).then_some((id, rest))
}

/// `(?:-[0-9]+)?\z`.
fn numbered(b: &[u8]) -> bool {
    b.is_empty()
        || b.strip_prefix(b"-")
            .is_some_and(|n| !n.is_empty() && n.iter().all(u8::is_ascii_digit))
}

type SweepKey = (Key, Key);

fn sweep_key(s: &[u8], i: &[u8]) -> SweepKey {
    (s.to_vec(), i.to_vec())
}

/// `$SWEEP_RE`: a sweep folder made at checkpoint time.
fn sweep_name(n: &PStr) -> Option<SweepKey> {
    let (s, rest) = stamped(&n.b)?;
    let (i, rest) = id6(rest.strip_prefix(b"-")?)?;
    (rest == b"-evidence").then(|| sweep_key(s, i))
}

/// `$MAIN_COPY_RE`: a main summary copy's stem.
fn main_copy(n: &PStr) -> Option<SweepKey> {
    let (s, rest) = stamped(&n.b)?;
    let (seq, rest) = util::digits(rest.strip_prefix(b"_c")?);
    let (i, rest) = id6(rest.strip_prefix(b"-")?)?;
    (!seq.is_empty() && numbered(rest)).then(|| sweep_key(s, i))
}

/// `$UNATTR_COPY_RE`: an unattributed copy's stem.
fn unattr_copy(n: &PStr) -> Option<SweepKey> {
    let (s, rest) = stamped(&n.b)?;
    let (i, rest) = id6(rest.strip_prefix(b"_")?)?;
    numbered(rest).then(|| sweep_key(s, i))
}

// ------------------------------------------------------------------ the store's documents

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Handoff,
    Main,
    Unattr,
    Copy,
}

struct Owner {
    path: PStr,
    stem: PStr,
    slot: Slot,
    bucket: PStr,
    /// `<repo>/<bucket>`.
    key: PStr,
    epoch: i64,
    text: PStr,
}

struct Draft {
    epoch: i64,
    copies: Vec<Key>,
    /// The copies whose place cannot be told (Windows).
    untold: Vec<PStr>,
}

#[derive(Default)]
struct Acc {
    docs: Vec<Owner>,
    drafts: Vec<Draft>,
    cited: HashSet<Key>,
    /// What young handoffs and drafts name as a copy, and nobody can tell where it lies (Windows).
    untold: Vec<PStr>,
    /// Places in `docs`.
    by_stem: HashMap<Key, usize>,
    by_path: HashMap<Key, usize>,
    by_sweep: HashMap<SweepKey, usize>,
}

/// The saved documents of a bucket: a handoff at its top, a summary copy below compact/.
fn bucket_docs(bucket: &PStr) -> Vec<(PStr, Slot)> {
    let slots = [
        ("", Slot::Handoff),
        ("/compact", Slot::Main),
        ("/compact/subagents", Slot::Copy),
        ("/compact/unattributed", Slot::Unattr),
    ];
    let mut out = Vec::new();
    for (sub, slot) in slots {
        let dir = glue(&[bucket, &sub]);
        let names = list_dir(&dir).into_iter().filter(|n| n.b.ends_with(b".md"));
        let files = names.map(|n| under(&dir, &n)).filter(real_file);
        out.extend(files.map(|p| (p, slot)));
    }
    out
}

/// prune.pm `_docs`.
fn read_docs(root: &PStr, acc: &mut Acc) {
    for repo in dirs(root) {
        for b in dirs(&under(root, &repo)) {
            let name = under(&repo, &b);
            let bucket = under(root, &name);
            for (path, slot) in bucket_docs(&bucket) {
                let Some(d) = store::read_doc(&path) else {
                    continue;
                };
                let Doc { parsed, .. } = &d;
                if slot == Slot::Handoff && !parsed.is("kind", "handoff") && !parsed.is("kind", "")
                {
                    continue;
                }
                let own = || std::fs::metadata(fs::path(&path.b)).map_or(0, |m| mtime(&m));
                acc.docs.push(Owner {
                    stem: store::stem_of(&path),
                    slot,
                    bucket: bucket.clone(),
                    key: name.clone(),
                    epoch: d.epoch.unwrap_or_else(own),
                    text: d.text,
                    path,
                });
            }
            let staging = glue(&[&bucket, &"/.staging"]);
            for st in list_dir(&staging) {
                acc.drafts.extend(draft(&under(&staging, &st)));
            }
        }
    }
}

/// The evidence rows of an unpublished draft, and the draft's date: when it began, or the last change in its
/// folder, whichever is later.
fn draft(dir: &PStr) -> Option<Draft> {
    if !real_dir(dir) || exists(&glue(&[dir, &"/published"])) {
        return None;
    }
    let t = sutil::read_text(&glue(&[dir, &"/evidence.jsonl"]), Some(TEXT_MAX))?;
    let set = sutil::read_file(&glue(&[dir, &"/settings.json"]), Some(65536)).unwrap_or_default();
    let began = match sutil::json_decode(&set) {
        Some(s) => str_at(&s, "date").and_then(|d| sutil::iso_to_epoch(&d)),
        // one nested deeper than jsonc reads counts as young: Perl reads its date
        None => sutil::too_deep(&set).map(|_| i64::MAX),
    };
    // of such a row every string counts as a copy: more is kept, never less
    let mut untold = Vec::new();
    let copies = util::split(&t.b, b'\n').into_iter().flat_map(|l| {
        let row = sutil::json_decode(l);
        let deep = row.is_none().then(|| sutil::too_deep(l)).flatten();
        let copy = row.filter(util::is_hash).and_then(|j| str_at(&j, "copy"));
        untold.extend(copy.iter().filter(|c| placeless(c)).cloned());
        deep.unwrap_or_default().into_iter().chain(copy)
    });
    let copies = copies.flat_map(|c| forms(&c)).collect();
    Some(Draft {
        epoch: newest(dir).max(began.unwrap_or(i64::MIN)),
        copies,
        untold,
    })
}

/// A copy's path that names no place on Windows; `-` and nothing stand for no copy.
fn placeless(p: &PStr) -> bool {
    WINDOWS && !matches!(p.b.as_slice(), b"" | b"-") && told(&p.b, OS).is_none()
}

/// prune.pm `_cite`: what a young document cites stays: its MANIFEST rows, and the paths in its text. The rows
/// whose place cannot be told.
fn cite(cited: &mut HashSet<Key>, c: &Sctx, d: &Owner) -> Vec<PStr> {
    let mut untold = Vec::new();
    if d.slot == Slot::Handoff {
        for r in read_manifest(&store::manifest_path(&d.path)).unwrap_or_default() {
            let Some(p) = r.get("copy_path").filter(|p| !p.b.is_empty()) else {
                continue;
            };
            if placeless(p) {
                untold.push(p.clone());
                continue;
            }
            let p = &plain(p, OS);
            cited.extend(forms(p));
            cited.extend(forms(&c.follow(p)));
        }
    }
    let part = |b: &[u8]| PStr {
        b: b.to_vec(),
        utf8: d.text.utf8,
    };
    let home = sutil::env("HOME");
    let heads = Heads::new(OS, &[home.as_ref(), Some(&c.root), c.disposable.as_ref()]);
    for raw in paths_in(&d.text, &heads) {
        let p = without_stop(raw);
        cite_path(cited, d, &heads.read(&part(p)));
        if let Some(p) = without_line(p, d.text.utf8) {
            cite_path(cited, d, &heads.read(&part(without_stop(p))));
        }
    }
    untold
}

/// What a summary copy with this text in `bucket` cites, sorted: for the tests.
pub fn cited_by(c: &Sctx, text: &PStr, bucket: &PStr) -> Vec<Vec<u8>> {
    let d = Owner {
        path: bucket.clone(),
        stem: bucket.clone(),
        slot: Slot::Copy,
        bucket: bucket.clone(),
        key: bucket.clone(),
        epoch: 0,
        text: text.clone(),
    };
    let mut cited = HashSet::new();
    cite(&mut cited, c, &d);
    let mut l: Vec<Key> = cited.into_iter().collect();
    l.sort();
    l
}

/// prune.pm `_cite_path`: the home folder's spellings read, `evidence/` in the document's bucket.
fn cite_path(cited: &mut HashSet<Key>, d: &Owner, p: &PStr) {
    let end = p.b.iter().rposition(|&c| c != b'/').map_or(0, |i| i + 1);
    let mut p = PStr {
        b: p.b[..end].to_vec(),
        utf8: p.utf8,
    };
    if p.b.is_empty() || p.b == b"~" {
        return;
    }
    let home = sutil::env("HOME").filter(|h| !h.b.is_empty());
    let spelled = ["~", "$HOME", "${HOME}"].iter();
    let rest = spelled.map(|h| after(&p, &PStr::ascii(h)));
    let rest = rest.flatten().find(|r| r.b.starts_with(b"/"));
    if let (Some(h), Some(r)) = (home, rest) {
        p = glue(&[&h, &r]);
    }
    if p.b.starts_with(b"evidence/") {
        p = under(&d.bucket, &p);
    }
    cited.extend(forms(&p));
}

/// `s{[.:!?]+\z}{}`.
fn without_stop(p: &[u8]) -> &[u8] {
    let own = |c: &u8| !matches!(c, b'.' | b':' | b'!' | b'?');
    &p[..p.iter().rposition(own).map_or(0, |i| i + 1)]
}

/// The path without a line reference at its end (`:120`, `:120-130`, `:120:5`, `#L12-L20`); None without one.
/// `chars`: a dash may be an en dash too.
fn without_line(p: &[u8], chars: bool) -> Option<&[u8]> {
    fn digits_off(p: &[u8]) -> Option<&[u8]> {
        let n = p.iter().rev().take_while(|c| c.is_ascii_digit()).count();
        (n > 0).then(|| &p[..p.len() - n])
    }
    let unit = |p: &[u8]| -> Option<usize> {
        let one = digits_off(p)?;
        if let Some(r) = one.strip_suffix(b":") {
            return Some(r.len());
        }
        let long = one.strip_suffix("\u{2013}".as_bytes()).filter(|_| chars);
        let r = digits_off(one.strip_suffix(b"-").or(long)?)?;
        Some(r.strip_suffix(b":")?.len())
    };
    if let Some(n) = unit(p) {
        return Some(&p[..unit(&p[..n]).unwrap_or(n)]);
    }
    let one = digits_off(p)?;
    let mark = |r: &[u8]| r.strip_suffix(b"#L").map(<[u8]>::len);
    let n = mark(one).or_else(|| {
        let r = one.strip_suffix(b"L").unwrap_or(one);
        mark(digits_off(r.strip_suffix(b"-")?)?)
    })?;
    Some(&p[..n])
}

/// Perl's `\w` for one character.
fn word_char(cp: u64, chars: bool) -> bool {
    match u32::try_from(cp).ok().and_then(char::from_u32) {
        Some(c) if c.is_ascii() => c.is_ascii_alphanumeric() || c == '_',
        Some(c) if chars => crate::rx::is_word(c),
        _ => false,
    }
}

/// The start of a path: where its head ends.
fn head_end(b: &[u8], i: usize, more: &Heads) -> Option<usize> {
    if let Some(n) = more.end(&b[i..]) {
        return Some(i + n);
    }
    let heads: [&[u8]; 5] = [b"~/", b"$HOME/", b"${HOME}/", b"/", b"evidence/"];
    let h = heads.into_iter().find(|h| b[i..].starts_with(h))?;
    Some(i + h.len())
}

/// The paths a text names: plain ones, then those in backticks or quotes, which may hold spaces
/// (`./evidence/` as `evidence/`).
fn paths_in<'a>(t: &'a PStr, more: &Heads) -> Vec<&'a [u8]> {
    let b = t.b.as_slice();
    let mut out = Vec::new();
    // where each character starts, and its number
    let cps = t.code_points();
    let mut starts: Vec<usize> = (0..b.len())
        .filter(|&i| !t.utf8 || b[i] & 0xC0 != 0x80)
        .collect();
    starts.push(b.len());
    if starts.len() != cps.len() + 1 {
        // no string of Perl's: nothing can be told from it
        return out;
    }
    let stops = |cp: u64| {
        let ascii = u8::try_from(cp).ok().filter(u8::is_ascii);
        match ascii {
            Some(c) => c.is_ascii_whitespace() || c == 0x0b || b"`'\"<>()[]{}|,;*".contains(&c),
            None => {
                let c = u32::try_from(cp).ok().and_then(char::from_u32);
                t.utf8 && c.is_some_and(char::is_whitespace)
            }
        }
    };
    // the same folder
    let here = |i: usize| {
        let b = &b[i..];
        b.starts_with(b"./") || more.more() && b.starts_with(br".\")
    };
    // `(?:\./)?` and the head at character k: the path's first byte, and the first behind the head
    let head = |k: usize| {
        let i = starts[k];
        let i = if here(i) { i + 2 } else { i };
        head_end(b, i, more).map(|e| (i, e))
    };
    let mut k = 0;
    while k < cps.len() {
        // most characters start no path
        let c = b[starts[k]];
        let first = matches!(c, b'.' | b'~' | b'$' | b'/' | b'e')
            || more.more() && (c.is_ascii_alphabetic() || matches!(c, b'\\' | b'%'));
        let open = || {
            k == 0 || {
                let c = cps[k - 1];
                !word_char(c, t.utf8) && !matches!(u8::try_from(c), Ok(b'.' | b'~' | b'/' | b'-'))
            }
        };
        if let Some((from, e)) = head(k).filter(|_| first && open()) {
            // (where the head's end falls: a home folder's name need not be ASCII)
            let body = k + starts[k..].iter().take_while(|&&s| s < e).count();
            let n = cps[body..].iter().take_while(|&&c| !stops(c)).count();
            if n > 0 {
                k = body + n;
                out.push(&b[from..starts[k]]);
                continue;
            }
        }
        k += 1;
    }
    let mut i = 0;
    while i < b.len() {
        let q = b[i];
        i += 1;
        if !matches!(q, b'`' | b'"' | b'\'') {
            continue;
        }
        let from = if here(i) { i + 2 } else { i };
        let Some(e) = head_end(b, from, more) else {
            continue;
        };
        let end = b[e..].iter().position(|&c| c == q || c == b'\n');
        if let Some(n) = end.filter(|n| b[e + n] == q) {
            out.push(&b[from..e + n]);
            i = e + n + 1;
        }
    }
    out
}

// ------------------------------------------------------------------ units

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Evidence,
    Disposable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Keep {
    No,
    Yes,
    Cited,
}

struct File {
    rel: PStr,
    path: PStr,
    bytes: u64,
    mtime: i64,
    keep: Keep,
}

/// What a file to delete was when the plan was made.
#[derive(Clone)]
struct Drop {
    path: PStr,
    bytes: u64,
    mtime: i64,
}

struct Unit {
    kind: Kind,
    path: PStr,
    key: Option<PStr>,
    owner: Option<usize>,
    stash: bool,
    files: Vec<File>,
    bytes: u64,
    free: u64,
    epoch: i64,
}

impl Unit {
    fn new(kind: Kind, path: PStr, key: Option<PStr>, owner: Option<usize>) -> Unit {
        Unit {
            kind,
            path,
            key,
            owner,
            stash: false,
            files: Vec::new(),
            bytes: 0,
            free: 0,
            epoch: 0,
        }
    }

    fn of(&self, k: Keep) -> impl Iterator<Item = &File> {
        self.files.iter().filter(move |f| f.keep == k)
    }
}

/// prune.pm `_unit_files`: every file below the unit; a link or a special file stays.
fn unit_files(unit: &PStr) -> Vec<File> {
    let mut stack: Vec<Option<PStr>> = vec![None];
    let mut out = Vec::new();
    while let Some(rel) = stack.pop() {
        let dir = rel
            .as_ref()
            .map_or_else(|| unit.clone(), |r| under(unit, r));
        for e in list_dir(&dir) {
            let r = rel.as_ref().map_or_else(|| e.clone(), |r| under(r, &e));
            let path = under(unit, &r);
            let Some(m) = lstat(&path) else { continue };
            if m.is_dir() {
                stack.push(Some(r));
                continue;
            }
            let plain = m.is_file() && own_name(&e.b, OS);
            out.push(File {
                rel: r,
                path,
                bytes: if plain { m.len() } else { 0 },
                mtime: if plain { mtime(&m) } else { i64::MIN },
                keep: if plain { Keep::No } else { Keep::Yes },
            });
        }
    }
    out
}

/// prune.pm `_handoff_text`.
fn handoff_text(p: &PStr) -> bool {
    if !p.b.ends_with(b".md") {
        return false;
    }
    let d = sutil::read_text(p, Some(8192)).map(|t| store::parse(&t));
    d.is_some_and(|d| d.is("kind", "handoff") || d.is("kind", "compact-summary"))
}

/// prune.pm `_cited`: the file, or a folder above it up to the unit's own.
fn is_cited(cited: &HashSet<Key>, unit: &PStr, path: &PStr) -> bool {
    let named = |p: &PStr| forms(p).iter().any(|f| cited.contains(f));
    let mut p = path.clone();
    loop {
        if named(&p) {
            return true;
        }
        let Some(i) = p.b.iter().rposition(|&c| c == b'/') else {
            return false;
        };
        if i + 1 == p.b.len() {
            return false;
        }
        p.b.truncate(i);
        if p.b.len() < unit.b.len() {
            return false;
        }
    }
}

/// prune.pm `_judge`: which files stay, the unit's sizes and age.
fn judge(acc: &Acc, mut u: Unit) -> Unit {
    u.files = unit_files(&u.path);
    let evidence = u.kind == Kind::Evidence;
    for f in &mut u.files {
        let own = |n: &str| util::is(&f.rel, n);
        if f.keep != Keep::No {
            continue;
        }
        if own("MANIFEST.tsv")
            || evidence && (own("ledger.md") || own("inflight.md"))
            || handoff_text(&f.path)
        {
            f.keep = Keep::Yes;
        } else if is_cited(&acc.cited, &u.path, &f.path) {
            f.keep = Keep::Cited;
        }
    }
    u.bytes = u.files.iter().map(|f| f.bytes).sum();
    u.free = u.of(Keep::No).map(|f| f.bytes).sum();
    // a link has no time here
    let last = u
        .files
        .iter()
        .map(|f| f.mtime)
        .filter(|&t| t != i64::MIN)
        .max();
    let folder = || std::fs::metadata(fs::path(&u.path.b)).map_or(0, |m| mtime(&m));
    u.epoch = match u.owner {
        Some(o) => acc.docs[o].epoch,
        None => last.unwrap_or_else(folder),
    };
    u
}

/// prune.pm `_units_handoff`.
fn units_handoff(root: &PStr, acc: &Acc) -> Vec<Unit> {
    let mut out = Vec::new();
    for repo in dirs(root) {
        for b in dirs(&under(root, &repo)) {
            let name = under(&repo, &b);
            let bucket = under(root, &name);
            let evidence = glue(&[&bucket, &"/evidence"]);
            if is_link(&evidence) {
                continue;
            }
            for stem in dirs(&evidence) {
                let owner = glue(&[&bucket, &"/", &stem, &".md"]);
                let owner = acc.by_path.get(&path_key(&owner)).copied();
                let path = under(&evidence, &stem);
                out.push(Unit::new(Kind::Evidence, path, Some(name.clone()), owner));
            }
        }
    }
    out
}

/// prune.pm `_units_disposable`: a sweep named at checkpoint time belongs to the summary copy with its sid8
/// and id6.
fn units_disposable(root: &PStr, acc: &Acc) -> Vec<Unit> {
    let mut out = Vec::new();
    for d in dirs(root).into_iter().filter(is_day) {
        let d = under(root, &d);
        for name in dirs(&d) {
            let stash = util::is(&name, "stash");
            let mut stem = name.clone();
            if stem.b.ends_with(b"-evidence") {
                stem.b.truncate(stem.b.len() - 9);
            }
            let by_stem = acc.by_stem.get(&name_key(&stem)).filter(|_| !stash);
            let by_sweep = || sweep_name(&name).and_then(|k| acc.by_sweep.get(&k));
            let owner = by_stem.or_else(by_sweep).copied();
            let bucket = owner.map(|o| acc.docs[o].key.clone());
            let mut u = Unit::new(Kind::Disposable, under(&d, &name), bucket, owner);
            u.stash = stash;
            out.push(u);
        }
    }
    out
}

fn owner_text(acc: &Acc, u: &Unit) -> PStr {
    if u.stash {
        return lit("stash copies");
    }
    let Some(o) = u.owner.map(|o| &acc.docs[o]) else {
        return lit(match u.kind {
            Kind::Evidence => "no handoff file",
            Kind::Disposable => "no handoff or summary copy found",
        });
    };
    let kind = match o.slot {
        Slot::Handoff => "handoff ",
        _ => "summary copy ",
    };
    let i = o
        .path
        .b
        .iter()
        .rposition(|&c| c == b'/')
        .map_or(0, |i| i + 1);
    let mut name = o.path.clone();
    name.b.drain(..i);
    glue(&[&kind, &name])
}

/// prune.pm `_line`.
fn line(acc: &Acc, u: &Unit, root: &PStr, now: i64) -> PStr {
    let rel = after(&u.path, &glue(&[root, &"/"])).unwrap_or_else(|| abbrev_home(&u.path));
    let kept: Vec<u64> = u.of(Keep::Cited).map(|f| f.bytes).collect();
    let note = if kept.is_empty() {
        String::new()
    } else {
        let files = word(kept.len(), "file", "files");
        format!(
            " (kept: {} cited {files}, {})",
            kept.len(),
            size(kept.iter().sum())
        )
    };
    let head = format!("  {}d · {} · ", (now - u.epoch) / 86400, size(u.free));
    let bucket = u.key.clone().unwrap_or_else(|| PStr::ascii("-"));
    glue(&[
        &head,
        &bucket,
        &" · ",
        &owner_text(acc, u),
        &" · ",
        &rel,
        &"/",
        &note,
    ])
}

// ------------------------------------------------------------------ MANIFEST rows

/// prune.pm `_manifests`: every MANIFEST.tsv that prune may write.
fn manifests(root: &PStr, disposable: Option<&PStr>) -> Vec<PStr> {
    let mut out = Vec::new();
    let mut below = |dir: &PStr| {
        let l = dirs(dir)
            .into_iter()
            .map(|n| glue(&[dir, &"/", &n, &"/MANIFEST.tsv"]));
        out.extend(l.filter(real_file));
    };
    for repo in dirs(root) {
        let repo = under(root, &repo);
        for b in dirs(&repo) {
            let e = glue(&[&repo, &"/", &b, &"/evidence"]);
            if !is_link(&e) {
                below(&e);
            }
        }
    }
    if let Some(d) = disposable {
        for day in dirs(d).iter().filter(|n| is_day(n)) {
            below(&under(d, day));
        }
    }
    out
}

/// prune.pm `_mark` with the scan `pruned`: the rows whose copy is in the set; how many changed.
fn mark(c: &Sctx, manifests: &[PStr], gone: &HashSet<Key>) -> Result<usize, End> {
    let mut n = 0;
    for m in manifests {
        let Some(raw) = sutil::read_text(m, None) else {
            continue;
        };
        let mut lines: Vec<Vec<u8>> = raw.b.split(|&c| c == b'\n').map(<[u8]>::to_vec).collect();
        let mut changed = 0;
        for l in &mut lines {
            if l.is_empty() || l.starts_with(b"copy_path\t") {
                continue;
            }
            let mut f: Vec<&[u8]> = l.split(|&c| c == b'\t').collect();
            if f.len() < 8 || f[0].is_empty() || f[0] == b"-" || f[7] == b"pruned" {
                continue;
            }
            let copy = PStr {
                b: f[0].to_vec(),
                utf8: raw.utf8,
            };
            let copy = plain(&copy, OS);
            let mut own = forms(&copy).into_iter().chain(forms(&c.follow(&copy)));
            if !own.any(|x| gone.contains(&x)) {
                continue;
            }
            f[7] = b"pruned";
            *l = f.join(&b'\t');
            changed += 1;
        }
        if changed == 0 {
            continue;
        }
        let text = PStr {
            b: lines.join(&b'\n'),
            utf8: raw.utf8,
        };
        sutil::write_replace(m, &text, mode_of(m))?;
        n += changed;
    }
    Ok(n)
}

fn mode_of(p: &PStr) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        lstat(p).map_or(0o600, |m| m.mode() & 0o7777)
    }
    #[cfg(not(unix))]
    {
        let _ = p;
        0o600
    }
}

// ------------------------------------------------------------------ run

struct Root {
    label: &'static str,
    path: PStr,
    disposable: bool,
    /// Listed, never written.
    read_only: bool,
}

/// `/\A[0-9]{1,n}(?:\.[0-9]+)?\z/`, as a number.
fn decimal(t: &[u8], digits: usize) -> Option<f64> {
    let (whole, rest) = util::digits(t);
    let part = match rest {
        [] => true,
        [b'.', d @ ..] => !d.is_empty() && d.iter().all(u8::is_ascii_digit),
        _ => false,
    };
    let ok = part && !whole.is_empty() && whole.len() <= digits;
    std::str::from_utf8(t).ok().filter(|_| ok)?.parse().ok()
}

/// `$now - $days * 86400`. The setting has no upper bound: a product past an integer is a time long before
/// any file's, as Perl's float is.
fn cut_of(now: i64, days: Num) -> i64 {
    let days = match days {
        Num::Iv(d) => Some(d),
        Num::Uv(_) => None,
        Num::Nv(d) => (d < 9_223_372_036_854_775_808.0).then_some(d as i64),
    };
    let s = days.and_then(|d| d.checked_mul(86400));
    s.and_then(|s| now.checked_sub(s)).unwrap_or(i64::MIN)
}

/// `int $kd`, an integer with every digit; and `$kd`.
fn whole_days(n: Num) -> (Num, f64) {
    match n {
        Num::Iv(d) => (n, d as f64),
        Num::Uv(d) => (n, d as f64),
        Num::Nv(d) => (Num::Nv(d.trunc()), d),
    }
}

/// `--days`, else the setting, else the default; and which it was.
fn age(c: &Sctx, o: &cli::Opts) -> Result<(Num, &'static str), End> {
    if let Some(d) = o.text("days") {
        let ok = matches!(d.b.as_slice(), [b'1'..=b'9', r @ ..] if r.len() <= 4 && r.iter().all(u8::is_ascii_digit));
        let n = String::from_utf8_lossy(&d.b).parse().ok().filter(|_| ok);
        let n = n.ok_or_else(|| End::usage("--days takes a whole number of days, 1 or more"))?;
        return Ok((Num::Iv(n), "--days"));
    }
    // the text, which has 15 digits, says whether it is a number; the number itself is what counts
    let text = c.setting_text("disposable_keep_days");
    let text = text.filter(|k| decimal(&k.b, usize::MAX).is_some());
    let own = text.map(|k| match c.setting("disposable_keep_days") {
        Val::Num(n) => n,
        _ => jsonc::perl_num_from_literal(&String::from_utf8_lossy(&k.b)),
    });
    let (days, kept) = whole_days(own.unwrap_or(Num::Iv(0)));
    Ok(if kept >= 1.0 {
        (days, "disposable_keep_days")
    } else if kept > 0.0 {
        (
            Num::Iv(DEFAULT_DAYS),
            "the default; disposable_keep_days is under 1 day",
        )
    } else {
        (
            Num::Iv(DEFAULT_DAYS),
            "the default; disposable_keep_days is 0",
        )
    })
}

/// A --root in the one form of Windows paths, a relative one under the current folder; None when its place
/// cannot be told. Unix: as it is.
fn root_given(r: &PStr) -> Option<PStr> {
    if !WINDOWS {
        return Some(r.clone());
    }
    let slashed = PStr {
        b: plat::output_form(&r.b, OS),
        utf8: r.utf8,
    };
    let p = plat::output_form(&sutil::expand_tilde(&slashed).b, OS);
    let p = if p.starts_with(b"/") || p.get(1) == Some(&b':') {
        p
    } else {
        util::join(&[&fs::here()?, b"/", &p])
    };
    told(&p, OS).map(|b| PStr { b, utf8: r.utf8 })
}

/// The folders of a run, and a note for each --root that is none.
fn roots(c: &Sctx, more: &[PStr]) -> (Vec<Root>, Vec<PStr>) {
    let root = |label, path: &PStr, disposable, read_only| Root {
        label,
        path: path.clone(),
        disposable,
        read_only,
    };
    let mut out = vec![root("handoff_root", &c.root, false, false)];
    out.extend(
        c.disposable
            .as_ref()
            .map(|d| root("disposable_root", d, true, false)),
    );
    out.extend(
        c.legacy
            .as_ref()
            .map(|l| root("old handoff folder", l, false, true)),
    );
    let old = disposable_legacy(&c.rc).path.map(|p| PStr::bytes(&p));
    out.extend(old.map(|p| root("old evidence folder", &p, true, true)));
    let mut notes = Vec::new();
    for r in more {
        let Some(p) = abs_path(r).filter(is_dir) else {
            notes.push(glue(&[
                &"--root ",
                &abbrev_home(r),
                &": not a folder, skipped",
            ]));
            continue;
        };
        let real = path_key(&abs_or(&p));
        let same = |x: &&Root| path_key(&abs_or(&x.path)) == real;
        if let Some(s) = out.iter().find(same) {
            let what = format!(": the {}, listed once", s.label);
            notes.push(glue(&[&"--root ", &abbrev_home(&p), &what]));
            continue;
        }
        let disposable = dirs(&p).iter().any(is_day);
        out.push(root("folder", &p, disposable, true));
    }
    (out, notes)
}

/// The documents of the roots, and what the young ones cite.
fn gather(c: &Sctx, roots: &[Root], cut: i64) -> Acc {
    let mut acc = Acc::default();
    for r in roots.iter().filter(|r| !r.disposable) {
        read_docs(&r.path, &mut acc);
    }
    let mut order: Vec<usize> = (0..acc.docs.len()).collect();
    order.sort_by_key(|&i| acc.docs[i].slot != Slot::Handoff);
    let mut unattr: HashMap<SweepKey, usize> = HashMap::new();
    for i in order {
        let d = &acc.docs[i];
        acc.by_stem.entry(name_key(&d.stem)).or_insert(i);
        match d.slot {
            Slot::Handoff => {
                acc.by_path.insert(path_key(&d.path), i);
            }
            Slot::Main => {
                if let Some(k) = main_copy(&d.stem) {
                    acc.by_sweep.entry(k).or_insert(i);
                }
            }
            Slot::Unattr => {
                if let Some(k) = unattr_copy(&d.stem) {
                    unattr.entry(k).or_insert(i);
                }
            }
            Slot::Copy => {}
        }
        if d.epoch > cut {
            let untold = cite(&mut acc.cited, c, d);
            acc.untold.extend(untold);
        }
    }
    for (k, i) in unattr {
        acc.by_sweep.entry(k).or_insert(i);
    }
    for d in acc.drafts.iter().filter(|d| d.epoch > cut) {
        acc.cited.extend(d.copies.iter().cloned());
        acc.untold.extend(d.untold.iter().cloned());
    }
    acc
}

#[derive(Default)]
struct Totals {
    free: u64,
    ro_units: usize,
    ro_free: u64,
    cited: usize,
    cited_bytes: u64,
}

pub fn run(argv: &[OsString]) -> i32 {
    cli::main("prune", |out| body(out, argv).map_err(|e| kept_here(e, OS)))
}

/// On Windows a call that would be Perl's refuses: nothing is listed or deleted.
fn kept_here(e: End, os: OsKind) -> End {
    match e {
        End::Perl if os == OsKind::Windows => End::refuse_with(
            "pattern-needs-perl",
            vec![
                lit(
                    "nothing listed, nothing deleted: prune never runs in Perl on Windows, where it would miss the files a handoff cites",
                ),
                lit(
                    "a pattern in your settings (ticket_pattern, secret_extra_rules or prod_patterns) is one only Perl reads: write it in a plainer form, or empty the setting for this run",
                ),
            ],
        ),
        e => e,
    }
}

fn body(out: &mut Cli, argv: &[OsString]) -> Result<i32, End> {
    let o = cli::opts("prune", None, argv)?;
    if !o.rest().is_empty() {
        return Err(End::usage(
            "prune [--days N] [--min-mb N] [--root DIR]... [--protect DIR]... [--all] [--apply --plan H]",
        ));
    }
    let c = Sctx::new("prune", &[])?;
    let (days, why) = age(&c, &o)?;
    let zero = PStr::ascii("0");
    let min_text = o.text("min-mb").unwrap_or(&zero);
    let min = decimal(&min_text.b, 6);
    let min = min.ok_or_else(|| End::usage("--min-mb takes a number of MB, 0 or more"))?;
    let apply = o.flag("apply");
    let plan_given = o.text("plan");
    match (apply, plan_given) {
        (false, Some(_)) => return Err(End::usage("--plan goes with --apply")),
        (true, None) => {
            let why = "--apply takes --plan H, the hash the dry run printed";
            return Err(End::usage(why));
        }
        _ => {}
    }
    if apply && let Some(why) = core::roots_check(&c) {
        return Err(End::refuse(why));
    }
    let now = sutil::now();
    let cut = cut_of(now, days);
    let days = jsonc::fmt_num(days);

    // (Windows) what cannot be told refuses the run
    let untold = |what: &str, l: &[&PStr]| {
        let why = ": its place on this computer cannot be told (nothing deleted)";
        let line = |p: &&PStr| glue(&[&what, &" ", &abbrev_home(p), &why]);
        End::refuse_with("protected-root", l.iter().map(line).collect())
    };
    let given = o.list("root");
    let (mut more, mut odd) = (Vec::new(), Vec::new());
    for r in given {
        match root_given(r) {
            Some(p) => more.push(p),
            None => odd.push(r),
        }
    }
    if !odd.is_empty() {
        return Err(untold("--root", &odd));
    }
    let (mut roots, notes) = roots(&c, &more);
    // no root may touch a protected path: asked before anything is listed
    let cache_dir = cachestate::dir(&c.rc.ctx).map(|d| PStr::bytes(&d));
    let mut asked: Vec<(&str, Option<PStr>)> = roots
        .iter()
        .map(|r| (r.label, Some(r.path.clone())))
        .collect();
    asked.push(("cache state folder", cache_dir.clone()));
    let listed = settings_rules::list(&c.setting("prune_protected_roots"));
    let kept = match verdict(&listed, &o.list("protect"), &asked) {
        Verdict::NotAscii => return Err(End::Perl),
        Verdict::Refused(lines) => return Err(End::refuse_with("protected-root", lines)),
        Verdict::Clear(kept) => kept,
    };
    roots.retain(|r| is_dir(&r.path));

    let acc = gather(&c, &roots, cut);
    if !acc.untold.is_empty() {
        let l: Vec<&PStr> = acc.untold.iter().take(10).collect();
        return Err(untold("a newer handoff's copy", &l));
    }
    let mut said = vec![
        lit(if apply {
            "prune: deleting the files listed"
        } else {
            "prune: dry run, nothing deleted (the apply on the plan line deletes the files listed)"
        }),
        glue(&[
            &format!("age: older than {days} days ({why}) · size: "),
            &if min > 0.0 {
                glue(&[min_text, &" MB or more"])
            } else {
                lit("any")
            },
            &" · never deleted: handoff files, summary copies, MANIFEST.tsv, ledger.md, inflight.md, and what a newer handoff cites",
        ]),
    ];
    said.extend(notes);
    let mut t = Totals::default();
    let (mut drop, mut units): (Vec<Drop>, Vec<Unit>) = (Vec::new(), Vec::new());
    for r in &roots {
        let u = if r.disposable {
            units_disposable(&r.path, &acc)
        } else {
            units_handoff(&r.path, &acc)
        };
        let mut u: Vec<Unit> = u.into_iter().map(|u| judge(&acc, u)).collect();
        u.retain(|u| {
            u.epoch <= cut && u.bytes as f64 >= min * MB && u.of(Keep::No).next().is_some()
        });
        u.sort_by(|a, b| {
            b.free
                .cmp(&a.free)
                .then_with(|| key(&a.path).cmp(&key(&b.path)))
        });
        let free: u64 = u.iter().map(|u| u.free).sum();
        let note = if r.read_only {
            " (read-only: listed, never deleted)"
        } else {
            ""
        };
        let head = format!(
            "{note}: {} {}, {}{}",
            u.len(),
            word(u.len(), "folder", "folders"),
            size(free),
            if r.read_only { "" } else { " to free" }
        );
        said.push(glue(&[&r.label, &" ", &abbrev_home(&r.path), &head]));
        let max = if o.flag("all") {
            u.len()
        } else {
            LIST_MAX.min(u.len())
        };
        said.extend(u[..max].iter().map(|u| line(&acc, u, &r.path, now)));
        if u.len() > max {
            let rest = u.len() - max;
            said.push(lit(&format!(
                "  (+{rest} smaller {}, {}, {}; --all lists them)",
                word(rest, "folder", "folders"),
                size(u[max..].iter().map(|u| u.free).sum()),
                if r.read_only {
                    "listed only"
                } else {
                    "deleted with the rest"
                }
            )));
        }
        if r.read_only {
            t.ro_units += u.len();
            t.ro_free += free;
            continue;
        }
        t.free += free;
        for u in u {
            drop.extend(u.of(Keep::No).map(|f| Drop {
                path: f.path.clone(),
                bytes: f.bytes,
                mtime: f.mtime,
            }));
            t.cited += u.of(Keep::Cited).count();
            t.cited_bytes += u.of(Keep::Cited).map(|f| f.bytes).sum::<u64>();
            units.push(u);
        }
    }
    // the cache state files of sessions that ended long ago, whatever --days says
    let stale = cachestate::stale(&c.rc.ctx, now as f64);
    if let (Some(dir), false) = (&cache_dir, stale.is_empty()) {
        let b: u64 = stale.iter().map(|s| s.bytes).sum();
        let what = format!(
            ": {} {} of sessions ended or not written over {} days ago, {} to free",
            stale.len(),
            word(stale.len(), "file", "files"),
            cachestate::PRUNE_DAYS,
            size(b)
        );
        said.push(glue(&[&"cache state ", &abbrev_home(dir), &what]));
        t.free += b;
        drop.extend(stale.into_iter().map(|s| Drop {
            path: PStr::bytes(&s.path),
            bytes: s.bytes,
            mtime: s.mtime,
        }));
    }
    let plan = plan_of(&drop);
    let mut total = format!(
        "total: {} {}, {} files, {} to free",
        units.len(),
        word(units.len(), "folder", "folders"),
        drop.len(),
        size(t.free)
    );
    if t.cited > 0 {
        total.push_str(&format!(
            " · kept: {} {} ({}) that a handoff or unpublished draft newer than {days} days cites",
            t.cited,
            word(t.cited, "file", "files"),
            size(t.cited_bytes)
        ));
    }
    if t.ro_units > 0 {
        let more = format!(
            " · {} more in read-only folders, not deleted",
            size(t.ro_free)
        );
        total.push_str(&more);
    }
    said.push(lit(&total));
    let young = acc.docs.iter().filter(|d| d.epoch > cut).count();
    said.push(lit(&format!(
        "handoffs and summary copies newer than {days} days: {young}"
    )));
    let Some(given) = plan_given else {
        said.push(lit(&if drop.is_empty() {
            "nothing to prune".to_string()
        } else {
            format!(
                "plan: {plan} (apply: prune --apply --plan {plan}, with the same --days, --min-mb, --root and --protect)"
            )
        }));
        said.iter().for_each(|l| out.say(l));
        return Ok(0);
    };
    if !util::is(given, &plan) {
        let why = format!(", now {plan}: run the dry run again");
        let why = glue(&[&"the dry run's plan was ", given, &why]);
        return Err(End::refuse_with("plan-changed", vec![why]));
    }
    // the guards compare ASCII names only
    let odd = |p: &PStr| !WINDOWS && !p.b.is_ascii();
    if drop.iter().any(|f| odd(&f.path)) || units.iter().any(|u| odd(&u.path)) {
        return Err(End::Perl);
    }

    let mans = manifests(&c.root, c.disposable.as_ref());
    let done = delete(&drop, &kept);
    let gone: HashSet<Key> = done.gone.iter().flat_map(forms).collect();
    let marked = if gone.is_empty() {
        0
    } else {
        mark(&c, &mans, &gone)?
    };
    units.iter().for_each(|u| remove_empty(u, &kept));
    said.push(lit(&format!(
        "deleted: {} files, {} · MANIFEST rows marked pruned: {marked} · failed: {}",
        done.gone.len(),
        size(done.bytes),
        done.failed.len()
    )));
    for (p, why) in done.failed.iter().take(10) {
        said.push(glue(&[&"  failed: ", &abbrev_home(p), &" (", why, &")"]));
    }
    if t.ro_units > 0 {
        said.push(lit("read-only folders: nothing deleted there"));
    }
    said.iter().for_each(|l| out.say(l));
    Ok(if done.failed.is_empty() { 0 } else { 3 })
}

/// The plan's hash: path, size and time of each file.
fn plan_of(drop: &[Drop]) -> String {
    let mut l: Vec<&Drop> = drop.iter().collect();
    l.sort_by_key(|f| key(&f.path));
    let rows: Vec<PStr> = l
        .iter()
        .map(|f| glue(&[&f.path, &format!("\t{}\t{}\n", f.bytes, f.mtime)]))
        .collect();
    let mut h = sutil::sha256_hex(&util::cat(&rows.iter().collect::<Vec<_>>()));
    h.truncate(12);
    h
}

#[derive(Default)]
struct Done {
    /// Deleted now, or gone before.
    gone: Vec<PStr>,
    bytes: u64,
    failed: Vec<(PStr, PStr)>,
}

/// The deletions: a file that is not what the plan saw stays.
fn delete(drop: &[Drop], kept: &[Entry]) -> Done {
    let mut d = Done::default();
    for f in drop {
        let folder =
            cut_last(&f.path).map(|(d, _)| if d.b.is_empty() { PStr::ascii("/") } else { d });
        let why = match folder.as_ref().map_or(Guard::Free, |p| guard(p, kept)) {
            Guard::Kept(p) => Some(glue(&[
                &"inside the protected path ",
                &abbrev_home(&p.path),
            ])),
            Guard::Unread => Some(lit("changed")),
            Guard::Free => None,
        };
        if let Some(why) = why {
            d.failed.push((f.path.clone(), why));
            continue;
        }
        let Some(m) = lstat(&f.path) else {
            d.gone.push(f.path.clone());
            continue;
        };
        if !m.is_file() || m.len() != f.bytes || mtime(&m) != f.mtime {
            d.failed.push((f.path.clone(), lit("changed")));
            continue;
        }
        match std::fs::remove_file(fs::path(&f.path.b)) {
            Ok(()) => {
                d.gone.push(f.path.clone());
                d.bytes += f.bytes;
            }
            Err(e) => d.failed.push((f.path.clone(), lit(&fs::os_reason(&e)))),
        }
    }
    d
}

/// The unit's folders that are empty now, deepest first, then an empty dated folder.
fn remove_empty(u: &Unit, kept: &[Entry]) {
    let mut below: Vec<Vec<u8>> = Vec::new();
    for f in &u.files {
        let slashes = f.rel.b.iter().enumerate().filter(|(_, c)| **c == b'/');
        below.extend(slashes.map(|(i, _)| f.rel.b[..i].to_vec()));
    }
    below.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    below.dedup();
    let below = below.into_iter().map(|b| under(&u.path, &PStr::bytes(&b)));
    let day = (u.kind == Kind::Disposable)
        .then(|| cut_last(&u.path))
        .flatten();
    let own = [Some(u.path.clone()), day.map(|(d, _)| d)];
    for d in below.chain(own.into_iter().flatten()) {
        if matches!(guard(&d, kept), Guard::Free) {
            let _ = std::fs::remove_dir(fs::path(&d.b));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No call of prune is Perl's on Windows, for whatever reason: it refuses, and says that nothing was done.
    #[test]
    fn a_call_of_perls_refuses_on_windows() {
        let End::Refused { why, after } = kept_here(End::Perl, OsKind::Windows) else {
            panic!("handed over");
        };
        assert!(util::is(&why, "pattern-needs-perl"));
        assert!(after[0].b.starts_with(b"nothing listed, nothing deleted: "));
        assert!(matches!(kept_here(End::Perl, OsKind::Unix), End::Perl));
        let other = kept_here(End::refuse("plan-changed"), OsKind::Windows);
        assert!(matches!(other, End::Refused { why, .. } if util::is(&why, "plan-changed")));
    }

    #[test]
    fn names_of_sweeps_and_copies() {
        let p = PStr::ascii;
        let k = Some(sweep_key(b"0b5e7a10", b"ab12cd"));
        assert_eq!(
            sweep_name(&p("2026-10-21_14-05-12_0b5e7a10-ab12cd-evidence")),
            k
        );
        assert_eq!(
            sweep_name(&p("2026-10-21_14-05-12_0b5e7a10-ab12cd-evidences")),
            None
        );
        assert_eq!(
            main_copy(&p("2026-10-21_14-05-12_0b5e7a10_c12-ab12cd-2")),
            k
        );
        assert_eq!(main_copy(&p("2026-10-21_14-05-12_0b5e7a10_c-ab12cd")), None);
        assert_eq!(unattr_copy(&p("2026-10-21_14-05-12_0b5e7a10_ab12cd")), k);
        assert_eq!(
            unattr_copy(&p("2026-10-21_14-05-12_0b5e7a10_ab12cd-")),
            None
        );
    }

    #[test]
    fn line_references() {
        let w = |s: &str| {
            without_line(s.as_bytes(), true).map(|b| String::from_utf8_lossy(b).into_owned())
        };
        for (s, want) in [
            ("a:120", "a"),
            ("a:120-130", "a"),
            ("a:120\u{2013}130", "a"),
            ("a:120:5", "a"),
            ("a:1:2:3", "a:1"),
            ("a#L12", "a"),
            ("a#L12-20", "a"),
            ("a#L12-L20", "a"),
        ] {
            assert_eq!(w(s).as_deref(), Some(want), "{s}");
        }
        for s in ["a", "a:", "a:x1", "a12", "a-12", "a#12", "a#L", ""] {
            assert_eq!(w(s), None, "{s}");
        }
    }
}
