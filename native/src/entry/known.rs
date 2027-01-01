//! SEL-7: whether the native file runs on this machine. The main session start asks it, by a start that
//! does no work; a bad answer leaves a marker, and while that counts every call runs in Perl. The sh
//! shim's store_fits and scripts/native-probe.pl do the same, with the same marker.

use super::sys::{self, Io, Start};
use super::words::{Env, Reader, command_line};
use super::{missing, paths};
use std::fs::Metadata;
use std::path::{Path, PathBuf};

/// The file's own time to answer, in ms (native-probe.pl's $RUN_S).
const RUN_MS: u32 = 500;
/// How the native helper ends when it is started with no arguments (native/src/main.rs).
const ANSWER: u32 = 64;

/// A native file and where its marker lies.
pub struct Native {
    file: String,
    /// What starts it: the program and the script, when the manifest names an interpreter.
    program: String,
    script: Option<String>,
    /// The state home, which must be there; the folders below it; the marker's name.
    top: PathBuf,
    below: Vec<String>,
    name: String,
}

enum Answer {
    Good,
    Bad,
    /// The file changed meanwhile or is gone.
    Nobody,
}

/// None: no folder for a marker, so the file is not asked.
pub fn native(env: &Env, name: &str, program: &str, script: Option<&str>) -> Option<Native> {
    let file = script.unwrap_or(program).to_string();
    let (top, state) = match paths::xdg(env) {
        Some(x) => (x, name.to_string()),
        None => (paths::home(env)?, format!(".local/state/{name}")),
    };
    let whole = format!("{state}/native/{}", paths::mirrored(&file)?);
    let mut below: Vec<String> = whole
        .split('/')
        .filter(|p| !p.is_empty())
        .map(Into::into)
        .collect();
    let marker = below.pop()?;
    Some(Native {
        file,
        program: program.into(),
        script: script.map(Into::into),
        top: (top + "/").into(),
        below,
        name: marker,
    })
}

impl Native {
    fn marker(&self) -> PathBuf {
        let mut p = self.top.clone();
        p.extend(&self.below);
        p.join(&self.name)
    }

    /// The marker counts: this user's own empty file, no link, no older than the native file, with no
    /// link at the plugin's state folder and `native`.
    pub fn bad(&self) -> bool {
        let m = self.marker();
        let dirs = self.below.iter().position(|d| d == "native").unwrap_or(0);
        let state = self.below[..dirs].iter().collect::<PathBuf>();
        let (Some(mark), Ok(file)) = (own_empty(&m), std::fs::metadata(&self.file)) else {
            return false;
        };
        let newer = match (mark.modified(), file.modified()) {
            (Ok(mark), Ok(file)) => mark >= file,
            _ => false,
        };
        let state = self.top.join(state);
        newer && plain_dir(&state) && plain_dir(&state.join("native"))
    }

    /// Asks the file and keeps the answer. True: it does not run here.
    pub fn ask(&self, env: &Env) -> bool {
        let known = self.bad();
        let before = ident(&self.file);
        let answer = match &before {
            Some(_) => self.start(env),
            None => Answer::Nobody,
        };
        if ident(&self.file) == before {
            match answer {
                Answer::Good => self.forget(),
                Answer::Bad => self.mark(),
                Answer::Nobody => {}
            }
        }
        known || matches!(answer, Answer::Bad)
    }

    fn start(&self, env: &Env) -> Answer {
        let mut env = env.clone();
        // no test's own call: it leaves the test seams' files alone
        env.unset("STORE_TEST_MODE");
        let args: Vec<String> = self.script.iter().cloned().collect();
        let Some(line) = command_line(&self.program, &args, Reader::Native) else {
            return Answer::Nobody;
        };
        let start = Start {
            file: &self.program,
            line,
            env: &env,
            io: [Io::Nul; 3],
        };
        match sys::start(start).map(|kid| kid.ends_within(RUN_MS)) {
            Ok(Some(ANSWER)) => Answer::Good,
            _ => Answer::Bad,
        }
    }

    /// Makes the marker, in folders of this user's own; nothing in a git work tree or a `.planning`
    /// folder, nor for a file dated in the future, whose marker would never count.
    pub fn mark(&self) {
        let future = std::fs::metadata(&self.file)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t > std::time::SystemTime::now());
        if future || self.bad() {
            return;
        }
        let Some((dir, _held)) = self.walk(true) else {
            return;
        };
        let m = dir.join(&self.name);
        if std::fs::symlink_metadata(&m).is_ok() {
            if own_empty(&m).is_none() {
                return;
            }
            let _ = std::fs::remove_file(&m);
        }
        let _ = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&m);
    }

    /// Takes the marker away.
    fn forget(&self) {
        let Some((dir, _held)) = self.walk(false) else {
            return;
        };
        let m = dir.join(&self.name);
        if own_empty(&m).is_some() {
            let _ = std::fs::remove_file(&m);
        }
    }

    /// The marker's folder, each part below the state home a real folder of this user's, held open
    /// without the right to delete it, so nobody puts another in its place meanwhile. `make`: a part
    /// that is missing is made.
    fn walk(&self, make: bool) -> Option<(PathBuf, Vec<std::fs::File>)> {
        let mut at = std::fs::canonicalize(&self.top).ok()?;
        let mut all = at.clone();
        all.extend(&self.below);
        if !missing::safe(&all.to_string_lossy()) {
            return None;
        }
        let mut held = Vec::new();
        for p in &self.below {
            at.push(p);
            if make && std::fs::symlink_metadata(&at).is_err() {
                let _ = std::fs::create_dir(&at);
            }
            let dir = sys::hold_dir(&at).ok()?;
            if !plain_dir(&at) || !sys::owned(&at) {
                return None;
            }
            held.push(dir);
        }
        Some((at, held))
    }
}

/// What tells one state of the file from another.
fn ident(
    file: &str,
) -> Option<(
    u64,
    Option<std::time::SystemTime>,
    Option<std::time::SystemTime>,
)> {
    let m = std::fs::metadata(file).ok()?;
    Some((m.len(), m.modified().ok(), m.created().ok()))
}

fn plain_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !sys::is_link(&m))
}

fn own_empty(p: &Path) -> Option<Metadata> {
    let m = std::fs::symlink_metadata(p).ok()?;
    (m.is_file() && !sys::is_link(&m) && m.len() == 0 && sys::owned(p)).then_some(m)
}
