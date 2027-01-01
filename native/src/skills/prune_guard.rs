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
//!
//! **Windows** keeps both tests and takes every name: a file system there tells the two forms of one letter
//! apart, so there is nothing to compose, and letter case is ignored by Unicode's rules. Every path is brought
//! to one form first (prune_paths.rs). One whose place cannot be told refuses the run: no drive and no share,
//! a drive that is not there, a folder that cannot be looked at or has no identity, a link to nowhere.

use super::prune_paths::{folded, told, told_home};
use super::sutil::{abbrev_home, core_real_path, glue, real_of};
use crate::corelib::util;
use crate::jsonc::PStr;
use crate::plat::{OsKind, fs};

const WINDOWS: bool = cfg!(windows);

type Parts = Vec<Vec<u8>>;

/// `/` and the parts. Windows: the first part is the root, `C:` or `//server/share`.
fn at(parts: &[Vec<u8>]) -> Vec<u8> {
    let l = parts.join(&b'/');
    match (WINDOWS, parts.len()) {
        (false, _) => [b"/", l.as_slice()].concat(),
        (true, 1) => [l.as_slice(), b"/"].concat(),
        (true, _) => l,
    }
}

fn split(p: &[u8]) -> Parts {
    let parts = p.split(|&c| c == b'/').filter(|x| !x.is_empty());
    let mut parts: Parts = parts.map(<[u8]>::to_vec).collect();
    if WINDOWS && p.starts_with(b"//") && parts.len() > 1 {
        let share = parts.remove(1);
        parts[0] = [b"//", parts[0].as_slice(), b"/", &share].concat();
    }
    parts
}

fn lower(p: &[Vec<u8>]) -> Parts {
    let one = |x: &Vec<u8>| match OsKind::HOST {
        OsKind::Unix => x.to_ascii_lowercase(),
        os => folded(x, os),
    };
    p.iter().map(one).collect()
}

/// Whether a path is there; None when nobody can tell: no right to look, a link to nowhere, a drive that
/// does not answer.
fn there(p: &[u8]) -> Option<bool> {
    let at = fs::path(p);
    if !WINDOWS {
        return Some(at.exists());
    }
    let gone = |e: std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
    match std::fs::metadata(&at) {
        Ok(_) => Some(true),
        Err(e) => (gone(e) && std::fs::symlink_metadata(&at).is_err_and(gone)).then_some(false),
    }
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
    /// The identity of the real path's first i parts; the first is `/`'s (Windows: nothing's).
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
/// delete from); else the path is folded as text first, as prune reads and deletes in it. None: no absolute
/// path, or on Windows one whose place cannot be told.
pub fn info(p: &PStr, physical: bool) -> Option<Info> {
    let mut form = told_home(&p.b, OsKind::HOST)?;
    if !physical {
        form = fs::clean_path(&form, None)?;
    }
    let mut parts = split(&form);
    parts.retain(|x| x != b".");
    let mut missing: Parts = Vec::new();
    while !parts.is_empty() && !there(&at(&parts))? {
        missing.insert(0, parts.pop()?);
    }
    let head = at(&parts);
    let real = if WINDOWS {
        // (an empty one: the drive is not there)
        told(&real_of(&head).filter(|_| !parts.is_empty())?, OsKind::HOST)?
    } else {
        real_of(&head).unwrap_or(head)
    };
    let mut raw = split(&real);
    let mut tail: Parts = Vec::new();
    // `..` under a missing folder reads as text
    for x in missing {
        if x != b".." {
            tail.push(x);
        } else if tail.pop().is_none() && raw.len() > usize::from(WINDOWS) {
            raw.pop();
        }
    }
    let whole = [raw.clone(), tail.clone()].concat();
    let one = |n: usize| (n > 0 || !WINDOWS).then(|| id(&at(&raw[..n]))).flatten();
    let ids: Vec<Option<String>> = (0..=raw.len()).map(one).collect();
    if WINDOWS && ids.last()?.is_none() {
        return None;
    }
    Some(Info {
        ids,
        names: lower(&raw),
        tail: lower(&tail),
        texts: forms_of(text_parts(&at(&whole))),
        real,
        raw,
    })
}

impl Info {
    /// Every name of the path is ASCII (module text); on Windows none needs to be.
    pub fn ascii(&self) -> bool {
        WINDOWS || self.real.is_ascii() && self.tail.iter().all(|t| t.is_ascii())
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
    // (`/` and `C:/` end in one)
    let base = r.real.strip_suffix(b"/").unwrap_or(&r.real);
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
    let folded = if WINDOWS {
        told(
            &fs::real_path(&told_home(&path.b, OsKind::HOST)?)?,
            OsKind::HOST,
        )?
    } else {
        core_real_path(&util::root_form(&path.b)?)?
    };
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
    let odd =
        |p: &PStr, i: Option<&Info>| !WINDOWS && !p.b.is_ascii() || i.is_some_and(|i| !i.ascii());
    if infos.iter().any(|(_, p, i)| odd(p, i.as_ref())) {
        return Verdict::NotAscii;
    }
    let (mut lines, mut entries) = (Vec::new(), Vec::new());
    for (from, path) in named {
        let e = entry(from, path);
        let texts_odd = |e: &Entry| !WINDOWS && e.texts.iter().flatten().any(|t| !t.is_ascii());
        if odd(path, e.as_ref().map(|e| &e.info)) || e.as_ref().is_some_and(texts_odd) {
            return Verdict::NotAscii;
        }
        match e {
            Some(e) => entries.push(e),
            None => {
                let why = match told_home(&path.b, OsKind::HOST) {
                    None => "not an absolute path",
                    Some(_) => "its folder cannot be told from others",
                };
                let why = format!(": {why} (nothing deleted; fix the entry)");
                lines.push(glue(&[&from, &" entry ", &abbrev_home(path), &why]));
            }
        }
    }
    for (label, path, i) in &infos {
        let Some(i) = i else {
            if WINDOWS {
                let why = ": its folder cannot be told from others (nothing deleted)";
                lines.push(glue(&[label, &" ", &abbrev_home(path), &why]));
            }
            continue;
        };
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
    /// It is a path that this helper cannot compare: a name is not ASCII, or on Windows its place cannot be
    /// told.
    Unread,
}

/// prune.pm `_guard_path`. Known limit, as in Perl: the system still follows the path's links at the unlink
/// itself, so a swap between this look and that call is not seen.
pub fn guard<'a>(folder: &PStr, entries: &'a [Entry]) -> Guard<'a> {
    if entries.is_empty() {
        return Guard::Free;
    }
    let Some(i) = info(folder, true) else {
        return if WINDOWS { Guard::Unread } else { Guard::Free };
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

    /// Every spelling of a folder is the folder; what cannot be told refuses; a name that is not ASCII
    /// is compared like any other.
    #[cfg(windows)]
    #[test]
    fn a_root_that_touches_a_protected_path_on_windows() {
        let d = crate::testkit::fresh_dir("prune-guard").unwrap();
        let d = String::from_utf8(fs::real_path(&fs::os_text(d.as_os_str())).unwrap()).unwrap();
        for x in ["Keep/in", "near", "\u{dc}n\u{ef}"] {
            std::fs::create_dir_all(format!("{d}/{x}")).unwrap();
        }
        let link = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J", "link", "Keep"])
            .current_dir(&d)
            .output()
            .unwrap();
        assert!(link.status.success(), "{link:?}");
        let v = |root: &str, keep: &str| match verdict(
            &[],
            &[&PStr::chars(keep)],
            &[("r", Some(PStr::chars(root)))],
        ) {
            Verdict::Refused(l)
                if l.iter()
                    .any(|l| String::from_utf8_lossy(&l.b).contains(" the protected path ")) =>
            {
                'r'
            }
            Verdict::Refused(_) => 'u',
            Verdict::Clear(_) => 'c',
            Verdict::NotAscii => 'n',
        };
        let p = |s: &str| format!("{d}/{s}");
        let spelled = |s: &str| {
            let f = p(s);
            let msys = format!("/{}{}", f[..1].to_lowercase(), &f[2..]);
            [
                f.clone(),
                f.replace('/', "\\"),
                f.to_uppercase(),
                f.to_lowercase(),
                msys,
                format!("{f}/"),
                format!("{f}. "),
            ]
        };
        for (root, keep) in [
            ("Keep", "Keep"),
            ("Keep/in", "Keep"),
            ("Keep/none/x", "Keep"),
            ("link", "Keep"),
            ("link/in", "Keep"),
            ("Keep", "link"),
            ("near", "near/none/yet"),
            ("near/none/yet/x", "near/none/yet"),
            ("near/../Keep/in", "Keep"),
            ("\u{dc}n\u{ef}", "\u{dc}n\u{ef}"),
            ("\u{dc}n\u{ef}/a", "\u{dc}n\u{ef}"),
            ("near/\u{dc}/x", "near/\u{dc}"),
        ] {
            for k in spelled(keep) {
                assert_eq!(v(&p(root), &k), 'r', "{root} {k}");
            }
            for r in spelled(root) {
                assert_eq!(v(&r, &p(keep)), 'r', "{r} {keep}");
            }
        }
        // the folder above, and the drive
        assert_eq!((v(&d, &p("Keep")), v(&d[..3], &p("Keep"))), ('r', 'r'));
        for (root, keep) in [
            ("near", "Keep"),
            ("Keep2", "Keep"),
            ("near/a", "near/b"),
            ("near", "\u{dc}n\u{ef}"),
        ] {
            assert_eq!(v(&p(root), &p(keep)), 'c', "{root} {keep}");
        }
        for odd in ["/tmp/x", "x", "C:x", "", r"\\.\C:\x", "C:/a|b", "B:/none"] {
            assert_eq!(
                (v(&p("near"), odd), v(odd, &p("Keep"))),
                ('u', 'u'),
                "{odd}"
            );
        }
        let Verdict::Clear(l) = verdict(&[PStr::chars(&p("keep"))], &[], &[]) else {
            panic!("no root, no refusal")
        };
        let g = |s: &str| guard(&PStr::chars(s), &l);
        assert!(matches!(g(&p("near")), Guard::Free));
        assert!(matches!(g(&p("link/in")), Guard::Kept(_)));
        assert!(matches!(g(&p("KEEP")), Guard::Kept(_)));
        // a folder above a protected one: its own files may go
        assert!(matches!(g(&d), Guard::Free));
        // a link to nowhere
        std::fs::remove_dir_all(p("Keep")).unwrap();
        assert!(matches!(g(&p("link/in")), Guard::Unread));
        std::fs::remove_dir(p("link")).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }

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
