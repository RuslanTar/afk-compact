//! What the test files share: folders of a test's own, and the processes a test starts, each known
//! for its own before it is signalled and ended with the test. Each file that needs them says `mod common;`.
#![cfg(unix)]
#![allow(dead_code)] // each test file uses its part

pub mod pair;
pub mod stage;
/// Calls and files of a scenario through both helpers (cmd_auto.rs, cmd_cache.rs, cmd_settings.rs).
pub mod steps;
/// Whole calls through both helpers, for the files of the commands and the hooks.
pub mod twin;
pub mod world;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

/// A new folder under the temp folder, for its owner alone. It is made exclusively, so it never
/// is one that was there (an earlier run's, or another user's): the caller may remove it.
/// Its path is absolute (TMPDIR may not be): a test's child can have a folder of its own.
/// src/testkit.rs `fresh_dir` is the unit tests' copy.
pub fn fresh_dir(tag: &str) -> PathBuf {
    use std::os::unix::fs::DirBuilderExt;
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    loop {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let name = format!("store-{tag}-{}-{n}", std::process::id());
        let p = std::path::absolute(std::env::temp_dir().join(name)).unwrap();
        match std::fs::DirBuilder::new().mode(0o700).create(&p) {
            Ok(()) => return p,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => panic!("{}: {e}", p.display()),
        }
    }
}

/// The git that makes a test's repositories: it starts no maintenance, which would go on in the background
/// and change the repository's files while the test copies or reads them.
pub fn quiet_git() -> Command {
    let mut c = Command::new("git");
    c.args(["-c", "gc.auto=0", "-c", "maintenance.auto=false"]);
    c
}

/// A process that runs: when it started, its group, its command line.
#[derive(Debug, PartialEq)]
pub struct Look {
    pub start: String,
    pub pgid: i32,
    pub line: String,
}

/// What the system says of a process number.
#[derive(Debug, PartialEq)]
pub enum State {
    Runs(Look),
    /// No process has it, or one that has ended and is not reaped (a zombie).
    Gone,
    /// It gave no answer, which says nothing of the process: ask again.
    Unknown,
}

fn look(pid: i32) -> State {
    if pid <= 1 {
        State::Gone
    } else if Path::new("/proc/self/stat").exists() {
        proc_state(pid)
    } else {
        match ps(pid) {
            Some(o) => ps_state(o.status.code(), &o.stdout, &o.stderr),
            None => State::Unknown,
        }
    }
}

fn proc_state(pid: i32) -> State {
    let read = |name: &str| {
        std::fs::read(format!("/proc/{pid}/{name}")).map_err(|e| {
            // ESRCH (3): the process ended between the open and the read
            if e.kind() == std::io::ErrorKind::NotFound || e.raw_os_error() == Some(3) {
                State::Gone
            } else {
                State::Unknown
            }
        })
    };
    let both = read("stat").and_then(|s| read("cmdline").map(|l| (s, l)));
    let (stat, mut line) = match both {
        Ok(both) => both,
        Err(state) => return state,
    };
    line.iter_mut().filter(|c| **c == 0).for_each(|c| *c = b' ');
    let stat = String::from_utf8_lossy(&stat);
    // "pid (name) state ppid pgrp ...": the name may hold anything, a `)` too; starttime is the 20th
    // field after it
    let f: Vec<&str> = match stat.rsplit_once(')') {
        Some((_, rest)) => rest.split_whitespace().collect(),
        None => return State::Unknown,
    };
    match (f.first(), f.get(19), f.get(2).and_then(|g| g.parse().ok())) {
        (Some(&("Z" | "X")), ..) => State::Gone,
        (Some(_), Some(start), Some(pgid)) => State::Runs(Look {
            start: start.to_string(),
            pgid,
            line: String::from_utf8_lossy(&line).into_owned(),
        }),
        _ => State::Unknown,
    }
}

/// macOS's ps on one process, for 5 s at most; None when it does not start or end.
fn ps(pid: i32) -> Option<Output> {
    let mut c = Command::new("/bin/ps")
        .args(["-ww", "-o", "stat=,pgid=,lstart=,command=", "-p"])
        .arg(pid.to_string())
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let t0 = Instant::now();
    loop {
        match c.try_wait() {
            Ok(Some(_)) => return c.wait_with_output().ok(),
            Ok(None) if t0.elapsed() < Duration::from_secs(5) => {}
            _ => {
                let _ = c.kill();
                let _ = c.wait();
                return None;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// ps's answer, from its exit code (None: a signal ended it): 1 without a word when no process has
/// the number. Any other failure says nothing of the process.
pub fn ps_state(code: Option<i32>, out: &[u8], err: &[u8]) -> State {
    if code == Some(1) && out.is_empty() && err.is_empty() {
        return State::Gone;
    }
    let line = String::from_utf8_lossy(out).into_owned();
    let f: Vec<&str> = line.split_whitespace().collect();
    match (
        code == Some(0) && f.len() >= 7,
        f.get(1).and_then(|g| g.parse().ok()),
    ) {
        (true, _) if f[0].starts_with('Z') => State::Gone,
        // `lstart` is five words: Tue Oct 20 14:05:12 2026
        (true, Some(pgid)) => State::Runs(Look {
            start: f[2..7].join(" "),
            pgid,
            line,
        }),
        _ => State::Unknown,
    }
}

/// Whether the process that started at `start` is seen ended within `limit`: gone, or its number
/// another process's. A lookup that says nothing is asked again; with no better answer by then, or
/// one that came later, no.
pub fn seen_ended(limit: Duration, start: &str, look: impl Fn() -> State) -> bool {
    let t0 = Instant::now();
    loop {
        let state = look();
        match state {
            _ if t0.elapsed() > limit => return false,
            State::Gone => return true,
            State::Runs(l) if l.start != start => return true,
            _ => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// A process this test started through another one, so not its child: it knows only the number the
/// process wrote down. It is held by that number, by a word of its command line that this run of
/// the test alone uses (a path in its own `fresh_dir`) and by its start time, and is signalled only
/// while all three still hold: the number alone may be another process's by then. Dropped, it is
/// ended, so a test that fails half-way leaves none behind.
pub struct Known {
    pub pid: i32,
    /// Its process group when it was found.
    pub pgid: i32,
    start: String,
    word: String,
}

impl Known {
    /// None when no process of that number runs, or its command line has not the word (a program
    /// that is being started may have none for a moment). Panics when the system does not say.
    pub fn find(pid: i32, word: &str) -> Option<Known> {
        let t0 = Instant::now();
        loop {
            let late = t0.elapsed() > Duration::from_secs(5);
            match look(pid) {
                State::Gone => return None,
                State::Runs(l) if l.line.contains(word) => {
                    return Some(Known {
                        pid,
                        pgid: l.pgid,
                        start: l.start,
                        word: word.to_string(),
                    });
                }
                State::Runs(_) if late => return None,
                State::Unknown if late => panic!("the system does not say whether {pid} runs"),
                _ => {}
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Whether that process still runs. Panics when the system does not say.
    pub fn runs(&self) -> bool {
        match self.now() {
            State::Runs(l) => l.start == self.start,
            State::Gone => false,
            State::Unknown => panic!("the system does not say whether {} runs", self.pid),
        }
    }

    /// The first answer within 5 s.
    fn now(&self) -> State {
        let t0 = Instant::now();
        loop {
            match look(self.pid) {
                State::Unknown if t0.elapsed() < Duration::from_secs(5) => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                state => return state,
            }
        }
    }

    /// Whether it is seen ended within `secs`.
    pub fn ends_within(&self, secs: u64) -> bool {
        seen_ended(Duration::from_secs(secs), &self.start, || look(self.pid))
    }

    /// KILL to it, if it is still there.
    pub fn end(&self) {
        let State::Runs(l) = self.now() else { return };
        if l.start == self.start && l.line.contains(&self.word) {
            // SAFETY: a signal to a process this test's own run started: number, start time and
            // command line are the ones it was found with.
            unsafe { libc::kill(self.pid as libc::pid_t, libc::SIGKILL) };
        }
    }
}

impl Drop for Known {
    fn drop(&mut self) {
        self.end();
    }
}

/// A child of this test at the head of a process group of its own. Dropped, the whole group gets
/// KILL: until the child is waited for, its number is no other process's or group's.
pub struct Led {
    child: Child,
    waited: bool,
}

impl Led {
    pub fn start(c: &mut Command) -> Led {
        use std::os::unix::process::CommandExt;
        Led {
            child: c.process_group(0).spawn().unwrap(),
            waited: false,
        }
    }

    pub fn id(&self) -> i32 {
        self.child.id() as i32
    }

    /// Ends the child alone; the rest of its group stays.
    pub fn end_leader(&mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
        self.waited = true;
    }
}

impl Drop for Led {
    fn drop(&mut self) {
        if !self.waited {
            // SAFETY: KILL to the group of a child that is not waited for yet.
            unsafe { libc::kill(-(self.id() as libc::pid_t), libc::SIGKILL) };
            let _ = self.child.wait();
        }
    }
}

/// Asks until it is so or `secs` are over; whether it is so.
pub fn wait_until(secs: u64, so: impl Fn() -> bool) -> bool {
    let t0 = Instant::now();
    loop {
        if so() {
            return true;
        }
        if t0.elapsed() > Duration::from_secs(secs) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Sets the flag when it goes, on a failed check too: a thread that waits for it ends.
#[allow(dead_code)] // each test file takes what it needs
pub struct SetAtEnd<'a>(pub &'a std::sync::atomic::AtomicBool);

impl Drop for SetAtEnd<'_> {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// A plugin copy whose spec has no usable production class: the spec's list is empty.
#[cfg(unix)]
pub fn no_prod_classes(plugin: &std::path::Path) {
    prod_classes(plugin, "[]");
}

/// A plugin copy with this JSON as the spec's production classes.
#[cfg(unix)]
pub fn prod_classes(plugin: &std::path::Path, json: &str) {
    let f = plugin.join("assets/handoff-spec.json");
    let s = std::fs::read_to_string(&f).unwrap();
    // of a key given twice the last one counts, in both helpers
    let s = s.trim_end().strip_suffix('}').unwrap();
    std::fs::write(f, format!("{s},\"prod_classes\":{json}}}\n")).unwrap();
}
