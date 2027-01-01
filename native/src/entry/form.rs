//! W-PATH-1's output form, for the Windows entry and for the helper (plat/mod.rs). Its vectors run through plat/mod.rs (`w_path_1`).

/// Which OS's rules a pure function applies: `OsKind::HOST` for this build, the other one in a
/// test on any OS (W-PATH-1's output form, W-FS-5's names, W-LOCK-4's record rule), so the
/// Windows rules are checked on macOS and Linux too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OsKind {
    Unix,
    Windows,
}

impl OsKind {
    pub const HOST: OsKind = if cfg!(windows) {
        OsKind::Windows
    } else {
        OsKind::Unix
    };

    /// `"unix"` or `"windows"` (a `__test` line's `os`).
    pub fn parse(s: &str) -> Option<OsKind> {
        match s {
            "unix" => Some(OsKind::Unix),
            "windows" => Some(OsKind::Windows),
            _ => None,
        }
    }
}

/// W-PATH-1, the one output form of a path: under Windows rules a `\\?\` prefix
/// is dropped (`\\?\C:\x` is `C:/x`, `\\?\UNC\srv\share\x` is `//srv/share/x`), each
/// backslash becomes one slash (nothing is collapsed: `C:\a\\b` is `C:/a//b`) and a drive
/// letter is written upper-case. Under unix rules a path is never rewritten (a backslash is a
/// name character there). Pure: tests/vectors/w_path_1.jsonl runs both rule sets on any OS.
/// MSYS's `/c/x` stays as given: W-PATH-2 never reads it (settled;
/// tests/vectors/w_path_1.jsonl msys-drive, no longer pending).
pub fn output_form(p: &[u8], os: OsKind) -> Vec<u8> {
    if os == OsKind::Unix {
        return p.to_vec();
    }
    let mut out = Vec::with_capacity(p.len());
    let rest = if let Some(r) = p.strip_prefix(br"\\?\UNC\") {
        out.extend_from_slice(b"//");
        r
    } else {
        match p.strip_prefix(br"\\?\") {
            Some(r) if r.len() >= 2 && r[0].is_ascii_alphabetic() && r[1] == b':' => r,
            _ => p,
        }
    };
    out.extend(rest.iter().map(|&c| if c == b'\\' { b'/' } else { c }));
    if out.len() >= 2 && out[0].is_ascii_alphabetic() && out[1] == b':' {
        out[0].make_ascii_uppercase();
    }
    out
}
