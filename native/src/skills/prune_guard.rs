//! prune_guard: the folders `prune` must never work in (plugin/helper/lib/skills/prune.pm, "protected
//! roots"): the setting prune_protected_roots and each `--protect DIR`. A root that is one, lies in one or
//! holds one refuses the whole run, and each file and folder is asked again just before it goes.
//!
//! Two tests, and either one refuses:
//! - **identity**: device and inode of every existing folder on a path, so that two spellings, a link, a
//!   bind mount or a macOS firmlink are the folder they name; the parts that do not exist compare as
//!   text ([`within`]), and a root above an alias is found through [`holds_alias`];
//! - **text**: the real paths by whole parts, letter case ignored on macOS and Windows, on macOS also
//!   through the Data volume's join point.
//!
//! **ASCII only.** Perl brings names to Unicode's NFC before it compares them; Rust's standard library has
//! no NFC. So [`Info::ascii`] tells a path whose names are not all ASCII, and prune.rs hands the call to
//! Perl before anything is deleted. A folder that becomes one while the files go is not deleted from
//! ([`Guard::Unread`]).

use super::sutil::{abbrev_home, core_real_path, glue, real_of};
use crate::corelib::util;
use crate::jsonc::PStr;
use crate::plat::fs;

type Parts = Vec<Vec<u8>>;

/// `/` and the parts.
fn at(parts: &[Vec<u8>]) -> Vec<u8> {
    [b"/", parts.join(&b'/').as_slice()].concat()
}

fn split(p: &[u8]) -> Parts {
    let parts = p.split(|&c| c == b'/').filter(|x| !x.is_empty());
    parts.map(<[u8]>::to_vec).collect()
}

fn lower(p: &[Vec<u8>]) -> Parts {
    p.iter().map(|x| x.to_ascii_lowercase()).collect()
}

/// prune.pm `_text_parts`: the platform decides whether letter case counts, never a setting.
fn text_parts(p: &[u8]) -> Parts {
    let l = split(p);
    if cfg!(any(target_os = "macos", windows)) {
        lower(&l)
    } else {
        l
    }
}

/// prune.pm `_forms_of`: on macOS the path through /System/Volumes/Data too, or without it.
fn forms_of(p: Parts) -> Vec<Parts> {
    if !cfg!(target_os = "macos") {
        return vec![p];
    }
    let pre: Parts = ["system", "volumes", "data"].map(|x| x.into()).to_vec();
    let other = match p.strip_prefix(pre.as_slice()) {
        Some(rest) => rest.to_vec(),
        None => [pre, p.clone()].concat(),
    };
    vec![p, other]
}

/// prune.pm `_id`: `dev:ino` of a folder; None when it is missing or has no usable identity.
fn id(p: &[u8]) -> Option<String> {
    fs::dev_ino(p).filter(|i| !i.ends_with(":0"))
}

/// prune.pm `_info`: a path as the file system has it.
#[derive(Clone, Debug)]
pub struct Info {
    /// The identity of the real path's first i parts; the first is `/`'s.
    ids: Vec<Option<String>>,
    /// The parts that exist, in small letters.
    names: Parts,
    /// The parts that do not, in small letters.
    tail: Parts,
    real: Vec<u8>,
    raw: Parts,
    texts: Vec<Parts>,
}

/// `physical`: `..` in the part that exists is the file system's to read (a protected entry, a folder to
/// delete from); else the path is folded as text first, as prune reads and deletes in it.
pub fn info(p: &PStr, physical: bool) -> Option<Info> {
    let mut form = util::root_form(&p.b)?;
    if !physical {
        form = fs::clean_path(&form, None)?;
    }
    let mut parts = split(&form);
    parts.retain(|x| x != b".");
    let mut missing: Parts = Vec::new();
    while !parts.is_empty() && !fs::path(&at(&parts)).exists() {
        missing.insert(0, parts.pop()?);
    }
    let head = at(&parts);
    let real = real_of(&head).unwrap_or(head);
    let mut raw = split(&real);
    let mut tail: Parts = Vec::new();
    // `..` under a missing folder reads as text
    for x in missing {
        if x != b".." {
            tail.push(x);
        } else if tail.pop().is_none() {
            raw.pop();
        }
    }
    let whole = [raw.clone(), tail.clone()].concat();
    Some(Info {
        ids: (0..=raw.len()).map(|n| id(&at(&raw[..n]))).collect(),
        names: lower(&raw),
        tail: lower(&tail),
        texts: forms_of(text_parts(&at(&whole))),
        real,
        raw,
    })
}

impl Info {
    /// Every name of the path is ASCII (module text).
    pub fn ascii(&self) -> bool {
        self.real.is_ascii() && self.tail.iter().all(|t| t.is_ascii())
    }
}

/// prune.pm `_within`: how many parts `x` has beyond `y` (0: the same folder), when it is `y` or lies in it.
fn within(x: &Info, y: &Info) -> Option<usize> {
    let hid = y.ids.last()?.as_ref()?;
    x.ids.iter().enumerate().find_map(|(j, i)| {
        let rest = [&x.names[j..], &x.tail].concat();
        (i.as_ref() == Some(hid) && rest.starts_with(&y.tail)).then(|| rest.len() - y.tail.len())
    })
}

/// prune.pm `_holds_alias`: the existing root holds the protected path's deepest existing folder under the
/// same last names. A way through a link inside the root does not count: prune never follows one.
fn holds_alias(r: &Info, p: &Info) -> bool {
    let Some(Some(hid)) = p.ids.last() else {
        return false;
    };
    if !r.tail.is_empty() {
        return false;
    }
    let base: &[u8] = if r.real == b"/" { b"" } else { &r.real };
    (0..p.raw.len()).any(|k| {
        let mut q = base.to_vec();
        for part in &p.raw[k..] {
            q.push(b'/');
            q.extend_from_slice(part);
            match std::fs::symlink_metadata(fs::path(&q)) {
                Ok(m) if !m.file_type().is_symlink() => {}
                _ => return false,
            }
        }
        id(&q).as_ref() == Some(hid)
    })
}

/// How a root touches a protected path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Equals,
    Inside,
    Contains,
}

/// prune.pm `_overlap`.
fn overlap(x: &Parts, y: &Parts) -> Option<How> {
    if x == y {
        Some(How::Equals)
    } else if x.starts_with(y) {
        Some(How::Inside)
    } else if y.starts_with(x) {
        Some(How::Contains)
    } else {
        None
    }
}

/// A protected path: where it was named, and its forms.
#[derive(Clone, Debug)]
pub struct Entry {
    from: &'static str,
    pub path: PStr,
    info: Info,
    texts: Vec<Parts>,
}

/// prune.pm `_entry`; None when the path is not absolute (after `~`).
fn entry(from: &'static str, path: &PStr) -> Option<Entry> {
    // `..` folded as text, beside the info's own reading
    let folded = core_real_path(&util::root_form(&path.b)?)?;
    let info = info(path, true)?;
    let mut texts = forms_of(text_parts(&folded));
    texts.extend(info.texts.iter().cloned());
    Some(Entry {
        from,
        path: path.clone(),
        info,
        texts,
    })
}

/// prune.pm `_hit`.
fn hit(r: &Info, p: &Entry) -> Option<How> {
    if let Some(n) = within(r, &p.info) {
        return Some(if n > 0 { How::Inside } else { How::Equals });
    }
    if let Some(n) = within(&p.info, r) {
        return Some(if n > 0 { How::Contains } else { How::Equals });
    }
    if holds_alias(r, &p.info) {
        return Some(How::Contains);
    }
    let mut pairs = r
        .texts
        .iter()
        .flat_map(|x| p.texts.iter().map(move |y| (x, y)));
    pairs.find_map(|(x, y)| overlap(x, y))
}

/// What stands in the way of a run, or the entries it must keep off.
pub enum Verdict {
    /// The refusal's lines: nothing is listed and nothing deleted.
    Refused(Vec<PStr>),
    Clear(Vec<Entry>),
    /// A name is not ASCII: the call is Perl's.
    NotAscii,
}

/// prune.pm `_protected_refusal`: each root that touches a protected path, and each entry that cannot be read
/// (not an absolute path), which refuses too. The roots are asked for ASCII names also when nothing is
/// protected.
pub fn verdict(listed: &[PStr], flags: &[&PStr], roots: &[(&str, Option<PStr>)]) -> Verdict {
    let listed = listed.iter().map(|p| ("prune_protected_roots", p));
    let named: Vec<(&'static str, &PStr)> = listed
        .chain(flags.iter().map(|p| ("--protect", *p)))
        .collect();
    let mut infos: Vec<(&str, &PStr, Option<Info>)> = Vec::new();
    for (label, path) in roots {
        if let Some(p) = path {
            infos.push((label, p, info(p, false)));
        }
    }
    let odd = |p: &PStr, i: Option<&Info>| !p.b.is_ascii() || i.is_some_and(|i| !i.ascii());
    if infos.iter().any(|(_, p, i)| odd(p, i.as_ref())) {
        return Verdict::NotAscii;
    }
    let (mut lines, mut entries) = (Vec::new(), Vec::new());
    for (from, path) in named {
        let e = entry(from, path);
        let texts_odd = |e: &Entry| e.texts.iter().flatten().any(|t| !t.is_ascii());
        if odd(path, e.as_ref().map(|e| &e.info)) || e.as_ref().is_some_and(texts_odd) {
            return Verdict::NotAscii;
        }
        match e {
            Some(e) => entries.push(e),
            None => lines.push(glue(&[
                &from,
                &" entry ",
                &abbrev_home(path),
                &": not an absolute path (nothing deleted; fix the entry)",
            ])),
        }
    }
    for (label, path, i) in &infos {
        let Some(i) = i else { continue };
        for p in &entries {
            let Some(how) = hit(i, p) else { continue };
            let rel = match how {
                How::Equals => "is",
                How::Inside => "lies inside",
                How::Contains => "holds",
            };
            let rel = format!(" {rel} the protected path ");
            let from = format!(" ({})", p.from);
            let (path, kept) = (abbrev_home(path), abbrev_home(&p.path));
            lines.push(glue(&[label, &" ", &path, &rel, &kept, &from]));
        }
    }
    if lines.is_empty() {
        return Verdict::Clear(entries);
    }
    lines.push(PStr::ascii(
        "nothing listed, nothing deleted: change the root or the protected list",
    ));
    Verdict::Refused(lines)
}

/// What a folder is at this moment, just before something in it goes.
pub enum Guard<'a> {
    Free,
    /// It is this protected path now, or lies in it.
    Kept(&'a Entry),
    /// It is a path that this helper cannot compare: a name is not ASCII.
    Unread,
}

/// prune.pm `_guard_path`. Known limit, as in Perl: the system still follows the path's links at the unlink
/// itself, so a swap between this look and that call is not seen.
pub fn guard<'a>(folder: &PStr, entries: &'a [Entry]) -> Guard<'a> {
    let Some(i) = info(folder, true).filter(|_| !entries.is_empty()) else {
        return Guard::Free;
    };
    if !i.ascii() {
        return Guard::Unread;
    }
    let kept = |p: &&Entry| hit(&i, p).is_some_and(|h| h != How::Contains);
    entries.iter().find(kept).map_or(Guard::Free, Guard::Kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_overlap_by_whole_parts() {
        let o = |a: &str, b: &str| overlap(&split(a.as_bytes()), &split(b.as_bytes()));
        assert_eq!(o("/a/b", "/a/b/"), Some(How::Equals));
        assert_eq!(o("/a/b/c", "/a/b"), Some(How::Inside));
        assert_eq!(o("/a", "/a/b"), Some(How::Contains));
        assert_eq!(o("/", "/a/b"), Some(How::Contains));
        assert_eq!(o("/a/bc", "/a/b"), None);
    }

    /// Every way a root can touch a protected path refuses; a neighbour does not.
    #[cfg(unix)]
    #[test]
    fn a_root_that_touches_a_protected_path() {
        let d = crate::testkit::fresh_dir("prune-guard").unwrap();
        let d = std::fs::canonicalize(d).unwrap();
        let p = |s: &str| PStr::bytes(&fs::os_text(d.join(s).as_os_str()));
        for x in ["keep/in", "near", "ünï"] {
            std::fs::create_dir_all(d.join(x)).unwrap();
        }
        std::os::unix::fs::symlink("keep", d.join("link")).unwrap();
        let v = |root: &str, keep: &str| match verdict(&[], &[&p(keep)], &[("r", Some(p(root)))]) {
            Verdict::Refused(_) => 'r',
            Verdict::Clear(_) => 'c',
            Verdict::NotAscii => 'n',
        };
        for (root, keep) in [
            ("keep", "keep"),
            ("keep/in", "keep"),
            ("keep/none/x", "keep"),
            (".", "keep"),
            ("link", "keep"),
            ("link/in", "keep"),
            ("keep", "link"),
            ("near", "near/none/yet"),
            ("near/none/yet/x", "near/none/yet"),
            ("near/../keep/in", "keep"),
        ] {
            assert_eq!(v(root, keep), 'r', "{root} {keep}");
        }
        for (root, keep) in [("near", "keep"), ("keep2", "keep"), ("near/a", "near/b")] {
            assert_eq!(v(root, keep), 'c', "{root} {keep}");
        }
        assert_eq!((v("ünï", "keep"), v("near", "ünï")), ('n', 'n'));
        std::os::unix::fs::symlink("ünï", d.join("odd")).unwrap();
        assert_eq!((v("odd", "keep"), v("near", "odd/x")), ('n', 'n'));
        let Verdict::Clear(l) = verdict(&[p("keep")], &[], &[]) else {
            panic!("no root, no refusal")
        };
        assert!(matches!(guard(&p("near"), &l), Guard::Free));
        assert!(matches!(guard(&p("link/in"), &l), Guard::Kept(_)));
        assert!(matches!(guard(&p("odd"), &l), Guard::Unread));
        // a folder above a protected one: its own files may go
        assert!(matches!(guard(&p("."), &l), Guard::Free));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
