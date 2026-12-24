//! What the test files share: folders of a test's own, and a check of a process before it is
//! signalled. Each file that needs them says `mod common;`.
#![cfg(unix)]
#![allow(dead_code)] // each test file uses its part

use std::path::{Path, PathBuf};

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

/// Whether `pid` runs (no zombie) and its command line holds `what`. A test asks this before it
/// signals a pid it read from a file: the process it means may have ended, and its number may be
/// another process's by now.
pub fn runs(pid: i32, what: &str) -> bool {
    let line = if Path::new("/proc/self/cmdline").exists() {
        let mut l = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        l.iter_mut().filter(|c| **c == 0).for_each(|c| *c = b' ');
        l
    } else {
        let ps = std::process::Command::new("ps")
            .args(["-ww", "-o", "command=", "-p", &pid.to_string()])
            .output();
        ps.map(|o| o.stdout).unwrap_or_default()
    };
    String::from_utf8_lossy(&line).contains(what)
}
