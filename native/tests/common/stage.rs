//! A plugin copy with the test-stage marker, and whole calls of a skill command through each helper's main,
//! over the same files: the exit code, stdout, stderr and every file left are compared (cmd_prune.rs,
//! cmd_risk.rs).

use super::fresh_dir;
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

pub const NOW: &str = "2026-10-21T14:05:12+03:00";
/// NOW in epoch seconds.
pub const NOW_S: u64 = 1_792_580_712;
pub const STARTED: &str = "Tue Oct 20 14:05:12 2026";

pub fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Who {
    Perl,
    /// A hand-over to Perl is refused, so it shows as a difference.
    Native,
    /// The native helper with its hand-over open.
    Routed,
}

/// Exit code, stdout, stderr.
pub type Answer = (i32, String, String);
/// Path, mode, bytes (a link's target, none for a folder).
pub type Left = Vec<(PathBuf, u32, Vec<u8>)>;

/// The folders of a world that a call may change: made anew for each side.
const WORK: [&str; 3] = ["home", "w", "x"];

pub struct World {
    pub dir: PathBuf,
    pub env: Vec<(String, OsString)>,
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
    let mut l: Vec<PathBuf> = std::fs::read_dir(d)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    l.sort();
    for p in l {
        let m = std::fs::symlink_metadata(&p).unwrap();
        let data = if m.is_symlink() {
            std::fs::read_link(&p)
                .unwrap()
                .as_os_str()
                .as_bytes()
                .to_vec()
        } else if m.is_dir() {
            Vec::new()
        } else {
            std::fs::read(&p).unwrap()
        };
        out.push((p.clone(), m.mode(), without_pids(data, &p)));
        if m.is_dir() {
            left(&p, out);
        }
    }
}

/// A row's process number is the call's own.
fn without_pids(data: Vec<u8>, p: &Path) -> Vec<u8> {
    let Ok(mut t) = String::from_utf8(data.clone()) else {
        return data;
    };
    if p.extension() != Some(OsStr::new("jsonl")) {
        return data;
    }
    let at: Vec<usize> = t
        .match_indices("\"pid\":")
        .map(|(i, m)| i + m.len())
        .collect();
    for i in at.into_iter().rev() {
        let n = t[i..].bytes().take_while(u8::is_ascii_digit).count();
        t.replace_range(i..i + n, "N");
    }
    t.into_bytes()
}

impl World {
    pub fn new(tag: &str) -> World {
        let dir = fresh_dir(tag);
        let w = World {
            dir: std::fs::canonicalize(&dir).unwrap(),
            env: Vec::new(),
        };
        copy(&repo().join("plugin"), &w.stage());
        for mark in [".store-test-stage", ".test-consent-home"] {
            std::fs::write(w.stage().join(mark), "").unwrap();
        }
        w
    }

    pub fn stage(&self) -> PathBuf {
        self.dir.join("stage")
    }

    pub fn at(&self, p: &str) -> String {
        self.dir.join(p).to_str().unwrap().to_string()
    }

    pub fn put(&self, p: &str, data: impl AsRef<[u8]>) {
        let p = self.dir.join(p);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, data).unwrap();
    }

    /// `put`, last changed so many days before NOW.
    pub fn put_old(&self, p: &str, data: impl AsRef<[u8]>, days: u64) {
        self.put(p, data);
        self.age(p, days);
    }

    pub fn age(&self, p: &str, days: u64) {
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(NOW_S - days * 86400);
        std::fs::File::open(self.dir.join(p))
            .unwrap()
            .set_modified(t)
            .unwrap();
    }

    pub fn link(&self, p: &str, to: &str) {
        let p = self.dir.join(p);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(to, p).unwrap();
    }

    pub fn brand(&self) -> String {
        let m = std::fs::read_to_string(self.stage().join(".claude-plugin/plugin.json")).unwrap();
        let rest = &m[m.find("\"name\"").unwrap() + 6..];
        rest.split('"').nth(1).unwrap().to_string()
    }

    /// The settings file with these options (each value as JSON).
    pub fn options(&self, l: &[(&str, &str)]) {
        let kv: Vec<String> = l.iter().map(|(k, v)| format!("\"{k}\":{v}")).collect();
        let (b, kv) = (self.brand(), kv.join(","));
        let json = format!("{{\"pluginConfigs\":{{\"{b}@m\":{{\"options\":{{{kv}}}}}}}}}");
        self.put("home/.claude/settings.json", json);
    }

    pub fn call(&self, who: Who, cwd: &str, args: &[String]) -> Answer {
        let words: Vec<OsString> = match who {
            Who::Perl => vec!["perl".into(), self.stage().join("helper/main.pl").into()],
            _ => vec![env!("CARGO_BIN_EXE_store").into()],
        };
        let mut c = Command::new(&words[0]);
        c.args(&words[1..])
            .args(args)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.dir.join("home"))
            .env("TZ", "Europe/Berlin")
            .env("STORE_PLUGIN_ROOT", self.stage())
            .env("STORE_TEST_MODE", "1")
            .env("STORE_TEST_NOW", NOW)
            .env("STORE_TEST_CLAUDE_PID", format!("4242:{STARTED}"))
            .envs((who == Who::Native).then_some(("STORE_HELPER", "perl")))
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .current_dir(self.dir.join(cwd))
            .stdin(Stdio::null());
        let o = c.output().unwrap();
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        (
            o.status.code().unwrap_or(-1),
            text(&o.stdout),
            text(&o.stderr),
        )
    }

    /// The folders emptied and filled anew.
    pub fn fresh(&self, tree: &dyn Fn(&World)) {
        for d in WORK {
            let d = self.dir.join(d);
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
        }
        tree(self);
    }

    pub fn files(&self) -> Left {
        let mut out = Vec::new();
        for d in WORK {
            left(&self.dir.join(d), &mut out);
        }
        out
    }
}

/// What differs between the files of two sides.
pub fn differs(n: &Left, p: &Left) -> Option<String> {
    let only = |a: &Left, b: &Left| -> Vec<String> {
        let l = a.iter().filter(|x| !b.contains(x));
        l.map(|(p, m, d)| format!("{} {m:o} {}", p.display(), String::from_utf8_lossy(d)))
            .collect()
    };
    (n != p).then(|| {
        format!(
            "native alone {:#?}\nPerl alone {:#?}",
            only(n, p),
            only(p, n)
        )
    })
}
