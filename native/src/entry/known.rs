//! SEL-7: whether the native file runs on this machine. The main session start asks it, by a start that
//! does no work; a bad answer leaves a marker, and while that counts every call runs in Perl. The sh
//! shim's store_fits and scripts/native-probe.pl do the same, with the same marker.

use super::end::End;
use super::sys::{self, Ended, Fail, FileId, Io, Start};
use super::words::{Env, Reader, command_line};
use super::{missing, paths};
use std::fs::Metadata;
use std::path::{Path, PathBuf};

/// The file's own time to answer, in ms (native-probe.pl's $RUN_S).
pub const RUN_MS: u64 = 500;
/// The whole question's, marker and owner included (its $ALL_S).
pub const ALL_MS: u64 = 700;
/// How the native helper ends when it is started with no arguments (native/src/main.rs).
const ANSWER: u32 = 64;

/// A native file and where its marker lies.
#[derive(Clone)]
pub struct Native {
    file: String,
    /// What starts it: the program and the script, when the manifest names an interpreter.
    program: String,
    script: Option<String>,
    /// None: no folder for a marker. The file is asked all the same, and nothing is kept.
    place: Option<Place>,
    /// The file as it was when this call looked at it.
    seen: Option<FileId>,
}

/// The state home, which must be there; the folders below it; the marker's name.
#[derive(Clone)]
struct Place {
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

pub fn native(env: &Env, name: &str, program: &str, script: Option<&str>) -> Native {
    let file = script.unwrap_or(program).to_string();
    Native {
        place: Place::of(env, name, &file),
        seen: sys::file_id(&file),
        file,
        program: program.into(),
        script: script.map(Into::into),
    }
}

impl Place {
    fn of(env: &Env, name: &str, file: &str) -> Option<Place> {
        let (top, state) = match paths::xdg(env) {
            Some(x) => (x, name.to_string()),
            None => (paths::home(env)?, format!(".local/state/{name}")),
        };
        let whole = format!("{state}/native/{}", paths::mirrored(file)?);
        let mut below: Vec<String> = whole
            .split('/')
            .filter(|p| !p.is_empty())
            .map(Into::into)
            .collect();
        let name = below.pop()?;
        let top = (top + "/").into();
        Some(Place { top, below, name })
    }

    fn marker(&self) -> PathBuf {
        let mut p = self.top.clone();
        p.extend(&self.below);
        p.join(&self.name)
    }

    /// The marker counts: this user's own empty file, no link, no older than the native file, with no
    /// link at the plugin's state folder and `native`.
    fn bad(&self, file: &str) -> bool {
        let dirs = self.below.iter().position(|d| d == "native").unwrap_or(0);
        let state = self.below[..dirs].iter().collect::<PathBuf>();
        let (Some(mark), Ok(file)) = (own_empty(&self.marker()), std::fs::metadata(file)) else {
            return false;
        };
        let newer = match (mark.modified(), file.modified()) {
            (Ok(mark), Ok(file)) => mark >= file,
            _ => false,
        };
        let state = self.top.join(state);
        newer && plain_dir(&state) && plain_dir(&state.join("native"))
    }
}

impl Native {
    pub fn same(&self, other: &Native) -> bool {
        self.file == other.file
    }

    pub fn bad(&self) -> bool {
        self.place.as_ref().is_some_and(|p| p.bad(&self.file))
    }

    /// Asks the file, for its own time and until `end`, and keeps the answer. True: it does not run here.
    pub fn ask(&self, env: &Env, end: End) -> bool {
        let answer = match &self.seen {
            Some(_) => self.start(env, end),
            None => Answer::Nobody,
        };
        match answer {
            Answer::Good => self.forget(),
            Answer::Bad => self.mark(),
            Answer::Nobody => {}
        }
        matches!(answer, Answer::Bad)
    }

    fn start(&self, env: &Env, end: End) -> Answer {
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
            helper: false,
        };
        // the file's time counts from before its start, as native-probe.pl's does from its fork: a start that
        // a scanner holds up is the file's. (When the call's own time is over first, nobody knows.)
        let cut = end.left() < RUN_MS as u32;
        let own = end.sooner(RUN_MS);
        let kid = match sys::start(start) {
            Ok(kid) => kid,
            Err(Fail::File(_)) => return Answer::Bad,
            Err(Fail::Here(_)) => return Answer::Nobody,
        };
        match kid.answers(own) {
            _ if sys::event_seen() => Answer::Nobody,
            Ended::Code(ANSWER) => Answer::Good,
            Ended::Code(_) => Answer::Bad,
            Ended::Late if !cut => Answer::Bad,
            Ended::Late | Ended::Unknown => Answer::Nobody,
        }
    }

    /// The file is still the one this call looked at. Asked when the marker's folder is held, right before
    /// anything there changes.
    fn same_file(&self) -> bool {
        self.seen.is_some() && sys::file_id(&self.file) == self.seen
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
        let Some(place) = &self.place else { return };
        let Some((dir, _held)) = place.walk(true).filter(|_| self.same_file()) else {
            return;
        };
        let m = dir.join(&place.name);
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
        let Some(place) = &self.place else { return };
        let Some((dir, _held)) = place.walk(false).filter(|_| self.same_file()) else {
            return;
        };
        let m = dir.join(&place.name);
        if own_empty(&m).is_some() {
            let _ = std::fs::remove_file(&m);
        }
    }
}

impl Place {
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

fn plain_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !sys::is_link(&m))
}

fn own_empty(p: &Path) -> Option<Metadata> {
    let m = std::fs::symlink_metadata(p).ok()?;
    (m.is_file() && !sys::is_link(&m) && m.len() == 0 && sys::owned(p)).then_some(m)
}
