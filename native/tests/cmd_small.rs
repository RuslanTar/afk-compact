//! Slice A's small commands (src/corelib/cmd: claim, dispatch, handoff-state, handoff-turn,
//! ident, prev-copy) against the Perl helper: each case runs the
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

mod common;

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
        let dir = common::fresh_dir(&format!("small-{tag}"));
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
    /// Perl warns on stderr that a text is no number (`numeric_warning`), which the native helper
    /// does not: at least one such line must come, and no other difference is taken.
    warns: bool,
    /// The native helper hands the call to Perl. Any other case sets STORE_HELPER=perl on the native
    /// side, which refuses a hand-over: Perl never answers for it unseen.
    handed: bool,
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

    fn args(mut self, l: &[&str]) -> Case {
        self.args.extend(l.iter().map(|a| a.as_bytes().to_vec()));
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

    fn handed(mut self) -> Case {
        self.handed = true;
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

/// The case's folder made anew: `acct` (HOME), `cwd` (where the call runs) and its files.
fn lay(stage: &Stage, dir: &Path, c: &Case) {
    // a folder a case closed is opened for the removal
    let _ = Command::new("chmod")
        .args(["-R", "u+rwx"])
        .arg(dir)
        .output();
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir.join("acct")).unwrap();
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
        std::fs::create_dir(dir.join("acct/.claude")).unwrap();
        std::fs::write(
            dir.join("acct/.claude/settings.json"),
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
/// `timeless`: without the time and the process of a row, which outside test mode are the run's own.
fn left(dir: &Path, timeless: bool) -> Vec<String> {
    let own = |f: &&[u8]| !f.starts_with(b"\"ts\":") && !f.starts_with(b"\"pid\":");
    let kept = |data: Vec<u8>| -> Vec<u8> {
        if !timeless {
            return data;
        }
        let l: Vec<&[u8]> = data.split(|&c| c == b',').filter(own).collect();
        l.join(&b',')
    };
    fn walk(top: &Path, dir: &Path, kept: &dyn Fn(Vec<u8>) -> Vec<u8>, out: &mut Vec<String>) {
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
                walk(top, &p, kept, out);
            } else if m.is_symlink() {
                out.push(format!(
                    "{name:?} link {:?}",
                    std::fs::read_link(&p).unwrap()
                ));
            } else {
                let data = std::fs::read(&p).unwrap_or_else(|_| b"(closed)".to_vec());
                let data = kept(data);
                let data = OsStr::from_bytes(&data);
                out.push(format!("{name:?} file {mode:o} {data:?}"));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &kept, &mut out);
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
    .env("HOME", dir.join("acct"))
    .env("TZ", "Europe/Berlin")
    .env("STORE_TEST_MODE", "1")
    .env("STORE_TEST_NOW", NOW)
    .env("STORE_TEST_CLAUDE_PID", "4242:Tue Oct 20 14:05:12 2026")
    .env("STORE_PLUGIN_ROOT", &plugin)
    .current_dir(dir.join("cwd"))
    .stdin(Stdio::null());
    if side == Side::Native && !c.handed {
        k.env("STORE_HELPER", "perl");
    }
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

/// Perl's `Argument "2\x{664}" isn't numeric in multiplication (*) at <a file of the helper> line
/// 123.`, whole.
fn numeric_warning(line: &[u8]) -> bool {
    let l = String::from_utf8_lossy(line);
    let at = |l: &str| {
        let (_, at) = l
            .strip_prefix("Argument \"")?
            .split_once("\" isn't numeric in ")?;
        let (file, n) = at.strip_suffix(".\n")?.rsplit_once(" line ")?;
        let digits = !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit());
        (digits && file.ends_with(".pm") && file.contains("/helper/")).then_some(())
    };
    at(&l).is_some()
}

fn run(stage: &Stage, dir: &Path, c: &Case, side: Side) -> Seen {
    lay(stage, dir, c);
    let o = command(stage, dir, c, side).output().unwrap();
    Seen {
        code: o.status.code(),
        out: o.stdout,
        err: o.stderr,
        left: left(dir, c.env.iter().any(|(k, _)| *k == "STORE_TEST_MODE")),
    }
}

/// What differs between the two sides of a case, or what is not the answer it names.
fn differs(stage: &Stage, dir: &Path, c: &Case) -> Option<String> {
    let mut perl = run(stage, dir, c, Side::Perl);
    let native = run(stage, dir, c, Side::Native);
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let args: Vec<String> = c.args.iter().map(|a| text(a)).collect();
    let mut why = Vec::new();
    if c.warns {
        let all = perl.err.split_inclusive(|&b| b == b'\n');
        let kept = all.filter(|l| !numeric_warning(l)).collect::<Vec<_>>();
        let kept = kept.concat();
        if kept == perl.err {
            why.push("the case names a warning of Perl's, which gives none".to_string());
        }
        perl.err = kept;
    }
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
        bad[..bad.len().min(60)].join("\n")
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

/// `ident` whose session has a record, under the log folder `watch`, of this process with that
/// start time. The answer must be the recorded one: a record that is not found, or not taken, gives
/// the time the system names.
fn recorded(watch: &str, lstart: &str) -> Case {
    let me = std::process::id();
    let want = format!("0 {{\"pid\":{me},\"pid_lstart\":{lstart},");
    let c = call(&want, "ident")
        .env("STORE_TEST_CLAUDE_PID", "")
        .env("CLAUDE_PID", me.to_string())
        .env("STORE_TEST_PPID", me.to_string())
        .file(
            format!("{watch}/{SID}/classic-alive.json"),
            format!("{{\"pid\":{me},\"pid_lstart\":{lstart}}}"),
        );
    if watch == WATCH {
        return c;
    }
    c.arg("--log-dir").arg(format!("@D/{watch}"))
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
        // a recorded start time keeps its kind: a number, bytes, characters (then the whole line is
        // characters, the watch folder's bytes among them)
        recorded(WATCH, "17"),
        recorded("caf\u{e9}", "17"),
        recorded(WATCH, "\"17\""),
        recorded(WATCH, "\"Mi M\u{e4}r 4 11:12:13 2026\""),
        recorded("caf\u{e9}", "\"Mi M\u{e4}r 4 11:12:13 2026\""),
        call("0 {\"pid\":7,\"pid_lstart\":\"\",", "ident").env("STORE_TEST_CLAUDE_PID", "7:"),
        // the watch folder: given, refused, not ASCII
        ident().arg("--log-dir").arg("@D/l"),
        ident().arg("--log-dir").arg("@D/x/.planning/l"),
        refused(ident()),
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

// ------------------------------------------------------------------ claim

const NONCE: &str = "0a1b2c3d";

/// A call with no log folder: `--root` and the default root are both under a `.planning` folder.
fn refused(c: Case) -> Case {
    c.args(&["--root", "@D/x/.planning/w"])
        .env("HOME", "@D/x/.planning/acct")
}

fn claimed(want: &str) -> Case {
    call(want, "claim").args(&["--nonce", NONCE, "--channel", "prompt.context"])
}

#[test]
fn claim_matches_perl() {
    let stage = Stage::new("claim");
    let file = format!("{WATCH}/{SID}/resume-claimed/{NONCE}");
    let of = |want: &str, args: &[&str]| call(want, "claim").args(args);
    let hex = "64 usage: --nonce is 8 lowercase hex";
    let channel = "64 usage: --channel sessionstart|prompt.context|prompt.submit|none";
    let mut cases = usage_cases("claim");
    cases.extend([
        of("64 usage: --nonce is required", &[]),
        of("64 usage: --nonce is required", &["--nonce", ""]),
        of("64 usage: --channel is required", &["--nonce", "x"]),
        of(hex, &["--nonce", "0A1B2C3D", "--channel", "x"]),
        of(hex, &["--nonce", "0a1b2c3", "--channel", "x"]),
        of(hex, &["--nonce", "0a1b2c3d4", "--channel", "x"]),
        of(hex, &["--nonce", "\u{661}a1b2c3", "--channel", "x"]),
        of(channel, &["--nonce", NONCE, "--channel", "prompt"]),
        of(channel, &["--nonce", NONCE, "--channel", "caf\u{e9}"]),
        claimed("0 CLAIMED\n"),
        of(
            "0 CLAIMED\n",
            &["--nonce", NONCE, "--channel", "sessionstart"],
        ),
        of(
            "0 CLAIMED\n",
            &["--nonce", NONCE, "--channel=prompt.submit"],
        ),
        of("0 CLAIMED\n", &["--nonce", NONCE, "--channel", "none"]),
        claimed("0 CLAIMED\n").env("CLAUDE_CODE_EXECPATH", "/x/2.1.333"),
        claimed("0 CLAIMED\n").args(&["--root", "@D/caf\u{e9}"]),
        // the session's folder is there, with other modes
        claimed("0 CLAIMED\n")
            .file(format!("{WATCH}/{SID}/resume-claimed/"), "")
            .mode(&format!("{WATCH}/{SID}"), 0o755)
            .mode(&format!("{WATCH}/{SID}/resume-claimed"), 0o755),
        // taken: by a call that wrote its channel, and by files no helper writes
        claimed("0 TAKEN sessionstart\n").file(&file, "sessionstart\n"),
        claimed("0 TAKEN a\n").file(&file, "a b\nc"),
        claimed("0 TAKEN unknown\n").file(&file, ""),
        claimed("0 TAKEN unknown\n").file(&file, " a\n"),
        claimed("0 TAKEN caf\u{e9}\n").file(&file, "caf\u{e9} x"),
        claimed("0 TAKEN ").file(&file, b"\xff\xfe\x85\xa0 x"),
        claimed("0 TAKEN unknown\n").file(format!("{file}/"), ""),
        claimed("0 TAKEN unknown\n").link(&file, "@D/none"),
        // no log folder: the root's own reason is not told
        refused(claimed("3 REFUSED: no-watch\n")),
        claimed("0 CLAIMED\n").args(&["--root", "@D/x/.planning/w"]),
        // files in the way of a folder, and of the row
        claimed("70 error: mkdir ").file(format!("{WATCH}/{SID}/resume-claimed"), ""),
        claimed("70 error: ").file("w", ""),
        claimed("0 CLAIMED\n").file(format!("{WATCH}/{SID}.classic.jsonl/"), ""),
    ]);
    if cfg!(target_os = "linux") {
        cases.push(claimed("0 CLAIMED\n").arg("--root").arg(b"@D/no\xffutf"));
    }
    same(&stage, &cases);
}

// ------------------------------------------------------------------ dispatch

fn dispatched(want: &str, args: &[&str]) -> Case {
    call(want, "dispatch")
        .args(&["--nonce", NONCE, "--actor", "main", "--trigger", "auto"])
        .args(&["--channel", "mod-hook"])
        .args(args)
}

#[test]
fn dispatch_matches_perl() {
    let stage = Stage::new("dispatch");
    let record = format!("{WATCH}/{SID}/dispatch/{NONCE}.json");
    let long = "a".repeat(64);
    let longer = "a".repeat(65);
    let mut cases = usage_cases("dispatch");
    for (want, args) in [
        ("--nonce is required", &["--nonce", ""][..]),
        ("--actor is required", &["--actor", ""]),
        ("--trigger is required", &["--trigger", ""]),
        ("--channel is required", &["--channel", ""]),
        ("--nonce is 8 lowercase hex", &["--nonce", "0A1b2c3d"]),
        // which check comes first
        (
            "--nonce is 8 lowercase hex",
            &["--nonce", "x", "--channel", "x", "--actor", "a b"],
        ),
        (
            "--channel mod-hook|mod-self|classic",
            &["--channel", "x", "--actor", "a b"],
        ),
        (
            "--actor main|unknown|<agentId>",
            &["--actor", "a b", "--resume-pref", "x"],
        ),
        ("--actor main|unknown|<agentId>", &["--actor", &longer]),
        ("--actor main|unknown|<agentId>", &["--actor", "caf\u{e9}"]),
        (
            "--resume-pref prompt.context|sessionstart|prompt.submit|none",
            &["--resume-pref", "x", "--tags", "x"],
        ),
        (
            "--resume-pref prompt.context|sessionstart|prompt.submit|none",
            &["--resume-pref", ""],
        ),
        (
            "--tags from midturn,auto,chain,measured,handoff,queue,native,native-plus",
            &["--tags", "auto,x", "--handoff-ht", "x"],
        ),
        (
            "--tags from midturn,auto,chain,measured,handoff,queue,native,native-plus",
            &["--tags", "auto, queue"],
        ),
        (
            "--handoff-ht is 8 lowercase hex",
            &["--handoff-ht", "", "--midturn", "x"],
        ),
        (
            "--midturn true|false",
            &["--midturn", "1", "--instr-sha8", "x"],
        ),
        ("--midturn true|false", &["--midturn", ""]),
        (
            "--instr-sha8 is 8 hex",
            &["--instr-sha8", "0123456G", "--instr-bytes", "x"],
        ),
        (
            "--instr-bytes is a number",
            &["--instr-bytes", "-1", "--idle=x"],
        ),
        ("--instr-bytes is a number", &["--instr-bytes", "\u{661}"]),
        ("--instr-bytes is a number", &["--instr-bytes", ""]),
        ("--idle true|false", &["--idle=yes", "--idle-gap-s", "x"]),
        ("--idle-gap-s is a number", &["--idle-gap-s", "1.5"]),
    ] {
        cases.push(dispatched(&format!("64 usage: {want}\n"), args));
    }
    for args in [
        &[][..],
        &[
            "--resume-pref",
            "sessionstart",
            "--tags",
            "midturn,auto,chain,measured,handoff,queue,native,native-plus",
            "--midturn",
            "true",
            "--instr-sha8",
            "01234567",
            "--instr-bytes",
            "1234",
            "--cc-version",
            "2.1.333",
            "--load-id",
            "l1",
            "--handoff-ht",
            "89abcdef",
            "--idle",
            "--idle-gap-s",
            "77",
            "--model",
            "claude-opus-4-1[1m]",
        ],
        &["--idle=true"],
        &["--idle=false"],
        &["--idle=1"],
        &["--idle=0"],
        &["--channel", "mod-self", "--resume-pref", "none"],
        &["--channel", "classic"],
        &["--channel", "classic", "--idle"],
        &[
            "--channel",
            "classic",
            "--idle=false",
            "--trigger",
            "manual",
        ],
        &["--actor", "unknown"],
        &["--actor", "a1.b_c-d", "--trigger", "plugin"],
        &["--actor", &long],
        &["--actor", "Main"],
        &["--trigger", "unknown"],
        &["--trigger", "nosuch"],
        &["--trigger", "caf\u{e9}"],
        &["--tags", ""],
        &["--tags", ",queue,,auto,auto,"],
        &["--cc-version", "", "--load-id", "", "--model", ""],
        &[
            "--cc-version",
            "caf\u{e9}",
            "--load-id",
            "a\"b\\c\td\u{1}\u{7f}\u{2028}e\nf",
        ],
        // what looks like a key goes into the record as it is
        &["--load-id", "AKIAIOSFODNN7EXAMPLE"],
        &["--root", "@D/caf\u{e9}"],
        &["--log-dir", "@D/l"],
        &["--log-dir", "@D/x/.planning/l"],
    ] {
        cases.push(dispatched("0 ok\n", args));
    }
    for n in [
        "0",
        "007",
        "9007199254740993",
        "9223372036854775807",
        "9223372036854775808",
        "18446744073709551615",
        "18446744073709551616",
        "100000000000000000000000",
    ] {
        cases.push(dispatched(
            "0 ok\n",
            &["--instr-bytes", n, "--idle-gap-s", n],
        ));
    }
    let id80 = "m".repeat(80);
    let id81 = "m".repeat(81);
    for m in [
        "x",
        "claude-sonnet-4-5",
        "a.b_c:d/e@f-g",
        &id80,
        &id81,
        "-x",
        ".x",
        "x y",
        "x[1m]",
        "x[12345678]",
        "x[123456789]",
        "x[]",
        "x[1m",
        "x1m]",
        "x[1m]x",
        "x[1m][1m]",
        "[1m]",
        "x[1-m]",
        "caf\u{e9}",
    ] {
        cases.push(dispatched("0 ok\n", &["--model", m]));
    }
    cases.extend([
        dispatched("0 ok\n", &[]).arg("--cc-version").arg(b"\xff"),
        dispatched("0 ok\n", &[])
            .arg("--load-id")
            .arg(b"\xe9\xff\"")
            .arg("--trigger")
            .arg(b"\xe9"),
        dispatched("0 ok\n", &[]).env("CLAUDE_CODE_EXECPATH", "/x/2.1.333"),
        dispatched("0 ok\n", &["--cc-version", "2.1.1"]).file(
            format!("{WATCH}/version.json"),
            "{\"lastVersion\":\"2.1.2\"}",
        ),
        dispatched("3 REFUSED: nonce-exists\n", &[]).file(&record, "{}\n"),
        dispatched("3 REFUSED: nonce-exists\n", &[]).file(format!("{record}/"), ""),
        dispatched("3 REFUSED: nonce-exists\n", &[]).link(&record, "@D/none"),
        refused(dispatched("3 REFUSED: root-in-planning\n", &[])),
        dispatched("0 ok\n", &["--root", "@D/x/.planning/w"]),
        dispatched("0 ok\n", &["--root", "relative"]),
        dispatched("3 REFUSED: ", &["--root", "relative"]).env("HOME", "@D/x/.planning/acct"),
        dispatched("3 REFUSED: root-in-git\n", &["--root", "@D/g/w"])
            .env("HOME", "@D/g/acct")
            .file("g/.git/HEAD", "ref: refs/heads/main\n")
            .file("g/.git/objects/", "")
            .file("g/.git/refs/", ""),
        // folders that are there keep their files and get the mode 0700
        dispatched("0 ok\n", &[])
            .file(format!("{WATCH}/{SID}/dispatch/00000000.json"), "x")
            .mode(&format!("{WATCH}/{SID}/dispatch"), 0o755)
            .mode(&format!("{WATCH}/{SID}"), 0o755),
        dispatched("70 error: ", &[]).file(format!("{WATCH}/{SID}/dispatch"), ""),
        dispatched("0 ok\n", &[]).file(format!("{WATCH}/{SID}.classic.jsonl/"), ""),
    ]);
    same(&stage, &cases);
}

// ------------------------------------------------------------------ handoff-turn

const HT: &str = "89abcdef";

fn turn(want: &str, args: &[&str]) -> Case {
    let mut c = case(
        want,
        &["handoff-turn", args[0], "--sid", SID, "--root", "@D/w"],
    );
    c.args
        .extend(args[1..].iter().map(|a| a.as_bytes().to_vec()));
    c
}

/// A file of the handoff turn HT.
fn ht(ext: &str) -> String {
    format!("{WATCH}/{SID}/handoff-turn/{HT}.{ext}")
}

#[test]
fn handoff_turn_matches_perl() {
    let stage = Stage::new("turn");
    let open = |want: &str, more: &[&str]| {
        turn(want, &["open", "--ht", HT, "--reason", "cap"])
            .args(&["--max-calls", "34", "--max-tokens", "64000"])
            .args(more)
    };
    let sub = |want: &str, more: &[&str]| {
        turn(want, &["supersede", "--ht", HT, "--nonce", NONCE]).args(more)
    };
    let close =
        |want: &str, more: &[&str]| turn(want, &["close", "--ht", HT, "--why", "ended"]).args(more);
    let verb = "64 usage: handoff-turn open|supersede|close --sid S --ht H ...\n";
    let hex = "64 usage: --ht is 8 lowercase hex\n";
    let mut cases = vec![
        case::<&str>(verb, &["handoff-turn"]),
        case(verb, &["handoff-turn", "Open", "--sid", SID]),
        case(verb, &["handoff-turn", "--sid", SID, "open"]),
        case("64 usage: --sid is required (no", &["handoff-turn", "open"]),
        case(
            "64 usage: unknown flag --x\n",
            &["handoff-turn", "close", "--x", "1"],
        ),
        turn("64 usage: --ht is required\n", &["open"]),
        turn(hex, &["open", "--ht", "89ABCDEF"]),
        turn(hex, &["close", "--ht", "89abcde"]),
        // the log folder is asked for before the verb's own flags
        refused(turn("3 REFUSED: root-in-planning\n", &["open", "--ht", HT])),
        turn("64 usage: --reason is required\n", &["open", "--ht", HT]),
        open("64 usage: --max-calls is required\n", &["--max-calls", ""]),
        open(
            "64 usage: --max-tokens is required\n",
            &["--max-tokens", ""],
        ),
        open(
            "64 usage: --reason 2-nonok|cap|continue-off|idle|precompact|thrash\n",
            &["--reason", "full", "--max-calls", "x"],
        ),
        open("0 ok\n", &[]),
        open("0 ok\n", &["--max-calls", "1", "--max-tokens", "999999999"]),
        open("0 ok\n", &["--root", "@D/caf\u{e9}"]),
        open("0 ok\n", &["--ht", "00000000"]).file(ht("json"), "{}"),
        open("0 EXISTS\n", &[]).file(ht("json"), ""),
        open("0 EXISTS\n", &[]).link(&ht("json"), "@D/none"),
        open("0 ok\n", &[])
            .file(ht("closed"), "ended\n")
            .mode(&format!("{WATCH}/{SID}/handoff-turn"), 0o755),
        open("70 error: ", &[]).file(format!("{WATCH}/{SID}/handoff-turn"), ""),
        turn(
            "64 usage: --nonce is required\n",
            &["supersede", "--ht", HT],
        ),
        sub("64 usage: --nonce is 8 lowercase hex\n", &["--nonce", "x"]),
        sub("3 REFUSED: no-ht\n", &[]),
        sub("0 ok\n", &[]).file(ht("json"), "{}"),
        sub("0 EXISTS\n", &[])
            .file(ht("json"), "{}")
            .file(ht("superseded"), "11111111\n"),
        turn("64 usage: --why is required\n", &["close", "--ht", HT]),
        close("64 usage: --why cancelled|ended\n", &["--why", "done"]),
        close("3 REFUSED: no-ht\n", &[]),
        close("0 ok\n", &[]).file(ht("json"), "{\"v\":1}\n"),
        close("0 ok\n", &["--why", "cancelled"]).file(ht("json"), "{\"v\":1}\n"),
        close("0 EXISTS\n", &[])
            .file(ht("json"), "{}")
            .file(ht("closed"), "cancelled\n"),
    ];
    for r in ["2-nonok", "thrash", "continue-off", "precompact", "idle"] {
        cases.push(open("0 ok\n", &["--reason", r]));
    }
    for n in ["0", "01", "1234567890", "-1", "1.5", "+1", "\u{661}"] {
        cases.push(open(
            "64 usage: --max-calls is a positive number\n",
            &["--max-calls", n, "--max-tokens", n],
        ));
        cases.push(open(
            "64 usage: --max-tokens is a positive number\n",
            &["--max-tokens", n],
        ));
    }
    for damaged in ["", "{", "[]", "null", "\"x\"", "{} x"] {
        cases.push(sub("3 REFUSED: no-ht\n", &[]).file(ht("json"), damaged));
        cases.push(close("3 REFUSED: no-ht\n", &[]).file(ht("json"), damaged));
    }
    same(&stage, &cases);
}

// ------------------------------------------------------------------ handoff-state

fn state(want: &str) -> Case {
    call(want, "handoff-state").args(&["--ht", HT])
}

/// A turn whose stage is `w/repo/topic/.staging/s`, with these settings.
fn staged(want: &str, settings: &str) -> Case {
    state(want)
        .file(ht("json"), "{}")
        .file(ht("stage"), "@D/w/repo/topic/.staging/s\n")
        .file("w/repo/topic/.staging/s/body.md", "text\n")
        .file("w/repo/topic/.staging/s/settings.json", settings)
}

#[test]
fn handoff_state_matches_perl() {
    let stage = Stage::new("state");
    let at = "0 staged @D/w/repo/topic/.staging/s draft=1 finish=<store> publish --stage '@D/w/repo/topic/.staging/s' --slug";
    let mut cases = usage_cases("handoff-state");
    cases.extend([
        call("64 usage: --ht is required\n", "handoff-state"),
        call("64 usage: --ht is 8 lowercase hex\n", "handoff-state").args(&["--ht", "89ABCDEF"]),
        refused(state("3 REFUSED: root-in-planning\n")),
        state("0 none\n"),
        state("0 none\n").env("STORE_TEST_MODE", ""),
        state("0 none\n").file(ht("json"), "{}"),
        state("0 none\n").file(ht("stage"), "@D/w\n"),
        state("0 none\n").file(ht("json"), "{").file(ht("stage"), "@D/w\n"),
        // superseded: with a record, and nothing staged
        state("0 superseded 0a1b2c3d\n")
            .file(ht("json"), "{}")
            .file(ht("superseded"), "0a1b2c3d\n"),
        state("0 none\n").file(ht("superseded"), "0a1b2c3d\n"),
        state("0 none\n").file(ht("json"), "{}").file(ht("superseded"), " \n"),
        state("0 superseded caf\u{e9} x\n")
            .file(ht("json"), "{\"superseded_by\":\"z\"}")
            .file(ht("superseded"), "caf\u{e9} x \t\r\n\x0b\n"),
        state("0 superseded ")
            .file(ht("json"), "{}")
            .file(ht("superseded"), b"\xff\x85\xa0\n"),
        state("0 superseded 0a1b2c3d\n")
            .file(ht("json"), "{}")
            .file(ht("stage"), "@D/none\n")
            .file(ht("superseded"), "0a1b2c3d\n"),
        // staged
        staged(&format!("{at} topic --status in-progress\n"), "{}").file(ht("superseded"), "0a1b2c3d"),
        staged(&format!("{at} topic --status in-progress\n"), "{").env("STORE_TEST_MODE", ""),
        staged(&format!("{at} topic "), "[]"),
        staged("0 staged @D/w/repo/topic/.staging/s draft=0 ", "{}")
            .file("w/repo/topic/.staging/s/body.md", " \n\t\n"),
        staged("0 staged @D/w/repo/topic/.staging/s draft=1 ", "{}")
            .file("w/repo/topic/.staging/s/body.md", b"\xa0"),
        staged("0 staged @D/w/repo/topic/.staging/s draft=0 ", "{}")
            .file("w/repo/topic/.staging/s/body.md", vec![b'\n'; (1 << 20) + 9])
            .file("w/x", ""),
        state("0 staged @D/s draft=0 finish=<store> publish --stage '@D/s' --slug ")
            .file(ht("json"), "{}")
            .file(ht("stage"), "@D/s")
            .file("s/", ""),
        state("0 staged ../w draft=0 finish=<store> publish --stage '../w' --slug handoff --status")
            .file(ht("json"), "{}")
            .file(ht("stage"), "../w \n \n"),
        state("0 staged @D/it's draft=0 finish=none\n")
            .file(ht("json"), "{}")
            .file(ht("stage"), "@D/it's\n")
            .file("it's/", ""),
        state("0 staged @D/a\nb draft=0 finish=none\n")
            .file(ht("json"), "{}")
            .file(ht("stage"), "@D/a\nb\n")
            .file("a\nb/", ""),
        state("0 staged @D/a\"$b draft=0 finish=<store> publish --stage '@D/a\"$b' --slug ")
            .file(ht("json"), "{}")
            .file(ht("stage"), "@D/a\"$b\n")
            .file("a\"$b/", ""),
        // a stage that is a file, and a line longer than what is read of it
        state("0 none\n")
            .file(ht("json"), "{}")
            .file(ht("stage"), "@D/s")
            .file("s", ""),
        state("0 none\n")
            .file(ht("json"), "{}")
            .file(ht("stage"), "a".repeat(9000)),
        // a path that is not ASCII, and a bucket that is one of characters
        state("0 staged @D/caf\u{e9}/t/.s/x draft=0 finish=<store> publish --stage '@D/caf\u{e9}/t/.s/x' --slug t --")
            .file(ht("json"), "{}")
            .file(ht("stage"), "@D/caf\u{e9}/t/.s/x\n")
            .file("caf\u{e9}/t/.s/x/", ""),
        state("0 staged @D/caf\u{e9}/t/.s/x draft=0 finish=<store> publish --stage '@D/caf\u{e9}/t/.s/x' --slug t --")
            .file(ht("json"), "{}")
            .file(ht("stage"), "@D/caf\u{e9}/t/.s/x\n")
            .file("caf\u{e9}/t/.s/x/settings.json", "{\"bucket\":\"caf\u{e9}/t\"}"),
    ]);
    // the slug, the bucket and the status of a stage's settings
    for (settings, want) in [
        (
            r#"{"slug":"a-b1","status":"blocked"}"#,
            " a-b1 --status blocked\n",
        ),
        (
            r#"{"slug":"A","bucket":"r/My Topic!"}"#,
            " my-topic --status in-progress\n",
        ),
        (r#"{"slug":"a--b","bucket":"/r/x/"}"#, " x --"),
        (r#"{"slug":"a-"}"#, " topic --"),
        (r#"{"slug":"a\n","bucket":""}"#, " handoff --"),
        (
            r#"{"slug":7,"status":"completed"}"#,
            " 7 --status completed\n",
        ),
        (
            r#"{"slug":1.5,"status":"done"}"#,
            " topic --status in-progress\n",
        ),
        (
            r#"{"slug":["a"],"bucket":["b"],"status":["blocked"]}"#,
            " topic --status in",
        ),
        (r#"{"slug":true,"bucket":true}"#, " topic --"),
        (r#"{"slug":null,"bucket":12.5}"#, " 12-5 --"),
        (r#"{"bucket":"---"}"#, " handoff --"),
        (r#"{"bucket":"\u212a\u00c9x"}"#, " k-x --"),
        (r#"{"bucket":"a\nb/c"}"#, " a-b-c --"),
        (r#"{"bucket":"a/b/\n"}"#, " b --"),
        (r#"{"bucket":"a/\nb/c"}"#, " b-c --"),
        (r#"{"bucket":"//"}"#, " handoff --"),
        (
            r#"{"bucket":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-bbb"}"#,
            " aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa- --",
        ),
        (r#"{"slug":"a","slug":"b"}"#, " b --"),
        ("{\"slug\":\"x\"} \u{e9}", " topic --"),
    ] {
        cases.push(staged(&format!("{at}{want}"), settings));
    }
    // settings that end at the limit of what is read, and one byte past it
    for (size, slug) in [(262_144, "a"), (262_145, "topic")] {
        let blanks = " ".repeat(size - "{\"slug\":\"a\"}".len());
        cases.push(staged(
            &format!("{at} {slug} --"),
            &format!("{{\"slug\":\"a\"{blanks}}}"),
        ));
    }
    if cfg!(target_os = "linux") {
        cases.push(
            state("0 staged ")
                .file(ht("json"), "{}")
                .file(ht("stage"), b"@D/no\xffutf\n")
                .file(b"no\xffutf/", ""),
        );
        cases.push(state("0 publish-failed ").file(ht("published"), b"@D/no\xffutf\n"));
    }
    // published: the last line that is not blank is the sentinel
    let mark = |n: &str| format!("\u{27ea}/{} n={n}\u{27eb}", stage.brand);
    let done = |want: &str, text: &[u8]| {
        state(&format!("0 {want} @D/h.md\n"))
            .file(ht("published"), "@D/h.md\n")
            .file("h.md", text)
    };
    let (ok, no) = ("published", "publish-failed");
    let m = mark(NONCE);
    cases.extend([
        done(ok, format!("text\n{m}\n").as_bytes()),
        done(ok, format!("text\n{m}\n").as_bytes()).env("STORE_TEST_MODE", ""),
        done(ok, m.as_bytes()),
        done(ok, format!("text\r\n{m}\r\n \n\t\n").as_bytes()),
        done(no, format!("text\n{m}\r\r\n").as_bytes()),
        done(no, format!("text\n {m}\n").as_bytes()),
        done(no, format!("{m}\ntext\n").as_bytes()),
        done(no, format!("{m} \n").as_bytes()),
        done(no, mark("0A1b2c3d").as_bytes()),
        done(no, b"text\n"),
        done(no, b""),
        done(no, b"\n \n"),
        done(no, [m.as_bytes(), b"\n\xff\n"].concat().as_slice()),
        done(no, [b"\xff", m.as_bytes()].concat().as_slice()),
        done(ok, format!("{}\n{m}\n", "x".repeat(9000)).as_bytes()),
        // the 4 KB at the end start inside the sentinel, and after it
        done(no, format!("\n{m}\n{}", " ".repeat(4090)).as_bytes()),
        done(no, format!("{m}\n{}", " ".repeat(5000)).as_bytes()),
        state("0 publish-failed @D/h.md\n").file(ht("published"), "@D/h.md\n"),
        state("0 publish-failed @D/h.md\n")
            .file(ht("published"), "@D/h.md\n")
            .file("h.md/", ""),
        state("0 publish-failed @D/h.md\n")
            .file(ht("published"), "@D/h.md\n")
            .file("g.md", &m)
            .link("h.md", "@D/g.md"),
        state("0 published ../caf\u{e9}.md\n")
            .file(ht("published"), "../caf\u{e9}.md")
            .file("caf\u{e9}.md", &m),
        // an empty claim counts as none
        state("0 none\n").file(ht("published"), "\n"),
        staged(&format!("{at} topic "), "{}").file(ht("published"), ""),
    ]);
    // the nonce the stage's settings have
    for (settings, want) in [
        (r#"{"nonce":"0a1b2c3d"}"#, ok),
        (r#"{"nonce":"11111111"}"#, no),
        (r#"{"nonce":""}"#, no),
        (r#"{"nonce":null}"#, ok),
        (r#"{"nonce":["x"]}"#, ok),
        (r#"{"nonce":true}"#, ok),
        ("[]", ok),
        ("{", ok),
    ] {
        cases.push(
            staged(&format!("0 {want} @D/h.md\n"), settings)
                .file(ht("published"), "@D/h.md\n")
                .file("h.md", &m),
        );
    }
    for settings in [r#"{"nonce":12345678}"#, r#"{"nonce":"12345678"}"#] {
        cases.push(
            staged("0 published @D/h.md\n", settings)
                .file(ht("published"), "@D/h.md\n")
                .file("h.md", mark("12345678")),
        );
    }
    same(&stage, &cases);
}

/// A plugin whose launcher needs other quotes, one no quotes can hold, and one whose spec is
/// damaged.
#[test]
fn handoff_state_reads_its_plugin_as_perl_does() {
    for (n, (plugin, want)) in [
        ("p $x", "finish=<store> publish"),
        ("p'\"", "finish=none\n"),
    ]
    .into_iter()
    .enumerate()
    {
        let stage = Stage::named(&format!("plugin{n}"), plugin);
        let want = format!("0 staged @D/w/repo/topic/.staging/s draft=1 {want}");
        same(&stage, &[staged(&want, "{}")]);
    }
    let stage = Stage::new("spec");
    let spec = stage.dir.join("p/assets/handoff-spec.json");
    let text = std::fs::read_to_string(&spec).unwrap();
    let cases = [state("0 published @D/h.md\n")
        .file(ht("published"), "@D/h.md\n")
        .file("h.md", "no sentinel")];
    std::fs::write(&spec, "{").unwrap();
    same(&stage, &cases);
    std::fs::write(&spec, text.replace("\"sentinel_re\"", "\"other_re\"")).unwrap();
    same(&stage, &cases);
}

/// A sentinel pattern that only Perl takes: Perl gets the call before anything is written, and with
/// no Perl to take it the answer is the refusal, never `published`.
#[test]
fn a_sentinel_pattern_only_perl_takes_is_perls() {
    let stage = Stage::new("sentinel");
    let spec = stage.dir.join("p/assets/handoff-spec.json");
    let text = std::fs::read_to_string(&spec).unwrap();
    let from = "\"sentinel_re\": \"^";
    assert_eq!(text.matches(from).count(), 1);
    std::fs::write(&spec, text.replace(from, &format!("{from}\\\\K"))).unwrap();
    let done = |want: &str, last: &str| {
        state(want)
            .file(ht("published"), "@D/h.md\n")
            .file("h.md", format!("text\n{last}\n"))
    };
    let mark = format!("\u{27ea}/{} n={NONCE}\u{27eb}", stage.brand);
    let bad = done("0 publish-failed @D/h.md\n", "ordinary body");
    let cases = [
        bad.clone().handed(),
        done("0 published @D/h.md\n", &mark).handed(),
        state("0 none\n").handed(),
        state("64 usage: --ht is 8 lowercase hex\n")
            .args(&["--ht", "x"])
            .handed(),
    ];
    same(&stage, &cases);
    let dir = stage.dir.join("c");
    let seen = run(&stage, &dir, &bad, Side::Native);
    assert_eq!(
        (seen.code, &seen.out[..]),
        (Some(3), &b"REFUSED: helper-runtime\n"[..])
    );
    lay(&stage, &dir, &bad);
    assert_eq!(seen.left, left(&dir, false), "nothing was written");
}

// ------------------------------------------------------------------ prev-copy

fn prev(want: &str) -> Case {
    call(want, "prev-copy").args(&["--actor", "main"])
}

/// The block of a main copy of SID with this date line.
fn front(date: &str) -> String {
    format!("---\nkind: compact-summary\nsession_id: {SID}\nactor: main\n{date}\n---\nbody\n")
}

/// The same with a `summary_text` line, as a pointer has it.
fn pointer(text: &str) -> String {
    front(&format!(
        "date: 2026-10-21T13:00:00+03:00\nsummary_text: {text}"
    ))
}

#[test]
fn prev_copy_matches_perl() {
    let stage = Stage::new("prev");
    let c = "w/repo/topic/compact";
    let name = |t: &str, n: u32| format!("2026-10-21_{t}_5e55a001_c{n}-topic.md");
    let one = name("13-00-00", 1);
    let found = format!("0 @D/{c}/{one}\n");
    let mut cases = usage_cases("prev-copy");
    cases.extend([
        call("64 usage: --actor main\n", "prev-copy").args(&["--actor", "a1"]),
        call("64 usage: --actor main\n", "prev-copy").args(&["--actor", ""]),
        prev("0 none\n"),
        refused(prev("0 none\n")),
        prev("0 none\n").file(format!("{c}/"), ""),
        call(&found, "prev-copy").file(
            format!("{c}/{one}"),
            front("date: 2026-10-21T13:00:00+03:00"),
        ),
        prev(&found)
            .file(
                format!("{c}/{one}"),
                front("date: 2026-10-21T13:00:00+03:00"),
            )
            .env("STORE_TEST_MODE", ""),
        // --text: a pointer (no summary text in it) counts as none, only when it is the newest
        prev("0 none\n")
            .args(&["--text"])
            .file(format!("{c}/{one}"), pointer("not saved")),
        prev(&found).file(format!("{c}/{one}"), pointer("not saved")),
        prev(&found)
            .args(&["--text=0"])
            .file(format!("{c}/{one}"), pointer("not saved")),
        prev("0 none\n")
            .args(&["--text=x"])
            .file(format!("{c}/{one}"), pointer("\"not saved\"")),
        prev(&found)
            .args(&["--text"])
            .file(format!("{c}/{one}"), pointer("[\"not saved\"]")),
        prev(&found)
            .args(&["--text"])
            .file(format!("{c}/{one}"), pointer("Not saved")),
        prev(&found).args(&["--text"]).file(
            format!("{c}/{one}"),
            front("date: 2026-10-21T13:00:00+03:00"),
        ),
        prev("0 none\n")
            .args(&["--text"])
            .file(
                format!("{c}/{one}"),
                front("date: 2026-10-21T12:00:00+03:00"),
            )
            .file(format!("{c}/{}", name("12-00-00", 2)), pointer("not saved")),
        // the date decides, not the name, over every bucket
        prev(&found)
            .file(
                format!("{c}/{one}"),
                front("date: 2026-10-21T13:30:00+03:00"),
            )
            .file(
                format!("{c}/{}", name("13-59-00", 2)),
                front("date: 2026-10-21T11:29:59+01:00"),
            )
            .file(
                format!("w/zz/other/compact/{}", name("14-00-00", 3)),
                front("date: 2026-10-21T10:29:59.999Z"),
            ),
        // one date: the path decides
        prev(&format!("0 @D/w/zz/a/compact/{one}\n"))
            .file(
                format!("{c}/{one}"),
                front("date: 2026-10-21T13:00:00+03:00"),
            )
            .file(
                format!("w/zz/a/compact/{one}"),
                front("date: 2026-10-21T10:00:00Z"),
            ),
        // no date that reads, and a local one
        prev(&format!("0 @D/{c}/{}\n", name("13-01-00", 1)))
            .file(format!("{c}/{one}"), front("date: 2026-10-21 12:00"))
            .file(
                format!("{c}/{}", name("13-01-00", 1)),
                front("date: 1970-01-01T00:00:01Z"),
            )
            .file(format!("{c}/{}", name("13-02-00", 1)), front("x: 1"))
            .file(
                format!("{c}/{}", name("13-03-00", 1)),
                front("date: [\"2026-10-21T13:00:00Z\"]"),
            ),
        prev(&found)
            .file(format!("{c}/{one}"), front("date: \"2026-10-21T13:00:00\""))
            .file(
                format!("{c}/{}", name("13-01-00", 1)),
                front("date: 2026-10-21T10:59:59Z"),
            ),
        // the folders: hidden ones, files, a pin deeper than the two levels, a pin elsewhere
        prev("0 none\n")
            .file(format!("w/.repo/topic/compact/{one}"), front("a: b"))
            .file(format!("w/repo/.topic/compact/{one}"), front("a: b"))
            .file(format!("w/repo/a/b/compact/{one}"), front("a: b"))
            .file("w/file", "")
            .file("w/repo/file", ""),
        prev(&format!("0 @D/w/repo/a/b/compact/{one}\n"))
            .file(format!("w/repo/a/b/compact/{one}"), front("a: b"))
            .file(
                format!("w/.sessions/{SID}.json"),
                "{\"bucket\":\"repo/a/b\"}",
            ),
        prev(&format!("0 @D/w/.r/t/compact/{one}\n"))
            .file(format!("w/.r/t/compact/{one}"), front("a: b"))
            .file(
                format!("w/.sessions/{SID}.json"),
                "{\"bucket\":{\"path\":\"@D/w/.r/t/\"}}",
            ),
        prev(&found).file(format!("{c}/{one}"), front("a: b")).file(
            format!("w/.sessions/{SID}.json"),
            "{\"bucket\":\"repo/topic\"}",
        ),
        prev(&found)
            .file(format!("o/{one}"), front("a: b"))
            .link("w/repo/topic/compact", "@D/o"),
        // the general bucket of the call's folder
        prev(&format!("0 @D/w/cwd/general/compact/{one}\n"))
            .file(format!("w/cwd/general/compact/{one}"), front("a: b")),
        prev(&found)
            .args(&["--cwd", "@D/none"])
            .file(format!("{c}/{one}"), front("a: b")),
        prev(&found)
            .args(&["--cwd", ""])
            .file(format!("{c}/{one}"), front("a: b")),
        // the home folder as ~, and a root that is not ASCII
        prev(&format!("0 ~/h/r/t/compact/{one}\n"))
            .args(&["--root", "@D/acct/h"])
            .file(format!("acct/h/r/t/compact/{one}"), front("a: b")),
        prev(&format!("0 @D/caf\u{e9}/r\u{e9}/t/compact/{one}\n"))
            .args(&["--root", "@D/caf\u{e9}"])
            .file(format!("caf\u{e9}/r\u{e9}/t/compact/{one}"), front("a: b")),
        // the old default root
        case(
            &format!("0 ~/.claude/handoffs/r/t/compact/{one}\n"),
            &["prev-copy", "--sid", SID],
        )
        .file(
            format!("acct/.claude/handoffs/r/t/compact/{one}"),
            front("a: b"),
        ),
        // links and files that cannot be read
        prev(&found)
            .file("o.md", front("a: b"))
            .link(&format!("{c}/{one}"), "@D/o.md"),
        prev("0 none\n").link(&format!("{c}/{one}"), "@D/none"),
        prev("0 none\n").file(format!("{c}/{one}/"), ""),
        prev("0 ")
            .file(format!("{c}/{one}"), front("a: b"))
            .mode(&format!("{c}/{one}"), 0),
    ]);
    // a session id shorter than eight characters, and one with characters a pattern would read
    for (sid, file, want) in [
        ("s1", "s1_c1-t.md", true),
        ("s1", "s1x_c1-t.md", false),
        ("a.b-c_dxyz", "a.b-c_dx_c1-t.md", true),
        ("a.b-c_dxyz", "aXb-c_dx_c1-t.md", false),
        ("x-a12345", "x-a12345_c1-t.md", true),
        ("x-a12345", "x-a12345-a9_c1-t.md", true),
    ] {
        let path = format!("{c}/2026-10-21_13-00-00_{file}");
        let want = if want {
            format!("0 @D/{path}\n")
        } else {
            "0 none\n".into()
        };
        cases.push(
            case(&want, &["prev-copy", "--sid", sid, "--root", "@D/w"])
                .file(path, front("a: b").replace(SID, sid)),
        );
    }
    // the names
    for (name, want) in [
        ("2026-10-21_13-00-00_5e55a001-a1Z_c12-a-b-1.md", true),
        ("2026-10-21_13-00-00_5e55a001-a_c1-x.md", false),
        ("2026-10-21_13-00-00_5e55a001-b1_c1-x.md", false),
        ("2026-10-21_13-00-00_5e55a001_c-x.md", false),
        ("2026-10-21_13-00-00_5e55a001_c1-.md", false),
        ("2026-10-21_13-00-00_5e55a001_c1--.md", true),
        ("2026-10-21_13-00-00_5e55a001_c1x.md", false),
        ("2026-10-21_13-00-00_5e55a001_c1-X.md", false),
        ("2026-10-21_13-00-00_5e55a001_c1-x.md.tmp", false),
        ("2026-10-21_13-00-00_5e55a001_c1-x.md\n", true),
        ("2026-10-21_13-00-00_5e55a001_c1-x.md\n\n", false),
        ("2026-10-21_13-00-0_5e55a001_c1-x.md", false),
        ("2026-10-21T13-00-00_5e55a001_c1-x.md", false),
        ("x2026-10-21_13-00-00_5e55a001_c1-x.md", false),
        ("2026-10-21_13-00-00_5e55a001_c\u{661}-x.md", false),
        ("2026-10-21_13-00-00_5e55a001_c1-\u{e9}.md", false),
        ("2026-10-21_13", false),
    ] {
        let want = if want {
            format!("0 @D/{c}/{name}\n")
        } else {
            "0 none\n".into()
        };
        cases.push(prev(&want).file(format!("{c}/{name}"), front("a: b")));
    }
    // the blocks
    let own = format!("session_id: {SID}\nactor: main");
    let cut = format!("---\n{own}\nlong: {}\n---\n", "x".repeat(9000));
    let latin = [b"---\n", own.as_bytes(), b"\nt: \xe9\n---\n"].concat();
    let split = {
        // the 8192 bytes that are read end inside a character: the text is bytes then
        let mut t = format!("---\n{own}\nt: \u{a0}\n\u{a0}\n---\n").into_bytes();
        t.resize(8191, b'x');
        t.extend_from_slice("\u{e9}".as_bytes());
        t
    };
    for (text, want) in [
        (format!("---\n{own}\n---\n").into_bytes(), true),
        (format!("---\n{own}\n---").into_bytes(), true),
        (format!("---\n{own}").into_bytes(), true),
        (format!("---\n{own}\nopen").into_bytes(), false),
        (cut.into_bytes(), true),
        (format!("--- \n{own}\n---\n").into_bytes(), false),
        (format!("\n---\n{own}\n---\n").into_bytes(), false),
        (format!("---\r\n{own}\r\n---\r\n").into_bytes(), false),
        (format!("---\n\n \t\n{own}\n\n---\n").into_bytes(), true),
        (format!("---\n---\n{own}\n---\n").into_bytes(), false),
        (format!("---\n{own}\nno value\n---\n").into_bytes(), false),
        (format!("---\n{own}\nk:v\n---\n").into_bytes(), false),
        (format!("---\n{own}\nk: \n---\n").into_bytes(), true),
        (format!("---\n{own}\nk-x: 1\n---\n").into_bytes(), false),
        (format!("---\n{own}\n: 1\n---\n").into_bytes(), false),
        (
            format!("---\n{own}\nj: {{\"a\":[1,\"caf\u{e9}\"]}}\n---\n").into_bytes(),
            true,
        ),
        (format!("---\n{own}\nj: {{\"a\"\n---\n").into_bytes(), false),
        (format!("---\n{own}\nj: \"a\" b\n---\n").into_bytes(), false),
        (
            format!("---\n{own}\nt: caf\u{e9}\n\u{a0}\u{3000}\n---\n").into_bytes(),
            true,
        ),
        (latin, true),
        (
            [format!("---\n{own}\n").as_bytes(), b"\xa0\n---\n"].concat(),
            false,
        ),
        (split, false),
        (
            format!("---\nsession_id: \"{SID}\"\nactor: \"\\u006dain\"\n---\n").into_bytes(),
            true,
        ),
        (
            format!("---\nsession_id: [\"{SID}\"]\nactor: main\n---\n").into_bytes(),
            false,
        ),
        (
            format!("---\nsession_id: {SID} \nactor: main\n---\n").into_bytes(),
            false,
        ),
        (
            format!("---\nsession_id: {SID}0\nactor: main\n---\n").into_bytes(),
            false,
        ),
        (
            format!("---\n{own}\nsession_id: x\n---\n").into_bytes(),
            false,
        ),
        (format!("---\n{own}\nactor: a1\n---\n").into_bytes(), false),
        (format!("---\nsession_id: {SID}\n---\n").into_bytes(), false),
        (Vec::new(), false),
    ] {
        let want = if want {
            found.clone()
        } else {
            "0 none\n".into()
        };
        cases.push(prev(&want).file(format!("{c}/{one}"), text));
    }
    // the branch's ticket: a bucket (a character string beside a character outside ASCII, which
    // encodes a root outside ASCII twice), and a pattern only Perl takes
    let git = |c: Case, branch: &str| {
        c.file("cwd/.git/HEAD", format!("ref: refs/heads/{branch}\n"))
            .file("cwd/.git/objects/", "")
            .file("cwd/.git/refs/", "")
    };
    for branch in ["AB-12-x", "AB-12-\u{e9}"] {
        cases.push(git(
            prev(&format!("0 @D/w/cwd/AB-12/compact/{one}\n"))
                .file(format!("w/cwd/AB-12/compact/{one}"), front("a: b")),
            branch,
        ));
        let twice = format!("caf\u{c3}\u{a9}/cwd/AB-12/compact/{one}");
        let want = if branch.is_ascii() {
            "0 none\n".into()
        } else {
            format!("0 @D/{twice}\n")
        };
        cases.push(git(
            prev(&want)
                .args(&["--root", "@D/caf\u{e9}"])
                .file(twice, front("a: b")),
            branch,
        ));
    }
    cases.push(git(
        prev(&format!("0 @D/w/.r/t/compact/{one}\n"))
            .option("ticket_pattern", "\"x\\\\K[A-Z]+-\\\\d+\"")
            .file(format!("w/.r/t/compact/{one}"), front("a: b"))
            .file(format!("w/.sessions/{SID}.json"), "{\"bucket\":\".r/t\"}")
            .handed(),
        "xAB-12",
    ));
    if cfg!(target_os = "linux") {
        let odd = [b"no\xffutf/r\xe9/t/compact/", one.as_bytes()].concat();
        cases.push(
            prev("0 ")
                .arg("--root")
                .arg(b"@D/no\xffutf")
                .file(odd, front("a: b")),
        );
    }
    same(&stage, &cases);
}

/// A date's digits may be any Unicode digits, as `\d` takes them in a text of characters; the number
/// Perl makes of them ends at the first one outside ASCII, with a warning.
#[test]
fn a_copys_date_in_other_digits_counts_as_in_perl() {
    let stage = Stage::new("digits");
    let c = "w/repo/topic/compact";
    let name = |n: u32| format!("2026-10-21_13-00-0{n}_5e55a001_c{n}-topic.md");
    let mut cases = Vec::new();
    // the date, one just before what it reads as, and one just after
    for (date, before, after) in [
        // \u{660} to \u{669}: 0 to 9
        (
            "2026-12-23T12:34:\u{660}\u{660}Z",
            "2026-12-23T12:33:59Z",
            "2026-12-23T12:34:01Z",
        ),
        (
            "2026-12-23T12:34:3\u{664}Z",
            "2026-12-23T12:34:02Z",
            "2026-12-23T12:34:04Z",
        ),
        (
            "2026-12-23T12:34:\u{664}5Z",
            "2026-12-23T12:33:59Z",
            "2026-12-23T12:34:01Z",
        ),
        (
            "2026-12-23T12:34:00.5\u{669}Z",
            "2026-12-23T12:34:00.4Z",
            "2026-12-23T12:34:00.6Z",
        ),
        (
            "2026-12-23T12:34:00.\u{669}Z",
            "2026-12-23T12:33:59Z",
            "2026-12-23T12:34:00.1Z",
        ),
        (
            "2026-12-23T12:34:00+0\u{663}:3\u{660}",
            "2026-12-23T12:30:59Z",
            "2026-12-23T12:31:01Z",
        ),
        (
            "2026-12-23T12:34:00-\u{ff10}1\u{ff13}0",
            "2026-12-23T12:33:59Z",
            "2026-12-23T12:34:01Z",
        ),
        (
            "202\u{666}-12-23T12:34:00Z",
            "0202-12-23T12:33:59Z",
            "0202-12-23T12:34:01Z",
        ),
        (
            "2026-12-23T12:3\u{664}:00",
            "2026-12-23T12:02:59",
            "2026-12-23T12:03:01",
        ),
        (
            "\"2026-12-23T12:34:\\u0660\u{660}Z\"",
            "2026-12-23T12:33:59Z",
            "2026-12-23T12:34:01Z",
        ),
        // no digits: no date, which is the epoch
        (
            "2026-12-23T12:34:0\u{b2}Z",
            "1969-12-31T23:59:59Z",
            "1970-01-01T00:00:01Z",
        ),
        (
            "2026-12-23T12:34:0\u{663}Z x",
            "1969-12-31T23:59:59Z",
            "1970-01-01T00:00:01Z",
        ),
    ] {
        for (other, newest) in [(before, 1), (after, 2)] {
            let c = prev(&format!("0 @D/{c}/{}\n", name(newest)))
                .file(format!("{c}/{}", name(1)), front(&format!("date: {date}")))
                .file(format!("{c}/{}", name(2)), front(&format!("date: {other}")));
            // a text that is no date is refused before Perl makes a number of it
            let no_date = before.starts_with("1969");
            cases.push(if no_date { c } else { c.warns() });
        }
    }
    same(&stage, &cases);
}

// ------------------------------------------------------------------ the rest

/// The comparison sees a difference: the two helpers answer a word no flag takes differently
/// (tests/contract/cli.json, PF-3).
#[test]
fn a_difference_is_seen() {
    let stage = Stage::new("differs");
    let dir = stage.dir.join("c");
    let why = differs(&stage, &dir, &claimed("0 CLAIMED\n").arg("extra")).unwrap();
    for part in ["exit", "stdout", "stderr", "files"] {
        assert!(why.contains(&format!("{part}\n")), "{part}: {why}");
    }
    let why = differs(&stage, &dir, &claimed("0 TAKEN")).unwrap();
    assert!(why.contains("the case wants"), "{why}");
    assert_eq!(differs(&stage, &dir, &claimed("0 CLAIMED\n")), None);
    // a warning that is named and does not come; the one kind of line that is left out
    let why = differs(&stage, &dir, &claimed("0 CLAIMED\n").warns()).unwrap();
    assert!(why.contains("a warning of Perl's"), "{why}");
    let warning =
        "Argument \"2\\x{664}\" isn't numeric in addition (+) at /x/helper/lib/util.pm line 12.\n";
    assert!(numeric_warning(warning.as_bytes()));
    for other in [
        &warning[1..],
        warning.trim_end(),
        warning.replace(".pm", ".rs").as_str(),
        warning.replace("isn't numeric", "isn't here").as_str(),
        "Use of uninitialized value in addition (+) at /x/helper/lib/util.pm line 12.\n",
    ] {
        assert!(!numeric_warning(other.as_bytes()), "{other}");
    }
}

/// The comparison sees a call that Perl would answer for the native helper.
#[test]
fn a_hand_over_is_seen() {
    let stage = Stage::new("handed");
    let dir = stage.dir.join("c");
    let c = prev("0 none\n").option("ticket_pattern", "\"x\\\\K[A-Z]+\"");
    assert_eq!(differs(&stage, &dir, &c.clone().handed()), None);
    let seen = run(&stage, &dir, &c, Side::Native);
    assert_eq!(seen.code, Some(3));
    assert_eq!(seen.out, b"REFUSED: helper-runtime\n");
}

/// The argument forms the native helper refuses and Perl takes (PF-2, PF-3): each command says so
/// before it writes anything.
#[test]
fn refused_argument_forms_write_nothing() {
    let stage = Stage::new("strict");
    let dir = stage.dir.join("c");
    let turn = turn("", &["open", "--ht", HT]);
    for c in [
        call("", "ident"),
        claimed(""),
        dispatched("", &[]),
        turn,
        state(""),
        prev(""),
    ] {
        for (more, want) in [
            ("--log-dir=", "usage: --log-dir needs a value\n"),
            ("--log-dir=x\n", "usage: an argument ends with a newline\n"),
            ("extra", "usage: unexpected argument extra\n"),
        ] {
            let c = c.clone().arg(more);
            let seen = run(&stage, &dir, &c, Side::Native);
            assert_eq!(seen.code, Some(64), "{c:?}");
            assert_eq!(String::from_utf8_lossy(&seen.err), want, "{c:?}");
            assert!(seen.out.is_empty());
            assert_eq!(seen.left.len(), 2, "{:?}", seen.left);
        }
    }
}

/// Runs the calls at once over one folder; each one's side, exit code and stdout.
fn race(stage: &Stage, dir: &Path, calls: &[(Case, Side)]) -> Vec<(i32, String)> {
    lay(stage, dir, &calls[0].0);
    let started: Vec<_> = calls
        .iter()
        .map(|(c, side)| {
            command(stage, dir, c, *side)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    started
        .into_iter()
        .map(|child| {
            let o = child.wait_with_output().unwrap();
            assert!(
                o.stderr.is_empty(),
                "{}",
                String::from_utf8_lossy(&o.stderr)
            );
            let out = String::from_utf8(o.stdout).unwrap();
            (o.status.code().unwrap(), out)
        })
        .collect()
}

/// Native and Perl calls for one file at once: one makes it, every other one says so, and there is
/// one row, the winner's.
#[test]
fn one_call_wins_among_both_helpers() {
    let stage = Stage::new("race");
    let dir = stage.dir.join("c");
    let channels = ["sessionstart", "prompt.context", "prompt.submit"];
    // the slow start of a Perl process would leave it no chance: it starts first
    let sides = [
        Side::Perl,
        Side::Perl,
        Side::Perl,
        Side::Native,
        Side::Native,
        Side::Native,
    ];
    let rows = |ev: &str| -> Vec<String> {
        let text = std::fs::read_to_string(dir.join(format!("{WATCH}/{SID}.classic.jsonl")));
        let ev = format!("\"ev\":\"{ev}\"");
        let text = text.unwrap();
        text.lines()
            .filter(|l| l.contains(&ev))
            .map(String::from)
            .collect()
    };
    let only = |seen: &[(i32, String)], won: &str, lost: (i32, &str)| -> usize {
        let at: Vec<usize> = (0..seen.len())
            .filter(|&i| seen[i] == (0, won.into()))
            .collect();
        assert_eq!(at.len(), 1, "{seen:?}");
        for (i, s) in seen.iter().enumerate() {
            assert!(i == at[0] || *s == (lost.0, lost.1.into()), "{seen:?}");
        }
        at[0]
    };
    for round in 0..6 {
        // the native calls last or first, so that each side wins some
        let sides: Vec<Side> = if round % 2 == 0 {
            sides.to_vec()
        } else {
            sides.iter().rev().copied().collect()
        };
        let calls: Vec<(Case, Side)> = (0..6)
            .map(|i| {
                let c = call("", "claim").args(&["--nonce", NONCE, "--channel", channels[i % 3]]);
                (c, sides[i])
            })
            .collect();
        let seen = race(&stage, &dir, &calls);
        let file = dir.join(format!("{WATCH}/{SID}/resume-claimed/{NONCE}"));
        let who = std::fs::read_to_string(file).unwrap();
        let who = who.trim_end();
        let won = only(&seen, "CLAIMED\n", (0, &format!("TAKEN {who}\n")));
        assert_eq!(channels[won % 3], who);
        let l = rows("resume_inject");
        assert!(
            l.len() == 1 && l[0].contains(&format!("\"channel\":\"{who}\"")),
            "{l:?}"
        );

        let calls: Vec<(Case, Side)> = (0..6)
            .map(|i| {
                (
                    dispatched(
                        "",
                        &[
                            "--load-id",
                            &format!("l{i}"),
                            "--idle-gap-s",
                            &format!("{i}"),
                        ],
                    ),
                    sides[i],
                )
            })
            .collect();
        let seen = race(&stage, &dir, &calls);
        let won = only(&seen, "ok\n", (3, "REFUSED: nonce-exists\n"));
        let file = dir.join(format!("{WATCH}/{SID}/dispatch/{NONCE}.json"));
        let record = std::fs::read_to_string(file).unwrap();
        assert!(
            record.contains(&format!("\"load_id\":\"l{won}\"")),
            "{record}"
        );
        let l = rows("dispatch");
        assert!(
            l.len() == 1 && l[0].contains(&format!("\"idle_gap_s\":{won},")),
            "{l:?}"
        );

        let calls: Vec<(Case, Side)> = (0..6)
            .map(|i| {
                let c = turn("", &["open", "--ht", HT, "--reason", "cap"]);
                let n = format!("{}", i + 1);
                (c.args(&["--max-calls", &n, "--max-tokens", "9"]), sides[i])
            })
            .collect();
        let seen = race(&stage, &dir, &calls);
        let won = only(&seen, "ok\n", (0, "EXISTS\n")) + 1;
        let record = std::fs::read_to_string(dir.join(ht("json"))).unwrap();
        assert!(
            record.contains(&format!("\"max_calls\":{won},")),
            "{record}"
        );
        let l = rows("handoff_turn_open");
        assert!(
            l.len() == 1 && l[0].contains(&format!("\"max_calls\":{won},")),
            "{l:?}"
        );
    }
}
