//! The paths among a call's arguments, on each side of Git Bash's border (tests/launcher/SPEC.md, CMD-3): a
//! Perl helper there takes only a path that starts with `/` for a whole one, so it gets `/c/x`, and a native
//! one takes `C:/x`. Operands that the command line names as paths are turned, and nothing else: never a text,
//! an unknown flag's value or a word of a subcommand that takes no path. The Windows entry and the helper's
//! hand-over turn them for Perl with `to_git_bash`, the helper reads its own with `to_windows`. Text only.

use super::form::{OsKind, output_form};

/// The flags whose value is a path, in every subcommand that has them (tests/contract/cli.json).
pub const PATH_FLAGS: [&str; 28] = [
    "arg",
    "claude",
    "clone",
    "cmd-file",
    "copy",
    "cwd",
    "dir",
    "disposable-root",
    "dispose",
    "file",
    "from",
    "handoff",
    "input",
    "job-dir",
    "keep",
    "launch",
    "log-dir",
    "out",
    "plan",
    "protect",
    "queue-cmd",
    "resumed-from",
    "root",
    "stage",
    "to",
    "transcript",
    "types",
    "zip",
];

/// Those that take every word up to the next flag (`evidence --keep A B`).
const MANY: [&str; 3] = ["clone", "dispose", "keep"];

/// The flags that take no value, but for the subcommands in `LONE_BUT`.
const LONE: [&str; 29] = [
    "all",
    "apply",
    "ascii",
    "bar",
    "bg",
    "brief",
    "bucket",
    "bump",
    "compact",
    "delivered",
    "dry-run",
    "export",
    "facts",
    "final",
    "full",
    "idle",
    "if-free",
    "json",
    "left",
    "measured",
    "note-usage",
    "orphans",
    "short",
    "skip-cli",
    "stdin",
    "text",
    "topic-explicit",
    "with-handoffs",
    "with-summaries",
];
const LONE_BUT: [(&str, &str); 4] = [
    ("auto", "json"),
    ("log", "json"),
    ("receipt", "bg"),
    ("restart", "short"),
];

/// The subcommands whose bare words are paths.
const BARE: [&str; 7] = [
    "handoff",
    "inventory",
    "measure",
    "queue",
    "restore-evidence",
    "stash",
    "verify",
];

/// Each argument that the other side spells otherwise, in its place; None: it stays.
pub fn to_git_bash(args: &[Vec<u8>]) -> Vec<Option<Vec<u8>>> {
    turned(args, posix)
}

/// The same for what Git Bash's side says to a native helper.
pub fn to_windows(args: &[Vec<u8>]) -> Vec<Option<Vec<u8>>> {
    turned(args, windows)
}

/// `C:\x`, `C:/x` and `\\?\C:\x` as `/c/x`; a share's path with its `/`.
fn posix(p: &[u8]) -> Option<Vec<u8>> {
    let w = output_form(p, OsKind::Windows);
    if w.len() > 2 && w[0].is_ascii_alphabetic() && w[1] == b':' && w[2] == b'/' {
        return Some([b"/", w[..1].to_ascii_lowercase().as_slice(), &w[2..]].concat());
    }
    (w.starts_with(b"//") && w != p).then_some(w)
}

/// `/c/x` as `C:/x`. A folder of Git Bash's own (`/tmp/x`) has no name here and stays.
pub fn windows(p: &[u8]) -> Option<Vec<u8>> {
    let drive = p.len() > 1 && p[0] == b'/' && p[1].is_ascii_alphabetic();
    if !drive || !matches!(p.get(2), None | Some(b'/')) {
        return None;
    }
    let rest = if p.len() > 2 { &p[2..] } else { b"/" };
    Some([p[1..2].to_ascii_uppercase().as_slice(), b":", rest].concat())
}

fn turned(args: &[Vec<u8>], turn: fn(&[u8]) -> Option<Vec<u8>>) -> Vec<Option<Vec<u8>>> {
    let is = |l: &[&str], w: &[u8]| l.iter().any(|x| x.as_bytes() == w);
    let sub = args.first().map_or(&b""[..], Vec::as_slice);
    let bare = is(&BARE, sub);
    let lone = |f: &[u8]| {
        is(&LONE, f)
            && !LONE_BUT
                .iter()
                .any(|(s, x)| s.as_bytes() == sub && x.as_bytes() == f)
    };
    let mut out = Vec::with_capacity(args.len());
    // the flag whose value comes next, and one that takes the words after it as well
    let (mut next, mut many): (Option<&[u8]>, bool) = (None, false);
    let mut words = false;
    for (i, a) in args.iter().enumerate() {
        out.push(if i == 0 {
            None
        } else if let Some(f) = next.take() {
            many = is(&MANY, f);
            if is(&PATH_FLAGS, f) { turn(a) } else { None }
        } else if !words && a == b"--" {
            (words, many) = (true, false);
            None
        } else if let Some(f) = a.strip_prefix(b"--").filter(|_| !words) {
            many = false;
            match f.iter().position(|&c| c == b'=') {
                Some(at) => {
                    many = is(&MANY, &f[..at]);
                    let v = turn(&f[at + 1..]).filter(|_| is(&PATH_FLAGS, &f[..at]));
                    v.map(|v| [b"--", &f[..=at], &v].concat())
                }
                None => {
                    next = Some(f).filter(|f| !lone(f));
                    None
                }
            }
        } else if many || bare {
            turn(a)
        } else {
            None
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(f: fn(&[Vec<u8>]) -> Vec<Option<Vec<u8>>>, l: &[&str]) -> String {
        let l: Vec<Vec<u8>> = l.iter().map(|x| x.as_bytes().to_vec()).collect();
        let out = f(&l).into_iter().zip(&l);
        let out: Vec<String> = out
            .map(|(new, was)| String::from_utf8(new.unwrap_or_else(|| was.clone())).unwrap())
            .collect();
        out.join("|")
    }

    #[test]
    fn operands_as_each_side_spells_them() {
        for (given, perl) in [
            (
                &["auto", "sent", "--dir", "C:/w x/.watch", "--json", "{}"][..],
                "auto|sent|--dir|/c/w x/.watch|--json|{}",
            ),
            (&["auto", "sent", "--dir=C:/w"], "auto|sent|--dir=/c/w"),
            (
                &["risk", "--cmd-file", "D:/t/a b.txt", "--cwd", "C:/"],
                "risk|--cmd-file|/d/t/a b.txt|--cwd|/c/",
            ),
            (&["measure", "C:/h.md"], "measure|/c/h.md"),
            (
                &["measure", "--all", "C:/h.md", "--copy=C:/c"],
                "measure|--all|/c/h.md|--copy=/c/c",
            ),
            (
                &["measure", "--nonce", "C:/h.md", "C:/i.md"],
                "measure|--nonce|C:/h.md|/c/i.md",
            ),
            (&["locate", "--arg=C:/h.md"], "locate|--arg=/c/h.md"),
            (
                &[
                    "restart",
                    "gate",
                    "--launch",
                    "C:/l",
                    "--job-dir",
                    "C:/j",
                    "--short",
                    "C:/s",
                ],
                "restart|gate|--launch|/c/l|--job-dir|/c/j|--short|C:/s",
            ),
            (
                &[
                    "evidence", "--keep", "C:/a", "C:/b", "r", "--stage", "C:/s", "C:/no",
                ],
                "evidence|--keep|/c/a|/c/b|r|--stage|/c/s|C:/no",
            ),
            (
                &["evidence", "--keep=C:/a", "C:/b"],
                "evidence|--keep=/c/a|/c/b",
            ),
            (
                &["restore-evidence", "C:/h.md", "--to", "C:/d"],
                "restore-evidence|/c/h.md|--to|/c/d",
            ),
            (
                &["handoff", "read", "--part", "1", "C:/h.md"],
                "handoff|read|--part|1|/c/h.md",
            ),
            (&["stash", "--", "C:/x"], "stash|--|/c/x"),
        ] {
            assert_eq!(all(to_git_bash, given), perl, "{given:?}");
            assert_eq!(
                all(to_git_bash, &perl.split('|').collect::<Vec<_>>()),
                perl,
                "turned twice"
            );
            assert_eq!(
                all(to_windows, &perl.split('|').collect::<Vec<_>>()),
                given.join("|"),
                "back"
            );
        }
        for (given, perl) in [
            (
                &["pin", "--resumed-from", r"c:\t\a b"][..],
                "pin|--resumed-from|/c/t/a b",
            ),
            (&["stash", r"\\?\C:\x"], "stash|/c/x"),
            (&["stash", r"\\srv\s\x"], "stash|//srv/s/x"),
        ] {
            assert_eq!(all(to_git_bash, given), perl, "{given:?}");
        }
        assert_eq!(all(to_windows, &["stash", "/c"]), "stash|C:/");
        assert_eq!(all(to_windows, &["stash", "/C/x"]), "stash|C:/x");
    }

    #[test]
    fn what_is_no_path_operand_stays() {
        for l in [
            &["begin", "--topic", "C:/x"][..],
            &["begin", "--topic=C:/x"],
            &["queue-add", "--question", "C:/x or D:/y?"],
            // a value may look like a flag, and the word behind it is then no value
            &["begin", "--topic", "--cwd", "C:/x"],
            &["log", "--json", "C:/x", "C:/y"],
            &["auto", "sent", "--json", "C:/x"],
            &["receipt", "--bg", "C:/x"],
            &["risk", "--cmd-file", "C:x", "--cwd", "rel/x"],
            &["ident", "C:/x"],
            &["settings", "set", "C:/x"],
            &["auto", "--unknown", "C:/x", "C:/y"],
            &["C:/x"],
            &["stash", "--dir"],
            &[],
        ] {
            assert_eq!(all(to_git_bash, l), l.join("|"));
        }
        for l in [
            &["stash", "/tmp/x"][..],
            &["stash", "/"],
            &["stash", "//srv/s/x"],
            &["stash", "C:/x"],
            &["stash", "/cc/x"],
            &["begin", "--topic", "/c/x"],
        ] {
            assert_eq!(all(to_windows, l), l.join("|"));
        }
    }

    /// tests/contract/cli.json's flags: each that takes no value is known as one, and every path flag is there.
    #[test]
    fn the_flags_of_the_contract() {
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/contract/cli.json");
        let text = std::fs::read_to_string(p).unwrap();
        let mut seen: Vec<(String, String, bool)> = Vec::new();
        let (mut sub, mut name) = (String::new(), String::new());
        for l in text.lines() {
            let t = l.trim();
            let of = |k: &str| {
                let v = t.split_once(k)?.1.strip_prefix('"')?;
                v.split_once('"').map(|(v, _)| v.to_string())
            };
            let indent = l.len() - l.trim_start().len();
            if indent == 4 && t.starts_with('"') && t.ends_with('{') {
                sub = t.trim_start_matches('"').split('"').next().unwrap().into();
            }
            if let Some(n) = of("\"name\": ") {
                name = n;
            }
            if let Some(takes) = of("\"takes\": ") {
                seen.push((sub.clone(), name.clone(), takes == "bool"));
            }
        }
        assert!(seen.len() > 280, "{}", seen.len());
        for (sub, f, is_lone) in &seen {
            let known =
                LONE.contains(&f.as_str()) && !LONE_BUT.contains(&(sub.as_str(), f.as_str()));
            assert_eq!(known, *is_lone, "{sub} --{f}");
        }
        for f in PATH_FLAGS {
            assert!(seen.iter().any(|(_, n, _)| *n == f), "{f}");
        }
    }
}
