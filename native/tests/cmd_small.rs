//! Slice A's small commands (src/corelib/cmd: ident) against the Perl helper: each case runs the
//! binary and plugin/helper/main.pl with the same arguments and environment over the same files,
//! made anew before each, and everything must be the same: the exit code, stdout, stderr and every
//! file left (its kind, mode and bytes).
//!
//! A case also names the start of its answer, so that two helpers that both refuse for another
//! reason do not pass. `@D` in an argument, a file or a variable is the case's folder.
#![cfg(unix)]

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const STORE: &str = env!("CARGO_BIN_EXE_store");
const SID: &str = "5e55a001-0c0f-4f1e-9a00-00000000a001";
const NOW: &str = "2026-10-21T14:05:12.345+03:00";
/// NOW in milliseconds.
const NOW_MS: i64 = 1_792_580_712_345;
/// The log folder of a call that gives `--root @D/w`.
const WATCH: &str = "w/.watch";

/// The repo folder above native/, read at run time, as in the other test files.
fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

/// A temp folder with a plugin copy (`p`) that is a test stage whose consent folder is
/// `$HOME/.claude`; removed at the end.
struct Stage {
    dir: PathBuf,
    brand: String,
}

impl Stage {
    fn new(tag: &str) -> Stage {
        Stage::named(tag, "p")
    }

    fn named(tag: &str, plugin: &str) -> Stage {
        let dir = std::env::temp_dir().join(format!("store-small-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        let p = dir.join(plugin);
        std::fs::create_dir(&p).unwrap();
        for part in [".claude-plugin", "assets", "helper", "scripts"] {
            let st = Command::new("cp")
                .arg("-R")
                .arg(repo().join("plugin").join(part))
                .arg(&p)
                .status();
            assert!(st.unwrap().success(), "cp {part}");
        }
        for mark in [".store-test-stage", ".test-consent-home"] {
            std::fs::write(p.join(mark), b"").unwrap();
        }
        let m = std::fs::read_to_string(p.join(".claude-plugin/plugin.json")).unwrap();
        let rest = &m[m.find("\"name\"").unwrap() + 6..];
        let brand = rest.split('"').nth(1).unwrap().to_string();
        Stage { dir, brand }
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// What a case finds in its folder.
#[derive(Clone, Debug)]
enum Made {
    File(Vec<u8>, Vec<u8>),
    Link(String, String),
    Mode(String, u32),
}

/// One call (module text).
#[derive(Clone, Debug, Default)]
struct Case {
    args: Vec<Vec<u8>>,
    made: Vec<Made>,
    env: Vec<(&'static str, Vec<u8>)>,
    /// The plugin's options in `$HOME/.claude/settings.json`: a name and its JSON value.
    options: Vec<(&'static str, String)>,
    /// `<exit> <the start of stdout, or of stderr when stdout is empty>`.
    want: String,
    /// The Perl helper warns about a damaged file on stderr, which the native one does not.
    warns: bool,
}

fn case<A: AsRef<[u8]>>(want: &str, args: &[A]) -> Case {
    Case {
        args: args.iter().map(|a| a.as_ref().to_vec()).collect(),
        want: want.into(),
        ..Case::default()
    }
}

impl Case {
    fn arg(mut self, a: impl AsRef<[u8]>) -> Case {
        self.args.push(a.as_ref().to_vec());
        self
    }

    fn file(mut self, path: impl AsRef<[u8]>, data: impl AsRef<[u8]>) -> Case {
        let (path, data) = (path.as_ref().to_vec(), data.as_ref().to_vec());
        self.made.push(Made::File(path, data));
        self
    }

    fn link(mut self, path: &str, to: &str) -> Case {
        self.made.push(Made::Link(path.into(), to.into()));
        self
    }

    fn mode(mut self, path: &str, mode: u32) -> Case {
        self.made.push(Made::Mode(path.into(), mode));
        self
    }

    fn env(mut self, name: &'static str, value: impl AsRef<[u8]>) -> Case {
        self.env.push((name, value.as_ref().to_vec()));
        self
    }

    fn option(mut self, name: &'static str, json: &str) -> Case {
        self.options.push((name, json.into()));
        self
    }

    fn warns(mut self) -> Case {
        self.warns = true;
        self
    }
}

/// `b` with every `@D` replaced by the case's folder.
fn filled(b: &[u8], dir: &Path) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i..].starts_with(b"@D") {
            out.extend_from_slice(dir.as_os_str().as_bytes());
            i += 2;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

fn under(dir: &Path, rel: &[u8]) -> PathBuf {
    dir.join(OsStr::from_bytes(rel))
}

/// The case's folder made anew: `home`, `cwd` (where the call runs) and its files.
fn lay(stage: &Stage, dir: &Path, c: &Case) {
    // a folder a case closed is opened for the removal
    let _ = Command::new("chmod")
        .args(["-R", "u+rwx"])
        .arg(dir)
        .output();
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir.join("home")).unwrap();
    std::fs::create_dir(dir.join("cwd")).unwrap();
    if !c.options.is_empty() {
        let kv: Vec<String> = c
            .options
            .iter()
            .map(|(k, v)| format!("\"{k}\":{v}"))
            .collect();
        let json = format!(
            "{{\"pluginConfigs\":{{\"{}@m\":{{\"options\":{{{}}}}}}}}}",
            stage.brand,
            kv.join(",")
        );
        std::fs::create_dir(dir.join("home/.claude")).unwrap();
        std::fs::write(
            dir.join("home/.claude/settings.json"),
            filled(json.as_bytes(), dir),
        )
        .unwrap();
    }
    for m in &c.made {
        match m {
            // a path that ends in `/` is a folder
            Made::File(p, _) if p.ends_with(b"/") => {
                std::fs::create_dir_all(under(dir, p)).unwrap();
            }
            Made::File(p, data) => {
                let p = under(dir, p);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(&p, filled(data, dir)).unwrap();
            }
            Made::Link(p, to) => {
                let p = dir.join(p);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                let to = filled(to.as_bytes(), dir);
                std::os::unix::fs::symlink(OsStr::from_bytes(&to), p).unwrap();
            }
            Made::Mode(p, mode) => {
                let mode = std::fs::Permissions::from_mode(*mode);
                std::fs::set_permissions(dir.join(p), mode).unwrap();
            }
        }
    }
}

/// Everything under a folder: path, kind and mode, and a file's bytes or a link's target.
fn left(dir: &Path) -> Vec<String> {
    fn walk(top: &Path, dir: &Path, out: &mut Vec<String>) {
        let mut l: Vec<PathBuf> = match std::fs::read_dir(dir) {
            Ok(l) => l.flatten().map(|e| e.path()).collect(),
            Err(_) => return,
        };
        l.sort();
        for p in l {
            let m = std::fs::symlink_metadata(&p).unwrap();
            let mode = m.permissions().mode() & 0o7777;
            let name = p.strip_prefix(top).unwrap();
            if m.is_dir() {
                out.push(format!("{name:?} dir {mode:o}"));
                walk(top, &p, out);
            } else if m.is_symlink() {
                out.push(format!(
                    "{name:?} link {:?}",
                    std::fs::read_link(&p).unwrap()
                ));
            } else {
                let data = std::fs::read(&p).unwrap_or_else(|_| b"(closed)".to_vec());
                let data = OsStr::from_bytes(&data);
                out.push(format!("{name:?} file {mode:o} {data:?}"));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    Native,
    Perl,
}

/// The call of a case in its folder, not started.
fn command(stage: &Stage, dir: &Path, c: &Case, side: Side) -> Command {
    let plugin = std::fs::read_dir(&stage.dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.join(".store-test-stage").exists())
        .unwrap();
    let mut k = match side {
        Side::Native => Command::new(STORE),
        Side::Perl => {
            let mut k = Command::new("perl");
            k.arg(plugin.join("helper/main.pl"));
            k
        }
    };
    k.args(
        c.args
            .iter()
            .map(|a| OsStr::from_bytes(&filled(a, dir)).to_os_string()),
    )
    .env_clear()
    .env("PATH", "/usr/bin:/bin")
    .env("HOME", dir.join("home"))
    .env("TZ", "Europe/Berlin")
    .env("STORE_TEST_MODE", "1")
    .env("STORE_TEST_NOW", NOW)
    .env("STORE_TEST_CLAUDE_PID", "4242:Tue Oct 20 14:05:12 2026")
    .env("STORE_PLUGIN_ROOT", &plugin)
    .current_dir(dir.join("cwd"))
    .stdin(Stdio::null());
    for (name, v) in &c.env {
        k.env(name, OsStr::from_bytes(&filled(v, dir)));
    }
    k
}

/// What a call answers and leaves.
#[derive(Debug, PartialEq)]
struct Seen {
    code: Option<i32>,
    out: Vec<u8>,
    err: Vec<u8>,
    left: Vec<String>,
}

fn run(stage: &Stage, dir: &Path, c: &Case, side: Side) -> Seen {
    lay(stage, dir, c);
    let o = command(stage, dir, c, side).output().unwrap();
    Seen {
        code: o.status.code(),
        out: o.stdout,
        err: if c.warns { Vec::new() } else { o.stderr },
        left: left(dir),
    }
}

/// What differs between the two sides of a case, or what is not the answer it names.
fn differs(stage: &Stage, dir: &Path, c: &Case) -> Option<String> {
    let perl = run(stage, dir, c, Side::Perl);
    let native = run(stage, dir, c, Side::Native);
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let args: Vec<String> = c.args.iter().map(|a| text(a)).collect();
    let mut why = Vec::new();
    for (what, n, p) in [
        (
            "exit",
            format!("{:?}", native.code),
            format!("{:?}", perl.code),
        ),
        (
            "stdout",
            format!("{:?}", OsStr::from_bytes(&native.out)),
            format!("{:?}", OsStr::from_bytes(&perl.out)),
        ),
        (
            "stderr",
            format!("{:?}", OsStr::from_bytes(&native.err)),
            format!("{:?}", OsStr::from_bytes(&perl.err)),
        ),
    ] {
        if n != p {
            why.push(format!("{what}\n    native {n}\n    perl   {p}"));
        }
    }
    let only = |a: &[String], b: &[String]| -> Vec<String> {
        a.iter().filter(|x| !b.contains(x)).cloned().collect()
    };
    if native.left != perl.left {
        why.push(format!(
            "files\n    native {:#?}\n    perl   {:#?}",
            only(&native.left, &perl.left),
            only(&perl.left, &native.left)
        ));
    }
    let said = if perl.out.is_empty() {
        &perl.err
    } else {
        &perl.out
    };
    let said = format!("{} {}", perl.code.unwrap_or(-1), text(said));
    let want = text(&filled(c.want.as_bytes(), dir));
    if !said.starts_with(&want) {
        why.push(format!("the case wants {want:?}, perl gives {said:?}"));
    }
    (!why.is_empty()).then(|| format!("{args:?}: {}", why.join("\n  ")))
}

/// Runs the cases, a few at a time, each in a folder of its own.
fn same(stage: &Stage, cases: &[Case]) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let bad = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(c) = cases.get(i) else { break };
                    let dir = stage.dir.join(format!("c{i}"));
                    if let Some(d) = differs(stage, &dir, c) {
                        bad.lock().unwrap().push(format!("case {i} {d}"));
                    }
                }
            });
        }
    });
    let bad = bad.into_inner().unwrap();
    assert!(
        bad.is_empty(),
        "{} of {} cases differ\n{}",
        bad.len(),
        cases.len(),
        bad[..bad.len().min(12)].join("\n")
    );
}

/// `<sub> --sid SID --root @D/w`.
fn call(want: &str, sub: &str) -> Case {
    case(want, &[sub, "--sid", SID, "--root", "@D/w"])
}

/// The usage errors every command with a session id has, before and after the session's id is
/// taken.
fn usage_cases(sub: &str) -> Vec<Case> {
    let of = |want: &str, args: &[&str]| {
        let mut c = case(want, &[sub]);
        c.args.extend(args.iter().map(|a| a.as_bytes().to_vec()));
        c
    };
    vec![
        of("64 usage: --sid is required (no session id;", &[]),
        of(
            "64 usage: --sid is required (no session id;",
            &["--sid", ""],
        ),
        of(
            "64 usage: --sid is required (the session id was not substituted;",
            &["--sid", "${CLAUDE_SESSION_ID}"],
        ),
        of("64 usage: --sid is not a session id\n", &["--sid", "a/b"]),
        of(
            "64 usage: --sid is not a session id (unknown is",
            &["--sid", "unknown"],
        ),
        of(
            "64 usage: unknown flag --nosuch",
            &["--sid", SID, "--nosuch", "1"],
        ),
        of(
            "64 usage: --sid needs a value",
            &["--root", "@D/w", "--sid"],
        ),
    ]
}

// ------------------------------------------------------------------ ident

/// A carry note of a background restart sent `ago` ms before NOW, with `more` pairs.
fn sent(sid: &str, ago: i64, more: &str) -> String {
    format!(
        "{{\"v\":1,\"route\":\"bg\",\"state\":\"sent\",\"sid\":\"{sid}\",\"nonce\":\"0123456789abcdef\",\"at\":{}{more}}}",
        NOW_MS - ago
    )
}

#[test]
fn ident_matches_perl() {
    let stage = Stage::new("ident");
    let ident = || {
        call(
            "0 {\"pid\":4242,\"pid_lstart\":\"Tue Oct 20 14:05:12 2026\"",
            "ident",
        )
    };
    let note = |n: u8| format!("{WATCH}/5e55a001-0c0f-4f1e-9a00-0000000000{n:02x}/restart.json");
    let result = |n: u8| note(n).replace("restart.json", "restart-respawn.json");
    let sid = |n: u8| format!("5e55a001-0c0f-4f1e-9a00-0000000000{n:02x}");
    let on = || ident().option("restart_on_update", "\"on\"");
    let old = 600_000;
    let mut cases = usage_cases("ident");
    cases.extend([
        ident(),
        // the setting off: nothing is looked for, nothing marked
        ident().file(note(1), sent(&sid(1), old, "")),
        ident().option("restart_on_update", "\"shadow\""),
        ident().option("restart_on_update", "\"maybe\""),
        ident()
            .env("CLAUDE_CODE_EXECPATH", "/x/versions/2.1.333")
            .file(format!("{WATCH}/{SID}/classic-alive.json"), "{}"),
        ident().env("CLAUDE_CODE_EXECPATH", "/x/claude"),
        call("0 {\"pid\":7,\"pid_lstart\":\"\",", "ident").env("STORE_TEST_CLAUDE_PID", "7:"),
        // the watch folder: given, refused, not ASCII
        ident().arg("--log-dir").arg("@D/l"),
        ident().arg("--log-dir").arg("@D/x/.planning/l"),
        ident().arg("--root").arg("@D/x/.planning/w"),
        ident().arg("--root").arg("relative"),
        ident().arg("--root").arg("@D/caf\u{e9}"),
        ident()
            .arg("--root")
            .arg("@D/caf\u{e9}")
            .env("CLAUDE_CODE_EXECPATH", "/caf\u{e9}/2.1.3"),
    ]);
    if cfg!(target_os = "linux") {
        // a name macOS does not take
        cases.push(ident().arg("--root").arg(b"@D/no\xffutf"));
    }
    // the failed restarts: which are reported, in which order, and what each note becomes
    cases.push(
        on().file(
            note(1),
            sent(
                &sid(1),
                old,
                ",\"from\":\"2.1.300\",\"to\":\"2.1.333\",\"job_short\":\"ab12\",\"continue\":true,\"load_id\":\"l1\",\"launch_token\":\"t\",\"exiting_at\":5,\"own\":1",
            ),
        )
        .file(note(2), sent(&sid(2), old - 1, ""))
        .file(note(3), sent(&sid(3), old + 5, ",\"to\":\"2.1\",\"job_short\":\"-x\""))
        .file(note(4), sent(&sid(4), old, ",\"job_short\":77,\"continue\":\"0\",\"to\":3"))
        // a result of this note with a code, old enough and not
        .file(note(5), sent(&sid(5), 1000, ""))
        .file(
            result(5),
            format!(
                "{{\"nonce\":\"0123456789abcdef\",\"rc\":3,\"code\":\"no_client\",\"at\":{}}}",
                NOW_MS - 60_000
            ),
        )
        .file(note(6), sent(&sid(6), 1000, ""))
        .file(
            result(6),
            format!(
                "{{\"nonce\":\"0123456789abcdef\",\"rc\":3,\"at\":{}}}",
                NOW_MS - 59_999
            ),
        )
        // of another note
        .file(note(7), sent(&sid(7), 1000, ""))
        .file(result(7), "{\"nonce\":\"x\",\"rc\":3,\"at\":1}")
        .file(note(8), sent(&sid(8), old, ""))
        .file(
            result(8),
            "{\"nonce\":\"0123456789abcdef\",\"rc\":0,\"code\":\"Bad\",\"at\":2}",
        ),
    );
    // damaged and foreign notes
    let mut c = on()
        .file(note(1), "{")
        .file(note(2), "[]")
        .file(note(3), sent(&sid(4), old, ""))
        .file(note(4), sent(&sid(4), old, "").replace("\"bg\"", "\"fg\""))
        .file(note(5), sent(&sid(5), old, "").replace("sent", "armed"))
        .file(note(6), sent(&sid(6), old, "").replace("\"sent\"", "true"))
        .file(
            note(7),
            sent(&sid(7), old, "").replace("\"0123456789abcdef\"", "[1]"),
        )
        .file(result(7), "{\"nonce\":[1],\"rc\":1,\"at\":1}")
        .file(
            note(8),
            sent(&sid(8), 0, ",\"at\":\"12\",\"job_short\":true"),
        )
        .file(note(9), sent(&sid(9), 0, ",\"at\":1.5e3,\"job_short\":1.5"))
        .file(note(10), sent(&sid(10), 0, ",\"at\":-5,\"job_short\":{}"))
        .file(
            note(11),
            sent(
                &sid(11),
                0,
                ",\"at\":null,\"from\":\"caf\u{e9}\",\"to\":[1,{\"b\":1,\"a\":2}]",
            ),
        )
        .file(
            note(12),
            [sent(&sid(12), old, "").as_bytes(), &vec![b' '; 70_000][..]].concat(),
        )
        .file(format!("{WATCH}/{}/x", sid(13)), "")
        .file(format!("{WATCH}/{}/restart.json/", sid(14)), "")
        .file(
            format!("{WATCH}/{}/restart.json", sid(15).to_uppercase()),
            sent(&sid(15), old, ""),
        )
        .file("w/other.json", sent(&sid(16), old, ""))
        .link(&note(16), "@D/w/other.json")
        .link(&note(17), "@D/w/none.json")
        .file(
            note(18),
            sent(
                &sid(18),
                old,
                ",\"state\":\"sent\",\"route\":\"bg\",\"from\":\"\\u00e9\"",
            ),
        )
        .link(&result(18), "@D/w/other.json");
    // a latin-1 byte in a note
    c = c.file(
        note(19),
        [
            sent(&sid(19), old, ",\"from\":\"")
                .trim_end_matches('}')
                .as_bytes(),
            b"\xe9\"}",
        ]
        .concat(),
    );
    cases.push(c);
    // the forms of a result
    let forms = [
        "\"rc\":\"7\"",
        "\"rc\":\"0\"",
        "\"rc\":true",
        "\"rc\":false",
        "\"rc\":[]",
        "\"rc\":0.5",
        "\"rc\":null",
        "\"rc\":1,\"code\":true",
        "\"rc\":1,\"code\":\"a_b\"",
        "\"rc\":1,\"code\":\"a1\"",
        "\"rc\":1,\"code\":\"\"",
        "\"rc\":1,\"code\":[]",
        "\"rc\":1,\"code\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"",
    ];
    let mut c = on();
    for (n, f) in (1..).zip(forms) {
        c = c.file(note(n), sent(&sid(n), 1000, "")).file(
            result(n),
            format!("{{\"nonce\":\"0123456789abcdef\",{f},\"at\":\"1000\"}}"),
        );
    }
    cases.push(c.clone());
    // a result's code that is no number: Perl warns, and reads 0
    let n = 20;
    cases.push(
        c.file(note(n), sent(&sid(n), 1000, ""))
            .file(
                result(n),
                "{\"nonce\":\"0123456789abcdef\",\"rc\":\"3x\",\"at\":1}",
            )
            .warns(),
    );
    // a note that cannot be written is not reported
    cases.push(
        on().file(note(1), sent(&sid(1), old, ""))
            .file(note(2), sent(&sid(2), old, ""))
            .mode(&format!("{WATCH}/{}", sid(1)), 0o500),
    );
    same(&stage, &cases);
}
