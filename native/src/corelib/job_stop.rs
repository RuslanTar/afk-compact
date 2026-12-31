//! job_stop: the relaunches no recorded job took (plugin/helper/lib/jobrec.pm unmatched, on_stop).

use super::jobrec::{claim, jobs_path, pending_path, read_rows, word};
use super::rc::RunCtx;
use super::util;
use crate::jsonc::{PStr, Val};
use crate::plat::fs;

/// jobrec::unmatched: the pending rows no recorded job has fulfilled.
pub fn unmatched(sid_dir: &[u8]) -> Vec<Val> {
    let pending = read_rows(&pending_path(sid_dir));
    if pending.is_empty() {
        return pending;
    }
    let key = |r: &Val, task: &str, sha: &str| {
        let w = |k: &str| word(r, k).unwrap_or_default();
        claim(&w(task), &w(sha))
    };
    let jobs = read_rows(&jobs_path(sid_dir));
    let job = |r: &&Val| word(r, "ev").is_some_and(|e| e == b"job");
    let done: Vec<Vec<u8>> = jobs
        .iter()
        .filter(job)
        .map(|r| key(r, "relaunch_of", "command_sha256"))
        .collect();
    let open = |p: &Val| !done.contains(&key(p, "task_id", "sha256"));
    pending.into_iter().filter(open).collect()
}

/// jobrec::on_stop: one `relaunch_unmatched` row per pending entry still unmatched, once each.
pub fn on_stop(rc: &mut RunCtx, sid_dir: &[u8]) {
    if !fs::path(&pending_path(sid_dir)).is_file() {
        return;
    }
    for p in unmatched(sid_dir) {
        let text = |k: &str| p.get(k).and_then(util::scalar);
        let sha8 = util::head(&text("sha256").unwrap_or_else(|| PStr::ascii("")), 8);
        let task = text("task_id").unwrap_or_else(|| PStr::ascii("-"));
        let show = |p: &PStr| String::from_utf8_lossy(&p.key_form()).into_owned();
        let mark = format!("relaunch_unmatched.{}.{}", show(&task), show(&sha8));
        if rc.once(&mark) {
            let at = |k: &str| p.get(k).cloned().unwrap_or(Val::Null);
            let row = vec![
                ("task_id", at("task_id")),
                ("origin_sid", at("origin_sid")),
                ("sha8", Val::Str(sha8)),
            ];
            rc.emit("relaunch_unmatched", row);
        }
    }
}
