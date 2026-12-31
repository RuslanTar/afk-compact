//! watch/task_dirs: where a background item's output is and when it last moved (A-11), and the size of the
//! watch folder (A-24) (plugin/helper/lib/watch/rules.pm `task_output`, `progress_mtime`, `project_dirs`,
//! `task_dirs`, `_watch_mb`, `_dir_mb`, `_utc_date`). Read only.

use super::ctx::Ctx;
use super::hook::sid_ok;
use super::io;
use super::values::{at, has, int, int_of, key, num, text};
use crate::corelib::util;
use crate::jsonc::{self, Val};
use crate::plat::fs;
use crate::timefmt;
use std::cell::OnceCell;
use std::time::Instant;

/// rules.pm's $WATCH_MB_CAP: the entries the size walk counts at most.
pub const WATCH_MB_CAP: i64 = 20_000;
/// $WATCH_MB_EVERY_S and $WATCH_MB_SHARE: how long a walk's result is kept, and the walk's share of the
/// time left.
const WATCH_MB_EVERY_S: f64 = 3600.0;
const WATCH_MB_SHARE: f64 = 0.5;

/// `[0-9A-Za-z_-]{1,64}`.
pub fn item_id(b: &[u8]) -> bool {
    let own = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-');
    (1..=64).contains(&b.len()) && b.iter().all(own)
}

/// `-f $p && !-l $p`.
pub fn own_file(p: &[u8]) -> bool {
    std::fs::symlink_metadata(fs::path(p)).is_ok_and(|m| m.is_file())
}

fn is_dir(p: &[u8]) -> bool {
    fs::path(p).is_dir()
}

/// `(stat $p)[9]`.
pub fn mtime(p: &[u8]) -> Option<f64> {
    let m = std::fs::metadata(fs::path(p)).and_then(|m| m.modified());
    let d = m.ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(d.as_secs() as f64)
}

/// A session's folders of Claude Code's, looked up once a call.
pub struct Places<'a> {
    ctx: &'a Ctx,
    tasks: OnceCell<Vec<Vec<u8>>>,
}

impl<'a> Places<'a> {
    pub fn new(ctx: &'a Ctx) -> Places<'a> {
        Places {
            ctx,
            tasks: OnceCell::new(),
        }
    }

    fn sid(&self) -> Option<&[u8]> {
        self.ctx.sid.as_deref().filter(|s| sid_ok(Some(s)))
    }

    /// The transcript path up to `/<sid>.jsonl`.
    fn transcript_dir(&self, sid: &[u8]) -> Option<Vec<u8>> {
        let path = text(&self.ctx.payload, "transcript_path")?;
        let end = util::join(&[b"/", sid, b".jsonl"]);
        path.strip_suffix(end.as_slice()).map(<[u8]>::to_vec)
    }

    /// rules.pm `project_dirs`: the folder of the session's transcript; without a transcript path every
    /// project folder that holds a folder of the session id.
    pub fn project_dirs(&self) -> Vec<Vec<u8>> {
        let Some(sid) = self.sid() else {
            return Vec::new();
        };
        let own = self.transcript_dir(sid);
        if let Some(d) = own.filter(|d| !d.is_empty() && !d.contains(&b'\n')) {
            return vec![d];
        }
        let config = util::env("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty());
        let config = config.unwrap_or_else(|| {
            let home = util::env("HOME").unwrap_or_default();
            util::join(&[&home, b"/.claude"])
        });
        let base = util::join(&[&config, b"/projects"]);
        let all = util::list_dir(&base).into_iter();
        let all = all.map(|e| util::join(&[&base, b"/", &e]));
        all.filter(|d| is_dir(&util::join(&[d, b"/", sid])))
            .collect()
    }

    /// rules.pm `task_dirs`: the folders of the session's task output files.
    pub fn task_dirs(&self) -> &[Vec<u8>] {
        self.tasks.get_or_init(|| self.find_task_dirs())
    }

    fn find_task_dirs(&self) -> Vec<Vec<u8>> {
        let (Some(sid), Some(uid)) = (self.sid(), fs::real_uid()) else {
            return Vec::new();
        };
        let base = util::env("CLAUDE_CODE_TMPDIR").filter(|b| !b.is_empty());
        let mut base = base.unwrap_or_else(|| b"/tmp".to_vec());
        while base.last() == Some(&b'/') {
            base.pop();
        }
        let root = util::join(&[&base, format!("/claude-{uid}/").as_bytes()]);
        let of = |project: &[u8]| util::join(&[&root, project, b"/", sid, b"/tasks"]);
        let project = self.transcript_dir(sid);
        let project = project.map(|d| match d.iter().rposition(|c| *c == b'/') {
            Some(i) => d[i + 1..].to_vec(),
            None => d,
        });
        if let Some(d) = project.filter(|p| !p.is_empty()).map(|p| of(&p))
            && is_dir(&d)
        {
            return vec![d];
        }
        let all = util::list_dir(&root[..root.len() - 1]);
        all.iter().map(|e| of(e)).filter(|d| is_dir(d)).collect()
    }

    /// rules.pm `task_output`: the file whose change shows the item's progress: a shell's output file, the
    /// transcript a subagent's link names, a workflow's run journal (the run of the slot, else of `runs`).
    pub fn task_output(&self, task: &Val, runs: Option<&Val>) -> Option<Vec<u8>> {
        let id = text(task, "id").filter(|id| item_id(id))?;
        let mut files = self
            .task_dirs()
            .iter()
            .map(|d| (d, util::join(&[d, b"/", &id, b".output"])));
        match io::word_at(task, "type").as_slice() {
            b"shell" => files.map(|(_, p)| p).find(|p| own_file(p)),
            b"subagent" | b"agent" => files.find_map(|(d, p)| {
                let to = fs::os_text(std::fs::read_link(fs::path(&p)).ok()?.as_os_str());
                let to = match to.first()? {
                    b'/' => to,
                    _ => util::join(&[d, b"/", &to]),
                };
                fs::path(&to).is_file().then_some(to)
            }),
            b"workflow" => {
                let own = ["run_id", "run"].iter().find_map(|k| at(task, k));
                let run = own.or_else(|| key(runs?, &id).filter(|v| **v != Val::Null))?;
                let run = util::plain(run)?.b;
                if !item_id(&run) {
                    return None;
                }
                let sid = self.ctx.sid.as_deref().unwrap_or(b"");
                let end = util::join(&[b"/", sid, WORKFLOWS, &run, JOURNAL]);
                let all = self.project_dirs().into_iter();
                all.map(|d| util::join(&[&d, &end])).find(|p| own_file(p))
            }
            _ => None,
        }
    }
}

const WORKFLOWS: &[u8] = b"/subagents/workflows/";
const JOURNAL: &[u8] = b"/journal.jsonl";

/// The run folder of a workflow's journal.
fn run_dir(p: &[u8]) -> Option<&[u8]> {
    let d = p.strip_suffix(JOURNAL)?;
    let cut = d.iter().rposition(|c| *c == b'/')? + 1;
    let before = d[..cut].strip_suffix(WORKFLOWS)?;
    (item_id(&d[cut..]) && !before.is_empty() && !before.contains(&b'\n')).then_some(d)
}

/// rules.pm `progress_mtime`: when the item's output last moved; a run journal with its agents'
/// transcripts beside it.
pub fn progress_mtime(p: &[u8]) -> Option<f64> {
    let mut last = mtime(p)?;
    if let Some(d) = run_dir(p) {
        for f in util::list_dir(d) {
            let id = f
                .strip_prefix(b"agent-")
                .and_then(|f| f.strip_suffix(b".jsonl"));
            if id.is_some_and(item_id)
                && let Some(m) = mtime(&util::join(&[d, b"/", &f]))
            {
                last = last.max(m);
            }
        }
    }
    Some(last)
}

/// rules.pm `_utc_date`.
pub fn utc_date(t: f64) -> String {
    let g = timefmt::utc(t.trunc() as i64);
    format!("{:04}-{:02}-{:02}", g.year, g.mon, g.mday)
}

/// The size of the watch folder; `over`: more entries than the walk counts, and the size is what it
/// counted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub mb: f64,
    pub over: bool,
}

/// rules.pm `_watch_mb`: the size kept in the session's state while under an hour old, else a walk; None
/// when the walk gave up for want of time.
pub fn watch_mb(ctx: &Ctx, sess: &mut Val) -> Option<Size> {
    let now = ctx.now;
    if let Some(c) = sess.get("watch_mb").filter(|c| util::is_hash(c))
        && let (Some(ts), Some(mb)) = (at(c, "ts").map(io::number), at(c, "mb").map(io::number))
        && ts <= now
        && now - ts < WATCH_MB_EVERY_S
    {
        let over = has(c, "over");
        return Some(Size { mb, over });
    }
    let start = Instant::now();
    let until = ctx
        .deadline
        .map(|d| start + d.saturating_duration_since(start).mul_f64(WATCH_MB_SHARE));
    let w = dir_mb(&ctx.watch, WATCH_MB_CAP, until)?;
    let kept = vec![
        ("ts", num(now)),
        ("mb", num(w.mb)),
        ("over", int(i64::from(w.over))),
    ];
    io::set(sess, "watch_mb", jsonc::map(kept));
    Some(w)
}

/// rules.pm `_dir_mb`: None at the deadline.
fn dir_mb(dir: &[u8], cap: i64, until: Option<Instant>) -> Option<Size> {
    let late = || until.is_some_and(|d| Instant::now() >= d);
    let (mut bytes, mut n) = (0_u64, 0_i64);
    let size = |bytes: u64, over| Size {
        mb: bytes as f64 / f64::from(1 << 20),
        over,
    };
    let mut todo = std::collections::VecDeque::from([fs::path(dir)]);
    while let Some(d) = todo.pop_front() {
        if late() {
            return None;
        }
        let Ok(l) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in l.flatten() {
            n += 1;
            if n > cap {
                return Some(size(bytes, true));
            }
            if n % 256 == 0 && late() {
                return None;
            }
            let Ok(m) = std::fs::symlink_metadata(e.path()) else {
                continue;
            };
            if m.is_dir() {
                todo.push_back(e.path());
            } else if !m.file_type().is_symlink() {
                bytes += m.len();
            }
        }
    }
    Some(size(bytes, false))
}

/// `int $x`.
pub fn whole_mb(s: Size) -> Val {
    int_of(s.mb)
}
