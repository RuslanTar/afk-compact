//! Which helper a call gets (SPEC.md sections 2 to 4): the routing list, the target, the manifest.

/// The reasons a call routed to the native helper runs in Perl (SEL-5).
pub type Why = &'static str;
pub const PLATFORM: Why = "platform";
pub const DARWIN_OLD: Why = "darwin-old";
pub const NOT_ROUTED: Why = "windows-not-routed";
pub const NO_BINARY: Why = "no-binary";
pub const NOT_EXECUTABLE: Why = "not-executable";
pub const NO_RUNTIME: Why = "no-runtime";
pub const EXEC_FAILED: Why = "exec-failed";

/// The two Windows targets, in the order both entries check them (TGT-1).
pub const WINDOWS: [&str; 2] = ["windows-amd64", "windows-arm64"];

/// SEL-3: whether `list` sends this call to the native helper. An entry is `sub`, or `sub+--flag`:
/// only with that flag, as a whole argument, after the subcommand.
pub fn routed<'a>(list: impl IntoIterator<Item = &'a str>, args: &[String]) -> bool {
    let sub = args.first().map_or("", String::as_str);
    list.into_iter().any(|r| {
        r == sub
            || r.split_once('+')
                .is_some_and(|(s, flag)| s == sub && args.iter().skip(1).any(|a| a == flag))
    })
}

/// TGT-1's table for a `uname -srm` text and the two PROCESSOR_ variables: the test seam's (TGT-2).
pub fn uname_target(uname: &str, w6432: &str, arch: &str) -> Result<&'static str, Why> {
    let f: Vec<&str> = uname
        .split([' ', '\t', '\n'])
        .filter(|x| !x.is_empty())
        .collect();
    let os = f.first().copied().unwrap_or("");
    let machine = if f.len() < 3 { "" } else { f[f.len() - 1] };
    if os == "Darwin" {
        let major = f.get(1).and_then(|r| r.split('.').next()).unwrap_or("");
        if major.is_empty() || !major.bytes().all(|c| c.is_ascii_digit()) {
            return Err(PLATFORM);
        }
        if major.parse::<u64>().unwrap_or(u64::MAX) < 22 {
            return Err(DARWIN_OLD);
        }
        return match machine {
            "arm64" | "aarch64" => Ok("darwin-arm64"),
            "x86_64" => Ok("darwin-amd64"),
            _ => Err(PLATFORM),
        };
    }
    if os == "Linux" {
        return match machine {
            "x86_64" | "amd64" => Ok("linux-amd64"),
            "aarch64" | "arm64" => Ok("linux-arm64"),
            _ => Err(PLATFORM),
        };
    }
    let shells = ["MINGW64_NT-", "MINGW32_NT-", "MSYS_NT-", "CYGWIN_NT-"];
    if shells.iter().any(|s| os.starts_with(s)) {
        return match if w6432.is_empty() { arch } else { w6432 } {
            "AMD64" | "amd64" => Ok(WINDOWS[0]),
            "ARM64" | "arm64" => Ok(WINDOWS[1]),
            _ => Err(PLATFORM),
        };
    }
    Err(PLATFORM)
}

/// A manifest line that names a helper (MAN-2, MAN-3), its file as `file_field` reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Exe {
        file: String,
    },
    Interp {
        command: String,
        min: String,
        file: String,
    },
}

/// MAN-1, MAN-4, MAN-5: the helper of the first line for `target` or `*`, read as sh's `read` reads it:
/// a line ends with LF (a last one without it is not read, a CR is a character of its field), and
/// fields part at runs of blanks and tabs.
pub fn line_for(manifest: &[u8], target: &str) -> Result<Line, Why> {
    let whole = manifest.iter().rposition(|&c| c == b'\n').unwrap_or(0);
    for line in manifest[..whole].split(|&c| c == b'\n') {
        let f: Vec<String> = line
            .split(|c| matches!(c, b' ' | b'\t'))
            .filter(|x| !x.is_empty())
            .map(|x| String::from_utf8_lossy(x).into_owned())
            .collect();
        let Some(t) = f.first().filter(|t| !t.starts_with('#')) else {
            continue;
        };
        if t != target && t != "*" {
            continue;
        }
        let at = |i: usize| f.get(i).cloned().unwrap_or_default();
        return match at(1).as_str() {
            "exe" => Ok(Line::Exe {
                file: file_field(&at(2)).ok_or(NO_BINARY)?,
            }),
            "interp" => Ok(Line::Interp {
                command: at(2),
                min: at(3),
                file: file_field(&at(4)).ok_or(NO_BINARY)?,
            }),
            _ => Err(NO_BINARY),
        };
    }
    Err(NO_BINARY)
}

/// A file field relative to the manifest's folder, with `/` alone; None for one that leaves it (MAN-4).
fn file_field(f: &str) -> Option<String> {
    let f = f.replace('\\', "/");
    let drive = f.as_bytes().get(1) == Some(&b':') && f.as_bytes()[0].is_ascii_alphabetic();
    (!f.is_empty() && !f.starts_with('/') && !drive && f.split('/').all(|p| p != "..")).then_some(f)
}

/// MAN-2: Windows starts a program by its name's end.
pub fn named_exe(file: &str) -> bool {
    file.len() > 4 && file.is_char_boundary(file.len() - 4) && {
        file[file.len() - 4..].eq_ignore_ascii_case(".exe")
    }
}

/// MAN-3: the first dotted number in `have` is at least `want`, part by part.
pub fn version_ge(have: &str, want: &str) -> bool {
    let from = have
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(have.len());
    let have = &have[from..];
    let end = have
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(have.len());
    let mut have = have[..end].split('.');
    for w in want.split('.') {
        let h = have.next().filter(|h| !h.is_empty()).unwrap_or("0");
        let (Ok(h), Ok(w)) = (h.parse::<u64>(), w.parse::<u64>()) else {
            return false;
        };
        if h != w {
            return h > w;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(l: &[&str]) -> Vec<String> {
        l.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn a_list_routes_whole_words_only() {
        let list = || "ident measure+--compact".split(' ');
        assert!(routed(list(), &args(&["ident"])));
        assert!(routed(list(), &args(&["measure", "x", "--compact"])));
        for no in [
            &["IDENT"][..],
            &["measure"],
            &["measure", "--compactx"],
            &["measure", "--compact=1"],
            &["measure", "x --compact y"],
            &["MEASURE", "--compact"],
            &["--compact"],
            &[],
        ] {
            assert!(!routed(list(), &args(no)), "{no:?}");
        }
        assert!(!routed("".split_whitespace(), &args(&[""])));
    }

    #[test]
    fn the_target_table() {
        // tests/launcher/targets.tsv, the one table of both entries
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/launcher/targets.tsv");
        let text = std::fs::read_to_string(p).unwrap();
        let mut n = 0;
        for l in text
            .lines()
            .filter(|l| !l.starts_with(['#']) && !l.starts_with("uname\t"))
        {
            let f: Vec<&str> = l
                .split('\t')
                .map(|x| if x == "-" { "" } else { x })
                .collect();
            let got = uname_target(f[0], f[1], f[2]).unwrap_or_else(|w| w);
            assert_eq!(got, f[3], "{l}");
            n += 1;
        }
        assert!(n > 30, "{n}");
    }

    #[test]
    fn manifest_lines() {
        let exe = |f: &str| Ok(Line::Exe { file: f.into() });
        let of = |t: &str| line_for(t.as_bytes(), "windows-amd64");
        assert_eq!(of("# x\n\n \t * \texe  a.exe extra\n"), exe("a.exe"));
        assert_eq!(
            of("windows-arm64 exe b.exe\nwindows-amd64 exe a.exe\n* exe c.exe\n"),
            exe("a.exe")
        );
        assert_eq!(of("* exe sub\\a.exe\n"), exe("sub/a.exe"));
        // a CR belongs to the field, and a last line with no LF is not read
        assert_eq!(of("* exe a.exe\r\n"), exe("a.exe\r"));
        for no in [
            "* exe a.exe",
            "",
            "* exe\n",
            "* run a.exe\n",
            "*\n",
            "* exe /a.exe\n",
            "* exe \\a.exe\n",
            "* exe C:a.exe\n",
            "* exe C:/a.exe\n",
            "* exe ..\\a.exe\n",
            "* exe a/../b.exe\n",
            "* exe a/..\n",
        ] {
            assert_eq!(of(no), Err(NO_BINARY), "{no:?}");
        }
        let node = Line::Interp {
            command: "node".into(),
            min: "20.0".into(),
            file: "b.js".into(),
        };
        assert_eq!(of("* interp node 20.0 b.js x\n"), Ok(node));
        assert!(
            named_exe("x.EXE") && !named_exe("x") && !named_exe(".exe") && !named_exe("x.exe\r")
        );
    }

    #[test]
    fn versions_compare_by_number() {
        for (have, want) in [
            ("v20.11.1", "20.0.0"),
            ("v20.11.1", "20.11.1"),
            ("v20.11.1-nightly2026", "20.11"),
            ("v20.11.1", "9.10"),
            ("v20", "20.0"),
            ("go 3", "0"),
        ] {
            assert!(version_ge(have, want), "{have} {want}");
        }
        for (have, want) in [
            ("v18.19.0", "20.0.0"),
            ("v20.11.1", "20.12.0"),
            ("v20", "20.1"),
            ("", "1"),
            ("v20.11.1", "x"),
        ] {
            assert!(!version_ge(have, want), "{have} {want}");
        }
    }
}
