//! A command through this binary and through plugin/helper/main.pl: each case runs both with the
//! same arguments and environment over the same files, made anew before each, and everything must be
//! the same: the exit code, stdout, stderr and every file left (its kind, mode and bytes, and its
//! time when a case set one).
//!
//! A case also names the start of its answer, so that two helpers that both refuse for another
//! reason do not pass. In an argument, a file and a variable `@D` is the case's folder, `@P` the
//! plugin's and `@PID` the test's own process number.
#![allow(dead_code)] // each test file uses its part

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const STORE: &str = env!("CARGO_BIN_EXE_store");
pub const SID: &str = "5e55a001-0c0f-4f1e-9a00-00000000a001";
pub const NOW: &str = "2026-10-21T14:05:12.345+03:00";
/// NOW in milliseconds.
pub const NOW_MS: i64 = 1_792_580_712_345;
/// A file's time is compared when it is before this: a case set it.
const SET_BEFORE: i64 = 1_700_000_000;

/// The repo folder above native/, read at run time, as in the other test files.
pub fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

/// A temp folder with a plugin copy that is a test stage whose consent folder is `$HOME/.claude`;
/// removed at the end.
pub struct Stage {
    pub dir: PathBuf,
    pub plugin: PathBuf,
    pub brand: String,
}

impl Stage {
    pub fn new(tag: &str) -> Stage {
        Stage::named(tag, "p")
    }

    pub fn named(tag: &str, plugin: &str) -> Stage {
        let dir = super::fresh_dir(tag);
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
        Stage {
            dir,
            plugin: p,
            brand,
        }
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        open_all(&self.dir);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A folder a case closed is opened for the removal.
fn open_all(dir: &Path) {
    let _ = Command::new("chmod")
        .args(["-R", "u+rwx"])
        .arg(dir)
        .output();
}

/// What a case finds in its folder.
#[derive(Clone, Debug)]
enum Made {
    /// A path that ends in `/` is a folder.
    File(Vec<u8>, Vec<u8>),
    Link(String, String),
    Mode(String, u32),
    Fifo(String),
    /// A folder of the test's own (a git repository), copied whole.
    Tree(PathBuf, String),
    /// The times of a file: read, written.
    Time(Vec<u8>, i64, i64),
}

/// One case (module text).
#[derive(Clone, Debug, Default)]
pub struct Case {
    pub args: Vec<Vec<u8>>,
    made: Vec<Made>,
    env: Vec<(&'static str, Option<Vec<u8>>)>,
    /// The plugin's options in `$HOME/.claude/settings.json`: a name and its JSON value.
    options: Vec<(&'static str, String)>,
    /// `<exit> <the start of stdout, or of stderr when stdout is empty>`.
    want: String,
    /// A text of stdout that says the host was busy: that side runs again, 20 times at most.
    busy: Option<&'static str>,
    /// Texts Perl's stdout holds.
    holds: Vec<String>,
    /// Perl warns on stderr from a line of its own code (`warning`), which the native helper does not:
    /// at least one such line must come, and no other difference is taken.
    warns: bool,
    /// The native helper hands the call to Perl. Any other case sets STORE_HELPER=perl on the native
    /// side, which refuses a hand-over: Perl never answers for it unseen.
    handed: bool,
    /// The native answer is another one on purpose (an accepted difference that asks more): Perl's is `want`,
    /// the native stdout and files hold the second texts and none of the third, no approval of the first, its ids, is
    /// checked there ([`still_checked`]), and nothing but what is said of the approvals differs
    /// ([`beside_approvals`]).
    other: Option<[Vec<String>; 3]>,
    stdin: Option<Vec<u8>>,
    /// Every file the case made was last changed at [`AGED`].
    aged: bool,
    /// The folder the call runs in, below the case's; none: `cwd`.
    within: Option<&'static str>,
}

/// 2020-09-13 14:26:40 +0200.
const AGED: i64 = 1_600_000_000;

pub fn case<A: AsRef<[u8]>>(want: &str, args: &[A]) -> Case {
    Case {
        args: args.iter().map(|a| a.as_ref().to_vec()).collect(),
        want: want.into(),
        ..Case::default()
    }
}

impl Case {
    /// The native helper answers otherwise than Perl ([`Case::other`]).
    pub fn native(mut self, asks: &[&str], holds: &[&str], not: &[&str]) -> Case {
        self.other = Some([asks, holds, not].map(|l| l.iter().map(|x| x.to_string()).collect()));
        self
    }

    pub fn arg(mut self, a: impl AsRef<[u8]>) -> Case {
        self.args.push(a.as_ref().to_vec());
        self
    }

    pub fn args(mut self, l: &[&str]) -> Case {
        self.args.extend(l.iter().map(|a| a.as_bytes().to_vec()));
        self
    }

    /// The word after `flag` is another; both are added when the call has no such flag.
    pub fn with(mut self, flag: &str, value: impl AsRef<[u8]>) -> Case {
        let value = value.as_ref().to_vec();
        match self.args.iter().position(|a| a == flag.as_bytes()) {
            Some(i) => self.args[i + 1] = value,
            None => self.args.extend([flag.as_bytes().to_vec(), value]),
        }
        self
    }

    /// The same call without `flag` and the word after it.
    pub fn without(mut self, flag: &str) -> Case {
        if let Some(i) = self.args.iter().position(|a| a == flag.as_bytes()) {
            self.args.drain(i..i + 2);
        }
        self
    }

    /// The same call with another answer.
    pub fn wants(mut self, want: &str) -> Case {
        self.want = want.into();
        self
    }

    pub fn again_when(mut self, busy: &'static str) -> Case {
        self.busy = Some(busy);
        self
    }

    pub fn holds(mut self, text: &str) -> Case {
        self.holds.push(text.into());
        self
    }

    /// A file, in the place of one of that name.
    pub fn file(mut self, path: impl AsRef<[u8]>, data: impl AsRef<[u8]>) -> Case {
        let (path, data) = (path.as_ref().to_vec(), data.as_ref().to_vec());
        let old = self
            .made
            .iter_mut()
            .find(|m| matches!(m, Made::File(p, _) if *p == path));
        match old {
            Some(m) => *m = Made::File(path, data),
            None => self.made.push(Made::File(path, data)),
        }
        self
    }

    pub fn dir(self, path: &str) -> Case {
        self.file(format!("{path}/"), "")
    }

    /// The case without a file it had.
    pub fn no_file(mut self, path: &str) -> Case {
        self.made
            .retain(|m| !matches!(m, Made::File(p, _) if p == path.as_bytes()));
        self
    }

    pub fn link(mut self, path: &str, to: &str) -> Case {
        self.made.push(Made::Link(path.into(), to.into()));
        self
    }

    pub fn tree(mut self, from: &Path, path: &str) -> Case {
        self.made.push(Made::Tree(from.into(), path.into()));
        self
    }

    pub fn fifo(mut self, path: &str) -> Case {
        self.made.push(Made::Fifo(path.into()));
        self
    }

    pub fn mode(mut self, path: &str, mode: u32) -> Case {
        self.made.push(Made::Mode(path.into(), mode));
        self
    }

    pub fn time(mut self, path: impl AsRef<[u8]>, read: i64, written: i64) -> Case {
        let path = path.as_ref().to_vec();
        self.made.push(Made::Time(path, read, written));
        self
    }

    pub fn env(mut self, name: &'static str, value: impl AsRef<[u8]>) -> Case {
        self.env.push((name, Some(value.as_ref().to_vec())));
        self
    }

    pub fn no_env(mut self, name: &'static str) -> Case {
        self.env.push((name, None));
        self
    }

    pub fn option(mut self, name: &'static str, json: &str) -> Case {
        self.options.retain(|(n, _)| *n != name);
        self.options.push((name, json.into()));
        self
    }

    pub fn warns(mut self) -> Case {
        self.warns = true;
        self
    }

    pub fn stdin(mut self, text: impl AsRef<[u8]>) -> Case {
        self.stdin = Some(text.as_ref().to_vec());
        self
    }

    /// Every file was last changed at one time long ago, so an answer may show it.
    pub fn aged(mut self) -> Case {
        self.aged = true;
        self
    }

    pub fn within(mut self, dir: &'static str) -> Case {
        self.within = Some(dir);
        self
    }

    pub fn handed(mut self) -> Case {
        self.handed = true;
        self
    }
}

/// `b` with every `@D`, `@PID` and `@P` replaced.
fn filled(stage: &Stage, b: &[u8], dir: &Path) -> Vec<u8> {
    let pid = std::process::id().to_string();
    let words: [(&[u8], &[u8]); 3] = [
        (b"@PID", pid.as_bytes()),
        (b"@P", stage.plugin.as_os_str().as_bytes()),
        (b"@D", dir.as_os_str().as_bytes()),
    ];
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match words.iter().find(|(w, _)| b[i..].starts_with(w)) {
            Some((w, with)) => {
                out.extend_from_slice(with);
                i += w.len();
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    out
}

fn under(dir: &Path, rel: &[u8]) -> PathBuf {
    dir.join(OsStr::from_bytes(rel))
}

/// A folder and its missing parents, mode 0700.
fn folder(p: &Path) {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true).mode(0o700).create(p).unwrap();
}

/// The case's folder made anew: `acct` (HOME), `cwd` (where the call runs) and its files, in the
/// order the case names them.
pub fn lay(stage: &Stage, dir: &Path, c: &Case) {
    if dir.exists() {
        open_all(dir);
        std::fs::remove_dir_all(dir).unwrap();
    }
    folder(&dir.join("acct"));
    folder(&dir.join(c.within.unwrap_or("cwd")));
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
        folder(&dir.join("acct/.claude"));
        let to = dir.join("acct/.claude/settings.json");
        std::fs::write(to, filled(stage, json.as_bytes(), dir)).unwrap();
    }
    for m in &c.made {
        make(stage, dir, m);
    }
    for m in c.made.iter().filter(|_| c.aged) {
        if let Made::File(p, _) = m
            && !p.ends_with(b"/")
        {
            make(stage, dir, &Made::Time(p.clone(), AGED, AGED));
        }
    }
}

fn make(stage: &Stage, dir: &Path, m: &Made) {
    let placed = |p: &[u8]| {
        let p = under(dir, p);
        folder(p.parent().unwrap());
        p
    };
    match m {
        Made::File(p, _) if p.ends_with(b"/") => folder(&under(dir, p)),
        Made::File(p, data) => std::fs::write(placed(p), filled(stage, data, dir)).unwrap(),
        Made::Link(p, to) => {
            let to = filled(stage, to.as_bytes(), dir);
            std::os::unix::fs::symlink(OsStr::from_bytes(&to), placed(p.as_bytes())).unwrap();
        }
        Made::Tree(from, p) => {
            let mut cp = Command::new("cp");
            let st = cp.arg("-Rp").arg(from).arg(placed(p.as_bytes())).status();
            assert!(st.unwrap().success());
        }
        Made::Fifo(p) => {
            let st = Command::new("mkfifo").arg(placed(p.as_bytes())).status();
            assert!(st.unwrap().success());
        }
        Made::Mode(p, mode) => {
            let mode = std::fs::Permissions::from_mode(*mode);
            std::fs::set_permissions(dir.join(p), mode).unwrap();
        }
        Made::Time(p, read, written) => {
            let at = |s: i64| std::time::UNIX_EPOCH + std::time::Duration::from_secs(s as u64);
            let t = std::fs::FileTimes::new()
                .set_accessed(at(*read))
                .set_modified(at(*written));
            let f = std::fs::File::open(under(dir, p)).unwrap();
            f.set_times(t).unwrap();
        }
    }
}

/// Everything under a folder: path, kind and mode, a file's bytes and set time, a link's target.
pub fn left(dir: &Path) -> Vec<String> {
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
                let to = std::fs::read_link(&p).unwrap();
                out.push(format!("{name:?} link {to:?}"));
            } else if !m.is_file() {
                out.push(format!("{name:?} special {mode:o}"));
            } else {
                let time = if m.mtime() < SET_BEFORE { m.mtime() } else { 0 };
                let data = std::fs::read(&p).unwrap_or_else(|_| b"(closed)".to_vec());
                let data = OsStr::from_bytes(&data);
                out.push(format!("{name:?} file {mode:o} t{time} {data:?}"));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Native,
    Perl,
}

fn command(stage: &Stage, dir: &Path, c: &Case, side: Side) -> Command {
    let mut k = match side {
        Side::Native => Command::new(STORE),
        Side::Perl => {
            let mut k = Command::new("perl");
            k.arg(stage.plugin.join("helper/main.pl"));
            k
        }
    };
    let words = c.args.iter().map(|a| filled(stage, a, dir));
    k.args(words.map(|a| OsStr::from_bytes(&a).to_os_string()))
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", dir.join("acct"))
        .env("TZ", "Europe/Berlin")
        .env("STORE_TEST_MODE", "1")
        .env("STORE_TEST_NOW", NOW)
        .env("STORE_TEST_CLAUDE_PID", "4242:Tue Oct 20 14:05:12 2026")
        .env("STORE_PLUGIN_ROOT", &stage.plugin)
        .current_dir(dir.join(c.within.unwrap_or("cwd")))
        .stdin(match &c.stdin {
            None => Stdio::null(),
            Some(text) => {
                // a file, so no writer is needed; it is read from its start by each side
                let p = dir.join("acct/.stdin");
                std::fs::write(&p, filled(stage, text, dir)).unwrap();
                std::fs::File::open(&p).unwrap().into()
            }
        });
    if side == Side::Native && !c.handed {
        k.env("STORE_HELPER", "perl");
    }
    for (name, v) in &c.env {
        match v {
            Some(v) => k.env(name, OsStr::from_bytes(&filled(stage, v, dir))),
            None => k.env_remove(name),
        };
    }
    k
}

/// What a call answers and leaves.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub code: Option<i32>,
    pub out: Vec<u8>,
    pub err: Vec<u8>,
    pub left: Vec<String>,
}

pub fn run(stage: &Stage, dir: &Path, c: &Case, side: Side) -> Seen {
    let mut tries = 0;
    let o = loop {
        lay(stage, dir, c);
        let o = command(stage, dir, c, side).output().unwrap();
        tries += 1;
        let late = |b: &str| String::from_utf8_lossy(&o.stdout).contains(b);
        if tries == 20 || !c.busy.is_some_and(late) {
            break o;
        }
    };
    Seen {
        code: o.status.code(),
        out: o.stdout,
        err: o.stderr,
        left: left(dir),
    }
}

/// A call over what earlier ones left in the folder ([`lay`] makes it): a chain may change sides between two.
pub fn next(stage: &Stage, dir: &Path, c: &Case, side: Side) -> Seen {
    let o = command(stage, dir, c, side).output().unwrap();
    Seen {
        code: o.status.code(),
        out: o.stdout,
        err: o.stderr,
        left: left(dir),
    }
}

/// A call that is Perl's from its start: with Perl ruled out it refuses and has changed nothing. What a
/// [`Case::handed`] case alone does not show, as its native side may also answer by itself.
pub fn hands_over(stage: &Stage, dir: &Path, c: &Case) {
    let mut c = c.clone();
    c.handed = false;
    lay(stage, dir, &c);
    // (the call's stdin, as `command` lays it)
    let files = |l: Vec<String>| -> Vec<String> {
        let own = |f: &String| !f.starts_with("\"acct/.stdin\"");
        l.into_iter().filter(own).collect()
    };
    let was = files(left(dir));
    let o = next(stage, dir, &c, Side::Native);
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    assert_eq!(
        (o.code, &*text(&o.out), &*text(&o.err)),
        (Some(3), "REFUSED: helper-runtime\n", ""),
        "{c:?}"
    );
    assert_eq!(files(o.left), was, "{c:?}");
}

/// Both sides at once over one folder: their answers, `first` started first, and what they left.
pub fn at_once(stage: &Stage, dir: &Path, c: &Case, first: Side) -> ([Output; 2], Vec<String>) {
    lay(stage, dir, c);
    let other = match first {
        Side::Native => Side::Perl,
        Side::Perl => Side::Native,
    };
    let both = [first, other].map(|side| {
        let mut k = command(stage, dir, c, side);
        k.stdout(Stdio::piped()).stderr(Stdio::piped());
        k.spawn().unwrap()
    });
    let both = both.map(|k| k.wait_with_output().unwrap());
    (both, left(dir))
}

/// Perl's `<text> at <a file of the helper> line 123.`, whole.
fn warning(line: &[u8]) -> bool {
    let l = String::from_utf8_lossy(line);
    let at = l.strip_suffix(".\n").and_then(|l| l.rsplit_once(" line "));
    at.is_some_and(|(at, n)| {
        let file = at.rsplit_once(" at ").map_or("", |(_, f)| f);
        n.bytes().all(|c| c.is_ascii_digit()) && file.contains("/helper/")
    })
}

/// A text of an answer or a file as [`left`] prints it, its quotes and ends of lines as they are.
fn plain(t: &str) -> String {
    t.replace("\\n", "\n").replace("\\\"", "\"")
}

/// What the handoffs among these files measure, and what the log says of it.
fn sizes(l: &[String]) -> (usize, usize) {
    let (docs, logs): (Vec<&String>, Vec<&String>) =
        l.iter().partition(|f| f.contains(".md\" file "));
    let logs = logs.iter().map(|f| plain(f)).collect::<Vec<_>>().concat();
    let said = logs.split("\"bytes\":").skip(1);
    let said = said.filter_map(|x| x.split([',', '}']).next()?.parse::<usize>().ok());
    let body = |f: &String| -> usize {
        let t = plain(f);
        let l = t
            .split('\n')
            .filter(|l| !l.starts_with("approvals_checked: "));
        l.map(|l| l.len() + 1).sum()
    };
    (docs.into_iter().map(body).sum(), said.sum())
}

/// An answer or a file without what publish and `measure` say of the approvals themselves: an advisory of theirs
/// with its reason, the lines `Approvals (...)` and `approvals_checked`, the fields of a log row, and whether a
/// standing one was put back; the size that they change is [`sizes`]'.
/// `turn`: of a plugin's handoff turn, where a standing one may have come back.
fn beside_approvals(t: &str, turn: bool) -> String {
    let mut t = t.to_string();
    // the lines as one text of an answer
    while let Some(at) = t.find("\"Approvals (") {
        let end = t[at + 1..]
            .match_indices('"')
            .map(|(n, _)| at + 1 + n)
            .find(|n| !t[..*n].ends_with('\\'));
        t.replace_range(at..end.map_or(t.len(), |n| n + 1), "");
    }
    let t = plain(&t);
    let mut out: Vec<String> = Vec::new();
    let mut why = false;
    for l in t.split('\n') {
        let own = l.starts_with("ADVISORY approval-");
        if own || l.starts_with("approvals_checked: ") || why && l.starts_with("  why: ") {
            why = own;
            continue;
        }
        why = false;
        // a standing approval that publish put back in a plugin's turn, which the case names
        let back = " · standing · not yet used";
        let mut l = match turn {
            true => l.replace(back, " ; context only, not valid here; re-ask"),
            false => l.to_string(),
        };
        if l.starts_with("Approvals (") {
            continue;
        }
        // the row of `measure` is about them alone: its counts
        let mut keys = vec![("approvals", "}"), ("approval_classes", "]")];
        if l.contains("\"ev\":\"approvals_carry\"") {
            keys.extend([("classes", "]"), ("origins", "}")]);
        }
        for (key, last) in keys {
            if let Some(at) = l.find(&format!("\"{key}\":"))
                && let Some(n) = l[at..].find(last)
            {
                let from = at - usize::from(l[..at].ends_with(','));
                l.replace_range(from..at + n + 1, "");
            }
        }
        let counts: &[&str] = match l.contains("\"ev\":\"approvals_carry\"") {
            true => &["\"checked\":", "\"unchecked\":"],
            false => &["\"bytes\":"],
        };
        for key in counts {
            if let Some(at) = l.find(key) {
                let n = l[at..].find([',', '}']).unwrap_or(0);
                l.replace_range(at..at + n, "");
            }
        }
        // the rules of the row
        while let Some(at) = l.find("\"approval-") {
            let n = l[at + 1..].find('"').map_or(l.len() - at, |n| n + 2);
            let n = n + usize::from(l[at + n..].starts_with(','));
            l.replace_range(at..at + n, "");
        }
        out.push(l.replace("[,", "["));
    }
    out.join("\n")
}

/// Those of the approvals `ids` that an answer or one of these files has as checked, and where: a line of `measure`, the
/// list of a handoff, a record of hashes.
fn still_checked(ids: &[String], out: &str, files: &[&String]) -> Vec<String> {
    let of = |l: &str, what: &str| {
        let words: Vec<&str> = l
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .collect();
        let l = ids.iter().filter(|id| words.contains(&id.as_str()));
        l.map(|id| format!("native has {id} as checked in {what}"))
            .collect::<Vec<_>>()
    };
    let out = plain(out);
    let said = out
        .split('\n')
        .filter_map(|l| Some(l.split_once("Approvals (checked")?.1));
    let mut bad: Vec<String> = said.flat_map(|l| of(l, "its answer")).collect();
    for f in files {
        let t = plain(f);
        let l = t
            .split('\n')
            .filter(|l| l.starts_with("approvals_checked: "));
        bad.extend(l.flat_map(|l| of(l, "a handoff")));
        // (the name of a file, and of its folder, holds no id)
        if f.contains("/.sessions/approvals/") {
            bad.extend(of(&t, "a record"));
        }
    }
    bad
}

/// What differs between the two sides of a case, or what is not the answer it names. `mask` takes
/// out of an answer what no two runs have in common.
fn differs(stage: &Stage, dir: &Path, c: &Case, mask: fn(&mut Seen)) -> Option<String> {
    let mut tries = 0;
    loop {
        let (why, slowest) = differs_once(stage, dir, c, mask);
        tries += 1;
        if why.is_none() || slowest < SLOW || tries == 8 {
            return why;
        }
    }
}

/// On a busy machine git can run into the helper's own time limit on one side alone. A pair that
/// differs with a side this slow says nothing, and is run again; a quick one that differs counts.
const SLOW: std::time::Duration = std::time::Duration::from_millis(800);

/// One run of both sides: what differs, and the time the slower side took.
fn differs_once(
    stage: &Stage,
    dir: &Path,
    c: &Case,
    mask: fn(&mut Seen),
) -> (Option<String>, std::time::Duration) {
    let t0 = std::time::Instant::now();
    let mut perl = run(stage, dir, c, Side::Perl);
    let perls = t0.elapsed();
    let mut native = run(stage, dir, c, Side::Native);
    let slowest = perls.max(t0.elapsed() - perls);
    mask(&mut perl);
    mask(&mut native);
    (compare(stage, dir, c, perl, native), slowest)
}

/// What differs between two answers to a case.
pub fn compare(
    stage: &Stage,
    dir: &Path,
    c: &Case,
    mut perl: Seen,
    native: Seen,
) -> Option<String> {
    let mut why = Vec::new();
    if c.warns {
        let all = perl.err.split_inclusive(|&b| b == b'\n');
        let kept = all.filter(|l| !warning(l)).collect::<Vec<_>>().concat();
        if kept == perl.err {
            why.push("the case names a warning of Perl's, which gives none".to_string());
        }
        perl.err = kept;
    }
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let args: Vec<String> = c.args.iter().map(|a| text(a)).collect();
    let bytes = |b: &[u8]| format!("{:?}", OsStr::from_bytes(b));
    let of = |s: &Seen| [format!("{:?}", s.code), bytes(&s.out), bytes(&s.err)];
    let whats = ["exit", "stdout", "stderr"];
    // what the case put there is no answer, and neither is the draft
    let laid = |f: &String| {
        let name = |p: &[u8]| format!("{:?} file ", under(Path::new(""), &filled(stage, p, dir)));
        c.made
            .iter()
            .any(|m| matches!(m, Made::File(p, _) if f.starts_with(&name(p))))
    };
    if let Some([asks, holds, not]) = &c.other {
        let files: Vec<&String> = native.left.iter().filter(|f| !laid(f)).collect();
        why.extend(still_checked(asks, &text(&native.out), &files));
        let shown: Vec<&str> = files.iter().map(|f| f.as_str()).collect();
        let all = format!("{}\n{}", text(&native.out), shown.join("\n"));
        let gone = holds.iter().filter(|h| !all.contains(*h));
        why.extend(gone.map(|h| format!("no {h:?} in native {all}")));
        let odd = not.iter().filter(|h| all.contains(*h));
        why.extend(odd.map(|h| format!("{h:?} in native {all}")));
        if of(&native) == of(&perl) && native.left == perl.left {
            why.push("the case names a difference, and there is none".to_string());
        }
    }
    // where a difference is named, what is said of the approvals may differ, and nothing else
    let named = c.other.is_some();
    let turn = c
        .made
        .iter()
        .any(|m| matches!(m, Made::File(_, t) if text(t).contains("\"handoff_ht\"")));
    for ((what, n), p) in whats.iter().zip(of(&native)).zip(of(&perl)) {
        let same = n == p
            || named
                && *what == "stdout"
                && beside_approvals(&text(&native.out), turn)
                    == beside_approvals(&text(&perl.out), turn);
        if !same {
            why.push(format!("{what}\n    native {n}\n    perl   {p}"));
        }
    }
    let only = |a: &[String], b: &[String]| -> Vec<String> {
        a.iter().filter(|x| !b.contains(x)).cloned().collect()
    };
    let (mut nl, mut pl) = (
        only(&native.left, &perl.left),
        only(&perl.left, &native.left),
    );
    if named {
        // a record of checked approvals that this side does not write, and its folder; one the case laid counts
        let record = |f: &String| f.contains("/.sessions/approvals") && !laid(f);
        pl.retain(|f| !record(f));
        let ((nd, ns), (pd, ps)) = (sizes(&nl), sizes(&pl));
        if nd + ps != pd + ns {
            why.push(format!(
                "the handoff's size: native {nd}, said {ns}; perl {pd}, said {ps}"
            ));
        }
        for l in [&mut nl, &mut pl] {
            *l = l.iter().map(|f| beside_approvals(f, turn)).collect();
        }
    }
    if nl != pl {
        why.push(format!("files\n    native {nl:#?}\n    perl   {pl:#?}"));
    }
    let said = if perl.out.is_empty() {
        &perl.err
    } else {
        &perl.out
    };
    let said = format!("{} {}", perl.code.unwrap_or(-1), text(said));
    let want = text(&filled(stage, c.want.as_bytes(), dir));
    if !said.starts_with(&want) {
        why.push(format!("the case wants {want:?}, perl gives {said:?}"));
    }
    for h in &c.holds {
        if !text(&perl.out).contains(h) {
            why.push(format!("the case wants {h:?} in {:?}", text(&perl.out)));
        }
    }
    let clip = |s: String| s.chars().take(9000).collect::<String>();
    (!why.is_empty()).then(|| format!("{args:?}: {}", clip(why.join("\n  "))))
}

/// Runs the cases, a few at a time, each in a folder of its own.
pub fn same(stage: &Stage, cases: &[Case]) {
    same_but(stage, cases, |_| {});
}

/// `same` with the answers masked first.
pub fn same_but(stage: &Stage, cases: &[Case], mask: fn(&mut Seen)) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let bad = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(c) = cases.get(i) else { break };
                    let dir = stage.dir.join(format!("c{i}"));
                    if let Some(d) = differs(stage, &dir, c, mask) {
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
