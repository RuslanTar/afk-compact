//! What the test files share: folders of a test's own, and the processes a test starts, each known
//! for its own before it is signalled and ended with the test. Each file that needs them says `mod common;`.
#![cfg(unix)]
#![allow(dead_code)] // each test file uses its part

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

/// A new folder under the temp folder, for its owner alone. It is made exclusively, so it never
/// is one that was there (an earlier run's, or another user's): the caller may remove it.
/// src/testkit.rs `fresh_dir` is the unit tests' copy.
pub fn fresh_dir(tag: &str) -> PathBuf {
    use std::os::unix::fs::DirBuilderExt;
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    loop {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let name = format!("store-{tag}-{}-{n}", std::process::id());
        let p = std::env::temp_dir().join(name);
        match std::fs::DirBuilder::new().mode(0o700).create(&p) {
            Ok(()) => return p,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => panic!("{}: {e}", p.display()),
        }
    }
}

/// What the system says of a process that runs: when it started, its group, its command line.
struct Look {
    start: String,
    pgid: i32,
    line: String,
}

/// None for a number no process has, and for one that has ended and is not reaped (a zombie).
fn look(pid: i32) -> Option<Look> {
    if pid <= 1 {
        return None;
    }
    if Path::new("/proc/self/stat").exists() {
        let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
        let stat = String::from_utf8_lossy(&stat).into_owned();
        // "pid (name) state ppid pgrp ...": the name may hold anything, a `)` too; starttime is
        // the 20th field after it
        let f: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
        if matches!(*f.first()?, "Z" | "X") {
            return None;
        }
        let mut line = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        line.iter_mut()
            .filter(|c| **c == 0)
            .for_each(|c| *c = b' ');
        return Some(Look {
            start: f.get(19)?.to_string(),
            pgid: f.get(2)?.parse().ok()?,
            line: String::from_utf8_lossy(&line).into_owned(),
        });
    }
    let o = Command::new("ps")
        .args(["-ww", "-o", "stat=,pgid=,lstart=,command=", "-p"])
        .arg(pid.to_string())
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    let line = String::from_utf8_lossy(&o.stdout).into_owned();
    let f: Vec<&str> = line.split_whitespace().collect();
    if f.len() < 7 || f[0].starts_with('Z') {
        return None;
    }
    // `lstart` is five words: Tue Oct 20 14:05:12 2026
    Some(Look {
        start: f[2..7].join(" "),
        pgid: f[1].parse().ok()?,
        line,
    })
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
    /// that is being started may have none for a moment).
    pub fn find(pid: i32, word: &str) -> Option<Known> {
        let t0 = Instant::now();
        loop {
            let l = look(pid)?;
            if l.line.contains(word) {
                return Some(Known {
                    pid,
                    pgid: l.pgid,
                    start: l.start,
                    word: word.to_string(),
                });
            }
            if t0.elapsed() > Duration::from_secs(5) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Whether that process still runs.
    pub fn runs(&self) -> bool {
        look(self.pid).is_some_and(|l| l.start == self.start)
    }

    /// Whether it ends within `secs`.
    pub fn ends_within(&self, secs: u64) -> bool {
        wait_until(secs, || !self.runs())
    }

    /// KILL to it, if it is still there.
    pub fn end(&self) {
        if look(self.pid).is_some_and(|l| l.start == self.start && l.line.contains(&self.word)) {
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
