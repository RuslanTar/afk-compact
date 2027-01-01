//! risk_paths: the words of a command and the paths they name, for `risk` (plugin/helper/lib/skills/risk.pm
//! `_words` and the functions from `_outside` to `_tracked`).
//!
//! What cannot be told counts as outside, as not defined or as not tracked, so the caller asks. A pattern
//! that could not run is noted ([`perl::take_failure`]): risk.rs asks then, whatever stands here.

use super::gitfacts;
use super::perl::{self, S, s};
use super::sctx::after;
use super::sutil::{self, glue};
use crate::corelib::util;
use crate::jsonc::{PStr, Val};
use crate::plat::{self, OsKind};
use std::ops::Range;

/// The folder a command runs in, and the top of its work tree: None outside git, or when git did not say.
#[derive(Clone, Copy)]
pub struct Place<'a> {
    pub cwd: &'a PStr,
    pub top: Option<&'a PStr>,
}

/// The characters of a string, as places in its buffer.
fn chars(x: &S) -> Vec<Range<usize>> {
    let b = &x.0.b;
    let starts = |i: &usize| !x.0.utf8 || b[*i] & 0xC0 != 0x80;
    let mut at: Vec<usize> = (0..b.len()).filter(starts).collect();
    at.push(b.len());
    at.windows(2).map(|w| w[0]..w[1]).collect()
}

/// Perl's `\s` of one character.
fn blank(x: &S, r: &Range<usize>) -> bool {
    let b = &x.0.b[r.clone()];
    if let [c] = b {
        return matches!(c, 0x09..=0x0d | b' ');
    }
    std::str::from_utf8(b).is_ok_and(|t| t.chars().all(char::is_whitespace))
}

/// skills::risk::_words: the words of a segment, with quotes and backslashes taken off as a shell does.
pub fn words(seg: &S) -> Vec<S> {
    let l = chars(seg);
    let is = |i: usize, c: u8| l.get(i).is_some_and(|r| seg.0.b[r.clone()] == [c]);
    let mut out: Vec<S> = Vec::new();
    let mut cur: Option<S> = None;
    let mut i = 0;
    while i < l.len() {
        if blank(seg, &l[i]) {
            out.extend(cur.take());
            i += 1;
            continue;
        }
        let w = cur.get_or_insert_with(S::default);
        let mut take = |a: usize, b: usize| {
            if a < b {
                w.push(&seg.at(l[a].start, l[b - 1].end));
            }
        };
        if is(i, b'\\') {
            // one at the end stands for nothing
            take(i + 1, (i + 2).min(l.len()));
            i += 2;
        } else if is(i, b'\'') {
            let end = (i + 1..l.len()).find(|&j| is(j, b'\''));
            let end = end.unwrap_or(l.len());
            take(i + 1, end);
            i = end + 1;
        } else if is(i, b'"') {
            i += 1;
            while i < l.len() && !is(i, b'"') {
                if is(i, b'\\') && b"\"\\$`".iter().any(|&c| is(i + 1, c)) {
                    i += 1;
                }
                take(i, i + 1);
                i += 1;
            }
            i += 1;
        } else {
            take(i, i + 1);
            i += 1;
        }
    }
    out.extend(cur);
    out
}

/// `$p =~ m{\A/} ? $p : "$cwd/$p"`.
fn full(p: &S, cwd: &PStr) -> PStr {
    if util::rooted(&p.0.b) {
        p.0.clone()
    } else {
        glue(&[cwd, &"/", &p.0])
    }
}

/// Whether a path is the top or below it, by whole parts.
fn within(p: &PStr, top: &PStr) -> bool {
    util::eq(p, top) || after(&glue(&[p, &"/"]), &glue(&[top, &"/"])).is_some()
}

/// The word as a path: on Windows `\\` parts folders too.
fn as_path(p: &S) -> S {
    S(PStr {
        b: plat::output_form(&p.0.b, OsKind::HOST),
        utf8: p.0.utf8,
    })
}

/// On Windows a word whose place cannot be told: `/c/x` and `/tmp/x` are in Git Bash's own tree, `C:x` in
/// another drive's current folder.
fn placeless(p: &S, cwd: &PStr) -> bool {
    plat::resolve(&p.0.b, &cwd.b, OsKind::HOST).is_none()
}

/// skills::risk::_outside: the real path is outside the work tree.
pub fn outside(p: &S, at: Place) -> bool {
    let Some(top) = at.top else { return true };
    let p = &as_path(p);
    if placeless(p, at.cwd) {
        return true;
    }
    let real = sutil::abs_path(&full(p, at.cwd));
    real.is_none_or(|r| !within(&r, top))
}

fn cwd_outside(at: Place) -> bool {
    outside(&S(at.cwd.clone()), at)
}

/// skills::risk::_read_outside: a word of a read-only segment names something outside the work tree.
pub fn read_outside(seg: &S, at: Place) -> bool {
    let Some(top) = at.top else { return true };
    if cwd_outside(at) {
        return true;
    }
    let w = words(seg);
    let parts = w.iter().skip(1).filter(|t| !t.is_empty());
    let parts = parts.map(as_path).flat_map(|t| path_parts(&t));
    parts.into_iter().any(|p| {
        if placeless(&p, at.cwd) {
            return true;
        }
        let abs = full(&p, at.cwd);
        let there = || sutil::exists(&abs) || sutil::is_link(&abs);
        steps_out(&p, at.cwd, top) || (there() && outside(&p, at))
    })
}

/// skills::risk::_path_parts: the word itself; an option's value behind `=`; for a short option with a
/// `/`, each tail behind its letters.
pub fn path_parts(t: &S) -> Vec<S> {
    let b = &t.0.b;
    if !b.starts_with(b"-") {
        return vec![t.clone()];
    }
    if let Some(c) = t.cap(r"\A--?[A-Za-z0-9][A-Za-z0-9_-]*=(.+)\z", "s") {
        return vec![c.s(1)];
    }
    let slash = b.iter().position(|&c| c == b'/');
    let Some(slash) = slash.filter(|_| !b.starts_with(b"--")) else {
        return Vec::new();
    };
    // the letters before the slash are ASCII, or the walk ends
    let letters = b[1..slash].iter().take_while(|c| c.is_ascii_alphanumeric());
    (2..2 + letters.count()).map(|i| t.rest(i)).collect()
}

/// skills::risk::_steps_out: a path with a `..` step leaves the work tree when its steps are taken as
/// written.
pub fn steps_out(p: &S, cwd: &PStr, top: &PStr) -> bool {
    let p = &as_path(p);
    let steps = p.fields(b'/');
    if !steps.iter().any(|x| *x == "..") {
        return false;
    }
    let mut at: Vec<S> = Vec::new();
    let whole = util::rooted(&p.0.b);
    // (`C:` is the first step of a path with a drive)
    let slash = if whole { &p.0.b } else { &cwd.b }.starts_with(b"/");
    if !whole {
        at = S(cwd.clone()).fields(b'/');
        at.retain(|x| !x.is_empty());
    }
    for x in steps {
        if x == ".." {
            if at.pop().is_none() {
                return true;
            }
        } else if !x.is_empty() && x != "." {
            at.push(x);
        }
    }
    let root = if slash || OsKind::HOST == OsKind::Unix {
        "/"
    } else {
        ""
    };
    let n = perl::cat(&[&s(root), &perl::join("/", &at)]);
    !within(&n.0, top)
}

/// `%WRITE_CMD`.
const WRITES: [&str; 10] = [
    "cp", "mv", "ln", "tee", "install", "touch", "mkdir", "rsync", "dd", "truncate",
];

/// skills::risk::_write_outside: a write command or a redirect goes to the home folder, the root, a
/// parent folder or a real path outside the work tree.
pub fn write_outside(seg: &S, at: Place) -> bool {
    let mut to = seg.firsts(r#"(?:\d?>>?|&>)\s*("[^"]*"|\S+)"#, "");
    let w = words(seg);
    let name = |i: usize| {
        let x = w.get(i).map_or_else(|| PStr::ascii(""), |x| x.0.clone());
        S(sutil::basename(&x))
    };
    let mut verb = name(0);
    if verb == "sudo" {
        verb = name(1);
    }
    if !w.is_empty() && WRITES.iter().any(|x| verb == *x) {
        for t in &w[1..] {
            let valued = t.m(r"\A--?[a-z-]+=", "");
            if t.0.b.starts_with(b"-") && !valued {
                continue;
            }
            let mut t = t.with(r"\A--?[a-z-]+=", "", "");
            t.sub(r"\Aof=", "", "");
            to.push(t);
        }
    }
    to.into_iter().any(|t| target_outside(&t, at))
}

fn target_outside(t: &S, at: Place) -> bool {
    let t = t.with_all(r#"\A"|"\z"#, "", "");
    if t.is_empty() {
        return false;
    }
    let t = as_path(&t);
    if placeless(&t, at.cwd) {
        return true;
    }
    let b = &t.0.b;
    let away = ["~", "$HOME", "${HOME}", "/", "../"];
    if away.iter().any(|a| b.starts_with(a.as_bytes())) || t == ".." || at.top.is_none() {
        return true;
    }
    let dir = if b.contains(&b'/') {
        S(sutil::dirname(&t.0))
    } else {
        s(".")
    };
    outside(&dir, at) || (sutil::is_link(&full(&t, at.cwd)) && outside(&t, at))
}

/// skills::risk::_defined_target: the repository defines what a test or build command runs, in a file that
/// git tracks.
pub fn defined_target(seg: &S, at: Place) -> bool {
    if at.top.is_none() || cwd_outside(at) {
        return false;
    }
    let w = words(seg);
    let Some(prog) = w.first() else { return false };
    let is = |l: &[&str]| l.iter().any(|x| *prog == *x);
    let dir = PStr::bytes(&at.cwd.b);
    let path = |f: &PStr| glue(&[&dir, &"/", f]);
    let file = |f: &str| sutil::is_file(&path(&PStr::ascii(f)));
    let names = sutil::list_dir(&dir);
    // the name as the folder lists it: a disk that ignores case finds `makefile` for Makefile, and git
    // tracks the listed name
    let listed = |f: &str| -> Option<PStr> {
        if !file(f) {
            return None;
        }
        let same = names.iter().find(|n| util::is(n, f));
        let lower = PStr::ascii(&f.to_ascii_lowercase());
        same.or_else(|| names.iter().find(|n| util::eq(&util::lc(n), &lower)))
            .cloned()
    };
    let has = |f: &str| listed(f).filter(|n| tracked(at.cwd, n));
    // the text of a tracked file alone, to the size Perl reads
    let read = |f: &str| sutil::read_text(&path(&has(f)?), Some(1_048_576));
    if is(&["make"]) {
        let Some(t) = w.get(1) else { return false };
        // make reads the first of these that is there
        let l = ["GNUmakefile", "makefile", "Makefile"];
        let text = l.into_iter().find(|f| file(f)).and_then(read);
        let rule = r"^{}[ \t]*(?:[ \t][^:=\n]*)?::?(?![=])";
        return text.is_some_and(|x| S(x).m(&perl::re(rule, "m", &[&perl::quote(t)]), ""));
    }
    if is(&["rake"]) || (is(&["bundle"]) && w.get(2).is_some_and(|x| *x == "rake")) {
        let l = ["Rakefile", "rakefile", "Rakefile.rb", "rakefile.rb"];
        let first = l.into_iter().find(|f| file(f));
        return first.is_some_and(|f| has(f).is_some());
    }
    if is(&["gradle", "./gradlew"]) {
        if is(&["./gradlew"]) && has("gradlew").is_none() {
            return false;
        }
        let l = [
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
        ];
        let l: Vec<&str> = l.into_iter().filter(|f| file(f)).collect();
        return !l.is_empty() && l.iter().all(|f| has(f).is_some());
    }
    if is(&["npm", "pnpm", "yarn"]) {
        let run = w.get(1).is_some_and(|x| *x == "run");
        let Some(script) = w.get(if run { 2 } else { 1 }) else {
            return false;
        };
        let doc = read("package.json").and_then(|t| sutil::json_decode(&t.b));
        let scripts = doc.as_ref().and_then(|d| d.get("scripts"));
        return match scripts {
            Some(Val::Map(l) | Val::Obj(l)) => {
                let one = l.iter().rev().find(|(k, _)| util::eq(k, &script.0));
                one.is_some_and(|(_, v)| !matches!(v, Val::Null))
            }
            _ => false,
        };
    }
    is(&["cargo", "go", "pytest", "python", "python3"])
}

/// skills::risk::_tracked: git tracks the file; false when it cannot tell.
fn tracked(cwd: &PStr, f: &PStr) -> bool {
    let args = ["ls-files", "--error-unmatch", "--"];
    let r = gitfacts::ran(&cwd.b, &args, Some(&f.b));
    r.exit == 0 && r.whole()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// A word that leaves the work tree by a drive, a backslash or Git Bash's own root asks; one inside
    /// does not.
    #[test]
    fn words_outside_on_windows() {
        let (cwd, top) = (
            PStr::ascii("C:/no-such/repo/app"),
            PStr::ascii("C:/no-such/repo"),
        );
        let at = Place {
            cwd: &cwd,
            top: Some(&top),
        };
        for w in [
            "C:/Windows/win.ini",
            r"C:\\Windows\\win.ini",
            "C:x",
            "/c/Homes/x",
            "/etc/passwd",
            "../../x",
            r"'..\..\x'",
            r"'\Windows\win.ini'",
            r"--file='C:\Windows\win.ini'",
        ] {
            assert!(read_outside(&s(&format!("cat {w}")), at), "cat {w}");
            assert!(write_outside(&s(&format!("cp a {w}")), at), "cp a {w}");
        }
        // (a file that is not there is no reason to ask before a read, as on unix)
        assert!(write_outside(&s("cp a D:/no-such"), at));
        for w in [
            "src/a.rs",
            r"'src\a.rs'",
            "../lib/a",
            "C:/no-such/repo/app/a",
        ] {
            assert!(!read_outside(&s(&format!("cat {w}")), at), "cat {w}");
        }
    }
}
