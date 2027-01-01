//! Whole calls of one command through each helper's main, the same files made anew before each side:
//! stdout, stderr, the exit code and every file left with its mode must be the same. For the commands
//! whose rows hold how long a step took: those numbers are masked.

#![allow(dead_code)] // each test file uses its part

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const NOW: &str = "2026-10-26T14:05:12+03:00";
pub const SID: &str = "0b5e7a10-1111-4222-8333-444455556666";
const STARTED: &str = "Tue Oct 20 14:05:12 2026";

pub fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

/// One scenario: files (paths under the world's folder; `$W` in a text file is that folder,
/// `$B` the plugin's name), then
/// calls made one after the other.
#[derive(Clone, Default)]
pub struct Scenario {
    pub name: &'static str,
    pub files: Vec<(&'static str, Vec<u8>)>,
    pub env: Vec<(&'static str, &'static str)>,
    pub calls: Vec<Vec<Vec<u8>>>,
}

impl Scenario {
    /// The plugin's options in the settings file, JSON members.
    pub fn options(mut self, members: &str) -> Scenario {
        let json = format!(r#"{{"pluginConfigs":{{"$B@m":{{"options":{{{members}}}}}}}}}"#);
        self.files.push(("home/.claude/settings.json", json.into()));
        self
    }

    pub fn queue(self, program: &str) -> Scenario {
        self.options(&format!(r#""queue_cmd":"$W/keep/{program}""#))
    }
}

/// The first `n` hex digits of a text's sha256.
pub fn sha(text: &str, n: usize) -> String {
    let o = Command::new("perl")
        .args([
            "-MDigest::SHA=sha256_hex",
            "-e",
            "print sha256_hex($ARGV[0])",
        ])
        .arg(text)
        .output()
        .unwrap();
    String::from_utf8(o.stdout).unwrap()[..n].to_string()
}

/// A temp folder: `stage` (a plugin copy with the test marks), `keep` (made once: programs, git
/// repositories), and `home`, `w`, `x`, emptied before each side.
pub struct World {
    pub dir: PathBuf,
    brand: String,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (p, q) = (e.path(), to.join(e.file_name()));
        if p.is_dir() {
            copy(&p, &q);
        } else {
            std::fs::copy(&p, &q).unwrap();
        }
    }
}

fn left(d: &Path, out: &mut Vec<(PathBuf, u32, Vec<u8>)>) {
    let Ok(l) = std::fs::read_dir(d) else { return };
    let mut l: Vec<PathBuf> = l.flatten().map(|e| e.path()).collect();
    l.sort();
    for p in l {
        let mode = std::fs::symlink_metadata(&p).unwrap().mode() & 0o7777;
        if p.is_dir() && !p.is_symlink() {
            out.push((p.clone(), mode, Vec::new()));
            left(&p, out);
        } else {
            out.push((p.clone(), mode, std::fs::read(&p).unwrap_or_default()));
        }
    }
}

/// The numbers after these keys: how long a step took, and what a file made anew is known by.
fn mask(b: &[u8]) -> Vec<u8> {
    const KEYS: [&str; 3] = ["\"ms\":", "\"ino\":", "\"elapsed_ms\":"];
    // a checkpoint's steps: times in this object only (its row has an `inventory` count too)
    const STEPS: &[u8] = b"\"checkpoint_ms\":{";
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        out.push(b[i]);
        i += 1;
        let steps = || {
            let open = out.windows(STEPS.len()).rposition(|w| w == STEPS);
            open.is_some_and(|at| !out[at..].contains(&b'}'))
        };
        if b[i - 1] == b':' && (KEYS.iter().any(|k| out.ends_with(k.as_bytes())) || steps()) {
            let digits = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 {
                out.push(b'N');
            }
            i += digits;
        }
        // where Perl kept a list or an object it prints as text: HASH(0x7c77318120)
        if out.ends_with(b"HASH(0x") || out.ends_with(b"ARRAY(0x") {
            i += b[i..].iter().take_while(|c| c.is_ascii_hexdigit()).count();
        }
    }
    out
}

type Ran = Vec<(String, Vec<(PathBuf, u32, Vec<u8>)>)>;

impl World {
    pub fn new(tag: &str) -> World {
        let dir = super::fresh_dir(tag);
        let manifest = repo().join("plugin/.claude-plugin/plugin.json");
        let manifest = std::fs::read_to_string(manifest).unwrap();
        let name = &manifest[manifest.find("\"name\"").unwrap() + 6..];
        let w = World {
            dir: std::fs::canonicalize(&dir).unwrap(),
            brand: name.split('"').nth(1).unwrap().to_string(),
        };
        copy(&repo().join("plugin"), &w.dir.join("stage"));
        for mark in [".store-test-stage", ".test-consent-home"] {
            w.put(&format!("stage/{mark}"), b"");
        }
        w
    }

    pub fn put(&self, path: &str, data: &[u8]) {
        let p = self.dir.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, self.fill(data)).unwrap();
        // the sweep writes a file's time down, and both sides get a file made anew
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_792_900_000);
        let f = std::fs::File::options().write(true).open(&p).unwrap();
        f.set_modified(at).unwrap();
    }

    /// `$W` as this folder; a text that is no UTF-8 stays as it is.
    fn fill(&self, data: &[u8]) -> Vec<u8> {
        match std::str::from_utf8(data) {
            Ok(t) => {
                let t = t.replace("$W", self.dir.to_str().unwrap());
                t.replace("$B", &self.brand).into_bytes()
            }
            Err(_) => data.to_vec(),
        }
    }

    /// An executable script under `keep`.
    pub fn program(&self, name: &str, script: &str) {
        let at = format!("keep/{name}");
        self.put(&at, script.as_bytes());
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(self.dir.join(at), mode).unwrap();
    }

    /// A git repository under `keep` with one commit of these files.
    pub fn repository(&self, name: &str, branch: &str, files: &[(&str, &str)]) {
        for (p, t) in files {
            self.put(&format!("keep/{name}/{p}"), t.as_bytes());
        }
        let at = self.dir.join("keep").join(name);
        for args in [
            &["init", "-q", "-b", branch][..],
            &["add", "-A"],
            &["commit", "-q", "-m", "seed"],
        ] {
            let o = Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@example.org"])
                .args(args)
                .current_dir(&at)
                .env("HOME", &self.dir)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .output()
                .unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        }
    }

    fn start(&self, s: &Scenario) {
        for d in ["home", "w", "x"] {
            let _ = std::fs::remove_dir_all(self.dir.join(d));
        }
        std::fs::create_dir_all(self.dir.join("home")).unwrap();
        for (p, data) in &s.files {
            self.put(p, data);
        }
    }

    fn run(&self, native: bool, s: &Scenario) -> Ran {
        self.start(s);
        s.calls.iter().map(|c| self.call(native, s, c)).collect()
    }

    fn call(
        &self,
        native: bool,
        s: &Scenario,
        args: &[Vec<u8>],
    ) -> (String, Vec<(PathBuf, u32, Vec<u8>)>) {
        let words: Vec<OsString> = if native {
            vec![env!("CARGO_BIN_EXE_store").into()]
        } else {
            vec!["perl".into(), self.dir.join("stage/helper/main.pl").into()]
        };
        let args = args.iter().map(|a| self.fill(a));
        let mut c = Command::new(&words[0]);
        c.args(&words[1..])
            .args(args.map(|a| OsStr::from_bytes(&a).to_os_string()))
            .env_clear()
            .env("PATH", "/usr/bin:/bin:/usr/local/bin:/opt/homebrew/bin")
            .env("HOME", self.dir.join("home"))
            .env("TZ", "Etc/GMT-3")
            .env("STORE_PLUGIN_ROOT", self.dir.join("stage"))
            .env("STORE_TEST_MODE", "1")
            .env("STORE_TEST_NOW", NOW)
            .env("STORE_TEST_MACHINE_ID", "0123456789abcdef")
            .env(
                "STORE_TEST_CLAUDE_PID",
                format!("{}:{STARTED}", std::process::id()),
            )
            // with STORE_HELPER=perl a hand-over to Perl is refused, so it shows as a difference
            .envs(native.then_some(("STORE_HELPER", "perl")))
            .envs(
                s.env
                    .iter()
                    .map(|(k, v)| (k, self.fill(v.as_bytes())))
                    .map(|(k, v)| (k, OsStr::from_bytes(&v).to_os_string())),
            )
            .current_dir(&self.dir)
            .stdin(Stdio::null());
        let o = c.output().unwrap();
        // Perl's own warning on a damaged file is no part of the answer (native/README.md)
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        let own = |l: &str| {
            l.starts_with("Use of uninitialized value")
                || l.starts_with("Argument \"") && l.contains("\" isn't numeric in ")
        };
        let told = |l: &&str| native || !own(l);
        let err: String = err.split_inclusive('\n').filter(told).collect();
        // nor is the place in its own files that Perl puts after an error's text
        let err = match err.find(&format!(" at {}/helper/", self.dir.join("stage").display())) {
            Some(at) if !native => format!("{}\n", &err[..at]),
            _ => err,
        };
        let answer = format!(
            "exit {:?}\nstdout {}\nstderr {}",
            o.status.code(),
            mask(&o.stdout).escape_ascii(),
            mask(err.as_bytes()).escape_ascii()
        );
        let mut files = Vec::new();
        for d in ["home", "w", "x"] {
            left(&self.dir.join(d), &mut files);
        }
        let files = files.into_iter().map(|(p, m, b)| (p, m, mask(&b)));
        (answer, files.collect())
    }

    /// Every scenario is the same on both sides; Perl's answers, all of them in one text each.
    pub fn same(&self, all: &[Scenario]) -> Vec<String> {
        let mut bad = Vec::new();
        let mut out = Vec::new();
        for s in all {
            // on a busy machine git or the scan can run into the command's own time limit on one side
            // alone: such a pair says nothing, and is run again
            let late = |r: &Ran| {
                r.iter()
                    .any(|(a, _)| a.contains("(timeout)") || a.contains("out of time"))
            };
            let mut tries = 0;
            let (p, found) = loop {
                let p = self.run(false, s);
                let n = self.run(true, s);
                let mut pairs = n.iter().zip(&p).enumerate();
                let found = pairs.find_map(|(i, (n, p))| Some((i, differs(n, p)?)));
                tries += 1;
                if found.is_none() || tries == 8 || late(&p) == late(&n) {
                    break (p, found);
                }
            };
            if let Some((i, d)) = found {
                bad.push(format!("{} call {i}: {d}", s.name));
            }
            let text = p.iter().map(|(a, files)| {
                let files = files
                    .iter()
                    .map(|(p, _, b)| format!("\n{}: {}", p.display(), String::from_utf8_lossy(b)));
                format!("{a}{}\n", files.collect::<String>())
            });
            out.push(text.collect());
        }
        let first = bad[..bad.len().min(6)].join("\n");
        assert!(
            bad.is_empty(),
            "{} of {} scenarios differ\n{first}",
            bad.len(),
            all.len()
        );
        out
    }
}

fn around(n: &[u8], p: &[u8]) -> String {
    let at = n.iter().zip(p).take_while(|(a, b)| a == b).count();
    let cut = |s: &[u8]| {
        let to = (at + 200).min(s.len());
        String::from_utf8_lossy(&s[at.saturating_sub(200).min(to)..to]).into_owned()
    };
    format!("\n    native ..{:?}\n    perl   ..{:?}", cut(n), cut(p))
}

type One = (String, Vec<(PathBuf, u32, Vec<u8>)>);

pub fn differs(n: &One, p: &One) -> Option<String> {
    if n.0 != p.0 {
        return Some(around(n.0.as_bytes(), p.0.as_bytes()));
    }
    let names =
        |o: &One| -> Vec<(PathBuf, u32)> { o.1.iter().map(|(p, m, _)| (p.clone(), *m)).collect() };
    let (a, b) = (names(n), names(p));
    if a != b {
        let only = |x: &[(PathBuf, u32)], y: &[(PathBuf, u32)]| -> Vec<(PathBuf, u32)> {
            x.iter().filter(|e| !y.contains(e)).cloned().collect()
        };
        return Some(format!(
            "files\n    native only {:?}\n    perl only   {:?}",
            only(&a, &b),
            only(&b, &a)
        ));
    }
    let (x, y) = n.1.iter().zip(&p.1).find(|(x, y)| x.2 != y.2)?;
    Some(format!("{}{}", x.0.display(), around(&x.2, &y.2)))
}

/// Words as a call's arguments.
pub fn words(l: &[&str]) -> Vec<Vec<u8>> {
    l.iter().map(|w| w.as_bytes().to_vec()).collect()
}

/// A session that drives GSD work, waits on an agent, and cites temp files of the world.
pub const TRANSCRIPT: &str = concat!(
    r#"{"cwd":"$W/keep/repo","isSidechain":false,"message":{"role":"user","content":"<command-message>gsd-autonomous</command-message>\n<command-name>/gsd-autonomous</command-name>\n<command-args>--ws workstream-a --to 4</command-args>"},"origin":{"kind":"human"},"timestamp":"2026-10-26T10:00:00.000Z","type":"user","uuid":"a1"}"#,
    "\n",
    r#"{"cwd":"$W/keep/repo","isSidechain":false,"message":{"role":"assistant","id":"m1","stop_reason":"tool_use","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"cat $W/x/tmp/out.txt $W/x/tmp/secret.log $W/x/tmp/gone.txt; gsd_run state begin-phase 2 --ws workstream-a"}}]},"timestamp":"2026-10-26T10:01:00.000Z","type":"assistant","uuid":"a2"}"#,
    "\n",
    r#"{"cwd":"$W/keep/repo","isSidechain":false,"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"saved to $W/x/tmp/out.txt and $W/x/tmp/secret.log"}]},"timestamp":"2026-10-26T10:02:00.000Z","type":"user","uuid":"a3"}"#,
    "\n"
);

/// Files for a session with something in every part of the block.
pub fn full() -> Vec<(&'static str, Vec<u8>)> {
    let key = ["AKIA", "IOSFODNN7", "EXAMPLQ"].concat();
    vec![
        ("x/t.jsonl", TRANSCRIPT.into()),
        ("x/tmp/out.txt", b"result: 42\n".to_vec()),
        ("x/tmp/secret.log", format!("a line\nkey {key} here\n").into_bytes()),
        (
            "w/watch/0b5e7a10-1111-4222-8333-444455556666/bg/slot-1.json",
            r#"{"v":1,"ts":"2026-10-26T14:00:00.000+03:00","seq":2,"tasks":[{"id":"b1","type":"shell","status":"running","output_path":"$W/x/tmp/out.txt"},{"id":"a\u00e9","type":"subagent","status":"completed","output_path":"$W/x/none"},{"id":"c1","type":"monitor","status":"Pending","output_path":null}],"crons":["cr1"]}"#.into(),
        ),
        ("w/watch/0b5e7a10-1111-4222-8333-444455556666/bg/slot-0.json", br#"{"seq":1,"tasks":[]}"#.to_vec()),
        ("w/watch/0b5e7a10-1111-4222-8333-444455556666/bg/slot-7.json", b"{broken".to_vec()),
    ]
}

/// Values of the wrong kind where a list of objects belongs, and those Perl takes for an empty one.
pub const ODD_LISTS: [&str; 18] = [
    "{}",
    r#"{"a":1}"#,
    r#""x""#,
    "5",
    "true",
    "[5]",
    r#"["x"]"#,
    r#"[""]"#,
    "[[1]]",
    "[true]",
    "[null]",
    "[{}]",
    r#"[{"id":"a","status":"running"},7]"#,
    "null",
    "false",
    "0",
    r#""""#,
    r#""0""#,
];

/// The world's repositories and queue programs.
pub fn furnished(tag: &str) -> World {
    let w = World::new(tag);
    let state = "---\nstatus: executing\ncurrent_phase: 2\nstopped_at: \"Plan 2.3 \u{e9}\"\n---\n";
    w.repository(
        "repo",
        "main",
        &[
            ("a.txt", "x\n"),
            (".planning/STATE.md", state),
            (".planning/workstreams/workstream-a/STATE.md", state),
        ],
    );
    // (another size: git looks at size and time first, and every file here has one time)
    w.put("keep/repo/a.txt", b"changed\n");
    for i in 0..23 {
        w.put(&format!("keep/repo/new-{i:02}\u{e9}.txt"), b"n\n");
    }
    w.repository("caf\u{e9}", "feature/\u{e9}t\u{e9}", &[("b.txt", "x\n")]);
    std::fs::create_dir_all(w.dir.join("keep/plain")).unwrap();
    let reply = |name: &str, code: i32, body: &str| {
        w.program(
            name,
            &format!("#!/bin/sh\ncat <<'EOF'\n{body}\nEOF\nexit {code}\n"),
        );
    };
    let ok = |rest: &str| format!(r#"{{"schema":"queue-stub/v1",{rest}}}"#);
    reply(
        "q-open",
        0,
        &ok(
            r#""lane":"lane:repo/main","open":2,"items":["i/1",{"id":"i2"},{"x":1},7],"label":"caf\u00e9","commands":["add",null,["x"],3]"#,
        ),
    );
    reply(
        "q-many",
        0,
        &ok(r#""lane":"auto:x","pending":["1","2","3","4","5","6","7","8","9","bad id"]"#),
    );
    reply("q-none", 0, &ok(r#""lane":"lane:a/b","open":0"#));
    reply("q-auto", 0, &ok(r#""lane":"auto:x","open":0"#));
    reply("q-nolane", 0, &ok(r#""lane":null"#));
    reply("q-preview", 0, &ok(r#""lane":"lane:a","minted":true"#));
    reply("q-text", 0, "hello");
    reply("q-untagged", 0, r#"{"lane":"lane:a"}"#);
    reply(
        "q-schema",
        0,
        r#"{"schema":["queue-stub/v1"],"lane":"lane:a"}"#,
    );
    reply("q-exit", 3, "x");
    w.put("keep/q-plain", b"no program");
    w
}
