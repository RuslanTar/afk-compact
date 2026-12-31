//! Whole calls of a command through both helpers (cmd_auto.rs, cmd_cache.rs, cmd_settings.rs): the
//! same arguments, stdin, files and environment on a test stage (a plugin copy with the marker), then
//! stdout, stderr, the exit code and every file left, with its mode, must be the same after each
//! call. Perl's warnings about its own code (`... at <stage>/helper/<file> line N.`) are left out.
#![allow(dead_code)] // each test file uses its part

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const SID: &str = "0b5e7a10-1111-4222-8333-444455556666";
/// The test clock (STORE_TEST_NOW).
pub const NOW: &str = "2026-10-21T14:05:12.345+03:00";
pub const NOW_S: i64 = 1_792_580_712;

pub fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Who {
    Perl,
    Native,
}

/// What happens in a scenario, one after the other. `$D` in a word, a file's text, a stdin or a variable
/// is the scenario's own folder.
#[derive(Clone, Debug)]
pub enum Step {
    /// A call: its words, its stdin, variables of its own (`-unset-` takes one away).
    Call(Vec<Vec<u8>>, Vec<u8>, Vec<(String, String)>),
    /// A file written (its folders made), with its mode.
    File(String, Vec<u8>, u32),
    /// More at a file's end.
    More(String, Vec<u8>),
    Dir(String, u32),
    Link(String, String),
    /// A second name (a hard link) of a file.
    Hard(String, String),
    /// A file's times set this many seconds back.
    Old(String, u64),
}

pub fn call(words: &[&str]) -> Step {
    call_in(words, b"")
}

pub fn call_in(words: &[&str], stdin: &[u8]) -> Step {
    let words = words.iter().map(|w| w.as_bytes().to_vec()).collect();
    Step::Call(words, stdin.to_vec(), Vec::new())
}

pub fn call_env(words: &[&str], stdin: &[u8], env: &[(&str, &str)]) -> Step {
    let words = words.iter().map(|w| w.as_bytes().to_vec()).collect();
    let env = env
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    Step::Call(words, stdin.to_vec(), env)
}

pub fn file(path: &str, data: impl AsRef<[u8]>) -> Step {
    Step::File(path.into(), data.as_ref().to_vec(), 0o600)
}

/// Exit code, stdout, stderr.
pub type Answer = (i32, Vec<u8>, Vec<u8>);
/// Path, mode, bytes (none for a folder; a link's target).
pub type Left = Vec<(PathBuf, u32, Option<Vec<u8>>)>;
pub type Ran = Vec<(Answer, Left)>;
pub type Scenario = (String, Vec<Step>);

pub struct World {
    dir: PathBuf,
    /// A call the native helper hands to Perl is made again with the hand-over allowed, and counted;
    /// else it is a difference (it is refused, exit 3).
    pub to_perl: Option<AtomicUsize>,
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

fn left(d: &Path, out: &mut Left) {
    let Ok(l) = std::fs::read_dir(d) else { return };
    let mut l: Vec<PathBuf> = l.flatten().map(|e| e.path()).collect();
    l.sort();
    for p in l {
        let mode = std::fs::symlink_metadata(&p).unwrap().mode() & 0o7777;
        if p.is_symlink() {
            let to = std::fs::read_link(&p).unwrap();
            out.push((p.clone(), 0, Some(to.as_os_str().as_bytes().to_vec())));
        } else if p.is_dir() {
            out.push((p.clone(), mode, None));
            left(&p, out);
        } else {
            out.push((p.clone(), mode, Some(std::fs::read(&p).unwrap_or_default())));
        }
    }
}

/// Folders without a mode of their own can be removed too.
fn wipe(d: &Path) {
    if d.is_dir() && !d.is_symlink() {
        let _ = std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700));
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            if e.path().is_dir() && !e.path().is_symlink() {
                wipe(&e.path());
            }
        }
        std::fs::remove_dir_all(d).unwrap();
    }
}

impl World {
    pub fn new(tag: &str) -> World {
        let dir = super::fresh_dir(&format!("twin-{tag}"));
        let w = World {
            dir: std::fs::canonicalize(&dir).unwrap(),
            to_perl: None,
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

    pub fn brand(&self) -> String {
        let m = std::fs::read_to_string(self.stage().join(".claude-plugin/plugin.json")).unwrap();
        let rest = &m[m.find("\"name\"").unwrap() + 6..];
        rest.split('"').nth(1).unwrap().to_string()
    }

    /// Perl's stderr without its warnings about its own code.
    fn own_lines(&self, err: &[u8]) -> Vec<u8> {
        let at = format!(" at {}/helper/", self.stage().display());
        let warning = |l: &&[u8]| {
            let l = String::from_utf8_lossy(l);
            l.contains(&at) && l.trim_end().ends_with('.') && l.contains(" line ")
        };
        let lines = err.split_inclusive(|c| *c == b'\n');
        lines.filter(|l| !warning(l)).flatten().copied().collect()
    }

    fn answer(&self, who: Who, d: &Path, step: &Step) -> Option<Answer> {
        let a = self.answer_with(who, d, step, false)?;
        match &self.to_perl {
            Some(n) if who == Who::Native && a.1.starts_with(b"REFUSED: ") => {
                n.fetch_add(1, Ordering::Relaxed);
                self.answer_with(who, d, step, true)
            }
            _ => Some(a),
        }
    }

    fn answer_with(&self, who: Who, d: &Path, step: &Step, over: bool) -> Option<Answer> {
        let own = d.to_str().unwrap();
        let word = |b: &[u8]| match std::str::from_utf8(b) {
            Ok(s) => OsString::from(s.replace("$D", own)),
            Err(_) => OsStr::from_bytes(b).to_os_string(),
        };
        let filled = |b: &[u8]| match std::str::from_utf8(b) {
            Ok(s) => s.replace("$D", own).into_bytes(),
            Err(_) => b.to_vec(),
        };
        let (args, stdin, env) = match step {
            Step::Call(a, s, e) => (a, s, e),
            Step::File(p, data, mode) => {
                let p = d.join(p);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                let _ = std::fs::remove_file(&p);
                std::fs::write(&p, filled(data)).unwrap();
                std::fs::set_permissions(&p, std::fs::Permissions::from_mode(*mode)).unwrap();
                return None;
            }
            Step::More(p, data) => {
                let mut o = std::fs::OpenOptions::new();
                let mut f = o.append(true).create(true).open(d.join(p)).unwrap();
                f.write_all(data).unwrap();
                return None;
            }
            Step::Dir(p, mode) => {
                let p = d.join(p);
                std::fs::create_dir_all(&p).unwrap();
                std::fs::set_permissions(&p, std::fs::Permissions::from_mode(*mode)).unwrap();
                return None;
            }
            Step::Link(p, to) => {
                let p = d.join(p);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                let _ = std::fs::remove_file(&p);
                std::os::unix::fs::symlink(to.replace("$D", own), p).unwrap();
                return None;
            }
            Step::Hard(p, to) => {
                std::fs::hard_link(d.join(to), d.join(p)).unwrap();
                return None;
            }
            Step::Old(p, s) => {
                let t = std::time::SystemTime::now() - std::time::Duration::from_secs(*s);
                let f = std::fs::File::open(d.join(p)).unwrap();
                f.set_times(std::fs::FileTimes::new().set_modified(t))
                    .unwrap();
                return None;
            }
        };
        let mut c = match who {
            Who::Native => Command::new(env!("CARGO_BIN_EXE_store")),
            Who::Perl => {
                let mut c = Command::new("perl");
                c.arg(self.stage().join("helper/main.pl"));
                c
            }
        };
        c.args(args.iter().map(|a| word(a)))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", d.join("home"))
            .env("TZ", "Europe/Berlin")
            .env("STORE_PLUGIN_ROOT", self.stage())
            .env("STORE_TEST_MODE", "1")
            .env("STORE_TEST_NOW", NOW)
            .env("STORE_TEST_CLAUDE_PID", "1:there")
            .current_dir(d)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // with it a hand-over to Perl is refused, so it shows as a difference
        if who == Who::Native && !over {
            c.env("STORE_HELPER", "perl");
        }
        // a locale this host has not: no lines about it
        if who == Who::Perl {
            c.env("PERL_BADLANG", "0");
        }
        for (k, v) in env {
            match v.as_str() {
                "-unset-" => c.env_remove(k),
                v => c.env(k, v.replace("$D", own)),
            };
        }
        let mut child = c.spawn().unwrap();
        let mut pipe = child.stdin.take().unwrap();
        let stdin = filled(stdin);
        let o = std::thread::scope(|s| {
            s.spawn(move || pipe.write_all(&stdin));
            child.wait_with_output().unwrap()
        });
        let err = match who {
            Who::Native if !over => o.stderr,
            _ => self.own_lines(&o.stderr),
        };
        Some((o.status.code().unwrap_or(-1), o.stdout, err))
    }

    /// The scenario on one side, in the folder `d`, made anew.
    pub fn run(&self, who: Who, d: &Path, steps: &[Step]) -> Ran {
        wipe(d);
        std::fs::create_dir_all(d.join("home")).unwrap();
        let mut out = Vec::new();
        for s in steps {
            if let Some(a) = self.answer(who, d, s) {
                let mut files = Left::new();
                left(d, &mut files);
                out.push((a, files));
            }
        }
        wipe(d);
        out
    }

    /// Both sides of one scenario.
    pub fn both(&self, lane: usize, steps: &[Step]) -> (Ran, Ran) {
        let d = self.dir.join(format!("lane{lane}"));
        let perl = self.run(Who::Perl, &d, steps);
        (perl, self.run(Who::Native, &d, steps))
    }

    /// Every scenario must be the same on both sides; Perl's answers and files of each.
    pub fn same(&self, all: &[Scenario]) -> Vec<Ran> {
        let (next, bad) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
        let done: Mutex<Vec<(usize, Ran)>> = Mutex::default();
        std::thread::scope(|s| {
            for lane in 0..4 {
                let (next, bad, done) = (&next, &bad, &done);
                s.spawn(move || {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some((name, steps)) = all.get(i) else {
                            break;
                        };
                        let (p, n) = self.both(lane, steps);
                        if let Some(d) = differs(steps, &n, &p) {
                            bad.lock().unwrap().push(format!("{name}: {d}"));
                        }
                        done.lock().unwrap().push((i, p));
                    }
                });
            }
        });
        let bad = bad.into_inner().unwrap();
        assert!(
            bad.is_empty(),
            "{} of {} scenarios differ\n{}",
            bad.len(),
            all.len(),
            bad[..bad.len().min(12)].join("\n")
        );
        let mut done = done.into_inner().unwrap();
        done.sort_by_key(|(i, _)| *i);
        done.into_iter().map(|(_, r)| r).collect()
    }
}

/// Both texts around their first difference.
fn around(n: &[u8], p: &[u8]) -> String {
    let at = n.iter().zip(p).take_while(|(a, b)| a == b).count();
    let cut = |s: &[u8]| {
        s[at.saturating_sub(160)..(at + 200).min(s.len())]
            .escape_ascii()
            .to_string()
    };
    format!("\n    native ..{}\n    perl   ..{}", cut(n), cut(p))
}

/// The first call that is not the same: its answer, else the files after it.
pub fn differs(steps: &[Step], n: &Ran, p: &Ran) -> Option<String> {
    let calls = steps.iter().filter_map(|s| match s {
        Step::Call(a, ..) => Some(a),
        _ => None,
    });
    for (i, words) in calls.enumerate() {
        let (a, b) = (&n[i], &p[i]);
        let what = if a.0.0 != b.0.0 || a.0.2 != b.0.2 {
            let show = |a: &Answer| format!("{} {}", a.0, a.2.escape_ascii());
            format!("\n    native {}\n    perl   {}", show(&a.0), show(&b.0))
        } else if a.0.1 != b.0.1 {
            around(&a.0.1, &b.0.1)
        } else if a.1 != b.1 {
            files_differ(&a.1, &b.1)
        } else {
            continue;
        };
        let words: Vec<_> = words.iter().map(|w| String::from_utf8_lossy(w)).collect();
        return Some(format!("call {i} {words:?}{what}"));
    }
    None
}

fn files_differ(n: &Left, p: &Left) -> String {
    let only = |x: &Left, y: &Left| -> Vec<(PathBuf, u32)> {
        let has = |e: &PathBuf, m: u32| y.iter().any(|(p, k, _)| p == e && *k == m);
        let own = x.iter().filter(|(p, m, _)| !has(p, *m));
        own.map(|(p, m, _)| (p.clone(), *m)).collect()
    };
    let (a, b) = (only(n, p), only(p, n));
    if !a.is_empty() || !b.is_empty() {
        return format!(" files\n    native only {a:?}\n    perl only   {b:?}");
    }
    let bad = n.iter().zip(p).find(|(a, b)| a.2 != b.2).unwrap();
    let text = |b: &Option<Vec<u8>>| b.clone().unwrap_or_default();
    format!(
        " {}{}",
        bad.0.0.display(),
        around(&text(&bad.0.2), &text(&bad.1.2))
    )
}

/// The file with this ending among those left.
pub fn left_file<'a>(l: &'a Left, end: &str) -> &'a [u8] {
    let f = l
        .iter()
        .find(|(p, _, _)| p.to_str().unwrap().ends_with(end));
    f.and_then(|(_, _, b)| b.as_deref()).unwrap_or(b"")
}

/// A small generator of repeatable numbers.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self, n: usize) -> usize {
        let x = self.0.wrapping_mul(6_364_136_223_846_793_005);
        self.0 = x.wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % n as u64) as usize
    }

    pub fn pick<'a, T>(&mut self, l: &'a [T]) -> &'a T {
        &l[self.next(l.len())]
    }
}
