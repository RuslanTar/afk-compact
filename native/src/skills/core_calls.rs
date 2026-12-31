//! core_calls: the rest of what the skill commands ask of the core layer (plugin/helper/lib/skills/core.pm),
//! as far as its needs are here; and begin.pm's reading of a sidecar slot.
//!
//! Not here yet: what needs detect (`detect_former`, `detect_summary`), ledger (`ledger_*`) and gsd.

use super::sctx::Sctx;
use super::sutil::{self, glue, list_dir, text_deep};
use crate::corelib::jobrec;
use crate::corelib::util;
use crate::jsonc::{PStr, Val};

/// skills::core::watch_dir: the watch folder in force (log_dir, or its safe default).
pub fn watch_dir(c: &Sctx) -> Option<PStr> {
    c.rc.watch().map(util::text)
}

/// skills::core::sid_dir: this session's folder there.
pub fn sid_dir(c: &Sctx) -> Option<PStr> {
    c.rc.sid_dir().map(|d| util::text(&d))
}

/// skills::core::sidecar_newest: the slot with the highest seq in `<sid_dir>/bg`, and its path; the first
/// by name of equal ones.
pub fn sidecar_newest(sid_dir: &PStr) -> Option<(Val, PStr)> {
    let dir = glue(&[sid_dir, &"/bg"]);
    let mut best: Option<(Val, PStr, f64)> = None;
    for f in list_dir(&dir) {
        let n = f.b.strip_prefix(b"slot-");
        let n = n.and_then(|n| n.strip_suffix(b".json"));
        if !n.is_some_and(|n| !n.is_empty() && n.iter().all(u8::is_ascii_digit)) {
            continue;
        }
        let p = glue(&[&dir, &"/", &f]);
        let raw = sutil::read_file(&p, Some(262_144));
        let Some(d) = raw
            .and_then(|r| sutil::json_decode(&r))
            .filter(util::is_hash)
        else {
            continue;
        };
        let seq = util::number_of(d.get("seq"));
        if best.as_ref().is_none_or(|b| seq > b.2) {
            best = Some((d, p, seq));
        }
    }
    best.map(|(d, p, _)| (d, p))
}

/// One task of a sidecar slot, as begin and inventory read it.
#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub id: Option<PStr>,
    pub kind: PStr,
    pub status: Option<PStr>,
    pub output: Option<PStr>,
}

/// skills::begin::sidecar_tasks.
pub fn sidecar_tasks(d: &Val) -> Vec<Task> {
    let mut out = Vec::new();
    for key in ["tasks", "background_tasks", "crons", "session_crons"] {
        let Some(Val::Arr(l)) = d.get(key) else {
            continue;
        };
        for t in l.iter().filter(|t| util::is_hash(t)) {
            let at = |keys: &[&str]| keys.iter().find_map(|k| sutil::str_at(t, k));
            let kind = if key.contains("cron") {
                "cron"
            } else {
                "shell"
            };
            out.push(Task {
                id: at(&["id", "task_id", "runtime_id"]),
                kind: at(&["kind", "type"]).unwrap_or_else(|| PStr::ascii(kind)),
                status: at(&["status"]),
                output: at(&["output", "output_path", "output_file"]),
            });
        }
    }
    out
}

/// skills::core::job_record: a task's newest job row.
pub fn job_record(sid_dir: &PStr, task: &PStr) -> Option<Val> {
    jobrec::record_of(Some(&sid_dir.b), Some(task)).map(|r| text_deep(&r))
}

/// skills::core::job_rows: every row of a session's jobs.
pub fn job_rows(sid_dir: &PStr) -> Vec<Val> {
    let l = jobrec::read_rows(&jobrec::jobs_path(&sid_dir.b));
    l.iter().map(text_deep).collect()
}

/// skills::core::recipe_command: a recorded command on one line, as a recipe holds it.
pub fn recipe_command(c: &PStr) -> PStr {
    let c = super::perl::S(c.clone()).with_all(r"[\r\n]+", "", " ");
    c.with(r"\A[ \t]+", "", "").with(r"[ \t]+\z", "", "").0
}

/// skills::core::settings_notes: the settings' notes on these keys.
pub fn settings_notes(c: &Sctx, keys: &[&str]) -> Vec<PStr> {
    let own = |n: &&String| {
        let k = n.split_once(':').map(|(k, _)| k);
        k.is_some_and(|k| keys.contains(&k))
    };
    let notes = c.rc.settings.notes.iter().filter(own);
    notes.map(|n| util::text(n.as_bytes())).collect()
}
