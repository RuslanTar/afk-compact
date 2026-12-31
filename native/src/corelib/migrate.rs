//! migrate: the copy of an old default state folder into the new one (plugin/helper/cmd/migrate.pl's
//! walk, sessions.pm `live_in`, util.pm `copy_new`). Nothing is deleted, moved or overwritten: a file
//! that is there stays, a link or a special file is skipped, and a copy that fails leaves nothing
//! under the file's name.

use super::util;
use crate::exit::{self, Cleanup};
use crate::jsonc::{self, PStr};
use crate::lock;
use crate::plat::fs::{self, Died};
use crate::sha;
use std::fs::{File, Metadata};
use std::io::{ErrorKind, Read, Write};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The old folder of which setting: what `walk` leaves out of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Old {
    Handoffs,
    Disposable,
}

impl Old {
    /// %LEFT_OUT: unfinished drafts, the watcher's folder, live records and pin locks.
    fn leaves_out(self, rel: &[u8], dir: bool) -> bool {
        if self == Old::Disposable {
            return false;
        }
        if dir {
            let last = rel.rsplit(|c| *c == b'/').next();
            return rel == b".watch" || rel == b".sessions/by-pid" || last == Some(b".staging");
        }
        let name = pin_name(rel).and_then(|n| n.strip_suffix(b".lock"));
        name.is_some_and(|n| !n.is_empty())
    }
}

/// The name of a file right under `.sessions`.
fn pin_name(rel: &[u8]) -> Option<&[u8]> {
    rel.strip_prefix(b".sessions/")
        .filter(|n| !n.contains(&b'/'))
}

/// `_live_file`: the running session whose pin or lineage file this is.
fn live_file<'a>(rel: &'a [u8], live: &[PStr]) -> Option<&'a [u8]> {
    let name = pin_name(rel)?.strip_suffix(b".json")?;
    let short = name.strip_suffix(b".lineage").filter(|n| !n.is_empty());
    let sid = short.unwrap_or(name);
    let is = |s: &PStr| util::eq(s, &PStr::bytes(sid));
    (!sid.is_empty() && live.iter().any(is)).then_some(sid)
}

/// What `walk` found and did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// Files the new folder has not, and their bytes.
    pub files: usize,
    pub bytes: u64,
    /// There already, with the same bytes.
    pub same: usize,
    /// There already and not the same (or not to be compared): left as they are.
    pub differ: Vec<Vec<u8>>,
    /// Links and special files.
    pub skipped: usize,
    pub left_out: usize,
    pub copied: usize,
    pub failed: Vec<Vec<u8>>,
    /// Files of running sessions, by the first 8 characters of the session id.
    pub live: std::collections::BTreeMap<Vec<u8>, usize>,
}

/// One walk's folders and rules.
pub struct Walk<'a> {
    pub kind: Old,
    pub old: &'a [u8],
    pub new: &'a [u8],
    /// The new folder's real path, which may lie in the old one.
    pub skip: Option<&'a [u8]>,
    pub apply: bool,
    /// The running sessions' ids.
    pub live: &'a [PStr],
}

impl Walk<'_> {
    /// `_walk`: one folder of the old root (`rel` empty: the root itself), depth first, by the names'
    /// bytes.
    pub fn folder(&self, rel: &[u8], out: &mut Found) {
        let under = |root: &[u8], rel: &[u8]| match rel {
            b"" => root.to_vec(),
            r => util::join(&[root, b"/", r]),
        };
        let names = match list(&under(self.old, rel)) {
            Ok(l) => l,
            Err(e) => {
                let shown = if rel.is_empty() { b"." } else { rel };
                let why = fs::os_reason(&e);
                let line =
                    util::join(&[shown, b"/ (cannot read: ", why.trim_end().as_bytes(), b")"]);
                out.failed.push(line);
                return;
            }
        };
        for name in names {
            let at = if rel.is_empty() {
                name
            } else {
                util::join(&[rel, b"/", &name])
            };
            self.entry(at, out);
        }
    }

    fn entry(&self, rel: Vec<u8>, out: &mut Found) {
        let src = util::join(&[self.old, b"/", &rel]);
        let Ok(m) = std::fs::symlink_metadata(fs::path(&src)) else {
            return;
        };
        if !m.is_file() && !m.is_dir() {
            out.skipped += 1;
            return;
        }
        if self.kind.leaves_out(&rel, m.is_dir()) {
            out.left_out += 1;
            return;
        }
        if m.is_dir() {
            let real = fs::real_path(&src);
            if real.is_none() || real.as_deref() != self.skip {
                self.folder(&rel, out);
            }
            return;
        }
        if let Some(sid) = live_file(&rel, self.live) {
            *out.live
                .entry(sid[..sid.len().min(8)].to_vec())
                .or_default() += 1;
            return;
        }
        let dst = util::join(&[self.new, b"/", &rel]);
        if let Ok(d) = std::fs::symlink_metadata(fs::path(&dst)) {
            let same = d.is_file() && d.len() == m.len() && {
                let hash = |p: &[u8]| sha::hex256_file(&fs::path(p));
                hash(&dst).is_some_and(|h| hash(&src) == Some(h))
            };
            if same {
                out.same += 1;
            } else {
                out.differ.push(rel);
            }
            return;
        }
        out.files += 1;
        out.bytes += m.len();
        if !self.apply {
            return;
        }
        match copy_new(&src, &dst, &Stat::of(&m)) {
            Ok(true) => out.copied += 1,
            // it appeared meanwhile
            Ok(false) => out.differ.push(rel),
            Err(e) => {
                let why = e.0.trim_ascii_end();
                out.failed.push(util::join(&[&rel, b" (", why, b")"]));
            }
        }
    }
}

/// The names in a folder, sorted by their bytes.
fn list(dir: &[u8]) -> std::io::Result<Vec<Vec<u8>>> {
    let all = std::fs::read_dir(fs::path(dir))?.flatten();
    let mut out: Vec<Vec<u8>> = all.map(|e| fs::os_text(&e.file_name())).collect();
    out.sort();
    Ok(out)
}

/// sessions::live_in: the ids of the sessions with a record of a running process in one folder.
pub fn live_in(by_pid: &[u8]) -> Vec<PStr> {
    // `<digits>-<digits>.<live|ended>-<sid8>.json`, a final newline allowed: `<key>`, `<sid8>`
    fn parts<'a>(name: &'a [u8], kind: &[u8]) -> Option<(&'a [u8], &'a [u8])> {
        let name = name.strip_suffix(b"\n").unwrap_or(name);
        let (pid, rest) = util::digits(name);
        let (start, rest) = util::digits(rest.strip_prefix(b"-")?);
        let sid8 = rest.strip_prefix(kind)?.strip_suffix(b".json")?;
        let ok = !pid.is_empty() && !start.is_empty() && !sid8.is_empty() && !sid8.contains(&b'.');
        ok.then(|| (&name[..pid.len() + 1 + start.len()], sid8))
    }
    let names = util::list_dir(by_pid);
    let ended: Vec<_> = names.iter().filter_map(|n| parts(n, b".ended-")).collect();
    let live = |name: &Vec<u8>| -> Option<PStr> {
        let key = parts(name, b".live-")?;
        if ended.contains(&key) {
            return None;
        }
        let raw = fs::read_file(&util::join(&[by_pid, b"/", name]), None)?;
        let rec = jsonc::decode(&raw).ok().filter(util::is_hash)?;
        let pid = rec.get("pid").and_then(util::scalar)?;
        let start = rec.get("pid_lstart").and_then(util::scalar);
        let start = start.map(|s| String::from_utf8_lossy(&s.b).into_owned());
        lock::alive(&pid.b, start.as_deref()).then(|| util::plain_at(&rec, "session_id"))?
    };
    names.iter().filter_map(live).collect()
}

/// What a copy keeps of a file and holds it to; times in whole seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stat {
    size: u64,
    read: i64,
    written: i64,
    /// The owner's bits, or 0600 without any.
    mode: u32,
}

impl Stat {
    #[cfg(unix)]
    fn of(m: &Metadata) -> Stat {
        use std::os::unix::fs::MetadataExt;
        let mode = match m.mode() & 0o700 {
            0 => 0o600,
            own => own,
        };
        Stat {
            size: m.len(),
            read: m.atime(),
            written: m.mtime(),
            mode,
        }
    }

    #[cfg(windows)]
    fn of(m: &Metadata) -> Stat {
        use std::os::windows::fs::MetadataExt;
        Stat {
            size: m.len(),
            read: crate::timefmt::filetime_to_epoch(m.last_access_time()),
            written: crate::timefmt::filetime_to_epoch(m.last_write_time()),
            mode: 0o600,
        }
    }

    /// The same size and time of writing.
    fn same(&self, o: &Stat) -> bool {
        self.size == o.size && self.written == o.written
    }
}

fn at(s: i64) -> SystemTime {
    let d = Duration::from_secs(s.unsigned_abs());
    if s < 0 {
        UNIX_EPOCH - d
    } else {
        UNIX_EPOCH + d
    }
}

/// A test switch that is a count.
fn seam_count(name: &str) -> Option<u64> {
    let v = crate::seams::get(name)?.into_string().ok()?;
    let digits = !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit());
    digits.then(|| v.parse().ok())?
}

/// util::copy_new: false when `dst` exists. The bytes go to a name of their own beside `dst`
/// (`.<name>.part-<pid>-<n>`), which a hard link then names `dst` too, so nothing is replaced and no
/// part of a file is ever under its name. A `src` that is not as `expect` says, or changes while it is
/// copied, fails. On a signal the part goes too (exit.rs), where Perl leaves it.
fn copy_new(src: &[u8], dst: &[u8], expect: &Stat) -> Result<bool, Died> {
    let to = fs::path(dst);
    if std::fs::symlink_metadata(&to).is_ok() {
        return Ok(false);
    }
    let mut from = File::open(fs::path(src)).map_err(|e| Died::at("open", src, &e))?;
    let first = from.metadata().ok().map(|m| Stat::of(&m));
    let dir = fs::dirname(dst);
    fs::mkdir_p(&dir)?;
    let (part, mut out) = part_file(&dir, dst, expect.mode)?;
    let tmp = fs::path(&part);
    let token = exit::register(Cleanup::RemoveFile(tmp.clone()));
    let done = (|| {
        let total = pour(&mut from, &mut out, src)?;
        let last = from.metadata().ok().map(|m| Stat::of(&m));
        let whole = first
            .zip(last)
            .is_some_and(|(a, b)| a.same(&b) && total == b.size && b.same(expect));
        if !whole {
            return Err(Died::from("changed while it was copied".to_string()));
        }
        let times = std::fs::FileTimes::new().set_accessed(at(expect.read));
        let _ = out.set_times(times.set_modified(at(expect.written)));
        lock::close(out).map_err(|e| Died::at("close", &part, &e))?;
        util::set_mode(&tmp, expect.mode);
        match std::fs::hard_link(&tmp, &to) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(Died::at("link", dst, &e)),
        }
    })();
    let _ = std::fs::remove_file(&tmp);
    let _ = exit::unregister(token);
    done
}

/// A new file beside `dst`.
fn part_file(dir: &[u8], dst: &[u8], mode: u32) -> Result<(Vec<u8>, File), Died> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(mode);
    }
    #[cfg(not(unix))]
    let _ = mode;
    for _ in 0..5 {
        let n = u32::from_str_radix(&sha::rand_hex(8), 16).unwrap_or(0) % 1_000_000_000;
        let end = format!(".part-{}-{n}", std::process::id());
        let name = util::join(&[dir, b"/.", &fs::basename(dst), end.as_bytes()]);
        match o.open(fs::path(&name)) {
            Ok(f) => return Ok((name, f)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(Died::at("create", &name, &e)),
        }
    }
    let what = [b"create a temp name beside ", dst, b": none free"].concat();
    Err(Died(what))
}

/// All of `from` into `out`: how many bytes.
fn pour(from: &mut File, out: &mut File, src: &[u8]) -> Result<u64, Died> {
    // test mode: a disk that is full after so many blocks; a writer still at the file after so many
    let full = seam_count("STORE_TEST_COPY_FAIL_AFTER");
    let mut grows = seam_count("STORE_TEST_COPY_GROW_AFTER");
    let mut buf = vec![0u8; 1 << 16];
    let (mut total, mut blocks) = (0, 0);
    loop {
        let n = match from.read(&mut buf) {
            Ok(0) => return Ok(total),
            Ok(n) => n,
            Err(e) => return Err(Died::at("read", src, &e)),
        };
        if let Some(full) = full {
            if blocks >= full {
                return Err(Died::from("write: no space left (test)".to_string()));
            }
            blocks += 1;
        }
        let write = |e: std::io::Error| Died::from(format!("write: {}", fs::os_reason(&e)));
        out.write_all(&buf[..n]).map_err(write)?;
        total += n as u64;
        if let Some(after) = grows {
            if blocks >= after {
                grows = None;
                let more = std::fs::OpenOptions::new().append(true).open(fs::path(src));
                let _ = more.and_then(|mut f| f.write_all(b"more\n"));
            }
            blocks += 1;
        }
    }
}
