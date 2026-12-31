//! orphans: the stash index and the cross-session finish (plugin/helper/lib/orphans.pm, whose header
//! gives the files and the rule for which session may be finished). `mark`, which the PostCompact hook
//! calls, is not here.

use super::rc::RunCtx;
use super::reconcile::{self, Ask, Counts};
use super::{rc, sessions, util};
use crate::args;
use crate::jsonc::{self, Num, PStr, Val};
use crate::lock::{self, LockErr, Owner};
use crate::plat::fs::{self, Died};
use crate::timefmt;
use std::collections::HashSet;

/// One hook pass (orphans.pm's $PASS_MS), and how many sessions it finishes at most.
pub const PASS_MS: i64 = 1000;
pub const MAX_SIDS: usize = 3;

/// Runs in the finished session's context once its reconcile is done: the result, the session's newest
/// PostCompact meta, the ms left.
pub type After<'a> = dyn FnMut(&mut RunCtx, &Counts, &Val, i64) + 'a;

fn dir(rc: &RunCtx) -> Option<Vec<u8>> {
    Some(util::join(&[rc.watch()?, b"/.orphans"]))
}

fn under(dir: &[u8], name: &[u8]) -> Vec<u8> {
    util::join(&[dir, b"/", name])
}

fn hex(b: &[u8], n: usize) -> bool {
    b.len() == n && b.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

/// `<id6>` in `<id6><end>`: 6 hex, or `h`, 5 hex and maybe `-<n>`.
pub fn id6_of<'a>(name: &'a [u8], end: &[u8]) -> Option<&'a [u8]> {
    let id6 = name.strip_suffix(end)?;
    let content = |rest: &[u8]| {
        let (h, more) = rest.split_at(rest.len().min(5));
        let n = more.strip_prefix(b"-");
        hex(h, 5)
            && (more.is_empty()
                || n.is_some_and(|n| !n.is_empty() && n.iter().all(u8::is_ascii_digit)))
    };
    (hex(id6, 6) || id6.strip_prefix(b"h").is_some_and(content)).then_some(id6)
}

/// `<nonce>` in `<nonce>.mod.md`.
pub fn mod_nonce(name: &[u8]) -> Option<&[u8]> {
    name.strip_suffix(b".mod.md").filter(|n| hex(n, 8))
}

/// orphans::stash_files: the raw stashes in `sid_dir`/pending/.
pub fn stash_files(sid_dir: &[u8]) -> Vec<Vec<u8>> {
    let mut l = util::list_dir(&under(sid_dir, b"pending"));
    l.retain(|f| id6_of(f, b".post.md").is_some() || mod_nonce(f).is_some());
    l
}

/// orphans::unmark: the session's own reconcile drops its marker once no stash is left.
pub fn unmark(rc: &RunCtx, sid: &[u8], sid_dir: &[u8]) -> bool {
    let Some(mark) = dir(rc).map(|d| under(&d, sid)) else {
        return false;
    };
    let mark = fs::path(&mark);
    mark.exists() && stash_files(sid_dir).is_empty() && std::fs::remove_file(mark).is_ok()
}

/// orphans::_test_gap: STORE_TEST_FINISH_GOLIVE=`<sid>=<src>=<dst>` (test mode).
fn test_gap(sid: &[u8]) -> Result<(), Died> {
    let Some(g) = crate::seams::get("STORE_TEST_FINISH_GOLIVE") else {
        return Ok(());
    };
    let g = fs::os_text(&g);
    let mut parts = g.splitn(3, |c| *c == b'=');
    if let (Some(s), Some(src), Some(dst)) = (parts.next(), parts.next(), parts.next())
        && s == sid
        && fs::path(src).is_file()
        && !fs::path(dst).exists()
    {
        util::copy_file(src, dst, false, 0o600)?;
    }
    Ok(())
}

/// orphans::_marked: the other sessions' markers, the oldest first.
fn marked(rc: &RunCtx, me: &[u8]) -> Vec<Vec<u8>> {
    let Some(d) = dir(rc) else { return Vec::new() };
    let mut m: Vec<(u64, Vec<u8>)> = Vec::new();
    for f in util::list_dir(&d) {
        if f.starts_with(b".") || f == me || !args::valid_sid(&f) {
            continue;
        }
        let time = std::fs::metadata(fs::path(&under(&d, &f))).and_then(|m| m.modified());
        let secs = time
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        m.push((secs.map_or(0, |s| s.as_secs()), f));
    }
    m.sort();
    m.into_iter().map(|(_, f)| f).collect()
}

/// How a finish ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finish {
    Finished {
        saved: usize,
        kept: usize,
        left: usize,
    },
    /// The session runs, or came back.
    Live,
    /// Another call has its reconcile lock.
    Locked,
    /// Nothing to do; the lock's record could not be written (a full disk) when there is an error.
    None(Option<Died>),
    /// Perl dies here: the test seam could not do its copy.
    Failed(Died),
}

/// orphans::finish: reconcile in final mode for another session that has ended, in its context.
pub fn finish(rc: &mut RunCtx, sid: &[u8], budget_ms: i64, after: &mut After) -> Finish {
    let t0 = timefmt::clock_ms();
    let Some(sd) = rc.watch().map(|w| under(w, sid)) else {
        return Finish::None(None);
    };
    if !fs::path(&under(&sd, b"pending")).is_dir() {
        return Finish::None(None);
    }
    if !rc.root_ok("handoff_root") || !sessions::ended(rc, sid) {
        return Finish::Live;
    }
    if let Err(e) = test_gap(sid) {
        return Finish::Failed(e);
    }
    let me = rc.sid().unwrap_or(b"").to_vec();
    let me8 = PStr::bytes(&me[..me.len().min(8)]);
    let owner = Owner {
        sid: me,
        actor: b"finish".to_vec(),
    };
    let lock = under(&sd, b"reconcile.lock");
    let out = lock::with_ctx(
        rc,
        &lock,
        &owner,
        0,
        |_, _| {},
        |rc| {
            // the session may have come back between the check and the lock
            if !sessions::ended(rc, sid) {
                return Finish::Live;
            }
            let rec = sessions::records_for(rc, sid).newest;
            let at = |r: &Val, k: &str| r.get(k).cloned().unwrap_or(Val::Null);
            let process = rec.map(|r| (at(&r, "pid"), at(&r, "pid_lstart")));
            rc.as_session(sid, Some(&me8), process, |rc| {
                let meta = newest_meta(&sd);
                let ask = Ask {
                    transcript: at(&meta, "transcript"),
                    cwd: at(&meta, "cwd"),
                    budget_ms,
                    last: true,
                    cutoff: reconcile::cutoff(rc),
                };
                let n = reconcile::run_locked(rc, &ask);
                after(rc, &n, &meta, budget_ms - (timefmt::clock_ms() - t0));
                Finish::Finished {
                    saved: n.saved,
                    kept: n.kept,
                    left: stash_files(&sd).len(),
                }
            })
        },
    );
    match out {
        Ok(f) => f,
        Err(LockErr::Timeout) => Finish::Locked,
        Err(LockErr::Write(e)) => Finish::None(Some(e)),
        Err(LockErr::Open(_)) => Finish::None(None),
    }
}

/// orphans::_newest_meta: the session's newest PostCompact meta; an empty hash with none.
fn newest_meta(sid_dir: &[u8]) -> Val {
    let pending = under(sid_dir, b"pending");
    let mut best: Option<(f64, Val)> = None;
    for f in util::list_dir(&pending) {
        if !f.ends_with(b".post.json") || f.windows(8).any(|w| w == b"mismatch") {
            continue;
        }
        let raw = fs::read_file(&under(&pending, &f), None);
        let j = raw.and_then(|r| jsonc::decode(&r).ok());
        let Some(j) = j.filter(util::is_hash) else {
            continue;
        };
        let t = util::epoch_of(j.get("ts")).unwrap_or(0.0);
        if best.as_ref().is_none_or(|(b, _)| t >= *b) {
            best = Some((t, j));
        }
    }
    best.map_or(Val::Map(Vec::new()), |(_, j)| j)
}

/// A finish pass's options.
#[derive(Clone, Copy, Debug)]
pub struct Pass {
    pub budget_ms: i64,
    pub max_sids: usize,
    /// Every session's folder from the first on, whatever the cursor says and with no limit.
    pub full: bool,
}

/// What a pass did, and the first error of a lock's record.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Total {
    pub finished: usize,
    pub kept: usize,
    pub left: usize,
    pub lock_error: Option<Died>,
    /// Where Perl's pass dies: it ended there, and the caller fails with it.
    pub failed: Option<Died>,
}

struct Passing<'a, 'b> {
    deadline: i64,
    tried: HashSet<Vec<u8>>,
    total: Total,
    after: &'a mut After<'b>,
}

impl Passing<'_, '_> {
    fn late(&self) -> bool {
        self.total.failed.is_some() || timefmt::clock_ms() >= self.deadline
    }

    /// One session: 1 when it was finished.
    fn one(&mut self, rc: &mut RunCtx, sid: &[u8]) -> usize {
        if !self.tried.insert(sid.to_vec()) || self.late() {
            return 0;
        }
        let left_ms = self.deadline - timefmt::clock_ms();
        if left_ms <= 0 {
            return 0;
        }
        let (saved, kept, left) = match finish(rc, sid, left_ms, self.after) {
            Finish::Finished { saved, kept, left } => (saved, kept, left),
            Finish::Failed(e) => {
                self.total.failed = Some(e);
                return 0;
            }
            Finish::None(Some(e)) => {
                self.total.lock_error.get_or_insert(e);
                return 0;
            }
            _ => return 0,
        };
        let row = vec![
            ("sid", Val::Str(PStr::bytes(sid))),
            ("saved", rc::number(saved)),
            ("kept", rc::number(kept)),
            ("left", rc::number(left)),
        ];
        rc.emit("orphan_finished", row);
        self.total.finished += 1;
        self.total.kept += kept;
        self.total.left += left;
        1
    }
}

/// orphans::pass: the marked sessions first, the oldest marker first; then, when the backstop is due or
/// asked for, every `<watch>/*/pending/`.
pub fn pass(rc: &mut RunCtx, o: Pass, after: &mut After) -> Total {
    let (Some(_), Some(me)) = (rc.watch(), rc.sid().map(<[u8]>::to_vec)) else {
        return Total::default();
    };
    let mut p = Passing {
        deadline: timefmt::clock_ms() + o.budget_ms,
        tried: HashSet::new(),
        total: Total::default(),
        after,
    };
    let mut done = 0;
    for sid in marked(rc, &me) {
        if done >= o.max_sids || p.late() {
            break;
        }
        done += p.one(rc, &sid);
    }
    if (o.full || fullscan_due(rc)) && !p.late() {
        let max = (!o.full).then(|| o.max_sids.saturating_sub(done));
        fullscan(rc, &me, &mut p, max, o.full);
    }
    p.total
}

/// orphans::_cursor: the backstop's cursor; an empty hash with none.
fn cursor(rc: &RunCtx) -> Val {
    let raw = dir(rc).and_then(|d| fs::read_file(&under(&d, b".fullscan"), None));
    raw.and_then(|r| jsonc::decode(&r).ok())
        .filter(|j| util::is_hash(j) && util::number_of(j.get("v")) == 1.0)
        .unwrap_or(Val::Map(Vec::new()))
}

/// Whether the cursor is this plugin version's.
fn of_this_version(rc: &RunCtx, c: &Val) -> bool {
    let text = |v: Option<&Val>| v.and_then(util::scalar).unwrap_or_else(|| PStr::ascii(""));
    util::eq(&text(c.get("plugin_version")), &text(Some(&rc.ctx.version)))
}

/// orphans::_fullscan_due: once a plugin version.
fn fullscan_due(rc: &RunCtx) -> bool {
    let c = cursor(rc);
    !of_this_version(rc, &c) || !util::truthy(c.get("done"))
}

/// orphans::_fullscan: the sessions' folders in name order from the cursor on, which is written after
/// each, so the next pass goes on there.
fn fullscan(rc: &mut RunCtx, me: &[u8], p: &mut Passing, max: Option<usize>, from_start: bool) {
    let Some(w) = rc.watch().map(<[u8]>::to_vec) else {
        return;
    };
    let c = cursor(rc);
    let mut last = match c.get("after").and_then(super::reconcile_state::text_of) {
        Some(a) if !from_start && of_this_version(rc, &c) => a.b,
        _ => Vec::new(),
    };
    let mut sids = util::list_dir(&w);
    sids.retain(|s| {
        *s > last
            && s != me
            && args::valid_sid(s)
            && fs::path(&util::join(&[&w, b"/", s, b"/pending"])).is_dir()
    });
    let (mut done, mut complete) = (0, true);
    for sid in sids {
        if p.late() || max.is_some_and(|m| done >= m) {
            complete = false;
            break;
        }
        if !stash_files(&under(&w, &sid)).is_empty() {
            done += p.one(rc, &sid);
        }
        if p.total.failed.is_some() {
            return;
        }
        write_cursor(rc, &sid, false);
        last = sid;
    }
    write_cursor(rc, if complete { b"" } else { &last }, complete);
}

/// orphans::_write_cursor; one that cannot be written is left as it was.
fn write_cursor(rc: &mut RunCtx, after: &[u8], done: bool) {
    let Some(d) = dir(rc) else { return };
    let owner = Owner {
        sid: rc.sid().unwrap_or(b"").to_vec(),
        actor: b"finish".to_vec(),
    };
    let row = jsonc::obj(vec![
        ("v", Val::Num(Num::Iv(1))),
        ("plugin_version", rc.ctx.version.clone()),
        ("done", Val::Bool(done)),
        ("after", Val::Str(PStr::bytes(after))),
    ]);
    let mut line = jsonc::encode_bytes(&row);
    line.push(b'\n');
    let write = || util::write_atomic(&under(&d, b".fullscan"), &line, 0o600);
    let _ = lock::with(&under(&d, b".lock"), &owner, 200, |_| {}, write);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stash_names() {
        let post = |f: &'static str| id6_of(f.as_bytes(), b".post.md");
        assert_eq!(post("a1b2c3.post.md"), Some(&b"a1b2c3"[..]));
        assert_eq!(post("h1b2c3.post.md"), Some(&b"h1b2c3"[..]));
        assert_eq!(post("h1b2c3-12.post.md"), Some(&b"h1b2c3-12"[..]));
        for bad in [
            "a1b2c.post.md",
            "a1b2c3-2.post.md",
            "h1b2c3-.post.md",
            "h1b2c3.post.mismatch.md",
            "h1b2.post.md",
            "a1b2c3.mod.md",
        ] {
            assert_eq!(post(bad), None, "{bad}");
        }
        assert_eq!(mod_nonce(b"a1b2c3d4.mod.md"), Some(&b"a1b2c3d4"[..]));
        assert_eq!(mod_nonce(b"a1b2c3.mod.md"), None);
    }
}
