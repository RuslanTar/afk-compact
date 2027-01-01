//! prune_paths: `prune`'s paths on Windows. A store there holds paths of three forms: this helper's own
//! `C:/x`, Claude Code's `C:\x`, and `/c/x`, which the Perl helper under Git Bash wrote. [`told`] brings
//! them to one form, and says None for a path whose place nobody can tell; `prune` then refuses and deletes
//! nothing. Pure, so that unix tests run the Windows rules. On unix no path changes.

use super::sutil::glue;
use crate::corelib::util;
use crate::jsonc::PStr;
use crate::plat::{self, OsKind};

/// The character that stands for a name's part that is not Unicode: such a name has no form here.
const LOST: &[u8] = "\u{fffd}".as_bytes();

/// A path in the one form prune compares, `~` read before. Windows: `X:/a/b` or `//server/share/a`, from
/// `\` or `/`, `\\?\`, Git Bash's `/x/` and a `/` before the drive, a part's final dots and spaces off, as
/// Windows reads it; `.` and `..` stay. None: no drive and no share (`/tmp/x`, `x`, `C:x`), a device, or a part
/// that no Windows name holds.
pub fn told(p: &[u8], os: OsKind) -> Option<Vec<u8>> {
    if os == OsKind::Unix {
        return p.starts_with(b"/").then(|| p.to_vec());
    }
    let p = plat::output_form(p, os);
    if p.windows(LOST.len()).any(|w| w == LOST) || std::str::from_utf8(&p).is_err() {
        return None;
    }
    let drive = |p: &[u8]| p.len() >= 2 && p[0].is_ascii_alphabetic() && p[1] == b':';
    let bare = &p[p.iter().take_while(|&&c| c == b'/').count()..];
    let (mut out, rest) = if drive(bare) {
        let rest = &bare[2..];
        if !rest.is_empty() && rest[0] != b'/' || rest.is_empty() && bare.len() < p.len() {
            return None;
        }
        (vec![bare[0], b':'], rest)
    } else if p.starts_with(b"//") && !p.starts_with(b"///") {
        let mut l = bare.splitn(3, |&c| c == b'/');
        let (server, share) = (l.next()?, l.next()?);
        if !name_ok(server) || !name_ok(share) || matches!(server, b"." | b"..") {
            return None;
        }
        (
            [b"//", server, b"/", share].concat(),
            l.next().unwrap_or(b""),
        )
    } else if p.len() >= 2
        && p[0] == b'/'
        && p[1].is_ascii_alphabetic()
        && matches!(p.get(2), None | Some(b'/'))
    {
        (vec![p[1], b':'], &p[2..])
    } else {
        return None;
    };
    out[0].make_ascii_uppercase();
    let root = out.len();
    for part in rest.split(|&c| c == b'/').filter(|x| !x.is_empty()) {
        let part = match part {
            b"." | b".." => part,
            _ if name_ok(part) => trimmed(part),
            _ => return None,
        };
        out.push(b'/');
        out.extend_from_slice(part);
    }
    if out.len() == root && out.ends_with(b":") {
        out.push(b'/');
    }
    Some(out)
}

/// Windows reads a name without the dots and spaces at its end.
fn trimmed(part: &[u8]) -> &[u8] {
    let own = |c: &u8| !matches!(c, b'.' | b' ');
    &part[..part.iter().rposition(own).map_or(0, |i| i + 1)]
}

fn name_ok(part: &[u8]) -> bool {
    !trimmed(part).is_empty() && !part.iter().any(|c| *c < 0x20 || b"<>:\"|?*\\".contains(c))
}

/// Whether a file of this name is the one Windows opens by it (`x.` opens `x`).
pub fn own_name(name: &[u8], os: OsKind) -> bool {
    os == OsKind::Unix || name_ok(name) && trimmed(name).len() == name.len()
}

/// A part for a comparison: Windows ignores letter case. By Unicode's rules, which make more names the same
/// than Windows does: more is kept, never less.
pub fn folded(p: &[u8], os: OsKind) -> Vec<u8> {
    if os == OsKind::Unix {
        return p.to_vec();
    }
    let t = String::from_utf8_lossy(p);
    t.to_uppercase().to_lowercase().into_bytes()
}

/// A path as the key of a set ([`super::prune`]): one key for every spelling of a file's path.
pub fn key_of(p: &PStr, os: OsKind) -> Vec<u8> {
    match os {
        OsKind::Unix => p.key_form().into_owned(),
        OsKind::Windows => folded(
            &told(&p.b, os).unwrap_or_else(|| plat::output_form(&p.b, os)),
            os,
        ),
    }
}

/// [`told`] of a text; as it is where it cannot be told.
pub fn plain(p: &PStr, os: OsKind) -> PStr {
    let b = told(&p.b, os).filter(|_| os == OsKind::Windows);
    b.map_or_else(|| p.clone(), |b| PStr { b, utf8: p.utf8 })
}

/// How a text on Windows may begin a path, beside the heads of every system: the spellings of the home folder
/// and the store's roots, whose own names may hold a space, and each drive.
pub struct Heads {
    os: OsKind,
    /// `C:/Homes/An Na/` and `/c/Homes/An Na/`, the longest first.
    known: Vec<Vec<u8>>,
}

impl Heads {
    pub fn new(os: OsKind, folders: &[Option<&PStr>]) -> Heads {
        let told = folders.iter().flatten().filter_map(|h| told(&h.b, os));
        let told = told.filter(|_| os == OsKind::Windows);
        let mut known: Vec<Vec<u8>> = told
            .flat_map(|h| {
                let h = [h.strip_suffix(b"/").unwrap_or(&h), b"/"].concat();
                let msys = (h[1] == b':').then(|| [b"/", &h[..1], &h[2..]].concat());
                [Some(h), msys].into_iter().flatten()
            })
            .collect();
        known.sort_by_key(|k| std::cmp::Reverse(k.len()));
        Heads { os, known }
    }

    /// The heads are Windows's too: a path's first byte may be any letter.
    pub fn more(&self) -> bool {
        self.os == OsKind::Windows
    }

    /// Where a path's head that only Windows knows ends in `b`, which starts with it.
    pub fn end(&self, b: &[u8]) -> Option<usize> {
        if !self.more() {
            return None;
        }
        let same = |h: &[u8]| {
            let at = b.get(..h.len())?;
            let eq = |(x, y): (&u8, &u8)| match x {
                b'\\' => *y == b'/',
                _ => x.eq_ignore_ascii_case(y),
            };
            at.iter().zip(h).all(eq).then_some(h.len())
        };
        // `file:///C:/x`
        let slashes = b.iter().take_while(|&&c| c == b'/').count();
        let on = &b[slashes..];
        if slashes > 0 && on.len() > 1 && on[0].is_ascii_alphabetic() && on[1] == b':' {
            return self.end(on).map(|n| n + slashes);
        }
        let own = self.known.iter().find_map(|h| same(h));
        let fixed: [&[u8]; 6] = [
            b"%USERPROFILE%/",
            b"$env:USERPROFILE/",
            b"$HOME/",
            b"${HOME}/",
            b"~/",
            b"evidence/",
        ];
        let drive = || {
            let d = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':';
            (d && matches!(b[2], b'/' | b'\\')).then_some(3)
        };
        let share = || b.starts_with(br"\\").then_some(2);
        own.or_else(|| fixed.iter().find_map(|h| same(h)))
            .or_else(drive)
            .or_else(share)
    }

    /// A path a text names, with `/`, and Windows's own spellings of the home folder as `~`.
    pub fn read(&self, p: &PStr) -> PStr {
        if !self.more() {
            return p.clone();
        }
        let b = plat::output_form(&p.b, self.os);
        let p = PStr { b, utf8: p.utf8 };
        for h in ["%USERPROFILE%", "$env:USERPROFILE"] {
            if p.b.len() > h.len() && p.b[..h.len()].eq_ignore_ascii_case(h.as_bytes()) {
                let rest = PStr {
                    b: p.b[h.len()..].to_vec(),
                    utf8: p.utf8,
                };
                return glue(&[&"~", &rest]);
            }
        }
        p
    }
}

/// `~` read, then [`told`].
pub fn told_home(p: &[u8], os: OsKind) -> Option<Vec<u8>> {
    match os {
        OsKind::Unix => util::root_form(p),
        // (`~\x` is the home folder's too)
        OsKind::Windows => told(
            &crate::plat::fs::expand_tilde(&plat::output_form(p, os)),
            os,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: OsKind = OsKind::Windows;

    #[test]
    fn one_form_for_every_spelling() {
        let t = |p: &str| told(p.as_bytes(), W).map(|b| String::from_utf8(b).unwrap());
        for p in [
            "C:/Keep/a",
            r"C:\Keep\a",
            "c:/Keep//a/",
            "/c/Keep/a",
            "/C/Keep/a",
            r"\\?\C:\Keep\a",
            "///C:/Keep/a",
            "C:/Keep. /a...",
        ] {
            assert_eq!(t(p).as_deref(), Some("C:/Keep/a"), "{p}");
        }
        for (p, want) in [
            ("C:", "C:/"),
            (r"c:\", "C:/"),
            ("/d", "D:/"),
            ("/d/", "D:/"),
            (r"\\srv\s\x", "//srv/s/x"),
            (r"\\?\UNC\srv\s", "//srv/s"),
            ("C:/a/../b/.", "C:/a/../b/."),
            ("C:/\u{fc}/a b", "C:/\u{fc}/a b"),
        ] {
            assert_eq!(t(p).as_deref(), Some(want), "{p}");
        }
        for p in [
            "",
            "/",
            "/tmp/x",
            "/cc/x",
            "x",
            "x/y",
            "C:x",
            "1:/x",
            "//srv",
            "//srv/",
            r"\\.\C:\x",
            r"\\?\Volume{1}\x",
            "C:/a:b",
            "C:/a*",
            "C:/a/...",
            "C:/\u{fffd}",
            "///srv/s/x",
            "~/x",
        ] {
            assert_eq!(t(p), None, "{p}");
        }
        assert_eq!(told(b"/c/x", OsKind::Unix).as_deref(), Some(&b"/c/x"[..]));
        assert_eq!(told(b"C:/x", OsKind::Unix), None);
    }

    #[test]
    fn a_key_ignores_letter_case_and_spelling() {
        let k = |p: &str| key_of(&PStr::chars(p), W);
        for p in ["c:\\HOMES\\J\u{dc}RGEN\\x", "/c/homes/j\u{fc}rgen/X"] {
            assert_eq!(k(p), k("C:/Homes/J\u{fc}rgen/x"), "{p}");
        }
        assert_ne!(k("C:/a/b"), k("D:/a/b"));
        assert_ne!(k("/tmp/a"), k("C:/tmp/a"));
        let u = |p: &str| key_of(&PStr::chars(p), OsKind::Unix);
        assert_ne!(u("/A"), u("/a"));
    }

    #[test]
    fn names_windows_opens_as_another() {
        for (n, want) in [
            ("a", true),
            (".a", true),
            ("a.b", true),
            ("a.", false),
            ("a ", false),
            ("a:b", false),
        ] {
            assert_eq!(own_name(n.as_bytes(), W), want, "{n}");
            assert!(own_name(n.as_bytes(), OsKind::Unix));
        }
    }

    #[test]
    fn heads_of_paths_in_a_text() {
        let root = PStr::ascii("D:/My Stuff/store");
        let h = Heads::new(
            W,
            &[Some(&PStr::ascii("C:/Homes/An Na")), Some(&root), None],
        );
        for (t, want) in [
            (r"c:\homes\an na\x", 15),
            ("/c/Homes/An Na/x", 15),
            (r"D:\x", 3),
            ("///C:/Homes/An Na/x", 18),
            (r"d:\my stuff\store\a", 18),
            ("/d/My Stuff/store/a", 18),
            (r"~\x", 2),
            (r"%UserProfile%\x", 14),
            ("$env:userprofile/x", 17),
            (r"evidence\x", 9),
            (r"\\srv\s\x", 2),
        ] {
            assert_eq!(h.end(t.as_bytes()), Some(want), "{t}");
        }
        for t in ["C:x", "a/b", "x", "", "C:"] {
            assert_eq!(h.end(t.as_bytes()), None, "{t}");
        }
        assert_eq!(h.read(&PStr::ascii(r"%USERPROFILE%\a\b")).b, b"~/a/b");
        let u = Heads::new(OsKind::Unix, &[Some(&PStr::ascii("/homes/me"))]);
        assert!(!u.more() && u.end(b"~\\x").is_none());
        assert_eq!(u.read(&PStr::ascii(r"a\b")).b, br"a\b");
    }
}
