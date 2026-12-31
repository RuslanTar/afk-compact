//! load_records: the record of a process's first start under a plugin copy, and what keeps their folder
//! small (plugin/helper/lib/plugver.pm note_load, _prune, _drain): `<root>/.sessions/loads/`; a prune that
//! would unlink more than a batch moves the folder to `loads-drop/` and later starts empty that.

use super::plugver::{self, FUTURE_S, Load, RECORD_MAX, WINDOW_S, load, loads, same_machine};
use super::rc::{RunCtx, number};
use super::start_times::{Starts, key_live, start_epochs};
use super::{live_records, sessions, util};
use crate::jsonc::{self, PStr, Val};
use crate::lock::write_excl;
use crate::plat::fs::{self, Died};
use crate::proc::ident;
use crate::timefmt;
use std::cell::{Cell, OnceCell};
use std::collections::HashSet;

const PRUNE_EVERY_S: f64 = 86400.0;
const GROUP_MAX: usize = 64;
const KEEP_MAX: usize = 200;
const PRUNE_BATCH: usize = 500;
const PRUNE_READS: usize = 1000;
/// A lock older than this is a killed hook's.
const LOCK_S: f64 = 120.0;

/// orphans::stash_files as a test: the session's folder holds a stash.
pub type Stashed<'a> = &'a dyn Fn(&[u8]) -> bool;

/// plugver::_seam: `/\A[1-9][0-9]{0,5}\z/`.
fn seam(name: &str, or: usize) -> usize {
    let v = crate::seams::get(name).and_then(|v| v.into_string().ok());
    let ok = |v: &String| {
        (1..=6).contains(&v.len()) && !v.starts_with('0') && v.bytes().all(|c| c.is_ascii_digit())
    };
    v.filter(ok).and_then(|v| v.parse().ok()).unwrap_or(or)
}

fn batch() -> usize {
    seam("STORE_TEST_LOADS_BATCH", PRUNE_BATCH)
}

fn drop_dir(rc: &RunCtx) -> Vec<u8> {
    util::join(&[&plugver::dir(rc), b"-drop"])
}

fn mtime(path: &[u8]) -> Option<f64> {
    let m = std::fs::metadata(fs::path(path)).ok()?;
    Some(super::queue::mtime(&m) as f64)
}

fn starts(all: &[Load]) -> Starts {
    let pids: HashSet<&[u8]> = all.iter().map(|l| util::digits(&l.key).0).collect();
    start_epochs(pids.into_iter())
}

/// The keep rule's two tests on processes, over the records of one folder.
struct Keeper<'a> {
    dir: &'a [u8],
    now: f64,
    starts: Starts,
    /// Records read so far, and the most of them.
    reads: Cell<usize>,
    max: usize,
    machine: &'a OnceCell<Option<String>>,
    /// This system can ask for every pid (not Windows: sessions.rs `placed`).
    any_pid: bool,
}

impl Keeper<'_> {
    /// A record, while there is room to read one.
    fn read(&self, l: &Load) -> Option<Val> {
        self.reads.set(self.reads.get() + 1);
        if self.reads.get() > self.max {
            return None;
        }
        let file = util::join(&[self.dir, b"/", &l.name]);
        let raw = fs::read_file(&file, Some(RECORD_MAX))?;
        jsonc::decode(&raw).ok().filter(util::is_hash)
    }

    /// Windows: a record of this machine whose process does not run by its number, which may be another kind
    /// of pid. It stays, beside the most that are kept; one that is not read is not judged.
    fn unplaced(&self, l: &Load) -> bool {
        if self.any_pid || key_live(&l.key, &self.starts) {
            return false;
        }
        let Some(j) = self.read(l) else { return true };
        let own = self.machine.get_or_init(plugver::machine);
        !sessions::own_kind(&j) && (self.young(l) || same_machine(&j, own.as_deref()))
    }

    /// plugver::_foreign: written on another machine; None: not known, or past the read budget.
    fn foreign(&self, l: &Load) -> Option<bool> {
        let j = self.read(l)?;
        let own = self.machine.get_or_init(plugver::machine);
        Some(!same_machine(&j, own.as_deref()))
    }

    fn young(&self, l: &Load) -> bool {
        self.now - l.epoch <= WINDOW_S
    }

    /// plugver::_runs: its process may still run here.
    fn runs(&self, l: &Load) -> bool {
        key_live(&l.key, &self.starts) && (self.young(l) || self.foreign(l) != Some(true))
    }

    /// plugver::_far: another machine's, from the window.
    fn far(&self, l: &Load) -> bool {
        self.young(l) && !key_live(&l.key, &self.starts) && self.foreign(l) != Some(false)
    }
}

/// plugver::_locked: None when another process holds the lock.
fn locked<T>(rc: &RunCtx, f: impl FnOnce() -> Result<T, Died>) -> Result<Option<T>, Died> {
    let lock = util::join(&[&drop_dir(rc), b"/.lock"]);
    let own = format!("{}\n", std::process::id());
    if !write_excl(&lock, own.as_bytes(), 0o600)? {
        if mtime(&lock).is_some_and(|t| t < (timefmt::clock_ms() / 1000) as f64 - LOCK_S) {
            let _ = std::fs::remove_file(fs::path(&lock));
        }
        return Ok(None);
    }
    let r = f();
    let _ = std::fs::remove_file(fs::path(&lock));
    Ok(r.ok())
}

fn rename(from: &[u8], to: &[u8]) -> bool {
    std::fs::rename(fs::path(from), fs::path(to)).is_ok()
}

fn unlink(dir: &[u8], name: &[u8]) {
    let _ = std::fs::remove_file(fs::path(&util::join(&[dir, b"/", name])));
}

type Machine = OnceCell<Option<String>>;

/// plugver::_prune: at most once a day.
fn prune(
    rc: &RunCtx,
    all: &[Load],
    now: f64,
    machine: &Machine,
    stashed: Stashed,
) -> Result<(), Died> {
    let mark = util::join(&[&plugver::dir(rc), b"/.pruned"]);
    if mtime(&mark).is_some_and(|t| t > now - PRUNE_EVERY_S && t <= now + FUTURE_S) {
        return Ok(());
    }
    locked(rc, || prune_locked(rc, all, now, machine, stashed)).map(|_| ())
}

fn prune_locked(
    rc: &RunCtx,
    all: &[Load],
    now: f64,
    machine: &Machine,
    stashed: Stashed,
) -> Result<(), Died> {
    let dir = plugver::dir(rc);
    let groups_max = seam("STORE_TEST_LOADS_GROUPS", GROUP_MAX);
    let keep_max = seam("STORE_TEST_LOADS_KEEP", KEEP_MAX);
    let k = Keeper {
        dir: &dir,
        now,
        starts: starts(all),
        reads: Cell::new(0),
        max: seam("STORE_TEST_LOADS_READS", PRUNE_READS),
        machine,
        any_pid: !cfg!(windows),
    };
    let (mut groups, mut recent, mut run, mut far) = (0, 0, 0, 0);
    let mut seen: HashSet<(Vec<u8>, Vec<u8>)> = HashSet::new();
    // true the first `max` times it is asked
    let room = |n: &mut usize, max: usize| {
        *n += 1;
        *n <= max
    };
    let mut keep = |l: &&Load| {
        if run < keep_max && k.runs(l) {
            run += 1;
            return true;
        }
        if k.unplaced(l) {
            return true;
        }
        if l.epoch > now + FUTURE_S {
            return false;
        }
        if seen.insert((l.version.clone(), l.tag.clone())) && room(&mut groups, groups_max) {
            return true;
        }
        if k.young(l) && room(&mut recent, keep_max) {
            return true;
        }
        let other = far < keep_max && k.far(l);
        far += usize::from(other);
        other
    };
    let (kept, dropped): (Vec<&Load>, Vec<&Load>) = all.iter().partition(|l| keep(l));
    if dropped.len() <= batch() {
        dropped.iter().for_each(|l| unlink(&dir, &l.name));
    } else {
        let name = format!("/{}-{}", now.trunc(), std::process::id());
        let aside = util::join(&[&drop_dir(rc), name.as_bytes()]);
        if !rename(&dir, &aside) {
            return Ok(());
        }
        fs::mkdir_p(&dir)?;
        for l in kept {
            let at = |d: &[u8]| util::join(&[d, b"/", &l.name]);
            rename(&at(&aside), &at(&dir));
        }
    }
    live_records::prune_records(rc, now, batch(), stashed);
    let mark = util::join(&[&dir, b"/.pruned"]);
    util::write_atomic(&mark, b"\n", 0o600)?;
    let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(now as u64);
    let times = std::fs::FileTimes::new().set_accessed(at).set_modified(at);
    if let Ok(f) = std::fs::File::options().write(true).open(fs::path(&mark)) {
        let _ = f.set_times(times);
    }
    Ok(())
}

/// `/\A\d+-\d+\z/`: a folder a prune moved aside: the time in it.
fn moved_at(name: &[u8]) -> Option<f64> {
    let (at, rest) = util::digits(name);
    let (pid, rest) = util::digits(rest.strip_prefix(b"-")?);
    let ok = !at.is_empty() && !pid.is_empty() && rest.is_empty();
    ok.then(|| crate::lock::perl_numify(at))
}

/// plugver::_drain: a batch of the oldest folder a prune moved aside; back go the records written while it
/// moved and those the keep rule keeps.
fn drain(rc: &RunCtx, now: f64, machine: &Machine) -> Result<(), Died> {
    let drop = drop_dir(rc);
    let any = || {
        util::list_dir(&drop)
            .into_iter()
            .any(|n| moved_at(&n).is_some())
    };
    if !any() {
        return Ok(());
    }
    let one = || {
        let mut names = util::list_dir(&drop);
        names.retain(|n| moved_at(n).is_some());
        let Some(name) = names.into_iter().min() else {
            return Ok(());
        };
        let at = moved_at(&name).unwrap_or(0.0);
        let dir = util::join(&[&drop, b"/", &name]);
        let max = batch();
        let names = util::list_dir_max(&dir, max);
        let mut l: Vec<Load> = names.iter().filter_map(|n| load(n)).collect();
        l.sort_by(|a, b| b.epoch.total_cmp(&a.epoch).then(b.name.cmp(&a.name)));
        let k = Keeper {
            dir: &dir,
            now,
            starts: starts(&l),
            reads: Cell::new(0),
            max: seam("STORE_TEST_LOADS_READS", PRUNE_READS),
            machine,
            any_pid: !cfg!(windows),
        };
        let mut have: HashSet<(Vec<u8>, Vec<u8>)> =
            loads(rc).into_iter().map(|l| (l.version, l.tag)).collect();
        let mut back: HashSet<&[u8]> = HashSet::new();
        for x in &l {
            let moving = x.epoch >= at - 60.0 && x.epoch <= at + FUTURE_S;
            if moving || k.runs(x) || k.unplaced(x) {
                back.insert(&x.name);
                continue;
            }
            if x.epoch > now + FUTURE_S {
                continue;
            }
            if have.insert((x.version.clone(), x.tag.clone())) || k.far(x) {
                back.insert(&x.name);
            }
        }
        let home = plugver::dir(rc);
        for n in &names {
            let to = util::join(&[&home, b"/", n]);
            if back.contains(n.as_slice()) && !fs::path(&to).exists() {
                rename(&util::join(&[&dir, b"/", n]), &to);
            } else {
                unlink(&dir, n);
            }
        }
        if names.len() < max {
            let _ = std::fs::remove_dir(fs::path(&dir));
        }
        Ok(())
    };
    locked(rc, one).map(|_| ())
}

/// plugver::note_load: this process's first start under this plugin copy.
pub fn note_load(
    rc: &mut RunCtx,
    source: &str,
    cwd: Option<&[u8]>,
    stashed: Stashed,
) -> Result<(), Died> {
    if !rc.root_ok("handoff_root") {
        return Ok(());
    }
    let Some(version) = plugver::own_version(rc).filter(|_| rc.claude().found) else {
        return Ok(());
    };
    let key = sessions::key(rc.claude());
    let all = loads(rc);
    let mine = |l: &Load| l.key == key.as_bytes() && l.version == version.b;
    if all.iter().any(mine) {
        return Ok(());
    }
    let now = timefmt::now();
    let machine = OnceCell::new();
    let _ = drain(rc, now, &machine);
    let _ = prune(rc, &all, now, &machine, stashed);
    let (kind, tag) = plugver::scope(rc, cwd);
    let mut rec = vec![("v", number(1))];
    // the pid in its name is a Windows one (live_records.rs `write_live`)
    if cfg!(windows) {
        rec.push(("impl", jsonc::s(crate::lock::NATIVE_WIN)));
    }
    rec.extend([
        ("plugin_version", Val::Str(version.clone())),
        ("plugin_root", Val::Str(PStr::bytes(&rc.ctx.root))),
        ("scope", jsonc::s(kind)),
        ("host", Val::Str(PStr::bytes(ident::host().as_bytes()))),
    ]);
    let own = machine.get_or_init(plugver::machine);
    rec.extend(own.as_ref().map(|m| ("machine", jsonc::s(m))));
    rec.extend([
        ("session_id", Val::Str(PStr::bytes(rc.sid().unwrap_or(b"")))),
        ("source", jsonc::s(source)),
        ("ts", jsonc::s(&timefmt::iso(now, false))),
    ]);
    let mut line = jsonc::encode_bytes(&jsonc::obj(rec));
    line.push(b'\n');
    let name = [
        &b"/"[..],
        now.trunc().to_string().as_bytes(),
        b"_",
        key.as_bytes(),
        b"_",
        &version.b,
        b"_",
        &tag,
        b".json",
    ]
    .concat();
    write_excl(&util::join(&[&plugver::dir(rc), &name]), &line, 0o600)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows: a record whose number no process has is no proof unless the native helper wrote it.
    #[test]
    fn an_unplaced_load_record_stays() {
        let dir = crate::testkit::fresh_dir("loads-unplaced").unwrap();
        let put = |pid: u32, text: &str| {
            let name = format!("1700000000_{pid}-1_1.0.0_00000000.json");
            std::fs::write(dir.join(&name), text).unwrap();
            load(name.as_bytes()).unwrap()
        };
        let perls = put(999_999_999, r#"{"machine":"ab"}"#);
        let native = put(999_999_998, r#"{"machine":"ab","impl":"native-win"}"#);
        let far = put(999_999_997, r#"{"machine":"cd"}"#);
        let machine = OnceCell::from(Some("ab".to_string()));
        let path = fs::os_text(dir.as_os_str());
        let keeper = |any_pid, max| Keeper {
            dir: &path,
            now: 1_792_580_712.0,
            starts: [&perls, &native, &far]
                .iter()
                .map(|l| (util::digits(&l.key).0.to_vec(), Some(0)))
                .collect(),
            reads: Cell::new(0),
            max,
            machine: &machine,
            any_pid,
        };
        let k = keeper(false, 10);
        assert!(k.unplaced(&perls) && !k.runs(&perls));
        assert!(!k.unplaced(&native) && !k.unplaced(&far));
        assert!(keeper(false, 0).unplaced(&native));
        assert!(!keeper(true, 10).unplaced(&perls));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
