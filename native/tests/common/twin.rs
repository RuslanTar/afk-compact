//! Whole calls through both helpers over the same files, for watch_end.rs and cmd_reconcile.rs: a test
//! stage (a plugin copy with the marker), a home and a handoff root `w`, made anew for each side at the
//! same paths; then the exit code, stdout, stderr and every file left, with its mode, must be the same.
//! A file's device and inode, which reconcile.json holds, are written as its path before the compare.
#![allow(dead_code)] // each test file uses its part

use std::ffi::OsString;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const NOW: &str = "2026-10-21T14:05:12.345+03:00";
/// NOW in epoch seconds.
pub const NOW_S: f64 = 1_792_580_712.345;
pub const SID: &str = "0b5e7a10-1111-4222-8333-444455556666";
pub const STARTED: &str = "Tue Oct 20 14:05:12 2026";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Who {
    Perl,
    Native,
}

/// Exit code, stdout, stderr.
pub type Answer = (i32, Vec<u8>, Vec<u8>);
/// Path under the temp folder, mode, bytes (none for a folder).
pub type Left = Vec<(PathBuf, u32, Option<Vec<u8>>)>;
/// Each call's answer, and the files after it.
pub type Ran = Vec<(Answer, Left)>;

/// One call.
#[derive(Clone, Default)]
pub struct Step {
    pub args: Vec<String>,
    pub stdin: Vec<u8>,
    pub env: Vec<(&'static str, OsString)>,
    /// Put at the end of these files (made when missing) before the call.
    pub more: Vec<(String, Vec<u8>)>,
    /// Perl makes this call on both sides: it lays the files for the next one.
    pub perl: bool,
    /// Put after `args`: words that are no text.
    pub last: Vec<OsString>,
    /// Folders set to mode 0700 before the call.
    pub private: Vec<String>,
    /// This process holds the lock (flock) of this file, made when missing, while the call runs.
    pub held: Option<String>,
    /// A shell line that starts the helper as `"$@"`.
    pub shell: Option<&'static str>,
    /// The call goes through the stage's launcher, run by this shell, which starts the side's helper
    /// (`World::launched` first).
    pub launcher: Option<&'static str>,
    /// Put in these files while the helper reads its stdin, before the last byte of it: a stdin longer
    /// than a pipe holds, so the read has begun.
    pub meanwhile: Vec<(String, Vec<u8>)>,
}

/// Files made first, then calls.
#[derive(Clone, Default)]
pub struct Case {
    pub name: String,
    /// Paths under the temp folder; `None` makes a folder.
    pub files: Vec<(String, Option<Vec<u8>>)>,
    pub steps: Vec<Step>,
}

impl Case {
    pub fn new(name: &str) -> Case {
        Case {
            name: name.into(),
            ..Case::default()
        }
    }

    pub fn file(mut self, path: &str, data: impl AsRef<[u8]>) -> Case {
        self.files.retain(|(p, _)| p != path);
        self.files.push((path.into(), Some(data.as_ref().to_vec())));
        self
    }

    pub fn dir(mut self, path: &str) -> Case {
        self.files.push((path.into(), None));
        self
    }

    pub fn step(mut self, s: Step) -> Case {
        self.steps.push(s);
        self
    }
}

pub struct World {
    pub dir: PathBuf,
    /// The nonces a call draws are written `drawn-01`, `drawn-02`, ... in the order of the classic stream's
    /// rows, and a record's hash of the text that was printed as `the text` when it is that.
    pub drawn: bool,
}

fn sha8(b: &[u8]) -> String {
    let mut c = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(b).unwrap();
    let o = c.wait_with_output().unwrap();
    String::from_utf8(o.stdout).unwrap()[..8].to_string()
}

/// `run` with its drawn nonces named; `given`: every byte the case gave.
fn name_drawn(run: &mut Ran, given: &[u8]) {
    const KEY: &[u8] = b"\"nonce\":\"";
    let mut names: Vec<(Vec<u8>, String)> = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    for (answer, left) in run {
        for (_, _, data) in left
            .iter()
            .filter(|f| f.0.to_str().unwrap().ends_with(".classic.jsonl"))
        {
            let data = data.as_deref().unwrap_or(b"");
            for i in 0..data.len() {
                let Some(n) = data[i..].strip_prefix(KEY).and_then(|r| r.get(..8)) else {
                    continue;
                };
                let hex = n.iter().all(|c| c.is_ascii_hexdigit());
                if hex && !names.iter().any(|(k, _)| k == n) && !given.windows(8).any(|w| w == n) {
                    names.push((n.to_vec(), format!("drawn-{:02}", names.len() + 1)));
                }
            }
        }
        if !answer.1.is_empty() {
            texts.push(format!("\"instructions_sha8\":\"{}\"", sha8(&answer.1)));
        }
        for own in &texts {
            for f in left.iter_mut().filter_map(|f| f.2.as_mut()) {
                *f = replace(f, own.as_bytes(), b"\"instructions_sha8\":\"the text\"");
            }
        }
        for (n, name) in &names {
            answer.1 = replace(&answer.1, n, name.as_bytes());
            for (p, _, data) in left.iter_mut() {
                *p = p
                    .to_str()
                    .unwrap()
                    .replace(std::str::from_utf8(n).unwrap(), name)
                    .into();
                if let Some(d) = data {
                    *d = replace(d, n, name.as_bytes());
                }
            }
        }
        left.sort_by(|a, b| a.0.cmp(&b.0));
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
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

fn left(base: &Path, d: &Path, out: &mut Left, ids: &mut Vec<(String, String)>) {
    let Ok(l) = std::fs::read_dir(d) else { return };
    let mut l: Vec<PathBuf> = l.flatten().map(|e| e.path()).collect();
    l.sort();
    for p in l {
        let m = std::fs::symlink_metadata(&p).unwrap();
        let mode = m.permissions().mode() & 0o7777;
        let rel = p.strip_prefix(base).unwrap().to_path_buf();
        // gsd-scan.json's
        let ino = format!("\"ino\":\"<{}>\",", rel.display());
        ids.push((format!("\"ino\":{},", m.ino()), ino));
        // the watcher's offset files'
        let inode = format!("\"inode\":\"<{}>\",", rel.display());
        ids.push((format!("\"inode\":{},", m.ino()), inode));
        ids.push((
            format!("\"{}:{}\"", m.dev(), m.ino()),
            format!("\"<{}>\"", rel.display()),
        ));
        if m.is_dir() {
            out.push((rel, mode, None));
            left(base, &p, out, ids);
        } else {
            let data = std::fs::read(&p).unwrap_or_default();
            out.push((rel, mode, Some(data)));
        }
    }
}

fn replace(data: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let (mut out, mut i) = (Vec::with_capacity(data.len()), 0);
    while i < data.len() {
        if data[i..].starts_with(from) {
            out.extend(to);
            i += from.len();
        } else {
            out.push(data[i]);
            i += 1;
        }
    }
    out
}

/// The keys of the rows that hold a time on the machine's own clock (`sweep`, `measure`, `stop_timing`).
const TIMES: [&[u8]; 7] = [
    b"\"ms\":",
    b"\"start_ms\":",
    b"\"reconcile_ms\":",
    b"\"reconcile_budget_ms\":",
    b"\"gsd_ms\":",
    b"\"watch_ms\":",
    b"\"watch_window_ms\":",
];

/// `data` with each of those times as 0.
fn no_ms(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if let Some(key) = TIMES.iter().find(|k| data[i..].starts_with(k)) {
            let rest = &data[i + key.len()..];
            let n = rest.iter().take_while(|c| c.is_ascii_digit()).count();
            if n > 0 {
                out.extend(*key);
                out.push(b'0');
                i += key.len() + n;
                continue;
            }
        }
        out.push(data[i]);
        i += 1;
    }
    out
}

/// reconcile.json, or the watcher's cache state, with its place in the classic stream counted in the text `no_ms` leaves.
fn off_without_ms(state: &[u8], raw: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(state);
    let cut = text.split_once("\"classic\":{").and_then(|(a, rest)| {
        let (b, rest) = rest.split_once("\"off\":")?;
        let n = rest.bytes().take_while(u8::is_ascii_digit).count();
        let off: usize = rest[..n].parse().ok()?;
        let off = no_ms(raw.get(..off)?).len();
        Some(format!("{a}\"classic\":{{{b}\"off\":{off}{}", &rest[n..]))
    });
    cut.map_or_else(|| state.to_vec(), String::into_bytes)
}

/// An offsets file with the size in its `watch_mb` as 0.
fn without_size(state: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(state);
    let cut = text.split_once("\"watch_mb\":{\"mb\":").map(|(a, rest)| {
        let end = rest.find([',', '}']).unwrap_or(0);
        format!("{a}\"watch_mb\":{{\"mb\":0{}", &rest[end..])
    });
    cut.map_or_else(|| state.to_vec(), String::into_bytes)
}

impl World {
    pub fn new(tag: &str) -> World {
        let dir = crate::common::fresh_dir(tag);
        let w = World {
            dir: std::fs::canonicalize(&dir).unwrap(),
            drawn: false,
        };
        copy(&repo().join("plugin"), &w.stage());
        for mark in [".store-test-stage", ".test-consent-home"] {
            std::fs::write(w.stage().join(mark), b"").unwrap();
        }
        w
    }

    pub fn stage(&self) -> PathBuf {
        self.dir.join("stage")
    }

    /// The stage's launcher under the plugin's name.
    fn launcher(&self) -> PathBuf {
        let l = std::fs::read_dir(self.stage().join("scripts")).unwrap();
        let mut l = l.flatten().map(|e| e.path());
        l.find(|p| p.to_str().unwrap().ends_with("-store")).unwrap()
    }

    /// The stage's launcher finds this build as its native helper, and its watchdog waits for a busy
    /// machine.
    pub fn launched(self) -> World {
        let native = self.stage().join("scripts/native");
        std::fs::create_dir_all(&native).unwrap();
        let _ = std::fs::remove_file(native.join("store"));
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_store"), native.join("store")).unwrap();
        std::fs::write(native.join("MANIFEST"), "* exe store\n").unwrap();
        let mut text = std::fs::read_to_string(self.launcher()).unwrap();
        for s in ["1.7", "2.7", "4.7", "7.7", "14.7"] {
            text = text.replace(&format!("store_wd={s} ;;"), "store_wd=99.7 ;;");
        }
        assert!(text.matches("store_wd=99.7").count() > 5);
        std::fs::write(self.launcher(), text).unwrap();
        self
    }

    pub fn at(&self, p: &str) -> String {
        self.dir.join(p).to_str().unwrap().to_string()
    }

    fn call(&self, who: Who, s: &Step) -> Answer {
        for (p, data) in &s.more {
            let p = self.dir.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            let mut o = std::fs::OpenOptions::new();
            let mut f = o.create(true).append(true).open(p).unwrap();
            f.write_all(data).unwrap();
        }
        for p in &s.private {
            let mode = std::fs::Permissions::from_mode(0o700);
            std::fs::set_permissions(self.dir.join(p), mode).unwrap();
        }
        let _held = s.held.as_ref().map(|p| {
            let p = self.dir.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            let mut o = std::fs::OpenOptions::new();
            let f = o.create(true).append(true).open(p).unwrap();
            f.lock().unwrap();
            f
        });
        let who = if s.perl { Who::Perl } else { who };
        let mut c = match (who, s.launcher) {
            (_, Some(sh)) => {
                let mut c = Command::new(sh);
                c.arg(self.launcher());
                c
            }
            (Who::Native, None) => Command::new(env!("CARGO_BIN_EXE_store")),
            (Who::Perl, None) => {
                let mut c = Command::new("perl");
                c.arg(self.stage().join("helper/main.pl"));
                c
            }
        };
        if let Some(line) = s.shell {
            let mut by = Command::new("/bin/sh");
            by.args(["-c", line, "sh"]).arg(c.get_program());
            by.args(c.get_args());
            c = by;
        }
        let mut child = c
            .args(&s.args)
            .args(&s.last)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.dir.join("home"))
            .env("TZ", "Europe/Berlin")
            .env("STORE_PLUGIN_ROOT", self.stage())
            .env("STORE_TEST_MODE", "1")
            .env("STORE_TEST_NOW", NOW)
            .env(
                "STORE_TEST_CLAUDE_PID",
                format!("{}:{STARTED}", std::process::id()),
            )
            // with STORE_HELPER=perl a hand-over to Perl is refused, so it shows as a difference
            .envs((who == Who::Native).then_some(("STORE_HELPER", "perl")))
            .envs(s.launcher.map(|_| {
                let one = if who == Who::Perl { "perl" } else { "native" };
                ("STORE_HELPER", one)
            }))
            .envs(s.env.iter().map(|(k, v)| (k, v)))
            .current_dir(&self.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // a child that ends without reading it closes the pipe
        let mut stdin = child.stdin.take().unwrap();
        let mut rest = &s.stdin[..];
        if !s.meanwhile.is_empty() {
            assert!(rest.len() > 200_000);
            let (first, last) = rest.split_at(rest.len() - 1);
            stdin.write_all(first).unwrap();
            for (p, data) in &s.meanwhile {
                std::fs::write(self.dir.join(p), data).unwrap();
            }
            rest = last;
        }
        let _ = stdin.write_all(rest);
        drop(stdin);
        let o = child.wait_with_output().unwrap();
        (o.status.code().unwrap_or(-1), o.stdout, o.stderr)
    }

    /// Every file under `home`, `w` and `x`.
    pub fn files(&self) -> Left {
        let (mut files, mut ids) = (Vec::new(), Vec::new());
        for d in ["home", "w", "x"] {
            left(&self.dir, &self.dir.join(d), &mut files, &mut ids);
        }
        // the classic streams as they are, by path
        let is = |p: &Path, end: &str| p.to_str().is_some_and(|p| p.ends_with(end));
        let raw: Vec<(PathBuf, Vec<u8>)> = files
            .iter()
            .filter(|(p, _, _)| is(p, ".classic.jsonl"))
            .filter_map(|(p, _, d)| Some((p.clone(), d.clone()?)))
            .collect();
        for (p, _, data) in &mut files {
            if let Some(d) = data.as_mut().filter(|_| is(p, ".jsonl")) {
                *d = no_ms(d);
            }
            let cache = is(p, "/watch-cache/state.json");
            let offsets = is(p, ".jsonl.off");
            let of = p.ancestors().nth(if cache || offsets { 2 } else { 1 });
            let stream = of.map(|d| d.with_extension("classic.jsonl"));
            let stream = raw.iter().find(|(r, _)| Some(r) == stream.as_ref());
            if let (Some(d), Some((_, raw)), true) =
                (data.as_mut(), stream, cache || is(p, "/reconcile.json"))
            {
                *d = off_without_ms(d, raw);
            }
            // the size of the session's files counts the digits of a Stop's own times
            let timed = stream.is_some_and(|(_, raw)| raw.windows(11).any(|w| w == b"stop_timing"));
            if let Some(d) = data.as_mut().filter(|_| offsets && timed) {
                *d = without_size(d);
            }
            if let Some(d) = data
                .as_mut()
                .filter(|d| d.windows(4).any(|w| w == b"\"ino"))
            {
                for (id, name) in &ids {
                    *d = replace(d, id.as_bytes(), name.as_bytes());
                }
            }
        }
        files
    }

    fn start(&self, c: &Case) {
        for d in ["home", "w", "x"] {
            let _ = std::fs::remove_dir_all(self.dir.join(d));
        }
        std::fs::create_dir_all(self.dir.join("home")).unwrap();
        for (p, data) in &c.files {
            let p = self.dir.join(p);
            match data {
                None => std::fs::create_dir_all(p).unwrap(),
                Some(d) => {
                    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                    std::fs::write(&p, d).unwrap();
                    // one time for all: an evidence list or row names it
                    let own = p.starts_with(self.dir.join("x"));
                    let at = if own { NOW_S as u64 } else { 1_792_000_000 };
                    let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(at);
                    let f = std::fs::File::options().write(true).open(&p).unwrap();
                    f.set_modified(at).unwrap();
                }
            }
        }
    }

    /// The case on one side: each call's answer and the files after it.
    pub fn run(&self, who: Who, c: &Case) -> Ran {
        self.start(c);
        let one = |s: &Step| (self.call(who, s), self.files());
        let mut ran: Ran = c.steps.iter().map(one).collect();
        if self.drawn {
            let mut given: Vec<u8> = Vec::new();
            for (p, data) in &c.files {
                given.extend(p.bytes().chain(data.iter().flatten().copied()));
            }
            c.steps.iter().for_each(|s| given.extend(&s.stdin));
            name_drawn(&mut ran, &given);
        }
        ran
    }

    /// One call over the files as they are: its answer and the files after it.
    pub fn step(&self, who: Who, s: &Step) -> (Answer, Left) {
        (self.call(who, s), self.files())
    }

    /// One call's answer alone.
    pub fn answer(&self, who: Who, s: &Step) -> Answer {
        self.call(who, s)
    }

    /// Every case must be the same on both sides; what Perl does in each.
    pub fn same(&self, all: &[Case]) -> Vec<Ran> {
        let one = |c: &Case| (self.run(Who::Perl, c), self.run(Who::Native, c));
        all_same(all, one)
    }
}

/// Runs `one` for each case (Perl's side first) and fails with the cases that differ.
pub fn all_same(all: &[Case], one: impl Fn(&Case) -> (Ran, Ran)) -> Vec<Ran> {
    let (mut bad, mut out) = (Vec::new(), Vec::new());
    for c in all {
        let (p, n) = one(c);
        bad.extend(first_difference(&n, &p).map(|d| format!("{}: {d}", c.name)));
        out.push(p);
    }
    assert!(
        bad.is_empty(),
        "{} of {} cases differ\n{}",
        bad.len(),
        all.len(),
        bad[..bad.len().min(8)].join("\n")
    );
    out
}

/// The first call that is not the same: its answer, else the files after it.
pub fn first_difference(n: &Ran, p: &Ran) -> Option<String> {
    let mut steps = n.iter().zip(p).enumerate();
    steps.find_map(|(i, (n, p))| Some(format!("step {i}: {}", differs(n, p)?)))
}

/// Both texts around their first difference.
fn around(n: &[u8], p: &[u8]) -> String {
    let at = n.iter().zip(p).take_while(|(a, b)| a == b).count();
    let cut = |s: &[u8]| {
        let (from, to) = (at.saturating_sub(200), (at + 300).min(s.len()));
        String::from_utf8_lossy(&s[from..to]).into_owned()
    };
    format!("\n    native ..{:?}\n    perl   ..{:?}", cut(n), cut(p))
}

fn differs(n: &(Answer, Left), p: &(Answer, Left)) -> Option<String> {
    if n.0 != p.0 {
        let show = |a: &Answer| format!("{} {} {}", a.0, a.1.escape_ascii(), a.2.escape_ascii());
        let (a, b) = (show(&n.0), show(&p.0));
        return Some(format!("\n    native {a}\n    perl   {b}"));
    }
    let only = |a: &Left, b: &Left| -> Vec<String> {
        a.iter()
            .filter(|(p, m, _)| !b.iter().any(|(q, n, _)| p == q && m == n))
            .map(|(p, m, _)| format!("{} {m:o}", p.display()))
            .collect()
    };
    let (a, b) = (only(&n.1, &p.1), only(&p.1, &n.1));
    if !a.is_empty() || !b.is_empty() {
        return Some(format!(
            "files\n    native only {a:?}\n    perl only   {b:?}"
        ));
    }
    let bad = n.1.iter().zip(&p.1).find(|(a, b)| a.2 != b.2)?;
    let get = |f: &(PathBuf, u32, Option<Vec<u8>>)| f.2.clone().unwrap_or_default();
    let text = around(&get(bad.0), &get(bad.1));
    Some(format!("{}{text}", bad.0.0.display()))
}

/// The text of the file whose path ends so, among those left; empty when there is none.
pub fn text(l: &Left, end: &str) -> String {
    let f = l
        .iter()
        .find(|(p, _, _)| p.to_str().unwrap().ends_with(end));
    let data = f.and_then(|(_, _, b)| b.as_deref()).unwrap_or(b"");
    String::from_utf8_lossy(data).into_owned()
}
