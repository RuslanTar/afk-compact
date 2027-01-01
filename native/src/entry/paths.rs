//! The path forms the entry reads and writes (W-PATH-1, W-PATH-2, W-PATH-4). Text only.

use super::form::{OsKind, output_form};
use super::words::Env;

/// W-PATH-1's form of any path text.
pub fn one_form(p: &str) -> String {
    String::from_utf8_lossy(&output_form(p.as_bytes(), OsKind::Windows)).into_owned()
}

/// A whole path as W-PATH-2 reads one: with a drive (`C:\x`, `C:/x`) or of a share. None for any other,
/// Git Bash's `/c/x` among them.
pub fn whole(p: &str) -> Option<String> {
    let p = one_form(p);
    let b = p.as_bytes();
    let drive = b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'/';
    (drive || b.len() > 2 && p.starts_with("//") && b[2] != b'/').then_some(p)
}

/// A file's name for the system: one past the 260 characters of old takes the `\\?\` form (W-PATH-6), which
/// the system reads as it stands, so no `.` part and no empty one is left in it.
pub fn for_system(file: &str) -> String {
    let p = file.replace('/', "\\");
    if file.encode_utf16().count() < 248 {
        return p;
    }
    let (head, rest) = match p.strip_prefix(r"\\") {
        Some(share) => (r"\\?\UNC\", share),
        None => (r"\\?\", p.as_str()),
    };
    let parts: Vec<&str> = rest
        .split('\\')
        .filter(|x| !x.is_empty() && *x != ".")
        .collect();
    format!("{head}{}", parts.join("\\"))
}

/// The home folder: HOME when it names one, else USERPROFILE.
pub fn home(env: &Env) -> Option<String> {
    ["HOME", "USERPROFILE"]
        .iter()
        .find_map(|n| env.get(n).and_then(whole))
        .map(|h| h.trim_end_matches('/').to_string())
}

/// $XDG_STATE_HOME as every helper takes it, one that starts with `/` (the native helper's
/// util::state_home): on Windows `/c/x` and a share's `//server/share` name a folder that can be told.
pub fn xdg(env: &Env) -> Option<String> {
    let v = env.get("XDG_STATE_HOME")?;
    if v.starts_with("//") {
        return whole(v).map(|s| s.trim_end_matches('/').to_string());
    }
    let b = v.as_bytes();
    let drive = b.len() > 1 && b[0] == b'/' && b[1].is_ascii_alphabetic();
    if !drive || !matches!(b.get(2), None | Some(b'/')) {
        return None;
    }
    let rest = v[2..].trim_end_matches('/');
    Some(format!("{}:{rest}", v[1..2].to_ascii_uppercase()))
}

/// PERL-2: the Git folder that a folder of PATH belongs to when it holds Git's `git.exe` or `sh.exe`.
pub fn git_of_folder(dir: &str) -> Option<String> {
    let p = whole(dir)?;
    let p = p.trim_end_matches('/');
    let low = p.to_ascii_lowercase();
    // (the longest first: `/usr/bin` ends in `/bin` too)
    let ends = [
        "/clangarm64/bin",
        "/mingw64/bin",
        "/mingw32/bin",
        "/ucrt64/bin",
        "/usr/bin",
        "/bin",
        "/cmd",
    ];
    let n = ends.iter().find(|e| low.ends_with(*e))?.len();
    Some(p[..p.len() - n].to_string()).filter(|g| g.len() > 2)
}

/// PERL-2: the Git folder of a CLAUDE_CODE_GIT_BASH_PATH value, `<git>/bin/bash.exe` or
/// `<git>/usr/bin/bash.exe`.
pub fn git_of_bash(bash: &str) -> Option<String> {
    let p = whole(bash)?;
    let low = p.to_ascii_lowercase();
    ["/usr/bin/bash.exe", "/bin/bash.exe"]
        .iter()
        .find(|end| low.ends_with(*end))
        .map(|end| p[..p.len() - end.len()].to_string())
}

/// SEL-7: where the marker of a native file lies below `<state>/native`: its whole path with the
/// folders mirrored, a drive as Git Bash writes it (`C:/x` is `c/x`), so the sh shim finds the same one.
pub fn mirrored(file: &str) -> Option<String> {
    let p = whole(file)?;
    let bad = |c: &str| {
        c == ".."
            || c.contains(['\n', ':'])
            || c.eq_ignore_ascii_case(".git")
            || c.eq_ignore_ascii_case(".planning")
    };
    let rest = match p.as_bytes()[1] {
        b':' => format!("{}{}", p[..1].to_ascii_lowercase(), &p[2..]),
        _ => p[2..].to_string(),
    };
    (!rest.split('/').any(bad)).then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(l: &[(&str, &str)]) -> Env {
        Env::of(l.iter().map(|(k, v)| (k.to_string(), v.to_string())))
    }

    #[test]
    fn whole_paths() {
        for (p, want) in [
            (r"c:\x y", "C:/x y"),
            ("C:/", "C:/"),
            (r"\\srv\s\x", "//srv/s/x"),
            (r"\\?\C:\x", "C:/x"),
            (r"\\?\UNC\srv\s", "//srv/s"),
        ] {
            assert_eq!(whole(p).as_deref(), Some(want), "{p}");
        }
        for p in [
            "", "/c/x", r"\x", "/x", "C:x", "C:", "x/y", "~/x", "//", "///x",
        ] {
            assert_eq!(whole(p), None, "{p}");
        }
    }

    #[test]
    fn home_and_state() {
        let h = |l: &[(&str, &str)]| home(&env(l));
        let up = ("USERPROFILE", r"C:\Users\u");
        assert_eq!(h(&[("HOME", r"d:\h\"), up]).as_deref(), Some("D:/h"));
        for none in ["", "/c/Users/u", "x"] {
            assert_eq!(h(&[("HOME", none), up]).as_deref(), Some("C:/Users/u"));
        }
        assert_eq!(h(&[]), None);
        let x = |v: &str| xdg(&env(&[("XDG_STATE_HOME", v)]));
        assert_eq!(x("/c/state/").as_deref(), Some("C:/state"));
        assert_eq!(x("//srv/s/state/").as_deref(), Some("//srv/s/state"));
        for none in [
            "",
            "C:/state",
            r"C:\state",
            "/tmp/x",
            "/",
            "state",
            r"\\srv\s",
            "//",
        ] {
            assert_eq!(x(none), None, "{none}");
        }
    }

    #[test]
    fn names_for_the_system() {
        assert_eq!(for_system("C:/a/./b.exe"), r"C:\a\.\b.exe");
        let long = "x".repeat(250);
        let of = |p: &str| for_system(&format!("{p}/{long}.exe"));
        assert_eq!(of("C:/a/./b//c"), format!(r"\\?\C:\a\b\c\{long}.exe"));
        assert_eq!(of("//srv/s/./b"), format!(r"\\?\UNC\srv\s\b\{long}.exe"));
    }

    #[test]
    fn git_folders() {
        for p in [
            r"C:\Program Files\Git\bin\bash.exe",
            "c:/Program Files/Git/usr/bin/Bash.EXE",
        ] {
            assert_eq!(git_of_bash(p).as_deref(), Some("C:/Program Files/Git"));
        }
        for p in ["", "bash.exe", "C:/Git/bash.exe", "/c/Git/bin/bash.exe"] {
            assert_eq!(git_of_bash(p), None, "{p}");
        }
        for d in ["cmd", r"bin\", "usr/bin", "mingw64/bin", r"ClangARM64\bin"] {
            let got = git_of_folder(&format!(r"d:\My Git\{d}"));
            assert_eq!(got.as_deref(), Some("D:/My Git"), "{d}");
        }
        for d in [
            "",
            "cmd",
            "/c/Git/cmd",
            r"C:\Git",
            r"C:\cmd",
            r"C:\scoop\shims",
        ] {
            assert_eq!(git_of_folder(d), None, "{d}");
        }
    }

    #[test]
    fn markers_mirror_the_file() {
        let m = |p: &str| mirrored(p);
        assert_eq!(m(r"C:\P q\n\s.exe").as_deref(), Some("c/P q/n/s.exe"));
        assert_eq!(m("//srv/s/n.exe").as_deref(), Some("srv/s/n.exe"));
        for p in [
            "C:/a/.git/x",
            "C:/a/.Planning/x",
            "C:/a/../x",
            "C:/a\n/x",
            "C:/a:b",
        ] {
            assert_eq!(m(p), None, "{p}");
        }
    }
}
