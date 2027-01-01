//! wait_scan: what `wait` looks at (plugin/helper/lib/skills/wait.pm): pids, files, and the new lines of a
//! growing file.

use super::cli::End;
use super::live;
use super::sutil::{glue, text};
use crate::corelib::idrange;
use crate::jsonc::{self, PStr};
use crate::plat::fs;
use crate::rx::{Hay, Rx};
use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom};

/// The time `wait` lives by: seconds that only grow, and a sleep. The tests bring their own.
pub trait Clock {
    fn now(&mut self) -> f64;
    fn sleep(&mut self, s: f64);
}

fn refuse(why: &str, path: &PStr) -> End {
    End::Refused {
        why: glue(&[&why, &" ", path]),
        after: Vec::new(),
    }
}

// ------------------------------------------------------------------ pids

/// A process that is waited for, or that must keep running. The command line names it, never a record: on
/// Windows its number is a Windows pid.
pub struct Pid {
    /// Its digits.
    pub pid: PStr,
    /// When it started, in seconds.
    pub start: Option<f64>,
    /// The start time came with the condition.
    pub given: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    Alive,
    Gone,
    Reused,
}

fn start_of(pid: &PStr) -> Option<f64> {
    let n = std::str::from_utf8(&pid.b).ok()?.parse().ok()?;
    live::start_epoch(n).map(|e| e as f64)
}

/// `_running`: a child of this process that has ended is reaped first, else it reads as running: a shell
/// that started a job and then became this helper has made it the job's parent.
fn running(pid: &PStr) -> bool {
    #[cfg(unix)]
    if let Some(n) = std::str::from_utf8(&pid.b)
        .ok()
        .and_then(|p| p.parse().ok())
    {
        // SAFETY: no pointer is read (a null status); a pid that is no child of ours is an error, and
        // `wait` starts no process that std would wait for.
        unsafe { libc::waitpid(n, std::ptr::null_mut(), libc::WNOHANG) };
    }
    live::runs(&pid.b)
}

/// `_pid_state`. Without a start time the one at the first check counts; start times are whole seconds.
pub fn pid_state(p: &mut Pid, notes: &mut Vec<&'static str>, first: bool) -> State {
    let runs = |p: &Pid| running(&p.pid);
    if !runs(p) {
        return State::Gone;
    }
    if first && !p.given {
        p.start = start_of(&p.pid);
        note(notes, "pid-unanchored");
        return State::Alive;
    }
    let Some(start) = p.start else {
        return State::Alive;
    };
    match start_of(&p.pid) {
        None if runs(p) => State::Alive,
        None => State::Gone,
        Some(now) if (now - start).abs() <= 1.0 => State::Alive,
        Some(_) => State::Reused,
    }
}

/// A note, once.
pub fn note(notes: &mut Vec<&'static str>, n: &'static str) {
    if !notes.contains(&n) {
        notes.push(n);
    }
}

// ------------------------------------------------------------------ files

/// `_kind_of`: false for a file that is not there. Anything but a regular file is refused, unopened.
pub fn there(path: &PStr) -> Result<bool, End> {
    match std::fs::metadata(fs::path(&path.b)) {
        Ok(m) if m.is_file() => Ok(true),
        Ok(_) => Err(refuse("not-regular", path)),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Ok(false),
        Err(_) => Err(refuse("unreadable", path)),
    }
}

/// The file opened to be read, never waiting: a FIFO may have taken its place since [`there`].
fn open(path: &PStr) -> std::io::Result<File> {
    let mut o = File::options();
    o.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut o, libc::O_NONBLOCK);
    o.open(fs::path(&path.b))
}

/// What a line must hold.
pub enum Want {
    /// The caller's pattern.
    Marker(Box<Rx>),
    /// An active end marker of the spec: its pattern, and whether it means killed.
    Exit(Vec<(Rx, bool)>),
}

/// A line that holds it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hit {
    pub line: Option<u64>,
    pub found: Option<PStr>,
    /// The exit code, as Perl prints the number.
    pub rc: Option<String>,
    pub killed: bool,
    pub notes: Vec<&'static str>,
}

/// The longest line that is read.
const LINE_MAX: usize = 1 << 22;

/// A file that is read as it grows: how far, and its last line while that has no end.
pub struct Growing {
    pub path: PStr,
    pub want: Want,
    /// When it last changed its size, on the wait's clock.
    pub grew_at: Option<f64>,
    seen_missing: bool,
    /// Its identity, its size at the last look, and how far it was read; None before the first.
    at: Option<(String, u64, u64)>,
    partial: Vec<u8>,
    line: u64,
    /// The line that is under way is not read.
    skip: bool,
}

/// `0 + $1` of a marker's digits, as text.
fn number(digits: &PStr) -> String {
    let t = String::from_utf8_lossy(&digits.b).into_owned();
    jsonc::fmt_num(jsonc::perl_num_from_literal(&t))
}

impl Want {
    fn hit(&self, line: &[u8], n: u64) -> Option<Hit> {
        let l = line.strip_suffix(b"\r").unwrap_or(line);
        let l = text(&PStr::bytes(l));
        let hay = Hay::new(&l);
        match self {
            Want::Marker(re) => {
                let m = idrange::captures(re, &hay, 0)?;
                Some(Hit {
                    line: Some(n),
                    found: idrange::group(&l, &m, 0),
                    ..Hit::default()
                })
            }
            Want::Exit(l_res) => l_res.iter().find_map(|(re, killed)| {
                let m = idrange::captures(re, &hay, 0)?;
                let rc = idrange::group(&l, &m, 1);
                if !killed && rc.is_none() {
                    return None;
                }
                Some(Hit {
                    line: Some(n),
                    rc: rc.filter(|_| !killed).map(|d| number(&d)),
                    killed: *killed,
                    ..Hit::default()
                })
            }),
        }
    }
}

impl Growing {
    pub fn new(path: PStr, want: Want) -> Growing {
        Growing {
            path,
            want,
            grew_at: None,
            seen_missing: false,
            at: None,
            partial: Vec::new(),
            line: 0,
            skip: false,
        }
    }

    /// One look: None while the file is missing or holds nothing new that counts.
    pub fn look(
        &mut self,
        first_max: u64,
        notes: &mut Vec<&'static str>,
        clock: &mut dyn Clock,
    ) -> Result<Option<Hit>, End> {
        if !there(&self.path)? {
            self.seen_missing = true;
            return Ok(None);
        }
        let mut own = Vec::new();
        let r = self.scan(first_max, notes, &mut own, clock)?;
        if let Some(hit) = r {
            return Ok(Some(Hit { notes: own, ..hit }));
        }
        for n in own {
            note(notes, n);
        }
        Ok(None)
    }

    /// `_scan`: the bytes since the last look, line by line. A shrunk or another file is read from its
    /// start; the first look covers `first_max` bytes at most. The last line counts once it has its
    /// end, for an end marker also without: the runtime writes its own so.
    fn scan(
        &mut self,
        first_max: u64,
        notes: &mut Vec<&'static str>,
        own: &mut Vec<&'static str>,
        clock: &mut dyn Clock,
    ) -> Result<Option<Hit>, End> {
        let bad = |p: &PStr| refuse("unreadable", p);
        let mut f = open(&self.path).map_err(|_| bad(&self.path))?;
        let size = match f.metadata() {
            Ok(m) if m.is_file() => m.len(),
            _ => return Err(refuse("not-regular", &self.path)),
        };
        let id = id_of(&f);
        let mut pos = match self.at.take() {
            None => {
                if self.seen_missing && size > 0 {
                    self.grew_at = Some(clock.now());
                }
                let from = size.saturating_sub(first_max);
                if from > 0 {
                    // the line cut there does not count, unless it begins there
                    let mut b = [0];
                    let read = f
                        .seek(SeekFrom::Start(from - 1))
                        .and_then(|_| f.read(&mut b));
                    self.skip = !(read.is_ok_and(|n| n == 1) && b == *b"\n");
                    note(notes, "first-scan-cut");
                }
                from
            }
            Some((was, last, pos)) => {
                let anew = was != id || size < pos;
                if anew {
                    (self.partial, self.line, self.skip) = (Vec::new(), 0, false);
                    own.push("rescanned");
                }
                if anew || size != last {
                    self.grew_at = Some(clock.now());
                }
                if anew { 0 } else { pos }
            }
        };
        f.seek(SeekFrom::Start(pos)).map_err(|_| bad(&self.path))?;
        let mut buf = vec![0; 1 << 20];
        loop {
            let n = f.read(&mut buf).map_err(|_| bad(&self.path))?;
            if n == 0 {
                break;
            }
            pos += n as u64;
            self.at = Some((id.clone(), size, pos));
            let mut all = std::mem::take(&mut self.partial);
            all.extend_from_slice(&buf[..n]);
            let Some(end) = all.iter().rposition(|&c| c == b'\n') else {
                if all.len() > LINE_MAX {
                    self.skip = true;
                } else {
                    self.partial = all;
                }
                continue;
            };
            self.partial = all.split_off(end + 1);
            for l in all[..end].split(|&c| c == b'\n') {
                if std::mem::take(&mut self.skip) {
                    continue;
                }
                self.line += 1;
                if let Some(hit) = self.want.hit(l, self.line) {
                    return Ok(Some(hit));
                }
            }
        }
        self.at = Some((id, size, pos));
        let open = matches!(self.want, Want::Exit(_)) && !self.skip && !self.partial.is_empty();
        Ok(open
            .then(|| self.want.hit(&self.partial, self.line + 1))
            .flatten())
    }
}

/// `"$st[0]:$st[1]"` of the open file.
#[cfg(unix)]
fn id_of(f: &File) -> String {
    use std::os::unix::fs::MetadataExt;
    f.metadata()
        .map_or(String::new(), |m| format!("{}:{}", m.dev(), m.ino()))
}

#[cfg(windows)]
fn id_of(f: &File) -> String {
    fs::open_id(f).unwrap_or_default()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    struct Still;
    impl Clock for Still {
        fn now(&mut self) -> f64 {
            0.0
        }
        fn sleep(&mut self, _: f64) {}
    }

    /// A FIFO with no writer that took the file's place after the look at its name: refused at once.
    #[test]
    fn a_fifo_is_not_waited_for() {
        let name = format!(
            "store-fifo-{}-{}",
            std::process::id(),
            crate::sha::rand_hex(6)
        );
        let p = std::env::temp_dir().join(name);
        let made = std::process::Command::new("mkfifo").arg(&p).status();
        assert!(made.unwrap().success());
        let path = PStr::bytes(p.to_str().unwrap().as_bytes());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut g = Growing::new(path, Want::Exit(Vec::new()));
            let r = g.scan(1, &mut Vec::new(), &mut Vec::new(), &mut Still);
            let _ = tx.send(
                matches!(r, Err(End::Refused { why, .. }) if why.b.starts_with(b"not-regular ")),
            );
        });
        let said = rx.recv_timeout(std::time::Duration::from_secs(60));
        std::fs::remove_file(&p).unwrap();
        assert_eq!(said, Ok(true), "the open waits, or gives another answer");
    }
}
